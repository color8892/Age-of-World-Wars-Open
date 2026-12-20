"""Enclaves of 1936 that are smaller than a province: pixels inside an own polygon become a province of their own.

Reads data/enclaves_1936.json (own polygons, facts only). Called from build_standalone_pack.py before the pieces are split.
"""
from __future__ import annotations

import json
from collections import Counter
from pathlib import Path
from typing import Callable

DATA = Path(__file__).resolve().parent / "data" / "enclaves_1936.json"


def load_enclaves() -> list[dict]:
    return json.loads(DATA.read_text(encoding="utf-8"))["enclaves"]


def inside(poly: list[tuple[float, float]], x: float, y: float) -> bool:
    """Even-odd test of the point (x, y) against a polygon given in pixel coordinates."""
    hit = False
    j = len(poly) - 1
    for i, (xi, yi) in enumerate(poly):
        xj, yj = poly[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            hit = not hit
        j = i
    return hit


def carve_enclaves(prov: list[int], width: int, height: int, enclaves: list[dict], shader_xy: Callable,
                   land: dict[int, str], report: list[str]) -> list[dict]:
    """Relabel land pixels inside each polygon with a new province id; `land` maps the land provinces to their present-day
    country code and only those of the enclave's `from_a3` are taken.
    Returns one record per enclave: name, zh, tag, idx (new id), parent (the province holding most of it), px, cx, cy."""
    first_new = max(prov) + 1
    records: list[dict] = []
    for k, e in enumerate(enclaves):
        poly = [shader_xy(lon, lat) for lon, lat in e["polygon"]]
        x0, x1 = int(min(p[0] for p in poly)), int(max(p[0] for p in poly)) + 1
        y0, y1 = int(min(p[1] for p in poly)), int(max(p[1] for p in poly)) + 1
        cells = [(x, y) for y in range(max(0, y0), min(height, y1 + 1)) for x in range(max(0, x0), min(width, x1 + 1))
                 if land.get(prov[y * width + x]) in e["from_a3"] and inside(poly, x + 0.5, y + 0.5)]
        if not cells:
            raise SystemExit(f"enclave {e['name']}: no land pixel inside the polygon")
        parents = Counter(prov[y * width + x] for x, y in cells)
        new = first_new + k
        for x, y in cells:
            prov[y * width + x] = new
        records.append({"name": e["name"], "zh": e["zh"], "tag": e["tag"], "idx": new, "parent": parents.most_common(1)[0][0],
                        "px": len(cells), "cx": sum(x + 0.5 for x, _ in cells) / len(cells), "cy": sum(y + 0.5 for _, y in cells) / len(cells),
                        "lon": sum(p[0] for p in e["polygon"]) / len(e["polygon"]), "lat": sum(p[1] for p in e["polygon"]) / len(e["polygon"]),
                        "taken": dict(parents)})
        report.append(f"enclave {e['name']} ({e['tag']}): {len(cells)} px from province(s) {dict(parents)}")
    return records
