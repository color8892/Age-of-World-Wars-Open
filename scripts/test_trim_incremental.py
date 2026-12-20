"""Synthetic incremental-cache retention and safety tests; no Cargo or real cache."""
import contextlib
import io
import json
import os
import stat
from pathlib import Path
import tempfile
import time
import unittest
from unittest import mock

import trim_incremental as trim


class TrimIncrementalTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.cache = self.root / "target" / "iterate" / "incremental"
        self.cache.mkdir(parents=True)
        # Not created here: most tests run without a check-only cache.
        self.check = self.root / "target" / "check-par" / "iterate" / "incremental"
        self.lane = mock.patch.object(trim.v, "heavy_lane", return_value=contextlib.nullcontext())
        self.lane.start()
        self.addCleanup(self.lane.stop)

    def session(self, bucket, name, stamp, size=3, cache=None):
        path = (self.cache if cache is None else cache) / bucket / name
        path.mkdir(parents=True)
        for filename in ("dep-graph.bin", "query-cache.bin", "work-products.bin"):
            (path / filename).write_bytes(b"x" * size)
        os.utime(path, ns=(stamp, stamp))
        return path

    def test_read_only_session_directory_is_removed(self):
        # Windows refuses to remove a directory that carries the read-only attribute,
        # including the session directory itself, not only what is inside it.
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        entries = [old, *old.iterdir()]
        for entry in entries:
            os.chmod(entry, entry.stat().st_mode & ~stat.S_IWRITE)
        self.addCleanup(lambda: [os.chmod(e, e.stat().st_mode | stat.S_IWRITE) for e in entries if e.exists()])
        result = trim.trim(self.root, limit_gb=0)
        self.assertEqual([str(old)], result["removed"])
        self.assertFalse(old.exists())
        self.assertTrue(latest.exists())

    def test_directory_allocation_size_only_changes_keep_snapshot_and_trim_stable(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        actual_stat = Path.stat
        allocation_size = [0]
        class DirectoryStat:
            def __init__(self, actual):
                self.actual = actual
                self.st_size = allocation_size[0]
            def __getattr__(self, name):
                return getattr(self.actual, name)
        def changing_stat(path, *args, **kwargs):
            actual = actual_stat(path, *args, **kwargs)
            return DirectoryStat(actual) if stat.S_ISDIR(actual.st_mode) else actual
        actual_plan = trim.plan
        def planned_then_allocation_changes(*args):
            result = actual_plan(*args)
            allocation_size[0] = 4096
            return result
        with mock.patch.object(Path, "stat", changing_stat):
            before = trim.snapshot(self.cache)
            allocation_size[0] = 4096
            self.assertEqual(before, trim.snapshot(self.cache))
            self.assertEqual(18, trim.measured(before))
            self.assertTrue(all(row[2] == 0 for row in before if stat.S_ISDIR(row[1])))
            allocation_size[0] = 0
            with mock.patch.object(trim, "plan", side_effect=planned_then_allocation_changes):
                report = trim.trim(self.root, limit_gb=0)
        self.assertEqual([str(old)], report["removed"])
        self.assertFalse(old.exists())
        self.assertTrue(latest.exists())
        self.assertEqual(9, report["remaining"])

    def test_directory_member_rename_still_refuses_removal(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        (old / "nested").mkdir()
        os.utime(old, ns=(100, 100))
        actual_plan = trim.plan
        def rename_after_plan(*args):
            result = actual_plan(*args)
            (old / "nested").rename(old / "renamed")
            return result
        with mock.patch.object(trim, "plan", side_effect=rename_after_plan):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root, limit_gb=0)
        report = caught.exception.report
        self.assertEqual("session_snapshot", report["failed_phase"])
        self.assertEqual([], report["removed"])
        self.assertTrue(old.exists() and latest.exists() and (old / "renamed").is_dir())
        changes = report["snapshot_mismatch"]["differences"]
        self.assertTrue(any(row["relative_path"] == "nested" and row["field"] == "entry" for row in changes))
        self.assertTrue(any(row["relative_path"] == "renamed" and row["field"] == "entry" for row in changes))

    def test_file_size_change_with_restored_mtime_still_refuses_removal(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        victim = old / "query-cache.bin"
        before = victim.stat()
        actual_plan = trim.plan
        def resize_after_plan(*args):
            result = actual_plan(*args)
            victim.write_bytes(b"longer changed contents")
            os.utime(victim, ns=(before.st_atime_ns, before.st_mtime_ns))
            return result
        with mock.patch.object(trim, "plan", side_effect=resize_after_plan):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root, limit_gb=0)
        report = caught.exception.report
        self.assertEqual("session_snapshot", report["failed_phase"])
        self.assertEqual([], report["removed"])
        self.assertTrue(old.exists() and latest.exists())
        self.assertEqual(before.st_mtime_ns, victim.stat().st_mtime_ns)
        changes = report["snapshot_mismatch"]["differences"]
        self.assertTrue(any(row["relative_path"] == "query-cache.bin" and row["field"] == "size" for row in changes))
        self.assertFalse(any(row["relative_path"] == "query-cache.bin" and row["field"] == "mtime_ns" for row in changes))

    def test_latest_per_bucket_and_oldest_first(self):
        a = self.session("alpha-abc", "s-a-b-c", 100)
        b = self.session("beta-def", "s-d-e-f", 200)
        latest_a = self.session("alpha-abc", "s-g-h-i", 300)
        latest_b = self.session("beta-def", "s-j-k-l", 400)
        report = trim.trim(self.root, limit_gb=27 / trim.GIB)
        self.assertEqual(report["removed"], [str(a)])
        self.assertTrue(report["met"])
        self.assertFalse(a.exists())
        self.assertTrue(all(p.exists() for p in (b, latest_a, latest_b)))
        trim.v.heavy_lane.assert_called_once()

    def test_multiple_old_sessions_same_bucket(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        middle = self.session("alpha-abc", "s-d-e-f", 200)
        latest = self.session("alpha-abc", "s-g-h-i", 300)
        report = trim.trim(self.root, limit_gb=0)
        self.assertEqual(report["removed"], [str(old), str(middle)])
        self.assertTrue(latest.exists())
        self.assertFalse(report["met"])

    def test_incomplete_bucket_is_protected(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        newest = self.session("alpha-abc", "s-d-e-f", 200)
        (newest / "dep-graph.bin").unlink()
        report = trim.trim(self.root, limit_gb=0)
        self.assertFalse(report["met"])
        self.assertTrue(old.exists() and newest.exists())
        self.assertEqual(report["removed"], [])

    def test_reparse_profile_is_refused(self):
        profile = self.root / "target" / "iterate"
        real = trim.clean._is_link
        with mock.patch.object(trim.clean, "_is_link", side_effect=lambda path: path == profile or real(path)):
            with self.assertRaises(ValueError):
                trim.trim(self.root, limit_gb=0)

    def test_working_and_unknown_bucket_remain_whole(self):
        old = self.session("active-abc", "s-a-b-c", 100)
        self.session("active-abc", "s-d-e-f", 200)
        (self.cache / "active-abc" / "s-g-h-working").mkdir()
        unknown = self.session("unknown-abc", "s-a-b-c", 100)
        self.session("unknown-abc", "s-d-e-f", 200)
        (unknown.parent / "unexpected").write_text("retain")
        report = trim.trim(self.root, limit_gb=0)
        self.assertTrue(old.exists() and unknown.exists())
        self.assertEqual(report["removed"], [])
        self.assertFalse(report["met"])

    def aged(self, bucket, name, days, size=3):
        return self.session(bucket, name, time.time_ns() - int(days * 86400 * 1_000_000_000), size)

    def test_stale_bucket_sessions_go_oldest_first_and_stop_at_the_limit(self):
        oldest = self.aged("alpha-abc", "s-a-b-c", 10)
        older = self.aged("beta-def", "s-d-e-f", 5)
        recent = self.aged("gamma-ghi", "s-g-h-i", 1)
        report = trim.trim(self.root, limit_gb=18 / trim.GIB, stale_days=3)
        self.assertEqual(report["removed"], [str(oldest)])
        self.assertTrue(report["met"])
        self.assertTrue(older.exists() and recent.exists())

    def test_stale_removal_never_touches_a_recent_bucket_even_when_the_limit_is_unreachable(self):
        oldest = self.aged("alpha-abc", "s-a-b-c", 10)
        older = self.aged("beta-def", "s-d-e-f", 5)
        recent = self.aged("gamma-ghi", "s-g-h-i", 1)
        report = trim.trim(self.root, limit_gb=0, stale_days=3)
        self.assertEqual(report["removed"], [str(oldest), str(older)])
        self.assertFalse(report["met"])
        self.assertTrue(recent.exists())

    def test_stale_days_zero_or_none_keeps_the_newest_session_of_every_bucket(self):
        only = self.aged("alpha-abc", "s-a-b-c", 30)
        for stale in (None, 0, 0.0):
            report = trim.trim(self.root, limit_gb=0, stale_days=stale)
            self.assertEqual(report["removed"], [])
        self.assertTrue(only.exists())

    def test_stale_removal_still_protects_a_working_bucket(self):
        stale = self.aged("alpha-abc", "s-a-b-c", 30)
        working = self.aged("beta-def", "s-d-e-f", 30)
        (self.cache / "beta-def" / "s-d-e-f-working").mkdir()
        report = trim.trim(self.root, limit_gb=0, stale_days=3)
        self.assertEqual(report["removed"], [str(stale)])
        self.assertTrue(working.exists())
        self.assertTrue(any("working session" in row for row in report["protected"]))

    def test_dry_run_reports_stale_removals_without_deleting(self):
        stale = self.aged("alpha-abc", "s-a-b-c", 30)
        report = trim.trim(self.root, limit_gb=0, dry_run=True, stale_days=3)
        self.assertEqual(report["removed"], [str(stale)])
        self.assertTrue(stale.exists())

    def test_a_bucket_emptied_by_stale_removal_is_not_reported_again(self):
        self.aged("alpha-abc", "s-a-b-c", 30)
        (self.cache / "alpha-abc" / "s-a-b.lock").write_bytes(b"")
        trim.trim(self.root, limit_gb=0, stale_days=3)
        report = trim.trim(self.root, limit_gb=0, stale_days=3)
        self.assertEqual(report["removed"], [])
        self.assertEqual(report["protected"], [])

    def test_invalid_stale_days_are_rejected(self):
        for bad in (-1, float("nan"), float("inf")):
            with self.assertRaises(ValueError):
                trim.trim(self.root, stale_days=bad)

    def test_command_line_defaults_to_three_stale_days(self):
        report = {"cache": "c", "bytes": 0, "remaining": 0, "removed": [], "protected": [], "met": True}
        with mock.patch.object(trim, "trim", return_value=report) as fake, contextlib.redirect_stdout(io.StringIO()):
            trim.main(["--dry-run"])
            trim.main(["--stale-days", "0"])
        self.assertEqual(fake.call_args_list[0].kwargs["stale_days"], 3.0)
        self.assertEqual(fake.call_args_list[1].kwargs["stale_days"], 0.0)

    def checked(self, bucket, name, stamp):
        return self.session(bucket, name, stamp, cache=self.check)

    def test_both_caches_are_trimmed_in_one_oldest_first_order(self):
        # The same bucket names exist in both caches and must stay independent.
        old = [self.session("alpha-abc", "s-a-b-c", 100), self.checked("alpha-abc", "s-a-b-c", 200),
               self.session("alpha-abc", "s-d-e-f", 300), self.checked("alpha-abc", "s-d-e-f", 400)]
        latest = [self.session("alpha-abc", "s-g-h-i", 500), self.checked("alpha-abc", "s-g-h-i", 600)]
        report = trim.trim(self.root, limit_gb=0)
        self.assertEqual([str(path) for path in old], report["removed"])
        self.assertFalse(any(path.exists() for path in old))
        self.assertTrue(all(path.exists() for path in latest))
        self.assertEqual((54, 18), (report["bytes"], report["remaining"]))
        self.assertEqual(str(self.cache), report["cache"])
        self.assertEqual(str(self.root / "target"), report["build_dir"])
        self.assertEqual([str(self.cache), str(self.check)], report["caches"])
        trim.v.heavy_lane.assert_called_once()

    def test_one_limit_is_shared_by_both_caches(self):
        main_old = self.session("alpha-abc", "s-a-b-c", 200)
        main_latest = self.session("alpha-abc", "s-d-e-f", 300)
        check_old = self.checked("beta-def", "s-a-b-c", 100)
        check_latest = self.checked("beta-def", "s-d-e-f", 400)
        # Each cache holds 18 bytes: under the limit alone, over it together.
        report = trim.trim(self.root, limit_gb=27 / trim.GIB)
        self.assertEqual([str(check_old)], report["removed"])
        self.assertEqual((36, 27, True), (report["bytes"], report["remaining"], report["met"]))
        self.assertTrue(all(path.exists() for path in (main_old, main_latest, check_latest)))

    def test_only_the_check_cache_exists(self):
        self.cache.rmdir()
        old = self.checked("alpha-abc", "s-a-b-c", 100)
        latest = self.checked("alpha-abc", "s-d-e-f", 200)
        report = trim.trim(self.root, limit_gb=0)
        self.assertEqual([str(old)], report["removed"])
        self.assertFalse(old.exists())
        self.assertTrue(latest.exists())
        self.assertEqual((18, 9), (report["bytes"], report["remaining"]))
        self.assertEqual(str(self.cache), report["cache"])
        self.assertEqual([str(self.check)], report["caches"])

    def test_neither_cache_existing_is_an_empty_met_report(self):
        self.cache.rmdir()
        report = trim.trim(self.root, limit_gb=0)
        self.assertEqual((0, 0, [], [], True),
                         tuple(report[key] for key in ("bytes", "remaining", "removed", "caches", "met")))
        self.assertEqual(str(self.cache), report["cache"])

    def test_owned_build_dir_cleans_its_check_cache_and_leaves_the_repo_target(self):
        repo = [self.session("alpha-abc", "s-a-b-c", 100), self.session("alpha-abc", "s-d-e-f", 200),
                self.checked("alpha-abc", "s-a-b-c", 100), self.checked("alpha-abc", "s-d-e-f", 200)]
        build_dir = trim.build_paths.claim_build_dir(self.root, self.root / "owned-cache")
        external = build_dir / "check-par" / "iterate" / "incremental"
        old = self.session("alpha-abc", "s-a-b-c", 100, cache=external)
        latest = self.session("alpha-abc", "s-d-e-f", 200, cache=external)
        report = trim.trim(self.root, limit_gb=0, build_dir=build_dir)
        self.assertEqual([str(old)], report["removed"])
        self.assertEqual([str(external)], report["caches"])
        self.assertEqual(Path(report["build_dir"]), build_dir)
        self.assertFalse(old.exists())
        self.assertTrue(latest.exists() and all(path.exists() for path in repo))
        # Ownership comes from the claimed parent; check-par alone is not a claimed directory.
        with self.assertRaises(ValueError):
            trim.trim(self.root, limit_gb=0, build_dir=build_dir / "check-par")

    def test_linked_check_cache_is_refused_with_nothing_deleted(self):
        sessions = [self.session("alpha-abc", "s-a-b-c", 100), self.session("alpha-abc", "s-d-e-f", 200),
                    self.checked("alpha-abc", "s-a-b-c", 100), self.checked("alpha-abc", "s-d-e-f", 200)]
        real = trim.clean._is_link
        for linked in (self.check.parent.parent, self.check.parent, self.check):
            for dry_run in (True, False):
                with self.subTest(linked=linked, dry_run=dry_run), \
                     mock.patch.object(trim.clean, "_is_link", side_effect=lambda path: path == linked or real(path)):
                    with self.assertRaisesRegex(ValueError, "symlink or junction"):
                        trim.trim(self.root, limit_gb=0, dry_run=dry_run)
        self.assertTrue(all(path.exists() for path in sessions))

    def test_check_cache_linked_after_planning_stops_before_any_delete(self):
        main_old = self.session("alpha-abc", "s-a-b-c", 100)
        self.session("alpha-abc", "s-d-e-f", 300)
        check_old = self.checked("alpha-abc", "s-a-b-c", 200)
        self.checked("alpha-abc", "s-d-e-f", 400)
        real_link, real_plan = trim.clean._is_link, trim.plan
        linked = []
        def link_after_both_plans(*args):
            result = real_plan(*args)
            if args[0] == self.check:
                linked.append(self.check.parent.parent)
            return result
        with mock.patch.object(trim.clean, "_is_link", side_effect=lambda path: path in linked or real_link(path)), \
             mock.patch.object(trim, "plan", side_effect=link_after_both_plans):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root, limit_gb=0)
        report = caught.exception.report
        self.assertEqual(("ownership", []), (report["failed_phase"], report["removed"]))
        self.assertTrue(main_old.exists() and check_old.exists())

    def test_unknown_size_in_either_cache_removes_nothing(self):
        sessions = [self.session("alpha-abc", "s-a-b-c", 100), self.session("alpha-abc", "s-d-e-f", 200),
                    self.checked("alpha-abc", "s-a-b-c", 100), self.checked("alpha-abc", "s-d-e-f", 200)]
        real = trim.snapshot
        for unreadable in (self.cache, self.check):
            def failing(path):
                if path == unreadable / "alpha-abc":
                    raise OSError("injected unreadable bucket")
                return real(path)
            with self.subTest(unreadable=unreadable), mock.patch.object(trim, "snapshot", side_effect=failing):
                report = trim.trim(self.root, limit_gb=0)
                self.assertEqual((None, None, [], False),
                                 tuple(report[key] for key in ("bytes", "remaining", "removed", "met")))
                self.assertTrue(any("injected unreadable bucket" in row for row in report["protected"]))
        self.assertTrue(all(path.exists() for path in sessions))

    def test_working_bucket_in_the_check_cache_stays(self):
        main_old = self.session("alpha-abc", "s-a-b-c", 100)
        self.session("alpha-abc", "s-d-e-f", 200)
        check_old = self.checked("alpha-abc", "s-a-b-c", 100)
        check_latest = self.checked("alpha-abc", "s-d-e-f", 200)
        (check_old.parent / "s-g-h-working").mkdir()
        report = trim.trim(self.root, limit_gb=0)
        self.assertEqual([str(main_old)], report["removed"])
        self.assertTrue(check_old.exists() and check_latest.exists())
        self.assertTrue(any(row == f"{check_old.parent}: working session" for row in report["protected"]))

    def test_command_line_header_names_every_trimmed_cache(self):
        report = {"cache": "main-cache", "caches": ["main-cache", "check-cache"], "bytes": 5,
                  "remaining": 5, "removed": [], "protected": [], "met": True}
        stdout = io.StringIO()
        with mock.patch.object(trim, "trim", return_value=report), contextlib.redirect_stdout(stdout):
            trim.main(["--dry-run"])
        self.assertIn("main-cache + check-cache: 5 bytes; limit 64 GiB", stdout.getvalue())

    def test_dry_run_and_unreachable_limit(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        report = trim.trim(self.root, limit_gb=0, dry_run=True)
        self.assertEqual(report["removed"], [str(old)])
        self.assertFalse(report["met"])
        self.assertTrue(old.exists() and latest.exists())
        trim.v.heavy_lane.assert_not_called()
        report = trim.trim(self.root, limit_gb=0)
        self.assertFalse(report["met"])
        self.assertFalse(old.exists())
        self.assertTrue(latest.exists())

    def test_invalid_limits_and_profiles(self):
        for value in (-1, float("nan"), float("inf"), float("-inf")):
            with self.subTest(value=value), self.assertRaises(ValueError):
                trim.trim(self.root, limit_gb=value, dry_run=True)
        for profile in ("../elsewhere", "a/b", "a\\b", ".", "CON"):
            with self.subTest(profile=profile), self.assertRaises(ValueError):
                trim.trim(self.root, profile=profile, dry_run=True)

    def test_nested_link_is_not_traversed_or_deleted(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        outside = self.root / "outside"
        outside.mkdir()
        (outside / "keep").write_text("safe")
        try:
            (old / "link").symlink_to(outside, target_is_directory=True)
        except OSError as error:
            self.skipTest(f"symlink unavailable: {error}")
        report = trim.trim(self.root, limit_gb=0)
        self.assertFalse(report["met"])
        self.assertTrue(old.exists() and latest.exists() and (outside / "keep").exists())

    def test_profile_link_outside_is_refused(self):
        outside = self.root / "outside"
        outside.mkdir()
        link = self.root / "target" / "linked"
        try:
            link.symlink_to(outside, target_is_directory=True)
        except OSError as error:
            self.skipTest(f"symlink unavailable: {error}")
        with self.assertRaises(ValueError):
            trim.trim(self.root, profile="linked", limit_gb=0)

    def test_changed_snapshot_fails_closed(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        self.session("alpha-abc", "s-d-e-f", 200)
        real = trim.snapshot
        calls = 0
        def changed(path):
            nonlocal calls
            calls += 1
            result = real(path)
            if path == old and calls > 3:
                return result + (("changed",),)
            return result
        with mock.patch.object(trim, "snapshot", side_effect=changed):
            with self.assertRaises(ValueError):
                trim.trim(self.root, limit_gb=0)
        self.assertTrue(old.exists())

    def test_explicit_owned_build_dir_keeps_default_and_working_cache(self):
        original_cache = self.cache
        default_old = self.session("alpha-abc", "s-a-b-c", 100)
        default_latest = self.session("alpha-abc", "s-d-e-f", 200)
        build_dir = trim.build_paths.claim_build_dir(self.root, self.root / "owned-cache")
        self.cache = build_dir / "iterate" / "incremental"
        self.cache.mkdir(parents=True)
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        active_old = self.session("active-abc", "s-a-b-c", 100)
        self.session("active-abc", "s-d-e-f", 200)
        (active_old.parent / "s-g-h-working").mkdir()
        report = trim.trim(self.root, limit_gb=0, build_dir=build_dir)
        self.assertEqual(report["removed"], [str(old)])
        self.assertEqual(Path(report["build_dir"]), build_dir)
        self.assertTrue(latest.exists() and active_old.exists())
        self.assertTrue(default_old.exists() and default_latest.exists())
        self.assertTrue(original_cache.exists())

    def test_default_trim_never_follows_ambient_build_dir(self):
        default_old = self.session("alpha-abc", "s-a-b-c", 100)
        self.session("alpha-abc", "s-d-e-f", 200)
        original_cache = self.cache
        build_dir = trim.build_paths.claim_build_dir(self.root, self.root / "owned-cache")
        self.cache = build_dir / "iterate" / "incremental"
        self.cache.mkdir(parents=True)
        other_old = self.session("alpha-abc", "s-a-b-c", 100)
        other_latest = self.session("alpha-abc", "s-d-e-f", 200)
        with mock.patch.dict(os.environ, {"CARGO_BUILD_BUILD_DIR": str(build_dir)}):
            report = trim.trim(self.root, limit_gb=0)
        self.assertEqual(Path(report["cache"]), original_cache)
        self.assertFalse(default_old.exists())
        self.assertTrue(other_old.exists() and other_latest.exists())

    def test_explicit_build_dir_rejects_unknown_or_foreign_owner(self):
        build_dir = self.root / "unknown-cache"
        build_dir.mkdir()
        for marker in (None, {"schema": 1, "workspace": str(self.root / "other"), "build_dir": str(build_dir)}):
            with self.subTest(marker=marker):
                if marker is not None:
                    (build_dir / ".aoww-cache-owner.json").write_text(json.dumps(marker), encoding="utf-8")
                with self.assertRaises(ValueError):
                    trim.trim(self.root, limit_gb=0, build_dir=build_dir)

    def test_explicit_build_dir_owner_change_before_delete_is_refused(self):
        build_dir = trim.build_paths.claim_build_dir(self.root, self.root / "owned-cache")
        self.cache = build_dir / "iterate" / "incremental"
        self.cache.mkdir(parents=True)
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        real_plan = trim.plan
        def change_owner(*args):
            result = real_plan(*args)
            marker = build_dir / ".aoww-cache-owner.json"
            owner = json.loads(marker.read_text(encoding="utf-8"))
            owner["workspace"] = str(self.root / "other")
            marker.write_text(json.dumps(owner), encoding="utf-8")
            return result
        with mock.patch.object(trim, "plan", side_effect=change_owner):
            with self.assertRaises(ValueError):
                trim.trim(self.root, limit_gb=0, build_dir=build_dir)
        self.assertTrue(old.exists() and latest.exists())

    def test_late_owner_change_after_attributes_is_refused(self):
        build_dir = trim.build_paths.claim_build_dir(self.root, self.root / "owned-cache")
        self.cache = build_dir / "iterate" / "incremental"
        self.cache.mkdir(parents=True)
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        clear = trim.clean._clear_read_only
        def change_owner(path):
            clear(path)
            marker = build_dir / ".aoww-cache-owner.json"
            owner = json.loads(marker.read_text(encoding="utf-8"))
            owner["workspace"] = str(self.root / "other")
            marker.write_text(json.dumps(owner), encoding="utf-8")
        with mock.patch.object(trim.clean, "_clear_read_only", side_effect=change_owner):
            with self.assertRaises(ValueError):
                trim.trim(self.root, limit_gb=0, build_dir=build_dir)
        self.assertTrue(old.exists() and latest.exists())

    def test_late_working_session_after_attributes_protects_bucket(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        latest = self.session("alpha-abc", "s-d-e-f", 200)
        clear = trim.clean._clear_read_only
        working = old.parent / "s-g-h-working"
        def begin_work(path):
            clear(path)
            working.mkdir()
        with mock.patch.object(trim.clean, "_clear_read_only", side_effect=begin_work):
            with self.assertRaises(ValueError):
                trim.trim(self.root, limit_gb=0)
        self.assertTrue(old.exists() and latest.exists() and working.exists())


    def test_partial_report_keeps_first_removal_when_next_session_metadata_changes(self):
        first = self.session("alpha-abc", "s-a-b-c", 100)
        second = self.session("beta-def", "s-d-e-f", 200)
        self.session("alpha-abc", "s-g-h-i", 300)
        self.session("beta-def", "s-j-k-l", 400)
        remove = trim.shutil.rmtree
        def external_change(path):
            remove(path)
            if path == first:
                victim = second/"query-cache.bin"
                before = victim.stat()
                os.utime(victim, ns=(before.st_atime_ns,before.st_mtime_ns+2_000_000_000))
        with mock.patch.object(trim.shutil,"rmtree",side_effect=external_change):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root,limit_gb=0)
        report = caught.exception.report
        self.assertEqual([str(first)],report["removed"])
        self.assertFalse(first.exists())
        self.assertTrue(second.exists())
        self.assertEqual(("session_snapshot",str(second)),(report["failed_phase"],report["failed_path"]))
        self.assertIsNone(report["remaining"])
        self.assertFalse(report["remaining_verified"])
        self.assertEqual(27,report["planned_remaining_after_completed_removals"])
        self.assertTrue(any(row["relative_path"]=="query-cache.bin" and row["field"]=="mtime_ns"
            for row in report["snapshot_mismatch"]["differences"]))

    def test_post_remove_guard_retains_completed_removal_in_partial_report(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        newest = self.session("alpha-abc", "s-d-e-f", 200)
        remove = trim.shutil.rmtree
        def change_neighbor(path):
            remove(path)
            (newest/"work-products.bin").write_bytes(b'changed neighbor')
        with mock.patch.object(trim.shutil,"rmtree",side_effect=change_neighbor):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root,limit_gb=0)
        report = caught.exception.report
        self.assertEqual([str(old)],report["removed"])
        self.assertFalse(old.exists())
        self.assertTrue(newest.exists())
        self.assertEqual("post_remove_snapshot",report["failed_phase"])
        self.assertEqual(str(old.parent),report["failed_path"])
        self.assertIsNone(report["remaining"])
        self.assertFalse(report["met"])
        self.assertTrue(any(row["relative_path"]==newest.name+"/work-products.bin" and row["field"]=="size"
            for row in report["snapshot_mismatch"]["differences"]))

    def test_interrupted_rmtree_does_not_count_a_partially_deleted_session(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        newest = self.session("alpha-abc", "s-d-e-f", 200)
        def partial(path):
            (path/"query-cache.bin").unlink()
            raise OSError('injected partial removal')
        with mock.patch.object(trim.shutil,"rmtree",side_effect=partial):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root,limit_gb=0)
        report = caught.exception.report
        self.assertEqual(("rmtree",str(old)),(report["failed_phase"],report["failed_path"]))
        self.assertEqual([],report["removed"])
        self.assertTrue(old.exists() and newest.exists())
        self.assertFalse((old/"query-cache.bin").exists())
        self.assertIsNone(report["remaining"])
        self.assertEqual(18,report["planned_remaining_after_completed_removals"])
        self.assertIn('injected partial removal',report["error"])

    def test_snapshot_diagnostics_are_bounded_but_count_all_field_changes(self):
        old = self.session("alpha-abc", "s-a-b-c", 100)
        self.session("alpha-abc", "s-d-e-f", 200)
        for n in range(20):(old/f"extra-{n:02}.o").write_bytes(b'x')
        plan = trim.plan
        def external_change(*args):
            result = plan(*args)
            for n in range(20):(old/f"extra-{n:02}.o").write_bytes(b'changed content')
            return result
        with mock.patch.object(trim,"plan",side_effect=external_change):
            with self.assertRaises(trim.TrimError) as caught:
                trim.trim(self.root,limit_gb=0)
        delta = caught.exception.report["snapshot_mismatch"]
        self.assertGreaterEqual(delta["total_differences"],20)
        self.assertEqual(8,len(delta["differences"]))
        self.assertTrue(delta["truncated"])
        self.assertEqual([],caught.exception.report["removed"])
        self.assertTrue(old.exists())

    def test_cli_failure_emits_readable_json_and_original_human_error(self):
        self.session("alpha-abc", "s-a-b-c", 100)
        self.session("alpha-abc", "s-d-e-f", 200)
        stdout,stderr = io.StringIO(),io.StringIO()
        def invoke(*args,**kwargs):
            return trim._trim(self.root,"iterate",0,False)
        with mock.patch.object(trim,"trim",side_effect=invoke), \
             mock.patch.object(trim.shutil,"rmtree",side_effect=OSError('injected remove failure')), \
             contextlib.redirect_stdout(stdout),contextlib.redirect_stderr(stderr):
            code = trim.main(["--limit-gb","0"])
        self.assertEqual(1,code)
        report = json.loads(stdout.getvalue())
        self.assertEqual(("FAIL","rmtree",[]),(report["state"],report["failed_phase"],report["removed"]))
        self.assertIsNone(report["remaining"])
        self.assertIn('trim_incremental: injected remove failure',stderr.getvalue())



    def test_default_trim_warns_when_the_configured_cache_is_elsewhere(self):
        result = {"cache": "c", "bytes": 0, "removed": [], "protected": [], "met": True, "remaining": 0}
        for configured, argv, warned in (("D:/outside", [], True), (None, [], False),
                                         ("D:/outside", ["--build-dir", "D:/outside"], False)):
            with self.subTest(configured=configured, argv=argv):
                stdout, stderr = io.StringIO(), io.StringIO()
                with mock.patch.object(trim, "trim", return_value=result), \
                     mock.patch.object(trim.build_paths, "local_build_dir", return_value=configured), \
                     mock.patch.dict(os.environ), \
                     contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
                    os.environ.pop("CARGO_BUILD_BUILD_DIR", None)
                    self.assertEqual(0, trim.main(argv))
                self.assertEqual(warned, '--build-dir "D:/outside"' in stderr.getvalue())

    def test_cli_failure_without_partial_plan_reports_unknown_accounting(self):
        stdout,stderr = io.StringIO(),io.StringIO()
        with mock.patch.object(trim,"trim",side_effect=ValueError('no usable plan')), \
             contextlib.redirect_stdout(stdout),contextlib.redirect_stderr(stderr):
            code = trim.main(["--limit-gb","0"])
        self.assertEqual(1,code)
        report = json.loads(stdout.getvalue())
        self.assertEqual("FAIL",report["state"])
        self.assertEqual("unreported",report["failed_phase"])
        self.assertIsNone(report["removed"])
        self.assertIsNone(report["remaining"])
        self.assertIn('trim_incremental: no usable plan',stderr.getvalue())



if __name__ == "__main__":
    unittest.main()
