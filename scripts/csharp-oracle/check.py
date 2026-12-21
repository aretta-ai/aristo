"""Compare stamped probes with Roslyn's independent declarations and original byte spans."""

import collections
import json
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
expected = json.loads((root / "expected.json").read_text())
rows = tomllib.loads((root / ".aristo/index.toml").read_text())
rows.pop("__meta__")
bad = []
for key, want in expected.items():
    got = rows.get(key, {})
    fields = ("file", "text_hash", "body_hash")
    same = all(got.get(k) == want[k] for k in fields)
    if not same or not got.get("site", "").endswith(f"(line {want['line']})"):
        bad.append((key, want, got))

print("Targets:", dict(collections.Counter(e["kind"] for e in expected.values())))
print("Expected", len(expected), "matched", len(expected) - len(bad),
      "unexpected", len(rows.keys() - expected.keys()))
if not expected or bad or rows.keys() != expected.keys():
    print("First mismatches:", bad[:2])
    raise SystemExit(1)
