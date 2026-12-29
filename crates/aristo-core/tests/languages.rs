#[test]
fn each_source_extension_has_one_owner() {
    use aristo_core::walk::language::{language_for_extension, LANGUAGES};
    let mut seen = std::collections::HashSet::new();
    for language in LANGUAGES {
        for ext in language.extensions {
            assert!(seen.insert(*ext), "duplicate extension: {ext}");
            assert_eq!(
                language_for_extension(Some(ext)).unwrap().name,
                language.name
            );
        }
    }
    for (ext, name) in [
        ("rs", "Rust"),
        ("c", "C"),
        ("h", "C"),
        ("js", "TypeScript"),
        ("mts", "TypeScript"),
    ] {
        assert_eq!(language_for_extension(Some(ext)).unwrap().name, name);
    }
    assert!(language_for_extension(Some("RS")).is_none());
    assert!(language_for_extension(None).is_none());
}
