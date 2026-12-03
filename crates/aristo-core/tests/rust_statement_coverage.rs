use aristo_core::{
    hash::body_hash,
    walk::{extract_from_source, AnnotationProblem},
};

#[test]
fn markers_cover_the_following_target_in_open_visit_contexts() {
    for (prefix, suffix) in [
        ("", ""),
        ("let f = || {", "};"),
        ("match 1 { _ => {", "} }"),
        ("unsafe {", "}"),
    ] {
        let source = format!("fn work() {{ {prefix} aristo::intent_stmt!(\"first\"); aristo::assume_stmt!(\"second\"); let value = 1; {suffix} }}");
        let annotations = extract_from_source(&source).unwrap();
        assert_eq!(annotations.len(), 2, "{source}");
        for annotation in annotations {
            assert_eq!(annotation.body_hash, body_hash("let value = 1;"));
            assert_eq!(annotation.site, "fn work");
        }
    }
}

#[test]
fn statement_hash_tracks_only_the_attached_statement() {
    let source = "fn work() { aristo::intent_stmt!(\"claim\"); { let x = 1; } let y = 2; }";
    let hash = |s: &str| extract_from_source(s).unwrap()[0].body_hash.clone();
    assert_eq!(hash(source), body_hash("{ let x = 1; }"));
    assert_eq!(hash(source), hash(&source.replace("y = 2", "y = 3")));
    assert_ne!(hash(source), hash(&source.replace("x = 1", "x = 3")));
}

#[test]
fn a_marker_with_no_following_statement_is_reported_and_the_rest_is_still_read() {
    let source = "fn first() { aristo::intent_stmt!(\"dangling\"); }\n\
                  fn second() { aristo::intent_stmt!(\"anchored\"); let value = 1; }\n\
                  fn third() { let value = 1; aristo::intent_stmt!(\"one\"); aristo::assume_stmt!(\"two\"); }";
    let annotations = extract_from_source(source).unwrap();
    let seen: Vec<_> = annotations
        .iter()
        .map(|a| (a.text.as_str(), a.problem))
        .collect();
    let dangling = Some(AnnotationProblem::MarkerWithoutStatement);
    assert_eq!(
        seen,
        [
            ("dangling", dangling),
            ("anchored", None),
            ("one", dangling),
            ("two", dangling)
        ]
    );
    assert_eq!(annotations[1].body_hash, body_hash("let value = 1;"));
}
