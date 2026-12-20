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

mod directive;
mod statements;
mod targets;

use tree_sitter::{Node, Parser};

use crate::index::CoveredRegion;
use crate::walk::extract::{make_annotation, AnnotationForm, ExtractError, ExtractedAnnotation};
use targets::Target;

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

/// Parse one TypeScript / JavaScript source string and return every Aristo
/// directive annotation in it, in source order.
pub fn extract_from_ts_source(
    source: &str,
    dialect: TsDialect,
) -> Result<Vec<ExtractedAnnotation>, ExtractError> {
    if !source.contains("@aristo") {
        return Ok(Vec::new());
    }
    let (_, tree) = parse_source(source, dialect)?;
    let root = tree.root_node();
    let mut found = Annotations::default();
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
        if directive.site.is_some() {
            return Err(error(line, "unknown @aristo site"));
        }
        let target = statements::adjacent(directive.adjacent()?, source)
            .ok_or_else(|| error(line, "no supported @aristo target"))?;
        let body = (!target.declaration.has_error())
            .then(|| covered_bytes(&target, source))
            .flatten()
            .ok_or_else(|| error(line, "syntax error in @aristo target"))?;
        found.push(directive, target.form, &target.site, target.region, body);
    }
    Ok(found.rows)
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

fn error(line: usize, reason: impl std::fmt::Display) -> ExtractError {
    ExtractError::TsParse(format!("line {line}: {reason}"))
}

fn text<'s>(node: Node, source: &'s str) -> Option<&'s str> {
    source.get(node.byte_range())
}

fn covered_bytes<'s>(target: &Target, source: &'s str) -> Option<&'s str> {
    let node = target.declaration;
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
