"""Pinned raw inputs of the independent map pipeline: verify, download, refresh.

Usage (from the repository root, Windows):
    python -I -B scripts/map_gen/fetch_inputs.py [verify]          no network; exit 0 only if every row of the lock matches
    python -I -B scripts/map_gen/fetch_inputs.py download          Natural Earth and ETOPO from the pinned URLs, then verify
    python -I -B scripts/map_gen/fetch_inputs.py refresh-ohm       live Overpass: new OHM extracts, rewrites their lock rows
    python -I -B scripts/map_gen/fetch_inputs.py refresh-wikidata  live Wikidata: new committed snapshot and its lock row

`inputs.lock.tsv` lists every raw input the pipeline reads (path relative to `target/map-data`, size, sha256, source,
licence, retrieval date). With AOWW_MAP_OFFLINE=1 (an environment variable survives `python -I`) every network path
is closed: the stage scripts raise on a cache miss instead of calling Overpass, and the download and refresh modes
here refuse. `refresh-ohm` and `refresh-wikidata` are the supported way to reach Overpass or Wikidata, and the only
one that rewrites lock rows.

Other scripts import `verify_rows(lock_path, data_dir)` (pure, no network) and `load_lock`.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DATA_DIR = ROOT / "target/map-data"
LOCK_PATH = HERE / "inputs.lock.tsv"

OFFLINE_ENV = "AOWW_MAP_OFFLINE"
COLUMNS = ("id", "path", "bytes", "sha256", "source_url", "license", "retrieved", "used_by", "note")
REPO_PREFIX = "repo:"  # a path relative to the repository root; text file, hashed with LF line ends
DOWNLOAD_DIRS = ("natural-earth/", "etopo2022/")  # the only rows `download` fetches
OHM_JSON_IDS = ("ohm-admin2-tags", "ohm-admin2-body", "ohm-admin2-way-licenses", "ohm-admin2-geom",
                "ohm-units-tags", "ohm-units-body", "ohm-units-way-licenses", "ohm-units-geom")
OHM_RAILWAYS_ID = "ohm-railways"
OHM_RAILWAY_TAGS = "ohm-1936/railways_all_tags.json"  # cache of the railway producer; its snapshot date dates the file
WIKIDATA_ID = "wikidata-cities"
USER_AGENT = "aoww-map-inputs/1.0"
CURL_BIN = "C:/Windows/System32/curl.exe"
READ_CHUNK = 1 << 20
ID_PATTERN = re.compile(r"[a-z0-9][a-z0-9-]*")
SHA_PATTERN = re.compile(r"[0-9a-f]{64}")
DATE_PATTERN = re.compile(r"\d{4}-\d{2}-\d{2}")
SNAPSHOT_PATTERN = re.compile(r'"timestamp_osm_base"\s*:\s*"(\d{4}-\d{2}-\d{2})T')


class OfflineError(RuntimeError):
    """A network access was needed while AOWW_MAP_OFFLINE=1."""


def offline_requested() -> bool:
    return os.environ.get(OFFLINE_ENV) == "1"


def require_online(action: str) -> None:
    if offline_requested():
        raise OfflineError(
            f"{OFFLINE_ENV}=1 forbids the network, but this needs it: {action}. Check the inputs with "
            "`python -I -B scripts/map_gen/fetch_inputs.py verify`; fetch what is missing with `... download` "
            "(Natural Earth, ETOPO) or `... refresh-ohm` / `... refresh-wikidata`, or unset the variable."
        )


@dataclass(frozen=True)
class LockRow:
    id: str
    path: str
    size: int
    sha256: str
    source_url: str
    license: str
    retrieved: str
    used_by: str
    note: str

    @property
    def is_repo_file(self) -> bool:
        return self.path.startswith(REPO_PREFIX)


def parse_row(fields: list[str], line_number: int) -> LockRow:
    where = f"line {line_number}"
    row_id, path, size_text, digest, source_url, licence, retrieved, used_by, note = fields
    if not ID_PATTERN.fullmatch(row_id):
        raise ValueError(f"{where}: bad id {row_id!r}")
    relative = path[len(REPO_PREFIX):] if path.startswith(REPO_PREFIX) else path
    if not relative or "\\" in relative or relative.startswith("/") or ":" in relative or ".." in relative.split("/"):
        raise ValueError(f"{where}: path must be relative with forward slashes: {path!r}")
    if not size_text.isdigit():
        raise ValueError(f"{where}: bytes must be a non-negative integer: {size_text!r}")
    if not SHA_PATTERN.fullmatch(digest):
        raise ValueError(f"{where}: sha256 must be 64 lowercase hex digits: {digest!r}")
    if not DATE_PATTERN.fullmatch(retrieved):
        raise ValueError(f"{where}: retrieved must be YYYY-MM-DD: {retrieved!r}")
    return LockRow(row_id, path, int(size_text), digest, source_url, licence, retrieved, used_by, note)


def load_lock(lock_path: Path) -> list[LockRow]:
    """Parse the lock: `#` lines and blank lines are comments, the first other line is the header. Raises ValueError."""
    rows: list[LockRow] = []
    header_seen = False
    for number, raw in enumerate(lock_path.read_bytes().decode("utf-8").split("\n"), 1):
        line = raw.rstrip("\r")
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        if not header_seen:
            if tuple(fields) != COLUMNS:
                raise ValueError(f"line {number}: the header must be {' '.join(COLUMNS)}")
            header_seen = True
        elif len(fields) != len(COLUMNS):
            raise ValueError(f"line {number}: {len(fields)} fields, expected {len(COLUMNS)}")
        else:
            rows.append(parse_row(fields, number))
    if not header_seen:
        raise ValueError("no header row")
    for name, values in (("id", [r.id for r in rows]), ("path", [r.path for r in rows])):
        repeated = sorted({v for v in values if values.count(v) > 1})
        if repeated:
            raise ValueError(f"duplicate {name}: {', '.join(repeated)}")
    return rows


def resolve_path(row: LockRow, data_dir: Path, repo_root: Path) -> Path:
    if row.is_repo_file:
        return repo_root / row.path[len(REPO_PREFIX):]
    return data_dir / row.path


def measure(path: Path, text: bool) -> tuple[int, str]:
    """(bytes, sha256) of a file; a text file is measured with LF line ends, as git stores it."""
    if text:
        data = path.read_bytes().replace(b"\r\n", b"\n")
        return len(data), hashlib.sha256(data).hexdigest()
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as handle:
        while block := handle.read(READ_CHUNK):
            digest.update(block)
            size += len(block)
    return size, digest.hexdigest()


def check_rows(
    rows: list[LockRow], data_dir: Path, repo_root: Path, check_hash: bool = True
) -> list[tuple[LockRow, str]]:
    problems: list[tuple[LockRow, str]] = []
    for row in rows:
        path = resolve_path(row, data_dir, repo_root)
        try:
            if not path.is_file():
                problems.append((row, f"MISSING  {row.id}: {row.path}"))
                continue
            if not row.is_repo_file and path.stat().st_size != row.size:
                problems.append((row, f"CHANGED  {row.id}: {row.path} is {path.stat().st_size} bytes, the lock says {row.size}"))
                continue
            if not check_hash and not row.is_repo_file:
                continue
            size, digest = measure(path, row.is_repo_file)
        except OSError as error:
            problems.append((row, f"UNREADABLE  {row.id}: {row.path}: {error}"))
            continue
        if size != row.size:
            problems.append((row, f"CHANGED  {row.id}: {row.path} is {size} bytes, the lock says {row.size}"))
        elif digest != row.sha256:
            problems.append((row, f"CHANGED  {row.id}: {row.path} sha256 {digest}, the lock says {row.sha256}"))
    return problems


def verify_rows(lock_path: Path, data_dir: Path, *, repo_root: Path | None = None, check_hash: bool = True) -> list[str]:
    """Problems of `data_dir` against the lock, one line each; empty when every row matches. No network.

    A `repo:` row is read from `repo_root` (default: two levels above the lock file's folder). `check_hash=False`
    compares sizes only.
    """
    try:
        rows = load_lock(lock_path)
    except (OSError, ValueError) as error:
        return [f"LOCK  {lock_path}: {error}"]
    root = repo_root if repo_root is not None else lock_path.resolve().parents[2]
    return [message for _, message in check_rows(rows, data_dir, root, check_hash)]


def atomic_write(path: Path, data: bytes) -> None:
    part = path.with_name(path.name + ".part")
    part.write_bytes(data)
    os.replace(part, path)


def update_lock(lock_path: Path, updates: dict[str, dict[str, str]]) -> None:
    """Set fields (by column name) of rows (by id); every comment and every other row is kept as it is."""
    lines = lock_path.read_bytes().decode("utf-8").split("\n")
    pending = set(updates)
    for index, line in enumerate(lines):
        fields = line.rstrip("\r").split("\t")
        if line.startswith("#") or len(fields) != len(COLUMNS) or fields[0] not in updates:
            continue
        for column, value in updates[fields[0]].items():
            fields[COLUMNS.index(column)] = value
        lines[index] = "\t".join(fields)
        pending.discard(fields[0])
    if pending:
        raise ValueError(f"no lock row with id {', '.join(sorted(pending))}")
    atomic_write(lock_path, "\n".join(lines).encode("utf-8"))
    load_lock(lock_path)  # refuse to leave a lock that no longer parses


def row_update(row: LockRow, data_dir: Path, repo_root: Path, retrieved: str) -> dict[str, str]:
    size, digest = measure(resolve_path(row, data_dir, repo_root), row.is_repo_file)
    return {"bytes": str(size), "sha256": digest, "retrieved": retrieved}


def snapshot_date(path: Path) -> str:
    """UTC date of an Overpass answer: `osm3s.timestamp_osm_base` in its first kilobytes."""
    with path.open("rb") as handle:
        head = handle.read(4096).decode("utf-8", errors="replace")
    found = SNAPSHOT_PATTERN.search(head)
    if not found:
        raise ValueError(f"{path}: no osm3s timestamp_osm_base in the first 4 KiB")
    return found.group(1)


def download_one(row: LockRow, destination: Path) -> None:
    """Fetch the pinned URL (curl.exe, as the other fetchers do: this machine's Python has no working ssl module) to
    a temp name, check size and sha256 against the lock in 1 MiB steps, then rename; nothing wrong ever lands."""
    destination.parent.mkdir(parents=True, exist_ok=True)
    part = destination.with_name(destination.name + ".part")
    part.unlink(missing_ok=True)
    command = [
        CURL_BIN, "-sS", "-f", "-L", "--retry", "3", "--connect-timeout", "30", "--speed-limit", "1024", "--speed-time", "60",
        "-A", USER_AGENT, "-o", str(part), row.source_url,
    ]
    try:
        done = subprocess.run(command, capture_output=True, text=True, check=False)
    except OSError as error:
        raise RuntimeError(f"{row.id}: cannot run {CURL_BIN}: {error}") from error
    if done.returncode != 0 or not part.is_file():
        part.unlink(missing_ok=True)
        raise RuntimeError(f"{row.id}: download from {row.source_url} failed (curl exit {done.returncode}): {done.stderr.strip()}")
    size, digest = measure(part, False)
    if size != row.size or digest != row.sha256:
        part.unlink(missing_ok=True)
        raise RuntimeError(
            f"{row.id}: {row.source_url} served {size} bytes, sha256 {digest}; the lock pins {row.size} "
            f"bytes, sha256 {row.sha256}. Upstream changed or the lock is wrong; nothing was written."
        )
    os.replace(part, destination)


def print_hints(failed: list[LockRow]) -> None:
    script = "python -I -B scripts/map_gen/fetch_inputs.py"
    if any(r.path.startswith(DOWNLOAD_DIRS) for r in failed):
        print(f"  fix natural-earth/ and etopo2022/ files: {script} download")
    if any(r.path.startswith("ohm-1936/") for r in failed):
        print(
            "  ohm-1936/ files are live OpenHistoricalMap extracts that cannot be re-created byte for byte: restore the\n"
            f"    archived copy, or take a new snapshot with `{script} refresh-ohm` (rewrites their lock rows)"
        )
    if any(r.is_repo_file for r in failed):
        print("  repo: files are committed: git checkout -- <path>, or rewrite the row after an intended change")


def run_verify(lock_path: Path, data_dir: Path) -> int:
    try:
        rows = load_lock(lock_path)
    except (OSError, ValueError) as error:
        print(f"LOCK  {lock_path}: {error}")
        return 1
    problems = check_rows(rows, data_dir, ROOT)
    if not problems:
        total = sum(r.size for r in rows)
        print(f"PASS: {len(rows)} inputs match {lock_path.name} ({total:,} bytes) in {data_dir}")
        return 0
    print(f"FAIL: {len(problems)} of {len(rows)} inputs do not match {lock_path.name} in {data_dir}")
    for _, message in problems:
        print(f"  {message}")
    print_hints([row for row, _ in problems])
    return 1


def run_download(lock_path: Path, data_dir: Path, only: str | None) -> int:
    rows = [r for r in load_lock(lock_path) if r.path.startswith(DOWNLOAD_DIRS) and (only is None or r.path.startswith(only + "/"))]
    require_online("download of Natural Earth / ETOPO")
    for row in rows:
        destination = data_dir / row.path
        if destination.is_file() and measure(destination, False) == (row.size, row.sha256):
            print(f"up to date  {row.path}")
            continue
        print(f"downloading {row.path} ({row.size:,} bytes) from {row.source_url}", flush=True)
        download_one(row, destination)
        print(f"ok          {row.path}")
    return run_verify(lock_path, data_dir)


def run_producer(script: str, *arguments: str) -> None:
    command = [sys.executable, "-I", "-B", str(HERE / script), *arguments]
    print("+ " + " ".join(command), flush=True)
    subprocess.run(command, check=True)


def run_refresh_ohm(lock_path: Path, data_dir: Path) -> int:
    require_online("refresh of the OpenHistoricalMap extracts")
    run_producer("fetch_ohm_1936.py", "--refresh", "--download-only")
    run_producer("fetch_ohm_units_1936.py", "--refresh", "--download-only")
    run_producer("fetch_ohm_railways.py", "--refresh")
    rows = {r.id: r for r in load_lock(lock_path)}
    updates: dict[str, dict[str, str]] = {}
    for row_id in OHM_JSON_IDS:
        path = data_dir / rows[row_id].path
        updates[row_id] = row_update(rows[row_id], data_dir, ROOT, snapshot_date(path))
    updates[OHM_RAILWAYS_ID] = row_update(
        rows[OHM_RAILWAYS_ID], data_dir, ROOT, snapshot_date(data_dir / OHM_RAILWAY_TAGS)
    )
    update_lock(lock_path, updates)
    print(f"rewrote {len(updates)} OHM rows of {lock_path.name}; commit it together with the archive of the new files")
    return run_verify(lock_path, data_dir)


def run_refresh_wikidata(lock_path: Path, data_dir: Path) -> int:
    require_online("refresh of the Wikidata snapshot")
    run_producer("fetch_cities_1936.py", "--refresh", "--snapshot-only")
    row = next(r for r in load_lock(lock_path) if r.id == WIKIDATA_ID)
    today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
    update_lock(lock_path, {WIKIDATA_ID: row_update(row, data_dir, ROOT, today)})
    print(f"rewrote the {WIKIDATA_ID} row of {lock_path.name}; commit the snapshot {row.path[len(REPO_PREFIX):]} with it")
    return run_verify(lock_path, data_dir)


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify, download or refresh the pinned inputs of the map pipeline.")
    parser.add_argument("mode", nargs="?", default="verify", choices=("verify", "download", "refresh-ohm", "refresh-wikidata"))
    parser.add_argument("--lock", type=Path, default=LOCK_PATH)
    parser.add_argument("--data-dir", type=Path, default=DATA_DIR)
    parser.add_argument("--only", choices=("natural-earth", "etopo2022"), help="download: only this folder")
    args = parser.parse_args()
    try:
        if args.mode == "verify":
            return run_verify(args.lock, args.data_dir)
        if args.mode == "download":
            return run_download(args.lock, args.data_dir, args.only)
        if args.mode == "refresh-ohm":
            return run_refresh_ohm(args.lock, args.data_dir)
        return run_refresh_wikidata(args.lock, args.data_dir)
    except (RuntimeError, ValueError, OSError) as error:  # RuntimeError includes OfflineError
        print(f"ERROR: {error}", file=sys.stderr)
        return 2
    except subprocess.CalledProcessError as error:
        print(f"ERROR: {Path(error.cmd[3]).name} exited with {error.returncode}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
