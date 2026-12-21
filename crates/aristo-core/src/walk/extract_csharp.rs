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
        let target = if let Some(site) = &d.site {
            let mut matches = nodes(root).filter(|&n| {
                if !declaration(n) {
                    return false;
                }
                let name = qualified(n, source);
                name == *site || name.rsplit_once('(').is_some_and(|(base, _)| base == site)
            });
            let target = matches.next().ok_or_else(|| fail("no matching C# site"))?;
            if matches.next().is_some() {
                return Err(fail("ambiguous C# site; use adjacency or a signature"));
            }
            target
        } else {
            d.adjacent().map_err(CSharpParse)?
        };
        if target.has_error()
            || std::iter::successors(Some(target), Node::parent).any(|n| n.is_error())
        {
            return Err(fail("syntax error in C# target"));
        }
        let (site, region, body) =
            region(target, source).ok_or_else(|| fail("unsupported C# target"))?;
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
            source[body.byte_range()].to_owned(),
        ));
    }
    Ok(rows)
}

pub(super) fn callable(node: Node) -> bool {
    matches!(
        node.kind(),
        "constructor_declaration" | "method_declaration" | "local_function_statement"
    )
}

fn declaration(node: Node) -> bool {
    callable(node)
        || matches!(
            node.kind(),
            "property_declaration"
                | "class_declaration"
                | "struct_declaration"
                | "enum_declaration"
                | "interface_declaration"
                | "record_declaration"
        )
}

#[aristo::intent(
    "A C# expression body excludes the arrow and terminating semicolon. A statement claim covers just that statement, not its enclosing method.",
    verify = "test",
    id = "csharp_expression_and_statement_boundaries"
)]
fn region<'a>(target: Node<'a>, source: &str) -> Option<(String, CoveredRegion, Node<'a>)> {
    use CoveredRegion::*;
    let site = || format!("fn {}", qualified(target, source));
    if callable(target) {
        let body = target.child_by_field_name("body").unwrap_or(target);
        let body = if body.kind() == "arrow_expression_clause" {
            body.named_children(&mut body.walk())
                .find(|x| x.kind() != "comment")?
        } else {
            body
        };
        return Some((site(), Function, body));
    }
    if target.kind() == "property_declaration" {
        return Some((
            format!("field {}", qualified(target, source)),
            Field,
            target,
        ));
    }
    if declaration(target) {
        let kind = target.kind().strip_suffix("_declaration")?;
        return Some((
            format!("{kind} {}", qualified(target, source)),
            Type,
            target,
        ));
    }
    if target.kind().ends_with("_statement") || target.kind() == "block" {
        let owner = std::iter::successors(target.parent(), Node::parent).find(|&n| callable(n))?;
        return Some((
            format!("fn {}", qualified(owner, source)),
            Statement,
            target,
        ));
    }
    None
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
        let mut part = if n.kind() == "constructor_declaration" {
            "<init>".to_owned()
        } else {
            source[name.byte_range()].to_owned()
        };
        if let Some(params) = n.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            let mut types: Vec<_> = params
                .named_children(&mut cursor)
                .filter_map(|p| p.child_by_field_name("type"))
                .map(|ty| &source[ty.byte_range()])
                .collect();
            // A trailing params array's fields live on the parameter list itself.
            if let Some(ty) = params.child_by_field_name("type") {
                types.push(&source[ty.byte_range()]);
            }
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

#[cfg(test)]
mod tests {
    use super::extract_from_csharp_source as extract;
    use crate::hash::body_hash;
    use crate::index::CoveredRegion::*;

    #[test]
    fn syntax_boundaries() {
        let src = include_str!("../../tests/fixtures/csharp/targets.cs");
        for source in [src.to_owned(), src.replace('\n', "\r\n")] {
            let rows = extract(&source).unwrap();
            let expected = [
                ("record Shop.Point", Type, "public record Point(int X);"),
                ("fn Shop.Cart.<init>(int)", Function, "{ N = n; }"),
                ("field Shop.Cart.N", Field, "public int N { get; init; }"),
                ("fn Shop.Cart.Read(int)", Function, "n + 1"),
                (
                    "fn Shop.Cart.Read(string).Len(string)",
                    Function,
                    "s.Length",
                ),
                ("fn Shop.Cart.Read(string)", Statement, "return Len(text);"),
                (
                    "fn Shop.Cart.Filter(int[])",
                    Function,
                    "from n in ns where n > 0 select n",
                ),
            ];
            assert_eq!(rows.len(), expected.len());
            for (row, (site, region, body)) in rows.iter().zip(expected) {
                assert_eq!(row.site, site);
                assert_eq!(row.covered_region, region);
                assert_eq!(row.body_hash, body_hash(body), "{site}");
            }
        }
    }

    #[test]
    fn reject_detached_ambiguous_and_broken_targets() {
        for rest in [
            "intent(\"x\")\n\nvoid F(){}",
            "intent(\"x\"\nvoid F(){}",
            "intent(\"x\")\nvoid F() { int y = ; }",
            "intent(site = \"C.F\", \"x\")\nvoid F(){} void F(int i){}",
            "intent(site = \"Missing\", \"x\")\nvoid F(){}",
        ] {
            let err = extract(&format!("class C {{\n// @aristo {rest}\n}}")).unwrap_err();
            assert!(err.to_string().contains("C#: line 2"), "{err}");
        }
    }

    #[test]
    fn select_a_specific_overload_across_the_file() {
        let rows = extract("class C { void F(){} int F(int i) => i; }\n// @aristo assume(site = \"C.F(int)\", \"x\")").unwrap();
        assert_eq!(rows[0].body_hash, body_hash("i"));
    }
}
