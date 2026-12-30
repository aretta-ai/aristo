//! `aristo lang` — emit a syntax cheat sheet for the detected language.
//!
//! Detect projects by their manifests and sources. In polyglot repositories,
//! `--file <path>` overrides directory detection with the file's extension.

use std::path::{Path, PathBuf};

use aristo_core::walk::language::{detect_project, language_for_extension, SourceLanguage, Syntax};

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
  /** Return the next available byte. */
  int do_read(void) { return 42; }
Name a function or type in the same file, even across a documentation block.
Macros are not expanded. Name the helper itself, not a macro that calls it.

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
  Continue an open argument list on consecutive `//` lines, or use one block:
  /* @aristo intent(\"text here\", verify = \"neural\") */
  Blank lines detach a claim. Ordinary comments can intervene.
  Whitespace in the claim text is normalized when hashed.
";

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

fn syntax(language: &SourceLanguage) -> &'static str {
    match language.syntax {
        Syntax::Rust => RUST_CHEAT_SHEET,
        Syntax::C => C_CHEAT_SHEET,
        Syntax::TypeScript => TYPESCRIPT_CHEAT_SHEET,
        Syntax::Inline(text) => text,
    }
}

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
    let (lang, signal) = match file {
        Some(path) => detect_for_file(&path)?,
        None => detect_for_dir(&cwd)?,
    };
    println!("Detected language: {} (from {signal})\n", lang.name);
    print!("{}", syntax(lang));
    Ok(())
}

fn detect_for_dir(cwd: &Path) -> CliResult<(&'static SourceLanguage, String)> {
    detect_project(cwd).ok_or_else(|| unsupported_error(None))
}

fn detect_for_file(path: &Path) -> CliResult<(&'static SourceLanguage, String)> {
    let language = language_for_extension(path.extension().and_then(|s| s.to_str()))
        .ok_or_else(|| unsupported_error(Some(path)))?;
    let via = if language.name == "Rust" {
        format!("Cargo.toml at {}", path.display())
    } else {
        path.display().to_string()
    };
    Ok((language, via))
}

pub(crate) fn extension_help() -> String {
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    for language in aristo_core::walk::language::LANGUAGES {
        let extensions = language.extensions.iter().map(|ext| format!(".{ext}"));
        if let Some((_, exts)) = groups.iter_mut().find(|(name, _)| *name == language.name) {
            exts.extend(extensions);
        } else {
            groups.push((language.name, extensions.collect()));
        }
    }
    // Keep Rust first, then sort by name rather than manifest priority.
    groups.sort_by_key(|&(name, _)| (name != "Rust", name));
    let labels = groups
        .into_iter()
        .map(|(name, extensions)| {
            let label = if name == "TypeScript" {
                "TypeScript/JavaScript"
            } else {
                name
            };
            format!("{label} ({})", extensions.join(", "))
        })
        .collect::<Vec<_>>();
    let (last, rest) = labels.split_last().expect("registered source languages");
    format!("Detect by file extension: {}, or {last}", rest.join(", "))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn syntax_help_names_every_registered_source_family() {
        for language in aristo_core::walk::language::LANGUAGES {
            let heading = format!("# Aristo annotation syntax — {}", language.name);
            assert!(syntax(language).starts_with(&heading), "{heading}");
        }
    }

    #[test]
    fn ts_file_detection_covers_both_dialects() {
        for ext in ["ts", "d.ts", "mts", "cts", "tsx", "js", "jsx", "mjs", "cjs"] {
            assert!(
                matches!(
                    detect_for_file(Path::new(&format!("src/a.{ext}"))),
                    Ok((l, _)) if l.name == "TypeScript"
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
            matches!(detect_for_dir(root), Ok((l, signal)) if l.name == "TypeScript" && signal == "package.json")
        );
        fs::remove_file(root.join("package.json")).unwrap();
        fs::remove_file(root.join("src/view.jsx")).unwrap();
        fs::write(root.join("tsconfig.json"), "{}").unwrap();
        assert!(
            matches!(detect_for_dir(root), Ok((l, signal)) if l.name == "TypeScript" && signal == "tsconfig.json")
        );
        fs::write(root.join("Cargo.toml"), "").unwrap();
        assert!(matches!(detect_for_dir(root), Ok((l, _)) if l.name == "Rust"));
    }
}
