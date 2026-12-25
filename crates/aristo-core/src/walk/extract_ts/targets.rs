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

#[aristo::intent(
    "An overload signature covers the implementation block only within \
     its own consecutive group. A same-named function elsewhere must \
     not replace a bodiless declaration's proof boundary.",
    verify = "test",
    id = "ts_overloads_share_only_adjacent_implementation"
)]
fn implementation<'t>(mut outer: Node<'t>, signature: Node, src: &str) -> Option<Node<'t>> {
    let expected = name(signature, src)?;
    while let Some(next) = outer.next_named_sibling() {
        outer = next;
        let item = unwrap_declaration(next);
        if matches!(item.kind(), "comment" | "decorator") {
            continue;
        }
        if name(item, src)? != expected {
            break;
        }
        match item.kind() {
            "function_signature" | "method_signature" if !next.has_error() => continue,
            "function_signature" | "method_signature" => return Some(next),
            "function_declaration" | "generator_function_declaration" | "method_definition" => {
                return Some(next);
            }
            _ => break,
        }
    }
    None
}

fn owner<'s>(node: Node, src: &'s str) -> Option<&'s str> {
    let container = node.parent()?;
    let item = match container.kind() {
        "class_body" | "enum_body" => container.parent()?,
        "object" => {
            // Only const-bound method definitions and arrow properties
            // have object sites. Accessors are not method declarations.
            let binding = container.parent()?;
            if binding.kind() != "variable_declarator"
                || binding.parent()?.child_by_field_name("kind")?.kind() != "const"
                || matches!(node.child(0)?.kind(), "get" | "set")
            {
                return None;
            }
            return name(binding, src);
        }
        _ => return None,
    };
    match item.parent()?.kind() {
        "variable_declarator" => name(item.parent()?, src),
        "export_statement" => Some(name(item, src).unwrap_or("default")),
        _ => name(item, src),
    }
}

fn member(node: Node, src: &str) -> Option<String> {
    let key = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("key"))
        .unwrap_or(node);
    Some(format!("{}.{}", owner(node, src)?, label(key, src)?))
}

fn callable(node: Node) -> bool {
    matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "generator_function"
    )
}

/// Recovery after an unfinished initializer can consume the next named
/// function as the initializer's value. Only an error *before* the value
/// separates them; a broken statement within a function never renames it.
pub(super) fn recovered_function(binding: Node) -> Option<Node> {
    if !binding.has_error() {
        return None;
    }
    let value = binding.child_by_field_name("value")?;
    if !matches!(value.kind(), "function_expression" | "generator_function") {
        return None;
    }
    value.child_by_field_name("name")?;
    let mut cursor = binding.walk();
    let separated = binding
        .children(&mut cursor)
        .take_while(|child| *child != value)
        .any(|child| child.is_error());
    separated.then_some(value)
}

/// A named expression's local recursion name is not the binding exposed
/// to callers. Use the binding for its statements as well as the item.
pub(super) fn function_name(node: Node, src: &str) -> Option<String> {
    if node.kind() == "method_definition" {
        return member(node, src);
    }
    if callable(node) {
        let parent = node.parent()?;
        match parent.kind() {
            "variable_declarator" if recovered_function(parent).is_none() => {
                return name(parent, src).map(str::to_owned)
            }
            "public_field_definition" => return member(parent, src),
            "pair" if node.kind() == "arrow_function" => return member(parent, src),
            "export_statement" => return Some("default".into()),
            _ => {}
        }
    }
    name(node, src).map(str::to_owned)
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
    let mut item = unwrap_declaration(outer);
    let mut declaration = outer;
    if !outer.has_error() && matches!(item.kind(), "function_signature" | "method_signature") {
        if let Some(implementation) = implementation(outer, item, src) {
            declaration = implementation;
            item = unwrap_declaration(implementation);
        }
    }
    let body = || item.child_by_field_name("body");
    let named = || name(item, src);
    let value = |n: Node<'t>| n.child_by_field_name("value").filter(|v| callable(*v));
    let (site, region, body) = match item.kind() {
        "function_declaration"
        | "generator_function_declaration"
        | "function_signature"
        | "method_definition"
        | "function_expression"
        | "generator_function"
        | "arrow_function" => (
            format!("fn {}", function_name(item, src)?),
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
        "abstract_method_signature" | "method_signature" => {
            (format!("fn {}", member(item, src)?), Function, item)
        }
        "pair" if item.child_by_field_name("value")?.kind() != "arrow_function" => return None,
        "public_field_definition" | "pair" => {
            let name = member(item, src)?;
            if let Some(func) = value(item) {
                (
                    format!("fn {name}"),
                    Function,
                    func.child_by_field_name("body")?,
                )
            } else if item.kind() == "public_field_definition" {
                (format!("field {name}"), Field, item)
            } else {
                return None;
            }
        }
        "enum_assignment"
        | "property_identifier"
        | "string"
        | "number"
        | "computed_property_name"
            if item.parent()?.kind() == "enum_body" =>
        {
            (format!("field {}", member(item, src)?), Field, item)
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

/// The grammar can absorb decorators into the declaration and reject an
/// otherwise valid modifier (notably "declare"). Check the actual target,
/// from its first non-decorator token, with the same dialect and no edits.
#[aristo::intent(
    "A decorated declaration rejected in context can be covered only if \
     the declaration after its decorators parses cleanly with the same \
     site, region and exact body range.",
    verify = "test",
    id = "ts_decorator_retry_preserves_proof_boundary"
)]
pub(super) fn validate_after_decorators(
    target: &Target,
    source: &str,
    parser: &mut tree_sitter::Parser,
) -> Option<()> {
    let node = target.declaration;
    if target.body.has_error() || node.child(0)?.kind() != "decorator" {
        return None;
    }
    let mut cursor = node.walk();
    let first = node
        .children(&mut cursor)
        .find(|n| n.has_error() || !matches!(n.kind(), "decorator" | "comment"))?;
    let start = first.start_byte();
    let fragment = source.get(start..node.end_byte())?;
    let tree = parser.parse(fragment, None)?;
    let root = tree.root_node();
    if root.has_error() || root.named_child_count() != 1 {
        return None;
    }
    let checked = declaration(root.named_child(0)?, fragment)?;
    (checked.site == target.site
        && checked.region == target.region
        && checked.body.start_byte() + start == target.body.start_byte()
        && checked.body.end_byte() + start == target.body.end_byte())
    .then_some(())
}
