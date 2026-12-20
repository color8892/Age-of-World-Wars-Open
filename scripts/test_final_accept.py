import json
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("final_accept.py")


class FinalAcceptCliTests(unittest.TestCase):
    def test_manual_ci_fetches_locked_dependencies_before_offline_checks(self):
        workflow = (SCRIPT.parents[1] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        manual = workflow.split("  final-accept:", 1)[1]
        self.assertLess(manual.index("cargo fetch --locked"), manual.index("python scripts/check_architecture.py"))

    def run_script(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True)

    def test_dry_run_prints_the_plan_without_running(self):
        result = self.run_script("--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        plan = json.loads(result.stdout)
        self.assertEqual((plan["mode"], plan["state"]), ("final-accept", "PLAN_ONLY"))
        self.assertIn("native desktop interaction", plan["not_run"])
        self.assertEqual(set(plan["features"].split(",")), {
            "gui", "accessibility", "real-data-tests", "slow-tests", "aoww-core/default", "aoww-core/test-support",
        })

    def test_unknown_arguments_are_refused(self):
        result = self.run_script("--days", "5")
        self.assertEqual(result.returncode, 2)
        self.assertIn("supports only --dry-run", result.stderr)


class SamePathTests(unittest.TestCase):
    def test_canonical_windows_form_matches_the_configured_path(self):
        import final_accept

        self.assertEqual(final_accept.same_path("\\\\?\\D:\\AOWW\\game-data"), final_accept.same_path("D:/AOWW/game-data"))
        self.assertNotEqual(final_accept.same_path("\\\\?\\D:\\other"), final_accept.same_path("D:/AOWW/game-data"))


class FinalAcceptStepTests(unittest.TestCase):
    """A failing step ends the run FAIL, but a keep_going step lets the later steps report first."""

    def setUp(self):
        import tempfile

        import final_accept

        self.module = final_accept
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        original = final_accept.ROOT
        final_accept.ROOT = Path(self.temp.name)
        self.addCleanup(setattr, final_accept, "ROOT", original)
        self.run_ = final_accept.Run(Path(self.temp.name), 60)

    def fails(self, code):
        return [sys.executable, "-c", f"raise SystemExit({code})"]

    def test_chaos_continuation_requires_identical_nonempty_saves(self):
        from unittest.mock import patch

        def simulate(*args):
            path = Path(args[args.index("--save") + 1])
            days = args[args.index("--days") + 1]
            if "--load" in args:
                self.assertEqual(Path(args[args.index("--load") + 1]).name, "chaos12.aoww")
                self.assertEqual(days, "1")
                path.write_bytes(resumed)
            else:
                path.write_bytes(days.encode())

        with patch.object(self.run_, "game", side_effect=simulate):
            resumed = b"13"
            self.module.chaos_continuation(self.run_)
            for resumed in [b"wrong", b""]:
                with self.subTest(payload=resumed), self.assertRaises(self.module.Failed):
                    self.module.chaos_continuation(self.run_)

    def test_a_plain_failing_step_stops_the_run(self):
        with self.assertRaises(self.module.Failed):
            self.run_.step("fails", "fails.log", 0, 60, self.fails(3))
        self.assertEqual(self.run_.steps[-1]["State"], "FAIL")

    def test_a_keep_going_failure_is_recorded_and_reported_at_the_end(self):
        self.run_.step("tests", "tests.log", 0, 60, self.fails(101), keep_going=True)
        self.run_.step("later", "later.log", 0, 60, self.fails(0))
        self.assertEqual([s["State"] for s in self.run_.steps], ["FAIL", "PASS"])
        self.assertEqual(len(self.run_.deferred), 1)
        self.assertIn("tests (exit 101", self.run_.deferred[0])

    def prints(self, text, code=0):
        return [sys.executable, "-c", f"print({text!r}); raise SystemExit({code})"]

    def test_workspace_counts_include_each_binary_and_the_failed_suite(self):
        output = ("     Running unittests src/lib.rs (app.exe)\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 16 filtered out\n"
                  "test result: ok. 12 passed; 0 failed; 3 ignored; 0 measured; 2 filtered out\n"
                  "     Running tests/contracts.rs (contracts.exe)\n"
                  "test result: FAILED. 5 passed; 1 failed; 2 ignored; 0 measured; 1 filtered out")
        self.run_.step("workspace tests", "tests.log", 0, 60, self.prints(output, 101), keep_going=True)
        self.assertEqual(self.run_.steps[-1]["TestSummary"],
                         dict(Passed=17, Failed=1, Ignored=5, Measured=0, Filtered=3))

    def test_workspace_summary_survives_reordered_headers_and_is_reported_once(self):
        output = ("     Running unittests src/lib.rs (app.exe)\n"
                  "     Running tests/contracts.rs (contracts.exe)\n"
                  "running 2 tests\nrunning 1 test\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out\n"
                  "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
                  "running 3 tests\n"
                  "test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out")
        self.run_.step("workspace tests", "tests.log", 0, 60, self.prints(output))
        self.run_.expect_tests("tests.log")
        summaries = [step["TestSummary"] for step in self.run_.steps if "TestSummary" in step]
        self.assertEqual(summaries, [dict(Passed=4, Failed=0, Ignored=1, Measured=0, Filtered=0)])

    def test_partial_workspace_and_isolated_logs_cannot_pass(self):
        output = ("running 1 test\nerror: process exited abnormally\n     Running test (b.exe)\n"
                  "running 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out")
        self.run_.step("workspace tests", "tests.log", 0, 60, self.prints(output))
        self.assertTrue(self.run_.steps[-1]["TestSummaryIncomplete"])
        self.assertEqual(self.run_.steps[-1]["TestSummary"]["Passed"], 1)
        with self.assertRaises(self.module.Failed):
            self.run_.expect_tests("tests.log")
        self.run_.finish(self.run_.start("isolated tests", "isolated.log", self.prints(output), 60))
        self.assertEqual(self.run_.steps[-1]["State"], "FAIL")

    def test_accept_stops_on_safety_failure(self):
        from unittest.mock import patch

        (self.run_.data / "map").mkdir()
        (self.run_.data / "map" / "definition.csv").touch()
        (self.run_.data / "hoi4_rev.txt").write_text("a" * 40)
        with patch.object(self.module.subprocess, "run") as execute:
            def result(cmd, **kwargs):
                execute.return_value.returncode = int(Path(cmd[-1]).name == "clippy_safety.py")
                return execute.return_value
            execute.side_effect = result
            with self.assertRaises(self.module.Failed):
                self.module.accept(self.run_)
        self.assertEqual(self.run_.steps[-1]["Name"], "clippy safety")
        self.assertEqual(self.run_.steps[-1]["State"], "FAIL")

    def test_workspace_requires_a_completed_nonempty_suite(self):
        for i, output in enumerate([
            "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out",
            "running 2 tests\nrunning 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out",
        ]):
            logname = f"empty-{i}.log"
            self.run_.step("workspace tests", logname, 0, 60, self.prints(output))
            with self.assertRaises(self.module.Failed):
                self.run_.expect_tests(logname)

    def test_isolated_child_cannot_mask_a_mismatched_parent_count(self):
        output = ("running 2 tests\nrunning 1 test\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out\n"
                  "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out")
        self.run_.finish(self.run_.start("isolated tests", "isolated.log", self.prints(output), 60))
        self.assertEqual(self.run_.steps[-1]["State"], "FAIL")

    def test_an_isolated_test_passes_only_when_exactly_one_test_passed(self):
        one = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3608 filtered out; finished in 1.00s"
        none = "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3609 filtered out; finished in 0.00s"
        for name, command in [("ran", self.prints(one)), ("matched nothing", self.prints(none)), ("crashed", self.prints(one, 101))]:
            self.run_.finish(self.run_.start(name, f"{name}.log", command, 60))
        self.assertEqual([s["State"] for s in self.run_.steps], ["PASS", "FAIL", "FAIL"])
        self.assertEqual(len(self.run_.deferred), 2)
        self.assertIn("did not run exactly one test", self.run_.deferred[0])
        self.assertIn("exit 101", self.run_.deferred[1])

    def test_an_isolated_test_past_its_limit_is_killed_and_fails(self):
        handle = self.run_.start("slow", "slow.log", [sys.executable, "-c", "import time; time.sleep(30)"], 0)
        self.run_.finish(handle)
        self.assertEqual((self.run_.steps[-1]["State"], self.run_.steps[-1]["ExitCode"]), ("FAIL", 124))


class TestExecutableTests(unittest.TestCase):
    def test_the_lib_unit_test_artifact_of_the_target_is_chosen(self):
        import tempfile

        import final_accept

        def artifact(name, kind, test, exe):
            return json.dumps({"reason": "compiler-artifact", "target": {"name": name, "kind": kind}, "profile": {"test": test}, "executable": exe})

        lines = [
            "   Compiling aoww-core v0.1.0",
            artifact("aoww_core", ["lib"], False, None),
            artifact("public_contracts", ["test"], True, "contracts.exe"),
            artifact("aoww_query", ["lib"], True, "query.exe"),
            artifact("aoww_core", ["lib"], True, "obsolete.exe"),
            artifact("core_runtime", ["test"], True, "core.exe"),
            '{"reason": "build-finished", "success": true}',
        ]
        with tempfile.TemporaryDirectory() as temp:
            log = Path(temp) / "build.log"
            log.write_text("\n".join(lines), encoding="utf-8")
            self.assertEqual(final_accept.test_executable(log, final_accept.CORE_TEST_TARGET), "core.exe")
            self.assertIsNone(final_accept.test_executable(log, "aoww_world"))


if __name__ == "__main__":
    unittest.main()
