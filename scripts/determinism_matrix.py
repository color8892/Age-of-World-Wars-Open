#!/usr/bin/env python3
"""Determinism matrix: run `aoww bench` and compare its checksums with a recorded baseline.

  python scripts/aoww.py determinism [--exe PATH] [--data DIR] [--threads 1,8] [--land-stress] [--force-parallel] [--short | --record]

Needs the local original game data and an executable built with the `original-data`
feature (CI has no data, so this runs on a developer machine):

  cargo build --locked --offline --profile iterate --features original-data

Use `--short` for development checks of cases up to 12 days. It cannot write the baseline.
Each selected case runs at every thread count. Every checkpoint must equal the baseline in
scripts/determinism_baseline.json, so a change in simulation results or a difference
between 1 and N threads is reported. `--record` rewrites the baseline from this run
(only after the change in results is intended). `--force-parallel` opens every parallel size
gate (AOWW_FORCE_PARALLEL=1 in each run), so phases below their gates take the parallel path;
the checksums must still equal the baseline, and it cannot record one. Exit status: 0 pass, 1 mismatch or a
failed run (a panic counts), 2 setup error.
"""
from __future__ import annotations

import argparse
import perf_bench
from concurrent.futures import Future, ThreadPoolExecutor
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Iterable
from pathlib import Path
from typing import cast

from validation_process import process_cpu_seconds

ROOT = Path(__file__).resolve().parents[1]
BASELINE = Path(__file__).with_name("determinism_baseline.json")
CASES = (
    {"name": "hist3", "war": "historical", "days": 3, "checkpoints": [1, 3]},
    {"name": "chaos12", "war": "chaos", "days": 12, "checkpoints": [3, 12]},
    # 150 days: AI countries first afford a doctrine on day 78 and a sub-doctrine before day
    # 150, so the daily AI doctrine choice is covered; day 60 is the former dyn60 checkpoint.
    {"name": "hist150", "war": "historical", "days": 150, "checkpoints": [60, 150]},
)
LAND_STRESS = {"name": "chaos12_land20", "war": "chaos", "days": 12, "div_scale": 20, "checkpoints": [1, 3, 6, 12]}
CHECKPOINT = re.compile(r"^checkpoint threads=(\d+) repeat=\d+ day=(\d+) checksum=([0-9a-f]+)$", re.M)


def parse_checkpoints(output: str) -> dict[tuple[int, int], str]:
    """(threads, day) -> checksum from `aoww bench` output."""
    return {(int(t), int(d)): c for t, d, c in CHECKPOINT.findall(output)}


def compare(case: dict, found: dict[tuple[int, int], str], expected: dict[str, str], threads: list[int]) -> list[str]:
    """Human-readable problems; empty when every thread count reproduces the baseline."""
    problems = []
    for t in threads:
        for day in case["checkpoints"]:
            got = found.get((t, day))
            want = expected.get(str(day))
            if got is None:
                problems.append(f"{case['name']} threads={t} day={day}: no checkpoint printed")
            elif want is None:
                problems.append(f"{case['name']} day={day}: no baseline recorded")
            elif got != want:
                problems.append(f"{case['name']} threads={t} day={day}: {got} != baseline {want}")
    return problems


def read_usage(proc: subprocess.Popen[str], worker: int) -> str:
    """Observe one bench window, after data loading and before final formatting.

    The header precedes pool creation, cloning and the simulation. The first
    checkpoint prints after the timed sample has joined. This estimate includes
    setup and measures *all* process threads, not Rayon utilisation alone.
    """
    assert proc.stdout is not None
    lines = []
    start = None
    usage = ""
    for line in proc.stdout:
        lines.append(line)
        if line.startswith("threads |") and start is None:
            start = (time.perf_counter(), process_cpu_seconds(proc))
        elif line.startswith(f"checkpoint threads={worker} ") and start is not None and not usage:
            wall = time.perf_counter() - start[0]
            end = process_cpu_seconds(proc)
            if end is not None and start[1] is not None and end >= start[1] and wall > 0:
                cpu = end - start[1]
                usage = (f"process_window threads={worker} wall_s={wall:.6f} "
                         f"cpu_s={cpu:.6f} average_cores={cpu/wall:.3f}\n")
    return "".join(lines) + usage


def run_case(exe: Path, data: Path, case: dict, threads: tuple[int, ...]) -> tuple[int, str]:
    command = [
        str(exe), "bench", "--war", case["war"], "--days", str(case["days"]),
        "--checkpoints", ",".join(map(str, case["checkpoints"])), "--threads", ",".join(map(str, threads)),
    ]
    if "div_scale" in case:
        command.extend(["--div-scale", str(case["div_scale"])])
    env = {**os.environ, "AOWW_DATA_DIR": str(data)}
    if len(threads) == 1 and os.name == "nt" and env.get("AOWW_BENCH_CPU") == "1":
        # Keep stderr separate and drain it to disk while observing stdout.
        # Long traces must never fill a pipe or break a checkpoint line.
        with tempfile.TemporaryFile() as log:
            with subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                  stderr=log, text=True, encoding="utf-8", errors="replace") as proc:
                stdout = read_usage(proc, threads[0])
            log.seek(0)
            return proc.returncode, stdout + log.read().decode("utf-8", errors="replace")
    done = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return done.returncode, done.stdout + done.stderr


def run_matrix(exe: Path, data: Path, cases: tuple[dict, ...], threads: list[int],
               *, isolated: bool = False, log_dir: Path | None = None) -> dict[tuple[str, int], tuple[int, str]]:
    """Preserve declared case and worker order for isolated measurements."""
    def launch(case: dict, group: tuple[int, ...]) -> tuple[int, str]:
        result = run_case(exe, data, case, group)
        if log_dir is not None:
            suffix = "-".join(map(str, group))
            path = log_dir / f"{case['name']}-threads-{suffix}.log"
            with path.open("x", encoding="utf-8", newline="\n") as log:
                log.write(result[1])
        return result

    if isolated:
        # Let one replay own the CPU. Keep the two long outputs available for
        # diagnostics, including failed runs, without any second simulation.
        return {(case["name"], t): launch(case, (t,)) for case in cases for t in threads}

    budget = max(1, os.cpu_count() or 4)
    used = 0
    cond = threading.Condition()

    def bounded_run(case: dict, group: tuple[int, ...]) -> tuple[int, str]:
        nonlocal used
        # bench runs its thread counts sequentially after one data load.
        need = min(max(group), budget)
        with cond:
            while used > 0 and used + need > budget:
                cond.wait()
            used += need
        try:
            return launch(case, group)
        finally:
            with cond:
                used -= need
                cond.notify_all()

    # Start the long independent runs first. Short cases share the expensive
    # data mount across worker counts while retaining all checkpoints.
    jobs: list[tuple[dict, tuple[int, ...]]] = []
    for case in sorted(cases, key=lambda c: c["days"], reverse=True):
        if case["days"] > 12:
            jobs.extend((case, (t,)) for t in threads)
        else:
            jobs.append((case, tuple(threads)))
    results: dict[tuple[str, int], tuple[int, str]] = {}
    with ThreadPoolExecutor(max_workers=max(1, len(jobs))) as pool:
        futures: list[tuple[str, tuple[int, ...], Future[tuple[int, str]]]] = [
            (cast(str, case["name"]), group, pool.submit(bounded_run, case, group)) for case, group in jobs
        ]
        for name, group, future in futures:
            result = future.result()
            for t in group:
                results[(name, t)] = result
    return results


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--exe", type=Path)
    ap.add_argument("--data", type=Path, default=Path(os.environ.get("AOWW_DATA_DIR", ROOT / "game-data")))
    ap.add_argument("--threads", default="1,8", help="comma-separated thread counts")
    ap.add_argument("--isolated", action="store_true", help="run one fresh process at a time, in case and thread order")
    ap.add_argument("--log-dir", type=Path, help="save output from each process in a new directory")
    ap.add_argument("--land-stress", action="store_true", help="include 12-day Chaos with 20x starting divisions")
    ap.add_argument("--force-parallel", action="store_true",
                    help="open every parallel size gate; the results must still equal the baseline")
    scope = ap.add_mutually_exclusive_group()
    scope.add_argument("--short", action="store_true", help="compare only the 3- and 12-day cases, without updating the baseline")
    scope.add_argument("--record", action="store_true", help="rewrite the baseline from this run")
    args = ap.parse_args(argv)
    if args.force_parallel and args.record:
        ap.error("--force-parallel cannot be combined with --record")
    if args.exe is None:
        args.exe = perf_bench.target_dir() / "iterate" / "aoww.exe"
    if not args.exe.is_file():
        print(f"missing executable {args.exe}; build with --features original-data", file=sys.stderr)
        return 2
    if not (args.data / "map" / "definition.csv").is_file():
        print(f"no game data at {args.data}", file=sys.stderr)
        return 2
    parts = args.threads.split(",")
    if any(t.strip() not in set("12345678") for t in parts):
        ap.error("--threads requires counts from 1 to 8")
    threads = [int(t) for t in parts]
    if len(set(threads)) != len(threads):
        ap.error("duplicate worker count")
    cases: tuple[dict, ...] = (*CASES[:-1], LAND_STRESS, CASES[-1]) if args.land_stress else CASES
    if args.short:
        cases = tuple(case for case in cases if cast(int, case["days"]) <= 12)
        print("Short replay only. The 150-day case is excluded.")
    # Each run inherits this environment. A normal replay must not inherit forced gates from the shell.
    if args.force_parallel:
        os.environ["AOWW_FORCE_PARALLEL"] = "1"
        print("Forced parallel paths: every size gate is open.")
    else:
        os.environ.pop("AOWW_FORCE_PARALLEL", None)
    try:
        baseline = {} if args.record and not BASELINE.exists() else json.loads(BASELINE.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        print(f"cannot read determinism baseline {BASELINE}: {error}", file=sys.stderr)
        return 2
    # A normal replay does not observe or replace the optional stress case.
    recorded: dict[str, dict[str, str]] = dict(baseline) if args.record else {}
    problems: list[str] = []
    try:
        if args.log_dir is not None:
            args.log_dir.mkdir(parents=True, exist_ok=False)
        results = run_matrix(args.exe.resolve(), args.data.resolve(), cases, threads,
                             isolated=args.isolated, log_dir=args.log_dir)
    except OSError as exc:
        print(f"determinism: {exc}", file=sys.stderr)
        return 2
    for case in cases:
        before = len(problems)
        found: dict[tuple[int, int], str] = {}
        for t in threads:
            code, output = results[(cast(str, case["name"]), t)]
            if code != 0:
                tail = "\n".join(output.strip().splitlines()[-3:])
                problems.append(f"{case['name']} threads={t}: exited {code}\n{tail}")
            for worker, day, checksum in CHECKPOINT.findall(output):
                if int(worker) != t:
                    continue
                key = t, int(day)
                if key in found:
                    problems.append(f"{case['name']} threads={t} day={day}: duplicate checkpoint")
                found[key] = checksum
        if args.record:
            first = {str(d): found[(threads[0], d)] for d in cast("Iterable[int]", case["checkpoints"]) if (threads[0], d) in found}
            recorded[cast(str, case["name"])] = first
            expected = first
        else:
            expected = baseline.get(case["name"], {})
        problems += compare(case, found, expected, threads)
        print(f"{case['name']}: {'ok' if len(problems) == before else 'FAIL'}")
    if args.record and not problems:
        BASELINE.write_text(json.dumps(recorded, indent=2) + "\n", encoding="utf-8")
        print(f"baseline written to {BASELINE}")
    for p in problems:
        print(p, file=sys.stderr)
    print("determinism (short):" if args.short else "determinism:", "PASS" if not problems else "FAIL")
    return 0 if not problems else 1


if __name__ == "__main__":
    sys.exit(main())
