//! The same source, selector, drift and error contracts for each comment grammar.
use aristo_core::hash::{body_hash, text_hash};
use aristo_core::index::CoveredRegion;
use aristo_core::walk::{
    walk_directory, walk_directory_with, walk_for_freshness_with, WalkOptions,
};
use std::fs;

struct Example {
    file: &'static str,
    prefix: &'static str,
    source: &'static str,
    name: &'static str,
    body: &'static str,
    statement: &'static str,
}

const EXAMPLES: &[Example] = &[
    Example {
        file: "example.ts",
        prefix: "//",
        source: "FIRST\nfunction read(x: number) BLOCK\nLAST",
        name: "read",
        body: "{ /* keep */ if (x > 0) {\nINNER\nreturn x;\n} return 0; }",
        statement: "return x;",
    },
    Example {
        file: "example.cs",
        prefix: "//",
        source: "class Box {\nFIRST\nint Read(int x) BLOCK\nLAST\n}",
        name: "Box.Read(int)",
        body: "{ /* keep */ if (x > 0) {\nINNER\nreturn x;\n} return 0; }",
        statement: "return x;",
    },
    Example {
        file: "example.py",
        prefix: "#",
        source: "FIRST\n@cache\ndef read(x):\n    BLOCK\nLAST",
        name: "read",
        body: "if x > 0: # keep\n        INNER\n        return x\n    return 0",
        statement: "return x",
    },
    Example {
        file: "example.go",
        prefix: "//",
        source: "package sample\nFIRST\nfunc (q Box) Read(x int) int BLOCK\nLAST",
        name: "Box.Read",
        body: "{ /* keep */ if x > 0 {\nINNER\nreturn x\n}; return 0 }",
        statement: "return x",
    },
    Example {
        file: "example.c",
        prefix: "//",
        source: "FIRST\nint read(int x) BLOCK\nLAST",
        name: "read",
        body: "{ /* keep */ if (x > 0) {\nINNER\nreturn x;\n} return 0; }",
        statement: "return x;",
    },
    Example {
        file: "example.cpp",
        prefix: "//",
        source: "namespace api {\nFIRST\ntemplate<typename T> T read(T x) BLOCK\nLAST\n}",
        name: "api::read",
        body: "{ /* keep */ if (x > 0) {\nINNER\nreturn x;\n} return 0; }",
        statement: "return x;",
    },
];

impl Example {
    fn claim(&self, args: &str) -> String {
        format!("{} @aristo intent({args})", self.prefix)
    }

    fn source(&self, first: &str, body: &str, last: &str) -> String {
        self.source
            .replace("BLOCK", body)
            .replace("FIRST", first)
            .replace("LAST", last)
    }
}

#[test]
fn continuations_selectors_and_statements_hash_exact_bytes() {
    for ex in EXAMPLES {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(ex.file);
        let body = ex.body.replace("INNER", &ex.claim("\"statement\""));
        let first = format!(
            "{} @aristo assume(\"finite\", id=\"finite\")\n{}\n{} docs",
            ex.prefix,
            ex.claim(&format!(
                "\"positive (π)\", // details\n{} parent=[\"finite\"], verify=\"neural\"",
                ex.prefix
            )),
            ex.prefix
        );
        let source = ex.source(
            &first,
            &body,
            &ex.claim(&format!("site=\"{}\", \"named\"", ex.name)),
        );
        let extract = |source: &str| {
            fs::write(&file, source).unwrap();
            let rows = walk_directory(root.path()).unwrap();
            assert_eq!(rows.len(), 4, "{}", ex.file);
            let ann = |i: usize| &rows[i].annotation;
            for row in &rows {
                assert_eq!(row.annotation.site, format!("fn {}", ex.name));
            }
            assert_eq!(ann(0).body_hash, ann(1).body_hash);
            assert_eq!(ann(0).body_hash, ann(3).body_hash);
            assert_eq!(ann(1).line, ann(0).line + 1);
            assert_eq!(ann(2).covered_region, CoveredRegion::Statement);
            assert_eq!(ann(2).body_hash, body_hash(ex.statement));
            assert_eq!(ann(3).text_hash, text_hash("named"));
            ann(0).body_hash.clone()
        };
        let original = extract(&source);
        assert_eq!(original, body_hash(&body));
        assert_eq!(
            extract(&source.replace('\n', "\r\n")),
            body_hash(&body.replace('\n', "\r\n"))
        );
        assert_eq!(
            original,
            extract(&source.replace("positive", "changed text"))
        );
        assert_ne!(
            original,
            extract(&source.replace("keep", "changed comment"))
        );
        assert_ne!(original, extract(&source.replace("x > 0", "x  > 0")));
        for (end, _) in source.char_indices() {
            fs::write(&file, &source[..end]).unwrap();
            let _ = walk_directory(root.path());
        }
    }
}

#[test]
fn malformed_or_detached_claims_report_the_opening_line() {
    for ex in EXAMPLES {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(ex.file);
        let body = ex.body.replace("INNER", "");
        let prefix = ex.prefix;
        let check = |source: String, line| {
            fs::write(&file, &source).unwrap();
            let error = walk_directory(root.path()).unwrap_err().to_string();
            assert!(
                error.contains(ex.file) && error.contains(&format!("line {line}:")),
                "{source}: {error}"
            );
        };
        for invalid in [
            ex.claim(&format!(
                "\"bad\", verify = {}1{}",
                "(".repeat(128),
                ")".repeat(128)
            )),
            ex.claim("not_text"),
            ex.claim("\"bad\", bad=true"),
            ex.claim("site=\"Missing\", \"unknown\""),
            format!(
                "{prefix} @aristo intent(\"open\", // details\n{}",
                ex.claim("\"other\"")
            ),
            format!("{}\n", ex.claim("\"detached\"")),
        ] {
            check(
                ex.source(&invalid, &body, ""),
                ex.source.lines().position(|s| s == "FIRST").unwrap() + 1,
            );
        }
        let source = ex.source(&ex.claim("\"good\""), &body, "");
        check(
            format!("{source}\n{}", ex.claim("\"late\"")),
            source.matches('\n').count() + 2,
        );
    }
}

#[test]
fn source_files_and_exclusions_are_identical_for_freshness() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("skip")).unwrap();
    for ex in EXAMPLES {
        let text = ex.source(
            &ex.claim("\"freshness\""),
            &ex.body.replace("INNER", ""),
            "",
        );
        for folder in ["", "skip"] {
            fs::write(root.path().join(folder).join(ex.file), &text).unwrap();
        }
    }
    let opts = WalkOptions::from_patterns(&["skip/**"]).unwrap();
    let files = walk_for_freshness_with(root.path(), &opts).unwrap();
    let rows = walk_directory_with(root.path(), &opts).unwrap();
    assert_eq!(rows.len(), EXAMPLES.len());
    assert_eq!(
        files,
        rows.into_iter()
            .map(|r| root.path().join(r.file))
            .collect::<Vec<_>>()
    );
}

fn coverage(file: &str, source: &str, expected: u32) {
    use aristo_core::{badge::count_fns_for_index, index::IndexFile, walk::WalkOptions};
    use std::path::Path;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(file), source).unwrap();
    fs::write(root.join("unclaimed.js"), "function ignore() {}").unwrap();
    let count = |index: &IndexFile, options: &WalkOptions| {
        count_fns_for_index(index, root, options).unwrap()
    };
    let empty = "[__meta__]\nschema_version=1\n";
    let index = toml::from_str(empty).unwrap();
    assert!(count(&index, &WalkOptions::none()).is_empty());
    let with_assume: IndexFile = toml::from_str(&format!(
        r#"{empty}
[claim]
kind="assume"
text="shape"
status="unknown"
text_hash="{hash}"
body_hash="{hash}"
file="{file}"
site="fn f (line 1)"
covered_region="function"
"#,
        hash = body_hash("shape")
    ))
    .unwrap();
    let counts = count(&with_assume, &WalkOptions::none());
    if expected == 0 {
        assert!(counts.is_empty());
    } else {
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[Path::new(file)], expected);
    }
    assert!(count(&with_assume, &WalkOptions::from_patterns(&[file]).unwrap()).is_empty());
}

#[test]
fn csharp_counts_implementations_but_not_properties_or_signatures() {
    coverage("Api.cs", "abstract class Api { Api() {} abstract int F(); int X => 1; int M() { int G() => X; return G(); } }",3);
}

#[test]
fn python_counts_nested_implementations() {
    coverage("source.py", "class C:\n    def f(self):\n        def g(): return 1\n        return g()\nasync def h(): pass\n", 3);
}

#[test]
fn python_stub_claims_cover_the_signature_without_counting_an_implementation() {
    let root = tempfile::tempdir().unwrap();
    let signature = "async def read(key: str) -> int: ...";
    let source = format!("# @aristo intent(\"declaration\")\n{signature}");
    let file = root.path().join("api.pyi");
    fs::write(&file, &source).unwrap();
    let rows = walk_directory(root.path()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].annotation.site, "fn read");
    assert_eq!(rows[0].annotation.body_hash, body_hash(signature));
    coverage("api.pyi", &source, 0);
}

#[test]
fn go_counts_implementations_not_declarations() {
    coverage(
        "api.go",
        "package api\nfunc F() {}\nfunc (*S) G() {}\nfunc extern()\n",
        2,
    );
}

#[test]
fn c_counts_definitions_but_not_prototypes() {
    coverage("a.c", "int f(void); int g(void) { return 0; }", 1);
    coverage(
        "a.h",
        "#pragma once\nstatic inline int h(void) { return 1; }",
        1,
    );
}

#[test]
fn declaration_only_functions_in_headers_cover_their_signatures() {
    let root = tempfile::tempdir().unwrap();
    for (file, source, site, body) in [
        (
            "read.c",
            "// @aristo intent(\"read\")\nint (read)(int a);",
            "fn read",
            "int (read)(int a);",
        ),
        (
            "api.c",
            "// @aristo assume(\"external\")\nint f(void);",
            "fn f",
            "int f(void);",
        ),
        (
            "api.h",
            "/* @aristo assume(\"external\") */\nconst char *name(int id);",
            "fn name",
            "const char *name(int id);",
        ),
        (
            "box.hpp",
            "template<class T> struct Box {\n// @aristo intent(\"first\")\nT& at(int) const;\n};",
            "fn Box::at",
            "T& at(int) const;",
        ),
        (
            "api.hpp",
            "// @aristo intent(\"first\")\ntemplate<class T> T first(T);",
            "fn first",
            "template<class T> T first(T);",
        ),
    ] {
        let path = root.path().join(file);
        fs::write(&path, source).unwrap();
        let rows = aristo_core::walk::walk_directory(root.path()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].annotation.site, site);
        assert_eq!(rows[0].annotation.body_hash, body_hash(body));
        fs::remove_file(path).unwrap();
    }
    for ext in ["c", "h", "hpp"] {
        let file = root.path().join(format!("api.{ext}"));
        for target in [
            "int (*callback)(int);",
            "int a(void), b(void);",
            "int value;",
            "int API(f)(void);",
        ] {
            fs::write(&file, format!("// @aristo intent(\"bad\")\n{target}")).unwrap();
            let err = aristo_core::walk::walk_directory(root.path())
                .unwrap_err()
                .to_string();
            assert!(err.contains("line 1"), "{err}");
        }
        fs::remove_file(file).unwrap();
    }
}

#[test]
fn explicit_c_selector_prefers_an_implementation_to_its_prototype() {
    for ext in ["c", "h", "cpp"] {
        let root = tempfile::tempdir().unwrap();
        let source =
            "// @aristo intent(site=\"f\", \"named\")\nint f(void);\nint f(void) { return 7; }";
        fs::write(root.path().join(format!("api.{ext}")), source).unwrap();
        let rows = aristo_core::walk::walk_directory(root.path()).unwrap();
        assert_eq!(rows[0].annotation.body_hash, body_hash("{ return 7; }"));
    }
}

#[test]
fn cpp_counts_methods_in_cmake_projects_with_helper_scripts() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    for file in ["CMakeLists.txt", "generate.py", "src/box.hpp"] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    let (language, signal) = aristo_core::walk::language::detect_project(dir.path()).unwrap();
    assert_eq!((language.name, signal.as_str()), ("C++", "CMakeLists.txt"));
    coverage(
        "box.hpp",
        "struct Box { Box() {} ~Box() {} void put(int); }; void Box::put(int) {}",
        3,
    );
}

#[test]
fn cpp_bad_scope_never_invents_a_free_function() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("api.hpp");
    let source = r#"namespace net {
class API Reader {
public:
    static int Read(int x) { x++; return x; }
    // @aristo intent("ready")
    static int Ready() { return 2; }
};
}"#;
    fs::write(&file, source).unwrap();
    let err = aristo_core::walk::walk_directory(dir.path())
        .unwrap_err()
        .to_string();
    assert!(err.contains("line 5"), "{err}");
    let valid = source.replace("class API", "class");
    fs::write(&file, format!("int unrelated = ;\n{valid}")).unwrap();
    let rows = aristo_core::walk::walk_directory(dir.path()).unwrap();
    assert_eq!(rows[0].annotation.site, "fn net::Reader::Ready");
}

#[test]
fn cpp_headers_cover_members_and_namespaced_selectors() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("box.h");
    let body = "{return value;}";
    let source = r#"#ifndef BOX_H
#define BOX_H
namespace example {
// @aristo intent(site = "example::Box::get", "getter")
template<class T> class Box {
    T value;
public:
    // @aristo intent("ctor")
    Box(T x) : value(x) {}
    /* @aristo intent("dtor") */
    ~Box() {}
    const T& get() const {return value;}
    // @aristo intent("map")
    template<class R>
    R map() const {
        /* @aristo intent("cast") */ return R(value);
    }
    // @aristo intent("index")
    T operator[](int i) const { return value; }
};
}
#endif"#;
    for ext in [
        "h", "hpp", "hxx", "hh", "H", "cc", "C", "cpp", "cxx", "ipp", "tpp",
    ] {
        let path = file.with_extension(ext);
        fs::write(&path, source).unwrap();
        let found = aristo_core::walk::walk_directory(dir.path()).unwrap();
        fs::remove_file(path).unwrap();
        let expected = [
            ("get", body),
            ("Box", "{}"),
            ("~Box", "{}"),
            (
                "map",
                "{\n        /* @aristo intent(\"cast\") */ return R(value);\n    }",
            ),
            ("map", "return R(value);"),
            ("operator[]", "{ return value; }"),
        ];
        assert_eq!(found.len(), expected.len(), "{ext}");
        for (row, (name, body)) in found.iter().zip(expected) {
            assert_eq!(row.annotation.site, format!("fn example::Box::{name}"));
            assert_eq!(row.annotation.body_hash, body_hash(body));
        }
    }
}

#[test]
fn c_headers_keep_existing_type_sites() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("db.h"),
        r#"// @aristo intent("tag")
struct Tag { int a; };
// @aristo assume("defined by caller")
typedef struct Data { int b; } Data;
// @aristo intent(site="Code", "selected")
typedef enum { Ok, Bad } Code;
"#,
    )
    .unwrap();
    let rows = aristo_core::walk::walk_directory(dir.path()).unwrap();
    assert_eq!(rows.len(), 3);
    for (row, (site, body)) in rows.iter().zip([
        ("struct Tag", "{ int a; }"),
        ("struct Data", "{ int b; }"),
        ("enum Code", "{ Ok, Bad }"),
    ]) {
        assert_eq!(row.annotation.site, site);
        assert_eq!(row.annotation.body_hash, body_hash(body));
    }
}

#[test]
fn shared_headers_allow_c_keywords_and_parameter_lists() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("library.h");
    for (name, header, body) in [
        ("copy", "static inline int copy(int new)", "{ return new; }"),
        ("template", "int template(int n)", "{ return n; }"),
        ("load", "int load(_Atomic(int) *n)", "{ return *n; }"),
        ("sum", "int sum(n)\nint n;", "{ return n; }"),
    ] {
        let source = format!("typedef struct {{ int (*callback)(int); }} Ops;\n// @aristo intent(\"header\")\n{header} {body}");
        fs::write(&file, &source).unwrap();
        let rows = walk_directory(root.path()).unwrap();
        assert_eq!(rows[0].annotation.site, format!("fn {name}"));
        assert_eq!(rows[0].annotation.body_hash, body_hash(body));
        coverage("library.h", &source, 1);
    }
}
