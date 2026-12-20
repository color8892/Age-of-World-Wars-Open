"""Set the infrastructure level of every state of the generated pack from its railways (runs after the railways).

Usage:
    python -I -B scripts/map_gen/build_economy_1936.py --pack target/map-own/pack

Our own rule: a province on a railway of level 1, 2 or 3 or more counts 1/3, 2/3 or 1 of a province of cover; a
state's cover is the sum over its provinces divided by their number; the level is 1 + round(6 * cover), at most 5.
A state without a railway is level 1 and a state whose provinces all have a main line is level 5.
Writes `infrastructure-report.txt` next to the pack's other reports (`$AOWW_MAP_OUT`).
"""
from __future__ import annotations

import argparse
import os
import re
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-own/out"))
COVER_SCALE = 6.0
MAX_LEVEL = 5

PROVINCES_RE = re.compile(r"provinces=\{([^}]*)\}")
INFRA_RE = re.compile(r"(buildings = \{ infrastructure = )\d+")


def railway_levels(path: Path) -> dict[int, int]:
    """Province -> highest railway level through it. A line is `level count province...`."""
    levels: dict[int, int] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        fields = line.split()
        if len(fields) < 3:
            continue
        level = int(fields[0])
        for p in map(int, fields[2:]):
            if level > levels.get(p, 0):
                levels[p] = level
    return levels


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--pack", type=Path, required=True)
    args = parser.parse_args()
    rails = railway_levels(args.pack / "map/railways.txt")
    histogram: Counter[int] = Counter()
    for path in sorted((args.pack / "history/states").glob("*.txt")):
        text = path.read_text(encoding="utf-8")
        match = PROVINCES_RE.search(text)
        if match is None or INFRA_RE.search(text) is None:
            raise SystemExit(f"{path.name}: no provinces or infrastructure entry")
        provinces = [int(p) for p in match.group(1).split()]
        cover = sum(min(rails.get(p, 0), 3) / 3 for p in provinces) / len(provinces)
        level = max(1, min(MAX_LEVEL, 1 + round(COVER_SCALE * cover)))
        histogram[level] += 1
        path.write_bytes(INFRA_RE.sub(lambda m: f"{m.group(1)}{level}", text, count=1).encode("utf-8"))
    report = "infrastructure by state: " + ", ".join(f"level {k}: {histogram[k]}" for k in sorted(histogram)) + "\n"
    (OUT / "infrastructure-report.txt").write_text(report, encoding="utf-8")
    print(report, end="")


if __name__ == "__main__":
    main()
