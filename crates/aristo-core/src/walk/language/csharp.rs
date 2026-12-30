//! C# method bodies, including local and expression-bodied functions.

use super::comments::{self, Target};
use super::{root_file, Counter, SourceLanguage};
use crate::index::CoveredRegion;
use tree_sitter::Node;

type FileNamespace = std::cell::OnceCell<Option<String>>;

pub(super) const LANGUAGE: SourceLanguage = SourceLanguage {
    name: "C#",
    extensions: &["cs"],
    syntax: super::Syntax::Inline(
        r#"# Aristo annotation syntax — C# (alpha)
class Cart {
    // @aristo assume("The quantity is initialized.")
    // @aristo intent("Empty means a quantity of zero.", verify = "neural", id = "empty_is_zero")
    bool Empty(int quantity) => quantity == 0;
}

Use consecutive // lines with no blank before the declaration or statement.
For a named target put site = "Cart.Empty(int)" before the claim text.
Use explicit stable ids for overloads. A partial type claim covers one declaration.
"#,
    ),
    infer_from_source: true,
    ignored_dirs: &[],
    manifest: |root| root_file(root, &["csproj", "sln", "slnx"]),
    build_output: &["**/bin/**", "**/obj/**"],
    strict_utf8: false,
    extract: |s| {
        let ns = FileNamespace::new();
        comments::extract(
            s,
            "C#",
            grammar(),
            crate::walk::directive::Style::Slash,
            |_, n, _| Some(n),
            &|n, src| region(n, src, &ns),
            &comments::Selector {
                normalize: unescape,
                unavailable: |_, _| None,
                identify: selector,
            },
        )
    },
    counter: Counter::Tree {
        grammar: |_| grammar(),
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

#[aristo::intent(
    "A C# expression body excludes the arrow and terminating semicolon. A statement claim covers only that statement, not its enclosing method.",
    verify = "test",
    id = "csharp_expression_and_statement_boundaries"
)]
fn region<'t>(n: Node<'t>, source: &str, ns: &FileNamespace) -> Option<Target<'t>> {
    use CoveredRegion::*;
    if callable(n) {
        return Some((
            format!("fn {}", qualified(n, source, ns)),
            Function,
            body(n).unwrap_or(n),
        ));
    }
    match n.kind() {
        "property_declaration" => Some((format!("field {}", qualified(n, source, ns)), Field, n)),
        "class_declaration"
        | "struct_declaration"
        | "enum_declaration"
        | "interface_declaration"
        | "record_declaration" => {
            let kind = n.kind().strip_suffix("_declaration")?;
            Some((format!("{kind} {}", qualified(n, source, ns)), Type, n))
        }
        "block" => statement(n, source, ns),
        kind if kind.ends_with("_statement") => statement(n, source, ns),
        _ => None,
    }
}

fn statement<'t>(n: Node<'t>, source: &str, ns: &FileNamespace) -> Option<Target<'t>> {
    let owner = std::iter::successors(n.parent(), Node::parent)
        .take_while(|n| {
            !matches!(
                n.kind(),
                "lambda_expression" | "anonymous_method_expression"
            )
        })
        .find(|&item| callable(item))?;
    Some((
        format!("fn {}", qualified(owner, source, ns)),
        CoveredRegion::Statement,
        n,
    ))
}

fn qualified(node: Node, source: &str, ns: &FileNamespace) -> String {
    let mut names = Vec::new();
    for n in std::iter::successors(Some(node), Node::parent) {
        if n.kind() == "compilation_unit" {
            // In grammar ABI 14 a file-scoped namespace is a sibling, not a parent.
            let file = ns.get_or_init(|| {
                n.named_children(&mut n.walk())
                    .find(|x| x.kind() == "file_scoped_namespace_declaration")
                    .and_then(|x| x.child_by_field_name("name"))
                    .map(|name| unescape(&source[name.byte_range()]))
            });
            if let Some(name) = file {
                names.push(name.clone());
            }
        }
        if n.kind() == "accessor_declaration" {
            continue;
        }
        let Some(name) = n.child_by_field_name("name") else {
            continue;
        };
        let mut part = if n.kind() == "constructor_declaration" {
            "<init>".to_owned()
        } else {
            unescape(&source[name.byte_range()])
        };
        if let Some(params) = n.child_by_field_name("parameters").filter(|_| callable(n)) {
            part.push_str(&parameters(params, source, false));
        }
        names.push(part);
    }
    names.reverse();
    names.join(".")
}

fn passing_mode<'s>(p: Node, source: &'s str) -> Option<&'s str> {
    p.named_children(&mut p.walk())
        .filter(|n| n.kind() == "modifier")
        .map(|n| &source[n.byte_range()])
        .find(|s| matches!(*s, "ref" | "in" | "out"))
}

fn parameters(params: Node, source: &str, include_modes: bool) -> String {
    let mut types = Vec::new();
    for p in params
        .named_children(&mut params.walk())
        .filter(|n| n.kind() == "parameter")
    {
        let Some(ty) = p.child_by_field_name("type") else {
            if include_modes {
                types.push(source[p.byte_range()].to_owned());
            }
            continue;
        };
        let ty = &source[ty.byte_range()];
        if let (true, Some(mode)) = (include_modes, passing_mode(p, source)) {
            types.push(format!("{mode} {ty}"));
        } else {
            types.push(ty.to_owned());
        }
    }
    // A trailing params array's fields live on the parameter list itself.
    if let Some(ty) = params.child_by_field_name("type") {
        types.push(source[ty.byte_range()].to_owned());
    }
    format!("({})", types.join(","))
}

fn unescape(name: &str) -> String {
    let mut result = String::with_capacity(name.len());
    let mut rest = name;
    while let Some((prefix, suffix)) = rest.split_once('\\') {
        result.push_str(prefix);
        let width = if suffix.starts_with('U') { 8 } else { 4 };
        let value = suffix
            .strip_prefix(['u', 'U'])
            .and_then(|s| s.get(..width))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        if let Some(ch) = value {
            result.push(ch);
            rest = &suffix[width + 1..];
        } else {
            result.push('\\');
            rest = suffix;
        }
    }
    result.push_str(rest);
    // C# drops Unicode formatting characters when comparing identifiers.
    // A verbatim identifier can name an ordinary type (@Box == Box) or
    // deliberately escape a predefined type keyword (@int != int).
    use icu_properties::{props::GeneralCategory, CodePointMapData};
    let category = CodePointMapData::<GeneralCategory>::new();
    result.retain(|ch| ch.is_ascii() || category.get(ch) != GeneralCategory::Format);
    if !result.contains('@') {
        return result;
    }
    let mut parts = result.split('@');
    let mut canonical = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let token = part
            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .next()
            .unwrap_or_default();
        if matches!(
            token,
            "bool"
                | "byte"
                | "sbyte"
                | "char"
                | "decimal"
                | "double"
                | "float"
                | "int"
                | "uint"
                | "nint"
                | "nuint"
                | "long"
                | "ulong"
                | "short"
                | "ushort"
                | "object"
                | "string"
                | "void"
                | "dynamic"
        ) {
            canonical.push('@');
        }
        canonical.push_str(part);
    }
    canonical
}

// The public site uses the declared identifier. Identity also
// includes each owner's generic arity, interface and passing modes.
fn selector(node: Node, name: &str, source: &str) -> (String, Vec<String>) {
    // Walk the rendered path from the inside out. Each callable emitted
    // one complete parameter list, so tuples and comments cannot split it.
    let mut signed = name.to_owned();
    let mut end = signed.len();
    let mut bare = None;
    for owner in std::iter::successors(Some(node), Node::parent)
        .filter(|&n| callable(n) && n.child_by_field_name("name").is_some())
    {
        let Some(params) = owner.child_by_field_name("parameters") else {
            continue;
        };
        let display = parameters(params, source, false);
        let start = signed[..end]
            .rfind(&display)
            .expect("qualified emitted the parameter list");
        let signature = parameters(params, source, true);
        signed.replace_range(start..start + display.len(), &signature);
        if owner == node {
            bare = Some(signature);
        }
        end = start;
    }
    let mut key = unescape(&signed);
    let mut spellings = Vec::new();
    if let Some(suffix) = bare {
        if let Some(prefix) = signed.strip_suffix(&suffix) {
            spellings.push(prefix.to_owned());
        }
    }
    spellings.push(signed);

    for owner in std::iter::successors(Some(node), Node::parent) {
        if owner.child_by_field_name("name").is_none() {
            continue;
        }
        key.push('|');
        key.push_str(owner.kind());
        for part in owner.named_children(&mut owner.walk()) {
            match part.kind() {
                "type_parameter_list" => {
                    let arity = part
                        .named_children(&mut part.walk())
                        .filter(|n| n.kind() == "type_parameter")
                        .count();
                    key.push_str(&format!("<{arity}>"));
                }
                "explicit_interface_specifier" => key.push_str(&source[part.byte_range()]),
                _ => {}
            }
        }
    }
    (key, spellings)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn extract(
        source: &str,
    ) -> Result<Vec<crate::walk::ExtractedAnnotation>, crate::walk::fs::SourceError> {
        (LANGUAGE.extract)(source)
    }
    use crate::hash::body_hash;
    use crate::index::CoveredRegion::*;

    #[test]
    fn verbatim_type_names_are_not_predefined_types() {
        for ty in ["int", "string", "bool", "decimal", "object", "nuint"] {
            let src = format!("class @{ty} {{}} abstract class C {{ public abstract int Read({ty} n); public int Read(@{ty} other) => 55; }}");
            for (param, body) in [
                (ty.to_owned(), format!("public abstract int Read({ty} n);")),
                (format!("@{ty}"), "55".to_owned()),
            ] {
                let input = format!("{src}\n// @aristo intent(site=\"C.Read({param})\", \"read\")");
                assert_eq!(extract(&input).unwrap()[0].body_hash, body_hash(&body));
            }
            let only = format!("class @{ty} {{}} class C {{ int Read(@{ty} n) => 55; }}\n// @aristo intent(site=\"C.Read({ty})\", \"read\")");
            assert!(extract(&only).unwrap_err().to_string().contains("line 2:"));
        }
        let src = "class @Box { int @Read(List<@Word> x) => 7; }\n// @aristo intent(site=\"Box.Read(List<Word>)\", \"load\")";
        assert_eq!(extract(src).unwrap()[0].body_hash, body_hash("7"));
    }

    #[test]
    fn format_characters_do_not_create_another_identifier() {
        for spelling in [r"P\u200Ding", r"P\u2060ing", r"P\U000E0001ing"] {
            let src = format!("class C {{ int {spelling}(int n) => 1; int Ping(string n) => 2; }}\n// @aristo intent(site=\"C.Ping\", \"read\")");
            assert!(extract(&src)
                .unwrap_err()
                .to_string()
                .contains("line 2: ambiguous"));
        }
    }

    #[test]
    fn selectors_include_the_passing_mode_of_each_enclosing_function() {
        let src = "namespace Api; class Db { int Find(int n) => 3; int Find(ref int n) { int Map(in int x) { int Row() => 4; return Row(); } return Map(n); } }";
        for site in [
            "Api.Db.Find(int).Map(in int).Row",
            "Api.Db.Find(ref int).Map(int).Row()",
        ] {
            let input = format!("{src}\n// @aristo intent(site=\"{site}\", \"row\")");
            assert!(extract(&input).unwrap_err().to_string().contains("line 2:"));
        }
        let input = format!(
            "{src}\n// @aristo intent(site=\"Api.Db.Find(ref int).Map(in int).Row\", \"row\")"
        );
        let row = &extract(&input).unwrap()[0];
        assert_eq!(row.site, "fn Api.Db.Find(int).Map(int).Row()");
        assert_eq!(row.body_hash, body_hash("4"));
    }

    #[test]
    fn escaped_names_cannot_hide_a_competing_overload() {
        for spelling in [r"\u0046", r"@\U00000046"] {
            let src = format!("class C {{ int {spelling}(int x) => 1; int F(double x) => 2; }}\n// @aristo intent(site=\"C.F\", \"which?\")");
            let err = extract(&src).expect_err(&src).to_string();
            assert!(err.contains("line 2:"), "{err}");
        }
    }

    #[test]
    fn a_value_selector_does_not_name_a_reference_parameter() {
        let src = "class C { int Read(ref int x) => x; }\n// @aristo intent(site=\"C.Read(int)\", \"by value\")";
        assert!(extract(src).unwrap_err().to_string().contains("line 2:"));
        let by_ref = src.replace("Read(int)", "Read(ref int)");
        assert_eq!(extract(&by_ref).unwrap()[0].body_hash, body_hash("x"));
    }

    #[test]
    fn declared_sites_use_identifier_values_not_accessors_or_escape_prefixes() {
        let src = "class C { public int Value { get {\n// @aristo intent(\"local\")\nint @Run() => 17; return Run(); } } }";
        let row = &extract(src).unwrap()[0];
        assert_eq!(row.site, "fn C.Value.Run()");
        assert_eq!(row.body_hash, body_hash("17"));
    }

    #[test]
    fn selectors_keep_distinct_callables_even_when_display_names_match() {
        for (decls, site) in [
            ("abstract class C { public abstract int F(int n); public int F(ref int n) => 2; }", "C.F"),
            ("abstract class C { public abstract int F(); public int F<T>() => 2; }", "C.F()"),
            ("abstract class C { public abstract int F(); } class C<T> { public int F() => 2; }", "C.F"),
            ("interface I { int F(); } abstract class C : I { public abstract int F(); int I.F() => 2; }", "C.F"),
            ("class C { int @F(int x) => 1; int F(float x) => 2; }", "C.F"),
            ("class C { int F(int x) => 1; int F((int /*)*/,int) x) => 2; }", "C.F"),
            ("abstract class C { public abstract int F(); public int F(__arglist) => 2; }", "C.F"),
            ("partial class C { partial void F(int n); partial void F(int n) {} partial void F<T>(int n); }", "C.F"),
            ("class C { public int F { get; } } class C<T> { public int F() => 2; }", "C.F"),
        ] {
            let src = format!("{decls}\n// @aristo intent(site=\"{site}\", \"which?\")");
            let err = extract(&src).expect_err(&src).to_string();
            assert!(err.contains("line 2: ambiguous"), "{src}: {err}");
        }
        let src = "class C { int @F(int i) => 1; int F(float n) => 2; }\n// @aristo intent(site=\"C.F(int)\", \"integer\")";
        assert_eq!(extract(src).unwrap()[0].body_hash, body_hash("1"));
    }

    #[test]
    fn anonymous_bodies_do_not_borrow_a_method_site() {
        for prefix in ["() =>", "delegate"] {
            let src = format!("class C {{ void Run() {{ System.Action f = {prefix} {{\n// @aristo intent(\"anonymous\")\nreturn; }}; }} }}");
            assert!(extract(&src).unwrap_err().to_string().contains("line 2:"));
        }
    }

    #[test]
    fn annotations_require_adjacent_declarations() {
        let source =
            "class C {\n// @aristo intent(\"value\")\n[System.Obsolete]\n\npublic int F() => 1; }";
        let err = extract(source).unwrap_err().to_string();
        assert!(err.contains("line 2: detached"), "{err}");
        let adjacent = source.replace("\n\n", "\n/// Description\n");
        assert_eq!(extract(&adjacent).unwrap()[0].body_hash, body_hash("1"));
        let trailing = "class C {\nint F() => 1; // @aristo intent(\"trailing\")\nint G() => 2; }";
        assert!(extract(trailing)
            .unwrap_err()
            .to_string()
            .contains("line 2: trailing"));
    }

    #[test]
    fn recovered_code_distinguishes_raw_string_examples_from_claims() {
        let source = r#"class C {
            const string Doc = """
                // @aristo intent("example")
                """;
            // @aristo intent("real")
            string F() => Doc;
            int bad = ;
        }"#;
        let rows = extract(source).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].body_hash, body_hash("Doc"));
    }

    #[test]
    fn file_namespace_cache_records_absence_too() {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&grammar()).unwrap();
        for (prefix, expected) in [("", None), ("namespace N;\n", Some("N"))] {
            let source = format!("{prefix}class A {{}} class B {{}}");
            let tree = parser.parse(&source, None).unwrap();
            let cache = FileNamespace::new();
            let root = tree.root_node();
            for class in root
                .named_children(&mut root.walk())
                .filter(|n| n.kind() == "class_declaration")
            {
                let _ = qualified(class, &source, &cache);
                assert_eq!(cache.get().unwrap().as_deref(), expected);
            }
        }
    }

    #[test]
    fn params_arrays_contribute_one_parameter_to_each_qualified_site() {
        let source = r#"class Log {
            // @aristo intent("ctor")
            Log(params string[] messages) {}
            // @aristo intent("method")
            int Write(int level, params object?[] values) {
                // @aristo intent("local")
                int Count(params object?[] xs) => xs.Length;
                return Count(values);
            }
        }
        // @aristo assume(site="Log.Write(int,object?[])", "selected")"#;
        let rows = extract(source).unwrap();
        assert_eq!(rows[0].site, "fn Log.<init>(string[])");
        assert_eq!(rows[1].site, "fn Log.Write(int,object?[])");
        assert_eq!(rows[2].site, "fn Log.Write(int,object?[]).Count(object?[])");
        assert_eq!(rows[1].body_hash, rows[3].body_hash);
    }

    #[test]
    fn syntax_boundaries() {
        let src = include_str!("../../../tests/fixtures/csharp/targets.cs");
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
    fn tuple_types_do_not_hide_an_overload_from_a_bare_selector() {
        let methods = "int Read((int row,int col) cell) => 2;";
        let select = "// @aristo intent(site=\"C.Read\", \"cell\")";
        let single = format!("class C {{ {methods} }}\n{select}");
        assert_eq!(extract(&single).unwrap()[0].body_hash, body_hash("2"));
        let overloads = format!("class C {{ int Read(int i) => 1; {methods} }}\n{select}");
        let error = extract(&overloads).unwrap_err().to_string();
        assert!(error.contains("line 2: ambiguous"), "{error}");
        let nested = "class C { void F(int i) { int Read((int,int) cell) => 3; } }\n// @aristo intent(site=\"C.F(int).Read\", \"nested\")";
        assert_eq!(extract(nested).unwrap()[0].body_hash, body_hash("3"));
    }

    #[test]
    fn a_partial_implementation_matches_only_its_own_signature() {
        let source = "partial class A { partial void F(int x); partial void F(int x) {} }\n// @aristo intent(site=\"A.F(int)\", \"method\")";
        assert_eq!(extract(source).unwrap()[0].body_hash, body_hash("{}"));
    }

    #[test]
    fn select_a_specific_overload_across_the_file() {
        let rows = extract("class C { void F(){} int F(int i) => i; }\n// @aristo assume(site = \"C.F(int)\", \"x\")").unwrap();
        assert_eq!(rows[0].body_hash, body_hash("i"));
    }
}
