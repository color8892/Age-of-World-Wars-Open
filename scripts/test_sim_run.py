from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import sim_run


class RunTests(unittest.TestCase):
    def test_reject_invalid_steps_before_launch(self):
        for steps in ["0", "13", "1,no"]:
            with self.assertRaises(SystemExit), redirect_stderr(StringIO()):
                sim_run.main(["--exe", __file__, "--checkpoints", steps])

    def test_run_uses_private_copy_and_sorted_steps(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(sim_run, "ROOT", Path(tmp)), redirect_stdout(StringIO()):
            with patch.object(sim_run, "execute", return_value=9) as run:
                self.assertEqual(sim_run.main(["--exe", __file__, "--checkpoints", "12,3,12", "--load", __file__]), 9)
            folder, cmd = run.call_args.args
            self.assertEqual(Path(cmd[0]).parent, folder)
            self.assertEqual(cmd[cmd.index("--war") + 1], "historical")
            self.assertNotIn("--game", cmd)
            self.assertEqual(cmd[cmd.index("--checkpoints") + 1], "3,12")
            self.assertEqual(cmd[-1], str(Path(__file__).resolve()))

    def test_chaos_resume_pins_inputs_and_publishes_private_command(self):
        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(StringIO()):
            root = Path(tmp) / "run results"
            args = ["--exe", __file__, "--war", "chaos", "--threads", "4", "--out-root", str(root),
                    "--days", "20", "--data", tmp, "--load", __file__]
            with patch.object(sim_run, "execute", return_value=0) as run:
                self.assertEqual(sim_run.main(args), 0)
            folder, cmd = run.call_args.args
            self.assertEqual(folder.parent, root.resolve())
            self.assertEqual(json.loads((folder / "command.json").read_text(encoding="utf8")), cmd)
            for option, value in [("--war", "chaos"), ("--threads", "4"), ("--game", str(Path(tmp).resolve())),
                                  ("--checkpoints", "20"), ("--load", str(Path(__file__).resolve())),
                                  ("--save", str(folder / "end.aoww"))]:
                self.assertEqual(cmd[cmd.index(option) + 1], value)

    def test_reject_missing_data_and_unknown_war_before_writing(self):
        with tempfile.TemporaryDirectory() as tmp, redirect_stderr(StringIO()):
            out = Path(tmp) / "unused"
            for invalid in (["--war", "missing"], ["--data", __file__]):
                with self.assertRaises(SystemExit):
                    sim_run.main(["--exe", __file__, "--out-root", str(out), *invalid])
            self.assertFalse(out.exists())

    def test_exit_receipt_on_error(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(sim_run, "heavy_lane"), patch.object(sim_run, "resource_directory"):
            with patch.object(sim_run.subprocess, "run", side_effect=OSError), self.assertRaises(OSError):
                sim_run.execute(Path(tmp), ["missing"])
            self.assertEqual((Path(tmp) / "exit.txt").read_text(), "1")
