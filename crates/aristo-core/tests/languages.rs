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

#[test]
fn language_choice_prefers_manifests_to_loose_source_files() {
    use aristo_core::walk::language::detect_project;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (file, expected) in [
        ("z.c", "C"),
        ("a.h", "C"),
        ("Makefile", "C"),
        ("tsconfig.json", "TypeScript"),
        ("Cargo.toml", "Rust"),
    ] {
        std::fs::write(root.join(file), "").unwrap();
        let (language, signal) = detect_project(root).unwrap();
        assert_eq!(language.name, expected);
        assert!(signal.ends_with(file), "{signal}");
    }
}
