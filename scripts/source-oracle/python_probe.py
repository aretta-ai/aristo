"""Inject a probe above each Python definition and hash its suite with CPython's AST."""
import ast
import hashlib
import json
from pathlib import Path
import sys


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def definitions(source):
    nodes = []

    def visit(node, path):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            path = (*path, node.name)
            nodes.append((node, ".".join(path)))
        for child in ast.iter_child_nodes(node):
            visit(child, path)

    visit(ast.parse(source), ())
    return sorted(nodes, key=lambda pair: pair[0].lineno)


def first_line(node):
    return min([node.lineno, *(d.lineno for d in getattr(node, "decorator_list", []))])


def probes(source, file, expected):
    targets = definitions(source)
    lines = source.splitlines(keepends=True)
    ids = [f"probe_{len(expected) + i}" for i in range(len(targets))]
    for (node, _), key in reversed(list(zip(targets, ids, strict=True))):
        at = first_line(node) - 1
        indent = lines[at][:node.col_offset]
        assert not indent.strip()
        lines.insert(at, indent + f'# @aristo intent("{key}", id = "{key}")\n'.encode())

    probe = b"".join(lines)
    reparsed = definitions(probe)
    for (node, name), key in zip(reparsed, ids, strict=True):
        line = first_line(node) - 1
        first = node.body[0]
        span = lines[first_line(first)-1:node.end_lineno]
        span[-1] = span[-1][:node.end_col_offset]
        body = b"".join(span)[first.col_offset:]
        cls = isinstance(node, ast.ClassDef)
        expected[key] = {
            "file": file, "kind": "intent", "line": line,
            "site": f"{'class' if cls else 'fn'} {name} (line {line})",
            "covered_region": "type" if cls else "function",
            "text_hash": digest(key.encode()), "body_hash": digest(body),
        }
    return probe


if __name__ == "__main__":
    root, output = map(Path, sys.argv[1:])
    output.mkdir()
    (output / "aristo.toml").write_text("[telemetry]\nenabled=false\n")
    expected = {}
    for path in sorted(root.rglob("*.py")):
        name = path.relative_to(root)
        dest = output / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(probes(path.read_bytes(), name.as_posix(), expected))
    (output / "expected.json").write_text(json.dumps(expected))
    methods = sum(e["covered_region"] == "function" for e in expected.values())
    print(methods, "functions and", len(expected)-methods, "classes")
