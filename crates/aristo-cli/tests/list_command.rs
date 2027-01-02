//! `aristo list` — imperative integration tests.
//!
//! Covers: error paths (no workspace, no index), empty inventory, basic
//! enumeration with summary footer, J2 `--filter` (single + AND of
//! multiple), and `--json` round-trip.

use assert_cmd::Command;
use predicates::str::contains;
use std::fs;
use std::path::Path;

fn aristo_in(dir: &Path) -> Command {
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(dir);
    cmd
}

fn init_with_three_annotations(dir: &Path) {
    aristo_in(dir).arg("init").assert().success();
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/lib.rs"),
        r#"
            #[aristo::intent("first claim", verify = "test", id = "alpha")] fn a() {}
            #[aristo::intent("second claim", verify = "full", id = "bravo")] fn b() {}
            #[aristo::assume("external invariant")] fn c() {}
        "#,
    )
    .unwrap();
    aristo_in(dir).arg("stamp").assert().success();
}

#[test]
fn errors_outside_a_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .arg("list")
        .assert()
        .failure()
        .code(2)
        .stderr(contains("not inside an Aristo workspace"));
}

#[test]
fn empty_workspace_lists_zero_with_message() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    aristo_in(tmp.path()).arg("stamp").assert().success();

    aristo_in(tmp.path())
        .arg("list")
        .assert()
        .success()
        .stdout(contains("0 annotations"));
    aristo_in(tmp.path())
        .args(["list", "--json"])
        .assert()
        .success()
        .stdout("[]\n");
}

#[test]
fn lists_all_annotations_sorted_with_summary_footer() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());

    let assert = aristo_in(tmp.path()).arg("list").assert().success();
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();

    // Sorted alphabetically by id.
    let alpha = stdout.find("alpha").unwrap();
    let bravo = stdout.find("bravo").unwrap();
    assert!(alpha < bravo, "expected alpha before bravo:\n{stdout}");

    assert!(stdout.contains("intent"));
    assert!(stdout.contains("assume"));
    assert!(stdout.contains("3 annotations"));
}

#[test]
fn filter_by_status_keeps_only_matches() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());

    // All three start as `unknown`. Filter on it — should see all three.
    aristo_in(tmp.path())
        .args(["list", "--filter", "status=unknown"])
        .assert()
        .success()
        .stdout(contains("3 matches"));

    // Filter on a status no entry has → zero matches.
    aristo_in(tmp.path())
        .args(["list", "--filter", "status=verified"])
        .assert()
        .success()
        .stdout(contains("0 matches"));
}

#[test]
fn multiple_filters_and_together() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());

    // status=unknown AND id=alpha → exactly one (alpha is unknown like all of them).
    let assert = aristo_in(tmp.path())
        .args(["list", "--filter", "status=unknown", "--filter", "id=alpha"])
        .assert()
        .success();
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    assert!(stdout.contains("alpha"));
    assert!(
        !stdout.contains("bravo"),
        "AND should exclude bravo: {stdout}"
    );
    assert!(stdout.contains("1 match"));
}

#[test]
fn filter_with_bad_grammar_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());

    aristo_in(tmp.path())
        .args(["list", "--filter", "kind=intent"]) // unknown key
        .assert()
        .failure()
        .stderr(contains("unknown filter key"));
}

#[test]
fn json_output_is_an_array_of_records() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());

    let assert = aristo_in(tmp.path())
        .args(["list", "--json"])
        .assert()
        .success();
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    let arr: Vec<serde_json::Value> = serde_json::from_str(&stdout).expect("valid json array");
    assert_eq!(arr.len(), 3);
    let ids: Vec<String> = arr
        .iter()
        .map(|v| v["id"].as_str().unwrap().to_string())
        .collect();
    assert!(ids.contains(&"alpha".to_string()));
    assert!(ids.contains(&"bravo".to_string()));
    // The assume's id is opaque (auto-generated `aret_<...>`); just confirm
    // there's a third record with kind=assume.
    let kinds: Vec<&str> = arr.iter().map(|v| v["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds.iter().filter(|k| **k == "assume").count(), 1);
}

fn json_in(dir: &Path, args: &[&str]) -> serde_json::Value {
    let output = aristo_in(dir).args(args).assert().success();
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

#[test]
fn json_lines_ignore_line_markers_in_quoted_method_names() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    fs::write(
        tmp.path().join("pick.ts"),
        r#"class Pick {
  // @aristo intent("First", id = "first")
  "x (line 99)"() {}
  // @aristo intent("Second", id = "second")
  "x (line y)"() {}
}"#,
    )
    .unwrap();

    let rows = json_in(tmp.path(), &["list", "--json"]);
    let shown = ["first", "second"].map(|id| json_in(tmp.path(), &["show", "--json", id]));
    assert_eq!(rows, serde_json::json!(shown));
    assert_eq!(shown.map(|row| row["line"].as_u64()), [Some(2), Some(4)]);

    let by_line = json_in(tmp.path(), &["show", "--json", "pick.ts:2"]);
    let by_name = json_in(tmp.path(), &["show", "--json", "fn Pick.x (line 99)"]);
    assert_eq!([&by_line["id"], &by_name["id"]], ["first", "first"]);
    let graph = aristo_in(tmp.path())
        .args(["graph", "--filter", "file=pick.ts:4-4"])
        .assert()
        .success();
    let graph = String::from_utf8_lossy(&graph.get_output().stdout);
    assert!(graph.contains("second[") && !graph.contains("first["));
}

#[test]
fn list_json_matches_show_for_intents_and_assumes() {
    let directives = r#"// @aristo intent("Adds one", id = "increment", verify = "test")
// @aristo assume("Input fits", id = "bounds", parent = "increment")"#;
    let rust = r#"#[aristo::intent("Adds one", id = "increment", verify = "test")]
#[aristo::assume("Input fits", id = "bounds", parent = "increment")]
fn inc(n: i32) -> i32 { n + 1 }"#;
    for (file, source) in [
        ("inc.rs", rust.to_owned()),
        (
            "inc.c",
            format!("{directives}\nint inc(int n) {{ return n + 1; }}"),
        ),
        (
            "inc.ts",
            format!("{directives}\nfunction inc(n: number) {{ return n + 1; }}"),
        ),
        (
            "inc.js",
            format!("{directives}\nfunction inc(n) {{ return n + 1; }}"),
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        aristo_in(tmp.path()).arg("init").assert().success();
        fs::write(tmp.path().join(file), source).unwrap();
        let json = |args: &[&str]| json_in(tmp.path(), args);

        let rows = json(&["list", "--json"]);
        assert_eq!(rows.as_array().unwrap().len(), 2, "{file}");
        for (i, id) in ["bounds", "increment"].into_iter().enumerate() {
            let mut shown = json(&["show", "--json", id]);
            shown.as_object_mut().unwrap().remove("children");
            assert_eq!(rows[i], shown, "{file}: {id}");
            assert_eq!(rows[i]["covered_region"], "function");
            assert!(rows[i]["text_hash"].is_string());
            assert!(rows[i]["body_hash"].is_string());
        }
        assert_eq!(rows[0]["line"], 2);
        assert_eq!(rows[0]["text"], "Input fits");
        assert_eq!(rows[1]["line"], 1);
        assert_eq!(rows[1]["text"], "Adds one");
        assert_eq!(
            json(&["list", "--json", "--filter", "parent=increment"]),
            serde_json::json!([rows[0]])
        );
    }
}

#[test]
fn json_output_combines_with_filter() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());

    let assert = aristo_in(tmp.path())
        .args(["list", "--filter", "id=alpha", "--json"])
        .assert()
        .success();
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    let arr: Vec<serde_json::Value> = serde_json::from_str(&stdout).unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], "alpha");
}

#[test]
fn a_claim_in_a_language_without_a_reader_is_named() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    for (file, source) in [
        ("lib/a.rb", "# @aristo intent(\"one\")\ndef a; end\n"),
        ("lib/b.rb", "# @aristo assume(\"two\")\ndef b; end\n"),
        ("src/C.java", "// @aristo intent(\"three\")\nclass C {}\n"),
    ] {
        let path = tmp.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }

    for args in [
        &["list"][..],
        &["stamp", "--check"],
        &["stamp"],
        &["list", "--json"],
    ] {
        let out = aristo_in(tmp.path()).args(args).assert().success();
        let stderr = String::from_utf8_lossy(&out.get_output().stderr).into_owned();
        assert_eq!(stderr.matches("warning:").count(), 1, "{args:?}: {stderr}");
        assert!(
            stderr.contains("warning: 3 claims in 3 files aren't read, because aristo ")
                && stderr.contains(
                    " has no support for .java or .rb files: lib/a.rb, lib/b.rb, src/C.java\n"
                ),
            "{args:?}: {stderr}"
        );
    }
    // The warning never mixes with what a script parses.
    aristo_in(tmp.path())
        .args(["list", "--json"])
        .assert()
        .stdout("[]\n");

    fs::remove_dir_all(tmp.path().join("src")).unwrap();
    fs::remove_file(tmp.path().join("lib/b.rb")).unwrap();
    aristo_in(tmp.path())
        .arg("list")
        .assert()
        .success()
        .stderr(contains(
            "warning: 1 claim in 1 file isn't read, because aristo ",
        ))
        .stderr(contains(" has no support for .rb files: lib/a.rb\n"));
}

#[test]
fn a_project_whose_claims_are_all_read_gets_no_warning() {
    let tmp = tempfile::tempdir().unwrap();
    init_with_three_annotations(tmp.path());
    fs::write(tmp.path().join("run.rb"), "# no claim here\n").unwrap();
    aristo_in(tmp.path())
        .arg("list")
        .assert()
        .success()
        .stderr("");
}
