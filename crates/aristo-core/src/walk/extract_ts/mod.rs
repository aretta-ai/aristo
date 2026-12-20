//! TypeScript / JavaScript front-end: extract Aristo comment directives from
//! `.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs` and `.cjs` source.
//!
//! Annotations ride in the same line-comment directive as C, with the same
//! argument grammar ("same shape, different skin"):
//!
//! ```text
//! // @aristo intent("returns a value within [lo, hi]", verify = "neural", id = "clamp_in_range")
//! export function clamp(value: number, lo: number, hi: number): number { /* ... */ }
//! ```
//!

#[cfg(test)]
mod directive;
#[cfg(test)]
mod targets;
use crate::walk::extract::{ExtractError, ExtractedAnnotation};
#[cfg(test)]
use tree_sitter::Node;
use tree_sitter::Parser;

/// Which tree-sitter grammar parses a file. TypeScript files use the
/// TypeScript grammar; TSX, JSX and plain JavaScript use the TSX grammar,
/// which also accepts JSX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TsDialect {
    /// `.ts`, `.mts`, `.cts` (including `.d.ts`).
    TypeScript,
    /// `.tsx`, `.js`, `.jsx`, `.mjs`, `.cjs`.
    Tsx,
}

impl TsDialect {
    /// The dialect for a file extension (without the dot, case-sensitive,
    /// matching how the walk treats `.rs`/`.c`/`.h`). `None` when the
    /// extension is not part of the TypeScript / JavaScript family.
    pub fn for_extension(ext: &str) -> Option<Self> {
        match ext {
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some(Self::Tsx),
            _ => None,
        }
    }
}

pub fn extract_from_ts_source(
    source: &str,
    dialect: TsDialect,
) -> Result<Vec<ExtractedAnnotation>, ExtractError> {
    if !source.contains("@aristo") {
        return Ok(Vec::new());
    }
    parse_source(source, dialect)?;
    Err(ExtractError::TsParse(
        "directive resolution not yet available".into(),
    ))
}

fn parse_source(
    source: &str,
    dialect: TsDialect,
) -> Result<(Parser, tree_sitter::Tree), ExtractError> {
    let language = match dialect {
        TsDialect::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        TsDialect::Tsx => tree_sitter_typescript::LANGUAGE_TSX,
    };
    let mut parser = Parser::new();
    parser
        .set_language(&language.into())
        .map_err(|e| ExtractError::TsParse(e.to_string()))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| ExtractError::TsParse("tree-sitter returned no parse tree".into()))?;
    Ok((parser, tree))
}

#[test]
fn dialect_selects_the_grammar() {
    let ts = TsDialect::for_extension("mts").unwrap();
    let jsx = TsDialect::for_extension("jsx").unwrap();
    assert_eq!(ts, TsDialect::TypeScript);
    assert_eq!(jsx, TsDialect::Tsx);
    assert!(TsDialect::for_extension("rs").is_none());
    assert!(!parse_source("const f = <T>(x: T) => x;", ts)
        .unwrap()
        .1
        .root_node()
        .has_error());
    assert!(!parse_source("const x = <p />;", jsx)
        .unwrap()
        .1
        .root_node()
        .has_error());
}

#[cfg(test)]
fn error(line: usize, reason: impl std::fmt::Display) -> ExtractError {
    ExtractError::TsParse(format!("line {line}: {reason}"))
}

#[cfg(test)]
fn text<'s>(node: Node, source: &'s str) -> Option<&'s str> {
    source.get(node.byte_range())
}

#[cfg(test)]
/// Open descent through statement and expression contexts without recursion
/// on the Rust stack. Even interpolation inside a template is out of scope.
fn nodes(root: Node) -> impl Iterator<Item = Node> {
    let mut cursor = root.walk();
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let node = cursor.node();
        if matches!(
            node.kind(),
            "template_string" | "string" | "regex" | "jsx_text"
        ) || !cursor.goto_first_child()
        {
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    done = true;
                    break;
                }
            }
        }
        Some(node)
    })
}
