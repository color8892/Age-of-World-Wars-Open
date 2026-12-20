"""Trim old iterate-profile incremental sessions while retaining usable caches.

One run covers <base>/<profile>/incremental and the check-only cache at
<base>/check-par/<profile>/incremental, where <base> is the repo target or
--build-dir. Both share one size limit and are trimmed oldest first together.

Each crate bucket keeps its newest complete session. Buckets with an active
`-working` session or an unfamiliar layout are protected in full. The limit is
soft: protected sessions can exceed it. Use --dry-run to preview removals.

Every feature, target-kind and mode combination gets its own bucket, and a big
crate keeps 0.2-1 GB per bucket, so the old-session rule alone can find nothing
to remove (one session per bucket). With --stale-days N (the command line
defaults to 3), the newest session of a bucket that has not been touched for N
days also becomes removable. Removal is still oldest first and stops as soon as
the limit is met, so recent buckets go last or not at all.
"""
from __future__ import annotations

import argparse
import contextlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import stat
import sys
import time

import clean
import build_paths
import validation as v

GIB = 1024 ** 3
BUCKET = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*-[a-z0-9]+\Z")
SESSION = re.compile(r"s-[a-z0-9]+-[a-z0-9]+-[a-z0-9]+\Z")
LOCK = re.compile(r"s-[a-z0-9]+-[a-z0-9]+\.lock\Z")
PROFILE = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*\Z")



class TrimError(ValueError):
    """A failed trim with honest accounting for completed removals."""
    def __init__(self, message, report):
        super().__init__(message)
        self.report = report


def _snapshot_difference(before, after, maximum=8):
    fields = ("mode", "size", "mtime_ns", "ctime_ns", "ino", "dev")
    previous, current = ({row[0]: row[1:] for row in rows} for rows in (before, after))
    differences, count = [], 0
    for name in sorted(previous.keys() | current.keys()):
        old, new = previous.get(name), current.get(name)
        changes = [("entry", old, new)] if old is None or new is None else [
            (field, a, b) for field, a, b in zip(fields, old, new) if a != b]
        for field, a, b in changes:
            count += 1
            if len(differences) < maximum:
                differences.append({"relative_path": name, "field": field, "before": a, "after": b})
    return {"total_differences": count, "differences": differences, "truncated": count > len(differences)}


def is_link(path: Path) -> bool:
    if clean._is_link(path):
        return True
    try:
        info = path.lstat()
    except FileNotFoundError:
        return False
    return bool(getattr(info, "st_file_attributes", 0) & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400))


def cache_dirs(root: Path, profile: str, build_dir=None) -> tuple[Path, ...]:
    """The main cache, then the check-only cache; either may be absent, neither may be unsafe."""
    if not PROFILE.fullmatch(profile) or profile.upper() in {"CON", "PRN", "AUX", "NUL", *(f"COM{i}" for i in range(1, 10)), *(f"LPT{i}" for i in range(1, 10))}:
        raise ValueError(f"invalid profile name {profile!r}")
    root = Path(root).resolve(strict=True)
    target = build_paths.validate_owned(root, build_dir) if build_dir is not None else root / "target"
    caches = []
    # Ownership comes from the base alone; check-par is guarded as an ordinary child of it.
    for base in (target, target / build_paths.CHECK_CACHE):
        cache = base / profile / "incremental"
        for part in (target, base, base / profile, cache):
            if is_link(part):
                raise ValueError(f"refusing symlink or junction: {part}")
            if part.exists() and not part.is_dir():
                raise ValueError(f"not a directory: {part}")
        resolved = cache.resolve()
        if not resolved.is_relative_to(target.resolve()) or resolved == target.resolve():
            raise ValueError(f"cache resolves outside target: {cache}")
        caches.append(cache)
    return tuple(caches)


def snapshot(path: Path):
    """Capture entry metadata, excluding directory allocation size; never follow links."""
    rows = []
    stack = [(path, ".")]
    while stack:
        item, rel = stack.pop()
        if is_link(item):
            raise ValueError(f"symlink or junction: {item}")
        st = item.stat(follow_symlinks=False)
        # Directory allocation size can change without any entry/content change.
        # Keep its mode, times and identity; regular-file sizes stay exact.
        size = 0 if stat.S_ISDIR(st.st_mode) else st.st_size
        rows.append((rel, st.st_mode, size, st.st_mtime_ns, st.st_ctime_ns, st.st_ino, st.st_dev))
        if item.is_dir():
            with os.scandir(item) as entries:
                stack.extend((item / entry.name, entry.name if rel == "." else f"{rel}/{entry.name}") for entry in entries)
        elif not item.is_file():
            raise ValueError(f"unsupported entry: {item}")
    return tuple(sorted(rows))


def measured(snap):
    import stat
    return sum(row[2] for row in snap if stat.S_ISREG(row[1]))


def _now_ns() -> int:
    return time.time_ns()


def plan(cache: Path, limit: int, stale_ns: int | None = None, now_ns: int | None = None):
    """Return measured usage and eligible old sessions, excluding unknown buckets.

    With `stale_ns`, the newest session of a bucket whose newest session is at
    least that old is eligible as well (a bucket nobody builds into any more).
    """
    if stale_ns is not None and now_ns is None:
        now_ns = _now_ns()
    total: int | None = 0
    candidates = []
    protected = []
    for bucket in sorted(cache / name for name in os.listdir(cache)):
        try:
            tree = snapshot(bucket)
            total += measured(tree)
            if not bucket.is_dir() or not BUCKET.fullmatch(bucket.name):
                protected.append(f"{bucket}: unknown bucket layout")
                continue
            children = sorted(bucket / name for name in os.listdir(bucket))
            if any(child.name.endswith("-working") for child in children):
                protected.append(f"{bucket}: working session")
                continue
            sessions: list[tuple[int, str, Path, int, object]] = []
            for child in children:
                if child.is_dir() and SESSION.fullmatch(child.name):
                    child_snap = snapshot(child)
                    if not all((child / name).is_file() and not is_link(child / name)
                               for name in ("dep-graph.bin", "query-cache.bin", "work-products.bin")):
                        protected.append(f"{bucket}: incomplete session {child.name}")
                        sessions = []
                        break
                    sessions.append((child.stat().st_mtime_ns, child.name, child, measured(child_snap), child_snap))
                elif child.is_file() and LOCK.fullmatch(child.name):
                    continue
                else:
                    protected.append(f"{bucket}: unknown entry {child.name}")
                    sessions = []
                    break
            if not sessions:
                # A bucket emptied by an earlier stale removal keeps only its lock file; that is not news.
                if not all(child.is_file() and LOCK.fullmatch(child.name) for child in children):
                    protected.append(f"{bucket}: no complete session")
                continue
            sessions.sort(key=lambda row: (row[0], row[1]))
            for mtime, _name, path, size, child_snap in sessions[:-1]:
                candidates.append((mtime, str(path), path, size, child_snap, tree))
            if stale_ns is not None and now_ns is not None:
                mtime, _name, path, size, child_snap = sessions[-1]
                if now_ns - mtime >= stale_ns:
                    candidates.append((mtime, str(path), path, size, child_snap, tree))
        except (OSError, ValueError) as error:
            # If unreadable, its size is unknown; retain it and report the limit
            # as unverified even if measurable content is below the limit.
            protected.append(f"{bucket}: {error}")
            total = None
            break
    candidates.sort(key=lambda row: (row[0], row[1]))
    return total, candidates, protected


def _stale_ns(stale_days):
    """None or 0 disables stale-bucket removal; otherwise the age in nanoseconds."""
    if stale_days is None:
        return None
    if not math.isfinite(stale_days) or stale_days < 0:
        raise ValueError("--stale-days must be finite and non-negative")
    return int(stale_days * 86400 * 1_000_000_000) if stale_days > 0 else None


def trim(root, profile="iterate", limit_gb=64.0, dry_run=False, *, build_dir=None, stale_days=None):
    if not math.isfinite(limit_gb) or limit_gb < 0:
        raise ValueError("--limit-gb must be finite and non-negative")
    _stale_ns(stale_days)
    cache_dirs(Path(root), profile, build_dir)
    lane = contextlib.nullcontext() if dry_run else v.heavy_lane(v.resource_directory(Path(root)), 1800)
    with lane:
        return _trim(root, profile, limit_gb, dry_run, build_dir, stale_days)


def _trim(root, profile, limit_gb, dry_run, build_dir=None, stale_days=None):
    if not math.isfinite(limit_gb) or limit_gb < 0:
        raise ValueError("--limit-gb must be finite and non-negative")
    stale_ns = _stale_ns(stale_days)
    limit = int(limit_gb) * GIB + int((limit_gb % 1) * GIB)
    caches = cache_dirs(Path(root), profile, build_dir)
    primary = caches[0]
    present = [cache for cache in caches if cache.exists()]
    header = {"cache": str(primary), "build_dir": str(primary.parent.parent), "caches": [str(cache) for cache in present]}
    if not present:
        return {**header, "bytes": 0, "remaining": 0, "removed": [], "protected": [], "met": True, "dry_run": dry_run}
    total: int | None = 0
    candidates, protected = [], []
    for cache in present:
        size, found, reasons = plan(cache, limit, stale_ns)
        total = None if total is None or size is None else total + size
        candidates += found
        protected += reasons
    # One shared limit, so one order across the caches.
    candidates.sort(key=lambda row: (row[0], row[1]))
    result = {**header, "bytes": total, "remaining": total, "removed": [], "protected": protected, "met": False, "dry_run": dry_run}
    if total is None:
        return result
    remaining = total
    pending = candidates[:]
    phase, failed_path = "candidate", primary
    mismatch = None
    try:
        while pending and remaining > limit:
            _, _, path, size, session_snap, bucket_snap = pending.pop(0)
            failed_path = path
            mismatch = None
            cache = path.parent.parent  # <cache>/<bucket>/<session>
            if not dry_run:
                # Keep every guard; diagnostic snapshots never refresh the plan.
                phase = "ownership"
                cache_dirs(Path(root), profile, build_dir)
                phase = "path_guard"
                if is_link(path.parent) or is_link(path) or not path.resolve(strict=True).is_relative_to(cache.resolve(strict=True)) or clean._nested_link(path):
                    raise ValueError(f"unsafe session path: {path}")
                phase = "session_snapshot"
                actual = snapshot(path)
                if actual != session_snap:
                    mismatch = _snapshot_difference(session_snap, actual)
                    raise ValueError(f"session or bucket changed: {path}")
                phase, failed_path = "bucket_snapshot", path.parent
                actual = snapshot(path.parent)
                if actual != bucket_snap:
                    mismatch = _snapshot_difference(bucket_snap, actual)
                    raise ValueError(f"session or bucket changed: {path}")
                # Snapshot paths always use "/", whatever the platform separator.
                prefix = path.name + "/"
                before_children = tuple(row for row in bucket_snap if row[0] != "." and row[0] != path.name and not row[0].startswith(prefix))
                phase, failed_path = "attribute_prepare", path
                clean._clear_read_only(path)
                # Keep late owner/path/working checks after attribute preparation.
                phase = "post_prepare_ownership"
                cache_dirs(Path(root), profile, build_dir)
                phase = "post_prepare_path_guard"
                if is_link(path.parent) or is_link(path) or not path.resolve(strict=True).is_relative_to(cache.resolve(strict=True)) or clean._nested_link(path):
                    raise ValueError(f"unsafe session path after attribute preparation: {path}")
                phase, failed_path = "prepared_bucket_snapshot", path.parent
                prepared_bucket_snap = snapshot(path.parent)
                prepared_children = tuple(row for row in prepared_bucket_snap if row[0] != "." and row[0] != path.name and not row[0].startswith(prefix))
                if prepared_children != before_children:
                    mismatch = _snapshot_difference(before_children, prepared_children)
                    raise ValueError(f"bucket changed during attribute preparation: {path.parent}")
                phase, failed_path = "rmtree", path
                shutil.rmtree(path)
                # A successful removal must remain visible if a later guard fails.
                result["removed"].append(str(path))
                remaining -= size
                phase, failed_path = "post_remove_snapshot", path.parent
                new_bucket_snap = snapshot(path.parent)
                after_children = tuple(row for row in new_bucket_snap if row[0] != ".")
                if before_children != after_children:
                    mismatch = _snapshot_difference(before_children, after_children)
                    raise ValueError(f"bucket changed during removal: {path.parent}")
                for i, row in enumerate(pending):
                    if row[2].parent == path.parent:
                        pending[i] = (*row[:5], new_bucket_snap)
            else:
                result["removed"].append(str(path))
                remaining -= size
    except (OSError, ValueError) as error:
        result.update(state="FAIL", failed_phase=phase, failed_path=str(failed_path),
            error=f"{type(error).__name__}: {error}", remaining=None, remaining_verified=False,
            planned_remaining_after_completed_removals=remaining, met=False)
        if mismatch is not None:
            result["snapshot_mismatch"] = mismatch
        raise TrimError(str(error), result) from error
    result["remaining"] = remaining
    result["met"] = remaining <= limit
    return result


def warn_if_cache_is_elsewhere(root):
    """Say so when Cargo writes its cache somewhere this run did not look. Never deletes there."""
    try:
        configured = os.environ.get("CARGO_BUILD_BUILD_DIR") or build_paths.local_build_dir(root)
    except (OSError, ValueError) as error:
        print(f"trim_incremental: warning: could not read the local Cargo config: {error}", file=sys.stderr)
        return
    if configured and os.path.normcase(os.path.abspath(configured)) != os.path.normcase(os.path.abspath(root / "target")):
        # --build-dir takes only a literal path, so do not suggest rerunning with a Cargo template.
        advice = "" if "{" in configured else f' Rerun with --build-dir "{configured}"'
        print(f"trim_incremental: warning: only the repo target was checked; Cargo is configured to use "
              f"{configured}.{advice}", file=sys.stderr)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--limit-gb", type=float, default=64.0)
    parser.add_argument("--profile", default="iterate")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--stale-days", type=float, default=3.0,
                        help="also remove the newest session of a bucket untouched for this many days, oldest first and only while over the limit (default 3; 0 keeps the newest session of every bucket)")
    parser.add_argument("--build-dir", help="Explicit project-owned Cargo intermediate directory; defaults to repo target and never follows environment variables")
    args = parser.parse_args(argv)
    root = Path(__file__).resolve().parents[1]
    try:
        result = trim(root, args.profile, args.limit_gb, args.dry_run, build_dir=args.build_dir, stale_days=args.stale_days)
    except TrimError as error:
        print(json.dumps(error.report, sort_keys=True))
        print(f"trim_incremental: {error}", file=sys.stderr)
        return 1
    except (OSError, ValueError) as error:
        # No structured plan was returned: report unknown accounting, not zero
        # removals, including failures before planning or during lane release.
        print(json.dumps({"state": "FAIL", "failed_phase": "unreported",
            "failed_path": None, "error": f"{type(error).__name__}: {error}",
            "removed": None, "remaining": None, "remaining_verified": False}, sort_keys=True))
        print(f"trim_incremental: {error}", file=sys.stderr)
        return 1
    if args.build_dir is None:
        warn_if_cache_is_elsewhere(root)
    trimmed = " + ".join(result.get("caches") or [result["cache"]])
    print(f"{trimmed}: {result['bytes']} bytes; limit {args.limit_gb:g} GiB")
    for path in result["removed"]:
        print(f"{'would remove' if args.dry_run else 'removed'}: {path}")
    for reason in result["protected"]:
        print(f"protected: {reason}")
    if result["met"]:
        print(f"{'projected ' if args.dry_run else ''}remaining: {result['remaining']} bytes; limit met")
    else:
        print(f"limit not met or unverified; remaining: {result['remaining']} bytes (protected sessions retained)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
