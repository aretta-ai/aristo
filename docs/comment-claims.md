# Comment-based source claims

Use `aristo lang --file path/to/source` in mixed projects. A parser is
selected per file, independently of the project language reported by
`aristo lang`. No import, compiler or runtime package is required.

- Put `@aristo intent("…", verify = "neural", id = "stable_id")` or
  `@aristo assume("…")` in a comment immediately above the target.
  Stack claims, or continue an open argument list on consecutive comment
  lines. Ordinary comments can intervene, but a blank line detaches.
- Put `site = "name"` **before** the text to select by name anywhere
  in the file. Omit the `fn` or `class` prefix. Unknown or ambiguous names,
  malformed directives and broken targets produce a file and line error.
- `aristo list --json` reports the first directive line, region, site, text
  and both hashes. Claim whitespace is normalized. The body hash uses
  exact bytes, including internal whitespace, comments and line endings.
  Editing only a signature, leading comment or directive does not change
  a function's body hash. A nested directive is part of any enclosing body.
- Run `aristo stamp --skip-canon` and `aristo verify --audit` as for
  [TypeScript](./decisions/typescript-frontend.md). Audit reads evidence,
  not the project's test suite. No automatic source rewriting, type
  checking or compiler fallback. Edit claims in source. Use stable ids.
- Coverage opens a language's implementation files only after its first
  indexed annotation, including an assumption. Build exclusions are seeded
  only in new projects. For existing configs set `[index] exclude` explicitly.

See also [C#](./csharp.md) and the [compiler comparisons](../scripts/source-oracle/README.md).

## Python

Write `# @aristo` comments at the same indentation as the declaration, above
any decorators. Use the usual Aristo argument syntax (`true` / `false`,
not executable Python). No decorator package or runtime calls are needed.

```python
class Store:
    # @aristo intent("Returns one more than the supplied count.",
    #   id = "increment", verify = "neural")
    @staticmethod
    def increment(count):
        return count + 1
```

Classes, `def`, `async def`, methods and nested definitions have qualified
names (`Store.increment`, `outer.inner`). Use the complete path with `site`.
A definition covers its suite from the first code token through the last,
including docstrings. The signature, decorators and leading indentation are
outside. `#` inside strings is not a directive. A statement inside a function
uses that function's site. A comment cannot cross a dedent.

The walker reads `.py` and `.pyi`. In a stub, a claim covers its declaration,
including the signature. Stubs do not count as implementations. For `.py`
the walker counts definitions with bodies except under
`tests/` and in `test_*.py` or `*_test.py`. `init` excludes `.venv`, `venv`,
`__pycache__`, `build` and `dist` in new Python projects.

## Go

Put a `// @aristo` directive above a function or method. No build is needed.

```go
// @aristo intent("Reports how many rows are queued.", verify = "neural", id = "row_count")
func (q *Queue[T]) Count() int { return len(q.rows) }
```

The receiver type gives the method its name: `site = "Queue.Count"` for
both `Queue` and `*Queue[T]`, regardless of the receiver variable. Function
bodies include braces. A declaration without a body hashes the declaration
itself but doesn't count towards implementation coverage. A statement
inside a function covers just that statement. Anonymous functions aren't
separate targets. Only line comments count.

The walker reads `.go` files without evaluating build constraints.
`*_test.go` files participate in extraction but not coverage. The walk skips
Go files under `vendor/` even in projects initialized before Go support.

## C

Use `// @aristo` or `/* @aristo ... */` above a definition or a
statement inside a function. This does not change the C instrumentation
syntax: `inspect` and `expose` still use line comments.

```c
// @aristo assume("The input is less than INT_MAX.", id = "below_max")
/* @aristo intent("Increases the count by one.", parent = "below_max",
                  verify = "neural", id = "increment_count") */
int increment(int count) { return count + 1; }
```

- In a block, put `@aristo` immediately after `/*` and optional whitespace.
  Keep the argument list inside that comment. A block can span lines; don't
  add leading `*` characters to continuation lines. A claim in a string
  or ordinary documentation text is not a directive.
- A function or type definition covers the braces and their contents. A
  single function prototype covers the whole declaration, including its
  semicolon. Prototypes do not count as implementations. A claim inside a
  function covers the following statement or declaration, including a local
  typedef. A statement cannot be selected by name.
- To select an item by name, use `site = "increment"` before the claim text.
  A file-scope definition takes precedence over its prototype. A competing
  type tag or a second definition makes the name ambiguous.
- A function name split across physical lines is not a target. Aristo
  joins backslash-newlines when checking names and same-file macro
  definitions, but reports the original comment line and hashes the
  exact bytes in the file. Macros supplied by a header or a build flag
  are not visible to the walk.
- The walk reads source, not the preprocessor's output. Export qualifiers
  and conditional code can leave a complete function and body recognizable.
  A macro-generated name, function pointer variable or multi-function
  declaration is not a single identified function. Use the
  [Clang comparison](../scripts/source-oracle/README.md) to compare raw and
  compiler-expanded input.

## C++ methods and templates

```cpp
namespace demo {
template<class T> class Box {
public:
    /* @aristo intent("Reports whether the box has no items.",
                      verify = "neural", id = "box_empty") */
    bool empty() const { return size == 0; }
private:
    int size = 0;
};
}
```

- The C comment and body rules apply also to methods, constructors and
  destructors. The body starts at `{`, not at an initializer list. Use
  `site = "demo::Box::empty"` before the claim text to select a named
  member in the same file. Omit template arguments. For overloads use
  adjacency; a prototype can be displaced only by its own definition.
  A declaration listing multiple functions counts when checking for
  overloads, even though it cannot be selected as a single function.
- Friend functions belong to the enclosing namespace. A typedef can name
  an anonymous class, but a variable of that class does not name it.
  A lost scope, a macro-defined name or a statement inside an unnamed
  function is not evidence for an enclosing function's claim.
- `aristo lang` recognizes `.cpp`, `.cc`, `.cxx`, `.C`, `.hpp`, `.hh`,
  `.hxx`, `.H`, `.ipp` and `.tpp`. Shared `.h` files retain their C label
  and coverage group. C++ constructs such as namespaces, templates and
  method declarations select the C++ grammar; C identifiers such as `new`
  and `template` do not. New C++ configs exclude `build/` and `cmake-build-*/`.
- The walk does not evaluate build flags, instantiate templates or expand
  macros. A macro in a function, class or namespace name can change the
  target. An export macro can also obscure the class that owns a method.
  When it cannot establish the owner, Aristo reports the claim line
  instead of guessing a free function.
