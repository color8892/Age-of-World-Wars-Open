"""Test selection, exec timing and Clippy identity tests; no Cargo build or game install."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import validation as v


class TestNameSelection(unittest.TestCase):
    def test_overlap_is_deduplicated_and_each_filter_keeps_its_matches(self):
        result = v.select_test_names(['alpha', 'alpha_beta', 'gamma'], [], ['alpha', 'beta', 'alpha'])
        self.assertEqual(result['selected_names'], ['alpha', 'alpha_beta'])
        self.assertEqual(result['per_filter']['beta']['runnable'], ['alpha_beta'])
        self.assertEqual(len(result['per_filter']), 2)

    def test_typo_and_ignored_only_cannot_hide_behind_valid_selector(self):
        for selectors, ignored in ((['alpha', 'typo'], []), (['alpha', 'beta'], ['beta'])):
            with self.subTest(selectors=selectors), self.assertRaisesRegex(ValueError, 'too few runnable'):
                v.select_test_names(['alpha', 'beta'], ignored, selectors)

    def test_include_ignored_opt_in_and_minimums_are_per_filter(self):
        result = v.select_test_names(['alpha', 'beta'], ['beta'], ['alpha', 'beta'], include_ignored=True)
        self.assertEqual(result['selected_names'], ['alpha', 'beta'])
        self.assertEqual(result['per_filter']['beta'], {'matches': ['beta'], 'runnable': ['beta'], 'ignored': ['beta']})
        with self.assertRaisesRegex(ValueError, 'requires >= 2'):
            v.select_test_names(['alpha', 'beta'], [], ['alpha', 'beta'], minimums={'beta': 2})

    def test_exact_selection_does_not_match_longer_names(self):
        result = v.select_test_names(['alpha', 'alpha_beta'], [], ['alpha'], exact=True)
        self.assertEqual(result['selected_names'], ['alpha'])
        with self.assertRaises(ValueError):
            v.select_test_names(['alpha_beta'], [], ['alpha'], exact=True)

    def test_only_explicit_single_empty_internal_filter_can_select_all(self):
        self.assertEqual(v.select_test_names(['alpha', 'beta'], ['beta'], [''], allow_all=True)['selected_names'], ['alpha'])
        for selectors, allow_all in (([], True), ([''], False), (['', 'alpha'], True), (['', ''], True)):
            with self.subTest(selectors=selectors, allow_all=allow_all), self.assertRaises(ValueError):
                v.select_test_names(['alpha'], [], selectors, allow_all=allow_all)

    def test_options_controls_and_whitespace_are_not_name_filters(self):
        for selector in ('--include-ignored', '-Z', ' --ignored', ' ', 'alpha\n', 'alpha\r',
                         'alpha\t', 'alpha\0', 'alpha\x1b', 'alpha\x7f', 'alpha\x85', 'alpha\u2028', 'alpha\u2029'):
            with self.subTest(selector=selector), self.assertRaises(ValueError):
                v.select_test_names(['alpha'], [], [selector])

    def test_inconsistent_ignored_inventory_and_invalid_minimums_fail(self):
        with self.assertRaises(ValueError):
            v.select_test_names(['alpha'], ['missing'], ['alpha'])
        for minimum in (0, -1, True, 1.5):
            with self.subTest(minimum=minimum), self.assertRaises(ValueError):
                v.select_test_names(['alpha'], [], ['alpha'], minimums={'alpha': minimum})

    def test_benchmarks_are_not_discovered_as_tests(self):
        self.assertEqual(v.listed_test_names('alpha: test\r\nbeta: benchmark\ngamma: bench\n'), ['alpha'])


class TestDiscoveryCommand(unittest.TestCase):
    def test_selectors_keep_order_deduplicate_and_forward_exact_and_ignored(self):
        self.assertEqual(
            v.test_discovery_command(Path('test binary.exe'), ['beta', 'alpha', 'beta'], exact=True, ignored=True),
            ['test binary.exe', 'beta', 'alpha', '--exact', '--list', '--format=terse', '--ignored'])
        self.assertEqual(v.test_discovery_command('tests', ['alpha']),
                         ['tests', 'alpha', '--list', '--format=terse'])
        self.assertEqual(v.test_discovery_command('tests', (name for name in ['beta', 'alpha', 'beta'])),
                         ['tests', 'beta', 'alpha', '--list', '--format=terse'])
        self.assertEqual(v.test_discovery_command('tests', iter(['typo_no_match'])),
                         ['tests', 'typo_no_match', '--list', '--format=terse'])

    def test_internal_full_suite_omits_empty_selector_and_exact_only_when_authorized(self):
        self.assertEqual(v.test_discovery_command('tests', [''], exact=True, allow_all=True),
                         ['tests', '--list', '--format=terse'])
        self.assertEqual(v.test_discovery_command('tests', [''], exact=True, ignored=True, allow_all=True),
                         ['tests', '--list', '--format=terse', '--ignored'])
        self.assertEqual(v.test_discovery_command('tests', ['alpha'], exact=True, allow_all=True),
                         ['tests', 'alpha', '--exact', '--list', '--format=terse'])

    def test_invalid_filters_fail_before_command_construction(self):
        for selectors, allow_all in (([], False), ('alpha', False), (None, False), (17, False),
                                     (iter([]), False), ((name for name in ['--ignored']), False), ([''], False),
                                     (['', 'alpha'], True), (['', ''], True),
                                     (['--ignored'], False), (['alpha\n'], False), ([None], False)):
            with self.subTest(selectors=selectors), self.assertRaises(ValueError):
                v.test_discovery_command('tests', selectors, allow_all=allow_all)

    def test_utf16_budget_counts_quoting_binary_flags_and_surrogate_pairs(self):
        binary = 'test binary.exe'
        base = len(subprocess.list2cmdline([binary, 'x', '--exact', '--list', '--format=terse', '--ignored'])
                   .encode('utf-16-le')) // 2 + 1
        selector = 'x' * (30000 - base + 1)
        command = v.test_discovery_command(binary, [selector, selector], exact=True, ignored=True)
        self.assertEqual(len(subprocess.list2cmdline(command).encode('utf-16-le')) // 2 + 1, 30000)
        for too_long in (selector + 'x', '\U0001f600' * 16000):
            with self.subTest(selector_length=len(too_long)), self.assertRaisesRegex(ValueError, '30000 UTF-16'):
                v.test_discovery_command(binary, [too_long], exact=True, ignored=True)
        with self.assertRaisesRegex(ValueError, '30000 UTF-16'):
            v.test_discovery_command('x' * 30000, [''], allow_all=True)


class ExecTiming(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.args = argparse.Namespace(root=self.root, out=self.root / 'out',
            resources=self.root / 'resources', queue_timeout=1, timeout=1,
            args=['--', 'child-program', 'argument'], clean_tmp='report')
        self.clock = 10.0
        self.child_error = self.scratch_error = self.release_error = self.queue_error = None
        self.scratch_errors = []
        self.exited_with = None
        self.legacy = {'command': ['child-program', 'argument'], 'cwd': str(self.root),
            'state': 'PASS', 'exit_code': 0, 'duration_seconds': 4.75,
            'started_unix': 123.0, 'finished_unix': 127.75}
        self.owner = self.root / 'owner.json'
        v.write_json(self.owner, {'token': 'owned-token'})

    def lane(self, *_):
        test = self
        class Lane:
            def __enter__(self):
                test.clock += 2
                if test.queue_error:
                    raise test.queue_error
                return argparse.Namespace(wait_seconds=0.5, owner_path=test.owner)

            def __exit__(self, kind, error, traceback):
                test.exited_with = error
                test.clock += 11
                if test.release_error:
                    raise test.release_error
                return False
        return Lane()

    def child(self, command, root, out, name, env=None, timeout=None):
        self.assertEqual(['child-program', 'argument'], command)
        self.assertEqual('owned-token', env['AOWW_VALIDATION_LEASE'])
        self.clock += 5
        if self.child_error:
            raise self.child_error
        return self.legacy.copy()

    def scratch(self, *_):
        self.clock += 7
        if self.scratch_error:
            raise self.scratch_error
        return {'mode': 'report', 'errors': self.scratch_errors, 'protected_bytes': 99}

    def invoke(self, real_scratch=False):
        with ExitStack() as stack:
            stack.enter_context(patch.object(v.time, 'perf_counter', side_effect=lambda: self.clock))
            stack.enter_context(patch.object(v.time, 'time', side_effect=lambda: 1700000000 + self.clock))
            stack.enter_context(patch.object(v, 'heavy_lane', side_effect=self.lane))
            stack.enter_context(patch.object(v, 'measured', side_effect=self.child))
            if not real_scratch:
                stack.enter_context(patch.object(v, 'batch_scratch', side_effect=self.scratch))
            return v.run_exec(self.args)

    def receipt(self):
        return json.loads((self.args.out / 'schedule.json').read_text())

    def test_timing_covers_queue_child_report_and_release_without_changing_child_fields(self):
        row = self.invoke()
        self.assertEqual(row, self.receipt())
        for key, value in self.legacy.items():
            self.assertEqual(value, row[key], key)
        for key, value in {'setup_seconds': 0, 'queue_acquire_seconds': 2,
                'child_wall_seconds': 5, 'scratch_seconds': 7,
                'lease_release_seconds': 11, 'exec_total_seconds': 25}.items():
            self.assertEqual(value, row[key], key)
        self.assertEqual(25, row['exec_finished_unix'] - row['exec_started_unix'])
        self.assertEqual(0.5, row['queue_wait_seconds'])
        self.assertEqual(('PASS', 'PASS', 0, 'COMPLETE'),
            (row['state'], row['child_state'], row['scheduler_exit_code'], row['scratch_state']))
        self.assertIsNone(row['failed_phase'])

    def test_off_means_not_scanned_instead_of_a_fabricated_zero_byte_report(self):
        import clean
        self.args.clean_tmp = 'off'
        with patch.object(clean, 'sweep', side_effect=AssertionError('off must not scan')):
            row = self.invoke(real_scratch=True)
        self.assertIsNone(row['scratch'])
        self.assertIsNone(row['scratch_seconds'])
        self.assertEqual('NOT_SCANNED', row['scratch_state'])
        self.assertEqual(18, row['exec_total_seconds'])

    def test_nonzero_child_stays_failed_but_report_and_release_are_recorded(self):
        self.legacy.update(state='FAIL', exit_code=23)
        row = self.invoke()
        self.assertEqual(('FAIL', 'FAIL', 23, 23),
            (row['state'], row['child_state'], row['exit_code'], row['scheduler_exit_code']))
        self.assertEqual('COMPLETE', row['scratch_state'])
        self.assertEqual(25, row['exec_total_seconds'])

    def test_queue_failure_does_not_reuse_a_previous_child_receipt(self):
        v.write_json(self.args.out / 'scheduled.process.json', self.legacy)
        self.queue_error = TimeoutError('queue full')
        with self.assertRaisesRegex(TimeoutError, 'queue full'):
            self.invoke()
        row = self.receipt()
        self.assertEqual(('FAIL', 1, 'queue_acquire'),
            (row['state'], row['scheduler_exit_code'], row['failed_phase']))
        self.assertIsNone(row.get('exit_code'))
        for key in ('child_wall_seconds', 'scratch_seconds', 'lease_release_seconds'):
            self.assertIsNone(row[key], key)
        self.assertEqual(2, row['exec_total_seconds'])

    def test_invalid_command_writes_a_setup_failure_without_entering_queue(self):
        self.args.args = []
        with self.assertRaisesRegex(ValueError, 'exec needs a command'):
            self.invoke()
        row = self.receipt()
        self.assertEqual(('FAIL', 1, 'setup'),
            (row['state'], row['scheduler_exit_code'], row['failed_phase']))
        self.assertIsNone(row['queue_acquire_seconds'])
        self.assertIsNone(row['child_wall_seconds'])
        self.assertIsNone(self.exited_with)

    def test_bad_lease_token_releases_acquired_lane_without_fabricating_child(self):
        self.owner.write_text('{broken', encoding='utf-8')
        with self.assertRaises(json.JSONDecodeError):
            self.invoke()
        row = self.receipt()
        self.assertEqual(('FAIL', 1, 'setup'),
            (row['state'], row['scheduler_exit_code'], row['failed_phase']))
        self.assertIsInstance(self.exited_with, json.JSONDecodeError)
        self.assertIsNone(row['child_wall_seconds'])
        self.assertEqual(11, row['lease_release_seconds'])
        self.assertEqual(13, row['exec_total_seconds'])

    def test_explicit_report_never_discovers_global_cache_and_preserves_evidence(self):
        import clean
        owned = self.root / 'target/validation/owned/tmp'
        owned.mkdir(parents=True)
        (owned / 'failure.log').write_bytes(b'preserve evidence')
        other = self.root / 'target/validation/other/tmp'
        other.mkdir(parents=True)
        (other / 'unselected.dat').write_bytes(b'unselected')
        self.args.scratch_scope = 'explicit'
        self.args.scratch_dirs = [str(owned)]
        with patch.object(clean, 'candidate_paths', side_effect=AssertionError('must not discover')):
            row = self.invoke(real_scratch=True)
        report = json.loads((self.args.out / 'scratch.json').read_text())
        self.assertEqual(('explicit', ['batch-tmp']), (report['scope'], report['categories']))
        self.assertEqual(1, len(report['candidates']))
        self.assertEqual(len(b'preserve evidence'), report['protected_bytes'])
        self.assertEqual('explicit', row['scratch_scope'])
        self.assertEqual([str(owned.resolve())], row['scratch_dirs'])
        self.assertEqual('COMPLETE', row['scratch_state'])
        self.assertTrue((owned / 'failure.log').is_file())
        self.assertTrue((other / 'unselected.dat').is_file())

    def test_explicit_apply_only_removes_the_selected_empty_tmp(self):
        owned = self.root / 'target/validation/owned/tmp'
        owned.mkdir(parents=True)
        other = self.root / 'target/validation/other/tmp'
        other.mkdir(parents=True)
        self.args.clean_tmp = 'apply'
        self.args.scratch_scope = 'explicit'
        self.args.scratch_dirs = [str(owned)]
        row = self.invoke(real_scratch=True)
        self.assertEqual(('PASS', 1), (row['state'], row['scratch']['removed']))
        self.assertFalse(owned.exists())
        self.assertTrue(other.is_dir())

    def test_explicit_missing_or_unbounded_paths_fail_before_the_child(self):
        outside = self.root / 'tmp'
        outside.mkdir()
        for paths in ([], [str(outside)], [str(self.root / 'target/missing/tmp')]):
            with self.subTest(paths=paths):
                self.args.scratch_scope = 'explicit'
                self.args.scratch_dirs = paths
                with self.assertRaises(ValueError):
                    self.invoke()
                row = self.receipt()
                self.assertEqual(('FAIL', 'setup'), (row['state'], row['failed_phase']))
                self.assertIsNone(row['child_wall_seconds'])
                self.assertIsNone(row['queue_acquire_seconds'])

    def test_off_cannot_silently_ignore_explicit_scope_or_scratch_arguments(self):
        self.args.clean_tmp = 'off'
        for scope, dirs in (('explicit', []), ('all', ['target/batch/tmp'])):
            with self.subTest(scope=scope, dirs=dirs):
                self.args.scratch_scope = scope
                self.args.scratch_dirs = dirs
                with self.assertRaises(ValueError):
                    self.invoke()
                row = self.receipt()
                self.assertEqual('setup', row['failed_phase'])
                self.assertIsNone(row['child_wall_seconds'])

    def test_child_timeout_and_cancel_keep_partial_timing_and_release_the_lease(self):
        for error in (TimeoutError('child timeout'), KeyboardInterrupt('cancelled')):
            with self.subTest(error=type(error).__name__):
                self.clock = 10
                self.child_error = error
                with self.assertRaises(type(error)) as caught:
                    self.invoke()
                self.assertIs(error, caught.exception)
                self.assertIs(error, self.exited_with)
                row = self.receipt()
                self.assertEqual(('FAIL', 1, 'child', 'NOT_RUN'),
                    (row['state'], row['scheduler_exit_code'], row['failed_phase'], row['scratch_state']))
                self.assertEqual(5, row['child_wall_seconds'])
                self.assertEqual(11, row['lease_release_seconds'])
                self.assertEqual(18, row['exec_total_seconds'])

    def test_report_exception_does_not_turn_a_successful_child_into_scheduler_success(self):
        self.scratch_error = OSError('report unreadable')
        with self.assertRaisesRegex(OSError, 'report unreadable'):
            self.invoke()
        row = self.receipt()
        self.assertEqual(('FAIL', 'PASS', 0, 1, 'scratch', 'FAILED'),
            (row['state'], row['child_state'], row['exit_code'], row['scheduler_exit_code'],
             row['failed_phase'], row['scratch_state']))
        self.assertEqual(7, row['scratch_seconds'])
        self.assertEqual(25, row['exec_total_seconds'])

    def test_report_errors_cannot_be_hidden_by_child_exit_zero(self):
        self.scratch_errors = [{'path': 'target/batch/tmp', 'reason': 'still present'}]
        with self.assertRaisesRegex(ValueError, '[Ss]cratch'):
            self.invoke()
        row = self.receipt()
        self.assertEqual(self.scratch_errors, row['scratch']['errors'])
        self.assertEqual(('FAIL', 0, 1, 'scratch'),
            (row['state'], row['exit_code'], row['scheduler_exit_code'], row['failed_phase']))

    def test_release_failure_fails_schedule_and_preserves_child_evidence(self):
        self.release_error = OSError('release failed')
        with self.assertRaisesRegex(OSError, 'release failed'):
            self.invoke()
        row = self.receipt()
        self.assertEqual(('FAIL', 'PASS', 0, 1, 'lease_release'),
            (row['state'], row['child_state'], row['exit_code'], row['scheduler_exit_code'], row['failed_phase']))
        self.assertEqual(11, row['lease_release_seconds'])

    def test_release_error_does_not_replace_the_primary_child_error(self):
        self.child_error = TimeoutError('primary timeout')
        self.release_error = OSError('secondary release')
        with self.assertRaises(TimeoutError) as caught:
            self.invoke()
        self.assertIs(self.child_error, caught.exception)
        row = self.receipt()
        self.assertEqual('child', row['failed_phase'])
        self.assertIn('secondary release', row['lease_release_error'])
        self.assertIn('primary timeout', row['error'])

    def test_real_cli_preserves_nonzero_child_and_records_failure_during_queue_wait(self):
        env = os.environ.copy()
        env.pop('AOWW_VALIDATION_LEASE', None)
        script = str(Path(v.__file__).resolve())
        def command(out):
            return [sys.executable, script, 'exec', '--root', str(self.root), '--out', str(out),
                '--resources', str(self.args.resources), '--queue-timeout', '0.1', '--clean-tmp', 'off',
                '--', sys.executable, '-c', 'raise SystemExit(23)']
        out = self.root / 'cli-child'
        result = subprocess.run(command(out), env=env, capture_output=True, text=True, timeout=10)
        self.assertEqual(23, result.returncode, result.stderr)
        row = json.loads((out / 'schedule.json').read_text())
        self.assertEqual((23, 23, 'FAIL'), (row['exit_code'], row['scheduler_exit_code'], row['state']))
        self.assertGreaterEqual(row['exec_total_seconds'], row['child_wall_seconds'])
        out = self.root / 'cli-queue'
        with v.ResourceLock(self.args.resources, timeout=1):
            result = subprocess.run(command(out), env=env, capture_output=True, text=True, timeout=10)
            self.assertTrue((self.args.resources / 'heavy.owner.json').exists())
        self.assertEqual(1, result.returncode, result.stderr)
        row = json.loads((out / 'schedule.json').read_text())
        self.assertEqual(('FAIL', 'queue_acquire', 1),
            (row['state'], row['failed_phase'], row['scheduler_exit_code']))
        self.assertIsNone(row['child_wall_seconds'])
        self.assertTrue((out / 'failure.json').is_file())

    def test_real_cli_explicit_report_and_invalid_path_have_honest_exit_status(self):
        env = os.environ.copy()
        env.pop('AOWW_VALIDATION_LEASE', None)
        owned = self.root / 'target/owned/tmp'
        owned.mkdir(parents=True)
        (owned / 'trace.log').write_bytes(b'real evidence')
        script = str(Path(v.__file__).resolve())
        for name, path, expected in [('good', owned, 0), ('missing', self.root / 'target/missing/tmp', 1)]:
            with self.subTest(name=name):
                out = self.root / name
                command = [sys.executable, script, 'exec', '--root', str(self.root), '--out', str(out),
                    '--resources', str(self.args.resources), '--scratch-scope', 'explicit',
                    '--scratch-dir', str(path), '--', sys.executable, '-c', "print('child ran')"]
                result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=10)
                self.assertEqual(expected, result.returncode, result.stderr)
                row = json.loads((out / 'schedule.json').read_text())
                self.assertEqual(expected, row['scheduler_exit_code'])
                if expected:
                    self.assertIsNone(row['child_wall_seconds'])
                    self.assertFalse((out / 'scheduled.stdout.log').exists())
                else:
                    self.assertEqual('child ran', (out / 'scheduled.stdout.log').read_text().strip())
                    self.assertEqual('explicit', row['scratch']['scope'])
        self.assertEqual(b'real evidence', (owned / 'trace.log').read_bytes())


class ClippyToolIdentity(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.bin = self.root / "selected" / "bin"
        self.bin.mkdir(parents=True)
        for name in ("rustc", "cargo-clippy", "clippy-driver"):
            (self.bin / name).write_bytes(name.encode())
        self.rustup = self.root / "rustup"
        self.proxy = self.root / "cargo-clippy"
        self.rustup.write_bytes(b"rustup-shim")
        self.proxy.write_bytes(b"rustup-shim")
        self.tools = {"rustc": {"path": str(self.bin / "rustc")}}

    def identity(self, proxy=None, tools=None):
        paths = {"rustup": str(self.rustup), "cargo-clippy": str(proxy or self.proxy)}
        def selected(command, **kwargs):
            self.assertEqual(self.root, kwargs["cwd"])
            self.assertEqual([str(self.rustup), "which"], command[:2])
            return str(self.bin / command[-1]) + "\n"
        with patch.object(v.shutil, "which", side_effect=paths.get), patch.object(v.subprocess, "check_output", side_effect=selected):
            return v._clippy_identity(self.root, self.tools if tools is None else tools)

    def test_selected_tool_or_verified_rustup_alias_is_bound_to_driver_bytes(self):
        first = self.identity()
        self.assertEqual(v.file_hash(self.bin / "clippy-driver"), first["clippy-driver"]["sha256"])
        direct = self.identity(proxy=self.bin / "cargo-clippy")
        self.assertEqual(str(self.bin / "cargo-clippy"), direct["proxy"]["path"])
        (self.bin / "clippy-driver").write_bytes(b"changed-driver")
        self.assertNotEqual(first, self.identity())

    def test_unrecognized_alias_or_mixed_toolchain_is_rejected(self):
        self.proxy.write_bytes(b"foreign-alias")
        with self.assertRaisesRegex(ValueError, "PATH alias"):
            self.identity()
        with self.assertRaisesRegex(ValueError, "different toolchains"):
            self.identity(tools={"rustc": {"path": str(self.root / "other" / "rustc")}})


if __name__ == '__main__':
    unittest.main()
