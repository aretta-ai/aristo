//! Exercise proof identity through the same CLI/cache boundary for each grammar.

use aristo_core::hash::{body_hash, text_hash};
use assert_cmd::Command;
use predicates::str::contains;
use std::{fs, path::Path};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(root);
    cmd
}

fn project(manifest: &str, language: &str, excludes: &[&str]) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join(manifest), "").unwrap();
    cli(root)
        .arg("lang")
        .assert()
        .success()
        .stdout(contains(format!(
            "Detected language: {language} (from {manifest})"
        )))
        .stdout(contains("@aristo intent("));
    cli(root).arg("init").assert().success();
    let config = fs::read_to_string(root.join("aristo.toml")).unwrap();
    for dir in excludes {
        assert!(config.contains(&format!("**/{dir}/**")), "{config}");
    }
}

fn drift(file: &str, src: &str, site: &str, body: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("aristo.toml"), "[telemetry]\nenabled=false\n").unwrap();
    fs::create_dir_all(root.join(".aristo/proofs")).unwrap();
    // A fixed test verdict over independently specified bytes, not an extracted hash.
    let mut proof =
        include_str!("cmd/active/ts_drift_goes_stale.in/.aristo/proofs/is_positive.proof")
            .parse::<toml::Value>()
            .unwrap();
    proof["verdict"]["produced_at_body_hash"] = toml::Value::String(body_hash(body).to_string());
    fs::write(
        root.join(".aristo/proofs/is_positive.proof"),
        toml::to_string(&proof).unwrap(),
    )
    .unwrap();

    let directive =
        r#"@aristo intent("Only positive values pass.", verify = "neural", id = "is_positive")"#;
    let path = root.join(file);
    fs::write(&path, src.replace("CLAIM", directive)).unwrap();
    cli(root)
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stdout(contains("fresh: 1"));
    let list = || {
        let out = cli(root).args(["list", "--json"]).assert().success();
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&out.get_output().stdout).unwrap();
        assert_eq!(rows.len(), 1);
        rows.into_iter().next().unwrap()
    };
    let claim = list();
    let line = src.lines().position(|l| l.contains("CLAIM")).unwrap() + 1;
    assert_eq!(claim["line"], line);
    assert_eq!(claim["site"], format!("{site} (line {line})"));
    assert_eq!(
        claim["text_hash"],
        text_hash("Only positive values pass.").to_string()
    );
    assert_eq!(claim["body_hash"], body_hash(body).to_string());
    assert_eq!(claim["covered_region"], "function");
    let moved = format!(
        "\n{}",
        src.replace(
            "CLAIM",
            &directive.replace("Only positive", "Only   positive")
        )
    );
    fs::write(&path, &moved).unwrap();
    cli(root)
        .args(["verify", "--audit"])
        .assert()
        .success()
        .stdout(contains("fresh: 1"));
    assert_eq!(list()["line"], line + 1);
    fs::write(&path, moved.replace("> 0", ">= 0")).unwrap();
    assert_eq!(list()["status"], "stale");
}

#[test]
fn csharp() {
    project("Shop.slnx", "C#", &["bin", "obj"]);
    drift(
        "Check.cs",
        "class Checks {\n// CLAIM\nbool Positive(int value) { return value > 0; }\n}",
        "fn Checks.Positive(int)",
        "{ return value > 0; }",
    );
}

#[test]
fn csharp_examples_round_trip_through_the_walk() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let out = cli(root)
        .args(["lang", "--file", "Invoice.cs"])
        .assert()
        .success();
    let help = std::str::from_utf8(&out.get_output().stdout).unwrap();
    let source = help
        .split_once("class Cart")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    fs::write(root.join("Invoice.cs"), format!("class Cart{source}\n}}")).unwrap();
    let rows = aristo_core::walk::walk_directory(root).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .all(|r| r.annotation.site == "fn Cart.Empty(int)"));
}

#[test]
fn python() {
    project("pyproject.toml", "Python", &["build", "dist", ".venv"]);
    drift(
        "check.py",
        "# CLAIM\n@cache\ndef positive(value):\n    return value > 0",
        "fn positive",
        "return value > 0",
    );
}

#[test]
fn go() {
    project("go.mod", "Go", &["vendor"]);
    drift("check.go", "package checks\n// CLAIM\nfunc (q *Queue[T]) Positive(value int) bool { return value > 0 }", "fn Queue.Positive", "{ return value > 0 }");
}

#[test]
fn c() {
    let tmp = tempfile::tempdir().unwrap();
    cli(tmp.path())
        .args(["lang", "--file", "a.c"])
        .assert()
        .success()
        .stdout(contains("/* @aristo"));
    drift(
        "check.c",
        "/* CLAIM */\nint positive(int value) { return value > 0; }",
        "fn positive",
        "{ return value > 0; }",
    );
}

#[test]
fn cpp() {
    project("box.hpp", "C++", &["build"]);
    drift("check.cpp", "namespace demo {\n/* CLAIM */\ntemplate<class T> bool Box<T>::positive(T value) { return value > 0; }\n}", "fn demo::Box::positive", "{ return value > 0; }");
}
