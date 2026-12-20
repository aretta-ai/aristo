//! Hand-written TypeScript/JavaScript extraction references, in directive order.
//! The JSON stores source slices, not digests or ranges from the extractor.
//! A zero-row file is a test case too: register it explicitly below.

use std::{collections::BTreeMap, fs, path::Path};

use aristo_core::{
    hash::{body_hash, text_hash},
    walk::{
        extract_from_ts_source, AnnotationForm, ExtractError, ExtractedAnnotation, ParentRaw,
        TsDialect,
    },
};
use serde_json::{json, Value};

const CORPUS: &str = "tests/fixtures/ts_corpus";

fn extraction(file: &str, a: &ExtractedAnnotation) -> Value {
    let parent = match &a.parent {
        None => Value::Null,
        Some(ParentRaw::Single(id)) => json!(id),
        Some(ParentRaw::Multiple(ids)) => json!(ids),
    };
    let form = match a.form {
        AnnotationForm::Attribute => "attribute",
        AnnotationForm::Statement => "statement",
    };
    json!({
        "file": file, "kind": a.kind, "form": form, "id": a.id,
        "site": a.site, "line": a.line, "covered_region": a.covered_region,
        "verify": a.verify, "parent": parent, "text": a.text,
        "text_hash": a.text_hash, "body_hash": a.body_hash,
    })
}

#[aristo::intent(
    "Switching a fixture between LF and CRLF changes a claim's body hash \
     exactly when the expected body spans a line break. Claim order, sites \
     and line numbers remain unchanged.",
    verify = "test",
    id = "ts_corpus_preserves_body_line_endings"
)]
#[test]
#[ignore = "TS front-end in progress: cargo test -p aristo-core --test ts_corpus -- --ignored"]
fn extraction_matches_ts_corpus() {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/ts_corpus/expected.json")).unwrap();
    assert!(!rows.is_empty());
    let mut cases = BTreeMap::from([("aliases.ts", Vec::new()), ("decoys.tsx", Vec::new())]);
    for row in &rows {
        cases
            .entry(row["file"].as_str().unwrap())
            .or_default()
            .push(row);
    }

    for (file, expected) in cases {
        let path = Path::new(CORPUS).join(file);
        let dialect =
            TsDialect::for_extension(path.extension().unwrap().to_str().unwrap()).unwrap();

        // Git may check out either form. Always exercise both byte profiles.
        let lf = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("{file}: {err}"))
            .replace("\r\n", "\n");
        for eol in ["\n", "\r\n"] {
            let source = lf.replace('\n', eol);
            let actual = extract_from_ts_source(&source, dialect)
                .unwrap_or_else(|err| panic!("{file} {eol:?}: {err}"));
            assert_eq!(actual.len(), expected.len(), "{file} {eol:?}: {actual:#?}");
            for (a, &reference) in actual.iter().zip(&expected) {
                let mut row = reference.clone();
                let body = row.as_object_mut().unwrap().remove("body").unwrap();
                let body = body.as_str().unwrap().replace('\n', eol);
                row["body_hash"] = json!(body_hash(&body));
                row["text_hash"] = json!(text_hash(row["text"].as_str().unwrap()));
                assert_eq!(
                    extraction(file, a),
                    row,
                    "{file}:{} {eol:?} body={body:?}",
                    row["line"]
                );
            }
        }
    }
}

#[test]
#[ignore = "TS front-end in progress: cargo test -p aristo-core --test ts_corpus -- --ignored"]
fn ts_parse_errors_identify_directive_line() {
    for (file, line) in [
        ("detached.ts", 2),
        ("unclosed.ts", 3),
        ("malformed.ts", 2),
        // Export lists introduce no target for a specifier or its alias.
        ("export-list.ts", 3),
        ("export-site.ts", 3),
        ("unknown-site.ts", 2),
        ("invalid-target.ts", 2),
    ] {
        let source = fs::read_to_string(Path::new(CORPUS).join("errors").join(file)).unwrap();
        let result = extract_from_ts_source(&source, TsDialect::TypeScript);
        let Err(ExtractError::TsParse(message)) = result else {
            panic!("{file}: expected TsParse on line {line}, got {result:?}");
        };
        let reported = message.split_once("line ").and_then(|(_, rest)| {
            rest.split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<usize>()
                .ok()
        });
        assert_eq!(reported, Some(line), "{file}: {message}");
    }
}
