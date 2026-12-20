"""Cheap input/receipt/artifact/scheduler tests; no Cargo build or game install."""
import argparse
from contextlib import ExitStack, contextmanager, nullcontext
import copy
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import zipfile
from unittest.mock import Mock, patch

import validation as v
import validation_archive as va
import validation_manifest as vm
import validation_process as vp


# MSYS2/mingw Python's pathlib rewrites the Windows extended-length prefix to '//?/',
# which the Win32 API rejects, so neither this test nor `validation_manifest.manifest`
# can reach paths beyond the legacy limit there. Native CPython keeps the prefix.
EXTENDED_PATHS = os.name == 'nt' and str(Path('\\\\?\\C:\\x')).startswith('\\\\?\\')


@contextmanager
def counted_source_manifest():
    """Count source captures made from validation.py and from the manifest module alike."""
    counter = Mock(wraps=vm.source_manifest)
    with patch.object(v, 'source_manifest', counter), patch.object(vm, 'source_manifest', counter):
        yield counter


class JsonReceipts(unittest.TestCase):
    def test_default_and_compact_preserve_data_and_identity(self):
        value = {"identity": {"files": [["資料/quote\"\\\n😀.bin", 2**100, "sha"]], "flags": [True, False, None]},
                 "observations": [["changed", -0.0, 1e-308, 1e308]], "state": "PASS"}
        with tempfile.TemporaryDirectory() as folder:
            pretty, compact = (Path(folder) / name for name in ("pretty.json", "compact.json"))
            v.write_json(pretty, value)
            v.write_json(compact, value, compact=True)
            expected = (json.dumps(value, indent=2, sort_keys=True) + "\n").replace("\n", os.linesep).encode("utf-8")
            self.assertEqual(pretty.read_bytes(), expected, "default report formatting remains unchanged")
            for path in (pretty, compact):
                decoded = json.loads(path.read_text(encoding="utf-8"))
                self.assertEqual(decoded, value)
                self.assertEqual(v.digest(decoded["identity"]), v.digest(value["identity"]))
            self.assertLess(compact.stat().st_size, pretty.stat().st_size)

    def test_serialization_failure_preserves_previous_receipt_and_cleans_stage(self):
        for compact in (False, True):
            with self.subTest(compact=compact), tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / "receipt.json"
                path.write_bytes(b"previous complete receipt")
                with self.assertRaises(TypeError):
                    v.write_json(path, {"invalid": {object()}}, compact=compact)
                self.assertEqual(path.read_bytes(), b"previous complete receipt")
                self.assertEqual(list(Path(folder).glob("*.tmp")), [])

    def test_replace_failure_preserves_previous_receipt_and_cleans_stage(self):
        for compact in (False, True):
            with self.subTest(compact=compact), tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / "receipt.json"
                path.write_bytes(b"previous complete receipt")
                with patch.object(v.os, "replace", side_effect=OSError("publication rejected")):
                    with self.assertRaisesRegex(OSError, "publication rejected"):
                        v.write_json(path, {"state": "PASS"}, compact=compact)
                self.assertEqual(path.read_bytes(), b"previous complete receipt")
                self.assertEqual(list(Path(folder).glob("*.tmp")), [])


class InputsAndReceipts(unittest.TestCase):
    def setUp(self):
        # These mocked builds/runs own temporary resource directories. An
        # outer scheduler's lease belongs to its real workspace, so it must
        # never authorize (or prevent) work in these synthetic namespaces.
        environment = patch.dict(os.environ)
        environment.start()
        self.addCleanup(environment.stop)
        os.environ.pop('AOWW_VALIDATION_LEASE', None)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        for p in ('src/main.rs', 'src/gpu/test.wgsl', 'assets/font.bin', 'Cargo.toml',
                  'Cargo.lock', 'rust-toolchain.toml', 'scripts/accept.txt', 'future/src/lib.rs'):
            path = self.root / p
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('source', encoding='utf-8')
        (self.root / 'Cargo.toml').write_text('[package]\nname="aoww"\nversion="0.1.0"\n[features]\nreal-data-tests=[]\napp=[]\ngui=["app"]\naccessibility=[]\nslow-tests=["real-data-tests"]\n')
        self.exe = self.root / 'test.exe'
        self.exe.write_bytes(b'executable')
        self.identity = dict(schema=v.SCHEMA, kind='test', source='s', config='c', fixtures='f',
                             data='d', profile='release', features=['real-data-tests'], target_dir='own')
        self.receipt = dict(schema=v.SCHEMA, state='PASS', stale=False, identity=self.identity,
            key=v.digest(self.identity), artifact=dict(path=str(self.exe), sha256=v.file_hash(self.exe), kind='test'))

    @unittest.skipUnless(EXTENDED_PATHS, 'needs a Python whose pathlib keeps the Windows extended path prefix (not MSYS2/mingw)')
    def test_manifest_reads_real_long_paths_without_changing_relative_identity(self):
        deep = self.root / 'long-manifest'
        native_deep = Path('\\\\?\\' + str(deep).replace('/', '\\'))
        native_deep.mkdir()
        self.addCleanup(shutil.rmtree, native_deep)
        file = deep
        while len(str(file / 'content.txt')) <= 280:
            file = file / ('segment_' + 'x' * 48)
        file = file / 'content.txt'
        native_file = Path('\\\\?\\' + str(file).replace('/', '\\'))
        native_file.parent.mkdir(parents=True)
        payload = b'Valid Windows file beyond the legacy path limit'
        native_file.write_bytes(payload)
        first = v.manifest(self.root)
        relative = file.relative_to(self.root).as_posix()
        self.assertIn([relative, len(payload), v.file_hash(native_file)], first['files'])
        self.assertEqual(first['root'], str(self.root.resolve()))
        self.assertEqual(v.content_identity(first), v.content_identity(v.manifest(self.root)))

    def test_exact_success_reuses(self):
        self.assertTrue(v.valid_receipt(self.receipt, copy.deepcopy(self.identity)))

    def test_each_identity_field_invalidates(self):
        for field in self.identity:
            with self.subTest(field=field):
                changed = copy.deepcopy(self.identity)
                changed[field] = 'different'
                self.assertFalse(v.valid_receipt(self.receipt, changed))

    def test_executable_change_or_missing_refuses(self):
        self.exe.write_bytes(b'changed')
        self.assertFalse(v.valid_receipt(self.receipt, self.identity))
        self.exe.unlink()
        self.assertFalse(v.valid_receipt(self.receipt, self.identity))

    def test_corrupt_receipt_and_failed_stale_modes(self):
        for invalid in (None, {}, [], {'schema': 1}, {'state': 'PASS'}):
            self.assertFalse(v.valid_receipt(invalid, self.identity))
        for change in ({'state': 'FAIL'}, {'state': 'STALE'}, {'stale': True}, {'schema': 999},
                       {'key': 'wrong'}, {'artifact': {'kind': 'bin'}}):
            bad = dict(self.receipt, **change)
            self.assertFalse(v.valid_receipt(bad, self.identity))
        with self.assertRaises(ValueError):
            json.loads('{"state":"PASS",')

    def test_source_assets_scripts_future_membership(self):
        original = v.source_manifest(self.root)['sha256']
        for relative in ('src/gpu/test.wgsl', 'assets/font.bin', 'scripts/accept.txt',
                         'future/src/lib.rs', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'):
            with self.subTest(path=relative):
                p = self.root / relative
                before = p.read_bytes()
                p.write_bytes(before + b'\n# edit')
                self.assertNotEqual(original, v.source_manifest(self.root)['sha256'])
                p.write_bytes(before)
                self.assertEqual(original, v.source_manifest(self.root)['sha256'])
        (self.root / 'new.rs').write_text('new')
        self.assertNotEqual(original, v.source_manifest(self.root)['sha256'])
        (self.root / 'new.rs').unlink()
        (self.root / 'src/gpu/test.wgsl').unlink()
        self.assertNotEqual(original, v.source_manifest(self.root)['sha256'])

    def test_assistant_and_lint_tool_state_do_not_change_source_identity(self):
        before = v.source_manifest(self.root)['sha256']
        for name in ('.remember/tmp/last-save-ts', '.remember/now.md', '.claude/worktrees/agent/src/lib.rs', '.claude/settings.local.json',
                     '.mypy_cache/3.13/cache.db', '.ruff_cache/0.9/hash', '.pytest_cache/v/cache/lastfailed',
                     '.tmp.driveupload/542126', '.tmp.drivedownload/1'):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('tool state')
            self.assertEqual(v.source_manifest(self.root)['sha256'], before, name)
            path.write_text('changed while a run is going')
            self.assertEqual(v.source_manifest(self.root)['sha256'], before, name)
        (self.root / 'src/not_tool_state.rs').write_text('real source')
        self.assertNotEqual(v.source_manifest(self.root)['sha256'], before)

    def test_nested_cargo_outputs_do_not_change_source_identity(self):
        package = self.root / 'crates/example'
        package.mkdir(parents=True)
        (package / 'Cargo.toml').write_text('[package]\nname="example"\nversion="0.1.0"\n')
        (package / 'lib.rs').write_text('pub fn value() {}')
        source = self.root / 'src/target/logic.rs'
        source.parent.mkdir(parents=True)
        source.write_text('real source')
        before = v.source_manifest(self.root)['sha256']
        generated = package / 'target/asset-cache/dlc/generated.bin'
        generated.parent.mkdir(parents=True)
        generated.write_bytes(b'cached data')
        self.assertEqual(v.source_manifest(self.root)['sha256'], before)
        data_before = v.manifest(package / 'target')['sha256']
        generated.write_bytes(b'rebuilt cache')
        self.assertEqual(v.source_manifest(self.root)['sha256'], before)
        self.assertNotEqual(v.manifest(package / 'target')['sha256'], data_before,
                            'runtime data snapshots still hash every input')
        generated.unlink()
        self.assertEqual(v.source_manifest(self.root)['sha256'], before)
        for path in [source, package / 'lib.rs']:
            with self.subTest(path=path):
                original = path.read_bytes()
                path.write_bytes(original + b' changed')
                self.assertNotEqual(v.source_manifest(self.root)['sha256'], before)
                path.write_bytes(original)
                self.assertEqual(v.source_manifest(self.root)['sha256'], before)

    def test_restore_is_content_equal_but_observation_stale(self):
        before = v.source_manifest(self.root)
        p = self.root / 'src/main.rs'
        p.write_text('changed')
        p.write_text('source')
        # Two quick rewrites can land in one timestamp tick; move the times on
        # explicitly so the test does not depend on the clock's resolution.
        stat = p.stat()
        os.utime(p, ns=(stat.st_atime_ns + 1_000_000_000, stat.st_mtime_ns + 1_000_000_000))
        after = v.source_manifest(self.root)
        self.assertEqual(before['sha256'], after['sha256'])
        self.assertNotEqual(before['observations'], after['observations'])

    def test_fixture_data_are_content_not_version_labels(self):
        for name in ('data', 'fixture'):
            p = self.root / name
            p.mkdir()
            (p / 'a').write_bytes(b'content')
            before = v.manifest(p)
            (p / 'a').write_bytes(b'changed')
            self.assertNotEqual(before['sha256'], v.manifest(p)['sha256'])
            (p / 'a').unlink()
            self.assertNotEqual(before['sha256'], v.manifest(p)['sha256'])
        with self.assertRaises(ValueError):
            v.manifest(self.root / 'missing-data')

    def test_added_then_removed_data_file_is_observed_without_invalidating_content_cache(self):
        data = self.root / 'data'
        data.mkdir()
        (data / 'a').write_bytes(b'original')
        before = v.manifest(data)
        time.sleep(0.01)
        transient = data / 'added'
        transient.write_bytes(b'transient input')
        transient.unlink()
        after = v.manifest(data)
        self.assertEqual(v.content_identity(before), v.content_identity(after))
        self.assertNotEqual(before['directory_observations'], after['directory_observations'])

    def test_missing_required_source_is_hard_failure(self):
        (self.root / 'Cargo.lock').unlink()
        with self.assertRaises(ValueError):
            v.source_manifest(self.root)

    def test_hashing_mutation_refuses_snapshot(self):
        real_hash = v.file_hash
        def mutate(p):
            h = real_hash(p)
            p.write_bytes(p.read_bytes() + b'changed')
            return h
        with patch.object(vm, 'file_hash', mutate), self.assertRaises(ValueError):
            v.manifest(self.exe)

    def test_parallel_hash_has_identical_content_order_and_observations(self):
        data = self.root / 'data'
        data.mkdir()
        for name in ('z', 'a', 'middle', 'empty', 'large'):
            (data / name).write_bytes(name.encode() * (4096 if name == 'large' else 1))
        (data / 'dlc/pack').mkdir(parents=True)
        serial = v.manifest(data, hash_workers=1)
        metrics = {}
        parallel = v.manifest(data, hash_workers=4, metrics=metrics)
        self.assertEqual(serial, parallel)
        self.assertEqual(metrics['workers'], 4)
        self.assertEqual(metrics['bytes'], sum(row[1] for row in parallel['files']))

    def test_parallel_hash_rechecks_bytes_even_with_preserved_size_and_mtime(self):
        data = self.root / 'data'
        data.mkdir()
        for name in ('a', 'b', 'c', 'd'):
            (data / name).write_bytes(b'old!')
        before = v.manifest(data)
        path = data / 'a'
        stat = path.stat()
        path.write_bytes(b'new!')
        os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns))
        self.assertEqual(path.stat().st_size, stat.st_size)
        self.assertEqual(path.stat().st_mtime_ns, stat.st_mtime_ns)
        self.assertNotEqual(before['sha256'], v.manifest(data)['sha256'])

    def test_parallel_hash_membership_change_and_reader_failure_propagate(self):
        data = self.root / 'data'
        data.mkdir()
        for name in ('a', 'b', 'c', 'd'):
            (data / name).write_bytes(b'content')
        real_hash = v.file_hash
        def add_file(path):
            result = real_hash(path)
            if path.name == 'a':
                (data / 'added').write_bytes(b'new input')
            return result
        with patch.object(vm, 'file_hash', add_file), self.assertRaisesRegex(ValueError, 'membership changed'):
            v.manifest(data)
        (data / 'added').unlink()
        def fail_reader(path):
            if path.name == 'b':
                raise OSError('controlled reader failure')
            return real_hash(path)
        with patch.object(vm, 'file_hash', fail_reader), self.assertRaisesRegex(OSError, 'reader failure'):
            v.manifest(data)

    def test_recorded_snapshot_commits_to_content_and_observations_without_rows(self):
        data = self.root / 'data'
        data.mkdir()
        path = data / 'a'
        path.write_bytes(b'content')
        raw = v.manifest(data)
        frozen = copy.deepcopy(raw)
        record = v.snapshot_record(raw)
        self.assertEqual(frozen, raw, 'the raw manifest used by STALE comparisons stays raw')
        self.assertEqual({'root', 'sha256', 'file_count', 'data_scope', 'directories',
                          'observations_sha256', 'directory_observations_sha256'}, set(record))
        self.assertEqual((1, v.digest(raw['files'])), (record['file_count'], record['sha256']))
        self.assertEqual({k: value for k, value in record.items() if not k.endswith('observations_sha256')},
                         v.content_identity(raw))
        stat = path.stat()
        os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns + 1_000_000_000))
        touched = v.snapshot_record(v.manifest(data))
        self.assertEqual(['observations_sha256'], [k for k in record if record[k] != touched[k]])
        path.write_bytes(b'changed')
        changed = v.snapshot_record(v.manifest(data))
        self.assertNotEqual(touched['sha256'], changed['sha256'])
        self.assertNotEqual(touched['observations_sha256'], changed['observations_sha256'])
        for mocked in ({}, {'sha256': 'only'}):
            self.assertEqual(mocked, v.content_identity(mocked))
            self.assertEqual(mocked, v.snapshot_record(mocked))

    def test_receipts_from_the_row_recording_schema_are_rejected(self):
        self.assertEqual(3, v.SCHEMA)
        self.assertFalse(v.valid_receipt(dict(self.receipt, schema=2), self.identity))

    def test_test_evidence_requires_executed_passes(self):
        good = 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out'
        self.assertTrue(v.test_output_ok(good, 2))
        for bad in ('', good.replace('2 passed', '0 passed'), good.replace('0 ignored', '1 ignored'),
                    good.replace('0 failed', '1 failed'), good + '\nskipped: no native game data at game-data'):
            self.assertFalse(v.test_output_ok(bad))
        self.assertFalse(v.test_output_ok(good, 3))

    def test_cargo_json_no_filename_guess_and_kind_separation(self):
        event = dict(reason='compiler-artifact', executable=str(self.exe), features=['real-data-tests'],
                     target=dict(src_path=str(self.root / 'src/main.rs')), profile=dict(test=True))
        log = self.root / 'cargo.jsonl'
        log.write_text(json.dumps(event) + '\n')
        self.assertEqual(str(self.exe), v.cargo_artifact(log, 'test', self.root)['executable'])
        with self.assertRaises(ValueError):
            v.cargo_artifact(log, 'bin', self.root)
        log.write_text(json.dumps(event) + '\n' + json.dumps(event) + '\n')
        with self.assertRaises(ValueError):
            v.cargo_artifact(log, 'test', self.root)

    def test_build_success_reuse_force_and_truncated_receipt_rebuild(self):
        data = self.root / 'game-data'
        (data / 'map').mkdir(parents=True)
        (data / 'map/definition.csv').write_text('data')
        args = argparse.Namespace(root=str(self.root), out=str(self.root / 'target/out'), resources=str(self.root / 'locks'),
            queue_timeout=1, timeout=10, profile='release', kind='test', target_dir=str(self.root / 'target/build'),
            data=str(data), fixture=[], features='real-data-tests', jobs=1, test_threads=1, rayon_threads=8, force=False)
        identity = dict(self.identity, root=str(self.root), features=['real-data-tests'])
        event = dict(reason='compiler-artifact', executable=str(self.exe), features=['real-data-tests'],
                     target=dict(src_path=str(self.root / 'src/main.rs')), profile=dict(test=True))
        def fake_build(command, root, out, name, env=None, timeout=None):
            Path(out).mkdir(parents=True, exist_ok=True)
            (Path(out) / 'build.stdout.log').write_text(json.dumps(event) + '\n')
            return dict(state='PASS', duration_seconds=0.01)
        with patch.object(v, 'request_identity', return_value=(identity, {})), \
             patch.object(v, 'resolved_package_features', return_value=['real-data-tests']), \
             patch.object(v, 'preflight_features', return_value=['real-data-tests']), \
             patch.object(v, 'measured', side_effect=fake_build) as measured:
            v.build(args)
            v.build(args)
            self.assertEqual(1, measured.call_count)
            cache = self.root / 'target/validation/artifacts' / v.digest(identity) / 'receipt.json'
            cache.write_text('{"state":')
            v.build(args)
            self.assertEqual(2, measured.call_count)
            args.force = True
            v.build(args)
            self.assertEqual(3, measured.call_count)

    def test_core_build_selects_the_integration_executable_and_rejects_stale_lib_receipts(self):
        args = argparse.Namespace(root=str(self.root), out=str(self.root / "target/out"), resources=str(self.root / "locks"),
            queue_timeout=1, timeout=10, profile="iterate", kind="test", package="aoww-core", target_dir=str(self.root / "target/build"),
            data=None, fixture=[], features="", jobs=1, test_threads=1, rayon_threads=8, force=False)
        identity = dict(self.identity, root=str(self.root), package=args.package, features=["default", "test-support"])
        target = dict(name="core_runtime", kind=["test"], src_path=str(self.root / "crates/core/tests/core_runtime.rs"))
        event = dict(reason="compiler-artifact", executable=str(self.exe), features=["builtin-ai", "default", "test-support"],
                     target=target, profile=dict(test=True))

        def fake_build(command, root, out, name, **kwargs):
            self.assertEqual(command[command.index("--test") + 1], "core_runtime")
            self.assertEqual(command[command.index("--features") + 1], "default,test-support")
            self.assertNotIn("--lib", command)
            (Path(out) / "build.stdout.log").write_text(json.dumps(event), encoding="utf-8")
            return dict(state="PASS", duration_seconds=0.01)

        with (patch.object(v, "request_identity", return_value=(identity, {})),
              patch.object(v, "preflight_features", return_value=event["features"]),
              patch.object(v, "measured", side_effect=fake_build) as measured):
            v.build(args)
            v.build(args)
            self.assertEqual(measured.call_count, 1)
            cache = self.root / "target/validation/artifacts" / v.digest(identity) / "receipt.json"
            receipt = json.loads(cache.read_text(encoding="utf-8"))
            receipt["artifact"]["cargo"]["target"] = {"name": "aoww_core", "kind": ["lib"]}
            cache.write_text(json.dumps(receipt), encoding="utf-8")
            v.build(args)
            self.assertEqual(measured.call_count, 2)
            args.force = True
            target["src_path"] = str(self.root / "src/lib.rs")
            with self.assertRaisesRegex(ValueError, "integration executable"):
                v.build(args)

    def test_shared_target_cannot_pass(self):
        args = argparse.Namespace(root=str(self.root), out=str(self.root / 'target/out'),
                                  target_dir=str(self.root.parent / 'shared'), data=str(self.root / 'missing'))
        with self.assertRaisesRegex(ValueError, 'shared writable targets'):
            v.build(args)

    def compile_identity(self, **changes):
        options = dict(root=self.root, profile='release', kind='test', target_dir=self.root / 'target/build',
                       features=['real-data-tests'], data=self.root / 'absent-data', fixtures=[],
                       jobs=1, threads=1, rayon=8)
        options.update(changes)
        with patch.object(v, 'tool_identity', return_value={'rustc': 'pinned'}), \
             patch.object(v, 'external_config', return_value=[]):
            return v.request_identity(**options)[0]

    def test_runtime_inputs_do_not_invalidate_compilation(self):
        original = self.compile_identity()
        changed = self.compile_identity(data=self.root / 'other-data', fixtures=['other-save'],
                                        jobs=3, threads=4, rayon=2)
        self.assertEqual(original, changed)
        with patch.dict(os.environ, {'RAYON_NUM_THREADS': '2', 'AOWW_DATA_DIR': 'another-install',
                                    'AOWW_LEGACY_SAVE': 'different-save', 'CARGO_BUILD_JOBS': '2'}):
            self.assertEqual(original, self.compile_identity())
        self.assertNotEqual(original, self.compile_identity(profile='iterate'))
        self.assertNotEqual(original, self.compile_identity(features=[]))
        with self.assertRaisesRegex(ValueError, 'Unknown or ambiguous local package'):
            self.compile_identity(package='absent-package')

    def test_leaf_compilation_covers_shared_sources_and_local_dependencies(self):
        for name, code in (
            ('crates/leaf/Cargo.toml', '[package]\nname="leaf"\nversion="0.1.0"\n[dependencies]\nparser={path="../parser"}\n'),
            ('crates/leaf/src/lib.rs', '#[path="../../../src/shared.rs"] pub mod shared;'),
            ('crates/parser/Cargo.toml', '[package]\nname="parser"\nversion="0.1.0"\n'),
            ('crates/parser/src/lib.rs', 'pub fn parse() {}'),
            ('src/shared.rs', 'pub fn rule() {}'),
        ):
            p = self.root / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(code, encoding='utf-8')
        original = self.compile_identity(package='leaf')
        (self.root / 'src/main.rs').write_text('unrelated world edit')
        self.assertEqual(original, self.compile_identity(package='leaf'))
        (self.root / 'crates/parser/src/lib.rs').write_text('pub fn parse() { panic!() }')
        self.assertNotEqual(original, self.compile_identity(package='leaf'))
        before = self.compile_identity(package='leaf')
        (self.root / 'src/shared.rs').write_text('pub fn rule() { panic!() }')
        self.assertNotEqual(before, self.compile_identity(package='leaf'))

    def test_reported_features_include_local_implications_but_not_dependency_flags(self):
        (self.root / 'Cargo.toml').write_text('[package]\nname="aoww"\nversion="0.1.0"\n[features]\ngui=["app","dep:wgpu"]\napp=["dep:png"]\nreal-data-tests=["parser/real-data-tests"]\n')
        self.assertEqual(v.resolved_package_features(self.root, 'aoww', ['gui','real-data-tests']),
                         ['app','gui','real-data-tests'])

    def test_acceptance_scripts_affect_runs_but_not_compilation(self):
        original = self.compile_identity()
        (self.root / 'scripts/accept.txt').write_text('changed acceptance')
        self.assertEqual(original, self.compile_identity())
        (self.root / 'src/gpu/test.wgsl').write_text('changed embedded shader')
        self.assertNotEqual(original, self.compile_identity())

    def test_literal_embedded_resource_and_env_are_compilation_inputs(self):
        source = self.root / 'src/main.rs'
        source.write_text('include_bytes!("../assets/font.bin"); option_env!("AOWW_BUILD_TAG");')
        original = self.compile_identity()
        (self.root / 'assets/font.bin').write_bytes(b'changed font')
        self.assertNotEqual(original, self.compile_identity())
        with patch.dict(os.environ, {'AOWW_BUILD_TAG': 'new'}):
            self.assertNotEqual(self.compile_identity(), original)


class PackageCompilationClosure(unittest.TestCase):
    setUp = InputsAndReceipts.setUp
    compile_identity = InputsAndReceipts.compile_identity

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding='utf-8')
        return path

    def leaf(self, extra='', code='pub fn rule() {}'):
        self.write('crates/leaf/Cargo.toml', '[package]\nname="leaf"\nversion="0.1.0"\n' + extra)
        return self.write('crates/leaf/src/lib.rs', code)

    def test_path_comments_attributes_and_inline_decoys_keep_all_owned_rust(self):
        lib = self.leaf(code='#[path="actual.rs"]\n/// doc comment\n/* ordinary /* nested */ comment */\n#[cfg(test)]\npub mod picked;\nmod inline { mod child; }')
        paths = [self.write('crates/leaf/src/' + name, 'pub fn rule() {}')
                 for name in ('actual.rs', 'picked.rs', 'inline/child.rs', 'child.rs', 'orphan.rs')]
        before = self.compile_identity(package='leaf')
        (self.root / 'src/main.rs').write_text('unrelated App edit', encoding='utf-8')
        self.assertEqual(before, self.compile_identity(package='leaf'))
        for path in [lib, *paths]:
            with self.subTest(path=path):
                old = path.read_bytes()
                path.write_bytes(old + b'\n// edited')
                self.assertNotEqual(before, self.compile_identity(package='leaf'))
                path.write_bytes(old)

    def test_real_checkout_inputs_can_be_captured(self):
        # Synthetic roots cannot notice that this checkout's own layout or config is refused.
        root = Path(__file__).resolve().parents[1]
        for package in ('aoww', 'aoww-core', 'aoww-query'):
            with self.subTest(package=package):
                self.assertTrue(v.compilation_manifest(root, package)['files'])

    def test_path_attribute_inside_an_inline_module_keeps_its_deeper_target(self):
        # rustc resolves this from src/wrappers/outer, one level deeper than the file.
        self.leaf(code='mod wrappers;')
        self.write('crates/leaf/src/wrappers.rs', 'pub mod outer {\n#[path="../../land/rule.rs"]\nmod tests;\n}')
        target = self.write('crates/leaf/src/land/rule.rs', 'pub fn rule() {}')
        before = self.compile_identity(package='leaf')
        target.write_bytes(target.read_bytes() + b'\n// changed')
        self.assertNotEqual(before, self.compile_identity(package='leaf'))
        target.unlink()
        with self.assertRaisesRegex(ValueError, 'Missing captured Rust input'):
            self.compile_identity(package='leaf')

    def test_local_cargo_config_with_a_byte_order_mark_is_read_like_cargo_reads_it(self):
        self.leaf()
        local = self.write('.cargo/config.local.toml', '')
        # An absolute path on this platform, so the value is returned as written rather than joined to the root.
        outside = 'D:/outside' if os.name == 'nt' else '/outside'
        local.write_bytes(b'\xef\xbb\xbf[build]\nbuild-dir="' + outside.encode() + b'"\n')
        self.compile_identity(package='leaf')
        self.assertEqual(outside, v.build_paths.local_build_dir(self.root).replace('\\', '/'))
        for broken in ('[build]\nbuild-dir=5\n', 'build=1\n'):
            with self.subTest(config=broken):
                local.write_text(broken, encoding='utf-8')
                with self.assertRaisesRegex(ValueError, 'build-dir'):
                    v.build_paths.local_build_dir(self.root)

    def test_tracked_cargo_config_with_its_optional_local_include_is_accepted(self):
        self.leaf()
        tracked = (Path(__file__).resolve().parents[1] / '.cargo' / 'config.toml').read_text(encoding='utf-8')
        self.write('.cargo/config.toml', tracked)
        without_local = self.compile_identity(package='leaf')
        local = self.write('.cargo/config.local.toml', '[build]\nbuild-dir="D:/outside"\n')
        with_local = self.compile_identity(package='leaf')
        self.assertNotEqual(without_local, with_local)
        for config in ('paths=["x"]\n', 'include=["other.toml"]\n', '[source.crates-io]\nreplace-with="vendor"\n'):
            with self.subTest(local=config):
                local.write_text(config, encoding='utf-8')
                with self.assertRaisesRegex(ValueError, 'Unsupported captured Cargo source override'):
                    self.compile_identity(package='leaf')

    def test_registry_target_and_all_local_dependency_tables_are_covered(self):
        sections, files = [], []
        for index, table in enumerate(('dependencies', 'dev-dependencies', 'build-dependencies',
                "target.'cfg(windows)'.dependencies", "target.'cfg(windows)'.dev-dependencies", "target.'cfg(windows)'.build-dependencies")):
            sections.append('[' + table + ']\ndep' + str(index) + '={path="../dep' + str(index) + '"}\n')
            self.write('crates/dep' + str(index) + '/Cargo.toml', '[package]\nname="dep' + str(index) + '"\nversion="0.1.0"\n')
            files.append(self.write('crates/dep' + str(index) + '/src/lib.rs', 'pub fn dependency() {}'))
        sections.append('[target.\'cfg(unix)\'.dependencies]\nregistry-only="1"\n')
        self.leaf(''.join(sections))
        before = self.compile_identity(package='leaf')
        (self.root / 'src/main.rs').write_text('unrelated App edit', encoding='utf-8')
        self.assertEqual(before, self.compile_identity(package='leaf'))
        for path in files:
            with self.subTest(dependency=path):
                old = path.read_bytes(); path.write_bytes(old + b'\n// changed')
                self.assertNotEqual(before, self.compile_identity(package='leaf'))
                path.write_bytes(old)

    def test_workspace_inherited_target_alias_resolves_from_workspace_root(self):
        self.write('Cargo.toml', '[package]\nname="aoww"\nversion="0.1.0"\n[workspace]\nmembers=["crates/*"]\n[workspace.dependencies]\nrenamed={package="backend-name",path="crates/backend"}\n')
        self.leaf('[target.\'cfg(windows)\'.dev-dependencies]\nrenamed={workspace=true}\n')
        self.write('crates/backend/Cargo.toml', '[package]\nname="backend-name"\nversion="0.1.0"\n')
        backend = self.write('crates/backend/src/lib.rs', 'pub fn dependency() {}')
        before = self.compile_identity(package='leaf')
        (self.root / 'src/main.rs').write_text('App edit', encoding='utf-8')
        self.assertEqual(before, self.compile_identity(package='leaf'))
        backend.write_text('pub fn changed() {}', encoding='utf-8')
        self.assertNotEqual(before, self.compile_identity(package='leaf'))
        # An unresolved inherited alias must widen, never silently drop its edge.
        self.leaf('[dependencies]\nunknown={workspace=true}\n')
        before = self.compile_identity(package='leaf')
        (self.root / 'scripts/accept.txt').write_text('changed acceptance', encoding='utf-8')
        self.assertNotEqual(before, self.compile_identity(package='leaf'))

    def test_cross_directory_shared_and_literal_source_and_resource_inputs(self):
        self.leaf(code='#[path="../../../src/shared.rs"]\n#[cfg(test)]\npub mod shared;\ninclude!("parts.inc");\nconst DATA: &str = include_str!("payload.txt");')
        shared = self.write('src/shared.rs', 'pub fn shared() {}\nconst FONT: &[u8] = include_bytes!("../assets/font.bin");')
        part = self.write('crates/leaf/src/parts.inc', 'pub fn part() {}')
        payload = self.write('crates/leaf/src/payload.txt', 'payload')
        before = self.compile_identity(package='leaf')
        (self.root / 'src/main.rs').write_text('unrelated App edit', encoding='utf-8')
        self.assertEqual(before, self.compile_identity(package='leaf'))
        for path in (shared, part, payload, self.root / 'assets/font.bin'):
            with self.subTest(input=path):
                old = path.read_bytes(); path.write_bytes(old + b' changed')
                self.assertNotEqual(before, self.compile_identity(package='leaf'))
                path.write_bytes(old)
        self.write('src/shared/nested.rs', 'pub fn nested() {}')
        nested = self.write('src/shared/child.rs', 'pub fn child() {}')
        for declaration in ('mod nested;', 'mod r#child;'):
            with self.subTest(declaration=declaration):
                shared.write_text(declaration, encoding='utf-8')
                before = self.compile_identity(package='leaf')
                old = nested.read_bytes(); nested.write_bytes(old + b'\n// child changed')
                self.assertNotEqual(before, self.compile_identity(package='leaf'), 'external raw-ident module child remains an input')
                nested.write_bytes(old)
                (self.root / 'scripts/accept.txt').write_text(declaration, encoding='utf-8')
                self.assertNotEqual(before, self.compile_identity(package='leaf'), 'unknown external module layout keeps all captured files')

    def test_custom_and_default_build_scripts_keep_all_captured_inputs(self):
        for build in ('build.rs', 'generate.rs'):
            with self.subTest(build=build):
                self.leaf()
                manifest = self.root / 'crates/leaf/Cargo.toml'
                if build != 'build.rs':
                    manifest.write_text(manifest.read_text(encoding='utf-8') + 'build="generate.rs"\n', encoding='utf-8')
                script = self.write('crates/leaf/' + build, 'fn main() {}')
                binary = self.root / 'assets/font.bin'
                before = self.compile_identity(package='leaf')
                old = binary.read_bytes(); binary.write_bytes(old + b' changed')
                self.assertNotEqual(before, self.compile_identity(package='leaf'))
                binary.write_bytes(old); script.unlink()

    def test_unknown_computed_raw_and_escaped_rust_inputs_are_rejected(self):
        sources = [
            'include!(concat!("parts", ".inc"));', 'include_str!(env!("PAYLOAD"));',
            'include_bytes!(r"payload.bin");', 'include!("escaped\\x2einc");',
            '#[path=r"actual.rs"] mod picked;', '#[path="escaped\\x2ers"] mod picked;',
            '#[cfg_attr(test, path="actual.rs")] mod picked;',
        ]
        self.write('crates/leaf/src/actual.rs', 'pub fn actual() {}')
        self.write('crates/leaf/src/payload.bin', 'pub fn payload() {}')
        for macro in ('include', 'include_str', 'include_bytes'):
            for opening, closing in (('{', '}'), ('[', ']')):
                sources.append(macro + '! ' + opening + ' "payload.bin" ' + closing + ';')
        for source in sources:
            with self.subTest(source=source):
                self.leaf(code=source)
                with self.assertRaises(ValueError):
                    self.compile_identity(package='leaf')

    def test_missing_and_external_literal_inputs_cannot_narrow(self):
        for source in ('#[path="absent.rs"] mod absent;', 'include!("absent.inc");',
                       'include!("../../../../outside.inc");', '#[path="../../../../outside.rs"] mod outside;'):
            with self.subTest(source=source):
                self.leaf(code=source)
                with self.assertRaises(ValueError):
                    self.compile_identity(package='leaf')

    def test_comments_and_strings_are_not_inputs_and_global_guards_remain(self):
        self.leaf(code='// include!("missing.inc")\n/* #[path="missing.rs"] /* nested */ */\nconst TEXT: &str = r#"include_bytes!("missing.bin")"#;\nconst TAG: Option<&str> = option_env!("AOWW_CLOSURE_TAG");')
        self.write('crates/leaf/src/missing.bin', 'captured false-positive literal for the global source guard')
        sdk = self.write('sdk.bin', 'SDK input')
        snapshot = v.source_manifest(self.root); original_snapshot = copy.deepcopy(snapshot)
        compiled = v.compilation_manifest(self.root, 'leaf', _source_snapshot=snapshot)
        self.assertNotIn('crates/leaf/src/missing.bin', [row[0] for row in compiled['files']])
        self.assertEqual(snapshot, original_snapshot)
        before = self.compile_identity(package='leaf', compile_inputs=[sdk])
        sdk.write_text('new SDK input', encoding='utf-8')
        self.assertNotEqual(before, self.compile_identity(package='leaf', compile_inputs=[sdk]))
        before = self.compile_identity(package='leaf')
        with patch.dict(os.environ, {'AOWW_CLOSURE_TAG': 'new'}):
            self.assertNotEqual(before, self.compile_identity(package='leaf'))
        (self.root / 'src/gpu/test.wgsl').write_text('changed global shader', encoding='utf-8')
        self.assertNotEqual(before, self.compile_identity(package='leaf'))
        if os.name == 'nt':
            config = self.write('.CARGO/CONFIG.TOML', '[build]\njobs=2\n')
            before = self.compile_identity(package='leaf')
            config.write_text('[build]\njobs=3\n', encoding='utf-8')
            self.assertNotEqual(before, self.compile_identity(package='leaf'), 'Windows case variants remain global compilation config inputs')

    def test_explicit_cargo_shared_source_and_external_boundaries(self):
        self.leaf('[lib]\npath="../../src/shared.rs"\n')
        shared = self.write('src/shared.rs', 'pub fn shared() {}')
        before = self.compile_identity(package='leaf')
        (self.root / 'src/main.rs').write_text('unrelated App edit', encoding='utf-8')
        self.assertEqual(before, self.compile_identity(package='leaf'))
        shared.write_text('pub fn changed() {}', encoding='utf-8')
        self.assertNotEqual(before, self.compile_identity(package='leaf'))
        for config in ('[lib]\npath="../../../outside.rs"\n',
                       'build="../../../outside.rs"\n', 'workspace="../../../outside"\n'):
            with self.subTest(config=config):
                self.leaf(config)
                with self.assertRaises(ValueError):
                    self.compile_identity(package='leaf')

    def test_uncaptured_local_manifests_cannot_hide_behind_a_wide_snapshot(self):
        hidden = self.write('target/hidden/Cargo.toml', '[package]\nname="hidden"\nversion="0.1.0"\n')
        self.write('target/hidden/src/lib.rs', 'pub fn hidden() {}')
        self.leaf('[dependencies]\nhidden={path="../../target/hidden"}\n')
        with self.assertRaisesRegex(ValueError, 'captured local Cargo manifest'):
            self.compile_identity(package='leaf')
        hidden.unlink()
        with self.assertRaisesRegex(ValueError, 'captured local Cargo manifest'):
            self.compile_identity(package='leaf')

    def test_wide_build_and_shared_layout_still_validate_rust_inputs(self):
        shared = self.write('src/shared.rs', 'mod nested;\ninclude!(concat!("hidden", ".inc"));')
        self.write('src/shared/nested.rs', 'pub fn nested() {}')
        self.leaf(code='#[path="../../../src/shared.rs"] mod shared;')
        with self.assertRaisesRegex(ValueError, 'Unsupported Rust include'):
            self.compile_identity(package='leaf')
        shared.write_text('pub fn shared() {}', encoding='utf-8')
        self.leaf('build="generate.inc"\n')
        script = self.write('crates/leaf/generate.inc', 'fn main() { include!(concat!("hidden", ".inc")); }')
        with self.assertRaisesRegex(ValueError, 'Unsupported Rust include'):
            self.compile_identity(package='leaf')
        script.write_text('fn main() { include!("../../../../outside.rs"); }', encoding='utf-8')
        with self.assertRaisesRegex(ValueError, 'External Rust input'):
            self.compile_identity(package='leaf')

    def test_path_decoys_cannot_cover_excluded_or_missing_lexical_inputs(self):
        self.write('target/hidden.rs', 'pub fn hidden() {}')
        self.write('crates/leaf/src/hidden.rs', 'pub fn decoy() {}')
        for path in ('../../../target/hidden.rs', 'missing/hidden.rs'):
            with self.subTest(path=path):
                self.leaf(code='#[path="' + path + '"] mod hidden;')
                with self.assertRaisesRegex(ValueError, 'Missing captured Rust input'):
                    self.compile_identity(package='leaf')

    def test_manifest_overrides_widen_but_config_overrides_reject(self):
        self.leaf('[dependencies]\nregistry="1"\n')
        self.write('crates/patched/Cargo.toml', '[package]\nname="registry"\nversion="1.0.0"\n')
        rust = self.write('crates/patched/src/lib.rs', 'pub fn patched() {}')
        root_manifest = (self.root / 'Cargo.toml').read_text(encoding='utf-8')
        for table in ('[patch.crates-io]\nregistry={path="crates/patched"}\n',
                      '[replace]\n"registry:1.0.0"={path="crates/patched"}\n'):
            with self.subTest(table=table):
                self.write('Cargo.toml', root_manifest + table)
                before = self.compile_identity(package='leaf')
                old = rust.read_bytes(); rust.write_bytes(old + b'\n// changed replacement')
                self.assertNotEqual(before, self.compile_identity(package='leaf'))
                rust.write_bytes(old)
        self.write('Cargo.toml', root_manifest)
        self.write('target/hidden/Cargo.toml', '[package]\nname="registry"\nversion="1.0.0"\n')
        self.write('target/hidden/src/lib.rs', 'pub fn excluded() {}')
        configs = ['paths=["crates/patched"]\n', '[source.crates-io]\nreplace-with="vendor"\n',
                   'include=["other.toml"]\n', '[patch.crates-io]\nregistry={path="crates/patched"}\n',
                   '[replace]\n"registry:1.0.0"={path="crates/patched"}\n']
        for directory in (self.root / 'target/hidden', self.root.parent / 'outside-patched'):
            configs.extend(('paths=' + json.dumps([str(directory)]) + '\n',
                            '[source.vendor]\ndirectory=' + json.dumps(str(directory)) + '\n'))
        names = ['.cargo/config', '.cargo/config.toml']
        if os.name == 'nt':
            names = ['.CARGO/CONFIG.TOML', '.CARGO/CONFIG', *names]
        for name in names:
            for config in configs:
                with self.subTest(file=name, config=config):
                    path = self.write(name, config)
                    with self.assertRaisesRegex(ValueError, 'Unsupported captured Cargo source override'):
                        self.compile_identity(package='leaf')
                    path.unlink()


class FeatureFixture:
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.manifest = self.root / 'Cargo.toml'
        self.manifest.write_text('''[package]
name="probe"
version="0.1.0"
[workspace]
members=["crates/dep-real","crates/hidden-real","crates/dep-shadow"]
[workspace.dependencies]
shared={package="dep-real",path="crates/dep-real"}
[dependencies]
alias={package="dep-real",path="crates/dep-real",optional=true}
hidden={package="hidden-real",path="crates/hidden-real",optional=true}
[features]
base=[]
gui=["base","dep:hidden"]
native=["alias/native"]
weak=["alias?/native"]
cycle_a=["cycle_b"]
cycle_b=["cycle_a"]
''', encoding='utf-8')
        for name in ('dep-real','hidden-real','dep-shadow'):
            path = self.root / 'crates' / name / 'Cargo.toml'
            path.parent.mkdir(parents=True)
            path.write_text(f'[package]\nname="{name}"\nversion="0.1.0"\n[features]\nnative=[]\n', encoding='utf-8')


class LocalFeatureClosure(FeatureFixture, unittest.TestCase):
    def test_local_and_self_qualified_flags_expand_without_dependency_cfgs(self):
        self.assertEqual(v.resolved_package_features(self.root,'probe',['gui']), ['base','gui'])
        self.assertEqual(v.resolved_package_features(self.root,'probe','probe/gui, alias/native'), ['alias','base','gui'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['native']), ['alias','native'])

    def test_implicit_optional_suppression_weak_and_explicit_same_name(self):
        self.assertEqual(v.resolved_package_features(self.root,'probe',['alias']), ['alias'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['alias/native']), ['alias'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['weak']), ['weak'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['gui']), ['base','gui'])
        with self.assertRaises(ValueError):
            v.resolved_package_features(self.root,'probe',['hidden'])
        original=self.manifest.read_text(encoding='utf-8')
        for definition in ('alias=["base"]','alias=["base","dep:alias"]'):
            with self.subTest(definition=definition):
                self.manifest.write_text(original+definition+'\n',encoding='utf-8')
                self.assertEqual(v.resolved_package_features(self.root,'probe',['alias/native']), ['alias','base'])
                self.assertEqual(v.resolved_package_features(self.root,'probe',['alias']), ['alias','base'])
                self.assertEqual(v.resolved_package_features(self.root,'probe',['weak']), ['weak'])
                self.assertEqual(v.resolved_package_features(self.root,'probe',['hidden/native']), [])

    def test_dependency_alias_wins_over_selected_package_qualifier_and_manifest_edges(self):
        text=self.manifest.read_text(encoding='utf-8')
        text=text.replace('[features]', 'probe={package="dep-shadow",path="crates/dep-shadow",optional=true}\n[features]')
        text+='manifest_dependency=["probe/native"]\n'
        self.manifest.write_text(text,encoding='utf-8')
        self.assertEqual(v.resolved_package_features(self.root,'probe',['probe/native']), ['probe'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['manifest_dependency']), ['manifest_dependency','probe'])
        # An explicit same-name feature still expands when a strong dependency edge enables it.
        with self.manifest.open('a',encoding='utf-8') as f: f.write('probe=["base","dep:probe"]\n')
        self.assertEqual(v.resolved_package_features(self.root,'probe',['probe/native']), ['base','probe'])

    def test_nonoptional_dependency_edges_do_not_enable_same_name_local_features(self):
        text=self.manifest.read_text(encoding='utf-8').replace(
            'alias={package="dep-real",path="crates/dep-real",optional=true}',
            'alias={package="dep-real",path="crates/dep-real"}')
        text+='alias=["base"]\n'
        self.manifest.write_text(text,encoding='utf-8')
        self.assertEqual(v.resolved_package_features(self.root,'probe',['alias/native']), [])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['native']), ['native'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['alias']), ['alias','base'])
        text=text.replace('[features]', 'probe={package="dep-shadow",path="crates/dep-shadow"}\n[features]')
        text+='probe=["base"]\n'
        self.manifest.write_text(text,encoding='utf-8')
        self.assertEqual(v.resolved_package_features(self.root,'probe',['probe/native']), [])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['probe']), ['base','probe'])

    def test_workspace_dependency_alias_uses_alias_not_package_name(self):
        text = self.manifest.read_text(encoding='utf-8')
        text = text.replace('alias={package="dep-real",path="crates/dep-real",optional=true}', 'shared={workspace=true,optional=true}')
        text = text.replace('alias/native','shared/native').replace('alias?/native','shared?/native')
        self.manifest.write_text(text,encoding='utf-8')
        self.assertEqual(v.resolved_package_features(self.root,'probe',['shared/native']), ['shared'])
        self.assertEqual(v.resolved_package_features(self.root,'probe',['weak']), ['weak'])
        with self.assertRaises(ValueError):
            v.resolved_package_features(self.root,'probe',['dep-real'])

    def test_local_cycles_terminate_and_unknown_names_fail(self):
        self.assertEqual(v.resolved_package_features(self.root,'probe',['cycle_a','cycle_a']), ['cycle_a','cycle_b'])
        for name in ('typo','probe/typo'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                v.resolved_package_features(self.root,'probe',[name])


class RuntimeFeaturePolicy(FeatureFixture, unittest.TestCase):
    def setUp(self):
        FeatureFixture.setUp(self)
        with self.manifest.open("a", encoding="utf-8") as stream:
            stream.write('real-data-tests=[]\nslow-tests=["real-data-tests"]\ndisplay=["gui"]\n')
        for name in ("dep-real", "hidden-real", "dep-shadow"):
            with (self.root / "crates" / name / "Cargo.toml").open("a", encoding="utf-8") as stream:
                stream.write('real-data-tests=[]\ngui=[]\n')
        self.args = argparse.Namespace(data=None, fixture=[], test_threads=1, rayon_threads=8,
            filter=["tests::"], repeat=1, expected_passed=1, expected_ignored=0, timeout=10, data_scope="full")

    def receipt(self, requested, cargo=True):
        row = {"key": "build", "identity": {"package": "probe", "kind": "test", "features": v._feature_tokens(requested)},
               "artifact": {"sha256": "binary"}}
        if cargo:
            row["artifact"]["cargo"] = {"features": v.resolved_package_features(self.root, "probe", requested)}
        return row

    def test_native_requirement_uses_local_closure_for_raw_and_qualified_requests(self):
        for requested in ("real-data-tests", "gui,real-data-tests", "gui real-data-tests",
                          "probe/real-data-tests", "slow-tests", "probe/slow-tests"):
            for cargo in (False, True):
                with self.subTest(requested=requested, cargo=cargo):
                    with self.assertRaisesRegex(ValueError, "real-data-tests requires --data"):
                        v.execution_identity(self.root, self.receipt(requested, cargo), self.args, _source_snapshot={})
        data = self.root / "native"
        (data / "map").mkdir(parents=True)
        (data / "map/definition.csv").write_text("native fixture")
        self.args.data = str(data)
        _, _, env = v.execution_identity(self.root, self.receipt("probe/real-data-tests"), self.args, _source_snapshot={})
        self.assertEqual(str(data), env["AOWW_DATA_DIR"])
        self.assertEqual("1", env["AOWW_REQUIRE_DATA"])

    def test_run_without_data_inherits_neither_a_data_directory_nor_a_pack_name(self):
        inherited = {"AOWW_DATA_DIR": "real-install", "AOWW_PACK": "open_map_1936", "AOWW_PACKS_DIR": "packs",
                     "AOWW_REQUIRE_DATA": "1"}
        with patch.dict(os.environ, inherited):
            _, _, env = v.execution_identity(self.root, self.receipt("", False), self.args,
                                             _source_snapshot={})
        for name in inherited:
            self.assertNotIn(name, env)

    def test_gui_scope_uses_implied_and_qualified_root_cfgs(self):
        self.args.data_scope = "simulation"
        for requested in ("gui", "probe/gui", "display"):
            for cargo in (False, True):
                with self.subTest(requested=requested, cargo=cargo):
                    with self.assertRaisesRegex(ValueError, "App/GUI artifacts require full data scope"):
                        v.execution_identity(self.root, self.receipt(requested, cargo), self.args, _source_snapshot={})

    def test_dependency_and_dev_alias_suffixes_never_become_root_cfgs(self):
        with self.manifest.open("a", encoding="utf-8") as stream:
            stream.write('[dev-dependencies]\nprobe={package="dep-shadow",path="crates/dep-shadow"}\n')
        self.args.data_scope = "simulation"
        for requested in ("alias/real-data-tests", "probe/real-data-tests", "probe/gui", "external/real-data-tests"):
            for cargo in (False, True):
                with self.subTest(requested=requested, cargo=cargo):
                    identity, _, env = v.execution_identity(self.root, self.receipt(requested, cargo), self.args, _source_snapshot={})
                    self.assertIsNone(identity["inputs"]["data"])
                    self.assertNotIn("AOWW_REQUIRE_DATA", env)
        # Unknown external flags are Cargo preflight's responsibility; this does
        # not claim they compile, only that a suffix is never a local cfg.

    def test_malformed_or_mismatched_cargo_feature_evidence_fails_closed(self):
        for cargo in (None, False, []):
            with self.subTest(cargo=cargo):
                receipt = self.receipt("probe/real-data-tests")
                receipt["artifact"]["cargo"] = cargo
                with self.assertRaisesRegex(ValueError, "Cargo artifact local features"):
                    v.execution_identity(self.root, receipt, self.args, _source_snapshot={})
        for actual in (None, "real-data-tests", [False], ["real-data-tests", "real-data-tests"], [], ["external/real-data-tests"]):
            with self.subTest(actual=actual):
                receipt = self.receipt("probe/real-data-tests")
                receipt["artifact"]["cargo"]["features"] = actual
                with patch.object(v, "manifest") as hashing, self.assertRaisesRegex(ValueError, "Cargo artifact local features"):
                    v.execution_identity(self.root, receipt, self.args, _source_snapshot={})
                hashing.assert_not_called()


class FeaturePreflightProcesses(FeatureFixture, unittest.TestCase):
    # Inherit fixture setup only; each dedicated test exercises real preflight with measured mocked.
    def invoke(self, out, *, kind='test', requested='gui', result=None, error=None):
        result = {'state':'PASS','exit_code':0} if result is None else result
        def measured(command, cwd, folder, name, **kwargs):
            folder = Path(folder); folder.mkdir(parents=True,exist_ok=True)
            (folder/(name+'.stdout.log')).write_text('probe v0.1.0; not a feature cfg oracle\n',encoding='utf-8')
            (folder/(name+'.stderr.log')).write_text('controlled raw diagnostic\n',encoding='utf-8')
            v.write_json(folder/(name+'.process.json'),result)
            if error: raise error
            return result
        with patch.object(v,'measured',side_effect=measured) as process:
            value = v.preflight_features(self.root,'probe',requested,kind,out,17)
        return value, process

    def test_preflight_routes_graph_kind_and_preserves_raw_receipt(self):
        for kind, edges in (('bin','normal,build'),('test','normal,build,dev')):
            with self.subTest(kind=kind):
                out = self.root / kind
                expected, process = self.invoke(out,kind=kind,requested='probe/gui,alias/native')
                self.assertEqual(expected,['alias','base','gui'])
                process.assert_called_once()
                command = process.call_args.args[0]
                self.assertEqual(command[:4],['cargo','tree','-p','probe'])
                for flag in ('--locked','--offline','--no-default-features'): self.assertIn(flag,command)
                self.assertEqual(command[command.index('--edges')+1],edges)
                self.assertEqual(command[command.index('--features')+1],'probe/gui,alias/native')
                self.assertEqual(process.call_args.kwargs['timeout'],17)
                receipt=json.loads((out/'feature-preflight-receipt.json').read_text(encoding='utf-8'))
                self.assertEqual((receipt['state'],receipt['package'],receipt['kind']),('PASS','probe',kind))
                self.assertEqual(receipt['requested'],['probe/gui','alias/native'])
                self.assertEqual(receipt['expected_features'],expected)
                self.assertEqual(receipt['process'],{'state':'PASS','exit_code':0})
                self.assertTrue((out/'feature-preflight.stderr.log').is_file())

    def test_fail_timeout_and_missing_exit_keep_failure_evidence(self):
        cases=[({'state':'FAIL','exit_code':1},None),({'state':'PASS'},None),
               ({'state':'PASS','exit_code':None},None),({'state':'FAIL','exit_code':0},None),
               ({'state':'FAIL','exit_code':None},TimeoutError('deadline')),
               ({'state':'FAIL','exit_code':None},subprocess.TimeoutExpired('cargo tree',17))]
        for index,(result,error) in enumerate(cases):
            with self.subTest(result=result,error=error):
                out=self.root/f'bad-{index}'
                with self.assertRaises(ValueError): self.invoke(out,result=result,error=error)
                receipt=json.loads((out/'feature-preflight-receipt.json').read_text(encoding='utf-8'))
                self.assertEqual(receipt['state'],'FAIL')
                self.assertEqual(receipt['process'],result)
                self.assertIn('error',receipt)
                self.assertEqual((out/'feature-preflight.stderr.log').read_text(encoding='utf-8'),'controlled raw diagnostic\n')
                self.assertEqual(json.loads((out/'feature-preflight.process.json').read_text(encoding='utf-8')),result)

    def test_unknown_local_feature_leaves_receipt_without_cargo(self):
        out=self.root/'unknown'
        with patch.object(v,'measured') as measured, self.assertRaises(ValueError):
            v.preflight_features(self.root,'probe',['typo'],'bin',out,17)
        measured.assert_not_called()
        receipt=json.loads((out/'feature-preflight-receipt.json').read_text(encoding='utf-8'))
        self.assertEqual(receipt['state'],'FAIL');self.assertIn('typo',receipt['error'])

    def test_standalone_build_refuses_before_identity_or_compilation(self):
        args=argparse.Namespace(root=str(self.root),out=str(self.root/'target/build-out'),resources=str(self.root/'locks'),
            queue_timeout=1,timeout=17,target_dir=str(self.root/'target'),package='probe',features='typo',kind='bin')
        with patch.object(v,'heavy_lane',return_value=nullcontext()), patch.object(v,'request_identity') as identity, \
                patch.object(v,'measured') as measured, self.assertRaises(ValueError):
            v.build(args)
        identity.assert_not_called();measured.assert_not_called()
        receipt=Path(args.out)/'feature-preflight/feature-preflight-receipt.json'
        self.assertEqual(json.loads(receipt.read_text(encoding='utf-8'))['state'],'FAIL')
        self.assertFalse((Path(args.out)/'build.stdout.log').exists())


class SerenaCacheInputs(unittest.TestCase):
    """Only known derived noise is omitted; explicit inputs stay authoritative."""
    def setUp(self):
        InputsAndReceipts.setUp(self)
        self.cache = self.root / '.serena/cache/rust'
        self.cache.mkdir(parents=True)
        self.names = ('document_symbols.pkl', 'raw_document_symbols.pkl')

    compile_identity = InputsAndReceipts.compile_identity

    def test_known_cache_add_rewrite_delete_never_changes_source_or_reads_cache(self):
        baseline = v.source_manifest(self.root)
        real_hash = v.file_hash
        with patch.object(vm, 'file_hash', wraps=real_hash) as hashed:
            for name in self.names:
                path = self.cache/name
                for content in (b'initial cache', b'new cache bytes'):
                    path.write_bytes(content)
                    self.assertEqual(baseline, v.source_manifest(self.root))
                path.unlink()
                self.assertEqual(baseline, v.source_manifest(self.root))
            self.assertFalse(any(Path(call.args[0]).name in self.names for call in hashed.call_args_list))

    def test_settings_unknown_cache_and_same_names_elsewhere_are_still_sources(self):
        for relative in ('.serena/project.yml', '.serena/project.local.yml', '.serena/cache/rust/new-cache.bin',
                         'future/.serena/cache/rust/document_symbols.pkl'):
            with self.subTest(relative=relative):
                path = self.root/relative
                path.parent.mkdir(parents=True,exist_ok=True)
                before = v.source_manifest(self.root)['sha256']
                path.write_bytes(b'new source')
                added = v.source_manifest(self.root)['sha256']
                self.assertNotEqual(before,added)
                path.write_bytes(b'changed source')
                self.assertNotEqual(added,v.source_manifest(self.root)['sha256'])

    def test_normal_and_raw_embedded_cache_literals_fail_closed(self):
        for name in self.names:
            for macro in ('include_str', 'include_bytes'):
                for quote in ('"{}"', 'r###"{}"###'):
                    with self.subTest(name=name,macro=macro,quote=quote):
                        (self.cache/name).write_bytes(b'cache')
                        value = quote.format('../.serena/cache/rust/'+name)
                        (self.root/'src/main.rs').write_text(macro+'!('+value+');')
                        with self.assertRaisesRegex(ValueError,'excluded derived cache'):
                            v.source_manifest(self.root)

    def test_module_and_include_cache_literals_fail_closed_even_with_ambiguous_inline_base(self):
        for name in self.names:
            for body in ('#[path = "../.serena/cache/rust/NAME"] mod cache;',
                         '#[path = r#"../.serena/cache/rust/NAME"#] mod cache;',
                         'include!(r"../.serena/cache/rust/NAME");',
                         'mod nested { #[path = "../../.serena/cache/rust/NAME"] mod cache; }',
                         'mod nested { #[path = "../.serena/cache/rust/../rust/NAME"] mod cache; }',
                         '#[path = "../.serena/cache/rust/\\x64ocument_symbols.pkl"] mod cache;'):
                with self.subTest(name=name,body=body):
                    (self.cache/name).write_bytes(b'pub fn value() {}')
                    (self.root/'src/main.rs').write_text(body.replace('NAME',name))
                    with self.assertRaisesRegex(ValueError,'excluded derived cache'):
                        v.compilation_manifest(self.root)

    def test_explicit_compile_inputs_and_fixture_snapshots_still_hash_cache_bytes(self):
        path = self.cache/self.names[0]
        path.write_bytes(b'first cache')
        compiled = self.compile_identity(compile_inputs=[path])
        runtime = v.manifest(self.cache)
        synthetic = copy.deepcopy(self.receipt)
        synthetic['identity']['features'] = []
        args = argparse.Namespace(data=None, fixture=[str(path)], test_threads=1, rayon_threads=8,
            filter=['tests::'], repeat=1, expected_passed=1, timeout=10)
        fixture = v.execution_identity(self.root, synthetic, args)[0]
        path.write_bytes(b'changed cache')
        self.assertNotEqual(compiled,self.compile_identity(compile_inputs=[path]))
        self.assertNotEqual(runtime['sha256'],v.manifest(self.cache)['sha256'])
        self.assertNotEqual(fixture,v.execution_identity(self.root, synthetic, args)[0])


class ArtifactPublication(unittest.TestCase):
    """Faults act at the builder copy/publish boundary; no Cargo or disk filling."""
    def setUp(self):
        InputsAndReceipts.setUp(self)
        self.args = argparse.Namespace(root=str(self.root), out=str(self.root/'target/out'),
            resources=str(self.root/'locks'), queue_timeout=1, timeout=10, profile='release', kind='test',
            target_dir=str(self.root/'target/build'), data=None, fixture=[], features='real-data-tests',
            jobs=1, test_threads=1, rayon_threads=8, force=False)
        self.build_identity = dict(self.identity, root=str(self.root), features=['real-data-tests'])
        self.archive_root = self.root/'target/validation/artifacts'
        self.cache = self.archive_root/v.digest(self.build_identity)
        self.final = self.cache/'test.exe'
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.stack.enter_context(patch.object(v, 'request_identity', return_value=(self.build_identity, {})))
        self.stack.enter_context(patch.object(v, 'resolved_package_features', return_value=['real-data-tests']))
        self.stack.enter_context(patch.object(v, 'preflight_features', return_value=['real-data-tests']))
        self.stack.enter_context(patch.object(v, 'measured', side_effect=self.fake_build))
        self.copy = shutil.copy2

    def fake_build(self, command, root, out, name, env=None, timeout=None):
        Path(out).mkdir(parents=True, exist_ok=True)
        event = dict(reason='compiler-artifact', executable=str(self.exe), features=['real-data-tests'],
            target=dict(src_path=str(self.root/'src/main.rs')), profile=dict(test=True))
        (Path(out)/'build.stdout.log').write_text(json.dumps(event)+'\n')
        return dict(state='PASS',duration_seconds=0.01)

    def read_build_receipt(self):
        return json.loads((Path(self.args.out)/'build-receipt.json').read_text())

    def failed_stage(self):
        row = self.read_build_receipt()
        self.assertEqual('FAIL', row['state'])
        stage = Path(row['archive_staging']['path'])
        self.assertEqual('FAILED', row['archive_staging']['state'])
        self.assertTrue(stage.is_file())
        self.assertFalse(self.final.exists())
        return stage

    def test_successful_preflight_still_rejects_extra_or_missing_actual_cfg(self):
        for features in ([],['real-data-tests','unexpected']):
            with self.subTest(features=features):
                def build(*args,**kwargs):
                    result=self.fake_build(*args,**kwargs)
                    path=Path(self.args.out)/'build.stdout.log'
                    event=json.loads(path.read_text(encoding='utf-8'));event['features']=features
                    path.write_text(json.dumps(event)+'\n',encoding='utf-8')
                    return result
                with patch.object(v,'measured',side_effect=build), self.assertRaisesRegex(ValueError,'unexpected features'):
                    v.build(self.args)
                self.assertEqual(self.read_build_receipt()['state'],'FAIL')
                self.assertFalse(self.final.exists())

    def test_reused_receipt_without_cargo_or_features_rebuilds(self):
        for expected in (['real-data-tests'],[]):
            self.args.features=','.join(expected)
            self.build_identity['features']=expected
            self.cache=self.archive_root/v.digest(self.build_identity)
            self.final=self.cache/'test.exe'
            def build(*args,**kwargs):
                result=self.fake_build(*args,**kwargs)
                path=Path(self.args.out)/'build.stdout.log'
                event=json.loads(path.read_text(encoding='utf-8'));event['features']=expected
                path.write_text(json.dumps(event)+'\n',encoding='utf-8')
                return result
            with patch.object(v,'preflight_features',return_value=expected), patch.object(v,'measured',side_effect=build) as measured:
                v.build(self.args)
                for missing in ('cargo','features'):
                    with self.subTest(expected=expected,missing=missing):
                        cached=json.loads((self.cache/'receipt.json').read_text(encoding='utf-8'))
                        if missing=='cargo': cached['artifact'].pop('cargo')
                        else: cached['artifact']['cargo'].pop('features')
                        v.write_json(self.cache/'receipt.json',cached);measured.reset_mock()
                        v.build(self.args)
                        measured.assert_called_once()
                        self.assertFalse(self.read_build_receipt()['reused'])
                        self.assertEqual(self.read_build_receipt()['artifact']['cargo']['features'],expected)

    def test_partial_enospc_preserves_diagnostics_and_same_key_retry_succeeds(self):
        def partial(source,destination):
            Path(destination).write_bytes(b'partial')
            raise OSError(28,'injected ENOSPC')
        with patch.object(v.shutil,'copy2',side_effect=partial), self.assertRaises(OSError):
            v.build(self.args)
        stage = self.failed_stage()
        self.assertEqual(b'partial',stage.read_bytes())
        self.args.out = str(self.root/'target/retry')
        v.build(self.args)
        self.assertEqual('PASS',self.read_build_receipt()['state'])
        self.assertEqual(self.exe.read_bytes(),self.final.read_bytes())
        self.assertEqual(b'partial',stage.read_bytes())
        self.assertFalse(Path(self.read_build_receipt()['archive_staging']['path']).exists())
        self.assertTrue(v.valid_receipt(self.read_build_receipt(),self.build_identity))

    def test_successful_copy_with_wrong_content_is_not_published(self):
        def wrong(source,destination):
            Path(destination).write_bytes(b'wrongbytes')
        with patch.object(v.shutil,'copy2',side_effect=wrong), self.assertRaisesRegex(ValueError,'content mismatch'):
            v.build(self.args)
        self.failed_stage()

    def test_source_change_after_copy_is_not_published(self):
        def changed(source,destination):
            self.copy(source,destination)
            Path(source).write_bytes(b'new output')
        with patch.object(v.shutil,'copy2',side_effect=changed), self.assertRaisesRegex(ValueError,'source changed'):
            v.build(self.args)
        self.failed_stage()

    def test_force_and_truncated_receipt_never_replace_sealed_different_bytes(self):
        v.build(self.args)
        sealed = self.final.read_bytes()
        self.exe.write_bytes(b'different output')
        for force,truncate in ((True,False),(False,True)):
            with self.subTest(force=force,truncate=truncate):
                self.args.force=force
                if truncate:(self.cache/'receipt.json').write_text('{')
                with self.assertRaisesRegex(ValueError,'immutable artifact'):
                    v.build(self.args)
                self.assertEqual(sealed,self.final.read_bytes())
                self.assertEqual('FAIL',self.read_build_receipt()['state'])

    def test_source_mutation_while_rechecking_existing_key_is_refused(self):
        v.build(self.args)
        sealed = self.final.read_bytes()
        self.args.force = True
        file_hash = v.file_hash
        def changed(path):
            digest = file_hash(path)
            if Path(path) == self.final:
                self.exe.write_bytes(b'changed while checking sealed key')
            return digest
        with patch.object(va, 'file_hash', side_effect=changed), self.assertRaisesRegex(ValueError, 'source changed'):
            v.build(self.args)
        self.assertEqual(self.final.read_bytes(), sealed)
        self.assertEqual(self.read_build_receipt()['state'], 'FAIL')

    def test_competing_publish_keeps_winner_and_failed_private_stage(self):
        publish = v._publish_archive
        def compete(stage,archived):
            archived.write_bytes(b'competitor')
            publish(stage,archived)
        with patch.object(va,'_publish_archive',side_effect=compete), self.assertRaises(FileExistsError):
            v.build(self.args)
        self.assertEqual(b'competitor',self.final.read_bytes())
        row=self.read_build_receipt()
        self.assertEqual('FAIL',row['state'])
        self.assertEqual(self.exe.read_bytes(),Path(row['archive_staging']['path']).read_bytes())

    def test_post_publish_cleanup_failure_keeps_complete_final_and_retry_passes(self):
        rmdir = Path.rmdir
        def fail_stage_cleanup(path):
            if path.name.startswith('.artifact-stage-'):
                raise OSError('injected post-publish cleanup failure')
            return rmdir(path)
        with patch.object(Path, 'rmdir', fail_stage_cleanup), self.assertRaisesRegex(OSError, 'post-publish'):
            v.build(self.args)
        row = self.read_build_receipt()
        self.assertEqual('FAIL', row['state'])
        self.assertEqual('FAILED', row['archive_staging']['state'])
        self.assertIs(True, row['archive_staging']['published'])
        self.assertEqual(str(self.final), row['archive_staging']['final_path'])
        sealed = self.final.read_bytes()
        self.assertEqual(self.exe.read_bytes(), sealed)
        self.assertFalse(Path(row['archive_staging']['path']).exists())
        self.args.out = str(self.root/'target/cleanup-retry')
        with patch.object(v.shutil, 'copy2', side_effect=AssertionError('sealed final must not be replaced')):
            v.build(self.args)
        self.assertEqual('PASS', self.read_build_receipt()['state'])
        self.assertEqual(sealed, self.final.read_bytes())
        self.assertTrue(v.valid_receipt(self.read_build_receipt(), self.build_identity))

    def test_readonly_source_is_copied_without_linking_mutable_cargo_output(self):
        self.exe.chmod(0o444)
        v.build(self.args)
        self.assertEqual('PASS',self.read_build_receipt()['state'])
        self.assertFalse(os.path.samefile(self.exe,self.final))
        self.exe.chmod(0o644)
        self.exe.write_bytes(b'changed later')
        self.assertEqual(b'executable',self.final.read_bytes())

    def test_archive_symlink_is_rejected_without_touching_external_file(self):
        outside = self.root/'outside.exe'
        outside.write_bytes(b'external evidence')
        self.cache.mkdir(parents=True)
        try:
            self.final.symlink_to(outside)
        except OSError as error:
            self.skipTest('symlink creation unavailable: '+str(error))
        with self.assertRaisesRegex(ValueError,'Linked or reparse'):
            v.build(self.args)
        self.assertEqual(b'external evidence',outside.read_bytes())
        self.assertTrue(self.final.is_symlink())

    def test_archive_ancestor_link_is_rejected_without_external_writes(self):
        outside = self.root/'outside'
        outside.mkdir()
        self.cache.parent.mkdir(parents=True)
        try:
            self.cache.symlink_to(outside,target_is_directory=True)
        except OSError as error:
            self.skipTest('symlink creation unavailable: '+str(error))
        with self.assertRaisesRegex(ValueError,'Linked or reparse'):
            v.build(self.args)
        self.assertEqual([],list(outside.iterdir()))

    @unittest.skipUnless(os.name == 'nt', 'Windows directory junction')
    def test_archive_ancestor_junction_is_rejected_without_external_writes(self):
        outside = self.root/'outside-junction'
        outside.mkdir()
        self.cache.parent.mkdir(parents=True)
        result = subprocess.run(['cmd', '/d', '/c', 'mklink', '/J', str(self.cache), str(outside)],
            capture_output=True, creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
        if result.returncode:
            self.skipTest('junction creation unavailable')
        self.addCleanup(lambda: os.rmdir(self.cache) if os.path.lexists(self.cache) else None)
        self.assertTrue(self.cache.is_junction())
        with self.assertRaisesRegex(ValueError,'Linked or reparse'):
            v.build(self.args)
        self.assertEqual([],list(outside.iterdir()))


class MeasuredProcessWaits(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def test_short_exit_wakes_wait_and_still_takes_the_final_sample(self):
        for code in (0, 7):
            with self.subTest(code=code):
                proc = Mock(pid=123, returncode=code)
                proc.poll.side_effect = [None, code]
                proc.wait.return_value = code
                with patch.object(v.subprocess, 'Popen', return_value=proc), \
                     patch.object(vp, 'hardware', return_value={}), \
                     patch.object(vp, 'memory_sample', return_value={}) as sample, \
                     patch.object(v.time, 'sleep') as sleep:
                    result = v.measured(['short-program'], self.root, self.root, 'short', timeout=5)
                proc.wait.assert_called_once_with(timeout=0.25)
                sleep.assert_not_called()
                self.assertEqual(sample.call_count, 2)
                self.assertEqual(result['exit_code'], code)
                self.assertEqual(result['state'], 'PASS' if code == 0 else 'FAIL')

    def test_sampling_wait_expiry_is_not_the_process_deadline(self):
        proc = Mock(pid=123, returncode=0)
        proc.poll.side_effect = [None, None, 0]
        proc.wait.side_effect = [subprocess.TimeoutExpired('short-program', 0.25), 0]
        with patch.object(v.subprocess, 'Popen', return_value=proc), \
             patch.object(vp, 'hardware', return_value={}), \
             patch.object(vp, 'memory_sample', return_value={}) as sample, \
             patch.object(vp, 'kill_owned_tree') as kill:
            result = v.measured(['short-program'], self.root, self.root, 'ticks', timeout=5)
        self.assertEqual(proc.wait.call_count, 2)
        self.assertEqual(sample.call_count, 3)
        kill.assert_not_called()
        self.assertEqual(result['state'], 'PASS')

    def test_process_deadline_kills_owned_tree_and_records_failure(self):
        proc = Mock(pid=123, returncode=-9)
        proc.poll.return_value = None
        proc.wait.side_effect = subprocess.TimeoutExpired('blocked-program', 0.1)
        with patch.object(v.subprocess, 'Popen', return_value=proc), \
             patch.object(vp, 'hardware', return_value={}), \
             patch.object(vp, 'memory_sample', return_value={}), \
             patch.object(v.time, 'perf_counter', side_effect=[0, 0, 0.1, 1.5, 1.6, 1.7]), \
             patch.object(vp, 'kill_owned_tree') as kill, self.assertRaisesRegex(TimeoutError, 'exceeded 1s'):
            v.measured(['blocked-program'], self.root, self.root, 'deadline', timeout=1)
        proc.wait.assert_called_once_with(timeout=0.25)
        kill.assert_called_once_with(proc)
        record = json.loads((self.root / 'deadline.process.json').read_text())
        self.assertEqual((record['state'], record['exit_code']), ('FAIL', -9))
        self.assertIn('TimeoutError', record['error'])
        self.assertEqual(record['duration_seconds'], 1.7)

    def test_wait_is_bounded_by_remaining_deadline(self):
        proc = Mock(pid=123, returncode=0)
        proc.poll.side_effect = [None, 0]
        with patch.object(v.subprocess, 'Popen', return_value=proc), \
             patch.object(vp, 'hardware', return_value={}), \
             patch.object(vp, 'memory_sample', return_value={}), \
             patch.object(v.time, 'perf_counter', side_effect=[0, 0, 0.75, 0.8, 0.8]):
            result = v.measured(['short-program'], self.root, self.root, 'remaining', timeout=0.8)
        self.assertAlmostEqual(proc.wait.call_args.kwargs['timeout'], 0.05)
        self.assertEqual(result['state'], 'PASS')

    def test_owned_tree_cleanup_still_reaps_the_process(self):
        proc = Mock(pid=123)
        proc.poll.side_effect = [None, None]
        with patch.object(v.subprocess, 'run') as taskkill:
            v.kill_owned_tree(proc)
        proc.kill.assert_called()
        proc.wait.assert_called_once_with()
        if os.name == 'nt':
            self.assertEqual(taskkill.call_args.args[0], ['taskkill.exe', '/PID', '123', '/T', '/F'])
        else:
            taskkill.assert_not_called()

    def test_real_short_child_preserves_output_exit_and_final_sample_without_time_thresholds(self):
        for code in (0, 7):
            with self.subTest(code=code):
                name = f'child-{code}'
                script = f'import sys; print("short child", flush=True); sys.exit({code})'
                result = v.measured([sys.executable, '-c', script], self.root, self.root, name, timeout=5)
                self.assertEqual(result['exit_code'], code)
                self.assertEqual(result['state'], 'PASS' if code == 0 else 'FAIL')
                self.assertEqual((self.root / f'{name}.stdout.log').read_text().strip(), 'short child')
                samples = [json.loads(line) for line in (self.root / f'{name}.memory.jsonl').read_text().splitlines()]
                self.assertTrue(samples)
                self.assertLessEqual(samples[-1]['elapsed_seconds'], result['duration_seconds'])

    def test_a_set_stop_event_kills_the_real_child_and_fails(self):
        import threading

        stop = threading.Event()
        stop.set()
        start = time.perf_counter()
        with self.assertRaisesRegex(RuntimeError, 'sibling'):
            v.measured([sys.executable, '-c', 'import time; time.sleep(30)'], self.root, self.root, 'stopped', timeout=60, stop=stop)
        self.assertLess(time.perf_counter() - start, 30)
        self.assertEqual('FAIL', json.loads((self.root / 'stopped.process.json').read_text())['state'])


class ExecutionReceipts(unittest.TestCase):
    def setUp(self):
        InputsAndReceipts.setUp(self)
        self.data = self.root / 'game-data'
        (self.data / 'map').mkdir(parents=True)
        (self.data / 'map/definition.csv').write_text('runtime data')
        self.receipt['run_defaults'] = dict(data=str(self.data), fixtures=[], test_threads=1, rayon_threads=8)
        self.receipt_path = self.root / 'receipt.json'
        v.write_json(self.receipt_path, self.receipt)
        self.args = argparse.Namespace(root=str(self.root), out=str(self.root / 'target/run'),
            resources=str(self.root / 'target/locks'), queue_timeout=1, timeout=10,
            receipt=str(self.receipt_path), filter=['tests::example'], repeat=1, expected_passed=2,
            expected_ignored=0, reuse_result=True, world_cache='on', data=None, fixture=None,
            test_threads=None, rayon_threads=None, exact=False, include_ignored=False)
        self.available = ['tests::example_one', 'tests::example_two']
        self.ignored = []
        self.run_output = 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out'

    def fake_test(self, command, root, out, name, **kwargs):
        out = Path(out)
        out.mkdir(parents=True, exist_ok=True)
        output = ('\n'.join(test + ': test' for test in
                  (self.ignored if '--ignored' in command else self.available))
                  if '--list' in command else self.run_output)
        (out / (name + '.stdout.log')).write_text(output)
        (out / (name + '.stderr.log')).write_text('')
        return dict(state='PASS', exit_code=0, duration_seconds=0.01)

    def test_success_can_reuse_but_data_threads_and_assertions_must_rerun(self):
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 3)
            self.assertTrue(json.loads((Path(self.args.out) / 'test-receipt.json').read_text())['reused'])
            (self.data / 'map/definition.csv').write_text('new data')
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 6)
            self.args.test_threads = 2
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 9)
            (self.root / 'scripts/accept.txt').write_text('new assertions')
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 12)
            self.args.reuse_result = False
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 15)

    def test_serena_cache_noise_preserves_reuse_but_unknown_settings_rerun(self):
        cache = self.root/'.serena/cache/rust/document_symbols.pkl'
        cache.parent.mkdir(parents=True)
        cache.write_bytes(b'first cache')
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable':True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            cache.write_bytes(b'rebuilt cache')
            v.run_tests(self.args)
            self.assertEqual(3,measured.call_count)
            self.assertTrue(json.loads((Path(self.args.out)/'test-receipt.json').read_text())['reused'])
            (self.root/'.serena/project.local.yml').write_text('changed settings')
            v.run_tests(self.args)
            self.assertEqual(6,measured.call_count)
            self.assertFalse(json.loads((Path(self.args.out)/'test-receipt.json').read_text())['reused'])

    def test_missing_raw_logs_cannot_reuse_success(self):
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            (Path(self.args.out) / 'tests-1-1.stdout.log').unlink()
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 6)

    def fake_json_test(self, command, root, out, name, **kwargs):
        """libtest JSON runs honouring --skip and --exact, like the real executable."""
        if '--list' in command:
            return self.fake_test(command, root, out, name, **kwargs)
        out = Path(out)
        out.mkdir(parents=True, exist_ok=True)
        skipped = {command[i + 1] for i, arg in enumerate(command) if arg == '--skip'}
        if '--exact' in command:
            ran = [test for test in self.available if test in command[1:2]]
        else:
            ran = [test for test in self.available if not any(skip in test for skip in skipped)]
        rows = [{'type': 'suite', 'event': 'started', 'test_count': len(ran)}]
        for test in ran:
            rows += [{'type': 'test', 'event': 'started', 'name': test},
                     {'type': 'test', 'event': 'ok', 'name': test, 'exec_time': 1.0}]
        rows.append({'type': 'suite', 'event': 'ok', 'passed': len(ran), 'failed': 0, 'ignored': 0,
                     'filtered_out': len(self.available) - len(ran), 'exec_time': 1.0})
        (out / (name + '.stdout.log')).write_text('\n'.join(map(json.dumps, rows)))
        (out / (name + '.stderr.log')).write_text('')
        return dict(state='PASS', exit_code=0, duration_seconds=0.01)

    def isolating(self, *names):
        self.args.filter, self.args.allow_all, self.args.json_times = [''], True, True
        self.args.isolate = names

    def test_isolated_tests_run_in_their_own_processes_and_merge_into_one_report(self):
        self.isolating('tests::example_two', 'tests::not_listed')
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_json_test) as measured:
            v.run_tests(self.args)
            runs = [call.args[0] for call in measured.call_args_list if '--list' not in call.args[0]]
            self.assertEqual(2, len(runs))
            shared = next(run for run in runs if '--skip' in run)
            self.assertEqual(['--skip', 'tests::example_two'], shared[-2:])
            self.assertIn(['tests::example_two', '--exact'], [run[1:3] for run in runs])
            record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
            sample = record['samples'][0]
            self.assertEqual(['tests::example_two'], [row['test'] for row in sample['isolated']])
            self.assertEqual({'passed': 2, 'failed': 0, 'ignored': 0, 'filtered_out': 0}, sample['test_times']['counts'])
            self.assertEqual(sorted(self.available), sorted(row['test'] for row in sample['test_times']['tests']))
            isolation = {'requested': ['tests::example_two', 'tests::not_listed'], 'run_alone': ['tests::example_two'],
                         'not_selected': ['tests::not_listed']}
            self.assertEqual(isolation, record['isolation'])
            calls = measured.call_count
            v.run_tests(self.args)
            self.assertEqual(calls, measured.call_count)
            reused = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
            self.assertTrue(reused['reused'])
            self.assertEqual(isolation, reused['isolation'])

    def test_a_failed_isolated_test_is_named_and_its_evidence_kept(self):
        self.isolating('tests::example_two')

        def failing(command, root, out, name, **kwargs):
            result = self.fake_json_test(command, root, out, name, **kwargs)
            if '--exact' in command:
                log = Path(out) / (name + '.stdout.log')
                log.write_text(log.read_text().replace('"event": "ok", "name"', '"event": "failed", "name"')
                               .replace('"event": "ok", "passed": 1, "failed": 0', '"event": "failed", "passed": 0, "failed": 1'))
                result.update(state='FAIL', exit_code=101)
            return result

        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=failing), \
             self.assertRaisesRegex(ValueError, "isolated test process 'tests::example_two'"):
            v.run_tests(self.args)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual('FAIL', record['state'])
        sample = record['samples'][0]
        self.assertFalse(sample['semantic_pass'])
        self.assertEqual(('PASS', 'FAIL'), (sample['process']['state'], sample['isolated'][0]['process']['state']))

    def test_a_raising_shared_process_stops_the_isolated_ones(self):
        self.isolating('tests::example_two')
        seen = {}

        def shared_raises(command, root, out, name, **kwargs):
            if '--list' in command:
                return self.fake_test(command, root, out, name, **kwargs)
            if '--exact' in command:
                seen['stopped'] = kwargs['stop'].wait(30)
                raise RuntimeError('Stopped: a sibling test process failed')
            raise TimeoutError('Owned process exceeded 1s')

        start = time.perf_counter()
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=shared_raises), self.assertRaises(TimeoutError):
            v.run_tests(self.args)
        self.assertTrue(seen['stopped'])
        self.assertLess(time.perf_counter() - start, 30)

    def test_isolated_name_inside_other_test_names_is_refused(self):
        self.available = ['tests::example_one', 'tests::example_one_more']
        self.isolating('tests::example_one')
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_json_test), \
             self.assertRaisesRegex(ValueError, 'would drop them too'):
            v.run_tests(self.args)

    def test_cached_samples_require_pass_process_state_and_zero_exit(self):
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            record_path = Path(self.args.out) / 'test-receipt.json'
            record = json.loads(record_path.read_text())
            cache = self.root / 'target/validation/results' / record['key'] / 'receipt.json'
            for state, exit_code in ((None, 0), ('FAIL', 0), ('TIMED_OUT', 0), ('PASS', 1)):
                with self.subTest(state=state, exit_code=exit_code):
                    previous = json.loads(cache.read_text())
                    process = previous['samples'][0]['process']
                    process['exit_code'] = exit_code
                    if state is None:
                        process.pop('state')
                    else:
                        process['state'] = state
                    v.write_json(cache, previous)
                    calls = measured.call_count
                    v.run_tests(self.args)
                    self.assertEqual(calls + 3, measured.call_count)
                    self.assertFalse(json.loads(record_path.read_text())['reused'])
            calls = measured.call_count
            v.run_tests(self.args)
            self.assertEqual(calls, measured.call_count)
            self.assertTrue(json.loads(record_path.read_text())['reused'])

    def test_reuse_across_new_outputs_requires_same_source_and_tmp(self):
        scratch = self.root / 'target/scratch-a'
        scratch.mkdir(parents=True)
        with patch.dict(os.environ, {'TMP': str(scratch), 'TEMP': str(scratch)}), \
             patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            self.args.out = str(self.root / 'target/second-output')
            v.run_tests(self.args)
            self.assertEqual(3, measured.call_count)
            self.assertTrue(json.loads((Path(self.args.out) / 'test-receipt.json').read_text())['reused'])
            other_scratch = self.root / 'target/scratch-b'
            other_scratch.mkdir()
            os.environ.update(TMP=str(other_scratch), TEMP=str(other_scratch))
            self.args.out = str(self.root / 'target/changed-tmp')
            v.run_tests(self.args)
            self.assertEqual(6, measured.call_count)
            self.assertFalse(json.loads((Path(self.args.out) / 'test-receipt.json').read_text())['reused'])
            (self.root / 'scripts/accept.txt').write_text('changed source')
            self.args.out = str(self.root / 'target/changed-source')
            v.run_tests(self.args)
            self.assertEqual(9, measured.call_count)
            self.assertFalse(json.loads((Path(self.args.out) / 'test-receipt.json').read_text())['reused'])

    def test_mutation_during_execution_is_stale_and_never_cached(self):
        def mutate(*args, **kwargs):
            result = self.fake_test(*args, **kwargs)
            if '--list' not in args[0]:
                (self.data / 'map/definition.csv').write_text('changed during run')
            return result
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=mutate), self.assertRaisesRegex(ValueError, 'STALE'):
            v.run_tests(self.args)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(record['state'], 'FAIL')
        self.assertTrue(record['stale'])
        self.assertFalse((self.root / 'target/validation/results' / record['key'] / 'receipt.json').exists())

    def test_runtime_data_is_required_only_when_executing_real_tests(self):
        self.args.data = str(self.root / 'missing')
        with self.assertRaisesRegex(ValueError, 'Missing runtime game data'):
            v.execution_identity(self.root, self.receipt, self.args)

    def test_caught_panic_is_success_and_ignored_count_is_explicit(self):
        output = 'panicked at expected invalid input\ntest result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out'
        self.assertFalse(v.test_output_ok(output))
        self.assertTrue(v.test_output_ok(output, expected=2, expected_ignored=1))

    def test_multiple_filters_share_one_process_and_initialization(self):
        self.args.filter = ['sim::first', 'sim::second']
        self.available = ['sim::first', 'sim::second']
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 3)
            self.assertEqual(sum('--list' not in call.args[0] for call in measured.call_args_list), 1)
            command = measured.call_args.args[0]
            self.assertIn('sim::first', command)
            self.assertIn('sim::second', command)

    def test_simulation_scope_covers_rules_maps_and_empty_dlc_membership(self):
        for name in ('common/a.txt', 'map/provinces.bmp', 'dlc/pack/a.custom', 'gfx/a.dds'):
            p = self.data / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(b'original')
        self.args.data_scope = 'simulation'
        identity = v.execution_identity(self.root, self.receipt, self.args)[0]
        (self.data / 'gfx/a.dds').write_bytes(b'art changed')
        self.assertEqual(identity, v.execution_identity(self.root, self.receipt, self.args)[0])
        (self.data / 'common/a.txt').write_bytes(b'rules changed')
        self.assertNotEqual(identity, v.execution_identity(self.root, self.receipt, self.args)[0])
        before = v.manifest(self.data, data_scope='simulation')['sha256']
        (self.data / 'dlc/new-empty-pack').mkdir()
        self.assertNotEqual(before, v.manifest(self.data, data_scope='simulation')['sha256'])
        self.receipt['identity']['features'].append('gui')
        with self.assertRaisesRegex(ValueError, 'require full data scope'):
            v.execution_identity(self.root, self.receipt, self.args)

    def write_archive(self, value, suffix='zip', directory='dlc'):
        folder = self.data / directory / 'pack'
        folder.mkdir(parents=True, exist_ok=True)
        descriptor = folder / 'pack.dlc'
        if not descriptor.exists():
            descriptor.write_text(f'name="Fixture" archive="{directory}/pack/content.{suffix}"')
        path = folder / f'content.{suffix}'
        with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_STORED) as archive:
            archive.writestr('common/defines/rules.lua', value)
        return path

    def test_simulation_scope_tracks_zip_custom_archive_loose_and_root_rule_inputs(self):
        self.args.data_scope = 'simulation'
        for directory, suffix in (('dlc', 'zip'), ('integrated_dlc', 'bundle')):
            with self.subTest(directory=directory, suffix=suffix):
                path = self.write_archive('VALUE=1', suffix, directory)
                identity = v.execution_identity(self.root, self.receipt, self.args)[0]
                size = path.stat().st_size
                self.write_archive('VALUE=2', suffix, directory)
                self.assertEqual(size, path.stat().st_size)
                self.assertNotEqual(identity, v.execution_identity(self.root, self.receipt, self.args)[0])
        for relative in ('dlc/loose/common/custom.native', 'integrated_dlc/loose/common/model.custom',
                         'script/rules.custom', 'tutorial/scenario.custom', 'hoi4_rev.txt', 'checksum_manifest.txt'):
            with self.subTest(relative=relative):
                path = self.data / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'VALUE=1')
                identity = v.execution_identity(self.root, self.receipt, self.args)[0]
                path.write_bytes(b'VALUE=2')
                self.assertNotEqual(identity, v.execution_identity(self.root, self.receipt, self.args)[0])

    def test_rewriting_existing_dlc_archive_invalidates_cached_pass(self):
        self.args.data_scope = 'simulation'
        self.write_archive('VALUE=1', 'bundle')
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 3)
            self.write_archive('VALUE=2', 'bundle')
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 6)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertFalse(record['reused'])

    def test_dlc_archive_mutation_during_execution_is_stale_and_not_cached(self):
        self.args.data_scope = 'simulation'
        self.write_archive('VALUE=1')

        def mutate(command, *args, **kwargs):
            result = self.fake_test(command, *args, **kwargs)
            if '--list' not in command:
                self.write_archive('VALUE=2')
            return result

        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=mutate), self.assertRaisesRegex(ValueError, 'STALE'):
            v.run_tests(self.args)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(record['state'], 'FAIL')
        self.assertTrue(record['stale'])
        self.assertFalse((self.root / 'target/validation/results' / record['key'] / 'receipt.json').exists())

    def write_relocated_pack(self, kind, value):
        descriptor = self.data / 'dlc' / kind / 'pack.DLC'
        descriptor.parent.mkdir(parents=True, exist_ok=True)
        target = 'assets/rules.pack' if kind == 'archive' else 'gfx/custom_pack'
        field = 'archive' if kind == 'archive' else 'path'
        if not descriptor.exists():
            descriptor.write_text(f'name="Fixture-{kind}" {field}="{target}"')
        if kind == 'archive':
            path = self.data / target
            path.parent.mkdir(parents=True, exist_ok=True)
            with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_STORED) as archive:
                archive.writestr('common/defines/rules.lua', value)
        else:
            path = self.data / target / 'common/rules.native'
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(value)
        return path

    def test_descriptors_outside_dlc_roots_force_full_snapshot_and_track_payload_identity(self):
        self.args.data_scope = 'simulation'
        for kind in ('archive', 'loose'):
            with self.subTest(kind=kind):
                path = self.write_relocated_pack(kind, 'VALUE=1')
                identity, observations, _ = v.execution_identity(self.root, self.receipt, self.args)
                self.assertEqual(observations['data']['data_scope'], 'simulation')
                self.assertEqual(observations['data']['effective_data_scope'], 'full')
                size = path.stat().st_size
                self.write_relocated_pack(kind, 'VALUE=2')
                self.assertEqual(size, path.stat().st_size)
                self.assertNotEqual(identity, v.execution_identity(self.root, self.receipt, self.args)[0])

    def test_relocated_archive_and_loose_payloads_invalidate_cached_pass(self):
        self.args.data_scope = 'simulation'
        for kind in ('archive', 'loose'):
            with self.subTest(kind=kind):
                self.write_relocated_pack(kind, 'VALUE=1')
                with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
                     patch.object(v, 'measured', side_effect=self.fake_test) as measured:
                    v.run_tests(self.args)
                    v.run_tests(self.args)
                    self.assertEqual(measured.call_count, 3)
                    self.write_relocated_pack(kind, 'VALUE=2')
                    v.run_tests(self.args)
                    self.assertEqual(measured.call_count, 6)
                record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
                self.assertFalse(record['reused'])

    def test_relocated_payload_mutations_during_execution_are_stale_and_not_cached(self):
        self.args.data_scope = 'simulation'
        for kind in ('archive', 'loose'):
            with self.subTest(kind=kind):
                self.write_relocated_pack(kind, 'VALUE=1')
                self.args.out = str(self.root / 'target' / ('run-' + kind))

                def mutate(command, *args, **kwargs):
                    result = self.fake_test(command, *args, **kwargs)
                    if '--list' not in command:
                        self.write_relocated_pack(kind, 'VALUE=2')
                    return result

                with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
                     patch.object(v, 'measured', side_effect=mutate), self.assertRaisesRegex(ValueError, 'STALE'):
                    v.run_tests(self.args)
                record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
                self.assertEqual(record['state'], 'FAIL')
                self.assertTrue(record['stale'])
                self.assertFalse((self.root / 'target/validation/results' / record['key'] / 'receipt.json').exists())

    def test_valid_filter_cannot_hide_typo_or_ignored_only_selection(self):
        for second, ignored in (('typo', []), ('tests::example_two', ['tests::example_two'])):
            self.args.filter = ['tests::example_one', second]
            self.ignored = ignored
            with self.subTest(second=second), \
                 patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
                 patch.object(v, 'measured', side_effect=self.fake_test) as measured, \
                 self.assertRaisesRegex(ValueError, 'too few runnable'):
                v.run_tests(self.args)
            self.assertEqual(measured.call_count, 2)
            self.assertTrue(all('--list' in call.args[0] for call in measured.call_args_list))
            record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
            self.assertEqual(record['state'], 'FAIL')

    def test_option_injection_is_rejected_before_build_validation_or_processes(self):
        self.args.filter = ['tests::example', '--include-ignored']
        with patch.object(v, 'current_build') as build, patch.object(v, 'measured') as measured, self.assertRaises(ValueError):
            v.run_tests(self.args)
        build.assert_not_called()
        measured.assert_not_called()

    def test_missing_expected_count_still_requires_every_discovered_runnable_test(self):
        self.args.expected_passed = None
        self.run_output = 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out'
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test), self.assertRaisesRegex(ValueError, 'Test evidence failed'):
            v.run_tests(self.args)

    def test_mixed_ignored_matches_keep_the_explicit_ignored_count_policy(self):
        self.ignored = ['tests::example_two']
        self.args.expected_passed = 1
        self.args.expected_ignored = 1
        self.run_output = 'test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 8 filtered out'
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 3)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(record['test_selection']['selected_names'], ['tests::example_one'])
        self.assertEqual(record['test_selection']['per_filter']['tests::example']['ignored'], ['tests::example_two'])

    def test_failed_discovery_cannot_run_tests_or_write_a_pass(self):
        def fail(command, *args, **kwargs):
            result = self.fake_test(command, *args, **kwargs)
            if '--ignored' in command:
                result.update(state='FAIL', exit_code=9)
            return result

        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=fail) as measured, self.assertRaisesRegex(ValueError, 'discovery'):
            v.run_tests(self.args)
        self.assertEqual(measured.call_count, 2)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(record['state'], 'FAIL')
        self.assertEqual(record['samples'], [])

    def test_overlap_receipt_maps_every_filter_and_reuses_intact_discovery(self):
        self.args.filter = ['tests::example', 'tests::example_one']
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 3)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertTrue(record['reused'])
        self.assertEqual(record['test_selection']['selected_names'], self.available)
        self.assertEqual(record['test_selection']['per_filter']['tests::example_one']['runnable'], ['tests::example_one'])

    def test_filtered_discovery_commands_keep_overlap_union_and_raw_evidence_reuse(self):
        self.args.filter = ['tests::example', 'tests::example_one', 'tests::example']
        self.available.append('unrelated::test')

        def filtered(command, root, out, name, **kwargs):
            result = self.fake_test(command, root, out, name, **kwargs)
            if '--list' in command:
                selectors = command[1:command.index('--list')]
                names = self.ignored if '--ignored' in command else self.available
                output = '\n'.join(test + ': test' for test in names
                                   if any(selector in test for selector in selectors))
                (Path(out) / (name + '.stdout.log')).write_text(output)
            return result

        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=filtered) as measured:
            v.run_tests(self.args)
            v.run_tests(self.args)
        self.assertEqual(measured.call_count, 3)
        binary = self.receipt['artifact']['path']
        commands = [call.args[0] for call in measured.call_args_list]
        self.assertEqual(commands[0], [binary, 'tests::example', 'tests::example_one', '--list', '--format=terse'])
        self.assertEqual(commands[1], commands[0] + ['--ignored'])
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertTrue(record['reused'])
        self.assertEqual(record['test_selection']['selected_names'], ['tests::example_one', 'tests::example_two'])
        self.assertEqual(record['test_selection']['per_filter']['tests::example_one']['runnable'], ['tests::example_one'])
        self.assertNotIn('unrelated::test', (Path(self.args.out) / 'list-tests.stdout.log').read_text())

    def test_oversized_discovery_fails_without_process_or_broader_listing(self):
        self.args.filter = ['x' * 30000]
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured') as measured, self.assertRaisesRegex(ValueError, '30000 UTF-16'):
            v.run_tests(self.args)
        measured.assert_not_called()
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(record['state'], 'FAIL')
        self.assertEqual(record['discovery'], [])
        self.assertEqual(record['samples'], [])

    def test_legacy_aggregate_receipt_and_missing_discovery_log_cannot_reuse(self):
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
            cache = self.root / 'target/validation/results' / record['key'] / 'receipt.json'
            record.pop('test_selection')
            v.write_json(cache, record)
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 6)
            (Path(self.args.out) / 'list-tests.stdout.log').unlink()
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 9)

    def test_exact_full_and_include_ignored_preserve_execution_flags(self):
        self.args.filter = ['tests::example_one']
        self.args.exact = True
        self.args.expected_passed = 1
        self.run_output = 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out'
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            self.assertIn('--exact', measured.call_args.args[0])
            exact_discovery = [call.args[0] for call in measured.call_args_list if '--list' in call.args[0]]
            self.assertEqual(exact_discovery, [
                [self.receipt['artifact']['path'], 'tests::example_one', '--exact', '--list', '--format=terse'],
                [self.receipt['artifact']['path'], 'tests::example_one', '--exact', '--list', '--format=terse', '--ignored']])
            measured.reset_mock()
            self.args.exact = False
            self.args.filter = ['']
            self.args.allow_all = True
            self.args.expected_passed = 2
            self.args.include_ignored = True
            self.ignored = ['tests::example_two']
            self.run_output = 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out'
            v.run_tests(self.args)
            self.assertIn('--include-ignored', measured.call_args.args[0])
            self.assertIn('', measured.call_args.args[0])
            full_discovery = [call.args[0] for call in measured.call_args_list if '--list' in call.args[0]]
            self.assertEqual(full_discovery, [
                [self.receipt['artifact']['path'], '--list', '--format=terse'],
                [self.receipt['artifact']['path'], '--list', '--format=terse', '--ignored']])

    def test_json_timing_preserves_preflight_and_cache_selection_evidence(self):
        self.args.json_times = True
        events = []
        for name in self.available:
            events.extend([{'type': 'test', 'event': 'started', 'name': name},
                           {'type': 'test', 'event': 'ok', 'name': name, 'exec_time': 0.1}])
        events.append({'type': 'suite', 'event': 'ok', 'passed': 2, 'failed': 0, 'ignored': 0, 'filtered_out': 0})
        self.run_output = '\n'.join(map(json.dumps, events))
        with patch.object(v, 'current_build', return_value=(self.identity, {'stable': True})), \
             patch.object(v, 'measured', side_effect=self.fake_test) as measured:
            v.run_tests(self.args)
            v.run_tests(self.args)
            self.assertEqual(measured.call_count, 3)
            self.assertIn('--format', measured.call_args.args[0])
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(record['samples'][0]['test_times']['counts']['passed'], 2)


class SharedSourceSnapshots(unittest.TestCase):
    """Exercise real build/run identities while replacing only test processes."""

    fake_test = ExecutionReceipts.fake_test

    def setUp(self):
        ExecutionReceipts.setUp(self)
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.stack.enter_context(patch.object(v, 'tool_identity', return_value={'rustc': 'pinned'}))
        self.stack.enter_context(patch.object(v, 'external_config', return_value=[]))
        self.compile_input = self.root / 'target/explicit-build-input.bin'
        self.fixture = self.root / 'target/runtime-fixture.bin'
        self.compile_input.parent.mkdir(exist_ok=True)
        self.compile_input.write_bytes(b'compile input')
        self.fixture.write_bytes(b'runtime fixture')
        self.identity = v.request_identity(self.root, 'release', 'test', self.root / 'target/build',
            [], compile_inputs=[self.compile_input])[0]
        self.receipt.update(identity=self.identity, key=v.digest(self.identity))
        self.receipt['run_defaults']['fixtures'] = [str(self.fixture)]
        v.write_json(self.receipt_path, self.receipt)

    def test_projection_preserves_full_snapshot_and_default_callers_capture_freshly(self):
        source = v.source_manifest(self.root)
        frozen = copy.deepcopy(source)
        with counted_source_manifest() as capture:
            compiled = v.compilation_manifest(self.root, _source_snapshot=source)
            identity, observations, _ = v.execution_identity(self.root, self.receipt, self.args,
                _source_snapshot=source)
            capture.assert_not_called()
            self.assertEqual(source, frozen)
            self.assertEqual(identity['inputs']['source'], v.content_identity(source))
            self.assertIn('scripts/accept.txt', [row[0] for row in observations['source']['files']])
            self.assertNotIn('scripts/accept.txt', [row[0] for row in compiled['files']])
            self.assertEqual(compiled, v.compilation_manifest(self.root))
            v.execution_identity(self.root, self.receipt, self.args)
            self.assertEqual(capture.call_count, 2)
            (self.root / 'src/main.rs').write_text('changed compilation input')
            self.assertNotEqual(compiled['sha256'], v.compilation_manifest(self.root)['sha256'])
            self.assertEqual(capture.call_count, 3)

    def test_fresh_and_reused_runs_capture_once_per_phase_with_real_build_guards(self):
        with patch.object(v, 'measured', side_effect=self.fake_test) as processes:
            for reused in (False, True):
                with self.subTest(reused=reused), \
                     counted_source_manifest() as capture:
                    v.run_tests(self.args)
                    self.assertEqual(capture.call_count, 2)
                record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
                self.assertEqual(record['state'], 'PASS')
                self.assertEqual(record['reused'], reused)
                self.assertEqual(record['observations_before'], record['observations_after'])
            self.assertEqual(processes.call_count, 3)

    def build_args(self):
        return argparse.Namespace(root=str(self.root), out=str(self.root / 'target/build-out'),
            resources=str(self.root / 'target/locks'), queue_timeout=1, timeout=10, profile='release', kind='test',
            target_dir=str(self.root / 'target/build'), data=None, fixture=[], features='', jobs=1,
            test_threads=1, rayon_threads=8, force=False, compile_input=[str(self.compile_input)])

    def fake_cargo(self, command, root, out, name, **kwargs):
        Path(out).mkdir(parents=True, exist_ok=True)
        event = dict(reason='compiler-artifact', executable=str(self.exe), features=[],
                     target=dict(src_path=str(self.root / 'src/main.rs')), profile=dict(test=True))
        (Path(out) / 'build.stdout.log').write_text(json.dumps(event) + '\n')
        return dict(state='PASS', duration_seconds=0.01)

    def assert_no_rows(self, path):
        def walk(value):
            if isinstance(value, dict):
                self.assertFalse({'files', 'directory_observations'} & value.keys(), path.name)
                self.assertNotIsInstance(value.get('observations'), list, path.name)
                for child in value.values():
                    walk(child)
            elif isinstance(value, list):
                for child in value:
                    walk(child)
        text = path.read_text(encoding='utf-8')
        walk(json.loads(text))
        self.assertNotIn('scripts/accept.txt', text)

    def test_build_and_test_receipts_record_digests_instead_of_file_rows(self):
        args = self.build_args()
        with patch.object(v, 'preflight_features', return_value=[]), \
             patch.object(v, 'measured', side_effect=self.fake_cargo):
            v.build(args)
        with patch.object(v, 'measured', side_effect=self.fake_test):
            v.run_tests(self.args)
        build_path = Path(args.out) / 'build-receipt.json'
        snapshot_path = Path(args.out) / 'input-snapshot.json'
        test_path = Path(self.args.out) / 'test-receipt.json'
        build = json.loads(build_path.read_text())
        test = json.loads(test_path.read_text())
        for path in (snapshot_path, build_path, test_path,
                     self.root / 'target/validation/artifacts' / build['key'] / 'receipt.json',
                     self.root / 'target/validation/results' / test['key'] / 'receipt.json'):
            with self.subTest(path=path.parent.name + '/' + path.name):
                self.assert_no_rows(path)
        expected = {'root', 'sha256', 'file_count', 'data_scope', 'directories',
                    'observations_sha256', 'directory_observations_sha256'}
        for observed in (json.loads(snapshot_path.read_text())['observations'], build['observations_before'],
                         build['observations_after']):
            self.assertEqual({'source', 'compile_inputs'}, set(observed))
            self.assertEqual(expected, set(observed['source']))
            self.assertEqual([expected], [set(row) for row in observed['compile_inputs']])
        for observed in (test['observations_before'], test['observations_after']):
            self.assertEqual({'source', 'data', 'fixtures'}, set(observed))
            for row in (observed['source'], observed['data'], *observed['fixtures']):
                self.assertEqual(expected, set(row))
        self.assertEqual(build['observations_before']['source']['sha256'], build['identity']['inputs']['source']['sha256'])
        self.assertEqual(1, build['identity']['inputs']['compile_inputs'][0]['file_count'])
        self.assertNotIn('stale_changes', build)
        self.assertNotIn('stale_changes', test)

    def test_stale_build_names_the_mutated_paths(self):
        args = self.build_args()
        def mutate(command, *rest, **kwargs):
            result = self.fake_cargo(command, *rest, **kwargs)
            (self.root / 'src/main.rs').write_text('changed during build')
            self.compile_input.write_bytes(b'changed during build')
            return result
        with patch.object(v, 'preflight_features', return_value=[]), \
             patch.object(v, 'measured', side_effect=mutate), self.assertRaisesRegex(ValueError, 'STALE'):
            v.build(args)
        path = Path(args.out) / 'build-receipt.json'
        record = json.loads(path.read_text())
        compiled = f'compile_inputs:{self.compile_input.resolve()}'
        self.assertEqual({'source', compiled}, set(record['stale_changes']))
        self.assertEqual({'total': 1, 'added': [], 'removed': [], 'changed': ['src/main.rs']},
                         record['stale_changes']['source'])
        self.assertEqual(['explicit-build-input.bin'], record['stale_changes'][compiled]['changed'])
        self.assert_no_rows(path)

    def test_stale_changes_classify_paths_and_stay_bounded(self):
        removed = self.data / 'removed.txt'
        removed.write_bytes(b'present before the run')
        def mutate(command, *args, **kwargs):
            result = self.fake_test(command, *args, **kwargs)
            if '--list' not in command:
                removed.unlink()
                for number in range(60):
                    (self.data / f'added-{number:02}.txt').write_bytes(b'new')
            return result
        with patch.object(v, 'measured', side_effect=mutate), self.assertRaisesRegex(ValueError, 'STALE'):
            v.run_tests(self.args)
        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
        self.assertEqual(['data'], list(record['stale_changes']))
        changes = record['stale_changes']['data']
        # 60 added files, one removed file and the data directory itself.
        self.assertEqual(62, changes['total'])
        self.assertEqual(50, sum(len(changes[kind]) for kind in ('added', 'removed', 'changed')))
        self.assertEqual(['./'], changes['changed'])
        self.assertEqual('added-00.txt', changes['added'][0])
        small = v.manifest_changes(v.manifest(self.fixture), {})
        self.assertEqual({'total': 1, 'added': [], 'removed': ['runtime-fixture.bin'], 'changed': []}, small)

    def test_mutated_or_restored_source_compile_data_and_fixture_inputs_are_stale(self):
        paths = [self.root / 'src/main.rs', self.root / 'scripts/accept.txt',
                 self.compile_input, self.data / 'map/definition.csv', self.fixture]
        named = [('source', 'src/main.rs'), ('source', 'scripts/accept.txt'),
                 (f'compile_inputs:{self.compile_input.resolve()}', 'explicit-build-input.bin'),
                 ('data', 'map/definition.csv'), (f'fixtures:{self.fixture.resolve()}', 'runtime-fixture.bin')]
        for index, path in enumerate(paths):
            for restore in (False, True):
                with self.subTest(path=path.name, restore=restore):
                    original, before = path.read_bytes(), path.stat()
                    self.args.out = str(self.root / f'target/mutation-{index}-{restore}')
                    def mutate(command, *args, **kwargs):
                        result = self.fake_test(command, *args, **kwargs)
                        if '--list' not in command:
                            path.write_bytes(b'changed during test')
                            if restore:
                                path.write_bytes(original)
                                os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns + 1_000_000_000))
                        return result
                    try:
                        with patch.object(v, 'measured', side_effect=mutate), \
                             self.assertRaisesRegex(ValueError, 'STALE'):
                            v.run_tests(self.args)
                        record = json.loads((Path(self.args.out) / 'test-receipt.json').read_text())
                        self.assertEqual(record['state'], 'FAIL')
                        self.assertTrue(record['stale'])
                        key, name = named[index]
                        self.assertEqual([key], list(record['stale_changes']))
                        self.assertIn(name, record['stale_changes'][key]['changed'])
                        self.assertFalse((self.root / 'target/validation/results' / record['key'] / 'receipt.json').exists())
                    finally:
                        path.write_bytes(original)

    def test_stale_compilation_inputs_are_rejected_before_discovery(self):
        for path in (self.root / 'src/main.rs', self.compile_input):
            with self.subTest(path=path.name):
                original = path.read_bytes()
                try:
                    path.write_bytes(b'changed before test')
                    with patch.object(v, 'measured') as processes, \
                         self.assertRaisesRegex(ValueError, 'rebuild required'):
                        v.run_tests(self.args)
                    processes.assert_not_called()
                finally:
                    path.write_bytes(original)


class IsolationEnvTests(unittest.TestCase):
    def test_only_dedicated_target_directories_pin_their_intermediates(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            dedicated = root / "target" / "isolated"
            self.assertNotIn("CARGO_BUILD_BUILD_DIR", v.isolation_env(root, root / "target", {}))
            self.assertEqual(str(dedicated), v.isolation_env(root, dedicated, {})["CARGO_BUILD_BUILD_DIR"])
            explicit = {"CARGO_BUILD_BUILD_DIR": "D:/chosen"}
            self.assertEqual("D:/chosen", v.isolation_env(root, dedicated, explicit)["CARGO_BUILD_BUILD_DIR"])


if __name__ == '__main__':
    unittest.main()
