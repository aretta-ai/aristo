//! C# directives: select syntax, then hand the original bytes to the common hasher.

use super::directive;
use super::extract::{make_annotation, AnnotationForm, ExtractError, ExtractedAnnotation};
use crate::index::CoveredRegion;
use tree_sitter::{Node, Parser};

/// Parse actual line comments only. No SDK, project file or build required.
pub fn extract_from_csharp_source(source: &str) -> Result<Vec<ExtractedAnnotation>, ExtractError> {
    use ExtractError::CSharpParse;
    if !source.contains("@aristo") {
        return Ok(Vec::new());
    }
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_c_sharp::LANGUAGE.into())
        .map_err(|e| CSharpParse(e.to_string()))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| CSharpParse("no parse tree".into()))?;
    let root = tree.root_node();
    let mut rows = Vec::new();
    let mut consumed = 0;
    for node in nodes(root).filter(|n| n.kind() == "comment") {
        if node.start_byte() < consumed {
            continue;
        }
        let Some(d) = directive::parse(node, source).map_err(CSharpParse)? else {
            continue;
        };
        consumed = d.last.end_byte();
        let fail = |msg: &str| CSharpParse(format!("line {}: {msg}", d.line));
        if d.site.is_some() {
            return Err(fail("use adjacency for C# claims"));
        }
        let target = d.adjacent().map_err(CSharpParse)?;
        if target.has_error()
            || std::iter::successors(Some(target), Node::parent).any(|n| n.is_error())
        {
            return Err(fail("syntax error in C# target"));
        }
        if target.kind() != "method_declaration" {
            return Err(fail("unsupported C# target"));
        }
        let name = qualified(target, source);
        let body = target.child_by_field_name("body").unwrap_or(target);
        rows.push(make_annotation(
            d.kind,
            AnnotationForm::Attribute,
            d.args,
            &format!("fn {name}"),
            d.line,
            CoveredRegion::Function,
            source[body.byte_range()].to_owned(),
        ));
    }
    Ok(rows)
}

fn qualified(node: Node, source: &str) -> String {
    let mut names = Vec::new();
    for n in std::iter::successors(Some(node), Node::parent) {
        if n.kind() == "compilation_unit" {
            // In grammar ABI 14 a file-scoped namespace is a sibling, not a parent.
            let mut c = n.walk();
            if let Some(ns) = n
                .named_children(&mut c)
                .find(|x| x.kind() == "file_scoped_namespace_declaration")
                .and_then(|x| x.child_by_field_name("name"))
            {
                names.push(source[ns.byte_range()].to_owned());
            };
        }
        let Some(name) = n.child_by_field_name("name") else {
            continue;
        };
        let mut part = source[name.byte_range()].to_owned();
        if let Some(params) = n.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            let types: Vec<_> = params
                .named_children(&mut cursor)
                .filter_map(|p| p.child_by_field_name("type"))
                .map(|ty| &source[ty.byte_range()])
                .collect();
            part.push_str(&format!("({})", types.join(",")));
        }
        names.push(part);
    }
    names.reverse();
    names.join(".")
}

fn nodes(root: Node) -> impl Iterator<Item = Node> {
    let mut stack = vec![root];
    std::iter::from_fn(move || {
        let node = stack.pop()?;
        let first = stack.len();
        stack.extend(node.named_children(&mut node.walk()));
        stack[first..].reverse();
        Some(node)
    })
}
