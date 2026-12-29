//! C++ methods have the same site inside and outside their class template.

use super::comments::{self, Target};
use super::{c_function_body, root_file, Counter, SourceLanguage, Syntax};
use crate::index::CoveredRegion;
use crate::walk::directive::Style;
use tree_sitter::Node;

const EXTENSIONS: &[&str] = &[
    "cpp", "cc", "cxx", "C", "hpp", "hh", "hxx", "H", "ipp", "tpp",
];

pub(super) const LANGUAGE: SourceLanguage = SourceLanguage {
    name: "C++",
    extensions: EXTENSIONS,
    syntax: Syntax::Inline(
        r#"# Aristo annotation syntax — C++

namespace demo {
    // @aristo assume("Ordering is transitive.")
    /* @aristo intent("Returns the larger value.", verify = "neural", id = "larger") */
    template<class T> T larger(T x, T y) { return x < y ? y : x; }
}

Place // or /* ... */ above a function, method, template or statement.
Select a definition with site = "demo::Box::get" before the text.
Use adjacency for overloads. Macros and build flags are not evaluated.
"#,
    ),
    infer_from_source: true,
    ignored_dirs: &[],
    manifest: |root| root_file(root, EXTENSIONS).and_then(|_| super::c_signal(root)),
    build_output: &["**/build/**", "**/cmake-build-*/**"],
    strict_utf8: false,
    extract: |s| {
        comments::extract(
            s,
            "C++",
            grammar(),
            Style::C,
            adjacent,
            &region,
            &comments::EXACT,
        )
    },
    counter: Counter::Tree {
        grammar,
        body: c_function_body,
        skip: |_| false,
    },
};

fn grammar() -> tree_sitter::Language {
    tree_sitter_cpp::LANGUAGE.into()
}

fn adjacent<'t>(_: Node<'t>, mut node: Node<'t>, _: &str) -> Option<Node<'t>> {
    while matches!(
        node.kind(),
        "template_declaration" | "linkage_specification"
    ) {
        if node.has_error() {
            return None;
        }
        node = node.named_child(node.named_child_count().checked_sub(1)?)?;
    }
    Some(node)
}

fn region<'t>(node: Node<'t>, source: &str) -> Option<Target<'t>> {
    let (owner, kind, body) = if let Some(body) = c_function_body(node) {
        (node, CoveredRegion::Function, body)
    } else if node.kind().ends_with("_statement") || node.kind() == "declaration" {
        let owner = std::iter::successors(node.parent(), Node::parent)
            .find(|p| p.kind() == "function_definition")?;
        (owner, CoveredRegion::Statement, node)
    } else {
        return None;
    };
    let mut names = Vec::new();
    for item in std::iter::successors(owner.parent(), Node::parent) {
        match item.kind() {
            "namespace_definition" | "class_specifier" | "struct_specifier" | "union_specifier" => {
                if let Some(name) = item.child_by_field_name("name") {
                    names.push(identifier(name, source)?);
                }
            }
            "function_definition" => return None,
            _ => {}
        }
    }
    names.reverse();
    let mut n = owner.child_by_field_name("declarator")?;
    loop {
        n = match n.kind() {
            "function_declarator" | "pointer_declarator" => n.child_by_field_name("declarator")?,
            "reference_declarator" | "parenthesized_declarator" => n.named_child(0)?,
            "qualified_identifier" => {
                if let Some(scope) = n.child_by_field_name("scope") {
                    names.push(identifier(scope, source)?);
                }
                n.child_by_field_name("name")?
            }
            "identifier" | "field_identifier" | "destructor_name" | "operator_name"
            | "template_function" => {
                names.push(identifier(n, source)?);
                break;
            }
            _ => return None,
        }
    }
    Some((format!("fn {}", names.join("::")), kind, body))
}

fn identifier<'s>(n: Node, source: &'s str) -> Option<&'s str> {
    let name = n.child_by_field_name("name").unwrap_or(n);
    source.get(name.byte_range())
}
