"""Report, and only with --apply remove, disposable scratch under `target/`.

The Rust tests create their own scratch directories under
`target/validation/<batch>/tmp`, and Cargo used to create `incremental` caches
under `target/`; together they grew the tree to several GB. This tool is the
single place that measures and (optionally) clears them.

Nothing is deleted by default: the default run is a read-only report. Only
directories *named* `tmp` or `incremental` below this repository's own `target/`
are ever candidates. Evidence-like files inside them protect the entire candidate
by default. An optional --evidence-manifest explicitly accounts for each such file
with size/SHA-256 and either a verified archive outside all scratch paths, or a
caller-approved per-file discard decision for a disposable fixture. This tool does
not copy/archive files itself. A candidate bigger than `--protect-over-gib`
(default 2) is reported as expensive and needs `--include-expensive`, because
re-creating it costs real time (the DLC per-pack cache is one such directory).
Deletion also waits for `--days` (default 7) so a cache a batch is still using
is not removed under it; an empty scratch directory is always eligible because
it holds nothing to lose. Symlinks, junctions and anything resolving outside
`target/` are refused. `--json` prints the same report for other scripts;
`validation.py exec --clean-tmp` reuses it at the end of a scheduled batch.
Nested tmp layouts can be selected explicitly with repeatable --scratch-dir;
this does not add a recursive scan of validation data.
Stop producers before applying cleanup: metadata snapshots detect observed
changes, but they do not provide a live-writer lease.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import sys
import time

SCRATCH_NAMES = ("tmp", "incremental")
CATEGORIES = ("batch-tmp", "incremental")
GIB = 1024 ** 3
EVIDENCE_SUFFIXES = frozenset({
    ".log", ".json", ".jsonl", ".ndjson", ".txt", ".csv", ".tsv", ".xml", ".html", ".htm", ".md",
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".svg", ".pdf", ".mp4", ".webm", ".wav", ".mp3",
    ".aoww", ".sav", ".save", ".dmp", ".mdmp", ".trace", ".exe", ".dll", ".so", ".dylib", ".pdb",
    ".zip", ".gz", ".zst", ".7z", ".tar", ".sha256", ".sha512", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".lua",
})


def _snapshot(path):
    """Strict metadata snapshot, including membership; no content is copied/hashed."""
    path = Path(path)
    entries, evidence = [], []
    stack = [path]
    while stack:
        current = stack.pop()
        if _is_link(current):
            raise ValueError(f"contains a symlink or junction: {current}")
        info = current.lstat()
        relative = current.relative_to(path).as_posix()
        entries.append([relative, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_ino])
        if stat.S_ISDIR(info.st_mode):
            stack.extend(sorted(current.iterdir(), reverse=True))
        elif stat.S_ISREG(info.st_mode):
            if any(suffix.lower() in EVIDENCE_SUFFIXES for suffix in current.suffixes) or info.st_mode & 0o111:
                evidence.append(relative)
        else:
            raise ValueError(f"unsupported file type: {current}")
    encoded = json.dumps(sorted(entries), separators=(",", ":")).encode("utf-8")
    # chmod may change permissions/ctime during Windows deletion preparation;
    # membership, type, size, mtime and inode must still match afterwards.
    content = [[row[0], stat.S_IFMT(row[1]), row[2], row[3], row[5]] for row in sorted(entries)]
    return {"fingerprint": hashlib.sha256(encoded).hexdigest(),
            "content_fingerprint": hashlib.sha256(json.dumps(content, separators=(",", ":")).encode("utf-8")).hexdigest(),
            "evidence": sorted(evidence)}


def _bounded_file(root, value):
    """Resolve a caller-selected regular file without following any ancestor link."""
    if not isinstance(value, str):
        raise ValueError("manifest paths must be repository-relative strings")
    normalized = value.replace("\\", "/")
    parts = PurePosixPath(normalized).parts
    if (not parts or normalized.startswith("/") or ":" in normalized
            or any(part in {".", ".."} for part in normalized.split("/"))):
        raise ValueError(f"unsafe manifest path: {value!r}")
    path = root.joinpath(*parts)
    for ancestor in (path, *path.parents):
        if ancestor == root:
            break
        if _is_link(ancestor):
            raise ValueError(f"manifest path contains a symlink or junction: {value}")
    if not path.resolve().is_relative_to(root):
        raise ValueError(f"manifest path escapes repository: {value}")
    if not path.is_file():
        raise ValueError(f"manifest path is not a regular file: {value}")
    return path


def _inside_any(path, candidates):
    return any(path == candidate or path.is_relative_to(candidate) for candidate in candidates)


def _outside_scratch(path, root, candidates):
    if _inside_any(path, candidates) or any(part.lower() in SCRATCH_NAMES for part in path.relative_to(root).parts):
        raise ValueError(f"archive/manifest must stay outside all candidate and tmp/incremental paths: {path}")


def _verified_content(path, size, sha256):
    if not isinstance(size, int) or isinstance(size, bool) or size < 0 or not isinstance(sha256, str) or len(sha256) != 64:
        raise ValueError("each evidence decision requires explicit nonnegative bytes and SHA-256")
    try:
        int(sha256, 16)
    except ValueError as error:
        raise ValueError("invalid evidence SHA-256") from error
    before = path.stat()
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    after = path.stat()
    signature = lambda info: (info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_ino)
    if signature(before) != signature(after) or before.st_size != size or digest != sha256.lower():
        raise ValueError(f"evidence size/hash changed or disagrees with manifest: {path}")


def _verify_evidence_decision(root, entry, candidates):
    source = _bounded_file(root, entry.get("source"))
    if not _inside_any(source, candidates):
        raise ValueError(f"manifest source is outside this cleanup's candidate set: {source}")
    key = source.relative_to(root).as_posix()
    size, digest = entry.get("bytes"), entry.get("sha256")
    _verified_content(source, size, digest)
    action = entry.get("action")
    if action == "retain":
        archive = _bounded_file(root, entry.get("archive"))
        _outside_scratch(archive, root, candidates)
        _verified_content(archive, size, digest)
        return key, {"source": key, "action": "retain", "bytes": size, "sha256": digest.lower(),
                     "archive": archive.relative_to(root).as_posix()}
    if action == "discard" and "archive" not in entry:
        return key, {"source": key, "action": "discard", "bytes": size, "sha256": digest.lower(),
                     "reason": "caller explicitly approved this file as a disposable fixture"}
    raise ValueError("evidence action must be retain with archive, or explicit per-file discard")


def _evidence_decisions(root, manifest, candidate_paths):
    """Verify an explicit inventory; archives already exist, never create copies.

    JSON example: {"schema":1,"files":[{"source":"target/validation/b/tmp/run.log",
    "action":"retain","archive":"target/validation/b/evidence/run.log",
    "bytes":123,"sha256":"<64 hex digits>"}]}. A disposable fixture instead uses
    action="discard" and no archive, still with its individual bytes/SHA-256.
    """
    if manifest is None:
        return {}, None
    path = Path(manifest)
    if path.is_absolute():
        try:
            path = path.relative_to(root)
        except ValueError as error:
            raise ValueError("evidence manifest must be inside the repository") from error
    path = _bounded_file(root, str(path))
    _outside_scratch(path, root, candidate_paths)
    if path.stat().st_size > 8 * 1024 * 1024:
        raise ValueError("evidence manifest exceeds 8 MiB; use a bounded per-batch inventory")
    content = path.read_bytes()
    parsed = json.loads(content)
    if (not isinstance(parsed, dict) or type(parsed.get("schema")) is not int
            or parsed.get("schema") != 1 or not isinstance(parsed.get("files"), list)):
        raise ValueError("evidence manifest requires schema=1 and files=[source, action, bytes, sha256, archive?]")
    decisions = {}
    for entry in parsed["files"]:
        if not isinstance(entry, dict):
            raise ValueError("each evidence decision must be an object")
        key, decision = _verify_evidence_decision(root, entry, candidate_paths)
        if key in decisions:
            raise ValueError(f"duplicate evidence decision: {key}")
        decisions[key] = decision
    return decisions, {"path": str(path), "sha256": hashlib.sha256(content).hexdigest()}


def _revalidate_evidence(root, manifest_identity, decisions, candidates):
    if manifest_identity is None:
        return
    path = _bounded_file(root, Path(manifest_identity["path"]).relative_to(root).as_posix())
    _outside_scratch(path, root, candidates)
    if hashlib.sha256(path.read_bytes()).hexdigest() != manifest_identity["sha256"]:
        raise ValueError("evidence manifest changed after planning")
    for decision in decisions:
        _, current = _verify_evidence_decision(root, decision, candidates)
        if current != decision:
            raise ValueError("evidence decision changed after planning")


def _evidence_snapshot(root, manifest_identity, decisions):
    """Observe the exact reviewed files around the final hash pass; no recursion."""
    paths = set()
    if manifest_identity is not None:
        paths.add(Path(manifest_identity["path"]).relative_to(root).as_posix())
    for decision in decisions:
        paths.add(decision["source"])
        if decision["action"] == "retain":
            paths.add(decision["archive"])
    result = {}
    for value in sorted(paths):
        info = _bounded_file(root, value).stat()
        result[value] = (info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_ino)
    return result


def _category(path):
    return "batch-tmp" if path.name == "tmp" else "incremental"


def _measure(path):
    """Return (bytes, files, newest mtime) without following links."""
    total = files = 0
    newest = 0.0
    stack = [path]
    while stack:
        current = stack.pop()
        try:
            entries = list(os.scandir(current))
        except OSError:
            continue
        for entry in entries:
            try:
                child = Path(entry.path)
                if _is_link(child):
                    continue
                if entry.is_dir(follow_symlinks=False):
                    stack.append(child)
                    continue
                info = entry.stat(follow_symlinks=False)
            except OSError:
                continue
            total += info.st_size
            files += 1
            newest = max(newest, info.st_mtime)
    if not newest:
        try:
            newest = path.stat().st_mtime
        except OSError:
            newest = 0.0
    return total, files, newest


def _is_link(path):
    """True for a symlink or a Windows junction: neither may be traversed.

    `Path.is_junction` needs Python 3.12; on an older interpreter only real
    symlinks are recognised, which is the safe subset of the same rule.
    """
    return path.is_symlink() or (hasattr(path, "is_junction") and path.is_junction())


def _refusal(path, target):
    """Why this candidate must not be touched, or None."""
    path = Path(path)
    target = Path(target)
    try:
        for ancestor in (path, *path.parents):
            if ancestor == target.parent:
                break
            if _is_link(ancestor):
                return "symlink or junction"
    except OSError as error:
        return f"unreadable link state: {type(error).__name__}"
    try:
        resolved = path.resolve()
    except OSError as error:
        return f"unresolvable: {type(error).__name__}"
    target = target.resolve()
    if resolved == target or target not in resolved.parents:
        return "resolves outside target"
    if resolved.name not in SCRATCH_NAMES:
        return "not a scratch directory name"
    if len(resolved.relative_to(target).parts) < 2:
        return "too close to the target root"
    return None


def _nested_link(path):
    """The first symlink or junction inside a candidate tree, or None.

    Removal descends the tree, so a link inside it could delete content that
    belongs to its target; such a candidate is reported instead of cleared.
    """
    stack = [Path(path)]
    while stack:
        current = stack.pop()
        try:
            entries = list(os.scandir(current))
        except OSError:
            continue
        for entry in entries:
            child = Path(entry.path)
            try:
                if _is_link(child):
                    return str(child)
                if entry.is_dir(follow_symlinks=False):
                    stack.append(child)
            except OSError:
                return str(child)
    return None


def candidate_paths(target):
    """Existing scratch directories below `target/`, deepest layouts included."""
    target = Path(target)
    paths = set()
    validation = target / "validation"
    if validation.is_dir():
        for child in sorted(validation.iterdir()):
            if (child / "tmp").is_dir():
                paths.add(child / "tmp")
    for depth in (1, 2, 3):
        for found in target.glob("/".join(["*"] * depth) + "/incremental"):
            if found.is_dir():
                paths.add(found)
    return sorted(paths)


def _explicit_scratch(root, value):
    path = Path(value)
    if ".." in path.parts:
        raise ValueError("--scratch-dir cannot contain parent traversal")
    if not path.is_absolute():
        path = root / path
    if path.name != "tmp":
        raise ValueError("--scratch-dir must name an existing tmp directory")
    reason = _refusal(path, root / "target")
    if reason:
        raise ValueError(f"unsafe --scratch-dir {path}: {reason}")
    if not path.is_dir():
        raise ValueError(f"--scratch-dir is not an existing directory: {path}")
    return path.resolve()


def explicit_scratch_dirs(root, values):
    """Validate and deduplicate explicit tmp paths without scanning their contents."""
    root = Path(root).resolve()
    paths = sorted({_explicit_scratch(root, value) for value in values})
    for index, path in enumerate(paths):
        if any(path.is_relative_to(other) or other.is_relative_to(path) for other in paths[:index]):
            raise ValueError(f"overlapping scratch candidates are refused: {path}")
    return paths


def candidates(root, protect_over_gib=2.0, categories=None, now=None, scratch_dirs=(), scope="all"):
    """Measure every candidate; nothing is modified."""
    root = Path(root).resolve()
    target = root / "target"
    now = time.time() if now is None else now
    limit = max(0.0, protect_over_gib) * GIB
    records, refused = [], []
    if scope not in ("all", "explicit"):
        raise ValueError(f"invalid scratch scope: {scope!r}")
    if scope == "explicit" and not scratch_dirs:
        raise ValueError("explicit scope requires at least one --scratch-dir")
    if scope == "explicit" and categories and set(categories) != {"batch-tmp"}:
        raise ValueError("explicit scope only supports the batch-tmp category")
    if scratch_dirs and categories and "batch-tmp" not in categories:
        raise ValueError("--scratch-dir requires the batch-tmp category")
    explicit = set(explicit_scratch_dirs(root, scratch_dirs))
    if _is_link(target):
        return [], [{"path": str(target), "reason": "target is a symlink or junction"}]
    discovered = set(candidate_paths(target)) if scope == "all" else set()
    paths = sorted(path for path in discovered | explicit
                   if not categories or _category(path) in categories)
    for index, path in enumerate(paths):
        if any(path.is_relative_to(other) or other.is_relative_to(path) for other in paths[:index]):
            raise ValueError(f"overlapping scratch candidates are refused: {path}")
    for path in paths:
        category = _category(path)
        if categories and category not in categories:
            continue
        reason = _refusal(path, target)
        if reason:
            refused.append({"path": str(path), "reason": reason})
            continue
        size, files, newest = _measure(path)
        try:
            snapshot = _snapshot(path)
            snapshot_error = None
        except (OSError, ValueError) as error:
            snapshot, snapshot_error = None, str(error)
        age_days = max(0.0, (now - newest) / 86400.0) if newest else 0.0
        records.append({"path": path.relative_to(root).as_posix(), "absolute": str(path),
                        "category": category, "bytes": size, "files": files,
                        "age_days": round(age_days, 2),
                        "snapshot": snapshot, "snapshot_error": snapshot_error,
                        "expensive": bool(limit) and size >= limit,
                        "reason": f"over {protect_over_gib:g} GiB" if bool(limit) and size >= limit else ""})
    records.sort(key=lambda row: (-row["bytes"], row["path"]))
    return records, refused


def sweep(root, apply=False, days=7, protect_over_gib=2.0, include_expensive=False,
          categories=None, now=None, evidence_manifest=None, scratch_dirs=(), scope="all"):
    """Report the disposable scratch; with apply=True remove the eligible part."""
    if not math.isfinite(days) or not math.isfinite(protect_over_gib):
        raise ValueError("--days and --protect-over-gib must be finite")
    if days < 0 or protect_over_gib < 0:
        raise ValueError("--days and --protect-over-gib cannot be negative")
    root = Path(root).resolve()
    if scope == "explicit" and not categories:
        categories = ("batch-tmp",)
    records, refused = candidates(root, protect_over_gib, categories, now, scratch_dirs, scope)
    candidate_set = [root / record["path"] for record in records]
    decisions, manifest_identity = _evidence_decisions(root, evidence_manifest, candidate_set)
    eligible_bytes = protected_bytes = 0
    for record in records:
        evidence = [f"{record['path']}/{name}" for name in (record["snapshot"] or {}).get("evidence", [])]
        accounted = [row for name, row in decisions.items() if (root / name).is_relative_to(root / record["path"])]
        record["evidence"] = evidence
        record["evidence_decisions"] = accounted
        unaccounted = [name for name in evidence if name not in decisions]
        if record["snapshot_error"]:
            record["eligible"] = False
            record["reason"] = record["snapshot_error"]
        elif unaccounted:
            record["eligible"] = False
            record["reason"] = f"contains {len(unaccounted)} unaccounted evidence file(s); archive or explicitly review each in --evidence-manifest"
        elif record["expensive"] and not include_expensive:
            record["eligible"] = False
            if not record["reason"]:
                record["reason"] = "expensive to re-create"
        elif record["files"] and record["age_days"] < days:
            record["eligible"] = False
            record["reason"] = record["reason"] or f"used within {days} day(s)"
        else:
            record["eligible"] = True
        if record["eligible"]:
            eligible_bytes += record["bytes"]
        else:
            protected_bytes += record["bytes"]
    report = {"root": str(root), "scope": scope, "categories": list(categories) if categories else list(CATEGORIES),
              "days": days, "protect_over_gib": protect_over_gib, "include_expensive": include_expensive,
              "state": "REPORT", "candidates": records, "refused": refused,
              "candidate_bytes": sum(r["bytes"] for r in records),
              "eligible_bytes": eligible_bytes, "protected_bytes": protected_bytes,
              "evidence_manifest": manifest_identity,
              "evidence_policy": "evidence-like files protect candidates by default; retain verifies pre-existing archives; discard is caller-approved per-file fixture removal",
              "limits": "metadata snapshots detect observed changes, not a writer lease; stop producers before apply",
              "removed": [], "removed_bytes": 0, "errors": []}
    if not apply:
        return report
    report["state"] = "APPLIED"
    for record in records:
        if record["snapshot_error"]:
            report["errors"].append({"path": record["path"], "reason": record["snapshot_error"]})
        if not record["eligible"]:
            continue
        path = root / record["path"]
        try:
            reason = _refusal(path, root / "target")
            if reason:
                raise ValueError(reason)
            if _snapshot(path) != record["snapshot"]:
                raise ValueError("candidate changed after planning; no files removed")
            # Revalidate reviewed sources, archives and the manifest immediately
            # before removal; neither a stale approval nor changed archive is enough.
            _revalidate_evidence(root, manifest_identity, record["evidence_decisions"], candidate_set)
            if _snapshot(path) != record["snapshot"]:
                raise ValueError("candidate changed during evidence verification")
            _clear_read_only(path)
            reason = _refusal(path, root / "target")
            if reason:
                raise ValueError(reason)
            prepared_snapshot = _snapshot(path)
            if prepared_snapshot["content_fingerprint"] != record["snapshot"]["content_fingerprint"]:
                raise ValueError("candidate changed during deletion preparation")
            prepared_evidence = _evidence_snapshot(root, manifest_identity, record["evidence_decisions"])
            _revalidate_evidence(root, manifest_identity, record["evidence_decisions"], candidate_set)
            if _snapshot(path) != prepared_snapshot:
                raise ValueError("candidate changed during final evidence verification")
            if _evidence_snapshot(root, manifest_identity, record["evidence_decisions"]) != prepared_evidence:
                raise ValueError("reviewed evidence changed during final verification")
            # A parent can be redirected while the long hash pass runs without
            # changing the candidate's inode/content. Recheck topology last.
            reason = _refusal(path, root / "target")
            if reason:
                raise ValueError(reason)
        except (OSError, ValueError) as error:
            report["errors"].append({"path": record["path"], "reason": str(error)})
            continue
        shutil.rmtree(path, ignore_errors=True)
        if path.exists():
            report["errors"].append({"path": record["path"], "reason": "still present after removal"})
            continue
        report["removed"].append({"path": record["path"], "bytes": record["bytes"], "files": record["files"]})
        report["removed_bytes"] += record["bytes"]
    report["candidate_bytes"] = sum(r["bytes"] for r in records if (root / r["path"]).exists())
    return report


def _clear_read_only(path):
    """Make a tree removable; Windows keeps read-only files and directories undeletable."""
    def clear(target):
        if _is_link(target):
            raise ValueError(f"contains a symlink or junction: {target}")
        try:
            mode = target.lstat().st_mode
            if not mode & stat.S_IWRITE:
                os.chmod(target, mode | stat.S_IWRITE)
        except OSError:
            pass

    # os.walk yields only what is inside `path`; the directory itself needs it too.
    clear(Path(path))
    for current, directories, files in os.walk(path, followlinks=False):
        for name in files + directories:
            clear(Path(current) / name)



def dlc_cache_roots(root, environ=None, home=None, platform=None):
    """Same defaults as DLC mount, plus legacy checkout cache. Never delete."""
    env=os.environ if environ is None else environ
    home=Path.home() if home is None else Path(home)
    platform=os.name if platform is None else platform
    rows=[]
    if env.get("AOWW_CACHE_DIR"):
        rows.append(("override",Path(env["AOWW_CACHE_DIR"])))
    if platform=="nt":
        if env.get("LOCALAPPDATA"):
            rows.append(("user-default",Path(env["LOCALAPPDATA"])/"AgeOfWorldWars/cache/dlc"))
        # Before 2026-11-27 the mount fell back to HOME/.cache; report it so it can be removed by hand.
        rows.append(("legacy-home",home/".cache/AgeOfWorldWars/dlc"))
    else:
        cache=Path(env["XDG_CACHE_HOME"]) if env.get("XDG_CACHE_HOME") else home/".cache"
        rows.append(("user-default",cache/"AgeOfWorldWars/dlc"))
    rows.append(("legacy-checkout",Path(root)/"target/asset-cache/dlc"))
    seen=set();result=[]
    for kind,path in rows:
        key=os.path.normcase(os.path.abspath(path))
        if key not in seen:
            seen.add(key);result.append((kind,path))
    return result


def dlc_cache_report(root, active=(), measure=False, environ=None, home=None, platform=None):
    """Bounded metadata inventory, never guessed liveness, no cache deletion path.

    --active-cache is explicit evidence of selection, not a running-reader lease.
    Without it usage remains unknown. publish-lock presence is conservatively busy.
    Recursing for byte sizes is opt-in; default never reads content assets.
    """
    selected={os.path.normcase(os.path.abspath(p)) for p in active}
    roots=[]
    for kind,path in dlc_cache_roots(root,environ,home,platform):
        record={"kind":kind,"path":str(path),"state":"absent","entries":[],"errors":[],"deletion":"manual-only; --apply never removes DLC cache"}
        roots.append(record)
        try:
            if _is_link(path):
                record["state"]="refused-link";continue
            if not path.exists():continue
            if not path.is_dir():
                record["state"]="not-directory";continue
            record["state"]="present"
            entries=sorted(path.iterdir(),key=lambda p:p.name)
            record["source_indexes"]=[str(p) for p in entries if p.name.endswith(".source-index.json") and not _is_link(p)]
            record["source_index_locks"]=[str(p) for p in entries if p.name.endswith(".source-index.publish-lock")]
            for child in entries:
                if _is_link(child):
                    record["errors"].append({"path":str(child),"reason":"symlink or junction; not traversed"});continue
                if not child.is_dir():continue
                manifest=child/".aoww-mount.json"
                complete=False;fingerprint=None
                if manifest.is_file() and not _is_link(manifest) and manifest.stat().st_size<=1024*1024:
                    try:
                        parsed=json.loads(manifest.read_text(encoding="utf-8"))
                        if isinstance(parsed,dict) and all(isinstance(parsed.get(k),str) for k in ("simulation_digest","cosmetic_digest","configuration_digest")):
                            fingerprint={k:parsed[k] for k in ("simulation_digest","cosmetic_digest","configuration_digest")}
                            complete=True
                    except (OSError,ValueError):pass
                lock=child.with_suffix(".publish-lock")
                busy=lock.exists() or _is_link(lock)
                explicit=os.path.normcase(os.path.abspath(child)) in selected
                usage="busy-or-publishing" if busy else "selected" if explicit else "not-selected" if selected else "unknown"
                row={"path":str(child),"complete_manifest":complete,"fingerprint":fingerprint,"usage":usage,
                    "publish_lock_present":busy,"eligible":False,"deletion":"manual-only",
                    "manual_review_candidate":complete and not busy and not explicit,
                    "bytes":None,"files":None,"measurement":"metadata-only"}
                if measure:
                    size,files,_=_measure(child);row.update(bytes=size,files=files,measurement="explicit recursive measurement, links skipped")
                record["entries"].append(row)
        except OSError as error:
            record["state"]="unreadable";record["errors"].append({"reason":str(error)})
    env=os.environ if environ is None else environ
    platform=os.name if platform is None else platform
    warning="LOCALAPPDATA missing; mount requires AOWW_CACHE_DIR on Windows" if platform=="nt" and not env.get("LOCALAPPDATA") and not env.get("AOWW_CACHE_DIR") else None
    return {"roots":roots,"read_only":True,"configuration_warning":warning,"active_selection_evidence":list(map(str,active)),
        "limits":"not-selected is not proof of unused by other processes; publish-lock is not a reader lease; no automatic retention or removal"}


def human(report):
    lines = [f"scratch report for {report['root']} (state {report['state']})",
             f"{'bytes':>13}  {'files':>6}  {'age_d':>6}  {'eligible':<8}  path"]
    for record in report["candidates"]:
        lines.append(f"{record['bytes']:>13}  {record['files']:>6}  {record['age_days']:>6}  "
                     f"{'yes' if record['eligible'] else 'no':<8}  {record['path']}"
                     + (f"  [{record['reason']}]" if record["reason"] else ""))
        for decision in record.get("evidence_decisions", []):
            if decision["action"] == "retain":
                lines.append(f"  verified retained: {decision['source']} -> {decision['archive']} sha256={decision['sha256']}")
            else:
                lines.append(f"  caller-approved disposable fixture: {decision['source']} sha256={decision['sha256']}")
    for row in report["refused"]:
        lines.append(f"refused: {row['path']}  [{row['reason']}]")
    lines.append(f"candidates {len(report['candidates'])}, {report['candidate_bytes']} bytes; "
                 f"eligible {report['eligible_bytes']}; protected {report['protected_bytes']}; "
                 f"removed {report['removed_bytes']} in {len(report['removed'])} director(ies)")
    if report["state"] == "REPORT":
        lines.append("nothing was deleted; pass --apply to remove the eligible directories")
    for cache_root in report.get("dlc_cache",{}).get("roots",[]):
        lines.append(f"DLC cache [{cache_root['kind']}] {cache_root['path']}: {cache_root['state']} (report only)")
        for entry in cache_root["entries"]:
            lines.append(f"  {entry['usage']}: {entry['path']} complete={entry['complete_manifest']} bytes={entry['bytes']} manual-only")
    return "\n".join(lines)


def parser():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--root", default=str(Path(__file__).resolve().parents[1]))
    p.add_argument("--apply", action="store_true", help="delete the eligible directories; default is a read-only report")
    p.add_argument("--days", type=float, default=7.0, help="only remove scratch unused for this many days (default 7; 0 for any age)")
    p.add_argument("--protect-over-gib", type=float, default=2.0, help="treat a larger candidate as expensive (default 2; 0 disables)")
    p.add_argument("--include-expensive", action="store_true", help="also remove candidates over --protect-over-gib")
    p.add_argument("--category", choices=CATEGORIES, action="append", help="restrict to one category; repeatable")
    p.add_argument("--scope", choices=("all", "explicit"), default="all", help="all discovered scratch (default), or only explicitly named tmp directories")
    p.add_argument("--scratch-dir", action="append", default=[], help="explicit nested tmp directory inside target, repository-relative or bounded absolute; repeatable, no recursive discovery")
    p.add_argument("--evidence-manifest", help="explicit per-file retain/archive or disposable-fixture discard decisions, each with bytes/SHA-256; archives must already exist outside scratch")
    p.add_argument("--json", action="store_true", help="print the report as one JSON object")
    p.add_argument("--no-dlc-cache-report", action="store_true", help="omit bounded shared/legacy DLC cache metadata report")
    p.add_argument("--active-cache", action="append", default=[], help="explicit selected cache path; not a liveness claim")
    p.add_argument("--measure-dlc-cache", action="store_true", help="opt-in recursive size scan; still never deletes DLC cache")
    return p


def main(argv=None):
    args = parser().parse_args(argv)
    try:
        if args.scope == "explicit" and (args.active_cache or args.measure_dlc_cache):
            raise ValueError("DLC cache reporting options require --scope all")
        report = sweep(args.root, apply=args.apply, days=args.days,
                       protect_over_gib=args.protect_over_gib,
                       include_expensive=args.include_expensive, categories=args.category,
                       evidence_manifest=args.evidence_manifest, scratch_dirs=args.scratch_dir, scope=args.scope)
    except (OSError, ValueError) as error:
        print(f"clean: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    if args.scope == "all" and not args.no_dlc_cache_report:
        report["dlc_cache"] = dlc_cache_report(args.root, active=args.active_cache, measure=args.measure_dlc_cache)
    print(json.dumps(report, sort_keys=True) if args.json else human(report))
    return 1 if report["errors"] else 0


if __name__ == "__main__":
    sys.exit(main())
