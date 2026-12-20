//! Drive the real CLI with a disposable project and home directory.
use std::fs;

use assert_cmd::Command;
use predicates::str::contains;
use tempfile::TempDir;

const INSTALL: &[&str] = &["install-skills", "--agent", "pi"];
const REMOVE: &[&str] = &["uninstall-skills", "--agent", "pi"];
const EXT: &str = ".pi/extensions/aristo.ts";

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
