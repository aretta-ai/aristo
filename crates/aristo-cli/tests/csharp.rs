use assert_cmd::Command;
use predicates::str::contains;
use std::fs;

#[test]
fn csharp_lang_and_init_detect_a_solution_and_exclude_build_products() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cli = || {
        let mut c = Command::cargo_bin("aristo").unwrap();
        c.current_dir(root);
        c
    };
    fs::write(root.join("Shop.slnx"), "<Solution />").unwrap();
    cli()
        .arg("lang")
        .assert()
        .success()
        .stdout(contains("Detected language: C#"))
        .stdout(contains("// @aristo intent("));
    cli()
        .args(["lang", "--file", "Cart.cs"])
        .assert()
        .success()
        .stdout(contains("Detected language: C#"));
    cli().arg("init").assert().success();
    let cfg = fs::read_to_string(root.join("aristo.toml")).unwrap();
    assert!(cfg.contains("**/bin/**") && cfg.contains("**/obj/**"));
}

#[test]
fn csharp_proof_identity_survives_movement_but_not_a_body_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cli = || {
        let mut c = Command::cargo_bin("aristo").unwrap();
        c.current_dir(root);
        c
    };
    fs::write(root.join("aristo.toml"), "[telemetry]\nenabled=false\n").unwrap();
    fs::create_dir_all(root.join(".aristo/proofs")).unwrap();
    // Reuse a TS test proof for the identical claim and block bytes, never a real verdict.
    fs::write(
        root.join(".aristo/proofs/is_positive.proof"),
        include_str!("cmd/active/ts_drift_goes_stale.in/.aristo/proofs/is_positive.proof"),
    )
    .unwrap();
    let src = r#"class Checks {
// @aristo intent("Only positive values pass.", verify = "neural", id = "is_positive")
bool Positive(int value) { return value > 0; }
}"#;
    let path = root.join("Check.cs");
    fs::write(&path, src).unwrap();
    cli()
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stdout(contains("fresh: 1"));
    fs::write(&path, format!("\n{src}")).unwrap();
    cli()
        .args(["verify", "--audit"])
        .assert()
        .success()
        .stdout(contains("fresh: 1"));
    fs::write(&path, src.replace("> 0", ">= 0")).unwrap();
    cli()
        .arg("list")
        .assert()
        .success()
        .stdout(contains("is_positive"))
        .stdout(contains("status=stale"));
}
