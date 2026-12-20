"""Scratch cleanup tests: no Cargo build, no game install, no real scratch removed.

The synthetic world lives under `target/validation/clean-tests/`, not under the
system temporary directory: this tool is about a `target/` layout, and the run
only ever removes its own synthetic tree.
"""
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import unittest
import uuid
from unittest.mock import patch

import clean
import validation as v

TEST_ROOT = Path(__file__).resolve().parents[1] / 'target' / 'validation' / 'clean-tests'


def dated(path, days):
    """Give a file or directory an mtime `days` in the past."""
    stamp = time.time() - days * 86400
    os.utime(path, (stamp, stamp))
    return path


class ScratchTree(unittest.TestCase):
    def setUp(self):
        self.root = TEST_ROOT / f'{self._testMethodName}-{os.getpid()}-{uuid.uuid4().hex[:8]}'
        self.addCleanup(shutil.rmtree, self.root, ignore_errors=True)
        self.target = self.root / 'target'
        self.validation = self.target / 'validation'
        # Old scratch with content: eligible for removal.
        self.old = self.validation / 'old-batch' / 'tmp'
        self.old.mkdir(parents=True)
        (self.old / 'payload.bin').write_bytes(b'x' * 4096)
        dated(self.old / 'payload.bin', 30)
        dated(self.old, 30)
        # Fresh scratch with content: still in use.
        self.fresh = self.validation / 'live-batch' / 'tmp'
        self.fresh.mkdir(parents=True)
        (self.fresh / 'payload.bin').write_bytes(b'y' * 2048)
        # Empty scratch of any age: nothing to lose.
        self.empty = self.validation / 'empty-batch' / 'tmp'
        self.empty.mkdir(parents=True)
        dated(self.empty, 90)
        # Evidence and unrelated directories next to the scratch.
        (self.validation / 'old-batch' / 'receipt.json').write_text('{}', encoding='utf-8')
        self.other = self.validation / 'old-batch' / 'logs'
        self.other.mkdir()
        (self.other / 'run.log').write_text('log', encoding='utf-8')

    def paths(self, report):
        return {row['path']: row for row in report['candidates']}


class ReportingAndRemoval(ScratchTree):
    def test_report_lists_categories_without_deleting(self):
        report = clean.sweep(self.root)
        self.assertEqual(report['state'], 'REPORT')
        rows = self.paths(report)
        self.assertEqual(rows['target/validation/old-batch/tmp']['category'], 'batch-tmp')
        self.assertEqual(rows['target/validation/old-batch/tmp']['bytes'], 4096)
        self.assertEqual(rows['target/validation/old-batch/tmp']['files'], 1)
        self.assertGreater(rows['target/validation/old-batch/tmp']['age_days'], 29)
        self.assertEqual(report['candidate_bytes'], 6144)
        self.assertTrue(self.old.is_dir() and self.fresh.is_dir())
        self.assertEqual(report['removed'], [])

    def test_evidence_and_unnamed_directories_are_not_candidates(self):
        report = clean.sweep(self.root, apply=True)
        rows = self.paths(report)
        self.assertNotIn('target/validation/old-batch/receipt.json', rows)
        self.assertNotIn('target/validation/old-batch/logs', rows)
        self.assertTrue((self.validation / 'old-batch' / 'receipt.json').is_file())
        self.assertEqual((self.other / 'run.log').read_text(encoding='utf-8'), 'log')

    def test_apply_removes_old_and_empty_only(self):
        report = clean.sweep(self.root, apply=True, days=7)
        self.assertEqual(report['state'], 'APPLIED')
        self.assertFalse(self.old.exists())
        self.assertTrue(self.fresh.is_dir())
        self.assertFalse(self.empty.exists())
        self.assertEqual(report['removed_bytes'], 4096)
        self.assertEqual(report['errors'], [])
        self.assertEqual(sorted(row['path'] for row in report['removed']),
                         ['target/validation/empty-batch/tmp', 'target/validation/old-batch/tmp'])

    def test_fresh_zero_byte_files_are_protected_like_other_content(self):
        marker = self.validation / 'new-marker-batch' / 'tmp'
        marker.mkdir(parents=True)
        (marker / 'owner.marker').write_bytes(b'')
        clean.sweep(self.root, apply=True, days=7)
        self.assertTrue(marker.is_dir())
        self.assertFalse(self.empty.exists())

    def test_days_zero_removes_fresh_scratch_too(self):
        report = clean.sweep(self.root, apply=True, days=0)
        self.assertFalse(self.fresh.exists())
        self.assertEqual(report['removed_bytes'], 6144)

    def test_expensive_candidates_need_the_explicit_flag(self):
        limit = 3072 / clean.GIB
        report = clean.sweep(self.root, protect_over_gib=limit, apply=True)
        rows = self.paths(report)
        self.assertTrue(rows['target/validation/old-batch/tmp']['expensive'])
        self.assertIn('GiB', rows['target/validation/old-batch/tmp']['reason'])
        self.assertTrue(self.old.is_dir())
        # An empty directory holds nothing, so it stays eligible either way.
        self.assertFalse(self.empty.exists())
        self.assertEqual(report['removed_bytes'], 0)
        allowed = clean.sweep(self.root, protect_over_gib=limit, apply=True, include_expensive=True)
        self.assertFalse(self.old.exists())
        self.assertEqual(allowed['removed_bytes'], 4096)

    def test_empty_incremental_cache_directories_are_found_at_every_layout(self):
        for relative in ('iterate/incremental', 'validation/core-target/incremental',
                         'validation/a/b/incremental'):
            (self.target / relative).mkdir(parents=True, exist_ok=True)
        report = clean.sweep(self.root, apply=True)
        rows = self.paths(report)
        for relative in ('target/iterate/incremental', 'target/validation/core-target/incremental',
                         'target/validation/a/b/incremental'):
            self.assertEqual(rows[relative]['category'], 'incremental')
            self.assertFalse((self.root / relative).exists())

    def test_category_filter_restricts_the_report(self):
        (self.target / 'iterate' / 'incremental').mkdir(parents=True, exist_ok=True)
        report = clean.sweep(self.root, categories=['incremental'], apply=True)
        rows = self.paths(report)
        self.assertEqual(list(rows), ['target/iterate/incremental'])
        self.assertTrue(self.old.is_dir())

    def test_symlinked_scratch_is_refused(self):
        outside = self.root / 'outside'
        outside.mkdir()
        (outside / 'keep.bin').write_bytes(b'z' * 16)
        link = self.validation / 'linked-batch' / 'tmp'
        link.parent.mkdir()
        try:
            link.symlink_to(outside, target_is_directory=True)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f'cannot create a directory symlink here: {type(error).__name__}')
        self.addCleanup(link.unlink, True)
        report = clean.sweep(self.root, apply=True)
        self.assertEqual([row['reason'] for row in report['refused']], ['symlink or junction'])
        self.assertNotIn('target/validation/linked-batch/tmp', self.paths(report))
        self.assertTrue((outside / 'keep.bin').is_file())
        self.assertEqual(report['removed_bytes'], 4096)

    @unittest.skipUnless(os.name == 'nt', 'junctions are a Windows construct')
    def test_junction_scratch_is_refused(self):
        outside = self.root / 'outside-junction'
        outside.mkdir()
        (outside / 'keep.bin').write_bytes(b'z' * 16)
        link = self.validation / 'junction-batch' / 'tmp'
        link.parent.mkdir()
        if subprocess.run(['cmd', '/c', 'mklink', '/J', str(link), str(outside)],
                          capture_output=True).returncode:
            self.skipTest('cannot create a junction here')
        # rmdir drops the junction itself; rmtree would recurse into its target.
        self.addCleanup(lambda: os.rmdir(link) if os.path.lexists(link) else None)
        report = clean.sweep(self.root, apply=True)
        self.assertEqual([row['reason'] for row in report['refused']], ['symlink or junction'])
        self.assertNotIn('target/validation/junction-batch/tmp', self.paths(report))
        self.assertTrue((outside / 'keep.bin').is_file())

    @unittest.skipUnless(os.name == 'nt', 'junctions are a Windows construct')
    def test_apply_refuses_a_tree_containing_a_junction(self):
        nested = self.validation / 'linked-inside' / 'tmp' / 'inner'
        nested.mkdir(parents=True)
        (nested / 'payload.bin').write_bytes(b'q' * 1024)
        for path in (nested / 'payload.bin', nested, nested.parent, nested.parent.parent):
            dated(path, 30)
        outside = self.root / 'outside-nested'
        outside.mkdir()
        (outside / 'keep.bin').write_bytes(b'k' * 8)
        junction = nested / 'link'
        if subprocess.run(['cmd', '/c', 'mklink', '/J', str(junction), str(outside)],
                          capture_output=True).returncode:
            self.skipTest('cannot create a junction here')
        self.addCleanup(lambda: os.rmdir(junction) if os.path.lexists(junction) else None)
        report = clean.sweep(self.root, apply=True)
        rows = self.paths(report)
        # The link is skipped when measuring, and the whole tree is left alone.
        self.assertEqual(rows['target/validation/linked-inside/tmp']['bytes'], 1024)
        self.assertTrue((self.validation / 'linked-inside' / 'tmp').is_dir())
        self.assertTrue((outside / 'keep.bin').is_file())
        self.assertEqual([error['path'] for error in report['errors']],
                         ['target/validation/linked-inside/tmp'])
        self.assertIn('symlink or junction', report['errors'][0]['reason'])
        # The unrelated eligible tree is still cleared.
        self.assertFalse(self.old.exists())
        self.assertEqual(report['removed_bytes'], 4096)

    def test_refusal_helpers_guard_the_target_root(self):
        self.assertIsNone(clean._refusal(self.old, self.target))
        self.assertEqual(clean._refusal(self.other, self.target), 'not a scratch directory name')
        self.assertIsNotNone(clean._refusal(self.target, self.target))
        self.assertEqual(clean._refusal(self.root, self.target), 'resolves outside target')
        self.assertEqual(clean._refusal(self.target / 'tmp', self.target), 'too close to the target root')


class EvidenceFixture(ScratchTree):
    def evidence_file(self, name='child.stdout.log', content=b'child diagnostic'):
        path = self.old / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        dated(path, 30)
        return path

    def decision(self, source, action='retain', archive=None):
        entry = {'source': source.relative_to(self.root).as_posix(), 'action': action,
                 'bytes': source.stat().st_size, 'sha256': hashlib.sha256(source.read_bytes()).hexdigest()}
        if archive is not None:
            entry['archive'] = archive.relative_to(self.root).as_posix()
        return entry

    def manifest(self, entries, path=None):
        path = path or self.validation / 'old-batch' / 'cleanup-evidence.json'
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps({'schema': 1, 'files': entries}), encoding='utf-8')
        return path

    def archive(self, source, name='child.stdout.log'):
        path = self.validation / 'old-batch' / 'preserved' / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(source.read_bytes())
        return path


class EvidenceProtection(EvidenceFixture):
    def test_default_protects_diagnostics_images_saves_binaries_and_failed_text_inputs(self):
        names = ('child.stdout.log', 'nested/result.json', 'memory.jsonl', 'screen.PNG',
                 'checkpoint.aoww', 'campaign.sav', 'fault.dmp', 'test.exe', 'failed-input.txt')
        for name in names:
            self.evidence_file(name)
        with patch.object(clean.shutil, 'copy2') as copy:
            report = clean.sweep(self.root, apply=True, days=0, include_expensive=True)
        row = self.paths(report)['target/validation/old-batch/tmp']
        self.assertFalse(row['eligible'])
        self.assertIn('unaccounted evidence', row['reason'])
        self.assertEqual(len(row['evidence']), len(names))
        self.assertTrue(self.old.is_dir())
        self.assertTrue(all((self.old / name).exists() for name in names))
        copy.assert_not_called()

    def test_verified_archive_permits_removal_and_is_preserved_outside_scratch(self):
        source = self.evidence_file()
        archive = self.archive(source)
        manifest = self.manifest([self.decision(source, archive=archive)])
        report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertFalse(self.old.exists())
        self.assertEqual(archive.read_bytes(), b'child diagnostic')
        self.assertTrue(manifest.exists())
        row = self.paths(report)['target/validation/old-batch/tmp']
        self.assertEqual(row['evidence_decisions'][0]['archive'], archive.relative_to(self.root).as_posix())
        self.assertEqual(report['evidence_manifest']['sha256'], hashlib.sha256(manifest.read_bytes()).hexdigest())
        self.assertEqual(report['errors'], [])

    def test_disposable_fixture_requires_its_own_explicit_size_hash_decision(self):
        log = self.evidence_file()
        fixture = self.evidence_file('fixture/data.json', b'fixture' * 16384)
        archive = self.archive(log)
        manifest = self.manifest([self.decision(log, archive=archive)])
        report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertTrue(self.old.exists(), 'a retained log does not authorize removal of an unreviewed JSON fixture')
        self.assertFalse(self.paths(report)['target/validation/old-batch/tmp']['eligible'])
        manifest = self.manifest([self.decision(log, archive=archive), self.decision(fixture, action='discard')])
        with patch.object(clean.shutil, 'copy2') as copy:
            report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertFalse(self.old.exists())
        self.assertEqual(archive.read_bytes(), b'child diagnostic')
        self.assertEqual([p.name for p in archive.parent.iterdir()], [archive.name], 'no bulk fixture archive is generated')
        decisions = self.paths(report)['target/validation/old-batch/tmp']['evidence_decisions']
        discarded = next(row for row in decisions if row['action'] == 'discard')
        self.assertIn('caller explicitly approved', discarded['reason'])
        copy.assert_not_called()

    def test_bad_hash_missing_size_or_unverified_archive_never_authorizes_deletion(self):
        source = self.evidence_file()
        archive = self.archive(source)
        good = self.decision(source, archive=archive)
        variants = [dict(good, sha256='0' * 64), dict(good, bytes=999),
                    dict(good, archive='target/validation/old-batch/missing.log'),
                    {key: value for key, value in good.items() if key != 'bytes'},
                    {'source': good['source'], 'action': 'discard'}]
        for entry in variants:
            with self.subTest(entry=entry), self.assertRaises(ValueError):
                clean.sweep(self.root, apply=True, days=0, evidence_manifest=self.manifest([entry]))
            self.assertTrue(source.exists())

    def test_manifest_and_archives_cannot_be_inside_any_candidate_or_other_scratch_path(self):
        source = self.evidence_file()
        other = self.fresh / 'archive.log'
        other.write_bytes(source.read_bytes())
        nested = self.target / 'kept' / 'deeper' / 'tmp' / 'archive.log'
        nested.parent.mkdir(parents=True)
        nested.write_bytes(source.read_bytes())
        for archive in (source, other, nested):
            with self.subTest(archive=archive), self.assertRaisesRegex(ValueError, 'outside all candidate'):
                clean.sweep(self.root, apply=True, days=0,
                            evidence_manifest=self.manifest([self.decision(source, archive=archive)]))
            self.assertTrue(source.exists())
            self.assertTrue(other.exists())
        archive = self.archive(source)
        inside = self.manifest([self.decision(source, archive=archive)], path=self.old / 'manifest.json')
        with self.assertRaisesRegex(ValueError, 'outside all candidate'):
            clean.sweep(self.root, apply=True, days=0, evidence_manifest=inside)
        self.assertTrue(inside.exists())

    def test_multiple_candidates_can_use_one_manifest_without_rechecking_deleted_sources(self):
        first = self.evidence_file()
        second = self.fresh / 'another.log'
        second.write_bytes(b'other diagnostic')
        archive_first = self.archive(first)
        archive_second = self.archive(second, 'another.log')
        manifest = self.manifest([self.decision(first, archive=archive_first), self.decision(second, archive=archive_second)])
        report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertFalse(self.old.exists())
        self.assertFalse(self.fresh.exists())
        self.assertTrue(archive_first.exists() and archive_second.exists())
        self.assertEqual(report['errors'], [])

    def test_new_evidence_after_planning_refuses_the_changed_candidate(self):
        original = clean.candidates

        def mutate(*args, **kwargs):
            result = original(*args, **kwargs)
            (self.old / 'new-child.log').write_text('late diagnostic')
            return result

        with patch.object(clean, 'candidates', side_effect=mutate):
            report = clean.sweep(self.root, apply=True, days=0)
        self.assertTrue((self.old / 'new-child.log').exists())
        self.assertTrue((self.old / 'payload.bin').exists())
        error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('changed after planning', error['reason'])

    def test_changed_archive_after_planning_refuses_removal(self):
        source = self.evidence_file()
        archive = self.archive(source)
        manifest = self.manifest([self.decision(source, archive=archive)])
        original = clean._refusal
        count = 0

        def mutate(path, target):
            nonlocal count
            if Path(path) == self.old:
                count += 1
                if count == 2:
                    archive.write_bytes(b'changed archive')
            return original(path, target)

        with patch.object(clean, '_refusal', side_effect=mutate):
            report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertTrue(source.exists())
        error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('hash changed or disagrees', error['reason'])

    def test_new_evidence_during_readonly_preparation_is_not_deleted(self):
        original = clean._clear_read_only

        def mutate(path):
            original(path)
            if Path(path) == self.old:
                (self.old / 'late-during-preparation.log').write_text('must survive')

        with patch.object(clean, '_clear_read_only', side_effect=mutate):
            report = clean.sweep(self.root, apply=True, days=0)
        self.assertEqual((self.old / 'late-during-preparation.log').read_text(), 'must survive')
        error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('changed during deletion preparation', error['reason'])

    def test_late_log_added_after_final_hash_pass_is_not_deleted(self):
        original = clean._revalidate_evidence
        calls = 0

        def mutate(*args, **kwargs):
            nonlocal calls
            result = original(*args, **kwargs)
            calls += 1
            if calls == 2:
                (self.old / 'late-final-hash.log').write_text('late evidence')
            return result

        with patch.object(clean, '_revalidate_evidence', side_effect=mutate):
            report = clean.sweep(self.root, apply=True, days=0)
        self.assertEqual((self.old / 'late-final-hash.log').read_text(), 'late evidence')
        error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('changed during final evidence verification', error['reason'])

    def test_final_hash_parent_link_detection_needs_no_os_link_privilege(self):
        original_link = clean._is_link
        original_revalidate = clean._revalidate_evidence
        checks = 0
        redirected = False

        def detected_link(path):
            return (redirected and Path(path) == self.old.parent) or original_link(path)

        def final_hash(*args, **kwargs):
            nonlocal checks, redirected
            original_revalidate(*args, **kwargs)
            checks += 1
            if checks == 2:
                redirected = True

        with patch.object(clean, "_is_link", side_effect=detected_link), patch.object(
            clean, "_revalidate_evidence", side_effect=final_hash
        ):
            report = clean.sweep(self.root, apply=True, days=0, categories=["batch-tmp"])
        self.assertEqual((self.old / "payload.bin").read_bytes(), b"x" * 4096)
        self.assertTrue(any(row["path"] == "target/validation/old-batch/tmp"
                            and "symlink or junction" in row["reason"] for row in report["errors"]))

    def test_parent_redirection_after_final_hash_cannot_delete_the_external_tree(self):
        def make_link(link, destination):
            if os.name == 'nt':
                result = subprocess.run(['cmd', '/c', 'mklink', '/J', str(link), str(destination)], capture_output=True)
                if result.returncode:
                    raise OSError('directory junction creation unavailable')
            else:
                link.symlink_to(destination, target_is_directory=True)

        def remove_link(link):
            if clean._is_link(link):
                os.rmdir(link) if os.name == 'nt' and not link.is_symlink() else link.unlink()

        probe_target = self.root / 'probe-destination'
        probe_target.mkdir()
        probe = self.root / 'probe-link'
        try:
            make_link(probe, probe_target)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f'cannot create a directory link here: {type(error).__name__}')
        finally:
            remove_link(probe)
        parent = self.old.parent
        moved = self.root / 'outside-target-batch'
        self.addCleanup(remove_link, parent)
        original = clean._revalidate_evidence
        calls = 0

        def redirect(*args, **kwargs):
            nonlocal calls
            result = original(*args, **kwargs)
            calls += 1
            if calls == 2:
                parent.rename(moved)
                make_link(parent, moved)
            return result

        with patch.object(clean, '_revalidate_evidence', side_effect=redirect):
            report = clean.sweep(self.root, apply=True, days=0)
        self.assertEqual((moved / 'tmp' / 'payload.bin').read_bytes(), b'x' * 4096)
        found = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('symlink or junction', found['reason'])

    def test_same_size_mtime_source_or_archive_replacement_after_final_hash_is_observed(self):
        source = self.evidence_file()
        archive = self.archive(source)
        manifest = self.manifest([self.decision(source, archive=archive)])
        for changed in (source, archive):
            with self.subTest(changed=changed):
                # Reset content/approval for this independently reviewed plan.
                source.write_bytes(b'child diagnostic')
                archive.write_bytes(source.read_bytes())
                manifest = self.manifest([self.decision(source, archive=archive)])
                original = clean._revalidate_evidence
                calls = 0

                def mutate(*args, **kwargs):
                    nonlocal calls
                    result = original(*args, **kwargs)
                    calls += 1
                    if calls == 2:
                        before = changed.stat()
                        replacement = changed.with_name(changed.name + '.replacement')
                        replacement.write_bytes(b'X' * before.st_size)
                        os.utime(replacement, ns=(before.st_atime_ns, before.st_mtime_ns))
                        os.replace(replacement, changed)
                    return result

                with patch.object(clean, '_revalidate_evidence', side_effect=mutate):
                    report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
                self.assertTrue(source.exists())
                error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
                self.assertIn('final', error['reason'])

    def test_boolean_manifest_schema_is_not_version_one(self):
        source = self.evidence_file()
        manifest = self.manifest([])
        manifest.write_text(json.dumps({'schema': True, 'files': []}))
        with self.assertRaisesRegex(ValueError, 'schema=1'):
            clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertTrue(source.exists())

    def test_readonly_disposable_files_still_remove_after_content_recheck(self):
        (self.old / 'payload.bin').chmod(0o444)
        report = clean.sweep(self.root, apply=True, days=0)
        self.assertFalse(self.old.exists())
        self.assertEqual(report['errors'], [])

    def test_approved_evidence_content_cannot_change_behind_preserved_size_and_mtime(self):
        source = self.evidence_file(content=b'first input')
        archive = self.archive(source)
        manifest = self.manifest([self.decision(source, archive=archive)])
        original = clean._clear_read_only

        def mutate(path):
            original(path)
            if Path(path) == self.old:
                info = source.stat()
                source.write_bytes(b'other input')
                os.utime(source, ns=(info.st_atime_ns, info.st_mtime_ns))

        with patch.object(clean, '_clear_read_only', side_effect=mutate):
            report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertEqual(source.read_bytes(), b'other input')
        error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('hash changed or disagrees', error['reason'])

    def test_changed_manifest_after_planning_is_not_accepted(self):
        source = self.evidence_file()
        archive = self.archive(source)
        manifest = self.manifest([self.decision(source, archive=archive)])
        original = clean._clear_read_only

        def mutate(path):
            original(path)
            if Path(path) == self.old:
                manifest.write_text(json.dumps({'schema': 1, 'files': []}))

        with patch.object(clean, '_clear_read_only', side_effect=mutate):
            report = clean.sweep(self.root, apply=True, days=0, evidence_manifest=manifest)
        self.assertTrue(source.exists())
        error = next(row for row in report['errors'] if row['path'] == 'target/validation/old-batch/tmp')
        self.assertIn('manifest changed after planning', error['reason'])

    def test_parent_link_and_manifest_path_traversal_are_refused(self):
        source = self.evidence_file()
        archive = self.archive(source)
        bad = self.decision(source, archive=archive)
        bad['source'] = '../outside.log'
        with self.assertRaisesRegex(ValueError, 'unsafe manifest path'):
            clean.sweep(self.root, apply=True, days=0, evidence_manifest=self.manifest([bad]))
        link = self.validation / 'linked-archive'
        try:
            link.symlink_to(archive.parent, target_is_directory=True)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f'cannot create a directory symlink here: {type(error).__name__}')
        self.addCleanup(link.unlink, True)
        entry = self.decision(source, archive=link / archive.name)
        with self.assertRaisesRegex(ValueError, 'symlink or junction'):
            clean.sweep(self.root, apply=True, days=0, evidence_manifest=self.manifest([entry]))
        self.assertTrue(source.exists())

    def test_linked_candidate_parent_cannot_redirect_cleanup(self):
        outside = self.root / 'outside-parent'
        (outside / 'tmp').mkdir(parents=True)
        keep = outside / 'tmp' / 'payload.bin'
        keep.write_bytes(b'not owned scratch')
        link = self.validation / 'linked-parent'
        try:
            link.symlink_to(outside, target_is_directory=True)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f'cannot create a directory symlink here: {type(error).__name__}')
        self.addCleanup(link.unlink, True)
        report = clean.sweep(self.root, apply=True, days=0)
        self.assertEqual(keep.read_bytes(), b'not owned scratch')
        self.assertTrue(any(row['path'] == str(link / 'tmp') and 'symlink or junction' in row['reason']
                            for row in report['refused']))


class ExplicitScratchPaths(EvidenceFixture):
    def nested(self):
        path = self.validation / 'batch' / 'measurement-after' / 'candidate' / 'tmp'
        path.mkdir(parents=True, exist_ok=True)
        (path / 'child.log').write_bytes(b'nested diagnostic')
        return path

    def test_explicit_nested_tmp_uses_the_same_evidence_and_manifest_guards(self):
        path = self.nested()
        relative = path.relative_to(self.root).as_posix()
        self.assertNotIn(relative, self.paths(clean.sweep(self.root, days=0)))
        report = clean.sweep(self.root, apply=True, days=0, scratch_dirs=[relative])
        self.assertTrue(path.exists())
        self.assertFalse(self.paths(report)[relative]['eligible'])
        source = path / 'child.log'
        archive = self.archive(source)
        manifest = self.manifest([self.decision(source, archive=archive)])
        report = clean.sweep(self.root, apply=True, days=0, scratch_dirs=[path], evidence_manifest=manifest)
        self.assertFalse(path.exists())
        self.assertEqual(archive.read_bytes(), b'nested diagnostic')
        self.assertEqual(report['errors'], [])

    def test_explicit_and_default_duplicates_are_measured_and_removed_once(self):
        report = clean.sweep(self.root, apply=True, days=0,
                             scratch_dirs=[self.old, self.old.relative_to(self.root), self.old])
        self.assertEqual(sum(row['path'] == 'target/validation/old-batch/tmp' for row in report['removed']), 1)

    def test_explicit_outside_wrong_name_missing_and_overlapping_paths_are_refused(self):
        outside = self.root / 'outside' / 'tmp'
        outside.mkdir(parents=True)
        nested = self.old / 'child' / 'tmp'
        nested.mkdir(parents=True)
        cases = [outside, self.other, self.target / 'missing' / 'tmp', nested,
                 'target/validation/../escape/tmp']
        for value in cases:
            with self.subTest(value=value), self.assertRaises(ValueError):
                clean.sweep(self.root, apply=True, days=0, scratch_dirs=[value])
            self.assertTrue(self.old.exists())

    def test_explicit_linked_nested_tmp_is_refused(self):
        outside = self.root / 'outside-nested'
        outside.mkdir()
        link = self.validation / 'batch' / 'nested' / 'tmp'
        link.parent.mkdir(parents=True)
        try:
            link.symlink_to(outside, target_is_directory=True)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f'cannot create a directory symlink here: {type(error).__name__}')
        self.addCleanup(link.unlink, True)
        with self.assertRaisesRegex(ValueError, 'symlink or junction'):
            clean.sweep(self.root, apply=True, days=0, scratch_dirs=[link])
        self.assertTrue(self.old.exists())


class ExplicitOnlyScope(EvidenceFixture):
    def nested(self):
        path = self.validation / 'batch' / 'measurement-after' / 'candidate' / 'tmp'
        path.mkdir(parents=True)
        (path / 'child.log').write_bytes(b'nested diagnostic')
        return path

    def test_explicit_report_never_discovers_or_reads_unselected_scratch(self):
        cache = self.target / 'iterate' / 'incremental'
        cache.mkdir(parents=True)
        (cache / 'keep.bin').write_bytes(b'cache')
        real_measure = clean._measure
        real_snapshot = clean._snapshot
        seen = []
        def measured(path):
            seen.append(Path(path))
            return real_measure(path)
        def snapped(path):
            self.assertEqual(Path(path), self.old.resolve())
            return real_snapshot(path)
        with patch.object(clean, 'candidate_paths', side_effect=AssertionError('global discovery forbidden')), \
             patch.object(clean, '_measure', side_effect=measured), \
             patch.object(clean, '_snapshot', side_effect=snapped):
            report = clean.sweep(self.root, scope='explicit', scratch_dirs=[self.old, self.old.relative_to(self.root)])
        self.assertEqual(seen, [self.old.resolve()])
        self.assertEqual(report['scope'], 'explicit')
        self.assertEqual(report['categories'], ['batch-tmp'])
        self.assertEqual(set(self.paths(report)), {self.old.relative_to(self.root).as_posix()})
        self.assertTrue(self.fresh.exists() and cache.exists())

    def test_explicit_apply_deletes_selected_only_and_preserves_evidence(self):
        evidence = self.evidence_file()
        cache = self.target / 'iterate' / 'incremental'
        cache.mkdir(parents=True)
        (cache / 'keep.bin').write_bytes(b'keep')
        protected = clean.sweep(self.root, apply=True, days=0, scope='explicit', scratch_dirs=[self.old])
        self.assertFalse(self.paths(protected)[self.old.relative_to(self.root).as_posix()]['eligible'])
        self.assertTrue(evidence.exists() and self.fresh.exists() and cache.exists())
        archive = self.archive(evidence)
        manifest = self.manifest([self.decision(evidence, archive=archive)])
        report = clean.sweep(self.root, apply=True, days=0, scope='explicit', scratch_dirs=[self.old], evidence_manifest=manifest)
        self.assertEqual(len(report['removed']), 1)
        self.assertFalse(self.old.exists())
        self.assertTrue(archive.exists() and self.fresh.exists() and cache.exists())

    def test_explicit_scope_rejects_bad_inputs_without_discovery(self):
        nested = self.old / 'inner' / 'tmp'
        nested.mkdir(parents=True)
        inputs = [
            {'scope': 'explicit'},
            {'scope': 'other', 'scratch_dirs': [self.old]},
            {'scope': 'explicit', 'scratch_dirs': [self.old], 'categories': ['incremental']},
            {'scope': 'explicit', 'scratch_dirs': [self.old], 'categories': ['batch-tmp', 'incremental']},
            {'scope': 'explicit', 'scratch_dirs': [self.validation / 'missing' / 'tmp']},
            {'scope': 'explicit', 'scratch_dirs': [self.root / 'outside' / 'tmp']},
            {'scope': 'explicit', 'scratch_dirs': [self.old, nested]},
            {'scope': 'explicit', 'scratch_dirs': ['target/validation/../outside/tmp']},
        ]
        with patch.object(clean, 'candidate_paths', side_effect=AssertionError('global discovery forbidden')):
            for args in inputs:
                with self.subTest(args=args), self.assertRaises(ValueError):
                    clean.sweep(self.root, **args)
        self.assertTrue(self.old.exists() and nested.exists())

    def test_explicit_preflight_deduplicates_and_refuses_linked_ancestor(self):
        paths = clean.explicit_scratch_dirs(self.root, [self.old, self.old.relative_to(self.root)])
        self.assertEqual(paths, [self.old.resolve()])
        parent = self.old.parent
        real_is_link = clean._is_link
        with patch.object(clean, '_is_link', side_effect=lambda path: Path(path) == parent or real_is_link(path)):
            with self.assertRaises(ValueError):
                clean.explicit_scratch_dirs(self.root, [self.old])
            with self.assertRaises(ValueError):
                clean.sweep(self.root, scope='explicit', scratch_dirs=[self.old])
        self.assertTrue(self.old.exists())

    def test_explicit_scope_rejects_real_linked_ancestor(self):
        link = self.validation / 'linked-batch'
        try:
            link.symlink_to(self.old.parent, target_is_directory=True)
        except OSError as error:
            self.skipTest(f'symlinks unavailable: {error}')
        with patch.object(clean, 'candidate_paths', side_effect=AssertionError('global discovery forbidden')):
            with self.assertRaises(ValueError):
                clean.sweep(self.root, scope='explicit', scratch_dirs=[link / 'tmp'])
        self.assertTrue(self.old.exists())

    def test_default_all_remains_discovery_plus_explicit(self):
        path = self.nested()
        report = clean.sweep(self.root, scratch_dirs=[path])
        self.assertEqual(report['scope'], 'all')
        self.assertIn(self.old.relative_to(self.root).as_posix(), self.paths(report))
        self.assertIn(path.relative_to(self.root).as_posix(), self.paths(report))


class LimitValidation(ScratchTree):
    def test_api_limits_are_finite_and_nonnegative_before_planning(self):
        for name in ('days', 'protect_over_gib'):
            for value in (float('nan'), float('inf'), float('-inf'), -1):
                with self.subTest(name=name, value=value), patch.object(clean, 'candidates') as plan, self.assertRaises(ValueError):
                    clean.sweep(self.root, apply=True, **{name: value})
                plan.assert_not_called()
                self.assertTrue(self.old.exists())


class CommandLine(ScratchTree):
    def run_main(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = clean.main(argv)
        return code, out.getvalue(), err.getvalue()

    def test_json_report_then_apply(self):
        code, out, _ = self.run_main(['--root', str(self.root), '--json'])
        self.assertEqual(code, 0)
        report = json.loads(out)
        self.assertEqual(report['state'], 'REPORT')
        self.assertTrue(self.old.is_dir())
        code, out, _ = self.run_main(['--root', str(self.root), '--apply', '--json'])
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(out)['removed_bytes'], 4096)
        self.assertFalse(self.old.exists())

    def test_human_report_says_it_deleted_nothing(self):
        code, out, _ = self.run_main(['--root', str(self.root)])
        self.assertEqual(code, 0)
        self.assertIn('nothing was deleted', out)
        self.assertIn('target/validation/old-batch/tmp', out)

    def test_manifest_cli_keeps_report_readonly_and_applies_only_verified_retention(self):
        source = self.old / 'child.log'
        source.write_bytes(b'diagnostic')
        archive = self.validation / 'old-batch' / 'preserved.log'
        archive.write_bytes(source.read_bytes())
        manifest = self.validation / 'old-batch' / 'cleanup.json'
        manifest.write_text(json.dumps({'schema': 1, 'files': [{
            'source': source.relative_to(self.root).as_posix(), 'action': 'retain',
            'archive': archive.relative_to(self.root).as_posix(), 'bytes': source.stat().st_size,
            'sha256': hashlib.sha256(source.read_bytes()).hexdigest(),
        }]}))
        argv = ['--root', str(self.root), '--days', '0', '--json', '--evidence-manifest', str(manifest)]
        code, out, err = self.run_main(argv)
        self.assertEqual((code, err), (0, ''))
        self.assertTrue(self.old.exists())
        self.assertEqual(json.loads(out)['state'], 'REPORT')
        code, out, err = self.run_main([*argv, '--apply'])
        self.assertEqual((code, err), (0, ''))
        self.assertFalse(self.old.exists())
        self.assertEqual(archive.read_bytes(), b'diagnostic')

    def test_negative_limits_are_refused(self):
        code, out, err = self.run_main(['--root', str(self.root), '--days', '-1'])
        self.assertEqual(code, 1)
        self.assertEqual(out, '')
        self.assertIn('cannot be negative', err)
        self.assertTrue(self.old.is_dir())

    def test_cli_nonfinite_limits_are_refused(self):
        for option in ('--days', '--protect-over-gib'):
            for value in ('nan', 'inf', '-inf'):
                with self.subTest(option=option, value=value):
                    code, out, err = self.run_main(['--root', str(self.root), f'{option}={value}', '--apply'])
                    self.assertEqual(code, 1)
                    self.assertEqual(out, '')
                    self.assertIn('finite', err)
                    self.assertTrue(self.old.exists())

    def test_cli_explicit_scope_reports_only_named_tmp(self):
        with patch.object(clean, 'dlc_cache_report', side_effect=AssertionError('DLC discovery forbidden')):
            code, out, err = self.run_main(['--root', str(self.root), '--scope', 'explicit', '--scratch-dir', str(self.old), '--json'])
        self.assertEqual((code, err), (0, ''))
        report = json.loads(out)
        self.assertEqual(report['scope'], 'explicit')
        self.assertEqual(report['categories'], ['batch-tmp'])
        self.assertEqual([row['path'] for row in report['candidates']], [self.old.relative_to(self.root).as_posix()])
        self.assertTrue(self.old.exists() and self.fresh.exists())
        code, _, err = self.run_main(['--root', str(self.root), '--scope', 'explicit'])
        self.assertEqual(code, 1)
        self.assertIn('requires at least one', err)
        code, _, err = self.run_main(['--root', str(self.root), '--scope', 'explicit', '--scratch-dir', str(self.old), '--measure-dlc-cache'])
        self.assertEqual(code, 1)
        self.assertIn('require --scope all', err)

    def test_repeated_nested_scratch_dir_cli_is_deduplicated(self):
        path = self.validation / 'batch' / 'compat' / 'tmp'
        path.mkdir(parents=True)
        (path / 'scratch.bin').write_bytes(b'disposable')
        relative = path.relative_to(self.root).as_posix()
        code, out, err = self.run_main(['--root', str(self.root), '--days', '0', '--json', '--apply',
                                       '--scratch-dir', relative, '--scratch-dir', str(path)])
        self.assertEqual((code, err), (0, ''))
        self.assertEqual(sum(row['path'] == relative for row in json.loads(out)['removed']), 1)
        self.assertFalse(path.exists())


class BatchHook(ScratchTree):
    def test_report_mode_writes_scratch_json_and_keeps_scratch(self):
        out = self.root / 'scheduled'
        summary = v.batch_scratch(self.root, out, 'report')
        self.assertEqual(summary['mode'], 'report')
        self.assertEqual(summary['removed'], 0)
        self.assertEqual(summary['eligible_bytes'], 4096)
        report = json.loads((out / 'scratch.json').read_text(encoding='utf-8'))
        self.assertEqual(report['state'], 'REPORT')
        self.assertTrue(self.old.is_dir())

    def test_apply_mode_clears_only_the_eligible_part(self):
        summary = v.batch_scratch(self.root, self.root / 'scheduled', 'apply')
        self.assertEqual(summary['mode'], 'apply')
        self.assertEqual(summary['removed_bytes'], 4096)
        self.assertFalse(self.old.exists())
        self.assertTrue(self.fresh.is_dir())

    def test_off_mode_records_nothing(self):
        out = self.root / 'scheduled'
        self.assertIsNone(v.batch_scratch(self.root, out, 'off'))
        self.assertFalse((out / 'scratch.json').exists())


if __name__ == '__main__':
    unittest.main()
