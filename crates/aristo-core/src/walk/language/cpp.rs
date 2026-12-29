//! C++ methods have the same site inside and outside their class template.

use super::comments::{self, Target};
use super::{c_function_body, Counter, SourceLanguage, Syntax};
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
    manifest: |root| {
        let signal = super::c_signal(root)?;
        crate::walk::walk_for_freshness(root)
            .ok()?
            .iter()
            .any(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| EXTENSIONS.contains(&ext))
            })
            .then_some(signal)
    },
    build_output: &["**/build/**", "**/cmake-build-*/**"],
    strict_utf8: false,
    extract: |s| {
        let context = std::cell::OnceCell::new();
        comments::extract(
            s,
            "C++",
            grammar(),
            Style::C,
            adjacent,
            &|node, source| {
                let context = context.get_or_init(|| Context::from_node(node, source));
                region(node, source, context)
            },
            &comments::Selector {
                normalize: str::to_owned,
                identify: selector,
            },
        )
    },
    counter: Counter::Tree {
        grammar: |_| grammar(),
        body: c_function_body,
        skip: |_| false,
    },
};

/// `.h` is shared. Require structural evidence of C++ rather than
/// treating an identifier such as `new` or `template` as a keyword.
fn header_grammar(source: &[u8]) -> tree_sitter::Language {
    let cpp = grammar();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&cpp).is_ok()
        && parser.parse(source, None).is_some_and(|tree| {
            crate::walk::directive::nodes(tree.root_node()).any(|node| match node.kind() {
                "namespace_definition"
                | "template_declaration"
                | "qualified_identifier"
                | "linkage_specification"
                | "friend_declaration"
                | "access_specifier"
                | "operator_cast"
                | "operator_name"
                | "raw_string_literal"
                | "reference_declarator" => true,
                "class_specifier" => node.child_by_field_name("body").is_some(),
                // C callbacks are pointer fields, not methods.
                "function_definition" | "field_declaration" | "declaration" => {
                    crate::walk::extract_c::function_declarator(node).is_some()
                        && std::iter::successors(node.parent(), Node::parent)
                            .take_while(|n| {
                                !matches!(n.kind(), "compound_statement" | "translation_unit")
                            })
                            .any(|n| n.kind() == "field_declaration_list")
                }
                _ => false,
            })
        })
    {
        cpp
    } else {
        tree_sitter_c::LANGUAGE.into()
    }
}

pub(super) const HEADER: SourceLanguage = SourceLanguage {
    name: "C",
    extensions: &["h"],
    syntax: Syntax::C,
    infer_from_source: true,
    ignored_dirs: &[],
    manifest: |_| None,
    build_output: &[],
    strict_utf8: true,
    extract: |source| {
        if !source.contains(crate::walk::directive::DIRECTIVE_MARKER) {
            return Ok(Vec::new());
        }
        if header_grammar(source.as_bytes()) == grammar() {
            (LANGUAGE.extract)(source)
        } else {
            crate::walk::extract_from_c_source(source).map_err(Into::into)
        }
    },
    counter: Counter::Tree {
        grammar: header_grammar,
        body: super::c_function_body,
        skip: |_| false,
    },
};

fn grammar() -> tree_sitter::Language {
    tree_sitter_cpp::LANGUAGE.into()
}

fn adjacent<'t>(_: Node<'t>, mut node: Node<'t>, _: &str) -> Option<Node<'t>> {
    while matches!(
        node.kind(),
        "template_declaration" | "linkage_specification" | "friend_declaration"
    ) {
        if node.has_error() {
            return None;
        }
        let mut previous = node.start_position().row;
        for part in node.children(&mut node.walk()) {
            if part.start_position().row > previous + 1 {
                return None;
            }
            previous = part.end_position().row;
        }
        node = node.named_child(node.named_child_count().checked_sub(1)?)?;
    }
    Some(node)
}

/// Return the parameter-bearing declarator and the qualified name.
/// A conversion operator wraps an abstract declarator inside its name.
fn declarator(node: Node) -> Option<(Node, Node)> {
    if let Some(function) = crate::walk::extract_c::function_declarator(node) {
        return Some((function, function.child_by_field_name("declarator")?));
    }
    let name = node.child_by_field_name("declarator")?;
    let mut op = name;
    while op.kind() == "qualified_identifier" {
        op = op.child_by_field_name("name")?;
    }
    if op.kind() != "operator_cast" {
        return None;
    }
    let function = op.child_by_field_name("declarator")?;
    (function.kind() == "abstract_function_declarator").then_some((function, name))
}

/// A single declaration includes its template and linkage qualifiers.
/// A declaration inside a function is a statement, not a selector target.
fn prototype(node: Node) -> Option<Node> {
    let special = node.kind() == "function_definition"
        && node
            .named_children(&mut node.walk())
            .any(|n| matches!(n.kind(), "default_method_clause" | "delete_method_clause"));
    if !special && !matches!(node.kind(), "declaration" | "field_declaration") {
        return None;
    }
    declarator(node)?;
    let mut outer = node;
    while let Some(parent) = outer.parent() {
        if !matches!(
            parent.kind(),
            "template_declaration" | "linkage_specification" | "friend_declaration"
        ) {
            break;
        }
        outer = parent;
    }
    if std::iter::successors(outer.parent(), Node::parent)
        .any(|p| matches!(p.kind(), "compound_statement" | "lambda_expression"))
    {
        return None;
    }
    Some(outer)
}

/// Out-of-line method definitions repeat each class template's
/// parameters. Only the remaining headers belong to the overload.
fn template_key(node: Node, decl: Node, source: &str) -> String {
    let mut key = String::new();
    let mut qualified = decl.child_by_field_name("declarator");
    let mut owners = 0usize;
    while let Some(name) = qualified {
        if name.kind() != "qualified_identifier" {
            if let Some(args) = name.child_by_field_name("arguments") {
                key.push_str(&source[args.byte_range()]);
            }
            break;
        }
        if name
            .child_by_field_name("scope")
            .is_some_and(|n| n.kind() == "template_type")
        {
            owners += 1;
        }
        qualified = name.child_by_field_name("name");
    }
    let headers: Vec<_> = std::iter::successors(node.parent(), Node::parent)
        .take_while(|n| n.kind() == "template_declaration")
        .filter_map(|n| n.child_by_field_name("parameters"))
        .collect();
    for params in &headers[..headers.len().saturating_sub(owners)] {
        key.push_str(&source[params.byte_range()]);
    }
    key
}

/// Prefer a definition only over a prototype of that very overload.
/// Keep parameter types, qualifiers and constraints; the spelling of a
/// parameter name (or its absence) does not affect the overload.
fn selector(node: Node, name: &str, source: &str) -> (String, Vec<String>) {
    let Some((decl, _)) = declarator(node) else {
        return comments::exact(node, name, source);
    };
    let Some(parameters) = decl.child_by_field_name("parameters") else {
        return comments::exact(node, name, source);
    };
    let mut key = name.to_string();
    key.push_str(&template_key(node, decl, source));
    key.push_str(&crate::walk::extract_c::declarator_key(
        decl,
        source,
        parameters.start_byte(),
    ));
    (key, vec![name.to_owned()])
}

#[derive(Default)]
struct Context {
    uncertain: std::collections::HashSet<usize>,
    aliases: std::collections::HashMap<String, String>,
}

impl Context {
    fn from_node(node: Node, source: &str) -> Self {
        let root = std::iter::successors(Some(node), Node::parent)
            .last()
            .unwrap();
        let mut context = Self {
            uncertain: crate::walk::extract_c::uncertain_functions(root, source),
            ..Self::default()
        };
        let mut namespaces = std::collections::HashSet::new();
        for part in crate::walk::directive::nodes(root).filter(|n| {
            matches!(
                n.kind(),
                "namespace_definition"
                    | "namespace_alias_definition"
                    | "class_specifier"
                    | "struct_specifier"
                    | "union_specifier"
            )
        }) {
            let (Some(name), Some(mut parts)) =
                (part.child_by_field_name("name"), scope(part, source))
            else {
                continue;
            };
            let name = &source[name.byte_range()];
            match part.kind() {
                "namespace_definition" => {
                    parts.push(name);
                    namespaces.insert(parts.join("::"));
                }
                "namespace_alias_definition" => {
                    let Some(target) = part.named_child(part.named_child_count().saturating_sub(1))
                    else {
                        continue;
                    };
                    let raw = &source[target.byte_range()];
                    let mut destination = raw.trim_start_matches("::").to_owned();
                    if !raw.starts_with("::") {
                        for depth in (1..=parts.len()).rev() {
                            let local = format!("{}::{raw}", parts[..depth].join("::"));
                            if namespaces.contains(&local) {
                                destination = local;
                                break;
                            }
                        }
                    }
                    parts.push(name);
                    let alias = parts.join("::");
                    namespaces.insert(alias.clone());
                    context
                        .aliases
                        .insert(alias, context.canonical(&destination));
                }
                _ => {
                    // An inline namespace may be omitted on an out-of-line
                    // definition, but the declaring type retains its owner.
                    let Some(ns) = part.parent().and_then(|p| p.parent()) else {
                        continue;
                    };
                    if ns.kind() == "namespace_definition"
                        && ns.child(0).is_some_and(|n| n.kind() == "inline")
                    {
                        let full = format!("{}::{name}", parts.join("::"));
                        parts.pop();
                        parts.push(name);
                        context.aliases.insert(parts.join("::"), full);
                    }
                }
            }
        }
        context
    }

    fn canonical(&self, name: &str) -> String {
        for (i, _) in name.rmatch_indices("::") {
            if let Some(actual) = self.aliases.get(&name[..i]) {
                return format!("{actual}{}", &name[i..]);
            }
        }
        self.aliases
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_owned())
    }
}

fn region<'t>(node: Node<'t>, source: &str, context: &Context) -> Option<Target<'t>> {
    let (owner, kind, body) = if let Some(body) = c_function_body(node) {
        (node, CoveredRegion::Function, body)
    } else if let Some(signature) = prototype(node) {
        (node, CoveredRegion::Function, signature)
    } else if node.kind().ends_with("_statement") || node.kind() == "declaration" {
        let owner = std::iter::successors(node.parent(), Node::parent)
            .take_while(|p| p.kind() != "lambda_expression")
            .find(|p| p.kind() == "function_definition")?;
        (owner, CoveredRegion::Statement, node)
    } else if matches!(
        node.kind(),
        "struct_specifier"
            | "class_specifier"
            | "union_specifier"
            | "enum_specifier"
            | "type_definition"
    ) {
        let (site, body) = crate::walk::extract_c::type_region(node, source)?;
        let (keyword, name) = site.split_once(' ')?;
        let mut parts = scope(node, source)?;
        parts.push(name);
        return Some((
            format!("{keyword} {}", parts.join("::")),
            CoveredRegion::Type,
            body,
        ));
    } else {
        return None;
    };
    if context.uncertain.contains(&owner.id()) {
        return None;
    }
    let mut names = scope(owner, source)?;

    let (_, mut n) = declarator(owner)?;
    loop {
        n = match n.kind() {
            "function_declarator" | "pointer_declarator" => n.child_by_field_name("declarator")?,
            "reference_declarator" | "parenthesized_declarator" => n.named_child(0)?,
            "operator_cast" => {
                let end = n.child_by_field_name("declarator")?.start_byte();
                names.push(source.get(n.start_byte()..end)?.trim_end());
                break;
            }
            "qualified_identifier" => {
                if let Some(scope) = n.child_by_field_name("scope") {
                    names.push(identifier(scope, source)?);
                } else {
                    // A leading :: restarts lookup at global scope, including in friends.
                    names.clear();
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
    Some((
        format!("fn {}", context.canonical(&names.join("::"))),
        kind,
        body,
    ))
}

// Recovery can spend a class's closing brace on a method, leaving later
// methods as apparently valid free functions. Count only grammar tokens
// in damaged siblings: a brace in a string or comment cannot open a scope.
fn unmatched_scope_before(parent: Node, child: Node) -> bool {
    parent
        .children(&mut parent.walk())
        .take_while(|n| *n != child)
        .filter(Node::has_error)
        .flat_map(crate::walk::directive::nodes)
        .filter(|n| !n.is_missing())
        .map(|token| match token.kind() {
            "{" => 1i64,
            "}" => -1,
            _ => 0,
        })
        .sum::<i64>()
        != 0
}

#[aristo::intent(
    "A recovered C++ declaration cannot establish a method's owner when \
     earlier malformed siblings leave unmatched braces. Braces in comments \
     and strings do not affect ownership.",
    verify = "test",
    id = "cpp_recovery_preserves_method_ownership"
)]
fn scope<'s>(owner: Node, source: &'s str) -> Option<Vec<&'s str>> {
    let mut friend = false;
    let mut names = Vec::new();
    let mut child = owner;
    for item in std::iter::successors(owner.parent(), Node::parent) {
        if item.has_error() && unmatched_scope_before(item, child) {
            return None;
        }
        child = item;
        match item.kind() {
            // A friend is a namespace function, not a method of any enclosing class.
            "friend_declaration" => friend = true,
            "namespace_definition" => {
                if let Some(name) = item.child_by_field_name("name") {
                    names.push(source.get(name.byte_range())?);
                }
            }
            "class_specifier" | "struct_specifier" | "union_specifier" if !friend => {
                let name = item.child_by_field_name("name").or_else(|| {
                    let alias = item.parent().filter(|n| n.kind() == "type_definition")?;
                    alias
                        .child_by_field_name("declarator")
                        .filter(|n| n.kind() == "type_identifier")
                })?;
                let start = names.len();
                let mut part = name;
                while part.kind() == "qualified_identifier" {
                    if let Some(owner) = part.child_by_field_name("scope") {
                        names.push(identifier(owner, source)?);
                    }
                    part = part.child_by_field_name("name")?;
                }
                names.push(identifier(part, source)?);
                // The outer walk builds the owner path inside out.
                names[start..].reverse();
            }
            "function_definition" | "lambda_expression" => return None,
            _ => {}
        }
    }
    names.reverse();
    Some(names)
}

fn identifier<'s>(n: Node, source: &'s str) -> Option<&'s str> {
    let name = n.child_by_field_name("name").unwrap_or(n);
    source.get(name.byte_range())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::body_hash;

    #[test]
    fn inline_namespace_members_keep_their_declaring_owner() {
        let src = "namespace api { inline namespace v2 { struct Box { int read(); }; } int Box::read() {return 2;} }\n// @aristo intent(site=\"api::v2::Box::read\", \"read\")";
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows[0].body_hash, body_hash("{return 2;}"));
    }

    #[test]
    fn a_qualified_owner_cannot_steal_a_sibling_declaration() {
        for (decls, site, expected) in [
            ("struct A { struct B; }; struct B { int read(); }; struct A::B { int read() { return 1; } };", "B::read", "int read();"),
            ("namespace A { struct B { int read(); }; } namespace X = A; int X::B::read() { return 1; }", "A::B::read", "{ return 1; }"),
        ] {
            let src = format!("{decls}\n// @aristo intent(site=\"{site}\", \"read\")");
            let rows = (LANGUAGE.extract)(&src).unwrap();
            assert_eq!(rows[0].body_hash, body_hash(expected), "{src}");
        }
        let src = "struct A { struct B; }; struct A::B {\n// @aristo intent(\"nested\")\nint read() { return 1; } };";
        assert_eq!((LANGUAGE.extract)(src).unwrap()[0].site, "fn A::B::read");
    }

    #[test]
    fn a_macro_name_does_not_identify_a_cpp_function() {
        let src = "#define DECLARE(n) n(int x)\n// @aristo intent(\"read\")\nint DECLARE(read) {return x;}";
        let err = (LANGUAGE.extract)(src).unwrap_err().to_string();
        assert!(err.contains("line 2:"), "{err}");
    }

    #[test]
    fn the_named_owner_is_not_the_lexical_parent() {
        for (prefix, suffix, expected) in [
            (
                "namespace api { struct C { ",
                "friend int read(C) { return 5; } }; }",
                "fn api::read",
            ),
            (
                "namespace api { typedef struct { ",
                "int read() { return 5; } } Reader; }",
                "fn api::Reader::read",
            ),
            (
                "namespace api::detail::v2 { ",
                "int read() { return 5; } }",
                "fn api::detail::v2::read",
            ),
        ] {
            let src = format!("{prefix}\n// @aristo intent(\"method\")\n{suffix}");
            let rows = (LANGUAGE.extract)(&src).unwrap();
            assert_eq!(rows[0].site, expected);
            assert_eq!(rows[0].body_hash, body_hash("{ return 5; }"));
        }
        for target in ["int f() { auto inc = [] {", "struct {"] {
            let src = if target.starts_with("int") {
                format!("{target}\n// @aristo intent(\"inner\")\nreturn 5; }}; return inc(); }}")
            } else {
                format!(
                    "{target}\n// @aristo intent(\"inner\")\nint read() {{ return 5; }} }} item;"
                )
            };
            let err = (LANGUAGE.extract)(&src).unwrap_err();
            assert!(err.to_string().contains("line 2:"), "{err}");
        }
    }

    #[test]
    fn macros_and_detached_templates_are_not_targets() {
        for (line, src) in [
            (2, "#define API(f) f\n// @aristo intent(\"inline\")\nint API(name)(void) { return 1; }"),
            (2, "#define A 1 \\\n // @aristo intent(\"one\")\nint f() { return A; }"),
            (2, "#define B 1 \\\n /* @aristo intent(\"one\") */\nint f() { return B; }"),
            (1, "// @aristo intent(\"detached\")\ntemplate<class T>\n\nT get(T n) { return n; }"),
            (1, "// @aristo intent(\"detached\")\n[[nodiscard]]\n\nint get() { return 1; }"),
        ] {
            let err = (LANGUAGE.extract)(src).unwrap_err().to_string();
            assert!(err.contains(&format!("line {line}:")), "{src}: {err}");
        }
        let src = r#"#define API
const char *example = R"ex(
// @aristo intent("not code")
)ex";
API int demo() { return 1; }
// @aristo intent("real")
int ready() { return 2; }"#;
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].site, "fn ready");
    }
    #[test]
    fn prototypes_keep_their_qualified_owner() {
        for (decl, select, expected) in [
            ("namespace N { struct C { int value() const; friend int value(C x) { return 2; } }; }", "N::C::value", "int value() const;"),
            ("struct { int value() { return 2; } } c; int value();", "value", "int value();"),
            ("namespace N { typedef struct { int value() { return 2; } } C; int value(); }", "N::value", "int value();"),
        ] {
            let src = format!("{decl}\n// @aristo intent(site=\"{select}\", \"read\")");
            let rows = (LANGUAGE.extract)(&src).unwrap();
            assert_eq!(rows[0].site, format!("fn {select}"));
            assert_eq!(rows[0].body_hash, body_hash(expected));
        }
    }

    #[test]
    fn a_prototype_only_yields_to_its_own_overload() {
        for decls in [
            "struct C { int read(int); int read(double) { return 7; } };",
            "struct C { int read(int) const; int read(int) { return 7; } };",
            "struct C { int read(int) &; int read(int) && { return 7; } };",
            "struct C { int read(int); int read(double); };",
        ] {
            let src = format!("{decls}\n// @aristo intent(site=\"C::read\", \"overload\")");
            let err = (LANGUAGE.extract)(&src).unwrap_err().to_string();
            assert!(err.contains("line 2: ambiguous"), "{err}");
        }
        let src = "struct C { int read(int) const; }; int C::read(int x) const { return x; }\n// @aristo intent(site=\"C::read\", \"reader\")";
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows[0].body_hash, body_hash("{ return x; }"));
    }

    #[test]
    fn types_and_methods_have_separate_qualified_sites() {
        let src = r#"namespace data {
// @aristo intent("box")
struct Box { int value() const { return 3; } };
// @aristo intent("reader")
class Reader { public: int get() const { return 1; } };
// @aristo intent(site="data::Box::value", "read")
}"#;
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].site, "struct data::Box");
        assert_eq!(
            rows[0].body_hash,
            body_hash("{ int value() const { return 3; } }")
        );
        assert_eq!(rows[1].site, "class data::Reader");
        assert_eq!(rows[2].site, "fn data::Box::value");
        assert_eq!(rows[2].body_hash, body_hash("{ return 3; }"));
    }

    #[test]
    fn template_and_non_template_calls_are_distinct() {
        for decls in [
            "template<class T> int read(int); int read(int) { return 7; }",
            "struct read {}; int read(int) { return 7; }",
            "int read(int); template<class T> int read(int) { return 7; }",
            "template<class T> int read(T x); template<> int read<int>(int x) { return x; }",
        ] {
            let src = format!("{decls}\n// @aristo intent(site=\"read\", \"overload\")");
            let err = (LANGUAGE.extract)(&src).unwrap_err().to_string();
            assert!(err.contains("line 2: ambiguous"), "{err}");
        }
        let src = "template<class T> struct C { void set(T); }; template<class T> void C<T>::set(T x) { apply(x); }\n// @aristo intent(site=\"C::set\", \"set\")";
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows[0].body_hash, body_hash("{ apply(x); }"));
    }
    #[test]
    fn deleted_and_defaulted_overloads_are_visible_but_have_no_body() {
        let src = "struct C {\n// @aristo intent(\"default\")\nC() = default;\n// @aristo intent(\"deleted\")\nC(int) = delete;\nC(double) {}\n};";
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows[0].body_hash, body_hash("C() = default;"));
        assert_eq!(rows[1].body_hash, body_hash("C(int) = delete;"));
        let named = format!("{src}\n// @aristo intent(site=\"C::C\", \"which constructor?\")");
        let err = (LANGUAGE.extract)(&named).unwrap_err().to_string();
        assert!(err.contains("line 8: ambiguous"), "{err}");
    }

    #[test]
    fn conversion_and_call_operators_are_distinct() {
        let src = r#"struct Number {
    // @aristo intent("conversion")
    explicit operator bool() const { return n != 0; }
    int n;
    // @aristo intent("invocation")
    int operator()() const { return n; }
};
// @aristo intent(site="Number::operator bool", "status")
// @aristo intent(site="Number::operator()", "call")"#;
        let rows = (LANGUAGE.extract)(src).unwrap();
        assert_eq!(rows.len(), 4);
        for pair in rows.chunks_exact(2) {
            assert_eq!(pair[0].site, "fn Number::operator bool");
            assert_eq!(pair[0].body_hash, body_hash("{ return n != 0; }"));
            assert_eq!(pair[1].site, "fn Number::operator()");
            assert_eq!(pair[1].body_hash, body_hash("{ return n; }"));
        }
    }
}
