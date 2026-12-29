"""Check independently selected targets against `aristo list --json` in a scratch project."""
import json
from pathlib import Path
import subprocess
import sys


def compare(expected, rows):
    got = {row["id"]: row for row in rows}
    bad = []
    for key, want in expected.items():
        row = got.get(key, {})
        for name, value in want.items():
            if row.get(name) != value:
                bad.append((key, want["file"], want["line"], name, value, row.get(name)))
                break
    extra = len(rows) - len(got.keys() & expected.keys())
    print(f"{len(expected)} expected, {len(expected)-len(bad)} exact, {extra} unexpected")
    if not expected or bad or extra:
        raise SystemExit(f"First differences: {bad[:5]}")


if __name__ == "__main__":
    command, root = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    expected = json.loads((root / "expected.json").read_bytes())
    print("Files:", len({e["file"] for e in expected.values()}))
    rows = json.loads(subprocess.check_output([command, "list", "--json"], cwd=root))
    compare(expected, rows)
