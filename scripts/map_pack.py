#!/usr/bin/env python3
"""Rebuild, verify and install the generated open-data map pack (docs/map-replacement.md, milestone M2).

  python scripts/aoww.py map-pack status [--quick]      is target/map-own/pack current? (read-only)
  python scripts/aoww.py map-pack build [--twice]       run the audited pipeline into staging, promote on success
  python scripts/aoww.py map-pack validate [--record]   engine validate-pack plus the 30-day bench at 1 and 8 threads
  python scripts/aoww.py map-pack install [--name N]    copy the promoted pack to <packs dir>/<N>
  python scripts/aoww.py map-pack check [--twice]       build + validate under one lease, with a receipt

The pack is generated on demand from pinned inputs and never committed. The build manifest lives beside it
(target/map-own/pack.manifest.json), so the pack itself stays byte-identical across rebuilds. `build` never
touches the promoted pack until the child pipeline has succeeded (and, with --twice, reproduced itself byte
for byte). Every subcommand takes --json; exit status is 0 PASS/CURRENT, 1 FAIL/STALE/MISSING, 2 usage or setup.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import importlib.metadata
import importlib.util
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import time
from collections.abc import Callable, Iterator, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Protocol

from validation_manifest import digest, file_hash
from validation_process import heavy_lane, measured, resource_directory

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = 1
MANIFEST_KIND = "aoww-map-pack-manifest"
BASELINE_SCHEMA = 1
LOCK_COLUMNS = ("id", "path", "bytes", "sha256")
REPO_PREFIX = "repo:"
ENV_REMOVED = ("AOWW_DATA_DIR", "AOWW_REQUIRE_DATA")
BENCH_DAYS = 30
BENCH_THREADS = (1, 8)
BENCH_WAR = "historical"
PIPELINE_DONE = "== pipeline done"
# Hashed with CRLF folded to LF, so a checkout with other line endings has the same generator identity.
TEXT_SUFFIXES = frozenset({".py", ".txt", ".tsv", ".csv", ".json", ".md", ".toml", ".yml", ".yaml", ".lua", ".cfg"})
# The lock is covered by the inputs digest (path, size and sha256 only), so edits to its metadata columns or
# comments, or a new pinned input, show up as STALE_INPUTS rather than as a changed generator.
GENERATOR_EXCLUDED = frozenset({"scripts/map_gen/inputs.lock.tsv"})
INSTALL_RESERVED_SUFFIXES = (".tmp", ".previous")
NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
RESERVED_NAMES = frozenset({"con", "prn", "aux", "nul", *(f"com{n}" for n in range(1, 10)), *(f"lpt{n}" for n in range(1, 10))})
VALIDATE_LINE = re.compile(r"^script files parsed: (\d+); parser warnings: (\d+)\s*$", re.M)
SAMPLE_LINE = re.compile(r"^sample threads=(\d+) repeat=(\d+) days=(\d+) elapsed_ms=([0-9.]+) checksum=([0-9a-f]+)\s*$", re.M)
STATE_PRIORITY = ("PACK_MODIFIED", "STALE_GENERATOR", "STALE_INPUTS")


class SetupError(Exception):
    """A usage or environment problem: exit status 2, nothing was changed."""


class Runner(Protocol):
    def __call__(self, command: Sequence[str], *, cwd: Path, out: Path, name: str, env: Mapping[str, str],
                 timeout: float) -> dict[str, Any]: ...


Verifier = Callable[[Path, Path], list[str]]


@dataclass(frozen=True)
class Layout:
    """Every path the wrapper touches, relative to one checkout root (tests use a synthetic root)."""

    root: Path
    use_git: bool = True

    @property
    def map_own(self) -> Path:
        return self.root / "target" / "map-own"

    @property
    def pack(self) -> Path:
        return self.map_own / "pack"

    @property
    def out(self) -> Path:
        return self.map_own / "out"

    @property
    def manifest(self) -> Path:
        return self.map_own / "pack.manifest.json"

    @property
    def staging(self) -> Path:
        return self.map_own / "staging"

    @property
    def validation(self) -> Path:
        return self.root / "target" / "validation"

    @property
    def data_dir(self) -> Path:
        return self.root / "target" / "map-data"

    @property
    def lock(self) -> Path:
        return self.root / "scripts" / "map_gen" / "inputs.lock.tsv"

    @property
    def verifier_module(self) -> Path:
        return self.root / "scripts" / "map_gen" / "fetch_inputs.py"

    @property
    def pipeline(self) -> Path:
        return self.root / "scripts" / "map_gen" / "run_own_pipeline.py"

    @property
    def baseline(self) -> Path:
        return self.root / "scripts" / "map_pack_baseline.json"

    @property
    def engine(self) -> Path:
        return self.root / "target" / "fast" / "aoww.exe"

    @property
    def generator_roots(self) -> tuple[tuple[str, bool], ...]:
        """(path relative to the root, required): the files whose content decides what the pipeline writes."""
        return (("scripts/map_gen", True), ("scripts/pack_army.py", False), ("content/own", True))

    def rel(self, path: Path) -> str:
        for candidate in (path, path.resolve()):
            with contextlib.suppress(ValueError):
                return candidate.relative_to(self.root).as_posix()
        return str(path)


def progress(message: str) -> None:
    print(f"map-pack: {message}", file=sys.stderr, flush=True)


def publish_json(path: Path, value: Any) -> None:
    """Atomically publish ASCII JSON with LF line ends (validation.write_json goes through write_text: CRLF here)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_bytes((json.dumps(value, indent=2, sort_keys=True) + "\n").encode("ascii"))
    os.replace(temporary, path)


# ---------------------------------------------------------------------------------------------------------------
# Hashing: pack trees are hashed byte for byte, generator trees with text normalised to LF.
# ---------------------------------------------------------------------------------------------------------------

def _file_identity(path: Path, generator: bool) -> tuple[int, str]:
    if generator and path.suffix.lower() in TEXT_SUFFIXES:
        data = path.read_bytes().replace(b"\r\n", b"\n")
        return len(data), hashlib.sha256(data).hexdigest()
    with path.open("rb") as stream:
        return path.stat().st_size, hashlib.file_digest(stream, "sha256").hexdigest()


def tree_rows(root: Path, *, generator: bool) -> list[list[Any]]:
    """[relative posix path, size, sha256] for every file, sorted; an empty directory is ["dir/", 0, ""].

    Links are refused. `generator` folds CRLF in text files and skips Python caches.
    """
    rows: list[list[Any]] = []
    stack: list[tuple[Path, str]] = [(root, "")]
    while stack:
        directory, prefix = stack.pop()
        with os.scandir(directory) as iterator:
            entries = sorted(iterator, key=lambda entry: entry.name)
        if not entries and prefix:
            rows.append([prefix, 0, ""])
        for entry in entries:
            if entry.is_symlink() or entry.is_junction():
                raise ValueError(f"linked path inside a hashed tree: {entry.path}")
            relative = prefix + entry.name
            if entry.is_dir(follow_symlinks=False):
                if not (generator and entry.name == "__pycache__"):
                    stack.append((Path(entry.path), relative + "/"))
            elif entry.is_file(follow_symlinks=False):
                if generator and entry.name.endswith(".pyc"):
                    continue
                size, sha = _file_identity(Path(entry.path), generator)
                rows.append([relative, size, sha])
    rows.sort(key=lambda row: row[0])
    return rows


def tree_summary(rows: list[list[Any]]) -> dict[str, Any]:
    return {"sha256": digest(rows), "files": sum(1 for row in rows if row[2]), "bytes": sum(row[1] for row in rows)}


def tree_stats(root: Path) -> tuple[int, int]:
    """(file count, byte total) without reading any content: the cheap check behind `status --quick`."""
    files = total = 0
    stack = [root]
    while stack:
        with os.scandir(stack.pop()) as iterator:
            for entry in iterator:
                if entry.is_dir(follow_symlinks=False):
                    stack.append(Path(entry.path))
                elif entry.is_file(follow_symlinks=False):
                    files += 1
                    total += entry.stat().st_size
    return files, total


def read_pack_txt(pack: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    for line in (pack / "pack.txt").read_text(encoding="utf-8-sig").splitlines():
        text = line.strip()
        if text and not text.startswith("#") and "=" in text:
            key, _, value = text.partition("=")
            values.setdefault(key.strip(), value.strip())
    return values


def pack_identity(pack: Path) -> dict[str, Any]:
    info = read_pack_txt(pack)
    summary = tree_summary(tree_rows(pack, generator=False))
    return {**summary, "name": info.get("name"), "source": info.get("source")}


def generator_identity(layout: Layout) -> dict[str, Any]:
    roots: dict[str, Any] = {}
    for relative, required in layout.generator_roots:
        path = layout.root / relative
        if not path.exists():
            if required:
                raise SetupError(f"generator input missing: {relative}")
            continue
        rows = [[path.name, *_file_identity(path, True)]] if path.is_file() else tree_rows(path, generator=True)
        rows = [row for row in rows if f"{relative}/{row[0]}" not in GENERATOR_EXCLUDED]
        roots[relative] = tree_summary(rows)
    return {"sha256": digest({name: info["sha256"] for name, info in roots.items()}),
            "files": sum(info["files"] for info in roots.values()), "roots": roots}


def first_difference(first: list[list[Any]], second: list[list[Any]]) -> dict[str, Any] | None:
    left = {row[0]: row for row in first}
    right = {row[0]: row for row in second}
    for path in sorted(left.keys() | right.keys()):
        if left.get(path) != right.get(path):
            return {"path": path, "first": left.get(path), "second": right.get(path)}
    return None


# ---------------------------------------------------------------------------------------------------------------
# Raw inputs: the pinned lock, checked by scripts/map_gen/fetch_inputs.py (another writer owns that module).
# ---------------------------------------------------------------------------------------------------------------

@dataclass(frozen=True)
class LockRow:
    id: str
    path: str
    bytes: int
    sha256: str


def read_lock(path: Path) -> list[LockRow]:
    """Rows of inputs.lock.tsv; `#` lines and blank lines are skipped and extra columns are accepted."""
    if not path.is_file():
        raise SetupError(f"input lock missing: {path.name} (expected at {path})")
    header: list[str] | None = None
    rows: list[LockRow] = []
    seen: set[str] = set()
    for number, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        cells = line.split("\t")
        where = f"{path.name}:{number}"
        if header is None:
            missing = [column for column in LOCK_COLUMNS if column not in cells]
            if missing:
                raise SetupError(f"{where}: header lacks column(s) {', '.join(missing)}")
            header = cells
            continue
        needed = max(header.index(column) for column in LOCK_COLUMNS) + 1
        if not needed <= len(cells) <= len(header):
            raise SetupError(f"{where}: expected {len(header)} cells, found {len(cells)}")
        row = dict(zip(header, cells + [""] * (len(header) - len(cells))))
        listed = row["path"]
        # `repo:<path>` rows are checkout files (hashed with LF line ends); all others lie under target/map-data.
        relative = listed.removeprefix(REPO_PREFIX)
        if not relative or "\\" in relative or relative.startswith("/") or ":" in relative or ".." in relative.split("/"):
            raise SetupError(f"{where}: path must be relative with forward slashes: {listed!r}")
        if not re.fullmatch(r"[0-9a-f]{64}", row["sha256"]) or not row["bytes"].isdigit():
            raise SetupError(f"{where}: bad bytes or sha256 for {listed}")
        if listed in seen:
            raise SetupError(f"{where}: duplicate path {listed}")
        seen.add(listed)
        rows.append(LockRow(row["id"], listed, int(row["bytes"]), row["sha256"]))
    if header is None:
        raise SetupError(f"{path.name}: no header row")
    return rows


def load_verifier(layout: Layout) -> Verifier:
    """`verify_rows(lock_path, data_dir) -> list[str]` from scripts/map_gen/fetch_inputs.py, imported on use."""
    module_path = layout.verifier_module
    if not module_path.is_file():
        raise SetupError(f"{layout.rel(module_path)} is missing; it provides verify_rows(), the raw-input check")
    spec = importlib.util.spec_from_file_location("map_pack_fetch_inputs", module_path)
    if spec is None or spec.loader is None:
        raise SetupError(f"cannot load {module_path}")
    module = importlib.util.module_from_spec(spec)
    # Registered while it executes: dataclasses with postponed annotations look their module up by name.
    sys.modules[spec.name] = module
    sys.path.insert(0, str(module_path.parent))
    try:
        spec.loader.exec_module(module)
    finally:
        sys.path.remove(str(module_path.parent))
        sys.modules.pop(spec.name, None)
    verifier = getattr(module, "verify_rows", None)
    if not callable(verifier):
        raise SetupError(f"{layout.rel(module_path)} does not define verify_rows(lock_path, data_dir)")
    return verifier


def check_inputs(layout: Layout, verifier: Verifier | None = None) -> dict[str, Any]:
    """Lock identity plus the problems the verifier finds in target/map-data (empty `problems` = verified)."""
    rows = read_lock(layout.lock)
    verify = verifier if verifier is not None else load_verifier(layout)
    problems = [str(problem) for problem in verify(layout.lock, layout.data_dir)]
    listed = [{"path": row.path, "bytes": row.bytes, "sha256": row.sha256} for row in sorted(rows, key=lambda r: r.path)]
    lock_bytes = layout.lock.read_bytes().replace(b"\r\n", b"\n")
    return {"lock": layout.rel(layout.lock), "lock_sha256": hashlib.sha256(lock_bytes).hexdigest(),
            "digest": digest([[row["path"], row["bytes"], row["sha256"]] for row in listed]),
            "count": len(listed), "bytes": sum(row["bytes"] for row in listed), "rows": listed, "problems": problems}


# ---------------------------------------------------------------------------------------------------------------
# Toolchain, git, manifest.
# ---------------------------------------------------------------------------------------------------------------

def toolchain() -> dict[str, str | None]:
    try:
        pillow: str | None = importlib.metadata.version("pillow")
    except importlib.metadata.PackageNotFoundError:
        pillow = None
    return {"python": platform.python_version(), "implementation": platform.python_implementation(), "pillow": pillow}


def git_state(layout: Layout) -> dict[str, Any]:
    """HEAD and the dirty paths under the generator roots; an error string when git cannot answer."""
    if not layout.use_git:
        return {"head": None, "dirty": [], "error": "git disabled"}
    base = ["git", "-c", f"safe.directory={layout.root.as_posix()}", "-C", str(layout.root)]
    try:
        head = subprocess.run([*base, "rev-parse", "HEAD"], capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=60)
        if head.returncode:
            return {"head": None, "dirty": [], "error": head.stderr.strip() or "git rev-parse failed"}
        paths = [relative for relative, _ in layout.generator_roots]
        status = subprocess.run([*base, "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all",
                                 "--", *paths], capture_output=True, text=True, encoding="utf-8", errors="replace",
                                timeout=60)
    except (OSError, subprocess.TimeoutExpired) as error:
        return {"head": None, "dirty": [], "error": f"{type(error).__name__}: {error}"}
    dirty = sorted(entry[3:] for entry in status.stdout.split("\0") if len(entry) > 3)
    return {"head": head.stdout.strip(), "dirty": dirty, "error": None if not status.returncode else status.stderr.strip()}


def read_manifest(path: Path) -> tuple[dict[str, Any] | None, str | None]:
    if not path.is_file():
        return None, "manifest missing"
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except ValueError as error:
        return None, f"manifest unreadable: {error}"
    if not isinstance(data, dict) or data.get("kind") != MANIFEST_KIND or data.get("schema") != SCHEMA:
        return None, "manifest has an unexpected kind or schema"
    for key in ("pack", "generator", "inputs", "toolchain"):
        if not isinstance(data.get(key), dict):
            return None, f"manifest lacks {key}"
    return data, None


def make_manifest(layout: Layout, *, batch: str, pack: dict[str, Any], generator: dict[str, Any],
                  inputs: dict[str, Any], tools: dict[str, str | None], git: dict[str, Any],
                  runs: list[dict[str, Any]], identical: bool | None, guarded: bool) -> dict[str, Any]:
    """No wall-clock time: the manifest may record seconds elapsed, nothing that names a moment."""
    first = runs[0]
    return {
        "kind": MANIFEST_KIND, "schema": SCHEMA, "batch": batch,
        "pack": {"path": layout.rel(layout.pack), **pack},
        "generator": generator,
        "inputs": {"lock": inputs["lock"], "lock_sha256": inputs["lock_sha256"], "digest": inputs["digest"],
                   "files": inputs["rows"]},
        "toolchain": tools, "git": git,
        "pipeline": {"exit_code": first["exit_code"], "seconds": first["seconds"], "log": first["log"],
                     "offline": True, "runs": runs, "rebuild_byte_identical": identical},
        "audit": {"guarded": guarded,
                  "evidence": f"the pipeline log ends with its '{PIPELINE_DONE}' line, printed only after every stage "
                              "ran under the pipeline's original-data audit hook"},
    }


# ---------------------------------------------------------------------------------------------------------------
# status
# ---------------------------------------------------------------------------------------------------------------

def compute_status(layout: Layout, *, quick: bool, verifier: Verifier | None = None,
                   tools: dict[str, str | None] | None = None) -> dict[str, Any]:
    result: dict[str, Any] = {"command": "status", "quick": quick, "pack_hash_checked": not quick,
                              "pack": {"path": layout.rel(layout.pack)}, "reasons": [], "lines": []}

    def finish(state: str, reason: str | None = None) -> dict[str, Any]:
        if reason:
            result["reasons"].append(reason)
        result.update(state=state, exit_code=0 if state == "CURRENT" else 1)
        result["lines"].insert(0, f"map-pack status: {state}")
        result["lines"].extend(f"  {text}" for text in result["reasons"])
        return result

    if not (layout.pack / "pack.txt").is_file():
        return finish("MISSING", f"no pack at {layout.rel(layout.pack)} (run: map-pack build)")
    manifest, problem = read_manifest(layout.manifest)
    if manifest is None:
        return finish("NO_MANIFEST", f"{problem}; provenance of the pack is unknown (run: map-pack build)")
    recorded = manifest["pack"]
    reasons: dict[str, list[str]] = {state: [] for state in STATE_PRIORITY}
    if quick:
        files, total = tree_stats(layout.pack)
        result["pack"].update(files=files, bytes=total)
        if (files, total) != (recorded.get("files"), recorded.get("bytes")):
            reasons["PACK_MODIFIED"].append(
                f"pack has {files} files / {total} bytes, the manifest records {recorded.get('files')} / {recorded.get('bytes')}")
    else:
        identity = pack_identity(layout.pack)
        result["pack"].update(identity)
        if identity["sha256"] != recorded.get("sha256"):
            reasons["PACK_MODIFIED"].append(
                f"pack sha256 {identity['sha256']} differs from the manifest's {recorded.get('sha256')}")
    generator = generator_identity(layout)
    result["generator"] = {"sha256": generator["sha256"], "manifest_sha256": manifest["generator"].get("sha256")}
    if generator["sha256"] != manifest["generator"].get("sha256"):
        reasons["STALE_GENERATOR"].append("scripts/map_gen, scripts/pack_army.py or content/own changed since the build")
    inputs = check_inputs(layout, verifier)
    result["inputs"] = {"ok": not inputs["problems"], "digest": inputs["digest"], "count": inputs["count"],
                        "manifest_digest": manifest["inputs"].get("digest"), "problems": inputs["problems"]}
    if inputs["problems"]:
        reasons["STALE_INPUTS"].append(f"{len(inputs['problems'])} raw input(s) differ from the lock, e.g. {inputs['problems'][0]}")
    if inputs["digest"] != manifest["inputs"].get("digest"):
        reasons["STALE_INPUTS"].append("the input lock changed since the build")
    tools = tools if tools is not None else toolchain()
    recorded_tools = manifest["toolchain"]
    same = all(tools.get(key) == recorded_tools.get(key) for key in ("python", "pillow"))
    result["toolchain"] = {"current": tools, "manifest": recorded_tools, "match": same}
    state = next((name for name in STATE_PRIORITY if reasons[name]), "CURRENT")
    result["reasons"] = [text for name in STATE_PRIORITY for text in reasons[name]]
    finish(state)
    if quick:
        result["lines"].append("  quick: pack file count and size compared; the pack hash was not recomputed")
    if not same:
        # Not a state: the brief's states do not include a toolchain change, so it is reported but not decided.
        result["lines"].append(f"  note: toolchain differs from the build (now {tools}, built with {recorded_tools}); "
                               "the state above does not account for it")
    return result


# ---------------------------------------------------------------------------------------------------------------
# Evidence, environment, processes.
# ---------------------------------------------------------------------------------------------------------------

def check_name(name: str, what: str, suffixes: tuple[str, ...] = ()) -> str:
    stem = name.split(".")[0].lower()
    if not NAME_RE.fullmatch(name) or name.endswith(".") or stem in RESERVED_NAMES or name.lower().endswith(suffixes):
        raise SetupError(f"{what} {name!r} must be a plain name: letters, digits, '.', '_' or '-', no path separators")
    return name


@dataclass(frozen=True)
class Evidence:
    batch: str
    path: Path

    @property
    def tmp(self) -> Path:
        return self.path / "tmp"

    def create(self) -> None:
        self.path.mkdir(parents=True, exist_ok=False)
        self.tmp.mkdir()


def plan_evidence(layout: Layout, batch: str | None, out: str | None) -> Evidence:
    """Choose a new evidence directory inside target/ without creating it (refuses an existing one)."""
    target = (layout.root / "target").resolve()
    if out is not None:
        chosen = Path(out)
        path = (chosen if chosen.is_absolute() else layout.root / chosen).resolve()
        name = check_name(path.name, "evidence directory name")
    else:
        name = check_name(batch if batch is not None else f"map-pack-{time.time_ns()}", "batch name")
        path = (layout.validation / name).resolve()
    if path == target or not path.is_relative_to(target):
        raise SetupError(f"evidence directory must be inside {target}: {path}")
    if path.exists():
        raise SetupError(f"evidence directory already exists: {path}; use a new --batch name to preserve evidence")
    return Evidence(name, path)


def environment_overrides(tmp: Path) -> dict[str, str]:
    return {"AOWW_MAP_OFFLINE": "1", "TEMP": str(tmp), "TMP": str(tmp)}


def pipeline_environment(base: Mapping[str, str], tmp: Path) -> dict[str, str]:
    """The child's environment: no original-data switches, offline, scratch under the batch tmp directory."""
    removed = {name.upper() for name in ENV_REMOVED}
    env = {key: value for key, value in base.items() if key.upper() not in removed}
    env.update(environment_overrides(tmp))
    return env


def pipeline_command(layout: Layout, out: Path, pack: Path) -> list[str]:
    # -I drops PYTHON* variables and the script directory (the pipeline adds its own); -X utf8 replaces the
    # ignored PYTHONUTF8 because the pipeline prints non-ASCII; -B keeps bytecode out of the source tree.
    return [sys.executable, "-X", "utf8", "-I", "-B", str(layout.pipeline), "--out-dir", str(out), "--pack", str(pack),
            "--offline"]


def default_runner(command: Sequence[str], *, cwd: Path, out: Path, name: str, env: Mapping[str, str],
                   timeout: float) -> dict[str, Any]:
    """One owned process, sampled and killed with its children on error; logs land in `out`/<name>.*.log."""
    return dict(measured(list(command), cwd, out, name, env=dict(env), timeout=timeout))


def safe_run(runner: Runner, command: Sequence[str], *, cwd: Path, out: Path, name: str, env: Mapping[str, str],
             timeout: float) -> dict[str, Any]:
    """The runner's record, or {"exit_code": None, "error": ...} when the process could not run to completion."""
    try:
        return runner(command, cwd=cwd, out=out, name=name, env=env, timeout=timeout)
    except (OSError, RuntimeError, TimeoutError) as error:
        return {"exit_code": None, "error": f"{type(error).__name__}: {error}"}


@contextlib.contextmanager
def lane(layout: Layout, timeout: float) -> Iterator[None]:
    """The repository's heavy-job lane: queue behind other heavy work, or reuse an inherited lease."""
    stack = contextlib.ExitStack()
    try:
        stack.enter_context(heavy_lane(resource_directory(layout.root), timeout))
    except (ValueError, TimeoutError) as error:
        raise SetupError(f"heavy-job lane unavailable: {error}") from error
    with stack:
        yield


def remove_tree(path: Path) -> None:
    def retry(function: Callable[[str], object], target: str, error: BaseException) -> None:
        if not isinstance(error, PermissionError):
            raise error
        os.chmod(target, 0o700)
        function(target)

    shutil.rmtree(path, onexc=retry)


def read_log(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace") if path.is_file() else ""


# ---------------------------------------------------------------------------------------------------------------
# build
# ---------------------------------------------------------------------------------------------------------------

def staging_dirs(layout: Layout, generator_sha: str, twice: bool) -> list[Path]:
    """Deterministic from the generator hash, never the clock."""
    identifier = generator_sha[:16]
    return [layout.staging / name for name in ([identifier, f"{identifier}-2"] if twice else [identifier])]


def build_plan(layout: Layout, evidence: Evidence, *, twice: bool) -> dict[str, Any]:
    generator = generator_identity(layout)
    runs = [{"staging": layout.rel(directory), "out": layout.rel(directory / "out"), "pack": layout.rel(directory / "pack"),
             "command": pipeline_command(layout, directory / "out", directory / "pack")}
            for directory in staging_dirs(layout, generator["sha256"], twice)]
    steps = ["verify raw inputs against the lock (abort with the explicit list on any problem)",
             *(f"run the pipeline into {run['staging']}" for run in runs),
             *(["require the two pack trees to be byte-identical"] if twice else []),
             "re-check generator and raw inputs are unchanged, write the manifest",
             "promote: previous pack kept until the rename succeeds"]
    return {"command": "build", "state": "PLAN_ONLY", "exit_code": 0, "twice": twice, "batch": evidence.batch,
            "evidence": layout.rel(evidence.path), "tmp": layout.rel(evidence.tmp),
            "generator_sha256": generator["sha256"], "input_lock": layout.rel(layout.lock),
            "input_lock_present": layout.lock.is_file(), "runs": runs, "steps": steps,
            "environment": {"set": environment_overrides(evidence.tmp), "removed": list(ENV_REMOVED)},
            "promote": {"pack": layout.rel(layout.pack), "out": layout.rel(layout.out),
                        "manifest": layout.rel(layout.manifest)},
            "side_effects": "none: nothing created, no process started; only the generator files are read to hash them",
            "lines": [f"map-pack build: PLAN_ONLY ({len(runs)} pipeline run(s))", *(f"  {step}" for step in steps)]}


def promote(layout: Layout, run_dir: Path, manifest: dict[str, Any]) -> list[str]:
    """Swap the staged pack and out into place, then publish the manifest; roll back if any step fails.

    The previous pack and out are renamed to *.previous and deleted only after the manifest is written, so a
    failure at any point leaves them restorable. Returns notes (a leftover that could not be deleted).
    """
    pairs = [(run_dir / "pack", layout.pack), (run_dir / "out", layout.out)]
    layout.map_own.mkdir(parents=True, exist_ok=True)
    backups: list[tuple[Path, Path]] = []
    placed: list[tuple[Path, Path]] = []
    try:
        for _, final in pairs:
            if final.exists():
                backup = final.with_name(final.name + ".previous")
                if backup.exists():
                    remove_tree(backup)
                os.replace(final, backup)
                backups.append((final, backup))
        for staged, final in pairs:
            os.replace(staged, final)
            placed.append((staged, final))
        publish_json(layout.manifest, manifest)
    except BaseException:
        for staged, final in reversed(placed):
            os.replace(final, staged)
        for final, backup in reversed(backups):
            os.replace(backup, final)
        raise
    notes = []
    for _, backup in backups:
        try:
            remove_tree(backup)
        except OSError as error:
            notes.append(f"previous copy kept at {layout.rel(backup)}: {error}")
    return notes


def build_pack(layout: Layout, evidence: Evidence, *, twice: bool, runner: Runner = default_runner,
               verifier: Verifier | None = None, timeout: float = 3600.0,
               environ: Mapping[str, str] | None = None, tools: dict[str, str | None] | None = None) -> dict[str, Any]:
    started = time.perf_counter()
    result: dict[str, Any] = {"command": "build", "state": "FAIL", "exit_code": 1, "batch": evidence.batch,
                              "evidence": layout.rel(evidence.path), "twice": twice, "lines": []}

    def fail(state: str, message: str, **extra: Any) -> dict[str, Any]:
        result.update(state=state, exit_code=1, seconds=round(time.perf_counter() - started, 1), **extra)
        result["lines"] = [f"map-pack build: {state}: {message}", *result["lines"]]
        return result

    inputs = check_inputs(layout, verifier)
    if inputs["problems"]:
        shown = inputs["problems"][:50]
        return fail("INPUTS_INVALID", f"{len(inputs['problems'])} raw input problem(s); nothing was built",
                    problems=inputs["problems"], lines=[f"  {problem}" for problem in shown])
    generator = generator_identity(layout)
    result["generator_sha256"] = generator["sha256"]
    env = pipeline_environment(os.environ if environ is None else environ, evidence.tmp)
    runs: list[dict[str, Any]] = []
    trees: list[list[list[Any]]] = []
    directories = staging_dirs(layout, generator["sha256"], twice)
    for index, directory in enumerate(directories, 1):
        if directory.exists():
            remove_tree(directory)
        directory.mkdir(parents=True)
        name = f"pipeline-{index}"
        progress(f"pipeline run {index}/{len(directories)} into {layout.rel(directory)} (about 4 minutes)")
        record = safe_run(runner, pipeline_command(layout, directory / "out", directory / "pack"), cwd=layout.root,
                          out=evidence.path, name=name, env=env, timeout=timeout)
        log = evidence.path / f"{name}.stdout.log"
        run = {"exit_code": record.get("exit_code"), "seconds": round(float(record.get("duration_seconds") or 0.0), 1),
               "log": layout.rel(log), "staging": layout.rel(directory)}
        runs.append(run)
        if record.get("exit_code") != 0:
            tail = [f"  | {text}" for text in (read_log(evidence.path / f"{name}.stderr.log").splitlines()[-12:])]
            reason = record.get("error") or f"exited {record.get('exit_code')}"
            return fail("PIPELINE_FAILED", f"run {index} {reason}; the previous pack is untouched; see {run['log']}",
                        runs=runs, lines=tail)
        if PIPELINE_DONE not in read_log(log):
            return fail("AUDIT_UNPROVEN", f"run {index} log lacks '{PIPELINE_DONE}'; the audit run did not complete",
                        runs=runs)
        staged = directory / "pack"
        if not (staged / "pack.txt").is_file():
            return fail("PACK_INVALID", f"run {index} wrote no pack.txt under {layout.rel(staged)}", runs=runs)
        info = read_pack_txt(staged)
        if info.get("source") != "own" or not info.get("name"):
            return fail("PACK_INVALID", f"run {index}: pack.txt must name the pack and say source = own, found {info}",
                        runs=runs)
        trees.append(tree_rows(staged, generator=False))
    identical: bool | None = None
    if twice:
        difference = first_difference(trees[0], trees[1])
        identical = difference is None
        if difference is not None:
            return fail("NOT_DETERMINISTIC", f"the two builds differ first at {difference['path']}", runs=runs,
                        difference=difference)
    if generator_identity(layout)["sha256"] != generator["sha256"]:
        return fail("GENERATOR_CHANGED", "the generator files changed while the pipeline ran; nothing was promoted",
                    runs=runs)
    after = check_inputs(layout, verifier)
    if after["problems"] or after["digest"] != inputs["digest"]:
        return fail("INPUTS_CHANGED", "raw inputs no longer match the lock after the run (a stage rewrote one?)",
                    runs=runs, problems=after["problems"], lines=[f"  {problem}" for problem in after["problems"][:50]])
    pack_info = {**tree_summary(trees[0]), "name": info["name"], "source": info["source"]}
    manifest = make_manifest(layout, batch=evidence.batch, pack=pack_info, generator=generator, inputs=inputs,
                             tools=tools if tools is not None else toolchain(), git=git_state(layout), runs=runs,
                             identical=identical, guarded=True)
    try:
        notes = promote(layout, directories[0], manifest)
    except OSError as error:
        return fail("PROMOTE_FAILED", f"{type(error).__name__}: {error}; the previous pack was restored", runs=runs)
    for leftover in sorted(layout.staging.iterdir()):  # ours, and failed builds of older generators: all superseded
        with contextlib.suppress(OSError):
            remove_tree(leftover)
    result.update(state="PASS", exit_code=0, seconds=round(time.perf_counter() - started, 1), runs=runs,
                  pack=manifest["pack"], manifest=layout.rel(layout.manifest), notes=notes, rebuild_byte_identical=identical)
    result["lines"] = [f"map-pack build: PASS in {result['seconds']}s",
                       f"  pack {manifest['pack']['path']}: {pack_info['files']} files, {pack_info['bytes']} bytes, "
                       f"sha256 {pack_info['sha256']}",
                       f"  manifest {result['manifest']}", *(f"  {note}" for note in notes)]
    if twice:
        result["lines"].append("  second build was byte-identical")
    return result


# ---------------------------------------------------------------------------------------------------------------
# validate
# ---------------------------------------------------------------------------------------------------------------

def parse_validate_pack(text: str) -> dict[str, int] | None:
    match = VALIDATE_LINE.search(text)
    return None if match is None else {"files_parsed": int(match.group(1)), "parser_warnings": int(match.group(2))}


def parse_bench(text: str) -> list[dict[str, Any]]:
    return [{"threads": int(t), "repeat": int(r), "days": int(d), "elapsed_ms": float(ms), "checksum": checksum}
            for t, r, d, ms, checksum in SAMPLE_LINE.findall(text)]


def judge_bench(samples: list[dict[str, Any]], days: int, threads: Sequence[int]) -> tuple[list[str], str | None]:
    """(problems, the one checksum) - every requested thread count must report, all with the same checksum."""
    problems: list[str] = []
    seen: dict[int, set[str]] = {}
    for sample in samples:
        if sample["days"] == days:
            seen.setdefault(sample["threads"], set()).add(sample["checksum"])
    for count in threads:
        if count not in seen:
            problems.append(f"no 'sample threads={count} ... days={days}' line in the bench output")
    checksums = sorted(set().union(*seen.values())) if seen else []
    if len(checksums) > 1:
        problems.append("checksums differ across samples: " + ", ".join(
            f"threads={count}: {'/'.join(sorted(values))}" for count, values in sorted(seen.items())))
    return problems, checksums[0] if len(checksums) == 1 and not problems else None


def load_baseline(path: Path) -> dict[str, Any]:
    if not path.is_file():
        return {"schema": BASELINE_SCHEMA, "packs": {}}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except ValueError as error:
        raise SetupError(f"{path.name} is not valid JSON: {error}") from error
    if not isinstance(data, dict) or data.get("schema") != BASELINE_SCHEMA or not isinstance(data.get("packs"), dict):
        raise SetupError(f"{path.name} has an unexpected schema (want schema {BASELINE_SCHEMA} with a 'packs' object)")
    return data


def bench_key(days: int, war: str) -> str:
    return f"days={days},war={war}"


def compare_baseline(baseline: dict[str, Any], pack_sha: str, key: str, checksum: str) -> tuple[str, str | None]:
    """("NEW" | "MATCHED" | "MISMATCH", the recorded checksum): a new pack hash is reported, never failed."""
    entry = baseline["packs"].get(pack_sha, {}).get("bench", {}).get(key)
    if entry is None:
        return "NEW", None
    return ("MATCHED" if entry.get("checksum") == checksum else "MISMATCH"), entry.get("checksum")


def validate_pack(layout: Layout, evidence: Evidence, *, pack: Path, engine: Path, record: bool,
                  runner: Runner = default_runner, days: int = BENCH_DAYS, threads: Sequence[int] = BENCH_THREADS,
                  war: str = BENCH_WAR, timeout: float = 1800.0,
                  environ: Mapping[str, str] | None = None) -> dict[str, Any]:
    result: dict[str, Any] = {"command": "validate", "state": "FAIL", "exit_code": 1, "batch": evidence.batch,
                              "evidence": layout.rel(evidence.path), "lines": []}
    started = time.perf_counter()

    def finish(state: str, message: str) -> dict[str, Any]:
        result.update(state=state, exit_code=0 if state == "PASS" else 1, seconds=round(time.perf_counter() - started, 1))
        result["lines"].insert(0, f"map-pack validate: {state}: {message}")
        return result

    if not (pack / "pack.txt").is_file():
        return finish("MISSING", f"no pack.txt under {layout.rel(pack)}")
    require_engine(engine)
    identity = pack_identity(pack)
    result["pack"] = {"path": layout.rel(pack), **identity}
    result["engine"] = {"path": layout.rel(engine), "sha256": file_hash(engine), "bytes": engine.stat().st_size}
    env = dict(os.environ if environ is None else environ)
    env.update(AOWW_DATA_DIR=str(pack), TEMP=str(evidence.tmp), TMP=str(evidence.tmp))
    problems: list[str] = []

    progress("engine validate-pack")
    run = safe_run(runner, [str(engine), "validate-pack", "--game", str(pack)], cwd=layout.root, out=evidence.path,
                   name="validate-pack", env=env, timeout=timeout)
    parsed = parse_validate_pack(read_log(evidence.path / "validate-pack.stdout.log"))
    result["validate_pack"] = {"exit_code": run.get("exit_code"), **(parsed or {})}
    if run.get("exit_code") != 0:
        problems.append(f"validate-pack {run.get('error') or 'exited ' + str(run.get('exit_code'))}")
    if parsed is None:
        problems.append("validate-pack printed no 'parser warnings:' line")
    elif parsed["parser_warnings"] != 0 or parsed["files_parsed"] == 0:
        problems.append(f"validate-pack: {parsed['files_parsed']} files parsed, {parsed['parser_warnings']} parser warnings")

    progress(f"engine bench {days} days at threads {','.join(map(str, threads))}")
    run = safe_run(runner, [str(engine), "bench", "--game", str(pack), "--days", str(days), "--threads",
                            ",".join(map(str, threads)), "--war", war], cwd=layout.root, out=evidence.path,
                   name="bench", env=env, timeout=timeout)
    samples = parse_bench(read_log(evidence.path / "bench.stdout.log"))
    bench_problems, checksum = judge_bench(samples, days, threads)
    result["bench"] = {"exit_code": run.get("exit_code"), "days": days, "war": war, "threads": list(threads),
                       "samples": samples, "checksum": checksum}
    if run.get("exit_code") != 0:
        problems.append(f"bench {run.get('error') or 'exited ' + str(run.get('exit_code'))}")
    problems.extend(bench_problems)

    baseline_state = "NOT_COMPARED"
    if checksum is not None:
        baseline = load_baseline(layout.baseline)
        key = bench_key(days, war)
        baseline_state, expected = compare_baseline(baseline, identity["sha256"], key, checksum)
        result["baseline"] = {"file": layout.rel(layout.baseline), "pack_sha256": identity["sha256"], "key": key,
                              "state": baseline_state, "expected": expected, "recorded": False}
        if baseline_state == "MISMATCH":
            problems.append(f"baseline MISMATCH: this pack hash recorded checksum {expected}, the bench gave {checksum}; "
                            "the engine or the simulation changed (delete the entry only if that is intended)")
        elif baseline_state == "NEW" and record and not problems:
            packs = baseline["packs"].setdefault(identity["sha256"], {})
            packs.setdefault("bench", {})[key] = {
                "checksum": checksum, "threads": list(threads), "files_parsed": (parsed or {}).get("files_parsed"),
                "parser_warnings": 0, "pack_name": identity["name"], "pack_files": identity["files"]}
            publish_json(layout.baseline, baseline)
            result["baseline"]["recorded"] = True
    result["problems"] = problems
    if problems:
        result["lines"].extend(f"  {problem}" for problem in problems)
        return finish("MISMATCH" if baseline_state == "MISMATCH" and len(problems) == 1 else "FAIL",
                      f"{len(problems)} problem(s)")
    notes = {"NEW": "new pack hash, no baseline entry" + (" (recorded)" if record else " (use --record to keep it)"),
             "MATCHED": "matches the recorded baseline", "NOT_COMPARED": "not compared"}[baseline_state]
    result["lines"].extend([f"  files parsed {parsed['files_parsed'] if parsed else '?'}, parser warnings 0",
                            f"  bench checksum {checksum} identical at threads {','.join(map(str, threads))}; {notes}"])
    return finish("PASS", f"pack sha256 {identity['sha256']}")


# ---------------------------------------------------------------------------------------------------------------
# install
# ---------------------------------------------------------------------------------------------------------------

def resolve_packs_dir(option: str | None, environ: Mapping[str, str]) -> Path:
    if option:
        return Path(option).absolute()
    if environ.get("AOWW_PACKS_DIR"):
        return Path(environ["AOWW_PACKS_DIR"]).absolute()
    local = environ.get("LOCALAPPDATA")
    if not local:
        raise SetupError("cannot choose a packs directory: set LOCALAPPDATA or AOWW_PACKS_DIR, or pass --packs-dir")
    return Path(local) / "AgeOfWorldWars" / "packs"


def install_pack(layout: Layout, *, name: str | None, packs_dir: Path, force: bool,
                 verifier: Verifier | None = None, tools: dict[str, str | None] | None = None) -> dict[str, Any]:
    result: dict[str, Any] = {"command": "install", "state": "FAIL", "exit_code": 1, "lines": []}
    if name is not None:
        check_name(name, "pack name", INSTALL_RESERVED_SUFFIXES)
    status = compute_status(layout, quick=False, verifier=verifier, tools=tools)
    result["status"] = status["state"]
    if status["state"] != "CURRENT" and not (force and status["state"] != "MISSING"):
        result["state"] = "MISSING" if status["state"] == "MISSING" else "REFUSED"
        result["lines"] = [f"map-pack install: {result['state']}: status is {status['state']}", *status["lines"][1:],
                           "  --force installs a pack whose manifest is stale, modified or absent; it cannot install a missing pack"]
        return result
    pack_name = check_name(name or read_pack_txt(layout.pack).get("name") or "", "pack name", INSTALL_RESERVED_SUFFIXES)
    final = packs_dir / pack_name
    temporary = packs_dir / f"{pack_name}.tmp"
    backup = packs_dir / f"{pack_name}.previous"
    want = status["pack"].get("sha256") or tree_summary(tree_rows(layout.pack, generator=False))["sha256"]
    replacing = final.exists()
    try:
        packs_dir.mkdir(parents=True, exist_ok=True)
        if temporary.exists():
            remove_tree(temporary)
        shutil.copytree(layout.pack, temporary)
        got = tree_summary(tree_rows(temporary, generator=False))["sha256"]
        if got != want:
            raise OSError(f"the copy hashes to {got}, the pack to {want}")
        if replacing:
            if backup.exists():
                remove_tree(backup)
            os.replace(final, backup)
        try:
            os.replace(temporary, final)
        except OSError:
            if replacing:
                os.replace(backup, final)
            raise
    except OSError as error:
        with contextlib.suppress(OSError):
            if temporary.exists():
                remove_tree(temporary)
        result["lines"] = [f"map-pack install: FAIL: {type(error).__name__}: {error}; nothing under {final} was changed"]
        return result
    if replacing:
        with contextlib.suppress(OSError):
            remove_tree(backup)
    result.update(state="PASS", exit_code=0, path=str(final), name=pack_name, forced=status["state"] != "CURRENT",
                  pack_sha256=want)
    result["lines"] = [f"map-pack install: PASS: {final}"]
    if status["state"] != "CURRENT":
        result["lines"].append(f"  forced although status is {status['state']}")
    return result


# ---------------------------------------------------------------------------------------------------------------
# check (build + validate + receipt)
# ---------------------------------------------------------------------------------------------------------------

def not_run(twice: bool) -> list[str]:
    return [*([] if twice else ["second build and byte-identity comparison (--twice)"]),
            "install into the packs directory (check installs nothing)",
            "365-day and 1100-day runs",
            "GUI and desktop acceptance of the pack",
            "engine rebuild (the engine executable is taken as found; its sha256 is recorded)"]


def receipt_markdown(receipt: dict[str, Any]) -> str:
    lines = [f"# map-pack check: {receipt['state']}", "", f"Batch `{receipt['batch']}`; evidence `{receipt['evidence']}`.", "",
             "| Step | State | Seconds |", "| --- | --- | --- |"]
    lines.extend(f"| {step['name']} | {step['state']} | {step.get('seconds', '')} |" for step in receipt["steps"])
    pack = receipt.get("pack") or {}
    if pack:
        lines += ["", f"- pack sha256 `{pack.get('sha256')}`, {pack.get('files')} files, {pack.get('bytes')} bytes",
                  f"- generator sha256 `{receipt.get('generator_sha256')}`"]
    bench = (receipt.get("validate") or {}).get("bench") or {}
    if bench:
        lines.append(f"- bench {bench.get('days')} days, threads {bench.get('threads')}: checksum `{bench.get('checksum')}`")
    baseline = (receipt.get("validate") or {}).get("baseline") or {}
    if baseline:
        lines.append(f"- baseline: {baseline.get('state')}" + (" (recorded)" if baseline.get("recorded") else ""))
    lines += ["", "## NOT_RUN", "", *(f"- {item}" for item in receipt["not_run"])]
    return "\n".join(lines) + "\n"


def run_check(layout: Layout, evidence: Evidence, *, twice: bool, record: bool, engine: Path,
              runner: Runner = default_runner, verifier: Verifier | None = None, timeout: float = 3600.0,
              environ: Mapping[str, str] | None = None, tools: dict[str, str | None] | None = None) -> dict[str, Any]:
    started = time.perf_counter()
    steps: list[dict[str, Any]] = []
    built = build_pack(layout, evidence, twice=twice, runner=runner, verifier=verifier, timeout=timeout,
                       environ=environ, tools=tools)
    steps.append({"name": "build", "state": built["state"], "seconds": built.get("seconds")})
    validated: dict[str, Any] | None = None
    if built["state"] == "PASS":
        validated = validate_pack(layout, evidence, pack=layout.pack, engine=engine, record=record, runner=runner,
                                  timeout=timeout, environ=environ)
        steps.append({"name": "validate", "state": validated["state"], "seconds": validated.get("seconds")})
    else:
        steps.append({"name": "validate", "state": "NOT_RUN", "seconds": None})
    state = "PASS" if validated is not None and validated["state"] == "PASS" else "FAIL"
    receipt: dict[str, Any] = {
        "command": "check", "schema": SCHEMA, "state": state, "exit_code": 0 if state == "PASS" else 1,
        "batch": evidence.batch, "evidence": layout.rel(evidence.path), "twice": twice, "steps": steps,
        "seconds": round(time.perf_counter() - started, 1), "build": built, "validate": validated,
        "pack": built.get("pack"), "generator_sha256": built.get("generator_sha256"),
        "toolchain": tools if tools is not None else toolchain(), "not_run": not_run(twice)}
    publish_json(evidence.path / "receipt.json", without_lines(receipt))
    (evidence.path / "receipt.md").write_bytes(receipt_markdown(receipt).encode("utf-8"))
    receipt["lines"] = [f"map-pack check: {state} in {receipt['seconds']}s",
                        *(f"  {step['name']}: {step['state']}" for step in steps),
                        *(built["lines"][1:] if built["state"] != "PASS" else []),
                        *((validated["lines"][1:]) if validated is not None and validated["state"] != "PASS" else []),
                        f"  receipt {receipt['evidence']}/receipt.json and receipt.md",
                        "  NOT_RUN: " + "; ".join(receipt["not_run"])]
    return receipt


# ---------------------------------------------------------------------------------------------------------------
# Command line
# ---------------------------------------------------------------------------------------------------------------

def without_lines(value: Any) -> Any:
    """The result minus its human-readable `lines`, also inside nested results (the check receipt holds two)."""
    if isinstance(value, dict):
        return {key: without_lines(item) for key, item in value.items() if key != "lines"}
    return value


def emit(result: dict[str, Any], as_json: bool) -> None:
    if as_json:
        print(json.dumps(without_lines(result), indent=2, sort_keys=True, ensure_ascii=True))
    else:
        print("\n".join(result["lines"]))


def utf8_console(*streams: Any) -> None:
    """Paths and child output may not fit the console code page (cp950 here); never fail while printing."""
    for stream in streams:
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")


def cmd_status(layout: Layout, args: argparse.Namespace) -> dict[str, Any]:
    return compute_status(layout, quick=args.quick)


def cmd_build(layout: Layout, args: argparse.Namespace) -> dict[str, Any]:
    evidence = plan_evidence(layout, args.batch, args.out)
    if args.dry_run:
        return build_plan(layout, evidence, twice=args.twice)
    with lane(layout, args.queue_timeout):
        evidence.create()
        result = build_pack(layout, evidence, twice=args.twice, timeout=args.timeout)
    publish_json(evidence.path / "build.json", without_lines(result))
    return result


def require_engine(engine: Path) -> None:
    if not engine.is_file():
        raise SetupError(f"engine executable not found: {engine} (build the fast profile first, e.g. via "
                         "`python scripts/aoww.py perf`, or pass --engine)")


def cmd_validate(layout: Layout, args: argparse.Namespace) -> dict[str, Any]:
    pack = Path(args.pack).resolve() if args.pack else layout.pack
    engine = Path(args.engine).resolve() if args.engine else layout.engine
    evidence = plan_evidence(layout, args.batch, args.out)
    require_engine(engine)
    with lane(layout, args.queue_timeout):
        evidence.create()
        result = validate_pack(layout, evidence, pack=pack, engine=engine, record=args.record, timeout=args.timeout)
    publish_json(evidence.path / "validate.json", without_lines(result))
    return result


def cmd_install(layout: Layout, args: argparse.Namespace) -> dict[str, Any]:
    return install_pack(layout, name=args.name, packs_dir=resolve_packs_dir(args.packs_dir, os.environ), force=args.force)


def cmd_check(layout: Layout, args: argparse.Namespace) -> dict[str, Any]:
    engine = Path(args.engine).resolve() if args.engine else layout.engine
    evidence = plan_evidence(layout, args.batch, args.out)
    if args.dry_run:
        plan = build_plan(layout, evidence, twice=args.twice)
        validation = {"engine": layout.rel(engine), "engine_present": engine.is_file(), "baseline": layout.rel(layout.baseline),
                      "bench": {"days": BENCH_DAYS, "threads": list(BENCH_THREADS), "war": BENCH_WAR}}
        return {"command": "check", "state": "PLAN_ONLY", "exit_code": 0, "build": plan, "validate": validation,
                "not_run": not_run(args.twice), "lines": plan["lines"] + ["  then: engine validate-pack and the bench"]}
    require_engine(engine)
    with lane(layout, args.queue_timeout):
        evidence.create()
        return run_check(layout, evidence, twice=args.twice, record=args.record, engine=engine, timeout=args.timeout)


def build_parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--root", type=Path, default=ROOT, help="checkout root (default: this repository)")
    common.add_argument("--json", action="store_true", help="print the result as JSON")
    evidence = argparse.ArgumentParser(add_help=False)
    group = evidence.add_mutually_exclusive_group()
    group.add_argument("--batch", help="evidence directory name under target/validation (default: a fresh one)")
    group.add_argument("--out", help="explicit new evidence directory, inside target/")
    evidence.add_argument("--queue-timeout", type=float, default=1800.0, help="seconds to wait for the heavy-job lane")
    evidence.add_argument("--timeout", type=float, default=3600.0, help="seconds allowed for each child process")
    parser = argparse.ArgumentParser(prog="map-pack", description=(__doc__ or "").splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    status = commands.add_parser("status", parents=[common], help="state of the promoted pack versus its manifest")
    status.add_argument("--quick", action="store_true", help="compare file count and size only, not the pack hash")
    build = commands.add_parser("build", parents=[common, evidence], help="run the pipeline into staging and promote it")
    build.add_argument("--twice", action="store_true", help="build a second time and require a byte-identical pack")
    build.add_argument("--dry-run", action="store_true", help="print the plan; create and run nothing")
    validate = commands.add_parser("validate", parents=[common, evidence], help="engine validate-pack and the 30-day bench")
    validate.add_argument("--pack", help="pack directory (default: target/map-own/pack)")
    validate.add_argument("--engine", help="engine executable (default: target/fast/aoww.exe)")
    validate.add_argument("--record", action="store_true", help="record a new pack hash's checksum after a PASS")
    install = commands.add_parser("install", parents=[common], help="copy the promoted pack into the packs directory")
    install.add_argument("--name", help="directory name under the packs directory (default: the pack's own name)")
    install.add_argument("--packs-dir", help="default: $AOWW_PACKS_DIR, else %%LOCALAPPDATA%%\\AgeOfWorldWars\\packs")
    install.add_argument("--force", action="store_true", help="install although the manifest says stale or modified")
    check = commands.add_parser("check", parents=[common, evidence], help="build + validate under one lease, with a receipt")
    check.add_argument("--twice", action="store_true", help="build twice and require a byte-identical pack")
    check.add_argument("--engine", help="engine executable (default: target/fast/aoww.exe)")
    check.add_argument("--record", action="store_true", help="record a new pack hash's checksum after a PASS")
    check.add_argument("--dry-run", action="store_true", help="print the plan; create and run nothing")
    return parser


HANDLERS: dict[str, Callable[[Layout, argparse.Namespace], dict[str, Any]]] = {
    "status": cmd_status, "build": cmd_build, "validate": cmd_validate, "install": cmd_install, "check": cmd_check}


def main(argv: Sequence[str] | None = None) -> int:
    utf8_console(sys.stdout, sys.stderr)
    args = build_parser().parse_args(argv)
    layout = Layout(Path(args.root).resolve())
    try:
        result = HANDLERS[args.command](layout, args)
    except SetupError as error:
        result = {"command": args.command, "state": "SETUP_ERROR", "exit_code": 2, "error": str(error),
                  "lines": [f"map-pack {args.command}: SETUP_ERROR: {error}"]}
    emit(result, args.json)
    return int(result["exit_code"])


if __name__ == "__main__":
    sys.exit(main())
