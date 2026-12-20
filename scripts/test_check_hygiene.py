"""Unit tests for toolchain sync and commit message hygiene scripts."""
from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_commit_msg
import check_hygiene


class TestCheckHygiene(unittest.TestCase):
    def test_matching_toolchain_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.0"\n', encoding="utf-8")
            wf_dir = root / ".github" / "workflows"
            wf_dir.mkdir(parents=True)
            (wf_dir / "ci.yml").write_text(
                "jobs:\n  windows:\n    steps:\n      - uses: dtolnay/rust-toolchain@master\n        with:\n          toolchain: 1.100.0\n",
                encoding="utf-8",
            )
            report = check_hygiene.check_toolchain_sync(root)
            self.assertEqual(report["state"], "PASS")
            self.assertEqual(report["violations"], [])

    def test_mismatched_toolchain_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.0"\n', encoding="utf-8")
            wf_dir = root / ".github" / "workflows"
            wf_dir.mkdir(parents=True)
            (wf_dir / "ci.yml").write_text(
                "jobs:\n  windows:\n    steps:\n      - with:\n          toolchain: 1.98.0\n",
                encoding="utf-8",
            )
            report = check_hygiene.check_toolchain_sync(root)
            self.assertEqual(report["state"], "FAIL")
            self.assertEqual(len(report["violations"]), 1)
            self.assertEqual(report["violations"][0]["expected"], "1.100.0")
            self.assertEqual(report["violations"][0]["actual"], "1.98.0")


class TestCheckCommitMsg(unittest.TestCase):
    def test_subject_only_is_rejected(self):
        errors = check_commit_msg.validate_commit_message("feat: subject without body\n# comment\n")
        self.assertTrue(errors)

    def test_missing_blank_separator_is_rejected(self):
        errors = check_commit_msg.validate_commit_message("feat: subject\nbody directly on line 2\n")
        self.assertTrue(errors)

    def test_subject_blank_and_body_passes_ignoring_scissor_diff(self):
        msg = (
            "refactor: harden sim paths\n"
            "\n"
            "Explain why the invariants hold and what checks ran.\n"
            "# ------------------------ >8 ------------------------\n"
            "# comment\n"
        )
        self.assertEqual(check_commit_msg.validate_commit_message(msg), [])

    def test_merge_commit_without_body_passes(self):
        self.assertEqual(check_commit_msg.validate_commit_message("Merge pull request #50 from user/branch\n"), [])


if __name__ == "__main__":
    unittest.main()
