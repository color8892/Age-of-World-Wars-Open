"""Run paired Release benchmarks. Keep raw observations even on a failed comparison."""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import time

from validation_process import measured
from perf_bench import target_dir

ROOT = Path(__file__).resolve().parents[1]
SAMPLE = re.compile(r"^sample threads=(\d+) repeat=(\d+) days=(\d+) elapsed_ms=([\d.]+) checksum=([0-9a-f]{16})$", re.M)
GOALS = {("historical", 4): 250, ("historical", 8): 220, ("chaos", 4): 650, ("chaos", 8): 550}
MAX_FORCE_SCALE = 20  # aoww_core::sim::stress::ForceScale::MAX


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def parse(stdout, stderr, threads, repeat, days):
    samples = {n: [] for n in threads}
    daily = {n: [] for n in threads}
    hashes = set()
    for t, r, d, ms, checksum in SAMPLE.findall(stdout):
        n = int(t)
        if n not in samples or int(r) != len(samples[n])+1 or int(d) != days or not 0 < float(ms) < math.inf:
            raise ValueError("unexpected bench sample")
        samples[n].append(float(ms)/days)
        hashes.add(checksum)
    for line in stderr.splitlines():
        if line.startswith("day\t"):
            _, worker, day, ms, *_ = line.split("\t")
            n = int(worker)
            if n not in daily or int(day) != len(daily[n]) % days + 1 or not 0 <= float(ms) < math.inf:
                raise ValueError("unexpected daily sample")
            daily[n].append(float(ms))
    if any(len(samples[n]) != repeat or len(daily[n]) != repeat*days for n in threads):
        raise ValueError("missing or duplicate samples")
    if len(hashes) != 1:
        raise ValueError("divergent final checksums")
    return hashes.pop(), samples, daily


def daily_phases(stderr: str, threads: list[int]) -> dict[int, dict[str, list[float]]]:
    """Read the phase columns after parse() has verified worker IDs and day order."""
    phases: dict[int, dict[str, list[float]]] = {n: {"hourly": [], "supply": []} for n in threads}
    for line in stderr.splitlines():
        if line.startswith("day\t"):
            columns = line.split("\t")
            if len(columns) < 9:
                return {}  # Older bench binaries may record only whole-day totals.
            hourly, supply = map(float, columns[4:6])
            if not (0 <= hourly < math.inf and 0 <= supply < math.inf):
                raise ValueError("unexpected phase duration")
            worker = phases[int(columns[1])]
            worker["hourly"].append(hourly)
            worker["supply"].append(supply)
    return phases


def force_arguments(scale: int) -> list[str]:
    if not 1 <= scale <= MAX_FORCE_SCALE:
        raise ValueError(f"--force-scale must be an integer in 1..{MAX_FORCE_SCALE}")
    if scale == 1:
        return []
    return [v for flag in ("--div-scale", "--air-scale", "--navy-scale") for v in (flag, str(scale))]


def starting_forces(stdout: str, scale: int) -> dict[str, int]:
    divisions = re.search(r"(\d+) starting divisions", stdout)
    forces = re.search(r"starting forces: (\d+) air wings \((\d+) aircraft\), (\d+) named ships, (\d+) fleets; "
                       r"force scale air x(\d+) navy x(\d+)", stdout)
    if not divisions or not forces or (int(forces[5]), int(forces[6])) != (scale, scale):
        raise ValueError("missing or incorrect stress workload in benchmark output")
    return dict(divisions=int(divisions[1]), wings=int(forces[1]), aircraft=int(forces[2]),
                ships=int(forces[3]), fleets=int(forces[4]))


def summarize(war, records, threads, threshold, force_scale=1):
    if force_scale != 1 and any(r["forces"] != records[0]["forces"] for r in records):
        raise ValueError(f"{war}: starting forces differ across stress runs")
    summaries = {}
    phases = {}
    for version in dict.fromkeys(r["version"] for r in records):
        current = [r for r in records if r["version"] == version]
        if len({r["checksum"] for r in current}) != 1:
            raise ValueError(f"{version}: divergent checksums across rounds")
        for n in threads:
            values = [x for r in current for x in r["samples"][n]]
            times = sorted(x for r in current for x in r["daily"][n])
            summaries[version, n] = (median(values), times[math.ceil(.95*len(times))-1], current[0]["checksum"], len(values))
            if all(r.get("phases") for r in current):
                for key in ("hourly", "supply"):
                    phases[version, n, key] = median(x for r in current for x in r["phases"][n][key])
    rows = []
    for n in threads:
        ms, p95, checksum, count = summaries["current", n]
        # Absolute budgets refer to the ordinary starting order of battle.
        # Stress runs keep the same checksum and paired slowdown gates.
        goal = GOALS.get((war, n)) if force_scale == 1 else None
        row = dict(war=war, threads=n, samples=count, median_ms=ms, p95_day_ms=p95, checksum=checksum,
                   goal_ms=goal, goal_met=ms < goal if goal else None, baseline_ms=None, baseline_checksum=None,
                   delta_pct=None, status="observed", force_scale=force_scale,
                   speedup_vs_one=summaries["current", 1][0]/ms if 1 in threads else None,
                   baseline_p95_day_ms=None, p95_delta_pct=None)
        if ("before", n) in summaries:
            old, old_p95, old_hash, _ = summaries["before", n]
            delta = 100*(ms/old-1)
            status = "changed-result" if old_hash != checksum else ("regression" if delta > threshold else "pass")
            row.update(baseline_ms=old, baseline_checksum=old_hash, delta_pct=delta, status=status,
                       baseline_p95_day_ms=old_p95, p95_delta_pct=100*(p95/old_p95-1) if old_p95 else None)
        row["p95_warning"] = row["p95_delta_pct"] is not None and row["p95_delta_pct"] > threshold
        if row["p95_warning"] and row["status"] == "pass":
            row["status"] = "regression"
        # The hourly column covers all 24 ticks of one day. The supply
        # column covers the separate daily stage, excluding in-tick refreshes.
        for key in ("hourly", "supply"):
            row[f"median_{key}_phase_ms"] = phases.get(("current", n, key))
            row[f"baseline_{key}_phase_ms"] = phases.get(("before", n, key))
        rows.append(row)
    return rows


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    target = target_dir()
    p.add_argument("--exe", type=Path, default=target/"release"/("aoww.exe" if os.name == "nt" else "aoww"))
    p.add_argument("--before", type=Path)
    p.add_argument("--data", type=Path, default=Path(os.environ.get("AOWW_DATA_DIR", ROOT/"game-data")))
    p.add_argument("--out", type=Path, default=target/"validation"/time.strftime("matrix-%Y%m%d-%H%M%S"))
    p.add_argument("--wars", default="historical,chaos")
    p.add_argument("--threads", default="1,8", help="simulation workers (default: 1,8)")
    p.add_argument("--days", type=int, default=5)
    p.add_argument("--rounds", type=int, default=1, help="fixed-order rounds (default: 1)")
    p.add_argument("--force-scale", type=int, default=1,
                   help=f"multiply starting divisions, air wings and fleets for paired stress runs (1..{MAX_FORCE_SCALE})")
    p.add_argument("--repeat", type=int, default=1)
    p.add_argument("--threshold", type=float, default=3, help="maximum comparable median or P95 slowdown in percent")
    args = p.parse_args(argv)
    try:
        force_args = force_arguments(args.force_scale)
    except ValueError as exc:
        p.error(str(exc))
    wars = args.wars.split(",")
    if len(set(wars)) != len(wars) or set(wars) - {"historical", "chaos", "none"}:
        p.error("provide distinct war modes")
    if not re.fullmatch(r"[1-9]\d*(,[1-9]\d*)*", args.threads):
        p.error("threads must be positive integers")
    threads = list(map(int, args.threads.split(",")))
    if max(threads) > 8:
        p.error("--threads supports 1 to 8 workers")
    if len(set(threads)) != len(threads) or min(args.days, args.rounds, args.repeat) <= 0 or not 0 <= args.threshold < math.inf:
        p.error("invalid counts, duplicate threads or invalid threshold")
    versions = {"current": args.exe.resolve()}
    if args.before:
        versions["before"] = args.before.resolve()
    if not args.data.is_dir() or not all(path.is_file() for path in versions.values()):
        p.error("missing data or executable")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    hashes = {key: digest(path) for key, path in versions.items()}
    env = dict(os.environ, AOWW_BENCH_DAILY="1")
    for flag in ("AOWW_AI_REPORT", "AOWW_RUNTIME_PROFILE", "AOWW_THREAD_CPU_PROFILE", "AOWW_NAVAL_STATS_PROFILE"):
        env.pop(flag, None)
    rows, runs = [], []
    for war in wars:
        records = []
        for i in range(args.rounds):
            for version in versions:
                name = f"{war}-{i+1}-{version}"
                print(name, threads, flush=True)
                cmd = [versions[version], "bench", "--game", args.data.resolve(), "--war", war,
                       "--days", str(args.days), "--threads", ",".join(map(str, threads)), "--repeat", str(args.repeat), *force_args]
                metrics = measured(cmd, ROOT, out, name, env=env)
                if metrics["exit_code"] or digest(versions[version]) != hashes[version]:
                    raise RuntimeError(f"bench failed or executable changed: {out/name}")
                stdout, stderr = [(out/f"{name}.{s}.log").read_text(encoding="utf8") for s in ("stdout", "stderr")]
                checksum, samples, daily = parse(stdout, stderr, threads, args.repeat, args.days)
                records.append(dict(version=version, war=war, round=i+1, checksum=checksum, samples=samples, daily=daily,
                                    process=metrics, phases=daily_phases(stderr, threads),
                                    forces=starting_forces(stdout, args.force_scale) if force_args else None))
        runs.extend(records)
        for row in summarize(war, records, threads, args.threshold, args.force_scale):
            print(row, flush=True)
            rows.append(row)
        (out/"matrix.json").write_text(json.dumps(dict(settings=vars(args), hashes=hashes, rows=rows, runs=runs),
                                                  default=str, indent=2), encoding="utf8")
        with (out/"matrix.csv").open("w", newline="", encoding="utf8") as file:
            writer = csv.DictWriter(file, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
    print(out)
    return int(any(row["status"] in {"regression", "changed-result"} for row in rows))
