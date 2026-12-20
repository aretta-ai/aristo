//! The indexer through `aristo stamp --skip-canon` — imperative
//! integration tests for the surfaces trycmd can't easily exercise:
//!
//! - the no-workspace error path (can't share a sandbox with the success
//!   path because the success path creates the workspace)
//! - actual index file content shape (TOML round-trip via aristo-core)
//! - permissive-mode skip-with-warning behavior on invalid annotations
//! - cycle-detection error reporting

use assert_cmd::Command;
use predicates::str::contains;
use std::fs;
use std::path::Path;

fn aristo_in(dir: &Path) -> Command {
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(dir);
    cmd
}

#[test]
fn errors_outside_a_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("not inside an Aristo workspace"))
        .stderr(contains("aristo init"));
}

#[test]
fn writes_meta_only_index_for_zero_annotations() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stdout(contains("ok: stamped 0 annotations"));

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).expect("index round-trips");
    assert_eq!(parsed.entries.len(), 0);
    assert!(parsed.meta.generated_by.unwrap().contains("aristo stamp"));
}

#[test]
fn indexes_intent_attribute_on_a_function() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();

    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("src/lib.rs"),
        r#"
            #[aristo::intent("returns 42", verify = "test", id = "returns_forty_two")]
            fn answer() -> i32 { 42 }
        "#,
    )
    .unwrap();

    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stdout(contains("Found 1 annotations"));

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 1);
    let id = aristo_core::index::AnnotationId::parse("returns_forty_two").unwrap();
    let entry = parsed.entries.get(&id).expect("entry by readable id");
    match entry {
        aristo_core::index::IndexEntry::Intent(e) => {
            assert_eq!(e.text, "returns 42");
            assert_eq!(e.site, "fn answer (line 2)");
            assert!(e.file.ends_with("lib.rs"));
        }
        other => panic!("expected Intent, got {other:?}"),
    }
}

#[test]
fn indexes_c_intent_directive_on_a_function() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();

    // A `.c` file at the workspace root — no `src/` convention in C.
    fs::write(
        tmp.path().join("db.c"),
        "// @aristo intent(\"opens the store and recovers the durable prefix\", verify = \"test\", id = \"db_open_recovers\")\n\
         int db_open(const char *dir) {\n    return 0;\n}\n",
    )
    .unwrap();

    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stdout(contains("Found 1 annotations"));

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 1);
    let id = aristo_core::index::AnnotationId::parse("db_open_recovers").unwrap();
    let entry = parsed.entries.get(&id).expect("entry by readable id");
    match entry {
        aristo_core::index::IndexEntry::Intent(e) => {
            assert_eq!(e.text, "opens the store and recovers the durable prefix");
            assert_eq!(e.site, "fn db_open (line 1)");
            assert!(e.file.ends_with("db.c"));
        }
        other => panic!("expected Intent, got {other:?}"),
    }
}

#[test]
fn assigns_opaque_id_when_user_omits_id() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();

    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("src/lib.rs"),
        r#"#[aristo::intent("nameless")] fn x() {}"#,
    )
    .unwrap();

    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 1);
    let (id, _) = parsed.entries.iter().next().unwrap();
    assert!(
        id.as_str().starts_with("aret_"),
        "expected aret_<random> id, got {id}"
    );
}

#[test]
fn skipping_a_duplicate_keeps_the_first_entry_and_its_parent_links() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    fs::write(
        tmp.path().join("lib.rs"),
        r#"#[aristo::intent("original", id = "shared")]
fn first() {}
#[aristo::intent("duplicate", id = "shared", parent = "shared")]
fn second() {}"#,
    )
    .unwrap();

    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains("lib.rs:3: duplicate id `shared`"));

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 1);
    let id = aristo_core::index::AnnotationId::parse("shared").unwrap();
    let aristo_core::index::IndexEntry::Intent(entry) = &parsed.entries[&id] else {
        panic!("expected an intent");
    };
    assert_eq!(entry.text, "original");
    assert_eq!(entry.site, "fn first (line 1)");
    assert!(entry.parent.is_none());
}

#[test]
fn permissive_mode_skips_invalid_annotations_with_warning() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();

    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("src/lib.rs"),
        r#"
            #[aristo::intent("good", verify = "test", id = "good_one")]
            fn good() {}

            #[aristo::intent("bad id", verify = "test", id = "FooBar")]
            fn bad() {}
        "#,
    )
    .unwrap();

    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success() // exit 0 — invalid annotations are warnings, not errors
        .stderr(contains("warning: skipping"))
        .stderr(contains("FooBar"))
        .stdout(contains("ok: stamped 1 annotation"));

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 1, "only the valid annotation indexed");
}

#[test]
fn errors_on_cycle_in_parent_graph() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();

    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("src/lib.rs"),
        r#"
            #[aristo::intent("a", verify = "test", id = "a", parent = "b")]
            fn a() {}

            #[aristo::intent("b", verify = "test", id = "b", parent = "a")]
            fn b() {}
        "#,
    )
    .unwrap();

    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("cycle"))
        .stderr(contains("No files modified"));

    // Index file must still be the empty one written at init time —
    // cycle errors don't corrupt prior state.
    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 0);
}

#[test]
fn rerun_overwrites_atomically_no_partial_file() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();

    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("src/lib.rs"),
        r#"#[aristo::intent("v1", verify = "test", id = "first")] fn v1() {}"#,
    )
    .unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();

    fs::write(
        tmp.path().join("src/lib.rs"),
        r#"#[aristo::intent("v2", verify = "test", id = "first")] fn v2() {}"#,
    )
    .unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();

    let index = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    let parsed: aristo_core::index::IndexFile = toml::from_str(&index).unwrap();
    assert_eq!(parsed.entries.len(), 1);
    let id = aristo_core::index::AnnotationId::parse("first").unwrap();
    if let aristo_core::index::IndexEntry::Intent(e) = parsed.entries.get(&id).unwrap() {
        assert_eq!(e.text, "v2", "second index call must overwrite, not append");
    }
}
