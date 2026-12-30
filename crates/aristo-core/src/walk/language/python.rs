//! Python hash comments describe the following definition or statement.

use super::comments::{self, Target};
use super::{Counter, SourceLanguage};
use crate::index::CoveredRegion;
use crate::walk::directive::Style;
use tree_sitter::Node;

pub(super) const LANGUAGE: SourceLanguage = SourceLanguage {
    name: "Python",
    extensions: &["py"],
    syntax: super::Syntax::Inline(
        r#"# Aristo annotation syntax — Python

# @aristo assume("The cache is initialized.")
# @aristo intent("Keeps only positive values.", verify = "neural", id = "positive")
@cache
def positive(value):
    return value > 0

Use consecutive # lines before the decorators, class, function or statement.
In .pyi stubs the declaration itself is covered, not only the ellipsis.
Select a definition in the same file with site = "Service.handle" before the text.
"#,
    ),
    infer_from_source: true,
    ignored_dirs: &[],
    manifest: |root| {
        [
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
        ]
        .into_iter()
        .find(|p| root.join(p).is_file())
        .map(String::from)
    },
    build_output: &[
        "**/.venv/**",
        "**/venv/**",
        "**/build/**",
        "**/dist/**",
        "**/__pycache__/**",
    ],
    strict_utf8: false,
    extract: |s| extract(s, &region),
    counter: Counter::Tree {
        grammar: |_| grammar(),
        body,
        skip: |p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.ends_with(".pyi")
                || name.starts_with("test_")
                || name.ends_with("_test.py")
                || p.iter().any(|part| part == "tests")
        },
    },
};

pub(super) const STUB: SourceLanguage = SourceLanguage {
    extensions: &["pyi"],
    manifest: |_| None,
    extract: |source| {
        extract(source, &|n, s| {
            let (site, kind, _) = region(n, s)?;
            // An ellipsis is not an implementation. Track the signature too.
            Some((site, kind, n))
        })
    },
    ..LANGUAGE
};

fn extract(
    source: &str,
    resolve: &comments::Resolve<'_>,
) -> Result<Vec<crate::walk::ExtractedAnnotation>, crate::walk::fs::SourceError> {
    comments::extract(
        source.strip_prefix('\u{feff}').unwrap_or(source),
        "Python",
        grammar(),
        Style::Hash,
        adjacent,
        resolve,
        &comments::Selector {
            normalize: identifier,
            ..comments::EXACT
        },
    )
}

// Python compares identifiers after NFKC normalization (PEP 3131).
// Never normalize the source slice that supplies the body hash.
fn identifier(spelling: &str) -> String {
    icu_normalizer::ComposingNormalizer::new_nfkc()
        .normalize(spelling)
        .into_owned()
}

fn grammar() -> tree_sitter::Language {
    tree_sitter_python::LANGUAGE.into()
}

fn body(n: Node) -> Option<Node> {
    if n.kind() != "function_definition" {
        return None;
    }
    n.child_by_field_name("body")
}

fn indentation(n: Node, source: &str) -> usize {
    let start = n.start_byte();
    source[start - n.start_position().column..start]
        .chars()
        .fold(0, |col, c| match c {
            '\t' => col + 8 - col % 8,
            '\x0c' => 0,
            _ => col + 1,
        })
}

// A leading comment in a suite precedes the block in the concrete tree.
// Never follow a trailing comment through an implicit dedent.
fn adjacent<'t>(first: Node<'t>, mut n: Node<'t>, source: &str) -> Option<Node<'t>> {
    if n.kind() == "block" {
        n = n.named_child(0)?;
    }
    if indentation(n, source) != indentation(first, source) {
        return None;
    }
    if n.kind() == "decorated_definition" {
        let mut previous = n.named_child(0)?;
        while let Some(child) = previous.next_named_sibling() {
            if child.start_position().row > previous.end_position().row + 1 {
                return None;
            }
            previous = child;
        }
        if n.has_error() {
            return None;
        }
        n = n.child_by_field_name("definition")?;
    }
    Some(n)
}

fn region<'t>(n: Node<'t>, source: &str) -> Option<Target<'t>> {
    use CoveredRegion::*;
    let (prefix, kind, body, owner) = match n.kind() {
        "function_definition" => ("fn", Function, body(n)?, n),
        "class_definition" => ("class", Type, n.child_by_field_name("body")?, n),
        k if k.ends_with("_statement") => {
            let owner = std::iter::successors(n.parent(), Node::parent)
                .find(|item| matches!(item.kind(), "function_definition" | "class_definition"))?;
            if owner.kind() == "class_definition" {
                return None;
            }
            ("fn", Statement, n, owner)
        }
        _ => return None,
    };
    let mut names = Vec::new();
    for item in std::iter::successors(Some(owner), Node::parent) {
        if matches!(item.kind(), "function_definition" | "class_definition") {
            names.push(identifier(
                source.get(item.child_by_field_name("name")?.byte_range())?,
            ));
        }
    }
    names.reverse();
    Some((format!("{prefix} {}", names.join(".")), kind, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::body_hash;

    #[test]
    fn python_identifiers_share_one_nfkc_selector_at_every_depth() {
        for source in [
            "class User:\n    def save(self): return 1\n    def ｓａｖｅ(self): return 2",
            "class Ｕser:\n    def save(self): return 1\nclass User:\n    def save(self): return 2",
        ] {
            for site in ["User.save", "Ｕser.ｓａｖｅ"] {
                let src = format!("{source}\n# @aristo intent(site=\"{site}\", \"which?\")");
                let err = (LANGUAGE.extract)(&src).unwrap_err().to_string();
                assert!(
                    err.contains(&format!("line {}: ambiguous", src.lines().count())),
                    "{err}"
                );
            }
        }
        let src = "def K(): return 1\n# @aristo intent(site=\"K\", \"kelvin\")";
        let row = &(LANGUAGE.extract)(src).unwrap()[0];
        assert_eq!(row.site, "fn K");
        assert_eq!(row.body_hash, body_hash("return 1"));
    }

    #[test]
    fn decorated_members_and_nested_sites_hash_only_their_suites() {
        let source = r##"
s = """
# @aristo intent("not code")
"""
# @aristo assume("shape")
@record
class Service:
    # @aristo intent("handler")
    @staticmethod
    async def handle(x):
        # @aristo intent("local")
        def inner(n): return n + 1
        if x:
            # @aristo intent("branch")
            return inner(x)
        return 0  # outside

# @aristo intent(site = "Service.handle.inner", "also local")
"##;
        let rows = (LANGUAGE.extract)(source).unwrap();
        let sites = rows.iter().map(|row| row.site.as_str()).collect::<Vec<_>>();
        assert_eq!(
            sites,
            [
                "class Service",
                "fn Service.handle",
                "fn Service.handle.inner",
                "fn Service.handle",
                "fn Service.handle.inner"
            ]
        );
        assert_eq!(rows[2].body_hash, body_hash("return n + 1"));
        assert_eq!(rows[3].body_hash, body_hash("return inner(x)"));
        assert_eq!(rows[2].body_hash, rows[4].body_hash);
        assert_eq!(rows[3].covered_region, CoveredRegion::Statement);
    }

    #[test]
    fn attachment_uses_the_opening_hash_not_the_last_continuation() {
        let good =
            "\u{feff}# @aristo intent(\"good\",\r\n    # id=\"answer\")\r\ndef café(): return 42";
        let rows = (LANGUAGE.extract)(good).unwrap();
        assert_eq!(rows[0].site, "fn café");
        assert_eq!(rows[0].line, 1);
    }

    #[test]
    fn a_continuation_cannot_carry_a_claim_out_of_a_suite() {
        let dedent = "def f():\n    return 0\n    # @aristo intent(\"inner\",\n# id=\"for_f\")\ndef g(): return 1";
        let err = (LANGUAGE.extract)(dedent).unwrap_err().to_string();
        assert!(err.contains("line 3:"), "{err}");
    }

    #[test]
    fn docstring_example_stays_text_despite_unrelated_recovery() {
        let source = "# @aristo intent(\"answer\")\ndef f():\n    \"\"\"\n    # @aristo intent(\"example\")\n    \"\"\"\n    return 42\nbad =";
        let rows = (LANGUAGE.extract)(source).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].site, "fn f");
    }

    #[test]
    fn leading_tabs_are_expanded_as_in_python() {
        let src = "def f():\n\t# @aristo intent(\"under tab\")\n        return 2";
        assert_eq!(
            (LANGUAGE.extract)(src).unwrap()[0].body_hash,
            body_hash("return 2")
        );
    }

    #[test]
    fn statements_cannot_borrow_an_owner_across_a_class_body() {
        let src = "def f():\n    class A:\n        # @aristo intent(\"attr\")\n        value = 1";
        assert!((LANGUAGE.extract)(src)
            .unwrap_err()
            .to_string()
            .contains("line 3:"));
    }

    #[test]
    fn unsupported_syntax_or_dedents_do_not_retarget_the_claim() {
        for src in [
            "# @aristo intent(\"x\")\n@dec\n\ndef f(): pass",
            "# @aristo intent(\"x\")\ndef f():\n    return +",
            "# @aristo intent(\"x\")\nimport math",
            "# @aristo intent(\"x\")\ndef f():",
            "class C:\n    # @aristo intent(\"x\")\n    @dec\n\n    def f(self): pass",
            "# @aristo intent(site=\"run\", \"x\")\ndef run(): pass\ndef run(): pass",
            "def f():\n    pass\n    # @aristo intent(\"x\")\ndef g(): pass",
        ] {
            assert!((LANGUAGE.extract)(src).is_err(), "{src}");
        }
    }
}
