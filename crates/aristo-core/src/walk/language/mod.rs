//! One owner per source extension. Dialects of a language share its
//! display name and coverage policy, but may use different grammars.

mod comments;
mod cpp;
mod csharp;
mod go;
mod python;

use super::count::{skip_ts_file, ts_function_body};
use super::fs::SourceError;
use super::{extract_from_c_source, extract_from_source, extract_from_ts_source};
use super::{ExtractedAnnotation, TsDialect};
use std::path::Path;
use tree_sitter::Node;

/// The established CLI sheets stay at their original location; new
/// comment grammars carry their examples with the parser.
#[derive(Clone, Copy)]
pub enum Syntax {
    Rust,
    C,
    TypeScript,
    Inline(&'static str),
}

pub struct SourceLanguage {
    pub name: &'static str,
    pub syntax: Syntax,
    pub build_output: &'static [&'static str],
    manifest: fn(&Path) -> Option<String>,
    infer_from_source: bool,
    ignored_dirs: &'static [&'static str],
    pub extensions: &'static [&'static str],
    pub(super) extract: fn(&str) -> Result<Vec<ExtractedAnnotation>, SourceError>,
    pub(super) strict_utf8: bool,
    pub(super) counter: Counter,
}

pub(super) enum Counter {
    Rust,
    Tree {
        grammar: fn(&[u8]) -> tree_sitter::Language,
        body: fn(Node) -> Option<Node>,
        skip: fn(&Path) -> bool,
    },
}

const fn typescript(dialect: TsDialect) -> SourceLanguage {
    SourceLanguage {
        name: "TypeScript",
        syntax: Syntax::TypeScript,
        build_output: &[
            "**/dist/**",
            "**/build/**",
            "**/out/**",
            "**/.next/**",
            "**/coverage/**",
        ],
        infer_from_source: false,
        ignored_dirs: &[],
        manifest: match dialect {
            TsDialect::TypeScript => typescript_signal,
            TsDialect::Tsx => |_| None,
        },
        extensions: dialect.extensions(),
        extract: match dialect {
            TsDialect::TypeScript => {
                |s| extract_from_ts_source(s, TsDialect::TypeScript).map_err(Into::into)
            }
            TsDialect::Tsx => |s| extract_from_ts_source(s, TsDialect::Tsx).map_err(Into::into),
        },
        strict_utf8: false,
        counter: Counter::Tree {
            grammar: match dialect {
                TsDialect::TypeScript => |_| tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                TsDialect::Tsx => |_| tree_sitter_typescript::LANGUAGE_TSX.into(),
            },
            body: ts_function_body,
            skip: skip_ts_file,
        },
    }
}

/// File exclusions belong to the file's language, even in a mixed project.
pub(super) fn language_for_path(root: &Path, path: &Path) -> Option<&'static SourceLanguage> {
    let language = language_for_extension(path.extension()?.to_str())?;
    let relative = path.strip_prefix(root).unwrap_or(path);
    (!language
        .ignored_dirs
        .iter()
        .any(|dir| relative.iter().any(|part| part == *dir)))
    .then_some(language)
}

/// A project manifest outranks any loose helper file; registry order breaks ties.
pub fn detect_project(root: &Path) -> Option<(&'static SourceLanguage, String)> {
    LANGUAGES
        .iter()
        .find_map(|language| (language.manifest)(root).map(|signal| (language, signal)))
        .or_else(|| {
            // A language may have several grammars. Grammar registration
            // order must not override the lexical tie-break within a language.
            std::fs::read_dir(root)
                .ok()?
                .flatten()
                .filter_map(|entry| {
                    let dialect = language_for_path(root, &entry.path())?;
                    if !dialect.infer_from_source {
                        return None;
                    }
                    let rank = LANGUAGES.iter().position(|l| l.name == dialect.name)?;
                    let file = entry.file_name().into_string().ok()?;
                    Some(((rank, file), dialect))
                })
                .min_by(|a, b| a.0.cmp(&b.0))
                .map(|((_, file), dialect)| (dialect, file))
        })
}

/// The first root file in lexical order, independently of read_dir order.
fn root_file(root: &Path, extensions: &[&str]) -> Option<String> {
    std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|ext| extensions.contains(&ext))
        })
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .min()
}

fn typescript_signal(cwd: &Path) -> Option<String> {
    if cwd.join("tsconfig.json").is_file() {
        return Some("tsconfig.json".into());
    }
    // A package manifest alone might just configure tooling.
    if cwd.join("package.json").is_file()
        && super::walk_for_freshness(cwd).ok()?.iter().any(|path| {
            path.extension()
                .and_then(|s| s.to_str())
                .and_then(TsDialect::for_extension)
                .is_some()
        })
    {
        return Some("package.json".into());
    }
    None
}

fn c_signal(root: &Path) -> Option<String> {
    [
        "CMakeLists.txt",
        "Makefile",
        "GNUmakefile",
        "meson.build",
        "configure.ac",
        "compile_commands.json",
    ]
    .into_iter()
    .find(|name| root.join(name).is_file())
    .map(String::from)
}

fn c_function_body(node: Node) -> Option<Node> {
    if node.kind() != "function_definition" {
        return None;
    }
    node.child_by_field_name("body")
        .filter(|b| b.kind() == "compound_statement")
}

const C_EXTENSIONS: &[&str] = &["c"];

pub static LANGUAGES: &[SourceLanguage] = &[
    SourceLanguage {
        name: "Rust",
        syntax: Syntax::Rust,
        build_output: &[],
        infer_from_source: false,
        ignored_dirs: &[],
        manifest: |root| {
            let manifest = root.join("Cargo.toml");
            manifest
                .is_file()
                .then(|| format!("Cargo.toml at {}", manifest.display()))
        },
        extensions: &["rs"],
        extract: |s| extract_from_source(s).map_err(Into::into),
        strict_utf8: true,
        counter: Counter::Rust,
    },
    typescript(TsDialect::TypeScript),
    typescript(TsDialect::Tsx),
    csharp::LANGUAGE,
    python::LANGUAGE,
    python::STUB,
    go::LANGUAGE,
    cpp::LANGUAGE,
    SourceLanguage {
        name: "C",
        syntax: Syntax::C,
        build_output: &[],
        extensions: C_EXTENSIONS,
        infer_from_source: true,
        ignored_dirs: &[],
        manifest: c_signal,
        extract: |s| extract_from_c_source(s).map_err(Into::into),
        strict_utf8: true,
        counter: Counter::Tree {
            grammar: |_| tree_sitter_c::LANGUAGE.into(),
            body: c_function_body,
            skip: |_| false,
        },
    },
    cpp::HEADER,
];

#[aristo::intent(
    "The annotation walk and freshness preflight recognize exactly the same \
     source extensions. Shared .h headers keep the C label. All TypeScript and \
     JavaScript dialects participate in drift detection before their first annotation.",
    verify = "test",
    id = "source_language_extension_set_is_single_authority"
)]
pub fn language_for_extension(ext: Option<&str>) -> Option<&'static SourceLanguage> {
    let ext = ext?;
    LANGUAGES
        .iter()
        .find(|language| language.extensions.contains(&ext))
}

/// A tree-sitter counter requires an indexed claim before a project pays
/// for parsing this family or includes it in the coverage denominator.
pub(crate) fn coverage_family(path: &Path) -> Option<&'static str> {
    let language = language_for_extension(path.extension()?.to_str())?;
    matches!(language.counter, Counter::Tree { .. }).then_some(language.name)
}
