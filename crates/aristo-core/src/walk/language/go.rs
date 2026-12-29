//! Go declarations: qualify methods by the receiver's base type.

use super::comments::{self, Target};
use super::{Counter, SourceLanguage};
use crate::index::CoveredRegion;
use crate::walk::directive::Style;
use tree_sitter::Node;

pub(super) const LANGUAGE: SourceLanguage = SourceLanguage {
    name: "Go",
    extensions: &["go"],
    syntax: super::Syntax::Inline(
        r#"# Aristo annotation syntax — Go

// @aristo assume("The receiver is initialized.")
// @aristo intent("Rejects an empty queue.", verify = "neural", id = "not_empty")
func (q *Queue[T]) Ready() bool { return len(q.items) > 0 }

Put consecutive // lines above a function, method or in-function statement.
Use site = "Queue.Ready" before the text to select a method by receiver type.
"#,
    ),
    infer_from_source: true,
    ignored_dirs: &["vendor"],
    manifest: |root| {
        ["go.mod", "go.work"]
            .into_iter()
            .find(|file| root.join(file).is_file())
            .map(String::from)
    },
    build_output: &["**/vendor/**"],
    strict_utf8: false,
    extract: |s| {
        comments::extract(
            s,
            "Go",
            grammar(),
            Style::Slash,
            |_, n, _| Some(n),
            &region,
            &comments::EXACT,
        )
    },
    counter: Counter::Tree {
        grammar: |_| grammar(),
        body,
        skip: |p| p.to_string_lossy().ends_with("_test.go"),
    },
};

fn grammar() -> tree_sitter::Language {
    tree_sitter_go::LANGUAGE.into()
}

fn callable(n: Node) -> bool {
    matches!(n.kind(), "function_declaration" | "method_declaration")
}

fn body(n: Node) -> Option<Node> {
    if !callable(n) {
        return None;
    }
    n.child_by_field_name("body")
}

fn region<'t>(n: Node<'t>, source: &str) -> Option<Target<'t>> {
    let (owner, kind, body) = if callable(n) {
        // Recovery can split an unfinished block into a valid signature
        // and an ERROR sibling. It is not an external function declaration.
        let block = body(n);
        if block.is_none() {
            let next = std::iter::successors(n.next_sibling(), Node::next_sibling)
                .find(|s| s.kind() != "comment");
            if next.is_some_and(|s| {
                s.is_error()
                    && (s.start_position().row == n.end_position().row
                        || source[s.byte_range()].starts_with('{'))
            }) {
                return None;
            }
        }
        (n, CoveredRegion::Function, block.unwrap_or(n))
    } else if n.kind().ends_with("_statement") || n.kind().ends_with("_declaration") {
        let owner = std::iter::successors(n.parent(), Node::parent)
            .take_while(|item| item.kind() != "func_literal")
            .find(|item| callable(*item))?;
        (owner, CoveredRegion::Statement, n)
    } else {
        return None;
    };
    let name = source.get(owner.child_by_field_name("name")?.byte_range())?;
    let site = if let Some(receiver) = owner.child_by_field_name("receiver") {
        let parameter = receiver
            .named_children(&mut receiver.walk())
            .find(|p| p.kind() == "parameter_declaration")?;
        let mut ty = parameter.child_by_field_name("type")?;
        loop {
            match ty.kind() {
                "generic_type" => ty = ty.child_by_field_name("type")?,
                "parenthesized_type" | "pointer_type" => {
                    ty = ty
                        .named_children(&mut ty.walk())
                        .find(|child| child.kind() != "comment")?
                }
                "type_identifier" => break,
                _ => return None,
            }
        }
        format!("fn {}.{name}", source.get(ty.byte_range())?)
    } else {
        format!("fn {name}")
    };
    Some((site, kind, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::body_hash;

    #[test]
    fn generic_and_pointer_receivers_keep_the_named_type() {
        let source = r#"package q
var ignored = `
// @aristo intent("raw string")
`
/* // @aristo intent("not a line comment") */
// @aristo intent(site="Map.Get", "lookup")
func (m *Map[K,V]) Get(k K) V {
    // @aristo intent("statement")
    return m[k]
}
// @aristo assume("value")
func (q Queue[T]) Len() int { return len(q) }
// @aristo intent("external")
func assembly(x int) int
"#;
        let rows = (LANGUAGE.extract)(source).unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].site, "fn Map.Get");
        assert_eq!(rows[1].site, "fn Map.Get");
        assert_eq!(rows[1].body_hash, body_hash("return m[k]"));
        assert_eq!(rows[2].site, "fn Queue.Len");
        assert_eq!(rows[3].body_hash, body_hash("func assembly(x int) int"));
    }

    #[test]
    fn a_receiver_comment_is_not_the_receiver_type() {
        let src = "package p\ntype T int\n// @aristo intent(\"read\")\nfunc (t * /* ref */ T) Read() int { return int(*t) }";
        assert_eq!((LANGUAGE.extract)(src).unwrap()[0].site, "fn T.Read");
        let trailing = "package p\nfunc A() {} // @aristo intent(\"one\")\nfunc B() {}";
        assert!((LANGUAGE.extract)(trailing)
            .unwrap_err()
            .to_string()
            .contains("line 2: trailing"));
    }

    #[test]
    fn statements_inside_a_function_literal_do_not_claim_the_outer_function() {
        let src = "package p\nfunc Main() {\n f := func() int {\n// @aristo intent(\"inner\")\nreturn 1\n}; _ = f\n}";
        let err = (LANGUAGE.extract)(src).unwrap_err().to_string();
        assert!(err.contains("line 4:"), "{err}");
    }

    #[test]
    fn rejects_malformed_or_unsupported_targets() {
        for rest in ["var x = 0", "func f() { x := }", "func f() {"] {
            let source = format!("package q\n// @aristo intent(\"x\")\n{rest}");
            let err = (LANGUAGE.extract)(&source).unwrap_err();
            assert!(err.to_string().contains("Go: line 2"), "{err}");
        }
    }
}
