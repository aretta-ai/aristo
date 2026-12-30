//! `aristo lang` — imperative integration tests for the surfaces trycmd
//! doesn't easily exercise (the `--file` flag's per-extension dispatch).

use assert_cmd::Command;
use predicates::str::contains;
use std::path::Path;

fn aristo_in(dir: &Path) -> Command {
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(dir);
    cmd
}

#[test]
fn file_flag_with_rs_extension_succeeds_with_rust_cheat_sheet() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .args(["lang", "--file", "src/lib.rs"])
        .assert()
        .success()
        .stdout(contains("Detected language: Rust"))
        .stdout(contains("aristo::intent_stmt!"));
}

#[test]
fn file_flag_with_unsupported_extension_errors_with_planned_list() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .args(["lang", "--file", "scripts/setup.py"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("Cannot detect a supported language"))
        .stderr(contains("scripts/setup.py"))
        .stderr(contains("Aristo supports: Rust, C, TypeScript/JavaScript."))
        .stderr(contains("Planned: Python, Go."));
}

#[test]
fn file_without_an_extension_reports_the_requested_path() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .args(["lang", "--file", "scripts/setup"])
        .assert()
        .code(2)
        .stderr(contains("scripts/setup"))
        .stderr(contains("Aristo supports: Rust, C, TypeScript/JavaScript."));
}

#[test]
fn file_help_lists_supported_languages_and_extensions() {
    let tmp = tempfile::tempdir().unwrap();
    let help = aristo_in(tmp.path())
        .args(["lang", "--help"])
        .assert()
        .success()
        .stdout(contains("Rust (.rs), C (.c, .h), "))
        .stdout(contains(", or "))
        .stdout(contains("TypeScript/JavaScript"));
    let text = String::from_utf8_lossy(&help.get_output().stdout);
    for ext in [".ts", ".mts", ".cts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"] {
        assert!(text.contains(ext), "missing {ext} in {text}");
    }
}

#[test]
fn c_selector_example_names_a_real_definition() {
    let tmp = tempfile::tempdir().unwrap();
    let help = aristo_in(tmp.path())
        .args(["lang", "--file", "example.c"])
        .assert()
        .success();
    let sheet = std::str::from_utf8(&help.get_output().stdout).unwrap();
    let (_, section) = sheet.split_once("## Explicit target").unwrap();
    let example = section
        .lines()
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .collect::<Vec<_>>()
        .join("\n");
    let rows = aristo_core::walk::extract_from_c_source(&example).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].site, "fn do_read");
}

#[test]
fn typescript_cheat_sheet_examples_work_together_as_source() {
    let tmp = tempfile::tempdir().unwrap();
    let help = aristo_in(tmp.path())
        .args(["lang", "--file", "example.ts"])
        .assert()
        .success();
    let sheet = std::str::from_utf8(&help.get_output().stdout).unwrap();
    // The indented examples before the target table are copyable code.
    let (examples, _) = sheet.split_once("## Targets").unwrap();
    let source = examples
        .lines()
        .filter(|line| line.starts_with("  ") || line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");

    std::fs::write(tmp.path().join("aristo.toml"), "").unwrap();
    std::fs::write(tmp.path().join("example.ts"), source).unwrap();
    aristo_in(tmp.path())
        .arg("list")
        .assert()
        .success()
        .stdout(contains("4 annotations  (3 intent / 1 assume)"));
}

#[test]
fn no_args_in_dir_with_cargo_toml_succeeds() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("Cargo.toml"),
        "[package]\nname = \"x\"\nversion = \"0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    aristo_in(tmp.path())
        .arg("lang")
        .assert()
        .success()
        .stdout(contains("Detected language: Rust"))
        .stdout(contains("Cargo.toml"));
}

#[test]
fn no_args_in_dir_without_cargo_toml_errors() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .arg("lang")
        .assert()
        .failure()
        .code(2)
        .stderr(contains("Cannot detect a supported language"));
}

#[test]
fn cheat_sheet_uses_intent_stmt_not_intent_bang() {
    // Regression guard: the cheat sheet must reference the macro names we
    // actually export. Slice 6 ships `intent_stmt!`, NOT `intent!` (E0428
    // forces distinct names per kind).
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("Cargo.toml"), "").unwrap();
    let out = aristo_in(tmp.path()).arg("lang").output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("aristo::intent_stmt!"),
        "cheat sheet must reference intent_stmt! (the actual exported name); got:\n{stdout}"
    );
    assert!(
        !stdout.contains("aristo::intent!("),
        "cheat sheet must NOT reference intent!() (that name is reserved \
         for the attribute form per E0428); got:\n{stdout}"
    );
}

#[test]
fn file_flag_with_c_extension_succeeds_with_c_cheat_sheet() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .args(["lang", "--file", "src/db.c"])
        .assert()
        .success()
        .stdout(contains("Detected language: C"))
        .stdout(contains("// @aristo intent("))
        .stdout(contains("site = \"do_read\""));
}

#[test]
fn file_flag_with_h_extension_is_c() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path())
        .args(["lang", "--file", "include/api.h"])
        .assert()
        .success()
        .stdout(contains("Detected language: C"));
}

#[test]
fn no_args_in_dir_with_makefile_detects_c() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("Makefile"), "all:\n\techo hi\n").unwrap();
    aristo_in(tmp.path())
        .arg("lang")
        .assert()
        .success()
        .stdout(contains("Detected language: C (from Makefile)"));
}

#[test]
fn no_args_in_dir_with_only_a_c_file_detects_c() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("main.c"), "int main(void){return 0;}\n").unwrap();
    aristo_in(tmp.path())
        .arg("lang")
        .assert()
        .success()
        .stdout(contains("Detected language: C (from main.c)"));
}

#[test]
fn cargo_toml_wins_over_c_files_in_a_mixed_dir() {
    // A polyglot repo root with both a Cargo.toml and C sources resolves to
    // Rust — Cargo.toml is checked first. (`--file` picks per-file language.)
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("Cargo.toml"), "").unwrap();
    std::fs::write(tmp.path().join("shim.c"), "int shim(void){return 0;}\n").unwrap();
    aristo_in(tmp.path())
        .arg("lang")
        .assert()
        .success()
        .stdout(contains("Detected language: Rust"));
}

#[test]
fn all_registered_extensions_have_syntax_help() {
    let tmp = tempfile::tempdir().unwrap();
    let help = aristo_in(tmp.path())
        .args(["lang", "--help"])
        .assert()
        .success();
    let help = String::from_utf8_lossy(&help.get_output().stdout);
    for language in aristo_core::walk::language::LANGUAGES {
        for extension in language.extensions {
            assert!(help.contains(&format!(".{extension}")), "{help}");
            aristo_in(tmp.path())
                .args(["lang", "--file", &format!("example.{extension}")])
                .assert()
                .success()
                .stdout(contains(format!(
                    "# Aristo annotation syntax — {}",
                    language.name
                )));
        }
    }
}
