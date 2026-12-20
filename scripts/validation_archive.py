"""Sealed artifact archives and the tactics native-data subset.

Split from validation.py; that module re-exports every name defined here.
"""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import stat
import time
import uuid
from validation_manifest import digest, file_hash, manifest, snapshot_record, write_json


def _archive_safe_path(path, archive_root):
    """Check lexical bounds and every existing ancestor without following links."""
    path, archive_root = Path(path).absolute(), Path(archive_root).absolute()
    if not path.is_relative_to(archive_root):
        raise ValueError("Artifact path outside archive root")
    for item in (path, *path.parents):
        try:
            info = item.lstat()
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError(f"Linked or reparse artifact path refused: {item}")

def _archive_source_state(path):
    # Cargo output can live in an explicitly owned build directory on another
    # volume, but must be a regular file and not resolve through reparse points.
    _archive_safe_path(path, Path(path).anchor)
    info = Path(path).lstat()
    if not stat.S_ISREG(info.st_mode):
        raise ValueError("Artifact source must be a regular file")
    return (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_mode)

def _publish_archive(stage, archived):
    """Publish complete bytes without replacing any concurrent sealed artifact."""
    if os.name == "nt":
        os.rename(stage, archived)  # Windows rename fails if destination exists.
    else:
        # Link only our verified private copy, never the mutable Cargo output.
        os.link(stage, archived, follow_symlinks=False)

def _seal_artifact(exe, archived, archive_root, record):
    before = _archive_source_state(exe)
    expected = file_hash(exe)
    if _archive_source_state(exe) != before:
        raise ValueError("Artifact source changed while hashing")
    _archive_safe_path(archived, archive_root)
    if archived.exists():
        if not stat.S_ISREG(archived.lstat().st_mode) or file_hash(archived) != expected:
            raise ValueError("An immutable artifact already exists with this key but different bytes")
        if _archive_source_state(exe) != before or file_hash(exe) != expected or _archive_source_state(exe) != before:
            raise ValueError("Artifact source changed during archival")
        return expected
    archived.parent.mkdir(parents=True, exist_ok=True)
    _archive_safe_path(archived, archive_root)
    directory = archived.parent / (".artifact-stage-" + uuid.uuid4().hex)
    directory.mkdir(mode=0o700)
    stage = directory / archived.name
    detail = record["archive_staging"] = {"path": str(stage), "source": str(exe),
        "final_path": str(archived), "published": False,
        "expected_sha256": expected, "state": "PREPARING"}
    try:
        shutil.copy2(exe, stage)
        _archive_safe_path(stage, archive_root)
        if not stat.S_ISREG(stage.lstat().st_mode) or stage.stat().st_size != before[2] or file_hash(stage) != expected:
            raise ValueError("Artifact staging content mismatch")
        if _archive_source_state(exe) != before or file_hash(exe) != expected or _archive_source_state(exe) != before:
            raise ValueError("Artifact source changed during archival")
        stage.chmod(0o555)
        _archive_safe_path(stage, archive_root)
        _archive_safe_path(archived, archive_root)
        _publish_archive(stage, archived)
        detail["published"] = True
        # Windows moved the stage; POSIX published an immutable hard link to it.
        if stage.exists():
            stage.unlink()
        directory.rmdir()
        detail["state"] = "PUBLISHED"
        return expected
    except BaseException as error:
        detail.update(state="FAILED", error=f"{type(error).__name__}: {error}")
        raise

TACTICS_SUBSET_POLICY = "tactics-native-subset-v1"

TACTICS_SUBSET_FILES = ("common/combat_tactics.txt", "map/definition.csv")

def _tactics_subset_snapshot(root):
    root = Path(root).absolute()
    _archive_safe_path(root, root.anchor)
    rows = []
    for name in TACTICS_SUBSET_FILES:
        path = root / name
        _archive_source_state(path)
        rows.append(manifest(path))
        _archive_source_state(path)
    return rows

def _materialize_tactics_subset(data, out):
    """Private native fixture: copy bytes, never link mutable install files."""
    data, out = Path(data).absolute(), Path(out).absolute()
    container = out / "tactics-native-data"
    _archive_safe_path(container, out)
    container.mkdir()  # exclusive ownership; reject even an empty previous run
    staging = container / ("stage-" + uuid.uuid4().hex)
    staging.mkdir()
    final = container / "data"  # private publication namespace under the claim
    record = {"policy": TACTICS_SUBSET_POLICY, "state": "FAIL", "root": str(final),
              "staging": str(staging), "published": False, "source_root": str(data)}
    receipt = out / "tactics-native-subset.json"
    started = time.perf_counter()
    try:
        record["sources"] = _tactics_subset_snapshot(data)
        for name in TACTICS_SUBSET_FILES:
            source, destination = data / name, staging / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            with source.open("rb") as src, destination.open("xb") as dst:
                shutil.copyfileobj(src, dst, 1024 * 1024)
        copies = _tactics_subset_snapshot(staging)
        if (record["sources"] != _tactics_subset_snapshot(data)
                or [r["files"] for r in copies] != [r["files"] for r in record["sources"]]):
            raise ValueError("Tactics native subset source/copy changed")
        _archive_safe_path(staging, container)
        _archive_safe_path(final, container)
        if os.path.lexists(final):
            raise ValueError("Tactics native subset publication already exists")
        staging.rename(final)
        record["published"] = True
        record["copies"] = _tactics_subset_snapshot(final)
        if [r["files"] for r in record["copies"]] != [r["files"] for r in record["sources"]]:
            raise ValueError("Tactics native subset publication differs")
        record["state"] = "PASS"
        return record
    except BaseException as error:
        record["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        record["seconds"] = time.perf_counter() - started
        write_json(receipt, record)

def _check_tactics_subset_receipt(evidence, subset):
    """Bind actual run snapshots to copy time, including the copy-to-run gap.

    The receipt holds `snapshot_record` digests, so the copy-time manifests are
    reduced the same way; the digests commit to every row and observation.
    """
    _archive_safe_path(subset["root"], Path(subset["root"]).anchor)
    for row in subset["sources"]:
        _archive_source_state(row["root"])
    sources = [snapshot_record(row) for row in subset["sources"]]
    rows = [[name, *row["files"][0][1:]] for name, row in zip(TACTICS_SUBSET_FILES, subset["copies"])]
    observations = [[name, *row["observations"][0][1:]] for name, row in zip(TACTICS_SUBSET_FILES, subset["copies"])]
    copied = {"root": subset["root"], "sha256": digest(rows), "file_count": len(rows),
              "observations_sha256": digest(observations), "data_scope": "full"}
    for phase in ("observations_before", "observations_after"):
        observed = evidence[phase]
        if observed["fixtures"] != sources:
            raise ValueError("Tactics native subset original provenance changed: STALE")
        data = observed["data"]
        if any(data.get(key) != value for key, value in copied.items()):
            raise ValueError("Tactics native subset copy provenance changed: STALE")
