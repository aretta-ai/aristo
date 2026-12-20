use super::*;
use crate::hash::{body_hash, text_hash};
use crate::index::{
    AnnotationKind,
    CoveredRegion::{self, *},
};
use crate::walk::extract::{AnnotationForm, ParentRaw};

fn extract(source: &str) -> Vec<ExtractedAnnotation> {
    extract_from_ts_source(source, TsDialect::TypeScript).unwrap()
}

fn check(ann: &ExtractedAnnotation, site: &str, region: CoveredRegion, body: &str) {
    assert_eq!(ann.site, site);
    assert_eq!(ann.covered_region, region, "{site}");
    assert_eq!(ann.body_hash, body_hash(body), "{site}: {body:?}");
}

fn rejects(source: &str, line: usize) {
    let result = extract_from_ts_source(source, TsDialect::TypeScript);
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
    ] {
        let anns = extract(&format!(
            "// @aristo intent(\"x\")\n{code} // not part of the body"
        ));
        assert_eq!(anns.len(), 1, "{code}");
        check(&anns[0], site, region, body);
    }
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
