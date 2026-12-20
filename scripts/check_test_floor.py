"""Fail when a cargo test log reports fewer passed tests than a floor (guards against silently lost modules)."""
from __future__ import annotations

import re
import sys
from pathlib import Path

from validation_parse import parse_test_results

RESULT = re.compile(r"test result: ok\. (\d+) passed")


def passed_total(text: str) -> int:
    return _count(parse_test_results(text)[0])


def _count(results: list[str]) -> int:
    return sum(int(m[1]) for line in results if (m := RESULT.match(line)))


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("usage: check_test_floor.py LOG MINIMUM_PASSED", file=sys.stderr)
        return 2
    results, incomplete = parse_test_results(Path(argv[1]).read_text(encoding="utf-8", errors="replace"))
    total = _count(results)
    if incomplete or any("test result: FAILED." in row for row in results):
        print(f"FAIL: incomplete or failed test run ({total} passed in successful suites)")
        return 1
    floor = int(argv[2])
    if total < floor:
        print(f"FAIL: {total} tests passed, below the floor of {floor}")
        return 1
    print(f"PASS: {total} tests passed (floor {floor})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
