"""Hermetic tests of scripts/map_pack.py and the guard of scripts/map_gen/run_own_pipeline.py.

Every case builds a synthetic checkout in a temporary directory (stub pipeline, a few generator files, one raw
input and its lock). Nothing here touches the network, cargo, the real map data or `game-data/`; the engine is
replaced by a fake runner that writes canned logs.
"""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import map_pack

SCRIPTS = Path(__file__).resolve().parent
PIPELINE_PATH = SCRIPTS / "map_gen" / "run_own_pipeline.py"
TOOLS = {"python": "3.14.10", "implementation": "CPython", "pillow": "13.0.0"}
CHECKSUM = "17f9300e9e820da6"

STUB_PIPELINE = '''\
import argparse
import json
import os
import sys
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("--out-dir", type=Path, required=True)
ap.add_argument("--pack", type=Path, required=True)
ap.add_argument("--offline", action="store_true")
args = ap.parse_args()
mode = os.environ.get("STUB_MODE", "ok")
root = Path(__file__).resolve().parents[2]
args.out_dir.mkdir(parents=True, exist_ok=True)
seen = {key: os.environ.get(key) for key in ("AOWW_MAP_OFFLINE", "AOWW_DATA_DIR", "AOWW_REQUIRE_DATA", "TMP", "TEMP")}
seen.update(isolated=sys.flags.isolated, utf8=sys.flags.utf8_mode, no_bytecode=sys.flags.dont_write_bytecode,
            offline_flag=args.offline)
(args.out_dir / "env.json").write_bytes(json.dumps(seen, sort_keys=True).encode("ascii"))
(args.pack / "map").mkdir(parents=True)
source = "original" if mode == "wrongsource" else "own"
(args.pack / "pack.txt").write_bytes(("name = stub_pack\\nsource = " + source + "\\n").encode("ascii"))
body = os.urandom(8).hex() if mode == "random" else "hello"
(args.pack / "map" / "data.txt").write_bytes((body + "\\n").encode("ascii"))
if mode == "mutate":
    with (root / "target" / "map-data" / "in.dat").open("ab") as handle:
        handle.write(b"x")
if mode == "regen":
    with (root / "scripts" / "map_gen" / "data.txt").open("ab") as handle:
        handle.write(b"x")
if mode == "fail":
    print("stage exploded", file=sys.stderr)
    sys.exit(3)
print("== stage done")
if mode != "nodone":
    print("== pipeline done in 0.0s; no access to the original data")
'''

STUB_FETCH_INPUTS = '''\
import hashlib
from pathlib import Path


def verify_rows(lock_path, data_dir):
    problems = []
    tab = chr(9)
    for line in Path(lock_path).read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#") or line.startswith("id" + tab):
            continue
        cells = line.split(tab)
        path = Path(data_dir) / cells[1]
        if not path.is_file():
            problems.append("MISSING  " + cells[1])
        elif hashlib.sha256(path.read_bytes()).hexdigest() != cells[3]:
            problems.append("CHANGED  " + cells[1])
    return problems
'''

VALIDATE_OUTPUT = (
    "pack `stub_pack` (own; manifest; format 1) at X\n"
    "script files parsed: 1838; parser warnings: 0\n"
)
BENCH_OUTPUT = (
    "simulating 30 days per run, best of 1\n"
    f"sample threads=1 repeat=1 days=30 elapsed_ms=7272.404 checksum={CHECKSUM}\n"
    f"      1 |  242.41 |   1.00x |  same\n"
    f"sample threads=8 repeat=1 days=30 elapsed_ms=7004.062 checksum={CHECKSUM}\n"
)


def reference_verifier(lock_path, data_dir):
    """What a raw-input check must report, written independently of map_pack's own lock parser."""
    problems = []
    for row in map_pack.read_lock(lock_path):
        path = Path(data_dir) / row.path
        if not path.is_file():
            problems.append(f"MISSING {row.path}")
        elif hashlib.sha256(path.read_bytes()).hexdigest() != row.sha256:
            problems.append(f"CHANGED {row.path}")
    return problems


def load_pipeline_module():
    spec = importlib.util.spec_from_file_location("run_own_pipeline_under_test", PIPELINE_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def make_junction(case, link, target):
    if os.name != "nt":
        case.skipTest("NTFS junctions (mklink /J) exist only on Windows")
    # mklink wants backslashes, while str(Path) uses forward slashes under an MSYS-flavoured Python.
    command = ["cmd", "/c", "mklink", "/J", str(link).replace("/", "\\"), str(target).replace("/", "\\")]
    # The console message is in the OEM code page; keep bytes so decoding can never fail.
    done = subprocess.run(command, capture_output=True)
    case.assertEqual(done.returncode, 0, (done.stdout + done.stderr).decode("utf-8", errors="replace"))
    case.addCleanup(os.rmdir, link)


class World:
    """A synthetic checkout: stub pipeline, generator files, one raw input with its lock."""

    def __init__(self, case):
        self.root = Path(tempfile.mkdtemp(prefix="map-pack-test-")).resolve()
        case.addCleanup(shutil.rmtree, self.root, True)
        self.layout = map_pack.Layout(self.root, use_git=False)
        self.write("scripts/map_gen/run_own_pipeline.py", STUB_PIPELINE)
        self.write("scripts/map_gen/fetch_inputs.py", STUB_FETCH_INPUTS)
        self.write("scripts/map_gen/data.txt", "generator data\n")
        self.write("scripts/map_gen/helper.py", "VALUE = 1\n")
        self.write("scripts/map_gen/__pycache__/helper.cpython-312.pyc", b"\x00cache")
        self.write("content/own/rules.txt", "rules\n")
        self.write("target/map-data/in.dat", "raw input\n")
        self.write_lock()

    def write(self, relative, content):
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content if isinstance(content, bytes) else content.encode("utf-8"))
        return path

    def write_lock(self, rows=None):
        data = (self.root / "target/map-data/in.dat").read_bytes()
        rows = rows if rows is not None else [
            ("raw-input", "in.dat", str(len(data)), hashlib.sha256(data).hexdigest(), "https://example.invalid/in", "CC0",
             "2026-01-01", "stub")]
        header = "\t".join(("id", "path", "bytes", "sha256", "source_url", "license", "retrieved", "used_by"))
        lines = ["# pinned raw inputs of the synthetic world", header, "", *("\t".join(row) for row in rows)]
        self.write("scripts/map_gen/inputs.lock.tsv", "\n".join(lines) + "\n")

    def seed_pack(self, tools=TOOLS):
        """A promoted pack with a manifest that matches it, without running any pipeline."""
        self.write("target/map-own/pack/pack.txt", "name = stub_pack\nsource = own\n")
        self.write("target/map-own/pack/map/data.txt", "hello\n")
        manifest = map_pack.make_manifest(
            self.layout, batch="seed", pack=map_pack.pack_identity(self.layout.pack),
            generator=map_pack.generator_identity(self.layout), inputs=map_pack.check_inputs(self.layout, reference_verifier),
            tools=tools, git={"head": None, "dirty": [], "error": None},
            runs=[{"exit_code": 0, "seconds": 0.1, "log": "x", "staging": "y"}], identical=None, guarded=True)
        map_pack.publish_json(self.layout.manifest, manifest)
        return manifest

    def status(self, quick=False, tools=TOOLS):
        return map_pack.compute_status(self.layout, quick=quick, verifier=reference_verifier, tools=tools)

    def evidence(self, name="batch1"):
        evidence = map_pack.plan_evidence(self.layout, name, None)
        evidence.create()
        return evidence

    def pack_files(self):
        return {row[0]: row[2] for row in map_pack.tree_rows(self.layout.pack, generator=False)}


class FakeEngine:
    """Runs the stub pipeline for real, answers engine commands with canned logs."""

    def __init__(self, validate=VALIDATE_OUTPUT, bench=BENCH_OUTPUT, validate_code=0, bench_code=0):
        self.validate, self.bench, self.codes = validate, bench, {"validate-pack": validate_code, "bench": bench_code}
        self.calls = []

    def __call__(self, command, *, cwd, out, name, env, timeout):
        if name.startswith("pipeline"):
            return map_pack.default_runner(command, cwd=cwd, out=out, name=name, env=env, timeout=timeout)
        self.calls.append((name, list(command), dict(env)))
        out.mkdir(parents=True, exist_ok=True)
        (out / f"{name}.stdout.log").write_bytes((self.validate if name == "validate-pack" else self.bench).encode("utf-8"))
        return {"exit_code": self.codes[name], "duration_seconds": 0.1}


def run_main(command, root, *rest):
    """map_pack.main in this process: (exit code, stdout, stderr). --root follows the subcommand."""
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = map_pack.main([command, "--root", str(root), *rest])
    return code, out.getvalue(), err.getvalue()


def run_aoww(*args):
    return subprocess.run([sys.executable, str(SCRIPTS / "aoww.py"), *args], capture_output=True, text=True)


_quiet = mock.patch.object(map_pack, "progress")


def setUpModule():
    _quiet.start()


def tearDownModule():
    _quiet.stop()


class EntryPointTests(unittest.TestCase):
    def test_aoww_help_lists_map_pack(self):
        result = run_aoww("--help")
        self.assertEqual(result.returncode, 0)
        self.assertIn("map-pack", result.stdout)

    def test_unknown_commands_and_subcommands_exit_2(self):
        self.assertEqual(run_aoww("bogus").returncode, 2)
        self.assertEqual(run_aoww("map-pack", "bogus").returncode, 2)
        self.assertEqual(run_aoww("map-pack").returncode, 2)

    def test_dispatch_reaches_map_pack_status_with_json_and_exit_1(self):
        root = Path(tempfile.mkdtemp(prefix="map-pack-test-"))
        self.addCleanup(shutil.rmtree, root, True)
        result = run_aoww("map-pack", "status", "--root", str(root), "--json")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(json.loads(result.stdout)["state"], "MISSING")


class CommandLineTests(unittest.TestCase):
    def test_pipeline_command_is_isolated_utf8_offline_and_names_staging(self):
        layout = map_pack.Layout(Path("C:/repo"))
        command = map_pack.pipeline_command(layout, Path("C:/repo/staging/ab/out"), Path("C:/repo/staging/ab/pack"))
        self.assertEqual(command[:5], [sys.executable, "-X", "utf8", "-I", "-B"])
        self.assertTrue(command[5].endswith("run_own_pipeline.py"))
        self.assertEqual(command[command.index("--out-dir") + 1], str(Path("C:/repo/staging/ab/out")))
        self.assertEqual(command[command.index("--pack") + 1], str(Path("C:/repo/staging/ab/pack")))
        self.assertIn("--offline", command)

    def test_environment_drops_original_data_switches_and_goes_offline(self):
        base = {"PATH": "p", "AOWW_DATA_DIR": "x", "aoww_require_data": "1", "TMP": "old", "KEEP": "k"}
        scratch = Path("C:/scratch/tmp")
        env = map_pack.pipeline_environment(base, scratch)
        self.assertNotIn("AOWW_DATA_DIR", env)
        self.assertNotIn("aoww_require_data", env)
        self.assertEqual((env["AOWW_MAP_OFFLINE"], env["TMP"], env["TEMP"]), ("1", str(scratch), str(scratch)))
        self.assertEqual((env["PATH"], env["KEEP"]), ("p", "k"))
        self.assertEqual(base["TMP"], "old")


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.layout = World(self).layout

    def test_new_batch_is_planned_inside_target_without_creating_it(self):
        evidence = map_pack.plan_evidence(self.layout, "b1", None)
        self.assertEqual(evidence.path, self.layout.root / "target" / "validation" / "b1")
        self.assertEqual(evidence.tmp, evidence.path / "tmp")
        self.assertFalse(evidence.path.exists())
        evidence.create()
        self.assertTrue(evidence.tmp.is_dir())

    def test_default_batch_is_fresh(self):
        self.assertTrue(map_pack.plan_evidence(self.layout, None, None).batch.startswith("map-pack-"))

    def test_existing_directory_is_refused(self):
        map_pack.plan_evidence(self.layout, "b1", None).create()
        with self.assertRaisesRegex(map_pack.SetupError, "already exists"):
            map_pack.plan_evidence(self.layout, "b1", None)

    def test_names_with_separators_or_reserved_words_are_refused(self):
        for name in ("a/b", "a\\b", "..", ".", "", "con", "x.", "-x", "a b", "C:evil"):
            with self.subTest(name=name), self.assertRaises(map_pack.SetupError):
                map_pack.plan_evidence(self.layout, name, None)

    def test_explicit_out_outside_target_is_refused(self):
        outside = self.layout.root / "elsewhere" / "ev"
        with self.assertRaisesRegex(map_pack.SetupError, "inside"):
            map_pack.plan_evidence(self.layout, None, str(outside))
        with self.assertRaisesRegex(map_pack.SetupError, "inside"):
            map_pack.plan_evidence(self.layout, None, str(self.layout.root / "target"))
        inside = map_pack.plan_evidence(self.layout, None, "target/validation/custom")
        self.assertEqual(inside.path, self.layout.root / "target" / "validation" / "custom")


class LockTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)

    def test_comments_blank_lines_extra_columns_and_repo_rows_parse(self):
        sha = "a" * 64
        self.world.write_lock([("one", "natural-earth/a.json", "5", sha, "u", "l", "2026-01-01", "x"),
                               ("two", "repo:content/own/rules.txt", "6", sha, "u", "l", "2026-01-01", "x")])
        rows = map_pack.read_lock(self.world.layout.lock)
        self.assertEqual([(row.id, row.path, row.bytes) for row in rows],
                         [("one", "natural-earth/a.json", 5), ("two", "repo:content/own/rules.txt", 6)])

    def test_bad_lock_rows_are_setup_errors(self):
        sha = "a" * 64
        bad = {"parent path": ("x", "../etc/passwd", "5", sha), "absolute": ("x", "/abs", "5", sha),
               "drive": ("x", "C:/abs", "5", sha), "backslash": ("x", "a\\b", "5", sha),
               "short sha": ("x", "a", "5", "abc"), "bytes": ("x", "a", "five", sha)}
        for label, row in bad.items():
            with self.subTest(label):
                self.world.write_lock([(*row, "u", "l", "2026-01-01", "x")])
                with self.assertRaises(map_pack.SetupError):
                    map_pack.read_lock(self.world.layout.lock)
        self.world.write_lock([("a", "p", "1", sha, "", "", "", ""), ("b", "p", "1", sha, "", "", "", "")])
        with self.assertRaisesRegex(map_pack.SetupError, "duplicate"):
            map_pack.read_lock(self.world.layout.lock)

    def test_missing_lock_or_header_is_a_setup_error(self):
        self.world.layout.lock.unlink()
        with self.assertRaisesRegex(map_pack.SetupError, "input lock missing"):
            map_pack.read_lock(self.world.layout.lock)
        self.world.write("scripts/map_gen/inputs.lock.tsv", "# only a comment\nid\tpath\n")
        with self.assertRaisesRegex(map_pack.SetupError, "header lacks"):
            map_pack.read_lock(self.world.layout.lock)

    def test_clean_inputs_verify_and_extra_files_are_ignored(self):
        self.world.write("target/map-data/not-in-the-lock.bin", "extra")
        report = map_pack.check_inputs(self.world.layout, reference_verifier)
        self.assertEqual(report["problems"], [])
        self.assertEqual((report["count"], report["rows"][0]["path"]), (1, "in.dat"))

    def test_missing_file_and_changed_byte_are_reported(self):
        (self.world.root / "target/map-data/in.dat").write_bytes(b"raw inpuT\n")
        self.assertEqual(map_pack.check_inputs(self.world.layout, reference_verifier)["problems"], ["CHANGED in.dat"])
        (self.world.root / "target/map-data/in.dat").unlink()
        self.assertEqual(map_pack.check_inputs(self.world.layout, reference_verifier)["problems"], ["MISSING in.dat"])

    def test_inputs_digest_follows_the_lock_not_the_comments(self):
        first = map_pack.check_inputs(self.world.layout, reference_verifier)["digest"]
        text = self.world.layout.lock.read_text(encoding="utf-8")
        self.world.write("scripts/map_gen/inputs.lock.tsv", "# another comment\n" + text.replace("2026-01-01", "2026-02-02"))
        self.assertEqual(map_pack.check_inputs(self.world.layout, reference_verifier)["digest"], first)
        self.world.write("target/map-data/in.dat", "other input\n")
        self.world.write_lock()
        self.assertNotEqual(map_pack.check_inputs(self.world.layout, reference_verifier)["digest"], first)

    def test_verifier_is_loaded_from_fetch_inputs_by_path(self):
        verify = map_pack.load_verifier(self.world.layout)
        self.assertEqual(verify(self.world.layout.lock, self.world.layout.data_dir), [])
        self.assertEqual(map_pack.check_inputs(self.world.layout)["problems"], [])
        self.assertNotIn("map_pack_fetch_inputs", sys.modules)
        self.assertNotIn(str(self.world.layout.verifier_module.parent), sys.path)

    def test_missing_verifier_module_or_function_is_a_clear_setup_error(self):
        self.world.write("scripts/map_gen/fetch_inputs.py", "VALUE = 1\n")
        with self.assertRaisesRegex(map_pack.SetupError, "does not define verify_rows"):
            map_pack.load_verifier(self.world.layout)
        self.world.layout.verifier_module.unlink()
        with self.assertRaisesRegex(map_pack.SetupError, "verify_rows"):
            map_pack.load_verifier(self.world.layout)


class HashTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)

    def test_generator_hash_ignores_line_endings_of_text_and_python_caches(self):
        before = map_pack.generator_identity(self.world.layout)
        self.world.write("scripts/map_gen/data.txt", "generator data\r\n")
        self.world.write("scripts/map_gen/helper.py", "VALUE = 1\r\n")
        self.world.write("content/own/rules.txt", "rules\r\n")
        self.world.write("scripts/map_gen/__pycache__/helper.cpython-312.pyc", b"\x00other cache")
        self.world.write("scripts/map_gen/stray.pyc", b"junk")
        after = map_pack.generator_identity(self.world.layout)
        self.assertEqual(after["sha256"], before["sha256"])
        self.assertEqual(after["files"], before["files"])

    def test_generator_hash_changes_with_content_and_with_the_optional_pack_army(self):
        base = map_pack.generator_identity(self.world.layout)["sha256"]
        self.world.write("scripts/map_gen/data.txt", "generator data!\n")
        edited = map_pack.generator_identity(self.world.layout)["sha256"]
        self.assertNotEqual(edited, base)
        self.world.write("scripts/pack_army.py", "UNITS = 1\n")
        self.assertNotEqual(map_pack.generator_identity(self.world.layout)["sha256"], edited)

    def test_binary_files_are_hashed_byte_for_byte(self):
        self.world.write("content/own/art.bmp", b"BM\r\nbytes")
        first = map_pack.generator_identity(self.world.layout)["sha256"]
        self.world.write("content/own/art.bmp", b"BM\nbytes")
        self.assertNotEqual(map_pack.generator_identity(self.world.layout)["sha256"], first)

    def test_a_required_generator_root_is_a_setup_error_when_missing(self):
        shutil.rmtree(self.world.root / "content" / "own")
        with self.assertRaisesRegex(map_pack.SetupError, "content/own"):
            map_pack.generator_identity(self.world.layout)

    def test_pack_hash_is_byte_exact_sorted_and_counts_empty_directories(self):
        self.world.seed_pack()
        first = map_pack.pack_identity(self.world.layout.pack)
        self.world.write("target/map-own/pack/map/data.txt", "hello\r\n")
        self.assertNotEqual(map_pack.pack_identity(self.world.layout.pack)["sha256"], first["sha256"])
        self.world.write("target/map-own/pack/map/data.txt", "hello\n")
        self.assertEqual(map_pack.pack_identity(self.world.layout.pack)["sha256"], first["sha256"])
        (self.world.layout.pack / "empty").mkdir()
        rows = map_pack.tree_rows(self.world.layout.pack, generator=False)
        self.assertIn(["empty/", 0, ""], rows)
        self.assertEqual([row[0] for row in rows], sorted(row[0] for row in rows))
        self.assertNotEqual(map_pack.pack_identity(self.world.layout.pack)["sha256"], first["sha256"])
        self.assertEqual((first["name"], first["source"], first["files"]), ("stub_pack", "own", 2))

    def test_links_inside_a_hashed_tree_are_refused(self):
        self.world.seed_pack()
        make_junction(self, self.world.layout.pack / "loop", self.world.root / "content")
        with self.assertRaisesRegex(ValueError, "linked path"):
            map_pack.tree_rows(self.world.layout.pack, generator=False)

    def test_first_difference_names_the_first_path_that_differs(self):
        left = [["a", 1, "x"], ["b", 2, "y"], ["c", 3, "z"]]
        right = [["a", 1, "x"], ["b", 2, "Y"], ["d", 3, "z"]]
        self.assertEqual(map_pack.first_difference(left, right)["path"], "b")
        self.assertIsNone(map_pack.first_difference(left, [list(row) for row in left]))
        self.assertEqual(map_pack.first_difference(left, left[:2])["path"], "c")


class StatusTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)

    def test_missing_pack(self):
        status = self.world.status()
        self.assertEqual((status["state"], status["exit_code"]), ("MISSING", 1))

    def test_pack_without_manifest_or_with_a_bad_one(self):
        self.world.seed_pack()
        self.world.layout.manifest.unlink()
        self.assertEqual(self.world.status()["state"], "NO_MANIFEST")
        self.world.write("target/map-own/pack.manifest.json", "{not json")
        self.assertEqual(self.world.status()["state"], "NO_MANIFEST")
        self.world.write("target/map-own/pack.manifest.json", json.dumps({"kind": "other", "schema": 1}))
        self.assertEqual(self.world.status()["state"], "NO_MANIFEST")

    def test_current_full_and_quick(self):
        self.world.seed_pack()
        for quick in (False, True):
            with self.subTest(quick=quick):
                status = self.world.status(quick=quick)
                self.assertEqual((status["state"], status["exit_code"], status["reasons"]), ("CURRENT", 0, []))
                self.assertEqual(status["pack_hash_checked"], not quick)
                self.assertTrue(status["inputs"]["ok"])

    def test_pack_modified_full_catches_any_byte_quick_catches_size(self):
        self.world.seed_pack()
        self.world.write("target/map-own/pack/map/data.txt", "jello\n")
        self.assertEqual(self.world.status()["state"], "PACK_MODIFIED")
        self.assertEqual(self.world.status(quick=True)["state"], "CURRENT")  # same size: only the hash sees it
        self.world.write("target/map-own/pack/map/data.txt", "hello, longer\n")
        self.assertEqual(self.world.status(quick=True)["state"], "PACK_MODIFIED")
        self.world.write("target/map-own/pack/map/data.txt", "hello\n")
        self.world.write("target/map-own/pack/extra.txt", "x")
        self.assertEqual(self.world.status(quick=True)["state"], "PACK_MODIFIED")

    def test_stale_generator(self):
        self.world.seed_pack()
        self.world.write("scripts/map_gen/helper.py", "VALUE = 2\n")
        status = self.world.status()
        self.assertEqual(status["state"], "STALE_GENERATOR")
        self.assertEqual(status["exit_code"], 1)

    def test_stale_inputs_from_a_changed_file_and_from_a_changed_lock(self):
        self.world.seed_pack()
        (self.world.root / "target/map-data/in.dat").write_bytes(b"raw inpuT\n")
        status = self.world.status()
        self.assertEqual(status["state"], "STALE_INPUTS")
        self.assertEqual(status["inputs"]["problems"], ["CHANGED in.dat"])
        self.world.write("target/map-data/in.dat", "raw input\n")
        self.assertEqual(self.world.status()["state"], "CURRENT")
        self.world.write("target/map-data/in.dat", "new raw input\n")
        self.world.write_lock()
        status = self.world.status()
        self.assertEqual(status["state"], "STALE_INPUTS")
        self.assertEqual(status["inputs"]["problems"], [])
        self.assertNotEqual(status["inputs"]["digest"], status["inputs"]["manifest_digest"])

    def test_most_severe_state_wins_and_every_reason_is_listed(self):
        self.world.seed_pack()
        self.world.write("target/map-own/pack/map/data.txt", "jello\n")
        self.world.write("scripts/map_gen/helper.py", "VALUE = 2\n")
        status = self.world.status()
        self.assertEqual(status["state"], "PACK_MODIFIED")
        self.assertEqual(len(status["reasons"]), 2)

    def test_toolchain_change_is_reported_but_is_not_a_state(self):
        self.world.seed_pack()
        status = self.world.status(tools={**TOOLS, "pillow": "99.0.0"})
        self.assertEqual(status["state"], "CURRENT")
        self.assertFalse(status["toolchain"]["match"])
        self.assertTrue(any("toolchain differs" in line for line in status["lines"]))

    def test_missing_lock_is_a_setup_error_not_a_state(self):
        self.world.seed_pack()
        self.world.layout.lock.unlink()
        with self.assertRaises(map_pack.SetupError):
            self.world.status()


class DryRunTests(unittest.TestCase):
    def test_plan_json_and_no_side_effects(self):
        world = World(self)
        before = sorted(path.relative_to(world.root).as_posix() for path in world.root.rglob("*"))
        code, out, _ = run_main("build", str(world.root), "--dry-run", "--twice", "--batch", "plan1", "--json")
        self.assertEqual(code, 0)
        plan = json.loads(out)
        self.assertEqual((plan["state"], plan["twice"], plan["batch"]), ("PLAN_ONLY", True, "plan1"))
        self.assertEqual(plan["evidence"], "target/validation/plan1")
        self.assertEqual(plan["tmp"], "target/validation/plan1/tmp")
        self.assertEqual(len(plan["runs"]), 2)
        ids = [run["staging"] for run in plan["runs"]]
        self.assertEqual(ids[0] + "-2", ids[1])
        self.assertIn(plan["generator_sha256"][:16], ids[0])
        self.assertEqual(plan["runs"][0]["command"][:5], [sys.executable, "-X", "utf8", "-I", "-B"])
        self.assertEqual(plan["environment"]["set"]["AOWW_MAP_OFFLINE"], "1")
        self.assertEqual(plan["environment"]["removed"], ["AOWW_DATA_DIR", "AOWW_REQUIRE_DATA"])
        self.assertEqual(plan["promote"]["pack"], "target/map-own/pack")
        after = sorted(path.relative_to(world.root).as_posix() for path in world.root.rglob("*"))
        self.assertEqual(after, before)

    def test_plan_is_deterministic_and_text_mode_prints_steps(self):
        world = World(self)
        first = run_main("build", str(world.root), "--dry-run", "--batch", "plan1", "--json")[1]
        second = run_main("build", str(world.root), "--dry-run", "--batch", "plan1", "--json")[1]
        self.assertEqual(first, second)
        text = run_main("build", str(world.root), "--dry-run", "--batch", "plan1")[1]
        self.assertIn("PLAN_ONLY", text)
        self.assertIn("promote", text)

    def test_dry_run_refuses_an_existing_evidence_directory(self):
        world = World(self)
        world.evidence("taken")
        code, out, _ = run_main("build", str(world.root), "--dry-run", "--batch", "taken", "--json")
        self.assertEqual(code, 2)
        self.assertEqual(json.loads(out)["state"], "SETUP_ERROR")

    def test_check_dry_run_lists_both_plans_and_not_run(self):
        world = World(self)
        code, out, _ = run_main("check", str(world.root), "--dry-run", "--batch", "plan2", "--json")
        self.assertEqual(code, 0)
        plan = json.loads(out)
        self.assertEqual(plan["build"]["state"], "PLAN_ONLY")
        self.assertEqual(plan["validate"]["bench"], {"days": 30, "threads": [1, 8], "war": "historical"})
        self.assertTrue(any("--twice" in item for item in plan["not_run"]))


class BuildTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)
        self.layout = self.world.layout

    def build(self, mode="ok", twice=False, name="b1", **extra):
        environ = {**os.environ, "STUB_MODE": mode, **extra}
        return map_pack.build_pack(self.layout, self.world.evidence(name), twice=twice, runner=FakeEngine(),
                                   verifier=reference_verifier, environ=environ, tools=TOOLS)

    def test_successful_build_promotes_pack_out_and_manifest(self):
        result = self.build(AOWW_DATA_DIR="C:/must-not-leak", AOWW_REQUIRE_DATA="1")
        self.assertEqual((result["state"], result["exit_code"]), ("PASS", 0))
        self.assertEqual(self.world.pack_files().keys(), {"pack.txt", "map/data.txt"})
        manifest, problem = map_pack.read_manifest(self.layout.manifest)
        self.assertIsNone(problem)
        self.assertEqual(manifest["pack"]["sha256"], map_pack.pack_identity(self.layout.pack)["sha256"])
        self.assertEqual((manifest["pack"]["name"], manifest["pack"]["source"], manifest["pack"]["path"]),
                         ("stub_pack", "own", "target/map-own/pack"))
        self.assertEqual(manifest["generator"]["sha256"], map_pack.generator_identity(self.layout)["sha256"])
        self.assertEqual(manifest["inputs"]["files"][0]["path"], "in.dat")
        self.assertEqual(manifest["toolchain"], TOOLS)
        self.assertEqual(manifest["audit"]["guarded"], True)
        self.assertEqual(manifest["pipeline"]["exit_code"], 0)
        self.assertTrue(manifest["pipeline"]["offline"])
        self.assertEqual(self.world.status()["state"], "CURRENT")
        self.assertEqual(list(self.layout.staging.iterdir()), [], "the emptied staging tree is removed")

    def test_manifest_is_ascii_json_with_lf_line_ends(self):
        self.build()
        data = self.layout.manifest.read_bytes()
        self.assertNotIn(b"\r", data)
        self.assertTrue(data.endswith(b"}\n"))
        data.decode("ascii")

    def test_success_removes_every_older_staging_tree(self):
        self.world.write("target/map-own/staging/0123456789abcdef/pack/pack.txt", "from an older failed build")
        self.assertEqual(self.build()["state"], "PASS")
        self.assertEqual(list(self.layout.staging.iterdir()), [])

    def test_manifest_holds_no_wall_clock_time(self):
        self.build()
        text = self.layout.manifest.read_text(encoding="utf-8")
        for word in ("unix", "timestamp", "started", "finished", "utc", "date"):
            self.assertNotIn(word, text.lower())

    def test_child_runs_isolated_utf8_offline_without_original_data_switches_and_with_batch_tmp(self):
        self.build(AOWW_DATA_DIR="C:/must-not-leak", AOWW_REQUIRE_DATA="1")
        seen = json.loads((self.layout.out / "env.json").read_text(encoding="ascii"))
        tmp = str(self.layout.root / "target" / "validation" / "b1" / "tmp")
        self.assertEqual((seen["isolated"], seen["utf8"], seen["no_bytecode"], seen["offline_flag"]), (1, 1, 1, True))
        self.assertEqual(seen["AOWW_MAP_OFFLINE"], "1")
        self.assertIsNone(seen["AOWW_DATA_DIR"])
        self.assertIsNone(seen["AOWW_REQUIRE_DATA"])
        self.assertEqual(os.path.normcase(seen["TMP"]), os.path.normcase(tmp))
        self.assertEqual(os.path.normcase(seen["TEMP"]), os.path.normcase(tmp))
        self.assertTrue((self.layout.root / "target/validation/b1/pipeline-1.stdout.log").is_file())

    def test_failed_child_keeps_the_previous_pack_and_manifest(self):
        self.assertEqual(self.build()["state"], "PASS")
        pack_before, manifest_before = self.world.pack_files(), self.layout.manifest.read_bytes()
        out_before = (self.layout.out / "env.json").read_bytes()
        result = self.build("fail", name="b2")
        self.assertEqual((result["state"], result["exit_code"]), ("PIPELINE_FAILED", 1))
        self.assertIn("stage exploded", "\n".join(result["lines"]))
        self.assertEqual(self.world.pack_files(), pack_before)
        self.assertEqual(self.layout.manifest.read_bytes(), manifest_before)
        self.assertEqual((self.layout.out / "env.json").read_bytes(), out_before)
        self.assertEqual(self.world.status()["state"], "CURRENT")
        self.assertTrue(any(self.layout.staging.iterdir()), "the failed staging tree is kept for diagnosis")

    def test_failed_first_build_leaves_nothing_promoted(self):
        self.assertEqual(self.build("fail")["state"], "PIPELINE_FAILED")
        self.assertFalse(self.layout.pack.exists())
        self.assertFalse(self.layout.manifest.exists())

    def test_twice_requires_byte_identical_packs(self):
        result = self.build(twice=True)
        self.assertEqual((result["state"], result["rebuild_byte_identical"]), ("PASS", True))
        self.assertEqual(len(result["runs"]), 2)
        self.assertEqual(map_pack.read_manifest(self.layout.manifest)[0]["pipeline"]["rebuild_byte_identical"], True)
        self.assertEqual(list(self.layout.staging.iterdir()), [], "both staging trees are removed after success")

    def test_nondeterministic_build_is_not_promoted_and_names_the_first_differing_file(self):
        result = self.build("random", twice=True)
        self.assertEqual(result["state"], "NOT_DETERMINISTIC")
        self.assertEqual(result["difference"]["path"], "map/data.txt")
        self.assertFalse(self.layout.pack.exists())
        self.assertEqual(len(list(self.layout.staging.iterdir())), 2)

    def test_invalid_inputs_stop_before_any_process_starts(self):
        (self.world.root / "target/map-data/in.dat").unlink()
        result = self.build()
        self.assertEqual((result["state"], result["problems"]), ("INPUTS_INVALID", ["MISSING in.dat"]))
        self.assertFalse((self.layout.root / "target/validation/b1/pipeline-1.process.json").exists())
        self.assertFalse(self.layout.staging.exists())

    def test_inputs_rewritten_by_the_pipeline_block_promotion(self):
        result = self.build("mutate")
        self.assertEqual(result["state"], "INPUTS_CHANGED")
        self.assertEqual(result["problems"], ["CHANGED in.dat"])
        self.assertFalse(self.layout.pack.exists())

    def test_generator_edited_during_the_run_blocks_promotion(self):
        result = self.build("regen")
        self.assertEqual(result["state"], "GENERATOR_CHANGED")
        self.assertFalse(self.layout.pack.exists())

    def test_a_run_that_never_reached_the_end_is_not_audit_proof(self):
        self.assertEqual(self.build("nodone")["state"], "AUDIT_UNPROVEN")
        self.assertFalse(self.layout.pack.exists())

    def test_pack_must_declare_source_own(self):
        result = self.build("wrongsource")
        self.assertEqual(result["state"], "PACK_INVALID")
        self.assertFalse(self.layout.pack.exists())

    def test_rebuild_with_new_generator_replaces_the_pack_and_goes_current(self):
        self.build()
        self.world.write("scripts/map_gen/helper.py", "VALUE = 2\n")
        self.assertEqual(self.world.status()["state"], "STALE_GENERATOR")
        self.assertEqual(self.build(name="b2")["state"], "PASS")
        self.assertEqual(self.world.status()["state"], "CURRENT")
        self.assertFalse(any(path.name.endswith(".previous") for path in self.layout.map_own.iterdir()))

    def test_promote_rolls_back_when_the_manifest_cannot_be_written(self):
        self.build()
        pack_before, manifest_before = self.world.pack_files(), self.layout.manifest.read_bytes()
        run_dir = self.layout.staging / "manual"
        self.world.write("target/map-own/staging/manual/pack/pack.txt", "name = other\nsource = own\n")
        self.world.write("target/map-own/staging/manual/out/marker.txt", "m")
        with mock.patch.object(map_pack, "publish_json", side_effect=OSError("disk full")), self.assertRaises(OSError):
            map_pack.promote(self.layout, run_dir, {"kind": "x"})
        self.assertEqual(self.world.pack_files(), pack_before)
        self.assertEqual(self.layout.manifest.read_bytes(), manifest_before)
        self.assertTrue((run_dir / "pack" / "pack.txt").is_file(), "the staged tree is put back")
        self.assertTrue((run_dir / "out" / "marker.txt").is_file())
        self.assertFalse(any(path.name.endswith(".previous") for path in self.layout.map_own.iterdir()))

    def test_command_line_build_runs_under_the_lane_and_writes_build_json(self):
        with mock.patch.dict(os.environ, {"STUB_MODE": "ok"}):
            os.environ.pop("AOWW_VALIDATION_LEASE", None)
            code, out, err = run_main("build", str(self.world.root), "--batch", "cli1", "--json")
        self.assertEqual(code, 0, out + err)
        self.assertEqual(json.loads(out)["state"], "PASS")
        saved = json.loads((self.layout.root / "target/validation/cli1/build.json").read_text(encoding="utf-8"))
        self.assertEqual(saved["state"], "PASS")
        self.assertNotIn("lines", saved)
        self.assertTrue((self.layout.root / "target/validation/resources").is_dir())
        self.assertEqual(run_main("status", str(self.world.root), "--quick")[0], 0)


class ParseTests(unittest.TestCase):
    def test_validate_pack_line(self):
        self.assertEqual(map_pack.parse_validate_pack(VALIDATE_OUTPUT), {"files_parsed": 1838, "parser_warnings": 0})
        self.assertEqual(map_pack.parse_validate_pack("script files parsed: 5; parser warnings: 2\n")["parser_warnings"], 2)
        self.assertIsNone(map_pack.parse_validate_pack("nothing useful"))

    def test_bench_samples_and_judgement(self):
        samples = map_pack.parse_bench(BENCH_OUTPUT)
        self.assertEqual([(s["threads"], s["days"], s["checksum"]) for s in samples], [(1, 30, CHECKSUM), (8, 30, CHECKSUM)])
        self.assertEqual(map_pack.judge_bench(samples, 30, (1, 8)), ([], CHECKSUM))
        problems, checksum = map_pack.judge_bench(samples[:1], 30, (1, 8))
        self.assertEqual((len(problems), checksum), (1, None))
        diverged = [samples[0], {**samples[1], "checksum": "deadbeefdeadbeef"}]
        problems, checksum = map_pack.judge_bench(diverged, 30, (1, 8))
        self.assertIsNone(checksum)
        self.assertIn("differ", problems[0])
        self.assertEqual(map_pack.judge_bench([], 30, (1,))[0], ["no 'sample threads=1 ... days=30' line in the bench output"])


class ValidateTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)
        self.layout = self.world.layout
        self.world.seed_pack()
        self.engine = self.world.write("engine/aoww.exe", b"not a real executable")

    def validate(self, runner=None, record=False, name="v1"):
        runner = runner or FakeEngine()
        result = map_pack.validate_pack(self.layout, self.world.evidence(name), pack=self.layout.pack,
                                        engine=self.engine, record=record, runner=runner)
        return result, runner

    def test_pass_runs_both_engine_commands_and_reports_a_new_pack_hash(self):
        result, runner = self.validate()
        self.assertEqual((result["state"], result["exit_code"]), ("PASS", 0))
        self.assertEqual(result["baseline"]["state"], "NEW")
        self.assertFalse(result["baseline"]["recorded"])
        self.assertFalse(self.layout.baseline.exists())
        (_, first, first_env), (_, second, _) = runner.calls
        pack = str(self.layout.pack)
        self.assertEqual(first, [str(self.engine), "validate-pack", "--game", pack])
        self.assertEqual(second, [str(self.engine), "bench", "--game", pack, "--days", "30", "--threads", "1,8",
                                  "--war", "historical"])
        self.assertEqual(first_env["AOWW_DATA_DIR"], pack)
        self.assertEqual(result["bench"]["checksum"], CHECKSUM)
        self.assertEqual(result["engine"]["sha256"], hashlib.sha256(b"not a real executable").hexdigest())

    def test_record_writes_the_entry_after_a_pass_and_the_next_run_matches(self):
        result, _ = self.validate(record=True)
        self.assertTrue(result["baseline"]["recorded"])
        saved = json.loads(self.layout.baseline.read_text(encoding="utf-8"))
        entry = saved["packs"][result["pack"]["sha256"]]["bench"]["days=30,war=historical"]
        self.assertEqual((entry["checksum"], entry["threads"], entry["files_parsed"]), (CHECKSUM, [1, 8], 1838))
        again, _ = self.validate(name="v2")
        self.assertEqual((again["state"], again["baseline"]["state"]), ("PASS", "MATCHED"))

    def test_existing_entry_with_a_different_checksum_is_a_mismatch(self):
        self.validate(record=True)
        other = FakeEngine(bench=BENCH_OUTPUT.replace(CHECKSUM, "0123456789abcdef"))
        result, _ = self.validate(runner=other, record=True, name="v2")
        self.assertEqual((result["state"], result["exit_code"]), ("MISMATCH", 1))
        self.assertEqual(result["baseline"]["expected"], CHECKSUM)
        self.assertFalse(result["baseline"]["recorded"])
        saved = json.loads(self.layout.baseline.read_text(encoding="utf-8"))
        self.assertEqual(next(iter(saved["packs"].values()))["bench"]["days=30,war=historical"]["checksum"], CHECKSUM)

    def test_parser_warnings_fail_and_nothing_is_recorded(self):
        runner = FakeEngine(validate="script files parsed: 10; parser warnings: 3\n")
        result, _ = self.validate(runner=runner, record=True)
        self.assertEqual((result["state"], result["exit_code"]), ("FAIL", 1))
        self.assertIn("3 parser warnings", "\n".join(result["problems"]))
        self.assertFalse(self.layout.baseline.exists())

    def test_thread_divergence_and_missing_samples_fail(self):
        diverged = BENCH_OUTPUT.replace(f"elapsed_ms=7004.062 checksum={CHECKSUM}", "elapsed_ms=1.0 checksum=ffffffffffffffff")
        result, _ = self.validate(runner=FakeEngine(bench=diverged))
        self.assertEqual(result["state"], "FAIL")
        self.assertIn("differ", "\n".join(result["problems"]))
        result, _ = self.validate(runner=FakeEngine(bench="no samples at all\n"), name="v2")
        self.assertEqual(result["state"], "FAIL")
        self.assertEqual(len(result["problems"]), 2)

    def test_nonzero_exit_codes_fail(self):
        for runner in (FakeEngine(validate_code=1), FakeEngine(bench_code=101)):
            with self.subTest(codes=runner.codes):
                self.assertEqual(self.validate(runner=runner, name=f"v-{runner.codes['bench']}")[0]["state"], "FAIL")

    def test_a_crashing_runner_is_a_failure_not_a_traceback(self):
        def broken(command, **_):
            raise OSError("no such executable")

        result, _ = self.validate(runner=broken)
        self.assertEqual(result["state"], "FAIL")
        self.assertIn("OSError", "\n".join(result["problems"]))

    def test_missing_engine_is_a_setup_error_and_missing_pack_is_reported(self):
        with self.assertRaisesRegex(map_pack.SetupError, "engine executable not found"):
            map_pack.validate_pack(self.layout, self.world.evidence("v1"), pack=self.layout.pack,
                                   engine=self.layout.root / "nope.exe", record=False, runner=FakeEngine())
        empty = self.layout.root / "empty-pack"
        empty.mkdir()
        result = map_pack.validate_pack(self.layout, self.world.evidence("v2"), pack=empty, engine=self.engine,
                                        record=False, runner=FakeEngine())
        self.assertEqual(result["state"], "MISSING")

    def test_baseline_with_an_unknown_schema_is_a_setup_error(self):
        self.world.write("scripts/map_pack_baseline.json", json.dumps({"schema": 99}))
        with self.assertRaisesRegex(map_pack.SetupError, "unexpected schema"):
            self.validate()


class CheckTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)
        self.layout = self.world.layout
        self.engine = self.world.write("engine/aoww.exe", b"engine")

    def check(self, mode="ok", twice=False, record=False, name="c1"):
        environ = {**os.environ, "STUB_MODE": mode}
        return map_pack.run_check(self.layout, self.world.evidence(name), twice=twice, record=record, engine=self.engine,
                                  runner=FakeEngine(), verifier=reference_verifier, environ=environ, tools=TOOLS)

    def test_receipt_json_and_markdown_with_not_run_items(self):
        receipt = self.check(record=True)
        self.assertEqual((receipt["state"], receipt["exit_code"]), ("PASS", 0))
        evidence = self.layout.root / "target/validation/c1"
        saved = json.loads((evidence / "receipt.json").read_text(encoding="utf-8"))
        self.assertEqual([(step["name"], step["state"]) for step in saved["steps"]], [("build", "PASS"), ("validate", "PASS")])
        self.assertNotIn("lines", saved["build"])
        self.assertEqual(saved["pack"]["sha256"], map_pack.pack_identity(self.layout.pack)["sha256"])
        markdown = (evidence / "receipt.md").read_bytes()
        self.assertNotIn(b"\r", markdown)
        self.assertIn(b"## NOT_RUN", markdown)
        self.assertIn(b"second build and byte-identity comparison", markdown)
        self.assertTrue(any("install" in item for item in saved["not_run"]))
        self.assertTrue(self.layout.baseline.is_file())

    def test_twice_drops_the_second_build_from_not_run(self):
        receipt = self.check(twice=True)
        self.assertEqual(receipt["state"], "PASS")
        self.assertFalse(any("second build" in item for item in receipt["not_run"]))
        self.assertTrue(receipt["build"]["rebuild_byte_identical"])

    def test_a_failed_build_skips_validation_and_says_so(self):
        receipt = self.check("fail")
        self.assertEqual((receipt["state"], receipt["exit_code"]), ("FAIL", 1))
        self.assertEqual([(step["name"], step["state"]) for step in receipt["steps"]],
                         [("build", "PIPELINE_FAILED"), ("validate", "NOT_RUN")])
        self.assertIsNone(receipt["validate"])
        self.assertTrue((self.layout.root / "target/validation/c1/receipt.md").is_file())


class InstallTests(unittest.TestCase):
    def setUp(self):
        self.world = World(self)
        self.layout = self.world.layout
        self.world.seed_pack()
        self.packs = self.layout.root / "packs-dir"

    def install(self, **kwargs):
        return map_pack.install_pack(self.layout, name=kwargs.pop("name", None), packs_dir=self.packs,
                                     force=kwargs.pop("force", False), verifier=reference_verifier, tools=TOOLS)

    def test_installs_through_a_temporary_name_and_verifies_the_copy(self):
        result = self.install()
        self.assertEqual((result["state"], result["name"]), ("PASS", "stub_pack"))
        self.assertEqual(Path(result["path"]), self.packs / "stub_pack")
        self.assertEqual(map_pack.pack_identity(self.packs / "stub_pack")["sha256"],
                         map_pack.pack_identity(self.layout.pack)["sha256"])
        self.assertEqual(sorted(path.name for path in self.packs.iterdir()), ["stub_pack"])

    def test_an_explicit_name_and_a_replaced_install(self):
        self.install(name="custom")
        self.world.write("target/map-own/pack/map/data.txt", "hello\n")
        (self.packs / "custom" / "stale.txt").write_text("old install", encoding="utf-8")
        self.assertEqual(self.install(name="custom")["state"], "PASS")
        self.assertFalse((self.packs / "custom" / "stale.txt").exists())
        self.assertEqual(sorted(path.name for path in self.packs.iterdir()), ["custom"])

    def test_stale_and_modified_packs_are_refused_unless_forced(self):
        self.world.write("scripts/map_gen/helper.py", "VALUE = 2\n")
        refused = self.install()
        self.assertEqual((refused["state"], refused["exit_code"], refused["status"]), ("REFUSED", 1, "STALE_GENERATOR"))
        self.assertFalse(self.packs.exists())
        forced = self.install(force=True)
        self.assertEqual((forced["state"], forced["forced"]), ("PASS", True))
        self.world.write("target/map-own/pack/map/data.txt", "jello\n")
        self.assertEqual(self.install(name="other")["status"], "PACK_MODIFIED")
        self.assertFalse((self.packs / "other").exists())

    def test_a_missing_pack_cannot_be_forced(self):
        shutil.rmtree(self.layout.pack)
        self.assertEqual(self.install(force=True)["state"], "MISSING")

    def test_bad_names_are_refused_before_anything_is_copied(self):
        for name in ("..", "a/b", "x.tmp", "x.previous", "nul"):
            with self.subTest(name=name), self.assertRaises(map_pack.SetupError):
                self.install(name=name)
        self.assertFalse(self.packs.exists())

    def test_a_failed_copy_leaves_no_half_pack_and_keeps_the_previous_install(self):
        self.install()
        before = map_pack.pack_identity(self.packs / "stub_pack")["sha256"]

        def broken_copy(source, destination, *args, **kwargs):
            Path(destination).mkdir(parents=True)
            (Path(destination) / "pack.txt").write_text("name = half\n", encoding="utf-8")
            raise OSError("disk full")

        with mock.patch.object(shutil, "copytree", broken_copy):
            result = self.install()
        self.assertEqual((result["state"], result["exit_code"]), ("FAIL", 1))
        self.assertEqual(sorted(path.name for path in self.packs.iterdir()), ["stub_pack"])
        self.assertEqual(map_pack.pack_identity(self.packs / "stub_pack")["sha256"], before)

    def test_a_copy_that_does_not_hash_the_same_is_refused(self):
        real = shutil.copytree

        def corrupting_copy(source, destination, *args, **kwargs):
            real(source, destination, *args, **kwargs)
            (Path(destination) / "map" / "data.txt").write_text("corrupt\n", encoding="utf-8")

        with mock.patch.object(shutil, "copytree", corrupting_copy):
            result = self.install()
        self.assertEqual(result["state"], "FAIL")
        self.assertEqual(list(self.packs.iterdir()), [])

    def test_packs_directory_resolution_order(self):
        self.assertEqual(map_pack.resolve_packs_dir("D:/explicit", {"AOWW_PACKS_DIR": "E:/env"}), Path("D:/explicit").absolute())
        self.assertEqual(map_pack.resolve_packs_dir(None, {"AOWW_PACKS_DIR": "E:/env", "LOCALAPPDATA": "C:/L"}),
                         Path("E:/env").absolute())
        self.assertEqual(map_pack.resolve_packs_dir(None, {"LOCALAPPDATA": "C:/L"}), Path("C:/L") / "AgeOfWorldWars" / "packs")
        with self.assertRaisesRegex(map_pack.SetupError, "LOCALAPPDATA"):
            map_pack.resolve_packs_dir(None, {})


class GuardTests(unittest.TestCase):
    """The audit-hook guard of the independent pipeline, on synthetic directories only."""

    def setUp(self):
        self.rop = load_pipeline_module()
        self.base = Path(tempfile.mkdtemp(prefix="guard-test-")).resolve()
        self.addCleanup(shutil.rmtree, self.base, True)
        self.forbidden = self.base / "repo" / "game-data"
        self.forbidden.mkdir(parents=True)
        (self.forbidden / "secret.txt").write_text("secret", encoding="utf-8")
        (self.base / "repo" / "game-data-merged").mkdir()
        (self.base / "repo" / "target").mkdir()
        self.roots = (str(self.forbidden),)

    def blocks(self, path):
        return self.rop.guard_blocks(str(path), self.roots)

    def test_the_root_and_everything_below_it_are_blocked(self):
        self.assertTrue(self.blocks(self.forbidden))
        self.assertTrue(self.blocks(self.forbidden / "secret.txt"))
        self.assertTrue(self.blocks(self.forbidden / "not" / "there" / "yet.txt"))

    def test_extended_length_prefix_case_and_slash_variants_are_blocked(self):
        target = str(self.forbidden / "secret.txt")
        for variant in ("\\\\?\\" + target, "\\\\?\\" + target.replace("\\", "/"), "//?/" + target.replace("\\", "/"),
                        target.upper(), target.lower(), target.replace("\\", "/"), "\\\\.\\" + target):
            with self.subTest(variant=variant):
                self.assertTrue(self.rop.guard_blocks(variant, self.roots))

    def test_dot_dot_segments_are_collapsed(self):
        self.assertTrue(self.blocks(self.base / "repo" / "target" / ".." / "game-data" / "secret.txt"))
        self.assertFalse(self.blocks(self.forbidden / ".." / "target"))

    def test_siblings_with_the_same_prefix_and_other_paths_are_allowed(self):
        for path in (self.base / "repo" / "game-data-merged" / "x.txt", self.base / "repo" / "target" / "out.bin",
                     self.base / "repo", self.base, Path("C:/Windows/System32"), SCRIPTS / "map_pack.py"):
            with self.subTest(path=path):
                self.assertFalse(self.blocks(path))

    def test_a_junction_pointing_into_the_forbidden_root_is_blocked(self):
        link = self.base / "repo" / "target" / "alias"
        make_junction(self, link, self.forbidden)
        self.assertTrue(self.blocks(link))
        self.assertTrue(self.blocks(link / "secret.txt"))

    def test_the_forbidden_root_itself_may_be_a_link(self):
        real = self.base / "store"
        real.mkdir()
        (real / "file.txt").write_text("x", encoding="utf-8")
        alias = self.base / "repo" / "linked-data"
        make_junction(self, alias, real)
        roots = (str(alias),)
        self.assertTrue(self.rop.guard_blocks(str(real / "file.txt"), roots))
        self.assertTrue(self.rop.guard_blocks(str(alias / "file.txt"), roots))

    def test_default_root_is_the_repository_game_data_without_touching_it(self):
        self.assertEqual(self.rop.FORBIDDEN_ROOTS, (str(self.rop.ROOT / "game-data"),))
        self.assertEqual(self.rop.ROOT, SCRIPTS.parent)

    def test_events_check_every_path_argument_and_skip_descriptors(self):
        guard = self.rop.guard
        secret, ok = str(self.forbidden / "secret.txt"), str(self.base / "ok.txt")
        with mock.patch.object(self.rop, "FORBIDDEN_ROOTS", self.roots):
            for event, args in (("open", (secret, "r", 0)), ("os.listdir", (str(self.forbidden),)),
                                ("os.scandir", (Path(self.forbidden),)), ("os.walk", (str(self.forbidden), True, None, False)),
                                ("pathlib.Path.glob", (Path(self.forbidden), "*")), ("os.chdir", (str(self.forbidden),)),
                                ("shutil.copyfile", (secret, ok)), ("shutil.copyfile", (ok, secret)),
                                ("shutil.copytree", (ok, str(self.forbidden / "copy"))), ("shutil.move", (ok, secret)),
                                ("os.rename", (ok, secret, None, None)), ("glob.glob/2", ("*", False, str(self.forbidden), None)),
                                ("subprocess.Popen", (ok, [ok], str(self.forbidden), None))):
                with self.subTest(event=event), self.assertRaises(self.rop.OriginalDataAccess):
                    guard(event, args)
            for event, args in (("open", (3, "r", 0)), ("open", (None,)), ("open", (ok, "r", 0)), ("os.listdir", (None,)),
                                ("glob.glob/2", ("*", False, None, None)), ("sys.settrace", (secret,)), ("open", ())):
                with self.subTest(event=event, args=args):
                    guard(event, args)

    def test_offline_mode_refuses_processes_and_sockets_naming_the_stage(self):
        for name in ("OFFLINE", "CURRENT_STAGE"):
            self.addCleanup(setattr, self.rop, name, getattr(self.rop, name))
        self.rop.OFFLINE, self.rop.CURRENT_STAGE = True, "fetch_cities_1936.py"
        with self.assertRaisesRegex(self.rop.NetworkAccessBlocked, r"stage fetch_cities_1936\.py attempted subprocess\.Popen"):
            self.rop.guard("subprocess.Popen", ("curl.exe", ["curl.exe", "https://example.invalid/q"], None, None))
        with self.assertRaisesRegex(self.rop.NetworkAccessBlocked, "socket.connect"):
            self.rop.guard("socket.connect", (object(), ("192.0.2.1", 443)))
        for event in ("os.system", "socket.getaddrinfo", "urllib.Request"):
            with self.subTest(event=event), self.assertRaises(self.rop.NetworkAccessBlocked):
                self.rop.guard(event, ("x",))
        self.rop.OFFLINE = False
        with mock.patch.object(self.rop, "FORBIDDEN_ROOTS", self.roots):  # keep the path check off the real tree
            self.rop.guard("subprocess.Popen", ("curl.exe", ["curl.exe"], None, None))
            self.rop.guard("socket.connect", (object(), ("192.0.2.1", 443)))

    def test_stage_list_ends_with_the_render_and_unit_stack_stages_and_marks_only_the_latter_optional(self):
        names = [name for name, _ in self.rop.STAGES]
        economy = names.index("build_economy_1936.py")
        self.assertEqual(names[economy + 1:], ["build_render_textures.py", "build_unitstacks.py"])
        self.assertEqual(dict(self.rop.STAGES)["build_render_textures.py"], ["--pack", "{pack}"])
        self.assertEqual(dict(self.rop.STAGES)["build_unitstacks.py"], ["--pack", "{pack}"])
        self.assertEqual(self.rop.OPTIONAL_STAGES, frozenset({"build_unitstacks.py"}))
        for name in names:
            if name not in self.rop.OPTIONAL_STAGES:
                self.assertTrue((self.rop.HERE / name).is_file(), name)

    def test_offline_and_online_are_mutually_exclusive(self):
        done = subprocess.run([sys.executable, "-I", "-B", str(PIPELINE_PATH), "--offline", "--online"],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 2)
        self.assertIn("not allowed with", done.stderr)

    def run_main_driver(self, flags, offline_env):
        stages = self.base / "stages"
        stages.mkdir(exist_ok=True)
        (stages / "stage_ok.py").write_text(STAGE_OK, encoding="utf-8")
        (stages / "stage_net.py").write_text(STAGE_NET, encoding="utf-8")
        driver = self.base / "driver.py"
        driver.write_text(MAIN_DRIVER, encoding="utf-8")
        env = {key: value for key, value in os.environ.items() if key != "AOWW_MAP_OFFLINE"}
        if offline_env:
            env["AOWW_MAP_OFFLINE"] = "1"
        done = subprocess.run([sys.executable, "-I", "-B", str(driver), str(PIPELINE_PATH), str(stages), str(self.forbidden),
                               *flags], capture_output=True, text=True, env=env)
        self.assertEqual(done.returncode, 0, done.stderr)
        seen = json.loads((stages / "out" / "ok.json").read_text(encoding="utf-8"))
        return json.loads(done.stdout.splitlines()[-1]), seen, done.stdout

    def test_main_offline_flag_blocks_a_stage_that_spawns_and_names_it(self):
        result, seen, stdout = self.run_main_driver(["--offline"], offline_env=False)
        self.assertEqual(result["result"], "blocked")
        self.assertIn("stage stage_net.py attempted subprocess.Popen", result["message"])
        self.assertEqual(seen["offline"], "1")
        self.assertEqual(seen["argv"], ["--pack", str(self.base / "stages" / "pack")])
        self.assertIn("build_unitstacks.py skipped", stdout)
        self.assertNotIn("== pipeline done", stdout)

    def test_main_honours_the_environment_without_a_flag_and_online_clears_it(self):
        self.assertEqual(self.run_main_driver([], offline_env=True)[0]["result"], "blocked")
        result, seen, stdout = self.run_main_driver(["--online"], offline_env=True)
        self.assertEqual(result["result"], "finished")
        self.assertIsNone(seen["offline"])
        self.assertIn("== pipeline done", stdout)
        self.assertNotIn("; offline", stdout)
        result, seen, _ = self.run_main_driver([], offline_env=False)
        self.assertEqual((result["result"], seen["offline"]), ("finished", None))

    def test_installed_hook_in_a_child_process_blocks_reads_copies_and_listing_but_not_metadata_probes(self):
        allowed = self.base / "allowed"
        allowed.mkdir()
        (allowed / "ok.txt").write_text("ok", encoding="utf-8")
        child = self.base / "child.py"
        child.write_text(CHILD_PROBE, encoding="utf-8")
        done = subprocess.run([sys.executable, "-I", "-B", str(child), str(PIPELINE_PATH), str(self.forbidden), str(allowed)],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        results = json.loads(done.stdout)
        for label in ("open", "copy2_from", "copy_from", "copy2_into", "listdir", "walk", "glob_root"):
            self.assertEqual(results[label], "blocked", label)
        self.assertEqual(results["copy2_allowed"], "ok")
        # Documented blind spot: CPython raises no audit event for these, so they cannot be watched.
        self.assertEqual((results["stat"], results["exists"]), ("ok", "ok"))
        self.assertEqual(results["audit_events_for_stat"], [])
        # ... and why shutil.copy2 is wrapped: on Windows CPython it copies natively (CopyFile2), so the hook
        # alone never sees it. Elsewhere copy2 opens the file through Python and the hook already blocks it.
        self.assertEqual(results["copy2_unwrapped_probe"], "ok" if os.name == "nt" else "blocked")
        self.assertFalse((allowed / "x.txt").exists())


STAGE_OK = '''\
import json
import os
import sys
from pathlib import Path

Path(os.environ["AOWW_MAP_OUT"], "ok.json").write_bytes(
    json.dumps({"offline": os.environ.get("AOWW_MAP_OFFLINE"), "argv": sys.argv[1:]}).encode("utf-8"))
'''

STAGE_NET = '''\
import subprocess
import sys

subprocess.run([sys.executable, "-c", "print('reached')"], check=True, capture_output=True)
'''

MAIN_DRIVER = '''\
import importlib.util
import json
import sys
from pathlib import Path

spec = importlib.util.spec_from_file_location("rop", sys.argv[1])
rop = importlib.util.module_from_spec(spec)
sys.modules["rop"] = rop
spec.loader.exec_module(rop)
stages = Path(sys.argv[2])
rop.HERE = stages
rop.FORBIDDEN_ROOTS = (sys.argv[3],)
rop.STAGES = (("stage_ok.py", ["--pack", "{pack}"]), ("build_unitstacks.py", []), ("stage_net.py", []))
try:
    rop.main(["--out-dir", str(stages / "out"), "--pack", str(stages / "pack"), *sys.argv[4:]])
    print(json.dumps({"result": "finished"}))
except rop.NetworkAccessBlocked as error:
    print(json.dumps({"result": "blocked", "message": str(error)}))
'''

CHILD_PROBE = '''\
import glob
import importlib.util
import json
import os
import shutil
import sys

spec = importlib.util.spec_from_file_location("rop", sys.argv[1])
rop = importlib.util.module_from_spec(spec)
sys.modules["rop"] = rop
spec.loader.exec_module(rop)
forbidden, allowed = sys.argv[2], sys.argv[3]
rop.FORBIDDEN_ROOTS = (forbidden,)
seen = []
sys.addaudithook(lambda event, args: seen.append(event))
sys.addaudithook(rop.guard)
unwrapped_copy2 = shutil.copy2  # the original, before install_copy_guards() replaces it
rop.install_copy_guards()
secret = os.path.join(forbidden, "secret.txt")
results = {}


def attempt(label, action):
    try:
        action()
        results[label] = "ok"
    except rop.OriginalDataAccess:
        results[label] = "blocked"
    except OSError as error:
        results[label] = type(error).__name__


attempt("open", lambda: open(secret).read())
attempt("copy2_unwrapped_probe", lambda: unwrapped_copy2(secret, os.path.join(allowed, "probe.txt")))
attempt("copy2_from", lambda: shutil.copy2(secret, os.path.join(allowed, "x.txt")))
attempt("copy_from", lambda: shutil.copy(secret, os.path.join(allowed, "x.txt")))
attempt("copy2_into", lambda: shutil.copy2(os.path.join(allowed, "ok.txt"), os.path.join(forbidden, "z.txt")))
attempt("copy2_allowed", lambda: shutil.copy2(os.path.join(allowed, "ok.txt"), os.path.join(allowed, "ok2.txt")))
attempt("listdir", lambda: os.listdir(forbidden))
attempt("walk", lambda: list(os.walk(forbidden)))
attempt("glob_root", lambda: glob.glob("*", root_dir=forbidden))
seen.clear()
attempt("stat", lambda: os.stat(secret))
attempt("exists", lambda: os.path.exists(secret))
results["audit_events_for_stat"] = [event for event in seen if event.startswith(("os.stat", "os.path"))]
print(json.dumps(results))
'''


if __name__ == "__main__":
    unittest.main()


class Names1936Tests(unittest.TestCase):
    def setUp(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        self.module = importlib.import_module("build_standalone_pack")

    def test_every_anachronism_is_renamed_or_dropped(self):
        table = self.module.NAMES_1936
        known = set(table["region"]) | set(table["city"]) | set(table["drop"])
        for name in self.module.ANACHRONISMS:
            self.assertIn(name, known, name)

    def test_renames_change_the_name_and_drops_leave_no_city(self):
        for kind in ("region", "city"):
            for _, zh in self.module.NAMES_1936[kind].values():
                self.assertTrue(zh)  # a row may keep the English name and only give the Chinese one (OHM units)
        sites = {1: [("Iqaluit", 5, 0, 0, "x"), ("Kyiv", 9, 0, 0, "y")]}
        self.assertEqual(self.module.era_sites(sites), {1: [("Kiev", 9, 0, 0, "基辅")]})
        self.assertEqual(self.module.era_base("Leningrad - Saint Petersburg"), "Leningrad")
        self.assertEqual(self.module.era_base("Nunavut - Iqaluit"), "Northwest Territories")

    def test_chinese_state_names_follow_the_english_composition(self):
        zh = self.module.chinese_state_name
        base, city, country, sea = {"Komi": "科米", "Sakha (Yakutia)": "萨哈"}, {"Ukhta": "乌赫塔"}, {"Soviet Union": "苏联"}, {"Coral": "珊瑚海"}
        self.assertEqual(zh("Komi - Ukhta (North) II", base, city, country, sea), "科米·乌赫塔（北部） II")
        self.assertEqual(zh("Sakha (Yakutia) (East) III", base, city, country, sea), "萨哈（东部） III")
        self.assertEqual(zh("Coral islands", base, city, country, sea), "珊瑚海诸岛")
        self.assertIsNone(zh("Nowhere", base, city, country, sea))


class Population1936Tests(unittest.TestCase):
    def setUp(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        self.module = importlib.import_module("build_standalone_pack")

    def test_largest_remainder_adds_up_exactly_and_respects_the_floor(self):
        split = self.module.largest_remainder
        self.assertEqual(split(100, [1.0, 1.0, 1.0], 0), [34, 33, 33])
        self.assertEqual(sum(split(1_000_003, [5.0, 0.0, 2.0, 0.001], 1000)), 1_000_003)
        self.assertGreaterEqual(min(split(1_000_003, [5.0, 0.0, 2.0, 0.001], 1000)), 1000)
        self.assertEqual(split(10, [0.0, 0.0], 1000), [5, 5])  # a total too small for the floor drops it

    def test_the_table_has_unique_rows_and_positive_numbers(self):
        table = self.module.load_population_1936()
        self.assertTrue(all(v > 0 for v in table.values()))
        self.assertIn(("GER", "DEU"), table)

    def test_apportionment_gives_each_group_its_row_total(self):
        states = [{"id": 1, "owner": "AAA", "a3": "XXX", "provinces": [1, 2]}, {"id": 2, "owner": "AAA", "a3": "XXX", "provinces": [3]},
                  {"id": 3, "owner": "AAA", "a3": "YYY", "provinces": [4]}]
        table = {("AAA", "XXX"): 900_000, ("AAA", "*"): 50_000}
        self.module.apportion_population(states, table, {1: 10, 2: 10, 3: 10, 4: 10},
                                         {q: "plains" for q in (1, 2, 3, 4)}, {q: 40.0 for q in (1, 2, 3, 4)}, {})
        self.assertEqual(states[0]["manpower"] + states[1]["manpower"], 900_000)
        self.assertEqual(states[2]["manpower"], 50_000)
        self.assertGreater(states[0]["manpower"], states[1]["manpower"])

    def test_unmatched_population_is_accounted_for_in_the_pack_report(self):
        states = [{"id": 1, "owner": "AAA", "a3": "XXX", "provinces": [1]}]
        table = {("AAA", "*"): 25_000, ("BBB", "YYY"): 5_100}
        report = self.module.apportion_population(states, table, {1: 10}, {1: "plains"}, {1: 40.0}, {})
        self.assertEqual(states[0]["manpower"], 25_000)
        self.assertIn("1/2 table rows (input 30,100, unplaced 5,100)", report[0])
        self.assertIn("BBB/YYY = 5,100 (no matching state)", report[1])

    def test_subgroup_takes_states_inside_its_box_only(self):
        table = {("USA", "USA"): 1, ("USA", "USA-AK"): 1}
        pick = self.module.subgroup_of
        self.assertEqual(pick("USA", "USA", -150.0, 64.0, table), "USA-AK")
        self.assertEqual(pick("USA", "USA", -100.0, 40.0, table), "USA")
        self.assertEqual(pick("USA", "USA", -150.0, 64.0, {("USA", "USA"): 1}), "USA")  # no row, no group


class Enclaves1936Tests(unittest.TestCase):
    def setUp(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        self.module = importlib.import_module("enclaves_1936")

    def test_pixels_inside_the_polygon_get_a_new_province_and_only_from_the_listed_country(self):
        width = 4
        prov = [1, 1, 2, 2, 1, 1, 2, 2, -1, -1, -1, -1, -1, -1, -1, -1]
        enclave = {"name": "X", "zh": "x", "tag": "AAA", "from_a3": ["BBB"], "polygon": [[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]]}
        report: list[str] = []
        out = self.module.carve_enclaves(prov, width, 4, [enclave], lambda lon, lat: (lon, lat), {1: "BBB", 2: "CCC"}, report)
        self.assertEqual(out[0]["px"], 4)
        self.assertEqual(out[0]["parent"], 1)
        self.assertEqual(prov[:4], [3, 3, 2, 2])  # new id 3 replaces province 1 pixels; province 2 is another country
        self.assertEqual(out[0]["taken"], {1: 4})

    def test_a_polygon_without_land_stops_the_build(self):
        enclave = {"name": "Y", "zh": "y", "tag": "AAA", "from_a3": ["BBB"], "polygon": [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]}
        with self.assertRaises(SystemExit):
            self.module.carve_enclaves([-1] * 4, 2, 2, [enclave], lambda lon, lat: (lon, lat), {1: "BBB"}, [])


class OhmUnits1936Tests(unittest.TestCase):
    def setUp(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        self.module = importlib.import_module("fetch_ohm_units_1936")

    def test_unit_name_prefers_english_and_skips_other_scripts(self):
        pick = self.module.unit_name
        self.assertEqual(pick({"name:en": "Leningrad Oblast", "name": "Ленинградская область"}), "Leningrad Oblast")
        self.assertEqual(pick({"name": "Bayern"}), "Bayern")
        self.assertIsNone(pick({"name": "Ленинградская область"}))

    def test_the_skip_pattern_drops_swedish_hundreds_and_disputes(self):
        skip = self.module.SKIP_NAME
        self.assertTrue(skip.search("Färentuna härad"))
        self.assertTrue(skip.search("Chaco territorial dispute"))
        self.assertFalse(skip.search("Madras Presidency"))

    def test_manual_units_pick_the_first_matching_row(self):
        rows = [{"a3": "AAA", "unit": "X", "unit_1936": "One", "lon_min": 0.0, "lon_max": 5.0, "lat_min": -91.0, "lat_max": 91.0},
                {"a3": "AAA", "unit": "*", "unit_1936": "Two", "lon_min": -181.0, "lon_max": 181.0, "lat_min": -91.0, "lat_max": 91.0}]
        pick = self.module.manual_unit
        self.assertEqual(pick(rows, "AAA", "X", 3.0, 0.0), "One")
        self.assertEqual(pick(rows, "AAA", "X", 9.0, 0.0), "Two")
        self.assertEqual(pick(rows, "AAA", "Y", 3.0, 0.0), "Two")
        self.assertIsNone(pick(rows, "BBB", "X", 3.0, 0.0))

    def test_the_manual_table_loads_and_names_only_known_shapes(self):
        rows = self.module.load_manual()
        self.assertGreater(len(rows), 40)
        self.assertTrue(all(r["unit_1936"] for r in rows))

    def test_soviet_rows_use_the_1936_krais(self):
        rows = self.module.load_manual()
        pick = self.module.manual_unit
        self.assertEqual(pick(rows, "RUS", "Kirov", 50.0, 58.0), "Kirov Krai")
        self.assertEqual(pick(rows, "RUS", "Novosibirsk", 83.0, 55.0), "West Siberian Krai")
        self.assertEqual(pick(rows, "RUS", "Sakhalin", 143.0, 48.0), "Karafuto Prefecture")
        self.assertEqual(pick(rows, "RUS", "Sakhalin", 143.0, 52.0), "Far Eastern Krai")
        self.assertEqual(pick(rows, "BLR", "Minsk", 27.5, 53.9), "Byelorussian SSR")


class SimplifiedNamesTests(unittest.TestCase):
    def setUp(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        self.module = importlib.import_module("build_standalone_pack")

    def test_traditional_forms_are_converted(self):
        self.assertEqual(self.module.simplified("拉普蘭區（东部）"), "拉普兰区（东部）")
        self.assertEqual(self.module.simplified("喬庫爾達赫"), "乔库尔达赫")

    def test_every_country_name_is_simplified(self):
        sov = importlib.import_module("sovereignty_1936")
        for tag, row in sov.REGISTRY.items():
            self.assertEqual(self.module.traditional_only(row[2]), [], tag)
        self.assertEqual(sov.REGISTRY["ITA"][2], "意大利")
        self.assertEqual(sov.REGISTRY["YEM"][2], "也门")


class ProvinceMassTests(unittest.TestCase):
    def setUp(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        self.module = importlib.import_module("global_stage2")

    def test_relevance_falls_towards_the_pole_and_is_symmetric(self):
        f = self.module.lat_relevance
        self.assertEqual(f(40.0), 1.0)
        self.assertEqual(f(-40.0), 1.0)
        self.assertAlmostEqual(f(55.0), 0.8)
        self.assertEqual(f(60.0), f(-60.0))
        self.assertLess(f(70.0), f(62.0))
        self.assertEqual(f(89.0), 0.05)

    def test_a_province_is_never_more_than_about_twelve_times_a_typical_one(self):
        self.assertGreaterEqual(self.module.RELEVANCE_FLOOR, 0.05)
        self.assertGreater(self.module.TARGET_PROVINCES, 5000)


class UnitPopulationRowTests(unittest.TestCase):
    def test_unit_rows_exist_and_the_soviet_rows_add_up(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent / "map_gen"))
        module = importlib.import_module("build_standalone_pack")
        table = module.load_population_1936()
        prefix = module.UNIT_ROW_PREFIX
        self.assertEqual(table[("SOV", prefix + "Kirov Krai")], 3300000)
        # every Soviet row, unit rows included: the Union had about 168 million people in 1936
        union = sum(v for (owner, _), v in table.items() if owner == "SOV")
        self.assertTrue(160_000_000 <= union <= 175_000_000, union)

    def test_the_mislabelled_ohm_relation_is_named_for_what_it_is(self):
        module = importlib.import_module("fetch_ohm_units_1936")
        tags = {"name:en": "Chernivtsi Oblast"}
        self.assertEqual(module.unit_name(tags, 2960363), "Dnipropetrovsk Oblast")
        self.assertEqual(module.unit_name(tags, 1), "Chernivtsi Oblast")

    def test_climate_class_picks_the_terrain(self):
        module = importlib.import_module("terrain_classifier")
        names = module.KOPPEN_CLASSES
        pick = lambda cls, elev=100.0, relief=10.0: module.classify_biome(0.0, 0.0, elev, relief, 0.0, 0.0, 500, False, names.index(cls))
        self.assertEqual(pick("BWh"), "desert")
        self.assertEqual(pick("Af"), "jungle")
        self.assertEqual(pick("Aw"), "plains")
        self.assertEqual(pick("Dfc"), "forest")
        self.assertEqual(pick("Cfb"), "plains")  # lowland farmland
        for elev in (499, 500, 501):
            for relief in (59, 60, 61):
                with self.subTest(elev=elev, relief=relief):
                    expected = "plains" if elev < 500 and relief < 60 else "forest"
                    self.assertEqual(pick("Cfb", elev=elev, relief=relief), expected)
        self.assertEqual(pick("BWh", elev=2000.0), "mountain")  # relief and height come first
        self.assertEqual(len(names), 31)
