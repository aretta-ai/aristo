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
