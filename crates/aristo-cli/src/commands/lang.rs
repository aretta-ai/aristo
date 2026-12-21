//! `aristo lang` — emit a syntax cheat sheet for the detected language.
//!
//! Detect projects by their manifests and sources. In polyglot repositories,
//! `--file <path>` overrides directory detection with the file's extension.

use std::path::{Path, PathBuf};

use aristo_core::walk::{walk_for_freshness, TsDialect};

use crate::{CliError, CliResult};

const RUST_CHEAT_SHEET: &str = "\
# Aristo annotation syntax — Rust

## Attribute form (preferred for fn / struct / impl / trait / mod / type / field / variant)
  #[aristo::intent(\"text here\", verify = \"test\", id = \"snake_case_id\", parent = \"other_id\")]
  fn the_thing() { ... }

## Function-like form (sub-item: before a statement / loop / block)
  aristo::intent_stmt!(\"text here\", verify = \"test\");
  for item in items { ... }

## Assume (no verify field; states external invariants you rely on)
  #[aristo::assume(\"OS guarantee or library invariant\")]
  fn the_thing() { ... }

## Parent linkage (singular or list)
  parent = \"balance_no_duplicate_cells\"
  parent = [\"a\", \"b\"]

## Verify levels
  false      | documentation only; no check ever runs
  \"neural\"   | AI-reasoned property check
  \"test\"     | mined assertions + existing test suite
  \"full\"     | server formal proof attempt
  true       | resolves to project default in aristo.toml [verify] default_method

## Namespace prefix
  `aristos:` and `kanon:` prefixes are applied by `aristo canon accept`
  when you accept a pending canon match. NEVER write them manually.

## Cargo features (in your `Cargo.toml`)
  aristo_verify | injects mined assertions during `aristo verify --filter ...`
  aristo_check  | compile-time per-annotation validation
  aristo_doc    | rustdoc integration via include_str!
";

const C_CHEAT_SHEET: &str = "\
# Aristo annotation syntax — C

## Directive form (a `//` line comment directly above the item)
  // @aristo intent(\"text here\", verify = \"test\", id = \"snake_case_id\", parent = \"other_id\")
  int the_thing(void) { ... }

Attaches to the function / struct / union / enum on the next line, or — inside
a function body — to the statement on the next line.

## Assume (no verify field; states external invariants you rely on)
  // @aristo assume(\"OS guarantee or library invariant\")
  int the_thing(void) { ... }

## Explicit target (site = \"name\" as the FIRST argument)
  // @aristo intent(site = \"do_read\", \"text here\", verify = \"test\")
  SYSCALL_DEFINE3(read, ...) { ... }
Reaches a target adjacency can't: a macro-defined function, or one held off
from its directive by a doc-comment block. Resolves by name anywhere in the file.

## Parent linkage (singular or list)
  parent = \"balance_no_duplicate_cells\"
  parent = [\"a\", \"b\"]

## Verify levels
  false      | documentation only; no check ever runs
  \"neural\"   | AI-reasoned property check
  \"test\"     | mined assertions + existing test suite
  \"full\"     | server formal proof attempt
  true       | resolves to project default in aristo.toml [verify] default_method

## Namespace prefix
  `aristos:` and `kanon:` prefixes are applied by `aristo canon accept`
  when you accept a pending canon match. NEVER write them manually.

## Notes
  Only `//` line comments are directives (not `/* ... */`). Keep the text on one
  line; whitespace in the text is normalized when hashed.
";

const CSHARP_CHEAT_SHEET: &str = r#"# Aristo annotation syntax — C# (alpha)
class Cart {
    // @aristo assume("The quantity is initialized.")
    // @aristo intent("Empty means a quantity of zero.", verify = "neural", id = "empty_is_zero")
    bool Empty(int quantity) => quantity == 0;
}

Use consecutive // lines with no blank before the declaration or statement.
For a named target put site = "Cart.Empty(int)" before the claim text.
Use explicit stable ids for overloads. A partial type claim covers one declaration.
"#;

const TYPESCRIPT_CHEAT_SHEET: &str = r#"# Aristo annotation syntax — TypeScript

## Directive form (a `//` line comment directly above the item)
  // @aristo intent("A minute is 60 seconds.", verify = "neural", id = "minute_s", parent = "hour_s")
  export function minute() { return 60; }

## Continuation (keep writing `//` lines until the closing parenthesis)
  // @aristo intent("An hour is 3600 seconds.",
  //   verify = "neural", id = "hour_s")
  const hour = () => 60 * minute();

## Assume (no verify field; states external invariants you rely on)
  // @aristo assume("The system clock is accurate.")
  function nowMs() { return Date.now(); }

## Explicit target (site = "name" as the FIRST argument)
  // @aristo intent(site = "nowSeconds", "Rounds down to whole seconds.", verify = "neural")

  function nowSeconds() { return Math.floor(Date.now() / 1000); }
Use the name alone or a qualified member name such as "Store.read", without "fn".
File and module declarations take priority over locals. Ambiguous names are errors.

## Targets (TypeScript and JavaScript)
  function, arrow or function-valued binding  fn NAME
  anonymous default function export          fn default
  method, accessor, constructor              fn CLASS.MEMBER
  field set to an arrow or function          fn CLASS.MEMBER
  const object method or arrow property      fn NAME.KEY
  class, interface, type alias, enum          class / interface / type / enum NAME
  other class field, enum member             field NAME.MEMBER
  namespace or module with a body            mod NAME
  other const, let or var                    const NAME
  statement inside a function                enclosing function site
  other top-level statement or export list   stmt

## Parent linkage (singular or list)
  parent = "balance_no_duplicate_cells"
  parent = ["a", "b"]

## Verify levels
  false      | documentation only; no check ever runs
  "neural"   | AI-reasoned property check
  "test"     | test-based verification (not yet implemented)
  "full"     | server formal proof attempt (canon-bound claims only)
  true       | resolves to project default in aristo.toml [verify] default_method

## Notes
  No runtime package needed: directives are comments.
  Use standalone `//` lines, not block comments or JSDoc.
  Comments and decorators can intervene. A blank line breaks attachment
  unless `site` names a target elsewhere in the same file.
"#;

#[aristo::intent(
    "Each language's cheat sheet MUST match what that language's front-end \
     actually recognizes — Rust macros, C directives, or TypeScript and \
     JavaScript directives including continuations. Adding, \
     renaming, or removing a form requires updating the matching cheat sheet \
     in the same change — agents are instructed to trust this output over \
     their training data.",
    verify = "test",
    id = "lang_cheat_sheet_matches_macros"
)]
pub(crate) fn run(file: Option<PathBuf>) -> CliResult<()> {
    let cwd = std::env::current_dir()?;
    let lang = match file {
        Some(path) => detect_for_file(&path)?,
        None => detect_for_dir(&cwd)?,
    };
    emit_cheat_sheet(lang);
    Ok(())
}

pub(super) enum Lang {
    CSharp { detected_via: String },
    Rust { manifest: PathBuf },
    C { detected_via: String },
    TypeScript { detected_via: String },
}

/// C build-system manifests, checked in order for deterministic detection.
const C_MANIFESTS: &[&str] = &[
    "CMakeLists.txt",
    "Makefile",
    "GNUmakefile",
    "meson.build",
    "configure.ac",
    "compile_commands.json",
];

pub(super) fn detect_for_dir(cwd: &Path) -> CliResult<Lang> {
    let cargo_toml = cwd.join("Cargo.toml");
    if cargo_toml.is_file() {
        return Ok(Lang::Rust {
            manifest: cargo_toml,
        });
    }
    if let Some(signal) = detect_ts_dir_signal(cwd) {
        return Ok(Lang::TypeScript {
            detected_via: signal.to_string(),
        });
    }
    if let Some(signal) = detect_csharp_dir_signal(cwd) {
        return Ok(Lang::CSharp {
            detected_via: signal,
        });
    }
    if let Some(signal) = detect_c_dir_signal(cwd) {
        return Ok(Lang::C {
            detected_via: signal,
        });
    }
    Err(unsupported_error(None))
}

fn detect_csharp_dir_signal(cwd: &Path) -> Option<String> {
    std::fs::read_dir(cwd)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|s| s.to_str()),
                Some("csproj" | "sln" | "slnx" | "cs")
            ) && p.is_file()
        })
        .filter_map(|p| p.file_name()?.to_str().map(str::to_owned))
        .min()
}

fn detect_ts_dir_signal(cwd: &Path) -> Option<&'static str> {
    if cwd.join("tsconfig.json").is_file() {
        return Some("tsconfig.json");
    }
    // A package manifest alone might just configure tooling. Look for real
    // sources under the same skip set as stamp (notably not node_modules).
    if cwd.join("package.json").is_file()
        && walk_for_freshness(cwd).ok()?.iter().any(|path| {
            path.extension()
                .and_then(|s| s.to_str())
                .and_then(TsDialect::for_extension)
                .is_some()
        })
    {
        return Some("package.json");
    }
    None
}

/// Detect a C project by a build-system manifest, or — failing that — any C
/// source/header directly in the directory. Manifests are preferred so the
/// reported signal is deterministic (`read_dir` order is not).
fn detect_c_dir_signal(cwd: &Path) -> Option<String> {
    for name in C_MANIFESTS {
        if cwd.join(name).is_file() {
            return Some((*name).to_string());
        }
    }
    let mut c_files: Vec<String> = std::fs::read_dir(cwd)
        .ok()?
        .flatten()
        .filter(|e| {
            matches!(
                e.path().extension().and_then(|s| s.to_str()),
                Some("c") | Some("h")
            )
        })
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    c_files.sort(); // deterministic pick regardless of read_dir order
    c_files.into_iter().next()
}

fn detect_for_file(path: &Path) -> CliResult<Lang> {
    match path.extension().and_then(|s| s.to_str()) {
        // The manifest path is informational, so use the file's path verbatim.
        Some("rs") => Ok(Lang::Rust {
            manifest: path.to_path_buf(),
        }),
        Some("cs") => Ok(Lang::CSharp {
            detected_via: path.display().to_string(),
        }),
        Some("c") | Some("h") => Ok(Lang::C {
            detected_via: path.display().to_string(),
        }),
        Some(ext) if TsDialect::for_extension(ext).is_some() => Ok(Lang::TypeScript {
            detected_via: path.display().to_string(),
        }),
        _ => Err(unsupported_error(Some(path))),
    }
}

fn unsupported_error(file: Option<&Path>) -> CliError {
    let context = match file {
        Some(path) => format!("for `{}`", path.display()),
        None => "in this repository".to_owned(),
    };
    CliError::Other {
        message: format!(
            "Cannot detect a supported language {context}.\n       \
             Aristo supports: Rust, C, TypeScript/JavaScript.\n       \
             Planned: Python, Go."
        ),
        exit_code: 2,
    }
}

fn emit_cheat_sheet(lang: Lang) {
    match lang {
        Lang::Rust { manifest } => {
            println!(
                "Detected language: Rust (from Cargo.toml at {})",
                manifest.display()
            );
            println!();
            print!("{RUST_CHEAT_SHEET}");
        }
        Lang::CSharp { detected_via } => {
            println!("Detected language: C# (from {detected_via})");
            println!();
            print!("{CSHARP_CHEAT_SHEET}");
        }
        Lang::C { detected_via } => {
            println!("Detected language: C (from {detected_via})");
            println!();
            print!("{C_CHEAT_SHEET}");
        }
        Lang::TypeScript { detected_via } => {
            println!("Detected language: TypeScript (from {detected_via})");
            println!();
            print!("{TYPESCRIPT_CHEAT_SHEET}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn ts_file_detection_covers_both_dialects() {
        for ext in ["ts", "d.ts", "mts", "cts", "tsx", "js", "jsx", "mjs", "cjs"] {
            assert!(
                matches!(
                    detect_for_file(Path::new(&format!("src/a.{ext}"))),
                    Ok(Lang::TypeScript { .. })
                ),
                "{ext}"
            );
        }
        for ext in ["TS", "JS", "map", "json"] {
            assert!(
                detect_for_file(Path::new(&format!("src/a.{ext}"))).is_err(),
                "{ext}"
            );
        }
    }

    #[test]
    fn ts_directory_detection_requires_manifest_and_ignores_vendored_sources() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("index.js"), "").unwrap();
        assert!(detect_for_dir(root).is_err());
        fs::remove_file(root.join("index.js")).unwrap();
        fs::write(root.join("package.json"), "{}").unwrap();
        fs::create_dir(root.join("node_modules")).unwrap();
        fs::write(root.join("node_modules/lib.js"), "").unwrap();
        assert!(detect_for_dir(root).is_err());
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/view.jsx"), "").unwrap();
        assert!(
            matches!(detect_for_dir(root), Ok(Lang::TypeScript { detected_via }) if detected_via == "package.json")
        );
        fs::remove_file(root.join("package.json")).unwrap();
        fs::remove_file(root.join("src/view.jsx")).unwrap();
        fs::write(root.join("tsconfig.json"), "{}").unwrap();
        assert!(
            matches!(detect_for_dir(root), Ok(Lang::TypeScript { detected_via }) if detected_via == "tsconfig.json")
        );
        fs::write(root.join("Cargo.toml"), "").unwrap();
        assert!(matches!(detect_for_dir(root), Ok(Lang::Rust { .. })));
    }
}
