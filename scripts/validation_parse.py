"""Pure parsers and selectors for Cargo and libtest output.

Split from validation.py, which re-exports the original helpers.
"""
from __future__ import annotations

import json
import math
from pathlib import Path
import re
import subprocess


_BANNER = re.compile(r"^running \d+ tests?[ \t]*\r?$", re.MULTILINE)
_RESULT = re.compile(r"^test result: (?:ok|FAILED)\.[ \t]+\d+ passed.*$", re.MULTILINE)
_SECTION = re.compile(r"^[ \t]*(?:Running .+ \(.+\)|Doc-tests \S+)[ \t]*\r?$", re.MULTILINE)
_ABORT = re.compile(r"^[ \t]*(?:error: )?process (?:exited abnormally|didn't exit successfully)", re.MULTILINE)


def _pair_suites(output: str) -> tuple[list[str], bool, int | None]:
    summaries: list[str] = []
    depth = 0
    incomplete = False
    start = offset = 0
    for raw in output.splitlines(keepends=True):
        line = raw.rstrip("\r\n")
        if _BANNER.fullmatch(line):
            if not depth:
                start = offset
            depth += 1
        elif _RESULT.match(line):
            if not depth:
                incomplete = True
            else:
                depth -= 1
                if not depth:
                    summaries.append(line)
        elif _ABORT.match(line):
            incomplete = True
            depth = max(0, depth - 1)
        offset += len(raw)
    return summaries, incomplete or depth != 0, start if depth else None


def parse_test_results(output: str) -> tuple[list[str], bool]:
    """Return completed outer summaries and whether any harness was interrupted."""
    if not _BANNER.search(output):
        # Older logs omit banners. Only the final result per Cargo section
        # belongs to the parent. Plain result-only logs have no such grouping.
        sections = _SECTION.split(output)
        if len(sections) == 1:
            return _RESULT.findall(output), bool(_ABORT.search(output))
        groups = [_RESULT.findall(section) for section in sections]
        return [rows[-1] for rows in groups if rows], bool(_ABORT.search(output)) or not all(groups[1:])

    # Cargo headers on stderr may precede earlier stdout, even within a nested
    # run. Only use them for recovery when stdout cannot be paired on its own.
    rows, incomplete, unfinished = _pair_suites(output)
    if unfinished is not None:
        # Never reinterpret a completed parent if a later binary crashes.
        for section in _SECTION.split(output[unfinished:])[1:]:
            rows.extend(_pair_suites(section)[0])
    # A binary can terminate before libtest even prints its banner.
    return rows, incomplete or len(_SECTION.findall(output)) > len(rows)


def outer_test_results(output: str) -> list[str]:
    return parse_test_results(output)[0]


def cargo_artifact(log, kind, root, package="aoww"):
    found = []
    for line in Path(log).read_text(encoding="utf-8").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("reason") != "compiler-artifact" or not event.get("executable"):
            continue
        target = event["target"]
        expected = {(Path(root) / "src/main.rs").resolve(), (Path(root) / "src/lib.rs").resolve()}
        if package == "aoww" and Path(target["src_path"]).resolve() not in expected:
            continue
        if package != "aoww" and target.get("name") != package.replace("-", "_"):
            continue
        if event["profile"]["test"] != (kind == "test"):
            continue
        found.append(event)
    if len(found) != 1:
        raise ValueError(f"Expected one Cargo {kind} artifact, found {len(found)}")
    return found[0]

def _feature_tokens(requested):
    """Accept Cargo's comma/whitespace separated feature arguments."""
    values = [requested] if isinstance(requested, str) else requested
    return [part for value in values for part in re.split(r"[,\s]+", value) if part]

def test_output_ok(output, expected=None, expected_ignored=0):
    # A caught/should-panic panic is a successful test; the harness summary and
    # process exit, rather than the word "panicked", establish test success.
    if re.search(r"skipped: no (?:native )?game data at|FAILED", output):
        return False
    matches = re.findall(r"test result: ok\.\s+(\d+) passed; 0 failed; (\d+) ignored; (\d+) measured; (\d+) filtered out", output)
    return bool(matches) and all(int(p) > 0 and int(i) == expected_ignored and int(m) == 0 and
        (expected is None or int(p) == expected) for p, i, m, _ in matches)

def validate_test_filters(filters, *, allow_all=False):
    """Validate libtest name selectors before treating any value as an argument."""
    if not filters or isinstance(filters, str):
        raise ValueError("at least one explicit test filter is required")
    if allow_all and list(filters) == [""]:
        return
    for selector in filters:
        if (not isinstance(selector, str) or not selector.strip()
                or selector.lstrip().startswith("-")
                or re.search(r"[\x00-\x1f\x7f-\x9f\u2028\u2029]", selector)):
            raise ValueError("test filters must be nonempty name selectors, without options or control characters")

def test_discovery_command(binary, filters, *, exact=False, ignored=False, allow_all=False):
    """List only requested libtest names; refuse an oversized command unchanged."""
    if isinstance(filters, str):
        raise ValueError("at least one explicit test filter is required")
    try:
        filters = list(filters)
    except TypeError as error:
        raise ValueError("at least one explicit test filter is required") from error
    validate_test_filters(filters, allow_all=allow_all)
    selectors = list(dict.fromkeys(filters))
    full_suite = allow_all and selectors == [""]
    command = [str(binary)]
    if not full_suite:
        command.extend(selectors)
        if exact:
            command.append("--exact")
    command.extend(["--list", "--format=terse"])
    if ignored:
        command.append("--ignored")
    units = len(subprocess.list2cmdline(command).encode("utf-16-le")) // 2 + 1
    if units > 30000:
        raise ValueError("test discovery command exceeds the 30000 UTF-16-unit budget")
    return command

def listed_test_names(output):
    """Stable libtest listing; benchmark entries cannot satisfy a test filter."""
    return sorted(set(re.findall(r"^(.+): test\r?$", output, re.M)))

def select_test_names(available, ignored, filters, *, exact=False, minimums=None,
                      include_ignored=False, allow_all=False):
    """Resolve every selector independently, then return its deduplicated union.

    `minimums` maps selectors to minimum executable match counts (default one).
    With include_ignored, ignored test names become executable `runnable` names.
    Only an explicit allow_all permits the internal full-suite selector [''].
    """
    validate_test_filters(filters, allow_all=allow_all)
    available, ignored = set(available), set(ignored)
    if not ignored <= available:
        raise ValueError("ignored discovery disagrees with the complete test inventory")
    minimums = {} if minimums is None else minimums
    per_filter, selected, invalid = {}, set(), []
    for selector in dict.fromkeys(filters):
        minimum = minimums.get(selector, 1)
        if not isinstance(minimum, int) or isinstance(minimum, bool) or minimum < 1:
            raise ValueError("minimum test counts must be positive integers")
        matches = sorted(name for name in available
                         if (selector == "" and allow_all) or (name == selector if exact else selector in name))
        runnable = matches if include_ignored else sorted(set(matches) - ignored)
        per_filter[selector] = {"matches": matches, "runnable": runnable,
                                "ignored": sorted(set(matches) & ignored)}
        selected.update(runnable)
        if len(runnable) < minimum:
            invalid.append(f"{selector!r}: {len(runnable)} runnable, requires >= {minimum}")
    if invalid:
        raise ValueError("test filters matched too few runnable tests: " + "; ".join(invalid))
    return {"per_filter": per_filter, "selected_names": sorted(selected)}

def parse_libtest_json(output, expected_passed=None, expected_ignored=0):
    """Strict complete libtest JSON evidence; exact timers include fixture waits."""
    rows, finished, suites = [], set(), []
    started = set()
    for line in output.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            if line.lstrip().startswith('{"type":'):
                raise ValueError("Malformed libtest JSON evidence") from None
            continue
        if not isinstance(event, dict):
            continue
        kind, action = event.get("type"), event.get("event")
        if kind == "suite" and action in {"ok", "failed"}:
            suites.append(event)
        if kind != "test":
            continue
        name = event.get("name")
        if not isinstance(name, str) or not name:
            raise ValueError("Missing libtest test name")
        if action == "started":
            if name in started:
                raise ValueError("Duplicate libtest start")
            started.add(name)
        elif action in {"ok", "failed", "ignored"}:
            if name in finished:
                raise ValueError("Duplicate libtest completion")
            finished.add(name)
            seconds = event.get("exec_time")
            if action != "ignored" and (not isinstance(seconds, (int, float)) or isinstance(seconds, bool)
                    or not math.isfinite(seconds) or seconds < 0):
                raise ValueError("Missing or invalid --report-time completion timer")
            rows.append({"test": name, "result": action, "seconds": seconds, "reason": event.get("message")})
    if len(suites) != 1:
        raise ValueError("Missing or duplicate libtest suite result")
    suite = suites[0]
    counts = {key: suite.get(key) for key in ("passed", "failed", "ignored", "filtered_out")}
    if any(not isinstance(value, int) or isinstance(value, bool) or value < 0 for value in counts.values()):
        raise ValueError("Invalid libtest suite counts")
    actual = {"passed": sum(r["result"] == "ok" for r in rows),
              "failed": sum(r["result"] == "failed" for r in rows),
              "ignored": sum(r["result"] == "ignored" for r in rows)}
    if any(actual[key] != counts[key] for key in actual):
        raise ValueError("Suite counts disagree with individual test evidence")
    if suite["event"] != "ok" or counts["failed"] or counts["passed"] == 0:
        raise ValueError("libtest suite did not pass nonempty tests")
    if expected_passed is not None and counts["passed"] != expected_passed:
        raise ValueError("Unexpected libtest passed count")
    if counts["ignored"] != expected_ignored:
        raise ValueError("Unexpected libtest ignored count")
    ranking = sorted((r for r in rows if r["result"] != "ignored"), key=lambda r: (-r["seconds"], r["test"]))
    return {"schema": 1, "state": "PASS", "counts": counts, "tests": rows, "top50": ranking[:50],
            "method": "libtest --report-time JSON exec_time, measured in test runtime; includes shared data/fixture waiting, parallel durations overlap; not CPU time"}

def isolated_names(requested, selection, available):
    """The requested tests that run in a process of their own: those the selection runs.

    The shared process drops them with `--skip NAME`, a substring match, so each
    name must occur in exactly one listed test or other tests would vanish too.
    """
    selected = set(selection["selected_names"])
    names = []
    for name in dict.fromkeys(requested):
        if name not in selected:
            continue
        if sum(name in other for other in available) != 1:
            raise ValueError(f"isolated test {name!r} is part of other test names; --skip would drop them too")
        names.append(name)
    return names

def merged_suite_report(shared_output, isolated_outputs, expected_passed, expected_ignored=0):
    """One suite report from the shared process and one process per isolated test.

    `isolated_outputs` pairs each isolated name with its process output; each must
    have run exactly that test. The merged counts equal a single process run.
    """
    try:
        shared = parse_libtest_json(shared_output, None if expected_passed is None else expected_passed - len(isolated_outputs),
                                    expected_ignored)
    except ValueError as error:
        raise ValueError(f"shared test process: {error}") from error
    rows, counts = list(shared["tests"]), dict(shared["counts"])
    for name, output in isolated_outputs:
        try:
            report = parse_libtest_json(output, 1, 0)
        except ValueError as error:
            raise ValueError(f"isolated test process {name!r}: {error}") from error
        if [row["test"] for row in report["tests"]] != [name]:
            raise ValueError(f"isolated process for {name!r} ran other tests")
        rows.extend(report["tests"])
        counts["passed"] += 1
    counts["filtered_out"] -= len(isolated_outputs)
    if counts["filtered_out"] < 0 or len({row["test"] for row in rows}) != len(rows):
        raise ValueError("isolated tests also ran in the shared process")
    ranking = sorted((r for r in rows if r["result"] != "ignored"), key=lambda r: (-r["seconds"], r["test"]))
    return {**shared, "counts": counts, "tests": rows, "top50": ranking[:50],
            "isolated": [name for name, _ in isolated_outputs]}

def parse_bench_checkpoints(output, days=(1, 3), threads=(1, 8), repeats=1):
    pattern = r"^checkpoint threads=(\d+) repeat=(\d+) day=(\d+) checksum=([0-9a-f]{16})$"
    rows, found = [], {}
    for line in output.splitlines():
        match = re.fullmatch(pattern, line)
        if not match:
            if line.startswith("checkpoint "):
                raise ValueError("Malformed bench checkpoint")
            continue
        thread, repeat, day = map(int, match.groups()[:3])
        key = thread, repeat, day
        if key in found:
            raise ValueError("Duplicate bench checkpoint")
        found[key] = match.group(4)
        rows.append({"threads": thread, "repeat": repeat, "day": day, "checksum": match.group(4)})
    expected = {(t, r, d) for t in threads for r in range(1, repeats + 1) for d in days}
    if set(found) != expected:
        raise ValueError("Missing or unexpected bench checkpoint coverage")
    for day in days:
        if len({found[t, r, day] for t in threads for r in range(1, repeats + 1)}) != 1:
            raise ValueError(f"Checkpoint day {day}: thread/repeat checksum mismatch")
    return rows
