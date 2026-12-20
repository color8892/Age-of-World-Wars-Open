#!/usr/bin/env python3
"""Fast performance experiments: build the headless `fast` binary and run `aoww bench`.

  python scripts/aoww.py perf [--scale 1|20] [--threads N] [--days N] [--top N]
                              [--scopes PREFIX[,PREFIX...]] [--expect CHECKSUM]
                              [--no-build] [--release] [--data DIR]

The build has no GUI (`--no-default-features --features real-data-tests`, profile
`fast`). After a small edit it takes about 40 s, against about 240 s for the GUI
`release` build used for final numbers, because the GUI executable dominates the link
and LTO time. Checksums are identical to `release`; throughput is about 4% lower
(measured 2026-12-09: 1x, 8 threads 1166 against 1120 ms/day), so use it for
relative A/B comparisons and confirm absolute numbers with `--release`.

`--scale 20` is the stress start (`--div-scale 20 --air-scale 20 --navy-scale 20`, 4
days); `--scale 1` is the chaos war for 5 days. The runtime profile is on, so the
slowest named scopes are listed (`--top`, or only those starting with `--scopes`).
`--expect` fails the run (exit 1) when the checksum differs. Needs the local game
data; `AOWW_CACHE_DIR` is passed through when set. Exit status: 0 pass, 1 checksum
mismatch, 2 build or run failure.
"""
from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAST_FLAGS = ["--profile", "fast", "--no-default-features", "--features", "app,real-data-tests"]
RELEASE_FLAGS = ["--release", "--no-default-features", "--features", "gui,real-data-tests"]
SAMPLE = re.compile(r"^\s+(\d+) \|\s+([\d.]+) \|.*?\| ([0-9a-f]{16}) (\S+)", re.M)
SCOPE = re.compile(r"^  (\S.*?)\s{2,}(\d+)x\s+([\d.]+)", re.M)


def parse_output(text: str) -> tuple[list[tuple[int, float, str]], list[tuple[str, int, float]]]:
    """(threads, ms/day, checksum) rows and (scope, calls, ms/day) rows, slowest first."""
    rows = [(int(t), float(ms), checksum) for t, ms, checksum, _ in SAMPLE.findall(text)]
    scopes = [(name, int(calls), float(ms)) for name, calls, ms in SCOPE.findall(text)]
    return rows, scopes


def select_scopes(scopes: list[tuple[str, int, float]], prefixes: list[str], top: int) -> list[tuple[str, int, float]]:
    if prefixes:
        return [s for s in scopes if any(s[0].startswith(p) for p in prefixes)]
    return scopes[:top]


def build(release: bool) -> Path:
    flags = RELEASE_FLAGS if release else FAST_FLAGS
    cmd = ["cargo", "build", "--locked", "--offline", "--jobs", "16", *flags]
    print("build:", " ".join(cmd), flush=True)
    if subprocess.run(cmd, cwd=ROOT).returncode:
        raise SystemExit(2)
    return target_dir() / ("release" if release else "fast") / "aoww.exe"


def target_dir() -> Path:
    done = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], cwd=ROOT, capture_output=True, text=True)
    if done.returncode == 0:
        import json

        return Path(json.loads(done.stdout)["target_directory"])
    return ROOT / "target"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="aoww.py perf", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--scale", choices=("1", "20"), default="1")
    parser.add_argument("--threads", type=int, choices=range(1, 9), default=8)
    parser.add_argument("--days", type=int)
    parser.add_argument("--top", type=int, default=15)
    parser.add_argument("--scopes", default="")
    parser.add_argument("--expect")
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--data", default=str(ROOT / "game-data"))
    args = parser.parse_args(argv)

    exe = (target_dir() / ("release" if args.release else "fast") / "aoww.exe") if args.no_build else build(args.release)
    if not exe.exists():
        print(f"missing executable: {exe}", file=sys.stderr)
        return 2
    days = args.days or (5 if args.scale == "1" else 4)
    extra = [] if args.scale == "1" else ["--div-scale", "20", "--air-scale", "20", "--navy-scale", "20"]
    cmd = [str(exe), "bench", "--war", "chaos", "--threads", str(args.threads), "--days", str(days), *extra]
    env = {**os.environ, "AOWW_DATA_DIR": args.data, "AOWW_RUNTIME_PROFILE": "1"}
    done = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if done.returncode:
        print(done.stdout[-2000:] + done.stderr[-2000:], file=sys.stderr)
        return 2
    rows, scopes = parse_output(done.stdout)
    if not rows:
        print("no bench result found in the output", file=sys.stderr)
        return 2
    kind = "release" if args.release else "fast headless"
    for threads, ms, checksum in rows:
        print(f"{kind} x{args.scale} threads={threads}: {ms:.2f} ms/day checksum {checksum}")
    for name, calls, ms in select_scopes(scopes, [p for p in args.scopes.split(",") if p], args.top):
        print(f"  {name:<52}{calls:>7}x {ms:>10.2f}")
    if args.expect and any(checksum != args.expect for _, _, checksum in rows):
        print(f"checksum mismatch: expected {args.expect}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
