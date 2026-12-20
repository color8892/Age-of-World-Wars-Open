"""Unit tests for the ruff/mypy wrapper."""
from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_python


class CheckPythonTests(unittest.TestCase):
    def run_main(self, installed: set[str], codes: dict[str, int], *argv: str) -> tuple[int, list[str]]:
        calls: list[str] = []

        def fake_run(name: str, module: str, args: object, root: Path) -> int:
            calls.append(name)
            return codes.get(name, 0)

        with patch.object(check_python, "available", lambda module: module in installed), \
                patch.object(check_python, "run_tool", fake_run), \
                patch("sys.stdout"), patch("sys.stderr"):
            return check_python.main(list(argv)), calls

    def test_all_pass(self) -> None:
        self.assertEqual(self.run_main({"ruff", "mypy"}, {}), (0, ["ruff", "mypy"]))

    def test_any_failure_fails_but_runs_every_tool(self) -> None:
        self.assertEqual(self.run_main({"ruff", "mypy"}, {"ruff": 1}), (1, ["ruff", "mypy"]))

    def test_missing_tool_is_not_run_unless_required(self) -> None:
        self.assertEqual(self.run_main({"ruff"}, {}), (0, ["ruff"]))
        self.assertEqual(self.run_main({"ruff"}, {}, "--require"), (1, ["ruff"]))

    def test_tool_table_matches_ci_pins(self) -> None:
        pins = (Path(__file__).with_name("requirements-dev.txt")).read_text(encoding="utf-8")
        for _name, module, _args in check_python.TOOLS:
            self.assertIn(f"{module}==", pins)

    def test_find_exe_falls_back_to_winget_links_on_windows(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            links = Path(tmp) / "Microsoft" / "WinGet" / "Links"
            links.mkdir(parents=True)
            exe = links / "ruff.exe"
            exe.write_bytes(b"")
            with patch("shutil.which", return_value=None), \
                    patch.object(check_python.sys, "platform", "win32"), \
                    patch.dict("os.environ", {"LOCALAPPDATA": tmp}, clear=False):
                self.assertEqual(check_python.find_exe("ruff"), str(exe))


if __name__ == "__main__":
    unittest.main()
