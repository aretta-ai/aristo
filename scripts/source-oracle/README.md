# Compiler comparisons

Each probe enumerates declarations with a compiler parser, inserts uniquely
identified directives in a **new** directory and reparses after the insertions.
Run `cargo build -p aristo-cli` first. `check.py` calls `aristo list --json`
there and rejects missing, extra or duplicate claims, wrong directive lines,
regions or either hash. No project code is executed. Test the comparator with
`python3 -B -m unittest discover -s scripts/source-oracle`.

## C# / Roslyn (.NET 8 SDK)

For the Newtonsoft.Json 13.0.3 library, use the defines in the `net6.0`
property group. Roslyn blanks inactive text and replaces preprocessor directives with
line comments, preserving line numbers and adjacency across `#endif`. Omit the final argument to probe the unprocessed text instead.

```sh
src=/path/to/Newtonsoft.Json-13.0.3/Src/Newtonsoft.Json
dest=$(mktemp -d)/probe
symbols=$(python3 - "$src/Newtonsoft.Json.csproj" <<'PY'
import sys, xml.etree.ElementTree as E
groups = E.parse(sys.argv[1]).iter("PropertyGroup")
defines = next(g.findtext("DefineConstants") for g in groups if "=='net6.0'" in g.get("Condition", ""))
print(defines.replace("$(AdditionalConstants)", "NET6_0"))
PY
)
dotnet run --project scripts/csharp-oracle -- "$src" "$dest" "$symbols"
python3 scripts/source-oracle/check.py target/debug/aristo "$dest"
```

## Python / CPython (3.11+)

This probes every class, function, async function, method and nested function
in the source tree. The AST reports UTF-8 byte columns, not character indices.

```sh
dest=$(mktemp -d)/probe
python3 scripts/source-oracle/python_probe.py /path/to/click-8.2.1/src "$dest"
python3 scripts/source-oracle/check.py target/debug/aristo "$dest"
```

## Go / go/parser

Run this on all Go files (including the tests) in the Cobra v1.9.1 tree.
No third-party Go modules, type checking or build tags are required.

```sh
dest=$(mktemp -d)/probe
go run scripts/source-oracle/go_probe.go /path/to/cobra-1.9.1 "$dest"
python3 scripts/source-oracle/check.py target/debug/aristo "$dest"
```

## C and C++ / libclang

Use a Clang installation (including standard headers) and Python 3.11+
with `libclang==18.1.1`. `clang_test.py` exercises the comparator fixtures
with and without preprocessing. These commands check the library files of
cJSON v1.7.19 and tinyxml2 10.0.0 (including inline definitions in `.h`).

```sh
src=/path/to/checkouts
dest=$(mktemp -d)
python3 -B scripts/source-oracle/clang_test.py
python3 -B scripts/source-oracle/clang_probe.py --preprocessed "$dest/c" \
  "$src/cJSON-1.7.19/cJSON.c" "$src/cJSON-1.7.19/cJSON_Utils.c"
python3 -B scripts/source-oracle/clang_probe.py --preprocessed "$dest/cpp" \
  "$src/tinyxml2-10.0.0/tinyxml2.cpp" "$src/tinyxml2-10.0.0/tinyxml2.h"
python3 -B scripts/source-oracle/check.py target/debug/aristo "$dest/c"
python3 -B scripts/source-oracle/check.py target/debug/aristo "$dest/cpp"
```

`--preprocessed` injects into Clang's expanded output, not the raw source.
The probe checks that the same definitions are present in the same order,
excluding included declarations. Omit the flag to exercise raw source. Aristo
itself does not expand macros; a macro in a syntactically significant position
can obscure the owner of a method. For example a class declaration with
`TINYXML2_LIB` may have no recoverable name, resulting in a diagnostic.
The comparison compiles `.h` as C++.
