//! A generated index is optional acceleration, never authority for a live read.
use assert_cmd::Command;
use predicates::str::contains;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tempfile::TempDir;
use walkdir::WalkDir;

const SOURCE: &str = r#"// @aristo intent("Negative inputs clamp to zero.", verify = "neural", id = "clamp_zero")
int clamp(int x) {
    return x < 0 ? 0 : x;
}
"#;

fn cli(root: &Path) -> Command {
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(root)
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root)
        .env("ARISTO_NO_UPDATE_NOTIFIER", "1")
        .env_remove("NO_COLOR")
        .env_remove("ARETTA_TOKEN")
        .env_remove("ARISTO_REPO");
    cmd
}

fn output(root: &Path, args: &[&str]) -> String {
    let ok = cli(root).args(args).assert().success();
    String::from_utf8(ok.get_output().stdout.clone()).unwrap()
}

fn list(root: &Path) -> Value {
    serde_json::from_str(&output(root, &["list", "--json"])).unwrap()
}

fn init() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("clamp.c"), SOURCE).unwrap();
    output(dir.path(), &["init"]);
    dir
}

fn verified() -> TempDir {
    let dir = init();
    let root = dir.path();
    output(root, &["stamp", "--skip-canon"]);
    fs::write(root.join("evidence.txt"), "Negatives return zero.\n").unwrap();
    output(root, &["verify"]);
    let task: toml::Value = toml::from_str(&output(root, &["verify", "--pop-next"])).unwrap();
    let proof = json!({
        "verdict": {
            "type": "verified", "method": "neural", "attempts": 1,
            "produced_at_text_hash": task["text_hash"],
            "produced_at_body_hash": task["body_hash"],
            "produced_by": "aristo-neural-verifier@v0.8.4", "property_kind": "postcondition"
        },
        "verified": {"proof": {"conclusion": task["text"], "steps": [{
            "path": "0", "claim": "Negative values select the zero branch.",
            "relation_to_parent": "decomposes", "subgoal_paths": [], "proposed_promotion": false,
            "grounds": [
                {"kind": "code", "file": "clamp.c", "lines": "3-3", "reason": "The negative arm returns zero."},
                {"kind": "code", "file": "evidence.txt", "lines": "1", "reason": "The recorded result is zero."}
            ]
        }]}}
    });
    output(
        root,
        &[
            "verify",
            "--submit-verdict",
            "--id",
            "clamp_zero",
            "--json",
            &proof.to_string(),
        ],
    );
    output(root, &["verify", "--apply-verdicts"]);
    assert_eq!(list(root)[0]["status"], "neural");
    output(root, &["stamp", "--skip-canon"]);
    assert_eq!(list(root)[0]["status"], "neural");
    dir
}

fn tree(root: &Path) -> Vec<(PathBuf, SystemTime, Vec<u8>)> {
    WalkDir::new(root.join(".aristo"))
        .sort_by_file_name()
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let bytes = if entry.file_type().is_file() {
                fs::read(entry.path()).unwrap()
            } else {
                vec![]
            };
            (
                entry.path().to_owned(),
                entry.metadata().unwrap().modified().unwrap(),
                bytes,
            )
        })
        .collect()
}

#[test]
fn init_indexes_existing_claims() {
    let dir = init();
    let root = dir.path();
    assert_eq!(list(root)[0]["id"], "clamp_zero");
    let index: aristo_core::index::IndexFile =
        toml::from_str(&fs::read_to_string(root.join(".aristo/index.toml")).unwrap()).unwrap();
    assert_eq!(index.entries.keys().next().unwrap().as_str(), "clamp_zero");
}

#[test]
fn init_completes_without_seeding_a_cache_when_source_cannot_be_parsed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("unfinished.rs"), "fn f(").unwrap();
    cli(root)
        .arg("init")
        .assert()
        .success()
        .stderr(contains("unfinished.rs"));
    assert!(root.join(".aristo/doc").is_dir());
    assert!(!root.join(".aristo/index.toml").exists());
    cli(root)
        .arg("list")
        .assert()
        .failure()
        .stderr(contains("unfinished.rs"));
}

#[test]
fn session_start_uses_one_live_inventory_for_metrics_and_review() {
    let dir = init();
    let root = dir.path();
    // Orphan diagnostics expose a second load of the same inventory.
    fs::write(
        root.join("clamp.c"),
        SOURCE.replace("clamp_zero", "aristos:clamp_zero"),
    )
    .unwrap();
    let ok = cli(root)
        .args(["nudge", "--event", "session-start"])
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&ok.get_output().stderr);
    assert_eq!(stderr.matches("binding orphaned").count(), 1, "{stderr}");
    let state: toml::Value =
        toml::from_str(&fs::read_to_string(root.join(".aristo/nudge-state.toml")).unwrap())
            .unwrap();
    assert_eq!(
        state["window_intent_ids"][0].as_str(),
        Some("aristos:clamp_zero")
    );
}

#[test]
fn same_size_body_edit_invalidates_all_readers_without_writing() {
    let dir = verified();
    let root = dir.path();
    let path = root.join("clamp.c");
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, SOURCE.replace("? 0", "? 1")).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let before = tree(root);
    assert_eq!(list(root)[0]["status"], "stale");
    assert!(output(root, &["status"]).contains("By status:         stale=1"));
    let show: Value =
        serde_json::from_str(&output(root, &["show", "clamp_zero", "--json"])).unwrap();
    assert_eq!(show["status"], "stale");
    let metrics: Value = serde_json::from_str(&output(root, &["metrics", "--json"])).unwrap();
    assert_eq!(metrics["verified_clean"], 0);
    assert_eq!(metrics["status_distribution"], json!({"stale": 1}));
    assert!(output(root, &["badge", "--metric", "rate"]).contains("<title>aristo: 0%</title>"));
    assert!(output(
        root,
        &["graph", "--filter", "status=stale", "--include-orphans"]
    )
    .contains("clamp_zero"));
    assert!(output(root, &["nudge"]).contains("1 unverified/1 verifiable"));
    assert_eq!(tree(root), before);
}

#[test]
fn text_edit_invalidates_proof_and_reaches_lint_and_doc() {
    let dir = verified();
    let root = dir.path();
    fs::write(
        root.join("clamp.c"),
        SOURCE.replace("Negative inputs clamp to zero.", "TODO"),
    )
    .unwrap();
    let before = tree(root);
    assert_eq!(list(root)[0]["status"], "stale");
    cli(root)
        .args(["lint", "--check"])
        .assert()
        .code(1)
        .stdout(contains("clamp_zero"));
    cli(root)
        .args(["doc", "--check"])
        .assert()
        .code(1)
        .stdout(contains("clamp_zero.md"));
    assert_eq!(tree(root), before);
}

#[test]
fn new_typescript_source_and_changed_excludes_are_visible() {
    let dir = init();
    let root = dir.path();
    output(root, &["stamp", "--skip-canon"]);
    fs::write(
        root.join("answer.ts"),
        r#"// @aristo intent("The answer is forty-two.", id = "answer")
export const answer = () => 42;
"#,
    )
    .unwrap();
    let rows = list(root);
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["id"], "answer");
    output(root, &["stamp", "--skip-canon"]);
    fs::write(
        root.join("aristo.toml"),
        "[index]\nexclude = ['answer.ts']\n",
    )
    .unwrap();
    let rows = list(root);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], "clamp_zero");
}

#[test]
fn removing_a_canon_match_clears_a_cached_binding() {
    let dir = init();
    let root = dir.path();
    fs::write(
        root.join("clamp.c"),
        SOURCE.replace("clamp_zero", "aristos:clamp_zero"),
    )
    .unwrap();
    let path = root.join(".aristo/canon-matches.toml");
    fs::write(
        &path,
        r#"[__meta__]
schema_version = 1

["aristos:clamp_zero"]
last_match_text_hash = "blake3:test"
canon_fetched_at = "2026-05-24T00:00:00Z"

[["aristos:clamp_zero".accepted_matches]]
canon_id = "clamp_zero"
version = "v0.1.0"
canonical_text = "Negative inputs clamp to zero."
canon_version = "v0.2.0"
confidence = 0.95
prefix_tier = "aristos:"
accepted_at = "2026-05-24T00:00:00Z"
bound_at = "2026-05-24T00:00:00Z"
"#,
    )
    .unwrap();
    output(root, &["stamp", "--skip-canon"]);
    let show = || -> Value {
        serde_json::from_str(&output(root, &["show", "aristos:clamp_zero", "--json"])).unwrap()
    };
    assert!(show()["linked"].as_str().unwrap().starts_with("arta_"));
    fs::remove_file(path).unwrap();
    assert!(show().get("linked").is_none());

    // Stamp diagnoses orphaned bindings. An unchanged snapshot must not
    // repeat that warning on every subsequent read.
    cli(root)
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains("binding orphaned"));
    cli(root)
        .args(["list", "--json"])
        .assert()
        .success()
        .stderr("");
}

#[test]
fn deleting_the_last_source_empties_the_list() {
    let dir = verified();
    let root = dir.path();
    fs::remove_file(root.join("clamp.c")).unwrap();
    let before = tree(root);
    assert_eq!(list(root), json!([]));
    assert_eq!(tree(root), before);
}

#[test]
fn changing_a_ground_outside_the_source_walk_invalidates_the_proof() {
    let dir = verified();
    let root = dir.path();
    fs::write(root.join("evidence.txt"), "Negatives return one.\n").unwrap();
    assert_eq!(list(root)[0]["status"], "stale");
}

#[test]
fn deleting_only_the_proof_clears_verification() {
    let dir = verified();
    let root = dir.path();
    fs::remove_file(root.join(".aristo/proofs/clamp_zero.proof")).unwrap();
    assert_eq!(list(root)[0]["status"], "unknown");
}

#[test]
fn fresh_absent_and_corrupt_cache_give_identical_answers() {
    let dir = verified();
    let root = dir.path();
    let path = root.join(".aristo/index.toml");
    let answers = || [output(root, &["list", "--json"]), output(root, &["status"])];
    let expected = answers();
    let wrong = fs::read_to_string(&path)
        .unwrap()
        .replace("clamp_zero", "wrong_id");
    fs::write(&path, wrong).unwrap();
    assert_eq!(answers(), expected);
    fs::remove_file(&path).unwrap();
    assert_eq!(answers(), expected);
    assert_eq!(output(root, &["statusline"]), "");
    assert!(!path.exists());
    fs::write(path, "[broken").unwrap();
    assert_eq!(output(root, &["statusline"]), "");
    let before = tree(root);
    assert_eq!(answers(), expected);
    assert_eq!(tree(root), before);
}

#[test]
fn statusline_labels_the_cached_counts_without_a_green_success_signal() {
    let dir = verified();
    let root = dir.path();
    fs::remove_file(root.join("clamp.c")).unwrap();
    let before = tree(root);
    let bar = output(root, &["statusline"]);
    assert!(
        bar.contains("cached") && bar.contains("1/1 verified"),
        "{bar}"
    );
    assert!(!bar.contains("\x1b[32m"));
    assert_eq!(tree(root), before);
}
