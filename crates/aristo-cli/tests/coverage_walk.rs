//! One verified function makes a stray module observable: score 0.60 → 0.30.
use std::fs;
use std::path::Path;

use assert_cmd::Command;
use serde_json::Value;
use tempfile::TempDir;

fn cli(root: &Path, args: &[&str]) -> String {
    let result = Command::cargo_bin("aristo")
        .unwrap()
        .current_dir(root)
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("home"))
        .env("ARISTO_NO_UPDATE_NOTIFIER", "1")
        .env_remove("ARETTA_TOKEN")
        .args(args)
        .assert()
        .success();
    String::from_utf8(result.get_output().stdout.clone()).unwrap()
}

fn verified_project() -> TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join(".aristo/proofs")).unwrap();
    fs::write(root.join("aristo.toml"), "").unwrap();
    fs::write(
        root.join("index.ts"),
        "// @aristo intent(\"Always returns one.\", verify = \"neural\", id = \"one\")\nexport function one() { return 1; }",
    ).unwrap();
    let entry: Value = serde_json::from_str(&cli(root, &["show", "one", "--json"])).unwrap();
    fs::write(
        root.join(".aristo/proofs/one.proof"),
        format!(
            r#"[verdict]
type = "verified"
method = "neural"
produced_at_text_hash = {}
produced_at_body_hash = {}
produced_by = "test@0"
attempts = 1
property_kind = "invariant"

[verified.proof]
conclusion = "Always returns one."

[[verified.proof.steps]]
path = "0"
claim = "The only return expression is the literal one."
relation_to_parent = "decomposes"
grounds = [{{ kind = "composition", reason = "Single return." }}]
"#,
            entry["text_hash"], entry["body_hash"]
        ),
    )
    .unwrap();
    tmp
}

fn assert_adept(root: &Path) {
    let metrics: Value = serde_json::from_str(&cli(root, &["metrics", "--json"])).unwrap();
    assert_eq!(metrics["verified_clean"], 1);
    assert_eq!(metrics["visible_score"], 0.6);
    assert_eq!(metrics["tier"], "adept");
    assert!(cli(root, &["status"]).contains("0.600  (visible)"));
    assert!(cli(root, &["badge", "--out", "tier.svg"]).contains("score=0.60, tier=Adept"));
    assert!(cli(root, &["nudge"]).contains("score 0.60 (Adept)"));
    cli(root, &["nudge", "--event", "session-start"]);
    let state = fs::read_to_string(root.join(".aristo/nudge-state.toml")).unwrap();
    let state: toml::Value = toml::from_str(&state).unwrap();
    assert_eq!(state["baseline"]["score"].as_float(), Some(0.6));
    assert_eq!(state["baseline"]["tier"].as_str(), Some("Adept"));
}

#[test]
fn configured_exclusions_apply_to_every_score_surface() {
    let tmp = verified_project();
    let root = tmp.path();
    fs::create_dir(root.join("generated")).unwrap();
    fs::write(root.join("generated/client.js"), "function generated() {}").unwrap();
    let metrics: Value = serde_json::from_str(&cli(root, &["metrics", "--json"])).unwrap();
    assert_eq!(metrics["visible_score"], 0.3);
    fs::write(
        root.join("aristo.toml"),
        "[index]\nexclude = [\"**/generated/**\"]\n",
    )
    .unwrap();
    assert_adept(root);
    // Excluded Rust fixtures must not reach syn, even in mixed projects.
    fs::write(root.join("generated/broken.rs"), "fn broken(").unwrap();
    assert_adept(root);
}

#[test]
fn installing_pi_never_changes_the_project_score() {
    let tmp = verified_project();
    let root = tmp.path();
    assert_adept(root);
    cli(root, &["install-skills", "--agent", "pi"]);
    assert!(root.join(".pi/extensions/aristo.ts").is_file());
    assert_adept(root);
}
