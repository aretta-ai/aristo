"""Use libclang definitions and byte locations, without compiling or executing the target."""
import argparse
import json
from pathlib import Path
import re
import subprocess

from clang import cindex as clang
from python_probe import digest


def file_lines(source, path):
    """In clang -E output, skip declarations brought in from includes."""
    current = None
    for line in source.split(b"\n"):
        if match := re.match(rb'^# \d+ "([^"]+)"', line):
            current = match.group(1)
        yield current == path


def site(cursor):
    kind = clang.CursorKind
    name = cursor.spelling
    if cursor.kind in (kind.CONSTRUCTOR, kind.DESTRUCTOR):
        name = name.split("<", 1)[0]
    parts = [name]
    parent = cursor.semantic_parent
    while parent.kind != kind.TRANSLATION_UNIT:
        if parent.spelling:
            parts.append(parent.spelling)
        parent = parent.semantic_parent
    return "::".join(reversed(parts))


def functions(path, source, args, preprocessed):
    unit = clang.Index.create().parse(
        str(path), args=args, unsaved_files=[(str(path), source)],
    )
    for error in unit.diagnostics:
        if error.severity >= clang.Diagnostic.Error:
            raise ValueError(error)
    own = list(file_lines(source, bytes(path))) if preprocessed else None
    kind = clang.CursorKind
    targets = []
    for cursor in unit.cursor.walk_preorder():
        if cursor.kind not in (kind.FUNCTION_DECL, kind.CXX_METHOD, kind.CONSTRUCTOR,
                               kind.DESTRUCTOR, kind.FUNCTION_TEMPLATE, kind.CONVERSION_FUNCTION):
            continue
        if not cursor.location.file or cursor.location.file.name != str(path):
            continue
        if not cursor.is_definition() or (own and not own[cursor.location.line - 1]):
            continue
        body, = [c for c in cursor.get_children() if c.kind == kind.COMPOUND_STMT]
        targets.append((cursor.extent.start.offset, body.extent.start.offset,
                        body.extent.end.offset, site(cursor)))
    return sorted(targets)


def probes(path, expected, preprocessed=False):
    language = "c" if path.suffix == ".c" else "c++"
    resource = subprocess.check_output(["clang", "-print-resource-dir"], text=True).strip()
    args = ["-x", language, "-resource-dir=" + resource]
    source = path.read_bytes()
    targets = functions(path, source, args, False)
    if preprocessed:
        source = subprocess.check_output(["clang", *args, "-E", str(path)])
        expanded = functions(path, source, args, True)
        if [n for *_, n in targets] != [n for *_, n in expanded]:
            raise ValueError("preprocessing changed definitions")
        targets = expanded
    ids = [f"probe_{len(expected)+i}" for i in range(len(targets))]
    for key, (at, *_) in reversed(list(zip(ids, targets, strict=True))):
        directive = f'\n// @aristo intent("{key}", id = "{key}")\n'.encode()
        source = source[:at] + directive + source[at:]
    new = functions(path, source, args, preprocessed)
    for key, (at, start, end, name) in zip(ids, new, strict=True):
        line = source[:at].count(b"\n")
        expected[key] = {
            "file": path.name, "kind": "intent", "line": line,
            "site": f"fn {name} (line {line})", "covered_region": "function",
            "text_hash": digest(key.encode()), "body_hash": digest(source[start:end]),
        }
    return source


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--preprocessed", action="store_true")
    parser.add_argument("output", type=Path)
    parser.add_argument("files", type=Path, nargs="+")
    options = parser.parse_args()
    output = options.output
    output.mkdir()
    (output / "aristo.toml").write_text("[telemetry]\nenabled=false\n")
    expected = {}
    for path in options.files:
        with (output / path.name).open("xb") as f:
            f.write(probes(path.resolve(), expected, options.preprocessed))
    (output / "expected.json").write_text(json.dumps(expected))
    print(len(expected), "functions")
