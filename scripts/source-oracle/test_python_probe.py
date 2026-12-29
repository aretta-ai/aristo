"""Independent source spans must use bytes, not decoded character offsets."""
import unittest

from python_probe import digest, probes


class PythonProbe(unittest.TestCase):
    def test_decorated_and_nested_functions(self):
        source = "@cache\r\ndef f():\r\n    def π(): return 'λ' # ignored\r\n    return π()\r\n".encode()
        expected = {}
        updated = probes(source, "foo.py", expected)
        self.assertEqual(len(expected), 2)
        self.assertEqual(expected["probe_0"]["line"], 1)
        self.assertEqual(expected["probe_1"]["site"], "fn f.π (line 4)")
        self.assertEqual(expected["probe_1"]["body_hash"], digest("return 'λ'".encode()))
        self.assertIn(b"\r\n", updated)
