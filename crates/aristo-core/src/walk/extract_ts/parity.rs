//! Force both resolvers independently; an automatic retry must never let
//! the fallback get compared to itself instead of to the primary path.
use super::*;
use std::{fs, path::Path};

type Resolved = Result<Annotations, ExtractError>;

fn independently(source: &str, dialect: TsDialect) -> (Resolved, Option<Resolved>, bool) {
    let (mut parser, tree) = parse_source(source, dialect).unwrap();
    let root = tree.root_node();
    let primary = primary(root, source, &mut parser, |_, _| None);
    let fallback = oxc_fallback::resolve(root, source, dialect);
    (primary, fallback, root.has_error())
}

fn error_line(err: &ExtractError) -> &str {
    let ExtractError::TsParse(msg) = err else {
        panic!("{err}");
    };
    msg.split_once(':').unwrap().0
}

pub(super) fn compare(
    source: &str,
    dialect: TsDialect,
) -> Result<Vec<ExtractedAnnotation>, ExtractError> {
    let (primary, fallback, recovered) = independently(source, dialect);
    let actual = extract_from_ts_source(source, dialect);
    match (&primary, &fallback) {
        (Ok(left), Some(Ok(right))) => {
            assert_eq!(left, right, "parser disagreement:\n{source}");
            assert_eq!(&left.rows, actual.as_ref().unwrap(), "{source}");
        }
        (Err(_), Some(Ok(right))) if recovered => {
            // Intentional grammar gap. The caller pins the expected bytes.
            assert_eq!(&right.rows, actual.as_ref().unwrap(), "{source}");
        }
        (Err(_), Some(Err(err))) => {
            assert_eq!(error_line(actual.as_ref().unwrap_err()), error_line(err), "{source}");
        }
        (Err(_), None) => assert!(actual.is_err(), "{source}"),
        (Ok(left), None) if recovered => {
            // Deliberately broken syntax outside an intact target.
            assert_eq!(&left.rows, actual.as_ref().unwrap(), "{source}");
        }
        _ => panic!("parsers disagree on acceptance:\n{source}\nprimary: {primary:?}\nfallback: {fallback:?}"),
    }
    actual
}

#[test]
fn golden_fixture_parity_in_both_line_endings() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ts_corpus");
    for dir in [fixtures.clone(), fixtures.join("errors")] {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let Some(dialect) = path
                .extension()
                .and_then(|s| s.to_str())
                .and_then(TsDialect::for_extension)
            else {
                continue;
            };
            let lf = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            for src in [&lf, &lf.replace('\n', "\r\n")] {
                let (left, right, _) = independently(src, dialect);
                if dir != fixtures {
                    let original = left.unwrap_err();
                    if let Some(result) = right {
                        assert_eq!(
                            error_line(&original),
                            error_line(&result.unwrap_err()),
                            "{path:?}"
                        );
                    } else {
                        assert!(path.ends_with("invalid-target.ts"), "{path:?}");
                    }
                    continue;
                }
                let actual = left.unwrap();
                if path.ends_with("recovery.ts") {
                    // This deliberate syntax error is fatal to Oxc. Keep the
                    // directive, body and original line breaks for comparison.
                    assert!(right.is_none());
                    let start = src.find("// @aristo").unwrap();
                    let mut intact = src.clone();
                    intact.replace_range(
                        ..start,
                        &src[..start].replace(|c| !matches!(c, '\r' | '\n'), " "),
                    );
                    let (clean, forced, _) = independently(&intact, dialect);
                    assert_eq!(actual, clean.unwrap());
                    assert_eq!(actual, forced.unwrap().unwrap());
                } else {
                    // No automatic retry or skipped comparisons for clean fixtures.
                    assert_eq!(actual, right.unwrap().unwrap(), "{path:?}");
                }
            }
        }
    }
}
