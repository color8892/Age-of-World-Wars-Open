#!/usr/bin/env python3
"""Ratchet for panic-prone and lossy-cast Clippy lints in non-test code.

The lints are measured with -W (never -D), so existing code keeps building. The
per-crate counts live in scripts/clippy_safety_baseline.json; a run fails when any
crate/lint count rises above the baseline, and --update rewrites the baseline
(use it after removing occurrences, so the ratchet only tightens).
"""
import argparse
import json
import subprocess
import sys
from collections import Counter
from pathlib import Path

LINTS = ["unwrap_used", "expect_used", "panic", "indexing_slicing",
         "cast_possible_truncation", "cast_sign_loss", "cast_possible_wrap"]
BASELINE = Path(__file__).with_name("clippy_safety_baseline.json")


def count_messages(lines):
    counts = Counter()
    for line in lines:
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") != "compiler-message":
            continue
        code = (message["message"].get("code") or {}).get("code") or ""
        if code.startswith("clippy::") and code[8:] in LINTS:
            counts[f"{message['target']['name']}:{code[8:]}"] += 1
    return dict(sorted(counts.items()))


def regressions(current, baseline):
    return {k: (baseline.get(k, 0), v) for k, v in current.items() if v > baseline.get(k, 0)}


def measure(root):
    command = ["cargo", "clippy", "--locked", "--offline", "--workspace", "--profile", "iterate",
               "--no-default-features", "--features", "gui,accessibility", "--message-format=json", "--"]
    for lint in LINTS:
        command += ["-W", f"clippy::{lint}"]
    result = subprocess.run(command, cwd=root, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        raise SystemExit(result.returncode)
    return count_messages(result.stdout.splitlines())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--update", action="store_true", help="rewrite the baseline from this run")
    args = parser.parse_args()
    current = measure(Path(__file__).resolve().parents[1])
    if args.update:
        BASELINE.write_text(json.dumps(current, indent=2) + "\n", encoding="utf-8")
        print(f"baseline updated: {sum(current.values())} occurrences")
        return 0
    baseline = json.loads(BASELINE.read_text(encoding="utf-8"))
    worse = regressions(current, baseline)
    for key, (old, new) in sorted(worse.items()):
        print(f"REGRESSION {key}: {old} -> {new}")
    print(f"total {sum(current.values())} (baseline {sum(baseline.values())})")
    return 1 if worse else 0


if __name__ == "__main__":
    raise SystemExit(main())
