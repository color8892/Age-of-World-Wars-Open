"""Tests for the bench output parser and scope selection of scripts/perf_bench.py."""
from __future__ import annotations

import unittest

import perf_bench

OUTPUT = """threads |  ms/day | speedup | production  supply
      8 | 1166.36 |   1.00x |      21.67   37.02 | 1538 | d46b08cbffa0d441 same

named scopes, all runs, ms/day (slowest first):
  hour naval search                      24x    157.76
  hour naval operations                  24x    119.94
  country_ai try_country_ai               1x     50.00
"""


class ParseTests(unittest.TestCase):
    def test_rows_and_scopes(self) -> None:
        rows, scopes = perf_bench.parse_output(OUTPUT)
        self.assertEqual(rows, [(8, 1166.36, "d46b08cbffa0d441")])
        self.assertEqual(scopes[0], ("hour naval search", 24, 157.76))
        self.assertEqual(len(scopes), 3)

    def test_scope_selection(self) -> None:
        _, scopes = perf_bench.parse_output(OUTPUT)
        self.assertEqual([s[0] for s in perf_bench.select_scopes(scopes, ["country_ai"], 1)], ["country_ai try_country_ai"])
        self.assertEqual(len(perf_bench.select_scopes(scopes, [], 2)), 2)


if __name__ == "__main__":
    unittest.main()
