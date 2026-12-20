import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import determinism_matrix as dm

CASE = {"name": "x", "war": "historical", "days": 3, "checkpoints": [1, 3]}
OUT = (
    "checkpoint threads=1 repeat=1 day=1 checksum=aa\n"
    "checkpoint threads=1 repeat=1 day=3 checksum=bb\n"
    "checkpoint threads=8 repeat=1 day=1 checksum=aa\n"
    "checkpoint threads=8 repeat=1 day=3 checksum=bb\n"
    "sample threads=8 repeat=1 days=3 elapsed_ms=1.0 checksum=bb\n"
)


class DeterminismMatrixTests(unittest.TestCase):
    def test_external_target_and_missing_baseline(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "iterate").mkdir()
            (root / "iterate/aoww.exe").touch()
            (root / "map").mkdir()
            (root / "map/definition.csv").touch()
            with patch.object(dm.perf_bench, "target_dir", return_value=root) as locate, patch.object(dm, "BASELINE", root / "absent.json"), patch.object(dm.sys, "stderr") as err:
                self.assertEqual(dm.main(["--data", directory]), 2)
                locate.assert_called_once()
                self.assertIn("cannot read determinism baseline", str(err.write.call_args_list))

    def test_short_runs_share_load_without_losing_worker_results(self):
        for isolate, count in [(False, 4), (True, 6)]:
            with patch.object(dm, "run_case", return_value=(0, OUT)) as run:
                results = dm.run_matrix(Path("exe"), Path("data"), dm.CASES, [1, 8], isolated=isolate)
            self.assertEqual(run.call_count, count)
            self.assertEqual(set(results), {(case["name"], t) for case in dm.CASES for t in (1, 8)})
            for call in run.call_args_list:
                case, workers = call.args[2:]
                if isolate or case["days"] == 150:
                    self.assertEqual(len(workers), 1)
                else:
                    self.assertEqual(workers, (1, 8))

    def test_isolated_runs_keep_order_and_save_both_success_and_failure_output(self):
        order = []
        def record(exe, data, case, workers):
            name = case["name"]
            order.append((name, workers))
            return (1 if name == "chaos12" else 0), f"{name} {workers}"

        with tempfile.TemporaryDirectory() as temp, patch.object(dm, "run_case", side_effect=record):
            root = Path(temp)
            results = dm.run_matrix(root, root, dm.CASES, [1, 8], isolated=True, log_dir=root)
            self.assertEqual(order, [(case["name"], (n,)) for case in dm.CASES for n in (1, 8)])
            self.assertEqual(len(list(root.glob("*.log"))), 6)
            for (name, n), (code, text) in results.items():
                self.assertEqual((root / f"{name}-threads-{n}.log").read_text(encoding="utf-8"), text)
                self.assertEqual(code, int(name == "chaos12"))

    def test_usage_stops_at_first_checkpoint_and_preserves_all_output(self):
        stream = "loading...\nthreads |  ms/day\n" + OUT
        with patch.object(dm.time, "perf_counter", side_effect=[3.0, 5.0]), \
             patch.object(dm, "process_cpu_seconds", side_effect=[17.25, 22.25]):
            proc = type("Probe", (), {"stdout": io.StringIO(stream)})()
            result = dm.read_usage(proc, 1)
        self.assertEqual(result, stream + "process_window threads=1 wall_s=2.000000 cpu_s=5.000000 average_cores=2.500\n")
        self.assertEqual(dm.parse_checkpoints(result), dm.parse_checkpoints(OUT))

    def test_usage_does_not_invent_cpu_times_or_hide_incomplete_output(self):
        for stream in [OUT, "threads |  ms/day\n" + OUT, "threads |  ms/day\nfailed"]:
            with patch.object(dm, "process_cpu_seconds", return_value=None):
                proc = type("Probe", (), {"stdout": io.StringIO(stream)})()
                self.assertEqual(dm.read_usage(proc, 1), stream)

    def test_optional_stress_runs_once_and_record_never_overwrites_on_a_bad_checkpoint(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "map").mkdir()
            (root / "map/definition.csv").touch()
            exe = root / "aoww.exe"
            exe.touch()
            baseline = root / "baseline.json"
            args = ["--exe", str(exe), "--data", temp, "--isolated", "--record"]
            order = []
            mode = ""

            def run(exe, data, case, workers):
                t, = workers
                order.append((case.get("div_scale", 1), t, case["days"]))
                stress = case == dm.LAND_STRESS
                value = "cc" if stress and mode == "different" and t == 8 else "bb"
                out = "".join(f"checkpoint threads={t} repeat=1 day={d} checksum={value}\n" for d in case["checkpoints"])
                if stress and mode == "duplicate":
                    out += out
                return 0, out

            with patch.object(dm, "BASELINE", baseline), patch.object(dm, "run_case", side_effect=run), \
                 contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(dm.main([*args, "--land-stress"]), 0)
                self.assertEqual(order, [(s, t, d) for s, d in [(1, 3), (1, 12), (20, 12), (1, 150)] for t in (1, 8)])
                saved = baseline.read_bytes()
                self.assertIn(dm.LAND_STRESS["name"], json.loads(saved))
                for mode in ("different", "duplicate"):
                    with self.subTest(mode=mode):
                        self.assertEqual(dm.main([*args, "--land-stress"]), 1)
                        self.assertEqual(baseline.read_bytes(), saved)
                self.assertEqual(dm.main(args), 0)
                self.assertEqual(baseline.read_bytes(), saved)

    def test_short_replay_checks_fixed_hashes_and_keeps_optional_stress_in_order(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "map").mkdir()
            (root / "map/definition.csv").touch()
            exe = root / "aoww.exe"
            exe.touch()
            baseline = root / "baseline.json"
            baseline.write_bytes(dm.BASELINE.read_bytes())
            original = baseline.read_bytes()
            expected = json.loads(original)
            calls = []
            mismatch = False

            def run(exe, data, case, workers):
                t, = workers
                calls.append((case["name"], t))
                checkpoints = expected[case["name"]]
                rows = []
                for day in case["checkpoints"]:
                    value = checkpoints[str(day)]
                    if mismatch and t == 8 and case == dm.LAND_STRESS and day == 6:
                        value = "aa"
                    rows.append(f"checkpoint threads={t} repeat=1 day={day} checksum={value}")
                return 0, "\n".join(rows)

            args = ["--exe", str(exe), "--data", temp, "--isolated", "--threads", "1,8", "--short"]
            with patch.object(dm, "BASELINE", baseline), patch.object(dm, "run_case", side_effect=run), \
                    contextlib.redirect_stdout(io.StringIO()) as out, contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(dm.main(args), 0)
                self.assertEqual(calls, [(name, t) for name in ("hist3", "chaos12") for t in (1, 8)])
                self.assertIn("determinism (short): PASS", out.getvalue())
                calls.clear()
                mismatch = True
                self.assertEqual(dm.main([*args, "--land-stress"]), 1)
                self.assertEqual(calls, [(name, t) for name in ("hist3", "chaos12", "chaos12_land20") for t in (1, 8)])
                self.assertIn("threads=8 day=6", err.getvalue())
                self.assertEqual(baseline.read_bytes(), original)

    def test_short_replay_cannot_record_even_with_optional_stress(self):
        with patch.object(dm, "run_matrix") as run, contextlib.redirect_stderr(io.StringIO()) as err:
            with self.assertRaises(SystemExit) as exit_info:
                dm.main(["--short", "--record", "--land-stress"])
            self.assertEqual(exit_info.exception.code, 2)
            self.assertIn("--short", err.getvalue())
            self.assertIn("--record", err.getvalue())
            run.assert_not_called()

    def test_force_parallel_sets_the_gate_switch_only_when_asked_and_never_records(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "map").mkdir()
            (root / "map/definition.csv").touch()
            exe = root / "aoww.exe"
            exe.touch()
            baseline = root / "baseline.json"
            baseline.write_bytes(dm.BASELINE.read_bytes())
            expected = json.loads(baseline.read_bytes())
            seen = []

            def run(exe, data, case, workers):
                seen.append(dm.os.environ.get("AOWW_FORCE_PARALLEL"))
                t, = workers
                return 0, "".join(f"checkpoint threads={t} repeat=1 day={d} checksum={expected[case['name']][str(d)]}\n"
                                  for d in case["checkpoints"])

            args = ["--exe", str(exe), "--data", temp, "--isolated", "--threads", "1,8", "--short"]
            with patch.dict(dm.os.environ, {"AOWW_FORCE_PARALLEL": "1"}), patch.object(dm, "BASELINE", baseline), \
                    patch.object(dm, "run_case", side_effect=run), \
                    contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(dm.main([*args, "--force-parallel"]), 0)
                self.assertEqual(set(seen), {"1"})
                seen.clear()
                self.assertEqual(dm.main(args), 0)
                self.assertEqual(set(seen), {None})
                with self.assertRaises(SystemExit) as exit_info:
                    dm.main(["--exe", str(exe), "--data", temp, "--record", "--force-parallel"])
                self.assertEqual(exit_info.exception.code, 2)
                self.assertIn("--force-parallel", err.getvalue())

    def test_parse_reads_only_checkpoint_lines(self):
        self.assertEqual(dm.parse_checkpoints(OUT), {(1, 1): "aa", (1, 3): "bb", (8, 1): "aa", (8, 3): "bb"})

    def test_matching_baseline_passes(self):
        found = dm.parse_checkpoints(OUT)
        self.assertEqual(dm.compare(CASE, found, {"1": "aa", "3": "bb"}, [1, 8]), [])

    def test_changed_result_and_thread_divergence_are_reported(self):
        found = dm.parse_checkpoints(OUT)
        found[(8, 3)] = "cc"
        problems = dm.compare(CASE, found, {"1": "aa", "3": "bb"}, [1, 8])
        self.assertEqual(len(problems), 1)
        self.assertIn("threads=8 day=3", problems[0])

    def test_missing_checkpoint_or_baseline_is_a_failure(self):
        self.assertEqual(len(dm.compare(CASE, {}, {"1": "aa", "3": "bb"}, [1])), 2)
        self.assertEqual(len(dm.compare(CASE, dm.parse_checkpoints(OUT), {"1": "aa"}, [1])), 1)

    def test_shipped_baseline_covers_every_case(self):
        base = json.loads(dm.BASELINE.read_text(encoding="utf-8"))
        for case in dm.CASES:
            self.assertEqual(sorted(base[case["name"]]), sorted(str(d) for d in case["checkpoints"]))


if __name__ == "__main__":
    unittest.main()
