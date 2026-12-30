"""The oracle must catch missing, duplicate, extra and misattached claims."""
import unittest

from check import compare


class Comparison(unittest.TestCase):
    def test_only_exact_matches_pass(self):
        row = {"id": "probe", "line": 3, "file": "a.cs", "body_hash": "a"}
        expected = {"probe": row}
        compare(expected, [row])
        for rows in [[], [row, row], [row, {**row, "id": "extra"}],
                     [{**row, "line": 4}], [{**row, "body_hash": "b"}]]:
            with self.assertRaises(SystemExit):
                compare(expected, rows)
