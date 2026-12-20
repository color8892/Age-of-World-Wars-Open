import csv
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from performance_matrix import daily_phases, force_arguments, main, parse, starting_forces, summarize


class MatrixTests(unittest.TestCase):
    line = "sample threads=4 repeat=1 days=2 elapsed_ms=400.000 checksum=0123456789abcdef\n"
    days = "day\t4\t1\t100.0\t0\nday\t4\t2\t300.0\t0\n"

    def test_external_target_and_p95_only_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp).resolve()
            binary = target / "release" / ("aoww.exe" if os.name == "nt" else "aoww")
            binary.parent.mkdir()
            binary.write_bytes(b"test")

            def run(command, root, out, name, env):
                self.assertEqual(out.parent, target / "validation")
                self.assertEqual(command[command.index("--repeat") + 1], "1")
                times = (80, 320) if name.endswith("-current") else (100, 300)
                (out / f"{name}.stdout.log").write_text(self.line.replace("threads=4", "threads=1"), encoding="utf8")
                (out / f"{name}.stderr.log").write_text(
                    "".join(f"day\t1\t{i}\t{ms}\t0\n" for i, ms in enumerate(times, 1)), encoding="utf8")
                return {"exit_code": 0}

            with patch("performance_matrix.target_dir", return_value=target), patch("performance_matrix.measured", run), patch("builtins.print"):
                self.assertEqual(main(["--before", __file__, "--wars", "historical", "--threads", "1",
                                       "--days", "2", "--data", tmp]), 1)

    def test_samples(self):
        checksum, samples, daily = parse(self.line, self.days, [4], 1, 2)
        self.assertEqual(checksum, "0123456789abcdef")
        self.assertEqual(samples[4], [200])
        self.assertEqual(daily[4], [100, 300])

    def test_incomplete(self):
        for out, err in [(self.line, ""), (self.line*2, self.days), ("", self.days),
                         (self.line, self.days.replace("\t2\t", "\t1\t")), (self.line.replace("400", "0"), self.days)]:
            with self.assertRaises(ValueError):
                parse(out, err, [4], 1, 2)

    def test_divergence(self):
        with self.assertRaisesRegex(ValueError, "divergent"):
            parse(self.line+self.line.replace("repeat=1", "repeat=2").replace("abc", "123"), self.days*2, [4], 2, 2)

    def test_comparison(self):
        a = dict(version="current", samples={4: [220, 200]}, daily={4: [185, 235]}, checksum="abc")
        b = dict(a, version="before", samples={4: [200]})
        row = summarize("historical", [a, b], [4], 3)[0]
        self.assertEqual(row["status"], "regression")
        self.assertEqual(row["median_ms"], 210)
        self.assertEqual(row["p95_day_ms"], 235)
        self.assertTrue(row["goal_met"])
        self.assertEqual(summarize("historical", [a, b], [4], 6)[0]["status"], "pass")
        b["checksum"] = "def"
        self.assertEqual(summarize("historical", [a, b], [4], 3)[0]["status"], "changed-result")
        b["version"] = "current"
        with self.assertRaisesRegex(ValueError, "across rounds"):
            summarize("historical", [a, b], [4], 3)

    def test_scaled_workload_validates_forces_and_keeps_comparison_gates(self):
        self.assertEqual(force_arguments(1), [])
        self.assertEqual(force_arguments(3), ["--div-scale", "3", "--air-scale", "3", "--navy-scale", "3"])
        self.assertEqual(force_arguments(20)[1::2], ["20"] * 3)
        for scale in (0, -1, 21, 101):
            with self.assertRaises(ValueError):
                force_arguments(scale)
        header = ("loaded 25 countries, 55 states in 6 ms; 120 starting divisions, war mode Chaos\n"
                  "starting forces: 9 air wings (990 aircraft), 18 named ships, 6 fleets; force scale air x3 navy x3")
        forces = starting_forces(header, 3)
        self.assertEqual(forces, dict(divisions=120, wings=9, aircraft=990, ships=18, fleets=6))
        for broken in ("", header.replace("x3", "x30"), header.replace("navy x3", "navy x1")):
            with self.assertRaisesRegex(ValueError, "workload"):
                starting_forces(broken, 3)
        new = dict(version="current", samples={1: [1500], 8: [750]}, daily={1: [1700], 8: [900]},
                   checksum="abc", forces=forces)
        old = dict(new, version="before", samples={1: [1600], 8: [700]}, daily={1: [1800], 8: [1000]})
        row = summarize("chaos", [new, old], [1, 8], 3, 3)[1]
        self.assertEqual(row["status"], "regression")
        self.assertEqual(row["speedup_vs_one"], 2)
        self.assertIsNone(row["goal_met"])
        self.assertEqual(row["baseline_p95_day_ms"], 1000)
        self.assertAlmostEqual(row["p95_delta_pct"], -10)
        self.assertFalse(row["p95_warning"])
        tail = dict(new, samples=old["samples"], daily={1: [1800], 8: [1200]})
        comparison = summarize("chaos", [tail, old], [1, 8], 3, 3)[1]
        self.assertEqual(comparison["status"], "regression")
        self.assertTrue(comparison["p95_warning"])
        old["checksum"] = "def"
        self.assertEqual(summarize("chaos", [new, old], [8], 3, 3)[0]["status"], "changed-result")
        old["forces"] = dict(forces, divisions=119)
        with self.assertRaisesRegex(ValueError, "starting forces"):
            summarize("chaos", [new, old], [1, 8], 3, 3)

    def test_phases_keep_worker_and_version_separate(self):
        raw = ("day\t4\t1\t100\t60\t13.5\t9\t4\t50\n"
               "day\t4\t2\t300\t140\t23.5\t12\t8\t51\n")
        self.assertEqual(daily_phases(self.days, [4]), {})
        phases = daily_phases(raw, [4])
        now = dict(version="current", samples={4: [200]}, daily={4: [100, 300]}, checksum="abc", phases=phases)
        past = dict(now, version="before", phases=daily_phases(raw.replace("140", "220"), [4]))
        row = summarize("historical", [now, past], [4], 3)[0]
        self.assertEqual(row["median_hourly_phase_ms"], 100)
        self.assertEqual(row["baseline_hourly_phase_ms"], 140)
        self.assertEqual(row["median_supply_phase_ms"], 18.5)
        self.assertIsNone(row["speedup_vs_one"])
        with self.assertRaisesRegex(ValueError, "phase duration"):
            daily_phases(raw.replace("13.5", "nan"), [4])

    def test_driver_writes_every_thread_and_war_with_matched_phases(self):
        def run(cmd, root, out, name, env):
            self.assertEqual(cmd[-6:], force_arguments(3))
            self.assertEqual(cmd[cmd.index("--threads")+1], "1,8")
            phase = 40 if name.endswith("-before") else 30
            header = ("120 starting divisions\nstarting forces: 9 air wings (990 aircraft), "
                      "18 named ships, 6 fleets; force scale air x3 navy x3\n")
            samples = self.line.replace("threads=4", "threads=1") + self.line.replace("threads=4", "threads=8")
            days = "".join(f"day\t{n}\t{d}\t200\t{phase}\t{n}\t0\t0\t120\n"
                           for n in (1, 8) for d in (1, 2))
            (out / f"{name}.stdout.log").write_text(header+samples, encoding="utf8")
            (out / f"{name}.stderr.log").write_text(days, encoding="utf8")
            return {"exit_code": 0}

        with tempfile.TemporaryDirectory() as tmp, patch("performance_matrix.measured", run), patch("builtins.print"):
            out = Path(tmp)/"result"
            self.assertEqual(main(["--exe", __file__, "--before", __file__, "--data", tmp, "--out", str(out),
                                   "--wars", "historical,chaos", "--force-scale", "3",
                                   "--days", "2", "--rounds", "2", "--repeat", "1"]), 0)
            report = json.loads((out/"matrix.json").read_text(encoding="utf8"))
            with (out/"matrix.csv").open(encoding="utf8", newline="") as csv_file:
                rows = list(csv.DictReader(csv_file))
        self.assertEqual([run["version"] for run in report["runs"]], ["current", "before"] * 4)
        self.assertEqual(len(rows), len(report["rows"]))
        self.assertEqual([(v["war"], int(v["threads"])) for v in rows],
                         [("historical", 1), ("historical", 8), ("chaos", 1), ("chaos", 8)])
        for row in report["rows"]:
            self.assertEqual(row["median_hourly_phase_ms"], 30)
            self.assertEqual(row["baseline_hourly_phase_ms"], 40)
            self.assertEqual(row["median_supply_phase_ms"], row["threads"])
