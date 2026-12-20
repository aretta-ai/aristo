//! Drive the real CLI with a disposable project and home directory.
use std::fs;
use std::time::SystemTime;

use aristo_core::hash::body_hash;
use assert_cmd::Command;
use predicates::str::contains;
use tempfile::TempDir;

const INSTALL: &[&str] = &["install-skills", "--agent", "pi"];
const REMOVE: &[&str] = &["uninstall-skills", "--agent", "pi"];
const EXT: &str = ".pi/extensions/aristo.ts";
const HELP: &str = ".pi/skills/aristo-help/SKILL.md";

fn cli(dir: &TempDir, args: &[&str]) -> Command {
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(dir.path())
        .env("HOME", home)
        .env("ARISTO_NO_UPDATE_NOTIFIER", "1")
        .args(args);
    cmd
}

#[test]
fn project_only_even_for_generic_audit_and_heal() {
    let d = TempDir::new().unwrap();
    cli(&d, &["install-skills", "--list-agents"])
        .assert()
        .success()
        .stdout(contains("pi            — project-only"));
    for args in [INSTALL, REMOVE] {
        cli(&d, args)
            .arg("--user")
            .assert()
            .code(2)
            .stderr(contains("project-only"));
    }
    for flag in ["--check", "--update"] {
        cli(&d, INSTALL).args(["--user", flag]).assert().code(2);
    }
    cli(&d, INSTALL)
        .arg("--check")
        .assert()
        .success()
        .stdout(contains("none installed"));
    cli(&d, &["install-skills", "--update"]).assert().success();
    assert!(!d.path().join(".pi").exists());
    let global = d.path().join("home").join(EXT);
    fs::create_dir_all(global.parent().unwrap()).unwrap();
    fs::write(&global, "mine").unwrap();
    for flag in ["--check", "--update"] {
        cli(&d, &["install-skills", flag]).assert().success();
    }
    assert_eq!(fs::read_to_string(global).unwrap(), "mine");
    assert!(!d.path().join(".pi").exists());
}

#[test]
fn unchanged_install_preserves_bytes_and_mtimes() {
    let d = TempDir::new().unwrap();
    cli(&d, INSTALL)
        .assert()
        .success()
        .stdout(contains("9 Pi skills"))
        .stdout(contains("extension"))
        .stdout(contains("Shipyard"))
        .stdout(contains("/skill:aristo-help"));
    for path in ["AGENTS.md", ".claude", ".agents", "home/.pi"] {
        assert!(!d.path().join(path).exists());
    }
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(d.path().join(".pi")) {
        let e = entry.unwrap();
        if e.file_type().is_file() {
            let path = e.path();
            let bytes = fs::read_to_string(path).unwrap();
            assert!(bytes.contains("aristo-managed: sha256:"));
            assert!(bytes.contains(concat!("sdk_version: ", env!("CARGO_PKG_VERSION"))));
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH)
                .unwrap();
            files.push((
                path.to_owned(),
                bytes,
                path.metadata().unwrap().modified().unwrap(),
            ));
        }
    }
    assert_eq!(files.len(), 10);
    cli(&d, INSTALL).assert().success();
    cli(&d, INSTALL)
        .arg("--check")
        .assert()
        .success()
        .stdout(contains("current"));
    cli(&d, INSTALL).arg("--update").assert().success();
    for (path, bytes, time) in files {
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
        assert_eq!(path.metadata().unwrap().modified().unwrap(), time);
    }
}

#[test]
fn partial_or_old_is_stale_and_repairable() {
    let d = TempDir::new().unwrap();
    cli(&d, INSTALL).assert().success();
    cli(&d, INSTALL)
        .arg("--hook-format")
        .assert()
        .success()
        .stdout("");
    for (missing, heal) in [(EXT, INSTALL), (HELP, &["install-skills"][..])] {
        let path = d.path().join(missing);
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        cli(&d, INSTALL)
            .arg("--check")
            .assert()
            .code(1)
            .stdout(contains("stale"))
            .stdout(contains("aristo install-skills --agent pi --update"));
        cli(&d, INSTALL)
            .arg("--hook-format")
            .assert()
            .success()
            .stdout(contains("SessionStart"))
            .stdout(contains("aristo install-skills --agent pi --update"));
        assert!(!path.exists());
        cli(&d, heal).arg("--update").assert().success();
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    let path = d.path().join(EXT);
    let current = fs::read_to_string(&path).unwrap();
    let old = current
        .split_once('\n')
        .unwrap()
        .1
        .replace(env!("CARGO_PKG_VERSION"), "0.1.2");
    fs::write(
        &path,
        format!("// aristo-managed: {}\n{old}", body_hash(&old)),
    )
    .unwrap();
    cli(&d, INSTALL).arg("--check").assert().code(1);
    cli(&d, INSTALL).arg("--update").assert().success();
    assert_eq!(fs::read_to_string(path).unwrap(), current);
}

#[test]
fn foreign_or_edited_files_survive_install_update_and_uninstall() {
    let d = TempDir::new().unwrap();
    let ext = d.path().join(EXT);
    fs::create_dir_all(ext.parent().unwrap()).unwrap();
    fs::write(&ext, "custom").unwrap();
    cli(&d, INSTALL)
        .assert()
        .code(1)
        .stderr(contains("conflict"))
        .stderr(contains("aristo.ts"));
    assert!(!d.path().join(".pi/skills").exists());
    assert_eq!(fs::read_to_string(&ext).unwrap(), "custom");
    fs::remove_file(&ext).unwrap();
    cli(&d, INSTALL).assert().success();
    let help = d.path().join(HELP);
    let edited = fs::read_to_string(&help).unwrap() + "custom";
    fs::write(&help, &edited).unwrap();
    fs::remove_file(&ext).unwrap();
    cli(&d, INSTALL)
        .arg("--check")
        .assert()
        .code(1)
        .stdout(contains("conflict"));
    for args in [INSTALL, &["install-skills"]] {
        cli(&d, args)
            .arg("--update")
            .assert()
            .code(1)
            .stderr(contains("aristo-help"));
        assert!(!ext.exists());
    }
    cli(&d, REMOVE)
        .arg("--force")
        .assert()
        .code(1)
        .stderr(contains("aristo-help"));
    assert_eq!(fs::read_to_string(help).unwrap(), edited);
    assert!(!d.path().join(".pi/skills/aristo-verify").exists());
}

#[test]
fn scoped_repair_ignores_other_agents_and_preserves_crlf() {
    let d = TempDir::new().unwrap();
    let cursor = d.path().join(".cursor/rules/aristo-verify.mdc");
    fs::create_dir_all(cursor.parent().unwrap()).unwrap();
    fs::write(&cursor, "local").unwrap();
    cli(&d, INSTALL).assert().success();
    for relative in [EXT, HELP] {
        let path = d.path().join(relative);
        let crlf = fs::read_to_string(&path).unwrap().replace('\n', "\r\n");
        fs::write(&path, &crlf).unwrap();
        cli(&d, INSTALL).arg("--check").assert().success();
        cli(&d, INSTALL)
            .arg("--hook-format")
            .assert()
            .success()
            .stdout("");
        cli(&d, INSTALL).arg("--update").assert().success();
        assert_eq!(fs::read_to_string(path).unwrap(), crlf);
    }
    cli(&d, REMOVE).assert().success();
    assert_eq!(fs::read_to_string(cursor).unwrap(), "local");
}

#[test]
fn uninstall_retains_neighbors_and_is_repeatable() {
    let d = TempDir::new().unwrap();
    cli(&d, INSTALL).assert().success();
    let other = d.path().join(HELP).with_file_name("notes.txt");
    fs::write(&other, "mine").unwrap();
    for message in [
        "Removed 9 Pi skills and 1 local extension.",
        "nothing to remove",
    ] {
        cli(&d, REMOVE).assert().success().stdout(contains(message));
        assert!(!d.path().join(EXT).exists());
        assert!(!d.path().join(HELP).exists());
        assert_eq!(fs::read_to_string(&other).unwrap(), "mine");
    }
}
