//! Smoke test: the `aristo` binary's CLI dispatch layer wires up correctly.
//!
//! These tests spawn the real binary (unlike the unit tests in `lib.rs`,
//! which call `dispatch` directly). They are the canary for `main.rs` ↔
//! `lib::run()` glue, clap's argument parsing at the binary boundary, and
//! exit-code propagation through `ExitCode`. If these fail, every other
//! integration test stops being meaningful.

use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;

#[test]
fn no_subcommand_shows_clap_usage_with_exit_2() {
    // clap convention: missing required subcommand exits 2.
    Command::cargo_bin("aristo")
        .unwrap()
        .assert()
        .failure()
        .code(2)
        .stderr(contains("Usage:").or(contains("usage:")));
}

/// Two builds of one release differ by their commit, so an image that pins a
/// commit can check what it got. Readers take the last word and cut it at `+`,
/// so the commit is semver build metadata and not a third word.
#[test]
fn version_flag_names_the_commit_of_a_source_build() {
    let output = Command::cargo_bin("aristo")
        .unwrap()
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let words: Vec<&str> = stdout.split_whitespace().collect();
    let release = env!("CARGO_PKG_VERSION");

    let repo = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    if !std::path::Path::new(repo).join(".git").exists() {
        assert_eq!(words, ["aristo", release]);
        return;
    }
    let head = std::process::Command::new("git")
        .args(["-C", repo, "rev-parse", "HEAD"])
        .output()
        .unwrap();
    let head = String::from_utf8(head.stdout).unwrap();
    assert_eq!(
        words,
        ["aristo", format!("{release}+{}", &head[..9]).as_str()]
    );
}

#[test]
fn help_flag_lists_offline_subcommands() {
    let assert = Command::cargo_bin("aristo")
        .unwrap()
        .arg("--help")
        .assert()
        .success();
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).expect("help is utf-8");
    // Spot-check a few subcommands — the full list is locked by the unit
    // test in `lib::tests::every_subcommand_dispatches_to_a_distinct_slice`.
    for cmd in ["init", "stamp", "show", "list", "verify", "doc", "graph"] {
        assert!(
            stdout.contains(cmd),
            "expected `{cmd}` in --help; got:\n{stdout}"
        );
    }
}

#[test]
fn rename_help_explains_partial_writes_and_artifact_scope() {
    Command::cargo_bin("aristo")
        .unwrap()
        .args(["rename", "--help"])
        .assert()
        .success()
        .stdout(contains("Either every change lands or none do").not())
        .stdout(contains("partial changes"))
        .stdout(contains("proof"))
        .stdout(contains("critique"))
        .stdout(contains("aristo doc"))
        .stdout(contains("aristo stamp").not())
        .stdout(contains(".aristo/index.toml").not())
        .stdout(contains("No saved index is required"));
}

#[test]
fn rename_without_an_index_can_generate_docs_with_commit_artifacts_off() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("aristo.toml"),
        "[doc]\ncommit_artifacts = false\n",
    )
    .unwrap();
    std::fs::write(
        root.join("lib.rs"),
        r#"#[intent("Returns one.", id = "old")] fn one() -> u8 { 1 }"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::cargo_bin("aristo")
            .unwrap()
            .current_dir(root)
            .args(args)
            .assert()
            .success();
    };
    assert!(!root.join(".aristo/index.toml").exists());
    run(&["rename", "old", "new"]);
    let doc = root.join(".aristo/doc/new.md");
    run(&["stamp", "--skip-canon"]);
    assert!(!doc.exists());
    run(&["doc"]);
    assert!(doc.is_file());
}

#[test]
fn unknown_subcommand_argument_rejected_with_exit_2() {
    // After slice 32 shipped, every defined subcommand has a real
    // implementation — there are no more `not_yet(...)` stubs in
    // dispatch. This canary keeps the binary's argv-parser wired to
    // clap's exit-2 misuse path: passing a bogus flag to a real
    // command still surfaces a structured clap error, not a panic.
    Command::cargo_bin("aristo")
        .unwrap()
        .args(["rename", "--not-a-real-flag", "foo", "bar"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("unexpected argument").or(contains("--not-a-real-flag")));
}

#[test]
fn unknown_subcommand_rejected_by_clap_with_exit_2() {
    Command::cargo_bin("aristo")
        .unwrap()
        .arg("frobnicate")
        .assert()
        .failure()
        .code(2)
        .stderr(contains("frobnicate").or(contains("unrecognized")));
}
