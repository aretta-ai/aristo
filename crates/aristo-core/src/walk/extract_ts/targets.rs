//! A declaration's outer node includes export/declare; its proof boundary
//! is often a much smaller node. Keep both until the target is validated.

use tree_sitter::Node;

use super::text;
use crate::index::CoveredRegion::{self, *};
use crate::walk::extract::AnnotationForm;

#[derive(Clone, PartialEq)]
pub(super) struct Target<'t> {
    pub site: String,
    pub region: CoveredRegion,
    pub form: AnnotationForm,
    pub body: Node<'t>,
    pub declaration: Node<'t>,
}

pub(super) fn unquote(raw: &str) -> &str {
    match raw.chars().next() {
        Some(q @ ('"' | '\'')) => raw
            .strip_prefix(q)
            .and_then(|s| s.strip_suffix(q))
            .unwrap_or(raw),
        _ => raw,
    }
}

fn label<'s>(node: Node, src: &'s str) -> Option<&'s str> {
    text(node, src).map(unquote)
}

fn name<'s>(node: Node, src: &'s str) -> Option<&'s str> {
    label(node.child_by_field_name("name")?, src)
}

fn first_child(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    let first = node.named_children(&mut cursor).find(|n| !n.is_extra());
    first
}

/// Tree-sitter wraps a bare namespace in an expression statement and
/// represents an anonymous default declaration as an export value.
pub(super) fn unwrap_declaration(mut node: Node) -> Node {
    loop {
        let next = match node.kind() {
            "export_statement" => node
                .child_by_field_name("declaration")
                .or_else(|| node.child_by_field_name("value")),
            "ambient_declaration" => first_child(node),
            "expression_statement" => first_child(node).filter(|n| n.kind() == "internal_module"),
            _ => None,
        };
        match next {
            Some(child) => node = child,
            None => return node,
        }
    }
}

fn callable(node: Node) -> bool {
    matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "generator_function"
    )
}

pub(super) fn variable<'t>(binding: Node<'t>, outer: Node<'t>, src: &str) -> Option<Target<'t>> {
    let id = binding.child_by_field_name("name")?;
    if id.kind() != "identifier" {
        return None;
    }
    let name = text(id, src)?;
    let (site, region, body) = if let Some(func) = binding
        .child_by_field_name("value")
        .filter(|v| callable(*v))
    {
        (
            format!("fn {name}"),
            Function,
            func.child_by_field_name("body")?,
        )
    } else {
        (format!("const {name}"), Statement, outer)
    };
    Some(Target {
        site,
        region,
        body,
        declaration: outer,
        form: AnnotationForm::Attribute,
    })
}

pub(super) fn declaration<'t>(outer: Node<'t>, src: &str) -> Option<Target<'t>> {
    let item = unwrap_declaration(outer);
    let declaration = outer;
    let body = || item.child_by_field_name("body");
    let named = || name(item, src);
    let (site, region, body) = match item.kind() {
        "function_declaration"
        | "generator_function_declaration"
        | "function_signature"
        | "function_expression"
        | "generator_function"
        | "arrow_function" => (
            format!("fn {}", name(item, src).unwrap_or("default")),
            Function,
            body().unwrap_or(outer),
        ),
        "class_declaration" | "abstract_class_declaration" | "class" => (
            format!("class {}", named().unwrap_or("default")),
            Type,
            body()?,
        ),
        "interface_declaration" => (format!("interface {}", named()?), Type, body()?),
        "enum_declaration" => (format!("enum {}", named()?), Type, body()?),
        "type_alias_declaration" => (
            format!("type {}", named()?),
            Type,
            item.child_by_field_name("value")?,
        ),
        "internal_module" | "module" => (format!("mod {}", named()?), ModuleInlineBody, body()?),
        "lexical_declaration" | "variable_declaration" => {
            return variable(first_child(item)?, outer, src)
        }
        _ => return None,
    };
    Some(Target {
        site,
        region,
        body,
        declaration,
        form: AnnotationForm::Attribute,
    })
}
