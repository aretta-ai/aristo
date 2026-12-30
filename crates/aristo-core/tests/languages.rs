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

#[test]
fn only_build_products_are_excluded_in_a_new_config() {
    use aristo_core::walk::language::language_for_extension;
    let rust = language_for_extension(Some("rs")).unwrap();
    let js = language_for_extension(Some("js")).unwrap();
    assert!(rust.build_output.is_empty());
    assert_eq!(
        js.build_output,
        language_for_extension(Some("ts")).unwrap().build_output
    );
    assert!(js.build_output.contains(&"**/dist/**"));
}

#[test]
fn clients_can_still_match_all_source_errors() {
    use aristo_core::walk::{extract_from_c_source, ExtractError};
    let error = extract_from_c_source("// @aristo intent(invalid)").unwrap_err();
    let kind = match error {
        ExtractError::Parse(_) => "Rust",
        ExtractError::CParse(_) => "C",
        ExtractError::TsParse(_) => "TypeScript",
        ExtractError::CInspectInvalid(_) => "inspect",
    };
    assert_eq!(kind, "C");
}

#[test]
fn csharp_claims_are_in_the_walk() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("Order.cs"),
        "class Order {\n// @aristo intent(\"zero\")\nint F() => 0;\n}",
    )
    .unwrap();
    let claims = aristo_core::walk::walk_directory(root.path()).unwrap();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].annotation.site, "fn Order.F()");
    assert_eq!(
        claims[0].annotation.body_hash,
        aristo_core::hash::body_hash("0")
    );
}

#[test]
fn go_uses_its_manifest_and_ignores_vendored_go_files_without_init() {
    use aristo_core::walk::{language::detect_project, walk_directory, walk_for_freshness};
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("src/vendor/lib")).unwrap();
    fs::write(root.join("generate.py"), "").unwrap();
    fs::write(root.join("go.mod"), "module queue").unwrap();
    let (language, signal) = detect_project(root).unwrap();
    assert_eq!((language.name, signal.as_str()), ("Go", "go.mod"));
    for filename in ["queue.go", "src/vendor/lib/queue.go"] {
        fs::write(
            root.join(filename),
            "package q\n// @aristo intent(\"read\")\nfunc Read() {}",
        )
        .unwrap();
    }
    assert_eq!(walk_directory(root).unwrap().len(), 1);
    assert_eq!(
        walk_for_freshness(root).unwrap(),
        [root.join("generate.py"), root.join("queue.go")]
    );
    fs::remove_file(root.join("go.mod")).unwrap();
    for file in ["CMakeLists.txt", "Makefile"] {
        fs::write(root.join(file), "").unwrap();
        assert_eq!(detect_project(root).unwrap().0.name, "C");
        fs::remove_file(root.join(file)).unwrap();
    }
}

#[test]
fn a_language_with_multiple_grammars_uses_its_first_root_filename() {
    use aristo_core::walk::language::detect_project;
    for (first, other) in [("a.c", "z.h"), ("a.h", "z.c"), ("a.pyi", "z.py")] {
        let dir = tempfile::tempdir().unwrap();
        for file in [other, first] {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        let (language, signal) = detect_project(dir.path()).unwrap();
        assert_eq!(signal, first);
        assert!(language
            .extensions
            .contains(&first.rsplit_once('.').unwrap().1));
    }
}
