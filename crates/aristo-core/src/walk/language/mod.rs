//! One owner per source extension. Dialects of a language share its
//! display name and coverage policy, but may use different grammars.

use super::count::{skip_ts_file, ts_function_body};
use super::{extract_from_c_source, extract_from_source, extract_from_ts_source};
use super::{ExtractError, ExtractedAnnotation, TsDialect};
use std::path::Path;
use tree_sitter::Node;

pub struct SourceLanguage {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub(super) extract: fn(&str) -> Result<Vec<ExtractedAnnotation>, ExtractError>,
    pub(super) strict_utf8: bool,
    pub(super) counter: Counter,
}

pub(super) enum Counter {
    Rust,
    None,
    Tree {
        grammar: fn() -> tree_sitter::Language,
        body: fn(Node) -> Option<Node>,
        skip: fn(&Path) -> bool,
    },
}

const fn typescript(dialect: TsDialect) -> SourceLanguage {
    SourceLanguage {
        name: "TypeScript",
        extensions: dialect.extensions(),
        extract: match dialect {
            TsDialect::TypeScript => |s| extract_from_ts_source(s, TsDialect::TypeScript),
            TsDialect::Tsx => |s| extract_from_ts_source(s, TsDialect::Tsx),
        },
        strict_utf8: false,
        counter: Counter::Tree {
            grammar: match dialect {
                TsDialect::TypeScript => || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                TsDialect::Tsx => || tree_sitter_typescript::LANGUAGE_TSX.into(),
            },
            body: ts_function_body,
            skip: skip_ts_file,
        },
    }
}

pub static LANGUAGES: &[SourceLanguage] = &[
    SourceLanguage {
        name: "Rust",
        extensions: &["rs"],
        extract: extract_from_source,
        strict_utf8: true,
        counter: Counter::Rust,
    },
    typescript(TsDialect::TypeScript),
    typescript(TsDialect::Tsx),
    SourceLanguage {
        name: "C",
        extensions: &["c", "h"],
        extract: extract_from_c_source,
        strict_utf8: true,
        counter: Counter::None,
    },
];

#[aristo::intent(
    "The annotation walk and freshness preflight recognize exactly the same \
     source extensions. Headers are C; all TypeScript and JavaScript dialects \
     participate in drift detection even before their first annotation.",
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
