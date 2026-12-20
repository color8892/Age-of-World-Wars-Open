import argparse
import unittest
from pathlib import Path

import coverage_report as cr

ROOT = Path("/repo")


def entry(path, covered, count):
    block = {"count": count, "covered": covered}
    return {"filename": path, "summary": {"lines": block, "functions": block, "regions": block}}


class ClassifyTests(unittest.TestCase):
    def test_modules_and_exclusions(self):
        self.assertEqual(cr.classify("crates/core/src/sim/mod.rs"), ("core", "sim"))
        self.assertEqual(cr.classify("crates/core/src/world.rs"), ("core", "world"))
        self.assertEqual(cr.classify("src/gui/panel.rs"), ("app", "gui"))
        self.assertIsNone(cr.classify("crates/core/src/sim/air_tests.rs"))
        self.assertIsNone(cr.classify("crates/core/src/sim/tests_land.rs"))
        self.assertIsNone(cr.classify("crates/core/src/sim/tests_land/a.rs"))
        self.assertIsNone(cr.classify("crates/core/tests/public_contracts.rs"))
        self.assertIsNone(cr.classify("/root/.cargo/registry/serde/src/lib.rs"))

    def test_big_directories_split_one_level(self):
        split = frozenset({"core/sim"})
        self.assertEqual(cr.classify("crates/core/src/sim/air/a.rs", split), ("core", "sim/air"))
        self.assertEqual(cr.classify("crates/core/src/sim/civil_war.rs", split), ("core", "sim/civil_war"))
        self.assertEqual(cr.classify("crates/core/src/sim/x_test_fixture.rs", split), None)

    def test_windows_paths(self):
        self.assertEqual(cr.normalise("C:\\repo\\crates\\core\\src\\a.rs", Path("C:/repo")), "crates/core/src/a.rs")


class SummaryTests(unittest.TestCase):
    def export(self):
        return {"data": [{"files": [
            entry("/repo/crates/core/src/sim/a.rs", 50, 100),
            entry("/repo/crates/core/src/sim/b.rs", 0, 100),
            entry("/repo/crates/core/src/tiny.rs", 0, 4),
            entry("/repo/crates/types/src/lib.rs", 10, 10),
            entry("/repo/crates/core/src/sim/a_tests.rs", 90, 90),
        ]}]}

    def test_aggregation_and_priority(self):
        s = cr.summarise(self.export(), ROOT)
        crates = {c["name"]: c for c in s["crates"]}
        self.assertEqual(crates["core"]["lines"], 204)
        self.assertEqual(crates["core"]["uncovered_lines"], 154)
        self.assertEqual(crates["types"]["line_pct"], 100.0)
        self.assertEqual([m["name"] for m in s["priority"]], ["core/sim", "core/tiny"])
        self.assertEqual(s["priority"][0]["files"], 2)
        self.assertEqual(s["total"]["lines"], 214)

    def test_render_lists_priority(self):
        text = cr.render(cr.summarise(self.export(), ROOT), top=1)
        self.assertIn("`core/sim`", text.split("## Per module")[0])
        self.assertNotIn("`core/tiny`", text.split("## Per module")[0])

    def test_files_priority_lists_the_largest_gaps_first(self):
        s = cr.summarise(self.export(), ROOT)
        self.assertEqual([f["name"] for f in s["files_priority"]],
                         ["crates/core/src/sim/b.rs", "crates/core/src/sim/a.rs", "crates/core/src/tiny.rs"])
        self.assertEqual(s["files_priority"][0]["uncovered_lines"], 100)
        text = cr.render(s, top=1, top_files=2)
        self.assertIn("`crates/core/src/sim/b.rs`", text)
        self.assertNotIn("`crates/core/src/tiny.rs`", text.split("## Per module")[0])

    def test_instrumented_builds_keep_intermediates_out_of_a_configured_build_dir(self):
        self.assertEqual(str(cr.ROOT / "target"), cr.cargo_env({})["CARGO_BUILD_BUILD_DIR"])
        self.assertEqual("D:/chosen", cr.cargo_env({"CARGO_BUILD_BUILD_DIR": "D:/chosen"})["CARGO_BUILD_BUILD_DIR"])

    def test_command_scopes(self):
        base = dict(package=None, app=False, jobs=4)
        cmd = cr.cargo_command(argparse.Namespace(**base), Path("x.json"))
        self.assertIn("--workspace", cmd)
        self.assertIn("--exclude", cmd)
        cmd = cr.cargo_command(argparse.Namespace(**{**base, "package": ["aoww-core"]}), Path("x.json"))
        self.assertEqual(cmd[cmd.index("-p") + 1], "aoww-core")
        self.assertNotIn("--workspace", cmd)
        self.assertIn("--tests", cmd)
        self.assertIn("aoww-core/test-support", cmd)
        leaf = cr.cargo_command(argparse.Namespace(**{**base, "package": ["aoww-world"]}), Path("x.json"))
        self.assertNotIn("--features", leaf)


if __name__ == "__main__":
    unittest.main()
