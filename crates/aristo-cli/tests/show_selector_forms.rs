//! Shell quoting must not change which annotation `aristo show` selects.

use assert_cmd::Command;
use predicates::str::contains;

#[test]
fn quoted_and_unquoted_fn_select_the_same_record_as_id_and_file_line() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("aristo.toml"), "").unwrap();
    std::fs::write(
        tmp.path().join("lib.rs"),
        r#"#[aristo::intent("returns the answer", id = "returns_answer")]
fn answer() -> i32 { 42 }
"#,
    )
    .unwrap();

    let show = |selector: &[&str]| {
        Command::cargo_bin("aristo")
            .unwrap()
            .current_dir(tmp.path())
            .arg("show")
            .args(selector)
            .arg("--json")
            .assert()
            .success()
            .get_output()
            .stdout
            .clone()
    };

    let by_id = show(&["returns_answer"]);
    let record: serde_json::Value = serde_json::from_slice(&by_id).unwrap();
    assert_eq!(record["id"], "returns_answer");
    assert_eq!(record["site"], "fn answer (line 1)");
    assert_eq!(show(&["lib.rs:1"]), by_id);
    assert_eq!(show(&["fn answer"]), by_id);
    assert_eq!(show(&["fn", "answer"]), by_id);
}

#[test]
fn show_requires_a_selector() {
    Command::cargo_bin("aristo")
        .unwrap()
        .args(["show", "--json"])
        .assert()
        .code(2)
        .stderr(contains("<SELECTOR>"));
}
