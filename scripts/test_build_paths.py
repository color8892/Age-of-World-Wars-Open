import json
from pathlib import Path
import stat
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

import build_paths as b


class BuildPaths(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name).resolve()
        self.root = self.base / "workspace"
        self.root.mkdir()

    def test_a_config_copied_into_another_checkout_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            owner, copy, shared = base / "owner", base / "copy", base / "shared"
            for checkout in (owner, copy):
                (checkout / ".cargo").mkdir(parents=True)
                (checkout / ".cargo" / "config.local.toml").write_text(
                    f"[build]\nbuild-dir = '{shared.as_posix()}'\n", encoding="utf-8")
            self.assertIsNone(b.foreign_build_dir(copy, environ={}), "an unclaimed directory is not refused")
            b.claim_build_dir(owner, shared)
            self.assertIsNone(b.foreign_build_dir(owner, environ={}))
            self.assertIn(str(owner), b.foreign_build_dir(copy, environ={}))
            self.assertIsNone(b.foreign_build_dir(copy, environ={"CARGO_BUILD_BUILD_DIR": "elsewhere"}))

    def test_selection_is_read_only_and_environment_templates_remain_raw(self):
        path = self.base / "new-cache"
        choice = b.select_build_dir(self.root, path, environ={"CARGO_BUILD_BUILD_DIR": "ignored"})
        self.assertEqual(choice, {"source": "cli", "value": str(path), "environment_value": str(path)})
        self.assertFalse(path.exists())
        raw = "{workspace-root}/cache/{workspace-path-hash}"
        self.assertEqual(b.select_build_dir(self.root, environ={"CARGO_BUILD_BUILD_DIR": raw}),
                         {"source": "environment", "value": raw, "environment_value": raw})
        self.assertEqual(b.select_build_dir(self.root, environ={}),
                         {"source": "cargo-default-or-config", "value": None, "environment_value": None})

    def test_claim_new_or_empty_then_read_only_validate_without_rewriting_marker(self):
        for existing in (False, True):
            with self.subTest(existing=existing):
                path = self.base / f"cache-{existing}"
                if existing:
                    path.mkdir()
                self.assertEqual(b.claim_build_dir(self.root, path), path)
                marker = path / b.MARKER
                owner = json.loads(marker.read_text())
                owner["benchmark"] = "extra provenance is permitted"
                marker.write_text(json.dumps(owner), encoding="utf-8")
                before = marker.read_bytes()
                (path / "artifact").write_bytes(b"already compiled")
                self.assertEqual(b.claim_build_dir(self.root, path), path)
                self.assertEqual(b.validate_owned(self.root, path), path)
                self.assertEqual(marker.read_bytes(), before)

    def test_unknown_nonempty_or_unowned_empty_is_not_maintenance_authority(self):
        for content in (False, True):
            path = self.base / f"unknown-{content}"
            path.mkdir()
            if content:
                (path / "keep.bin").write_bytes(b"keep")
                with self.assertRaisesRegex(ValueError, "nonempty"):
                    b.claim_build_dir(self.root, path)
            with self.assertRaisesRegex(ValueError, "owner marker"):
                b.validate_owned(self.root, path)
            self.assertFalse((path / b.MARKER).exists())
        target = self.root / "target"
        target.mkdir()
        (target / "old.bin").touch()
        self.assertEqual(b.validate_owned(self.root, "target"), target)
        self.assertFalse((target / b.MARKER).exists())

    def test_invalid_owner_is_never_overwritten_even_for_legacy_target(self):
        for changes in ({"schema": True}, {"workspace": str(self.base / "other")},
                        {"build_dir": str(self.base / "other")}, {"schema": 2}):
            with self.subTest(changes=changes):
                path = self.root / "target"
                path.mkdir(exist_ok=True)
                marker = path / b.MARKER
                marker.write_text(json.dumps({"schema": 1, "workspace": str(self.root), "build_dir": str(path), **changes}))
                before = marker.read_bytes()
                for action in (b.claim_build_dir, b.validate_owned):
                    with self.assertRaisesRegex(ValueError, "does not match"):
                        action(self.root, path)
                self.assertEqual(marker.read_bytes(), before)

    def test_roots_templates_reparse_ancestors_and_io_fail_closed(self):
        for path in (self.root, self.root.anchor, "{workspace-root}/cache", "", " "):
            with self.subTest(path=path), self.assertRaises(ValueError):
                b.select_build_dir(self.root, path)
        ancestor = self.base / "reparse"
        ancestor.mkdir()
        original = Path.lstat
        def lstat(path):
            if path == ancestor:
                return SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0x400)
            return original(path)
        with mock.patch.object(Path, "lstat", autospec=True, side_effect=lstat), self.assertRaisesRegex(ValueError, "junction"):
            b.select_build_dir(self.root, ancestor / "child")
        with mock.patch.object(Path, "lstat", side_effect=PermissionError("denied")):
            for action in (b.select_build_dir, b.claim_build_dir, b.validate_owned):
                with self.subTest(action=action), self.assertRaises(PermissionError):
                    action(self.root, self.base / "cache")


if __name__ == "__main__":
    unittest.main()
