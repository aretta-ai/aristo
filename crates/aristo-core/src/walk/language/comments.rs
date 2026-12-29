//! Comment languages supply a grammar and map syntax nodes to covered regions.
//! Selection, diagnostics, ordering and hashing belong to the walk.

use crate::index::CoveredRegion;
use crate::walk::extract::{make_annotation, AnnotationForm, ExtractedAnnotation};
use crate::walk::fs::SourceError;
use crate::walk::{directive, names};
use tree_sitter::{Language, Node, Parser};

pub(super) type Target<'t> = (String, CoveredRegion, Node<'t>);
type Resolve<'a> = dyn for<'t> Fn(Node<'t>, &str) -> Option<Target<'t>> + 'a;

pub(super) fn extract(
    source: &str,
    language: &'static str,
    grammar: Language,
    resolve: &Resolve<'_>,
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
    let mut rows = Vec::new();
    let mut index = None;
    for directive in directive::directives(root, source) {
        let d = directive.map_err(error)?;
        let fail = |reason: &str| error(format!("line {}: {reason}", d.line));
        let target = if let Some(site) = &d.site {
            let (names, aliases) = index.get_or_insert_with(|| selectors(root, source, resolve));
            let key = if aliases.contains_key(site) {
                names::lookup(aliases, site, d.line).map_err(error)?
            } else {
                site
            };
            *names::lookup(names, key, d.line).map_err(error)?
        } else {
            d.adjacent().map_err(error)?
        };
        if target.has_error()
            || std::iter::successors(Some(target), Node::parent).any(|n| n.is_error())
        {
            return Err(fail("syntax error in @aristo target"));
        }
        let (site, region, body) =
            resolve(target, source).ok_or_else(|| fail("unsupported @aristo target"))?;
        let text = source
            .get(body.byte_range())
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
    if let Some(line) = directive::hidden(root, source, &rows) {
        return Err(error(format!(
            "line {line}: @aristo directive hidden by a syntax error"
        )));
    }
    Ok(rows)
}

/// Drop the final parameter list only. A tuple can introduce nested
/// parentheses, and a local function's enclosing signature is part of its name.
fn bare_site(name: &str) -> Option<&str> {
    let mut nested = 0;
    for (offset, ch) in name.strip_suffix(')')?.char_indices().rev() {
        match ch {
            ')' => nested += 1,
            '(' if nested == 0 => return Some(&name[..offset]),
            '(' => nested -= 1,
            _ => {}
        }
    }
    None
}

fn selectors<'t>(
    root: Node<'t>,
    source: &str,
    resolve: &Resolve<'_>,
) -> (names::Index<Node<'t>>, names::Index<String>) {
    let mut aliases = names::Index::new();
    let mut index = names::Index::new();
    for node in directive::nodes(root) {
        let Some((site, region, body)) = resolve(node, source) else {
            continue;
        };
        if region == CoveredRegion::Statement {
            continue;
        }
        if let Some((_, name)) = site.split_once(' ') {
            let signature = region == CoveredRegion::Function && node == body;
            names::record(&mut index, name.to_owned(), signature, node);
            if let Some(base) = bare_site(name) {
                names::record(&mut aliases, base.to_owned(), false, name.to_owned());
            }
        }
    }
    (index, aliases)
}
