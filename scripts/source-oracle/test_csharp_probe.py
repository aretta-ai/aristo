"""The active-source probe preserves adjacency across conditional attributes."""

import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


@unittest.skipUnless(shutil.which("dotnet"), "requires the .NET SDK")
class CSharpProbe(unittest.TestCase):
    def test_endif_is_not_a_blank_line_after_an_attribute(self):
        project = Path(__file__).resolve().parents[1] / "csharp-oracle"
        with tempfile.TemporaryDirectory() as tmp:
            src, probe = Path(tmp, "source"), Path(tmp, "probe")
            src.mkdir()
            (src / "C.cs").write_text(
                "class C {\n#if ACTIVE\n[System.Obsolete]\n#endif\nint F() => 3;\n}\n"
            )
            subprocess.run(
                ["dotnet", "run", "--project", project, "--", src, probe, "ACTIVE"],
                check=True,
            )
            lines = (probe / "C.cs").read_text().splitlines()
            self.assertTrue(lines[lines.index("[System.Obsolete]") + 1].strip())
            rows = json.loads((probe / "expected.json").read_text())
            self.assertEqual(len(rows), 1)
            self.assertIn("fn C.F()", rows["probe_0"]["site"])
