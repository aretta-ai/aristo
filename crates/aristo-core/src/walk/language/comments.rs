//! Comment languages supply a grammar and map syntax nodes to covered regions.
//! Selection, diagnostics, ordering and hashing belong to the walk.

use crate::index::CoveredRegion;
use crate::walk::extract::{make_annotation, AnnotationForm, ExtractedAnnotation};
use crate::walk::fs::SourceError;
use crate::walk::{directive, names};
use tree_sitter::{Language, Node, Parser};

pub(super) type Target<'t> = (String, CoveredRegion, Node<'t>);
pub(super) type Resolve<'a> = dyn for<'t> Fn(Node<'t>, &str) -> Option<Target<'t>> + 'a;

/// A printed site is not an overload key. All spellings must agree on
/// one identity before a definition can take precedence over a signature.
pub(super) struct Selector {
    pub normalize: fn(&str) -> String,
    pub identify: fn(Node, &str, &str) -> (String, Vec<String>),
    pub unavailable: fn(Node, &str) -> Option<String>,
}

pub(super) const EXACT: Selector = Selector {
    normalize: str::to_owned,
    unavailable: |_, _| None,
    identify: exact,
};

pub(super) fn exact(_: Node, name: &str, _: &str) -> (String, Vec<String>) {
    (name.to_owned(), vec![name.to_owned()])
}

pub(super) fn extract(
    source: &str,
    language: &'static str,
    grammar: Language,
    style: directive::Style,
    adjacent: for<'t> fn(Node<'t>, Node<'t>, &str) -> Option<Node<'t>>,
    resolve: &Resolve<'_>,
    selector: &Selector,
) -> Result<Vec<ExtractedAnnotation>, SourceError> {
    if !source.contains(directive::DIRECTIVE_MARKER) {
        return Ok(Vec::new());
    }
    let error = |reason: String| {
        SourceError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("source did not parse as {language}: {reason}"),
        ))
    };
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .map_err(|e| error(e.to_string()))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| error("no parse tree".into()))?;
    let root = tree.root_node();
    if style == directive::Style::C {
        if let Some(line) = crate::walk::extract_c::macro_directive(root, source, &mut parser) {
            return Err(error(format!(
                "line {line}: @aristo directive inside a macro definition"
            )));
        }
    }
    let mut rows = Vec::new();
    let mut index = None;
    for directive in directive::directives(root, source, style) {
        let d = directive.map_err(error)?;
        let fail = |reason: &str| error(format!("line {}: {reason}", d.line));
        let target = if let Some(site) = &d.site {
            let (names, aliases) =
                index.get_or_insert_with(|| selectors(root, source, resolve, selector));
            let spelling = (selector.normalize)(site);
            let key = names::lookup(aliases, &spelling, d.line).map_err(error)?;
            *names::lookup(names, key, d.line)
                .map_err(|_| fail(&format!("ambiguous @aristo site '{site}'")))?
        } else {
            adjacent(d.first, d.adjacent().map_err(error)?, source)
                .ok_or_else(|| fail("detached or invalid @aristo target"))?
        };
        if target.has_error()
            || std::iter::successors(Some(target), Node::parent).any(|n| n.is_error())
        {
            return Err(fail("syntax error in @aristo target"));
        }
        let (site, region, body) =
            resolve(target, source).ok_or_else(|| fail("unsupported @aristo target"))?;
        let end = directive::code_end(body).ok_or_else(|| fail("empty body"))?;
        let text = source
            .get(body.start_byte()..end)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| fail("invalid body range"))?;
        let form = if region == CoveredRegion::Statement {
            AnnotationForm::Statement
        } else {
            AnnotationForm::Attribute
        };
        rows.push(make_annotation(
            d.kind,
            form,
            d.args,
            &site,
            d.line,
            region,
            text.to_owned(),
        ));
    }
    if let Some(line) = directive::hidden(root, source, &rows, style) {
        return Err(error(format!(
            "line {line}: @aristo directive hidden by a syntax error"
        )));
    }
    Ok(rows)
}

fn selectors<'t>(
    root: Node<'t>,
    source: &str,
    resolve: &Resolve<'_>,
    selector: &Selector,
) -> (names::Index<Node<'t>>, names::Index<String>) {
    let mut aliases = names::Index::new();
    let mut index = names::Index::new();
    for node in directive::nodes(root) {
        if let Some(name) = (selector.unavailable)(node, source) {
            names::reject(&mut aliases, name);
        }
        let Some((site, region, body)) = resolve(node, source) else {
            continue;
        };
        if region == CoveredRegion::Statement {
            continue;
        }
        if let Some((_, name)) = site.split_once(' ') {
            let declaration = region == CoveredRegion::Function
                && body.start_byte() <= node.start_byte()
                && body.end_byte() >= node.end_byte();
            let (key, spellings) = (selector.identify)(node, name, source);
            for spelling in spellings {
                names::record(
                    &mut aliases,
                    (selector.normalize)(&spelling),
                    false,
                    key.clone(),
                );
            }
            names::record(&mut index, key, declaration, node);
        }
    }
    (index, aliases)
}
