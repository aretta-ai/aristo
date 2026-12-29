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
//! The parse tree supplies both the comment stream and exact target byte
//! ranges. Ordinary attachment needs only the comment's immediate context;
//! the primary path indexes names only for explicit selectors. For a
//! rejected target overlapping a syntax error, an independent Oxc parse
//! may supply the entire result, but only if it reports no diagnostics.

mod directive;
mod names;
mod oxc_fallback;
mod statements;
mod targets;

use tree_sitter::{Node, Parser};

use crate::index::CoveredRegion;
use crate::walk::extract::{make_annotation, AnnotationForm, ExtractError, ExtractedAnnotation};
use targets::Target;

#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;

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

/// Every directive carries this marker. Source without it holds no annotation.
pub(super) const DIRECTIVE_MARKER: &str = "@aristo";

/// Parse one TypeScript / JavaScript source string and return every Aristo
/// directive annotation in it, in source order.
#[aristo::intent(
    "Annotations follow directive order, not target order. A named target \
     elsewhere in the file never moves a claim past its neighbours.",
    verify = "test",
    id = "ts_annotations_follow_directive_order"
)]
pub fn extract_from_ts_source(
    source: &str,
    dialect: TsDialect,
) -> Result<Vec<ExtractedAnnotation>, ExtractError> {
    if !source.contains(DIRECTIVE_MARKER) {
        return Ok(Vec::new());
    }
    let (mut parser, tree) = parse_source(source, dialect)?;
    let root = tree.root_node();
    let found = primary(root, source, &mut parser, |failed, line| {
        oxc_fallback::extract(root, failed, source, dialect, line)
    })?;
    unhidden(root, source, dialect, found).map(|found| found.rows)
}

#[aristo::intent(
    "A syntax error never removes a claim without an error. When the \
     recovered tree has no comment on a line that spells a directive, only \
     a clean parse of the whole file may say that the line is not one.",
    verify = "test",
    id = "ts_syntax_errors_never_hide_a_directive"
)]
fn unhidden(
    root: Node,
    source: &str,
    dialect: TsDialect,
    found: Annotations,
) -> Result<Annotations, ExtractError> {
    if !root.has_error() {
        return Ok(found);
    }
    // Rows are in directive order, so their lines only grow.
    let seen = |line| found.rows.binary_search_by_key(&line, |a| a.line).is_ok();
    match directive::spelled(source).find(|line| !seen(*line)) {
        None => Ok(found),
        Some(line) => oxc_fallback::resolve(root, source, dialect)
            .unwrap_or_else(|| Err(error(line, "@aristo directive hidden by a syntax error"))),
    }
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

#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Annotations {
    rows: Vec<ExtractedAnnotation>,
    #[cfg(test)]
    bodies: Vec<String>,
}

impl Annotations {
    fn push<N>(
        &mut self,
        d: directive::Directive<N>,
        form: AnnotationForm,
        site: &str,
        region: CoveredRegion,
        body: &str,
    ) {
        #[cfg(test)]
        self.bodies.push(body.to_owned());
        self.rows.push(make_annotation(
            d.kind,
            form,
            d.args,
            site,
            d.line,
            region,
            body.to_owned(),
        ));
    }
}

fn primary<'t>(
    root: Node<'t>,
    source: &str,
    parser: &mut Parser,
    fallback: impl Fn(Node<'t>, usize) -> Option<Result<Annotations, ExtractError>>,
) -> Result<Annotations, ExtractError> {
    let mut found = Annotations::default();
    let mut names = None;
    let mut consumed = 0;
    for node in nodes(root).filter(|n| n.kind() == "comment") {
        if node.start_byte() < consumed {
            continue;
        }
        let Some(directive) = directive::parse(node, source)? else {
            continue;
        };
        let line = directive.line;
        consumed = directive.last.end_byte();
        let retry =
            |failed, reason| fallback(failed, line).unwrap_or_else(|| Err(error(line, reason)));
        let target = if let Some(site) = &directive.site {
            let index = names.get_or_insert_with(|| names::index(root, source));
            names::lookup(index, site, line)?.clone()
        } else {
            let next = directive.adjacent()?;
            let Some(target) = statements::adjacent(next, source) else {
                return retry(next, "no supported @aristo target");
            };
            target
        };
        let Some(body) = covered_bytes(&target, source, parser) else {
            return retry(target.declaration, "syntax error in @aristo target");
        };
        found.push(directive, target.form, &target.site, target.region, body);
    }
    Ok(found)
}

fn error(line: usize, reason: impl std::fmt::Display) -> ExtractError {
    ExtractError::TsParse(format!("line {line}: {reason}"))
}

fn text<'s>(node: Node, source: &'s str) -> Option<&'s str> {
    source.get(node.byte_range())
}

#[aristo::intent(
    "A syntax error invalidates a claim only when the error encloses or \
     falls within its target. Rejecting an entire recovered file would \
     hide claims on intact declarations.",
    verify = "test",
    id = "ts_syntax_errors_are_local_to_target"
)]
fn covered_bytes<'s>(target: &Target, source: &'s str, parser: &mut Parser) -> Option<&'s str> {
    let node = target.declaration;
    if std::iter::successors(Some(node), Node::parent).any(|n| n.is_error()) {
        return None;
    }
    if node.has_error() {
        targets::validate_after_decorators(target, source, parser)?;
    }
    let start = target.body.start_byte();
    let mut end = code_end(target.body)?;
    // The grammar models a bodiless ambient module's terminating
    // semicolon as a separate empty statement, unlike a function's.
    if node.kind() == "ambient_declaration"
        && target.form == AnnotationForm::Statement
        && node
            .named_child(0)
            .is_some_and(|n| n.kind() == "module" && n.child_by_field_name("body").is_none())
    {
        if let Some(semi) = node
            .next_sibling()
            .filter(|n| n.kind() == "empty_statement")
        {
            end = semi.end_byte();
        }
    }
    source.get(start..end)
}

#[aristo::intent(
    "A trailing comment outside the final token never affects the body \
     hash, even when the parser includes it in a block's byte range. \
     Comments between the body's tokens remain verbatim.",
    verify = "test",
    id = "ts_body_ends_at_last_code_token"
)]
fn code_end(mut node: Node) -> Option<usize> {
    while let Some(last) = node.child_count().checked_sub(1) {
        node = node.child(last)?;
        while node.kind() == "comment" {
            node = node.prev_sibling()?;
        }
    }
    Some(node.end_byte())
}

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
