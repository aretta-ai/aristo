"""Run with the same libclang environment as clang_probe.py."""
import tempfile
import unittest
from pathlib import Path

from clang_probe import probes
from python_probe import digest


class ClangProbe(unittest.TestCase):
    def test_only_definitions_from_the_translation_unit(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "extra.h").write_text("static int extra(void) {return 0;}\n")
            file = root / "sample.c"
            file.write_bytes(b'#include "extra.h"\r\nint value(int x);\r\n'
                             b'int value(int x) {return x;}\r\n')
            for preprocessed in (False, True):
                expected = {}
                output = probes(file, expected, preprocessed)
                self.assertEqual(output.count(b"@aristo"), 1)
                self.assertEqual(len(expected), 1)
                self.assertTrue(expected["probe_0"]["site"].startswith("fn value ("))
                self.assertEqual(expected["probe_0"]["body_hash"], digest(b"{return x;}"))

    def test_only_own_definitions_and_qualified_names(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "extra.h").write_text("inline int extra() {return 0;}\n")
            file = root / "box.hpp"
            file.write_bytes(b'#include "extra.h"\r\nnamespace ns { template<class T> '
                             b'struct Box { Box() {} T Get(T item) {return item;} }; }\r\n')
            for preprocessed in (False, True):
                expected = {}
                output = probes(file, expected, preprocessed)
                self.assertEqual(output.count(b"@aristo"), 2)
                self.assertEqual(len(expected), 2)
                self.assertTrue(expected["probe_0"]["site"].startswith("fn ns::Box::Box ("))
                self.assertTrue(expected["probe_1"]["site"].startswith("fn ns::Box::Get ("))
                self.assertEqual(expected["probe_1"]["body_hash"], digest(b"{return item;}"))


if __name__ == "__main__":
    unittest.main()
