import json
import subprocess
import sys
import unittest
from pathlib import Path

from unittest.mock import patch

import aoww
import measure_baseline

SCRIPT = Path(__file__).with_name("aoww.py")


def run(*args):
    return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True)


class EntryPointTests(unittest.TestCase):
    def test_check_propagates_clippy_safety_failure(self):
        def run_check(cmd):
            return (int(any(Path(arg).name == "clippy_safety.py" for arg in cmd)), "", "")

        with patch("aoww._run_captured", side_effect=run_check):
            self.assertEqual(aoww.check([]), 1)

    def test_help_lists_every_command(self):
        result = run("--help")
        self.assertEqual(result.returncode, 0)
        for command in ("dev", "smoke", "sim-run", "targeted", "report", "quick", "check", "ci", "validate", "accept", "clean", "trim", "coverage"):
            self.assertIn(command, result.stdout)

    @patch("validation_process.resource_directory")
    @patch("validation_process.heavy_lane")
    @patch("aoww.subprocess.run")
    def test_desktop_reuses_the_fast_link_and_forwards_game_arguments(self, launch, _lane, _directory):
        artifact = dict(reason="compiler-artifact", executable="custom/aoww.exe", fresh=True,
                        target=dict(name="aoww", kind=["bin"], src_path=str(aoww.ROOT / "src/main.rs")))
        launch.side_effect = [subprocess.CompletedProcess([], 0, json.dumps(artifact)), subprocess.CompletedProcess([], 7)]
        self.assertEqual(aoww.desktop(["--", "bench", "--data", "a b"]), 7)
        build, game = launch.call_args_list
        self.assertEqual(build.args[0][-3:], ["--", "-C", "linker=rust-lld"])
        self.assertEqual(game.args[0], ["custom/aoww.exe", "bench", "--data", "a b"])

    @patch("validation_process.resource_directory")
    @patch("validation_process.heavy_lane")
    @patch("aoww.subprocess.run")
    def test_desktop_never_runs_a_stale_binary(self, launch, _lane, _directory):
        for status in (101, 0):
            launch.reset_mock()
            launch.return_value = subprocess.CompletedProcess([], status, "")
            self.assertEqual(aoww.desktop([]), status or 1)
            launch.assert_called_once()

    def test_documented_constants_plan(self):
        result = run("targeted", "--suite", "constants", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        plan = json.loads(result.stdout.splitlines()[0])
        self.assertEqual(plan["packages"], ["aoww-data"])
        self.assertTrue(plan["plan_only"])

    def test_unknown_command_is_refused(self):
        result = run("bogus")
        self.assertEqual(result.returncode, 2)
        self.assertIn("unknown command", result.stderr)

    def test_dev_and_accept_dry_runs_reach_their_tools(self):
        dev = run("dev", "--dry-run")
        self.assertEqual(dev.returncode, 0, dev.stderr)
        self.assertEqual(json.loads(dev.stdout.splitlines()[0])["mode"], "dev")
        accept = run("accept", "--dry-run")
        self.assertEqual(accept.returncode, 0, accept.stderr)
        self.assertEqual(json.loads(accept.stdout)["state"], "PLAN_ONLY")

    @patch("validation_process.heavy_lane")
    @patch("aoww.run_heavy_tool", return_value=0)
    def test_coverage_preview_does_not_queue_behind_simulation(self, _tool, lane):
        self.assertEqual(aoww.main(["coverage", "--dry-run"]), 0)
        lane.assert_not_called()

    def test_coverage_dry_run_prints_the_cargo_command(self):
        result = run("coverage", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("llvm-cov", result.stdout)

    @patch("aoww.subprocess.run")
    @patch("validation_process.heavy_lane")
    @patch("validation_process.resource_directory")
    def test_edit_link_flags_only_reach_the_launcher(self, _directory, _lane, launch):
        launch.return_value = subprocess.CompletedProcess([], 3)
        self.assertEqual(aoww.desktop(["--edit"]), 3)
        self.assertEqual(launch.call_args.args[0][-4:], ["-C", "link-arg=/OPT:NOICF,NOREF", "-C", "link-arg=/DEBUG:NONE"])

    def test_default_command_is_dev(self):
        result = run("--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout.splitlines()[0])["mode"], "dev")

    def test_parse_time_passes_extracts_frontend_and_backend_seconds(self):
        sample = (
            "  time:   12.400; rss:  512MB ->  720MB ( +208MB)\ttype_check_crate\n"
            "  time:   14.375; rss:  720MB ->  890MB ( +170MB)\tMIR_borrow_checking\n"
            "  time:   58.125; rss: 1024MB -> 1500MB ( +476MB)\tLLVM_passes\n"
            "  time:  110.400; rss:   64MB -> 1500MB (+1436MB)\ttotal\n"
        )
        parsed = measure_baseline.parse_time_passes(sample)
        self.assertEqual(
            parsed,
            {
                "type_check_crate": 12.4,
                "MIR_borrow_checking": 14.375,
                "LLVM_passes": 58.125,
                "total": 110.4,
            },
        )


if __name__ == "__main__":
    unittest.main()
