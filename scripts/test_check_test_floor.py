import tempfile
import unittest
from pathlib import Path

import check_test_floor as floor

LOG = (
    "test result: ok. 10 passed; 0 failed; 1 ignored\n"
    "test result: ok. 5 passed; 0 failed; 0 ignored\n"
)


class FloorTests(unittest.TestCase):
    def test_sums_every_result_line(self):
        self.assertEqual(floor.passed_total(LOG), 15)

    def test_counts_outer_suites_even_when_cargo_headers_arrive_early(self):
        # Cargo writes headers to stderr. A pipe can deliver them before stdout.
        output = (
            "     Running unittests src/lib.rs (app.exe)\n"
            "     Running tests/contracts.rs (contracts.exe)\n"
            "running 10 tests\nrunning 1 test\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored\n"
            "test result: ok. 9 passed; 0 failed; 1 ignored\n"
            "running 5 tests\ntest result: ok. 5 passed; 0 failed; 0 ignored\n"
        )
        self.assertEqual(floor.passed_total(output), 14)

    def test_child_success_does_not_count_when_parent_is_incomplete_or_fails(self):
        output = "running 2 tests\nrunning 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored\n"
        self.assertEqual(floor.passed_total(output), 0)
        self.assertEqual(floor.passed_total(output + "test result: FAILED. 1 passed; 1 failed; 0 ignored\n"), 0)

    def test_interrupted_nested_suite_keeps_later_results_but_fails_floor(self):
        for reason in ("error: process exited abnormally\n", ""):
            output = ("running 2 tests\nrunning 1 test\n" + reason +
                      "     Running tests/next.rs (target/release/deps/next-abc)\nrunning 5 tests\n"
                      "test result: ok. 5 passed; 0 failed; 0 ignored\n")
            self.assertEqual(floor.passed_total(output), 5)
            self.assertEqual(self.run_main(5, output), 1)

    def test_missing_banner_after_cargo_started_a_second_suite_fails_floor(self):
        output = ("     Running tests/first.rs (first.exe)\nrunning 1 test\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored\n"
                  "     Running tests/second.rs (second.exe)\n")
        self.assertEqual(self.run_main(1, output), 1)

    def test_unix_bannerless_child_is_not_double_counted(self):
        output = "     Running unittests src/lib.rs (target/debug/deps/app)\n" + LOG
        self.assertEqual(floor.passed_total(output), 5)

    def test_header_inside_complete_parent_does_not_reset_depth(self):
        output = ("running 10 tests\n     Running tests/next.rs (next.exe)\nrunning 1 test\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored\n"
                  "test result: ok. 10 passed; 0 failed; 0 ignored\n"
                  "running 5 tests\ntest result: ok. 5 passed; 0 failed; 0 ignored\n")
        self.assertEqual(self.run_main(15, output), 0)
        self.assertEqual(floor.passed_total(output), 15)
        self.assertEqual(floor.passed_total(output + "running 1 test\n"), 15)

    def run_main(self, minimum, output=LOG):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "t.log"
            log.write_text(output, encoding="utf-8")
            return floor.main(["x", str(log), str(minimum)])

    def test_passes_at_floor(self):
        self.assertEqual(self.run_main(15), 0)

    def test_fails_below_floor(self):
        self.assertEqual(self.run_main(16), 1)


if __name__ == "__main__":
    unittest.main()
