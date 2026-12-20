"""Regional report of province density: provinces and their size in km2 by region (read-only, writes one text file).

Reads global-stage2.json and global-stage1.json from the map output directory (AOWW_MAP_OUT) and writes
`province-density-report.txt` there. The area of a province is its pixel count times the km2 of a pixel at its centre
(x step 360/5632 degrees, y step from the inverse projection), so the figures are estimates good to a few percent.
"""
from __future__ import annotations

import json
import math
import os
import statistics
import sys
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch_ohm_1936 import inv_projection

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))
KM_PER_DEG = 111.32
WIDTH_DEG_PER_PX = 360.0 / 5632

# name, lon_min, lon_max, lat_min, lat_max, optional a3 filter
REGIONS: tuple[tuple[str, float, float, float, float, str | None], ...] = (
    ("Siberia north of 62N", 60.0, 180.0, 62.0, 80.0, "RUS"),
    ("Canada north of 60N", -141.0, -52.0, 60.0, 84.0, "CAN"),
    ("Greenland", -75.0, -10.0, 59.0, 84.0, "GRL"),
    ("Iceland", -25.0, -13.0, 63.0, 67.0, "ISL"),
    ("Maldives", 72.0, 74.5, -1.0, 8.0, "MDV"),
    ("Core Europe (45-55N, 5W-25E)", -5.0, 25.0, 45.0, 55.0, None),
    ("US East (30-45N, 95-70W)", -95.0, -70.0, 30.0, 45.0, "USA"),
    ("Japan", 129.0, 146.0, 30.0, 46.0, "JPN"),
    ("Korea", 124.0, 131.0, 33.0, 43.0, None),
    ("Eastern China (22-40N, 105-122E)", 105.0, 122.0, 22.0, 40.0, "CHN"),
    ("India (8-30N, 68-90E)", 68.0, 90.0, 8.0, 30.0, "IND"),
    ("Sahara (15-30N, 15W-30E)", -15.0, 30.0, 15.0, 30.0, None),
    ("Amazon basin (10S-5N, 75-50W)", -75.0, -50.0, -10.0, 5.0, "BRA"),
    ("Australia interior (35-15S, 120-145E)", 120.0, 145.0, -35.0, -15.0, "AUS"),
)


def main() -> None:
    s2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    proj = json.loads((OUT / "global-stage1.json").read_text(encoding="utf-8"))["projection"]
    land = [p for p in s2["provinces"] if p["kind"] == "land"]

    def km2(p: dict[str, Any]) -> tuple[float, float, float]:
        am = False  # the own projection has no americas shift
        lon, lat = inv_projection(proj, p["cx"], p["cy"], americas=am)
        _, lat2 = inv_projection(proj, p["cx"], p["cy"] + 1.0, americas=am)
        dy_km = abs(lat - lat2) * KM_PER_DEG
        dx_km = WIDTH_DEG_PER_PX * KM_PER_DEG * math.cos(math.radians(lat))
        return lon, lat, p["px"] * dx_km * dy_km

    rows = [(p, *km2(p)) for p in land]
    lines = [
        "Province density by region (estimates from pixel counts)",
        f"land provinces: {len(land)}, land area {sum(r[3] for r in rows):,.0f} km2",
        "",
        f"{'region':<40s}{'provinces':>10s}{'area km2':>14s}{'median km2':>12s}{'p10':>9s}{'p90':>9s}",
    ]
    for name, lo0, lo1, la0, la1, a3 in REGIONS:
        sel = [r for r in rows if lo0 <= r[1] <= lo1 and la0 <= r[2] <= la1 and (a3 is None or r[0]["a3"] == a3)]
        if not sel:
            lines.append(f"{name:<40s}{0:>10d}")
            continue
        areas = sorted(r[3] for r in sel)
        q = statistics.quantiles(areas, n=10) if len(areas) >= 10 else [areas[0]] * 9 + [areas[-1]]
        lines.append(f"{name:<40s}{len(sel):>10d}{sum(areas):>14,.0f}{statistics.median(areas):>12,.0f}{q[0]:>9,.0f}{q[8]:>9,.0f}")
    (OUT / "province-density-report.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    cast(Any, sys.stdout).reconfigure(encoding="utf-8")
    main()
