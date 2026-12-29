use super::*;
use crate::hash::{body_hash, text_hash};
use crate::index::{
    AnnotationKind,
    CoveredRegion::{self, *},
};
use crate::walk::extract::{AnnotationForm, ParentRaw};

fn extract(source: &str) -> Vec<ExtractedAnnotation> {
    parity::compare(source, TsDialect::TypeScript).unwrap()
}

fn check(ann: &ExtractedAnnotation, site: &str, region: CoveredRegion, body: &str) {
    assert_eq!(ann.site, site);
    assert_eq!(ann.covered_region, region, "{site}");
    assert_eq!(ann.body_hash, body_hash(body), "{site}: {body:?}");
}

fn rejects(source: &str, line: usize) {
    let result = parity::compare(source, TsDialect::TypeScript);
    assert!(
        matches!(&result, Err(ExtractError::TsParse(msg)) if msg.contains(&format!("line {line}"))),
        "{source:?}: {result:?}"
    );
}

#[test]
fn stacked_multiline_directives_keep_arguments_lines_and_body_bytes() {
    let src = concat!(
        "\u{feff}\t// @aristo intent(\"hello  (世界) \\\" )\r\n",
        "\t//    again\", verify = \"test\",\r\n",
        "// id = \"hello\", parent = [\"one\", \"two\"])\r\n",
        "// @aristo assume(\"ambient\")\r\n",
        "// ordinary comment\r\n",
        "/** API\r\n * docs */\r\n",
        "export async function 例() {\r\n\treturn 'λ';\r\n}\r\n",
    );
    let anns = extract(src);
    assert_eq!(anns.len(), 2);
    for ann in &anns {
        check(ann, "fn 例", Function, "{\r\n\treturn 'λ';\r\n}");
        assert_eq!(ann.form, AnnotationForm::Attribute);
    }
    assert_eq!(anns[0].kind, AnnotationKind::Intent);
    assert_eq!(anns[0].line, 1);
    assert_eq!(anns[0].text, "hello  (世界) \" ) again");
    assert_eq!(anns[0].text_hash, text_hash("hello (世界) \" ) again"));
    assert_eq!(anns[0].verify.as_deref(), Some("\"test\""));
    assert_eq!(anns[0].id.as_deref(), Some("hello"));
    assert_eq!(
        anns[0].parent,
        Some(ParentRaw::Multiple(vec!["one".into(), "two".into()]))
    );
    assert_eq!(anns[1].kind, AnnotationKind::Assume);
    assert_eq!(anns[1].line, 4);
}

#[test]
fn site_overrides_adjacency_both_ways_in_directive_order() {
    let anns = extract(
        r#"// @aristo intent(site = "C.run", "first")
// @aristo assume("second")
function f() {
    // @aristo intent(site = "C", "third")
    return;
}
class C { run() {} }
// @aristo intent(site = "f", "fourth")"#,
    );
    assert_eq!(
        anns.iter()
            .map(|a| (a.site.as_str(), a.line))
            .collect::<Vec<_>>(),
        [("fn C.run", 1), ("fn f", 2), ("class C", 4), ("fn f", 8)]
    );
}

#[test]
fn malformed_or_targetless_reports_directive_line() {
    for tail in [
        "intent(\"ok\")\n\nfunction f() {}",
        "intent(\"ok\")\n// x\n \t\nclass C {}",
        "assume(\"x\")\n/** doc */",
        "intent(\"x\")\n@dec\n\nclass C {}",
        "intent(site = \"no\", \"x\")\nfunction f() {}",
        "intent(\"x\", bad = 3)\nconst x = 1;",
        "intent(\"x\", site = \"f\")\nfunction f() {}",
        "intent(nope)\nreturn;",
        "assume(\"x\"\n// , id = \"id\"\nfunction f() {}",
        "intent(\"x\"\n\n// )\nfunction f() {}",
        "intent \"x\"\nconst x = 1;",
        "intent(\"x\"))\nvar a;",
        "intent(\"x\") trailing\nconst x = 1;",
    ] {
        rejects(&format!("// header\n// @aristo {tail}"), 2);
    }
}

#[test]
fn syntax_errors_are_local_to_target() {
    rejects("// @aristo intent(\"x\")\nfunction f() { const a = ; }", 1);
    rejects("// @aristo intent(\"x\")\nfunction f() { return 1;", 1);
    rejects("// @aristo intent(\"x\")\n???\nfunction f() {}", 1);
    let anns = extract("const bad = ;\n// @aristo intent(\"ok\")\nfunction ok() {}\nconst x = ;");
    check(&anns[0], "fn ok", Function, "{}");
}

#[test]
fn only_line_comments_in_code_are_directives() {
    let src = r#"const a = '// @aristo intent("string")';
const b = `
// @aristo intent("template")
`;
const c = /\/\/ @aristo intent("regex")/;
const d = <div>
// @aristo intent("jsx text")
</div>;
/* // @aristo intent("block") */
/**
// @aristo intent("doc")
*/
// @aristo inspect(field = "x")
// @aristo intentional("not the keyword")
// @aristo intent("real")
export const App = () => <p>{a}</p>;"#;
    let anns = parity::compare(src, TsDialect::Tsx).unwrap();
    assert_eq!(anns.len(), 1);
    check(&anns[0], "fn App", Function, "<p>{a}</p>");
}

#[test]
fn uses_exact_target_node_bytes() {
    for (code, site, region, body) in [
        ("function f() {  }", "fn f", Function, "{  }"),
        (
            "export default async function* () { yield 1; }",
            "fn default",
            Function,
            "{ yield 1; }",
        ),
        ("export default function g() {}", "fn g", Function, "{}"),
        (
            "export default function () {}",
            "fn default",
            Function,
            "{}",
        ),
        (
            "export let f = async (s: string) => ({ s });",
            "fn f",
            Function,
            "({ s })",
        ),
        (
            "var h = function named() { return 0; };",
            "fn h",
            Function,
            "{ return 0; }",
        ),
        (
            "const f = () => { run(); };",
            "fn f",
            Function,
            "{ run(); }",
        ),
        (
            "@d()\n@e\nexport abstract class C { }",
            "class C",
            Type,
            "{ }",
        ),
        (
            "export interface A<T> { x: T }",
            "interface A",
            Type,
            "{ x: T }",
        ),
        (
            "type Alias = string | number;",
            "type Alias",
            Type,
            "string | number",
        ),
        ("export const enum E { A, B }", "enum E", Type, "{ A, B }"),
        ("namespace A.B { }", "mod A.B", ModuleInlineBody, "{ }"),
        ("module M {}", "mod M", ModuleInlineBody, "{}"),
        ("declare module \"x\" { }", "mod x", ModuleInlineBody, "{ }"),
        (
            "export const y = 4;",
            "const y",
            Statement,
            "export const y = 4;",
        ),
        ("let z: number;", "const z", Statement, "let z: number;"),
        ("var v;", "const v", Statement, "var v;"),
        ("run(x);", "stmt", Statement, "run(x);"),
        (
            "export { a as b };",
            "stmt",
            Statement,
            "export { a as b };",
        ),
        (
            "const A = class {};",
            "const A",
            Statement,
            "const A = class {};",
        ),
    ] {
        let anns = extract(&format!(
            "// @aristo intent(\"x\")\n{code} // not part of the body"
        ));
        assert_eq!(anns.len(), 1, "{code}");
        check(&anns[0], site, region, body);
    }
}

#[test]
fn overloads_use_implementation_but_ambient_signatures_keep_entire_declaration() {
    let decl = "export declare function f(): void;";
    let anns = extract(&format!("// @aristo intent(\"a\")\n{decl}"));
    check(&anns[0], "fn f", Function, decl);
    let anns = extract(
        r#"// @aristo intent("g")
export function g(a: number): string;
export function g(a: string): string;
export function g(a: any) { return String(a); }
declare module "foo" {
    // @aristo assume("api")
    function h(): number;
}
class C {
    // @aristo intent("method")
    f(x: string): void;
    f(x: any) { g(x); }
}"#,
    );
    assert_eq!(anns.len(), 3);
    check(&anns[0], "fn g", Function, "{ return String(a); }");
    check(&anns[1], "fn h", Function, "function h(): number;");
    check(&anns[2], "fn C.f", Function, "{ g(x); }");
}

#[test]
fn members_are_qualified_and_exclude_sibling_delimiters() {
    for (class, code, site, region, body) in [
        (
            "abstract class A",
            "abstract foo(): T;",
            "fn A.foo",
            Function,
            "abstract foo(): T",
        ),
        (
            "declare class A",
            "run(): void;",
            "fn A.run",
            Function,
            "run(): void",
        ),
        (
            "class A",
            "constructor() {}",
            "fn A.constructor",
            Function,
            "{}",
        ),
        (
            "class A",
            "get x() {return 1;}",
            "fn A.x",
            Function,
            "{return 1;}",
        ),
        ("class A", "set x(n: number) {}", "fn A.x", Function, "{}"),
        (
            "class A",
            "@log\nstatic #f() { }",
            "fn A.#f",
            Function,
            "{ }",
        ),
        ("class A", "static x = () => 1;", "fn A.x", Function, "1"),
        (
            "class A",
            "x = function() {f()};",
            "fn A.x",
            Function,
            "{f()}",
        ),
        (
            "class A",
            "#n: number = 1;",
            "field A.#n",
            Field,
            "#n: number = 1",
        ),
        ("const A = class", "go() {}", "fn A.go", Function, "{}"),
        ("const A =", "go() {},", "fn A.go", Function, "{}"),
        ("const A =", "go: () => 3,", "fn A.go", Function, "3"),
        ("enum A", "X,", "field A.X", Field, "X"),
        ("enum A", "Y = 2,", "field A.Y", Field, "Y = 2"),
    ] {
        let anns = extract(&format!("{class} {{\n// @aristo intent(\"x\")\n{code}\n}}"));
        assert_eq!(anns.len(), 1, "{code}");
        check(&anns[0], site, region, body);
    }
}

#[test]
fn statements_attach_in_the_innermost_function_across_control_flow() {
    let anns = extract(
        r#"class C {
  run() {
    if (ok) {
      // @aristo intent("if")
      const n = count();
    }
    for (;;) {
      // @aristo intent("for")
      break;
    }
    while (ok) {
      // @aristo intent("while")
      tick();
    }
    try {
      // @aristo intent("try")
      check();
    } catch (err) {
      // @aristo intent("catch")
      throw err;
    }
    switch (v) {
      case 1:
        // @aristo intent("case")
        return 1;
    }
    const inner = () => {
      // @aristo intent("arrow")
      return 2;
    };
  }
}"#,
    );
    let bodies = [
        "const n = count();",
        "break;",
        "tick();",
        "check();",
        "throw err;",
        "return 1;",
        "return 2;",
    ];
    assert_eq!(anns.len(), bodies.len());
    for (ann, body) in anns.iter().zip(bodies) {
        assert_eq!(ann.form, AnnotationForm::Statement);
        let site = if ann.text == "arrow" {
            "fn inner"
        } else {
            "fn C.run"
        };
        check(ann, site, Statement, body);
    }
}

#[test]
fn export_list_has_no_named_declaration() {
    rejects(
        "const x = 2;\n// @aristo intent(site = \"y\", \"alias\")\nexport { x as y };",
        2,
    );
}

#[test]
fn never_panics_on_truncated_or_byte_mangled_sources() {
    let mut src = String::from("// @aristo intent(\"a typed cache\")\nexport class Cache<T> {\n");
    for i in 0..12 {
        src.push_str(&format!(
            r#"    // @aristo intent("returns the latest 🗝️",
    //      verify = "test", id = "read_{i}")
    async read{i}(key: string): Promise<T | null> {{
        const entry = await this.store.get(key);
        if (entry) {{
            // @aristo assume("café")
            return entry as T;
        }}
        return null;
    }}
"#
        ));
    }
    src.push('}');
    assert_eq!(extract(&src).len(), 25);
    for end in 0..=src.len() {
        let _ = extract_from_ts_source(
            &String::from_utf8_lossy(&src.as_bytes()[..end]),
            TsDialect::TypeScript,
        );
    }
    let mut seed = 0xdead_beef_u32;
    for _ in 0..128 {
        let mut bytes = src.as_bytes().to_vec();
        for _ in 0..32 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = seed as usize % bytes.len();
            bytes[i] = (seed >> 24) as u8;
        }
        let _ = extract_from_ts_source(&String::from_utf8_lossy(&bytes), TsDialect::Tsx);
    }
}

#[test]
fn file_and_module_names_take_precedence_over_locals() {
    let anns = extract(
        r#"function f() {
    const run = 1;
    const marker = 2;
}
export function run() { go(); }
namespace M { export const marker = 'm'; }
// @aristo intent(site = "run", "api")
// @aristo intent(site = "marker", "exported")
"#,
    );
    check(&anns[0], "fn run", Function, "{ go(); }");
    check(
        &anns[1],
        "const marker",
        Statement,
        "export const marker = 'm';",
    );
}

#[test]
fn bodyless_ambient_module_covers_whole_statement() {
    let anns = extract("// @aristo assume(\"shim\")\ndeclare module '*.css';\n");
    check(&anns[0], "stmt", Statement, "declare module '*.css';");
}

#[test]
fn overloads_do_not_search_past_other_items() {
    let decl = "function f(): void;";
    let anns = extract(&format!(
        "// @aristo intent(\"x\")\n{decl}\nlet x;\nfunction f() {{}}"
    ));
    check(&anns[0], "fn f", Function, decl);
}

#[test]
fn internal_comments_are_significant_but_trailing_extras_are_not() {
    let anns =
        extract("// @aristo intent(\"x\")\nfunction f() { /* keep */ } /* skip */ // also skip\n");
    check(&anns[0], "fn f", Function, "{ /* keep */ }");
}

#[test]
fn adversarial_expression_depth_is_a_diagnostic() {
    let source = format!(
        "// @aristo intent(\"x\", verify = {}true{})\nconst x = 0;",
        "(".repeat(10_000),
        ")".repeat(10_000)
    );
    rejects(&source, 1);
}

#[test]
fn only_bound_methods_and_arrows_have_object_sites() {
    let anns = extract(
        r#"const o = {
    get length() {
        // @aristo intent("getter")
        return 1;
    },
    get() {
        // @aristo intent("method")
        return 2;
    },
    go: () => {
        // @aristo intent("arrow")
        return 3;
    }
}
export default {
    run() {
        // @aristo intent("unbound")
        return 4;
    }
};
"#,
    );
    assert_eq!(
        anns.iter().map(|a| a.site.as_str()).collect::<Vec<_>>(),
        ["fn anonymous", "fn o.get", "fn o.go", "fn anonymous"]
    );
}

#[test]
fn selectors_cover_secondary_variable_bindings_by_name() {
    let anns = extract(
        r#"// @aristo intent(site = "second", "returns two")
export const first = 1, second = () => 2;
"#,
    );
    check(&anns[0], "fn second", Function, "2");
}

#[test]
fn continuations_never_swallow_another_directive() {
    let first = "// @aristo intent(\"a\", // details\n";
    rejects(
        &format!("{first}// @aristo intent(\"b\")\nfunction f() {{}}"),
        1,
    );
    let rows = extract(&format!("{first}// id=\"first\")\nfunction f() {{}}"));
    assert_eq!(rows[0].id.as_deref(), Some("first"));
}

#[test]
fn trailing_directives_do_not_claim_the_next_function() {
    rejects(
        "function a() {} // @aristo intent(\"a\")\nfunction b() {}",
        1,
    );
    rejects(
        "function a() {} // @aristo intent(\"a\"\n// )\nfunction b() {}",
        1,
    );

    rejects(
        "function a() {\n// @aristo intent(\"b\")\n}\nfunction b() {}",
        2,
    );
}

#[test]
fn overload_implementation_does_not_hide_a_broken_signature() {
    rejects(
        "// @aristo intent(\"x\")\nfunction f(x: ): void;\nfunction f(x: any) {}",
        1,
    );
}

#[test]
fn unrelated_errors_do_not_rename_statement_owners_or_hide_explicit_sites() {
    let anns = extract(
        r#"const f = () => {
    const broken = ;
    // @aristo intent("valid")
    return 1;
};
const missing = ;
function ok() {}
// @aristo assume(site = "ok", "still a function")
"#,
    );
    assert_eq!(anns.len(), 2);
    check(&anns[0], "fn f", Statement, "return 1;");
    check(&anns[1], "fn ok", Function, "{}");
}

#[test]
fn explicit_sites_reject_ambiguity_but_collapsed_overloads_have_one_target() {
    for src in [
        "function f() {} function f() {}",
        "namespace A { function f() {} } namespace B { function f() {} }",
        "function a() { const f = 1; } function b() { const f = 2; }",
    ] {
        rejects(
            &format!("{src}\n// @aristo intent(site = \"f\", \"which?\")"),
            2,
        );
    }
    let anns = extract(
        r#"function f(x: number): void;
function f(x: string): void;
function f(x: any) { use(x); }
// @aristo intent(site = "f", "all overloads")"#,
    );
    check(&anns[0], "fn f", Function, "{ use(x); }");
}

#[test]
fn nested_members_do_not_obscure_file_level_members() {
    let anns = extract(
        r#"function a() { const api = { run() { return 1; } }; }
const api = { run() { return 2; } };
// @aristo intent(site = "api.run", "public")"#,
    );
    check(&anns[0], "fn api.run", Function, "{ return 2; }");
}

#[test]
fn decorators_do_not_change_the_parse_boundary_of_a_valid_declare_class() {
    let src = "// @aristo assume(\"native\")\n@host()\n/** docs */\n@sealed\ndeclare class C { f(): string; }";
    let anns = extract(src);
    check(&anns[0], "class C", Type, "{ f(): string; }");
    rejects(&src.replace("f(): string;", "f(): ;"), 1);
    rejects(&src.replace("declare class", "invalid class"), 1);
}

#[test]
fn modern_type_syntax_preserves_proof_boundaries() {
    let src = concat!(
        "// @aristo intent(\"loader\")\r\n",
        "export type Ω<T> = import(\"bun\").Y<T>; // unrelated\r\n",
        "// @aristo assume(\"interface\")\r\n",
        "interface Co<out T> { get(): T }\r\n",
        "function f() {\r\n",
        "    // @aristo intent(\"statement\")\r\n",
        "    type X = import(\"a\").Y<number>; // trailing\r\n",
        "}\r\n",
        "// @aristo assume(site = \"Ω\", \"explicit\")\r\n",
    );
    let anns = extract(src);
    assert_eq!(anns.len(), 4);
    check(&anns[0], "type Ω", Type, "import(\"bun\").Y<T>");
    check(&anns[1], "interface Co", Type, "{ get(): T }");
    check(
        &anns[2],
        "fn f",
        Statement,
        "type X = import(\"a\").Y<number>;",
    );
    check(&anns[3], "type Ω", Type, "import(\"bun\").Y<T>");
    assert_eq!(anns[3].line, 9);
}

#[test]
fn modern_syntax_cannot_hide_a_real_syntax_error() {
    rejects(
        "// @aristo intent(\"bad\")\ntype X = import(\"bun\").Y<T> | ;",
        1,
    );
}

#[test]
fn computed_keys_keep_brackets_and_internal_trivia_in_resolved_sites() {
    let anns = extract(
        r#"// @aristo intent("import")
type X = import("bun").Y<string>;
class Example {
    // @aristo intent("field")
    [key] = 42 /* outside */ ;
    // @aristo intent("method")
    static [ /* keep */ Symbol.iterator ]() {
        // @aristo intent("statement")
        return this;
    }
}
const api = {
    // @aristo intent("arrow")
    ["string"]: () => 1,
};
"#,
    );
    check(&anns[1], "field Example.[key]", Field, "[key] = 42");
    assert_eq!(anns[2].site, "fn Example.[ /* keep */ Symbol.iterator ]");
    check(&anns[3], &anns[2].site, Statement, "return this;");
    check(&anns[4], "fn api.[\"string\"]", Function, "1");
}

#[test]
fn class_expressions_and_auto_accessors_retain_the_owner_in_modern_typescript() {
    let anns = extract(
        r#"// @aristo intent("import")
type X = import("bun").Y<string>;
function factory() {
    return class Cache {
        // @aristo intent("auto")
        accessor entry: X;
        // @aristo intent("method")
        clear() {
            // @aristo intent("body")
            return this.entry;
        }
    }
}
"#,
    );
    check(&anns[1], "field Cache.entry", Field, "accessor entry: X");
    assert_eq!(anns[2].site, "fn Cache.clear");
    check(&anns[3], "fn Cache.clear", Statement, "return this.entry;");
}

#[test]
fn fallback_refuses_excessive_syntax_nesting_before_recursive_parse() {
    let source = format!(
        "// @aristo intent(\"x\")\ntype X = import(\"bun\").Y<T>;\nconst n = {}1{};",
        "(".repeat(200),
        ")".repeat(200),
    );
    rejects(&source, 1);
}

#[test]
fn fallback_handles_default_arrows_and_inline_control_flow() {
    let src = r#"// @aristo intent("default")
export default async (x: boolean) => {
    if (x)
        // @aristo intent("yes")
        return true;
    else
        // @aristo intent("no")
        return false;
};"#;
    let anns = extract(src);
    assert_eq!(anns.len(), 3);
    assert_eq!(anns[0].site, "fn default");
    check(&anns[1], "fn default", Statement, "return true;");
    check(&anns[2], "fn default", Statement, "return false;");
}

#[test]
fn selectors_ignore_block_local_shadows() {
    let anns = extract(
        r#"if (flag) { const run = 1; }
function run() { tick(); }
// @aristo intent(site = "run", "public")"#,
    );
    check(&anns[0], "fn run", Function, "{ tick(); }");
}

#[test]
fn fallback_preserves_escaped_labels_and_computed_keys() {
    let anns = extract(
        r#"class Box {
    // @aristo intent("key")
    "a\u0062" = 3;
    // @aristo intent("computed")
    [ /* 🦀 */ "鍵" /* tail */ ] = 4;
}"#,
    );
    assert_eq!(anns[0].site, r"field Box.a\u0062");
    assert_eq!(anns[1].site, "field Box.[ /* 🦀 */ \"鍵\" /* tail */ ]");
}

#[test]
fn decorated_member_boundaries_include_only_member_tokens() {
    let anns = extract(
        r#"class C {
    // @aristo intent("p")
    @track()
    readonly x = 1 /* note */ ;
    // @aristo intent("perform")
    @log()
    async run() { return 1; } // trailing
}"#,
    );
    check(&anns[0], "field C.x", Field, "@track()\n    readonly x = 1");
    check(&anns[1], "fn C.run", Function, "{ return 1; }");
}

#[test]
fn function_and_enum_labels_use_original_identifiers() {
    let anns = extract(
        r#"// @aristo intent("fn")
function \u0061() {
    // @aristo intent("stmt")
    return 1;
}
enum E {
    // @aristo intent("enum")
    ["key"] = 1,
}
"#,
    );
    assert_eq!(anns[0].site, r"fn \u0061");
    assert_eq!(anns[1].site, r"fn \u0061");
    assert_eq!(anns[2].site, "field E.[\"key\"]");
}

#[test]
fn secondary_binding_needs_a_selector_not_an_adjacent_comment() {
    rejects("const a = 1,\n// @aristo intent(\"b\")\nb = 2;", 2);
}

#[test]
fn retry_preflight_bounds_unmatched_delimiters_inside_flat_error_nodes() {
    let source = format!(
        "// @aristo intent(\"x\")\ntype X = import('a').B<T>;\nconst n = {}1;",
        "(".repeat(512)
    );
    let (_, tree) = parse_source(&source, TsDialect::TypeScript).unwrap();
    assert!(!oxc_fallback::bounded(tree.root_node()));
    rejects(&source, 1);
}

#[test]
fn expression_arrows_have_no_implicit_statement_target() {
    rejects("const run = () =>\n// @aristo intent(\"no\")\n1;", 2);
}

#[test]
fn byte_order_marks_are_whitespace_even_inside_computed_keys() {
    let anns = extract("// @aristo intent(\"c\")\n\u{feff}class Ω {\n// @aristo intent(\"k\")\n[\u{feff}键\u{feff}] = 1\u{feff};\n}");
    check(
        &anns[1],
        "field Ω.[\u{feff}键\u{feff}]",
        Field,
        "[\u{feff}键\u{feff}] = 1",
    );
}

#[test]
fn malformed_flat_type_arguments_cannot_exhaust_the_fallback_stack() {
    let src = format!("// @aristo intent(\"x\")\ntype X = {}T;", "A<".repeat(256));
    let (_, tree) = parse_source(&src, TsDialect::TypeScript).unwrap();
    assert!(!oxc_fallback::bounded(tree.root_node()));
}

#[test]
fn forced_retry_skips_nested_template_decoys_and_preserves_the_prefix() {
    let src = concat!(
        "// @aristo intent(\"first\")\r\n",
        "function π() { return '🦀'; }\r\n",
        "const value = `${(() => {\r\n// @aristo intent(\"fake\")\r\nreturn 1; })()}`;\r\n",
        "// @aristo intent(\"second\",\r\n// verify = \"test\")\r\n",
        "type Résultat = import(\"mod\").Y<π>;\r\n",
    );
    let anns = extract(src);
    assert_eq!(anns.len(), 2);
    check(&anns[0], "fn π", Function, "{ return '🦀'; }");
    check(&anns[1], "type Résultat", Type, "import(\"mod\").Y<π>");
    assert_eq!(anns[1].line, 6);
}

#[test]
fn forced_retry_fails_closed_on_detached_or_malformed_later_directives() {
    for tail in [
        "// @aristo intent(\"missing\")\n\nfunction f() {}",
        "// @aristo intent(\"missing\")\n@dec\n\nclass C {}",
        "// @aristo intent(\"bad\", nope = 1)\nfunction f() {}",
        "// @aristo intent(site = \"bad\", \"unknown\")",
        "// @aristo intent(\"unclosed\"\n// )oops",
    ] {
        rejects(
            &format!("// @aristo intent(\"a\")\ntype X = import('x').Y<T>;\n{tail}"),
            3,
        );
    }
}

#[test]
fn fallback_gate_needs_a_broken_target_and_the_original_directive() {
    let src = "// @aristo intent(\"x\")\ntype X = import('pkg').Y<T>;\nfunction ok() {}";
    let dialect = TsDialect::TypeScript;
    let (_, tree) = parse_source(src, dialect).unwrap();
    let root = tree.root_node();
    let ok = nodes(root)
        .find(|n| n.kind() == "function_declaration")
        .unwrap();
    assert!(!ok.has_error());
    assert!(root.has_error());
    assert!(oxc_fallback::extract(root, ok, src, dialect, 1).is_none());
    assert!(oxc_fallback::extract(root, root, src, dialect, 2).is_none());
    let anns = oxc_fallback::extract(root, root, src, dialect, 1)
        .unwrap()
        .unwrap();
    assert_eq!(anns.bodies, ["import('pkg').Y<T>"]);
}

#[test]
fn validated_tsx_retry_does_not_promote_jsx_text_to_a_directive() {
    let src = concat!(
        "// @aristo intent(\"element\")\n",
        "const View = () => <h1>A & B\n",
        "// @aristo intent(\"fake\")\n",
        "</h1>;\n",
        "// @aristo intent(\"genuine\")\n",
        "type X = import('pkg').Y<number>;",
    );
    let anns = parity::compare(src, TsDialect::Tsx).unwrap();
    assert_eq!(anns.len(), 2);
    check(
        &anns[0],
        "fn View",
        Function,
        "<h1>A & B\n// @aristo intent(\"fake\")\n</h1>",
    );
    assert_eq!(anns[1].line, 5);
}

#[test]
fn continuation_line_accepts_javascript_whitespace() {
    let anns = extract("// @aristo intent(\"x\",\n\u{feff}// verify = \"test\")\nfunction f() {}");
    check(&anns[0], "fn f", Function, "{}");
}

#[test]
fn syntax_error_cannot_hide_a_directive() {
    // An unclosed JSX expression or attribute, a cast that opens an element,
    // or a template that a later backtick closes turns the lines below it
    // into text: the recovered tree has no comment there.
    for (dialect, broken) in [
        (
            TsDialect::Tsx,
            "function Label({ v }) {\n  return <span>value: {v</span>;\n}\n",
        ),
        (
            TsDialect::Tsx,
            "function Link() { return <a href=\"x>link</a>; }\n",
        ),
        (TsDialect::Tsx, "const cast = <any>window;\n"),
        (TsDialect::TypeScript, "const open = `one;\n"),
    ] {
        // The slash that closes a block comment or a regex may sit right
        // before the comment's own two, even after a space inside the regex.
        for lead in ["", "/* note */", "const re = /x/", "const re = /x /"] {
            let src = format!(
                "{broken}\n{lead}// @aristo intent(\"kept\")\nexport function kept() {{}}\nconst label = `kept`;\n"
            );
            let line = broken.matches('\n').count() + 2;
            let result = extract_from_ts_source(&src, dialect);
            assert!(
                matches!(&result, Err(ExtractError::TsParse(msg)) if msg.starts_with(&format!("line {line}:"))),
                "{src}: {result:?}"
            );
        }
    }
}

#[test]
fn triple_slash_beside_a_syntax_error_is_no_directive() {
    // `///` opens a comment whose text starts with a slash, so it is not a
    // directive, and an error elsewhere in the file does not make it one.
    // A byte-order mark or indentation before it changes nothing.
    for src in [
        concat!(
            "const missing = ;\n",
            "/// @aristo intent(\"not one\")\n",
            "// @aristo intent(\"real\")\nfunction real() {}\n",
        ),
        concat!(
            "\u{feff}/// @aristo intent(\"not one\")\n",
            "const missing = ;\n",
            "  /// @aristo intent(\"not one\")\n",
            "// @aristo intent(\"real\")\nfunction real() {}\n",
        ),
    ] {
        let anns = extract_from_ts_source(src, TsDialect::TypeScript).unwrap();
        assert_eq!(anns.len(), 1, "{src:?}");
        check(&anns[0], "fn real", Function, "{}");
    }
}

#[test]
fn partial_fallback_cannot_hide_a_later_claim() {
    let src = concat!(
        "x;/// @aristo intent(\"no\")\n",
        "let v: typeof ?;\n",
        "// @aristo intent(\"kept\")\n",
        "function kept() {}\n",
    );
    for dialect in [TsDialect::TypeScript, TsDialect::Tsx] {
        match extract_from_ts_source(src, dialect) {
            Ok(anns) => {
                assert_eq!(anns.len(), 1);
                check(&anns[0], "fn kept", Function, "{}");
            }
            Err(ExtractError::TsParse(msg)) => {
                assert!(msg.contains("directive hidden by a syntax error"), "{msg}");
            }
            Err(err) => panic!("{err}"),
        }
    }
}

#[test]
fn clean_parse_decides_what_a_syntax_error_left_out() {
    // tree-sitter rejects the import type. Only the clean parse can say
    // that the line inside the template is not a directive.
    let anns = extract_from_ts_source(
        concat!(
            "type Loaded = import('pkg').Y<string>;\n",
            "const text = `\n// @aristo intent(\"in a template\")\n`;\n",
            "// @aristo intent(\"real\")\nfunction real() {}\n",
        ),
        TsDialect::TypeScript,
    )
    .unwrap();
    assert_eq!(anns.len(), 1);
    check(&anns[0], "fn real", Function, "{}");
}
