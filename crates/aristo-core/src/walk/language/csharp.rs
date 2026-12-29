//! C# method bodies, including local and expression-bodied functions.

use super::comments::{self, Target};
use super::{root_file, Counter, SourceLanguage};
use crate::index::CoveredRegion;
use tree_sitter::Node;

pub(super) const LANGUAGE: SourceLanguage = SourceLanguage {
    name: "C#",
    extensions: &["cs"],
    syntax: super::Syntax::Inline(
        r#"# Aristo annotation syntax — C#

  // @aristo intent("An hour has sixty minutes.", verify = "neural", id = "minutes")
  public int Minutes() => 60;
"#,
    ),
    infer_from_source: true,
    manifest: |root| root_file(root, &["csproj", "sln", "slnx"]),
    build_output: &["**/bin/**", "**/obj/**"],
    strict_utf8: false,
    extract: |s| comments::extract(s, "C#", grammar(), region),
    counter: Counter::Tree {
        grammar,
        body,
        skip: |_| false,
    },
};

fn grammar() -> tree_sitter::Language {
    tree_sitter_c_sharp::LANGUAGE.into()
}

fn callable(n: Node) -> bool {
    matches!(
        n.kind(),
        "constructor_declaration" | "method_declaration" | "local_function_statement"
    )
}

fn body(n: Node) -> Option<Node> {
    if !callable(n) {
        return None;
    }
    let body = n.child_by_field_name("body")?;
    if body.kind() == "arrow_expression_clause" {
        return body
            .named_children(&mut body.walk())
            .find(|x| x.kind() != "comment");
    }
    Some(body)
}

fn region<'t>(n: Node<'t>, source: &str) -> Option<Target<'t>> {
    if !callable(n) {
        return None;
    }
    let mut path = Vec::new();
    for item in std::iter::successors(Some(n), Node::parent) {
        if let Some(name) = item.child_by_field_name("name") {
            let mut name = source.get(name.byte_range())?.to_owned();
            if callable(item) {
                name.push_str(source.get(item.child_by_field_name("parameters")?.byte_range())?);
            }
            path.push(name);
        }
    }
    path.reverse();
    Some((
        format!("fn {}", path.join(".")),
        CoveredRegion::Function,
        body(n).unwrap_or(n),
    ))
}
