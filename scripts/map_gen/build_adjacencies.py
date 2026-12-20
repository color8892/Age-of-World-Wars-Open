"""Adjacency rows and passage rules for the standalone pack (runs after the pack and its railways exist).

Reads the pack's own map (`provinces.bmp`, `definition.csv`, `railways.txt`), the ETOPO 2022 surface model
(CC0) and `data/straits_1936.json`; never `game-data/`. Writes `<pack>/map/adjacencies.csv` and
`<pack>/map/adjacency_rules.txt`, and a report beside the other pipeline outputs.

Engine rules of our own (documented in docs/map-replacement.md):
- Sea crossing: two land provinces on different landmasses whose coasts are at most CROSS_KM apart get a `sea`
  row (a land link across the water); at most two rows per pair of landmasses, at least CROSS_SPREAD_PX apart.
- Canals: a row between the two sea provinces at the ends, with the canal's named rule; the provinces the
  canal runs through are the rule's `required_provinces`.
- Strait rules: the channels carved by topology_1936.py carry a named rule on the edge between their sea
  provinces. A rule is closed to a country at war with the controller of its provinces, open otherwise.
- Impassable border: two land provinces whose shared border is mostly (10th percentile of ETOPO samples) at
  least PASS_MIN_M high and at least CLIMB_MIN_M above the lower province's median elevation, unless a 1936
  railway crosses it or a named pass lies on it.
"""
from __future__ import annotations

import argparse
import json
import math
import os
import sys
from array import array
from collections import defaultdict
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from global_stage1 import inv_shader_y, shader_xy  # noqa: E402

OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-own/out"))
ETOPO = ROOT / "target/map-data/etopo2022/ETOPO_2022_v1_60s_N90W180_surface.tif"
STRAITS = Path(__file__).resolve().parent / "data/straits_1936.json"

CROSS_KM = 25.0
CROSS_SPREAD_PX = 12
CROSS_CELL_PX = 10
PASS_MIN_M = 3000.0
CLIMB_MIN_M = 1500.0
PASS_RADIUS_PX = 6
WIDTH = 5632
HEIGHT = 2048

RULE_BODY = """adjacency_rule =
{{
\tname = "{name}"

\tcontested =
\t{{
\t\tarmy = no
\t\tnavy = no
\t\tsubmarine = no
\t\ttrade = no
\t}}
\tenemy =
\t{{
\t\tarmy = no
\t\tnavy = no
\t\tsubmarine = no
\t\ttrade = no
\t}}
\tfriend =
\t{{
\t\tarmy = yes
\t\tnavy = yes
\t\tsubmarine = yes
\t\ttrade = yes
\t}}
\tneutral =
\t{{
\t\tarmy = yes
\t\tnavy = yes
\t\tsubmarine = yes
\t\ttrade = yes
\t}}

\trequired_provinces = {{ {provinces} }}
}}
"""


def decode(map_dir: Path) -> tuple[array, dict[int, str]]:
    kind: dict[int, str] = {}
    rgb2id: dict[int, int] = {}
    for line in (map_dir / "definition.csv").read_text(encoding="utf-8").splitlines()[1:]:
        f = line.split(";")
        pid = int(f[0])
        if pid:
            kind[pid] = f[4]
            rgb2id[(int(f[1]) << 16) | (int(f[2]) << 8) | int(f[3])] = pid
    raw = Image.open(map_dir / "provinces.bmp").convert("RGB").tobytes()
    ids = array("H", bytes(2 * WIDTH * HEIGHT))
    for i in range(WIDTH * HEIGHT):
        ids[i] = rgb2id[(raw[3 * i] << 16) | (raw[3 * i + 1] << 8) | raw[3 * i + 2]]
    return ids, kind


def km_per_px(y: float) -> tuple[float, float]:
    """Kilometres per pixel along x and along y at row y."""
    lat = inv_shader_y(y)
    d = 0.5
    dlat = abs(inv_shader_y(y + d) - inv_shader_y(y - d))
    return 111.32 * math.cos(math.radians(lat)) / 15.64, 111.2 * dlat


def nearest(ids: array, kind: dict[int, str], want: str, x: int, y: int, radius: int) -> int | None:
    best = None
    for dy in range(-radius, radius + 1):
        yy = y + dy
        if not 0 <= yy < HEIGHT:
            continue
        for dx in range(-radius, radius + 1):
            p = ids[yy * WIDTH + (x + dx) % WIDTH]
            if kind[p] == want:
                d = dx * dx + dy * dy
                if best is None or (d, p) < best:
                    best = (d, p)
    return None if best is None else best[1]


def province_adjacency(ids: array) -> dict[int, set[int]]:
    adj: dict[int, set[int]] = defaultdict(set)
    for y in range(HEIGHT):
        row = ids[y * WIDTH:(y + 1) * WIDTH]
        shifted = row[1:] + row[:1]
        pairs = {(a, b) for a, b in zip(row, shifted) if a != b}
        if y + 1 < HEIGHT:
            pairs |= {(a, b) for a, b in zip(row, ids[(y + 1) * WIDTH:(y + 2) * WIDTH]) if a != b}
        for a, b in pairs:
            adj[a].add(b)
            adj[b].add(a)
    return adj


def landmasses(adj: dict[int, set[int]], kind: dict[int, str]) -> dict[int, int]:
    comp: dict[int, int] = {}
    n = 0
    for p in sorted(kind):
        if kind[p] == "sea" or p in comp:
            continue
        n += 1
        comp[p] = n
        stack = [p]
        while stack:
            q = stack.pop()
            for r in adj[q]:
                if kind[r] != "sea" and r not in comp:
                    comp[r] = n
                    stack.append(r)
    return comp


def sea_crossings(ids: array, kind: dict[int, str], comp: dict[int, int], report: list[str]) -> list[tuple[int, int, int, float]]:
    """Rows (a, b, through, gap_km) for land provinces on different landmasses at most CROSS_KM apart."""
    coast: dict[tuple[int, int], list[tuple[int, int, int]]] = defaultdict(list)
    for y in range(HEIGHT):
        base = y * WIDTH
        for x in range(WIDTH):
            p = ids[base + x]
            if kind[p] != "land":
                continue
            near = (ids[base + (x + 1) % WIDTH], ids[base + (x - 1) % WIDTH],
                    ids[base + x + WIDTH] if y + 1 < HEIGHT else p, ids[base + x - WIDTH] if y else p)
            if any(kind[q] == "sea" for q in near):
                coast[(x // CROSS_CELL_PX, y // CROSS_CELL_PX)].append((x, y, p))
    masses = {cell: {comp[p] for _, _, p in pix} for cell, pix in coast.items()}
    best: dict[tuple[int, int], tuple[float, int, int, int, int, int, int]] = {}  # (gap, x, y, x2, y2, p, q)
    found: dict[tuple[int, int], list[tuple[float, int, int, int, int, int, int]]] = defaultdict(list)
    ncell = WIDTH // CROSS_CELL_PX + 1
    for (cx, cy), pix in coast.items():
        for dcx in (-1, 0, 1):
            for dcy in (-1, 0, 1):
                key = ((cx + dcx) % ncell, cy + dcy)
                other = coast.get(key)
                if other is None or (len(masses[key]) == 1 and masses[key] == masses[(cx, cy)]):
                    continue
                for x, y, p in pix:
                    lp = comp[p]
                    for x2, y2, q in other:
                        lq = comp[q]
                        if lq <= lp:
                            continue
                        dx = min(abs(x - x2), WIDTH - abs(x - x2))
                        dy = abs(y - y2)
                        if dx > CROSS_CELL_PX or dy > CROSS_CELL_PX:
                            continue
                        kx, ky = km_per_px((y + y2) / 2)
                        gap = math.hypot(dx * kx, dy * ky)  # between pixel centres; the fill rule already widens land by about a pixel
                        if gap <= CROSS_KM:
                            pair = (p, q) if p < q else (q, p)
                            cur = best.get(pair)
                            if cur is None or gap < cur[0]:
                                best[pair] = (gap, x, y, x2, y2, p, q)
    for _, rec in sorted(best.items()):
        found[(comp[rec[5]], comp[rec[6]])].append(rec)
    rows: list[tuple[int, int, int, float]] = []
    for _, recs in sorted(found.items()):
        recs.sort()
        chosen: list[tuple[float, int, int, int, int, int, int]] = []
        for rec in recs:
            if len(chosen) == 2:
                break
            if any(rec[5] == c[5] or rec[6] == c[6] or
                   math.hypot(rec[1] - c[1], rec[2] - c[2]) < CROSS_SPREAD_PX for c in chosen):
                continue
            chosen.append(rec)
        for gap, x, y, x2, y2, p, q in chosen:
            mx, my = (x + x2) // 2, (y + y2) // 2
            via = nearest(ids, kind, "sea", mx, my, 4) or p
            rows.append((p, q, via, gap))
    report.append(f"sea crossings: {len(rows)} rows between {len(found)} pairs of landmasses (gap <= {CROSS_KM:g} km)")
    return rows


def sample_line(a: tuple[float, float], b: tuple[float, float]):
    n = int(max(abs(b[0] - a[0]), abs(b[1] - a[1]))) + 1
    for k in range(n + 1):
        t = k / n
        yield round(a[0] + (b[0] - a[0]) * t), round(a[1] + (b[1] - a[1]) * t)


def corridor(ids: array, kind: dict[int, str], a: tuple[float, float], b: tuple[float, float]) -> list[int]:
    seen: list[int] = []
    for x, y in sample_line(a, b):
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                yy = y + dy
                if 0 <= yy < HEIGHT:
                    p = ids[yy * WIDTH + (x + dx) % WIDTH]
                    if kind[p] == "land" and p not in seen:
                        seen.append(p)
    return seen


def passages(ids: array, kind: dict[int, str], adj: dict[int, set[int]], data: dict, report: list[str]):
    """Canal rows and strait rules: returns (rows, rules) where rules maps a rule name to its required provinces."""
    rows: list[tuple[int, int, int, str, str]] = []
    rules: dict[str, list[int]] = {}
    for item in data["canals"] + data["carve"]:
        ends = []
        for key in ("a", "b"):
            px, py = shader_xy(*item[key])
            s = nearest(ids, kind, "sea", int(px), int(py), 12)
            if s is None:
                raise SystemExit(f"{item['name']}: no sea province near {item[key]}")
            ends.append((s, (px, py)))
        (sa, pa), (sb, pb) = ends
        required = corridor(ids, kind, pa, pb)
        for p in required:
            if p not in rules.setdefault(item["rule"], []):
                rules[item["rule"]].append(p)
        if sa == sb:
            report.append(f"{item['name']}: both ends are in sea province {sa}; no row")
            continue
        is_canal = "opened" in item
        if not is_canal and sb not in adj[sa]:
            raise SystemExit(f"{item['name']}: sea provinces {sa} and {sb} do not touch after the carve")
        if is_canal and sb in adj[sa]:
            report.append(f"{item['name']}: sea provinces {sa} and {sb} already touch; no row")
            continue
        mid = (round((pa[0] + pb[0]) / 2), round((pa[1] + pb[1]) / 2))
        through = (required[len(required) // 2] if required else nearest(ids, kind, "sea", mid[0], mid[1], 6)) or sa
        rows.append((min(sa, sb), max(sa, sb), through, item["rule"], item["name"]))
        report.append(f"{item['name']}: sea provinces {sa} - {sb}, rule {item['rule']} over {len(required)} land provinces")
    return rows, rules


def impassable(ids: array, kind: dict[int, str], pack_map: Path, passes: list[dict], report: list[str]):
    """Borders no army can cross: high and steep along their whole length (ETOPO), minus railways and passes."""
    print("loading ETOPO ...")
    Image.MAX_IMAGE_PIXELS = None  # the 60-arc-second model is 233 million pixels
    im = Image.open(ETOPO)
    ew, eh = im.size
    elev = memoryview(im.tobytes()).cast("f")

    def height_at(x: float, y: float) -> float:
        lon = (x - 2794.0) / 15.64
        lat = inv_shader_y(y)
        return elev[max(0, min(eh - 1, int((90.0 - lat) * 60.0))) * ew + int((lon + 180.0) * 60.0) % ew]

    samples: dict[int, list[float]] = defaultdict(list)
    for y in range(1, HEIGHT, 4):
        for x in range(1, WIDTH, 4):
            p = ids[y * WIDTH + x]
            if kind[p] == "land":
                samples[p].append(height_at(x + 0.5, y + 0.5))
    median = {p: sorted(v)[len(v) // 2] for p, v in samples.items()}
    border: dict[tuple[int, int], list[float]] = defaultdict(list)
    spots: dict[tuple[int, int], list[tuple[int, int]]] = defaultdict(list)
    for y in range(HEIGHT):
        base = y * WIDTH
        for x in range(WIDTH):
            a = ids[base + x]
            if kind[a] != "land":
                continue
            for b in (ids[base + (x + 1) % WIDTH], ids[base + x + WIDTH] if y + 1 < HEIGHT else a):
                if b != a and kind[b] == "land":
                    key = (a, b) if a < b else (b, a)
                    border[key].append(height_at(x + 0.5, y + 0.5))
                    if len(spots[key]) < 400:
                        spots[key].append((x, y))
    pass_px = [shader_xy(*p["at"]) for p in passes]
    rail: set[tuple[int, int]] = set()
    rail_file = pack_map / "railways.txt"
    if rail_file.exists():
        for line in rail_file.read_text(encoding="utf-8").splitlines():
            f = line.split()
            if len(f) >= 4:
                chain = [int(v) for v in f[2:]]
                rail |= {(min(u, v), max(u, v)) for u, v in zip(chain, chain[1:])}
    rows: list[tuple[int, int, str]] = []
    kept_rail = kept_pass = 0
    for (a, b), hs in sorted(border.items()):
        hs = sorted(hs)
        p10 = hs[len(hs) // 10]
        low = min(median.get(a, 0.0), median.get(b, 0.0))
        if p10 < PASS_MIN_M or p10 - low < CLIMB_MIN_M:
            continue
        if (a, b) in rail:
            kept_rail += 1
            continue
        if any((sx - px) ** 2 + (sy - py) ** 2 <= PASS_RADIUS_PX ** 2 for px, py in pass_px for sx, sy in spots[(a, b)]):
            kept_pass += 1
            continue
        rows.append((a, b, f"p10 {p10:.0f} m, climb {p10 - low:.0f} m"))
    report.append(f"impassable borders: {len(rows)} (left open: {kept_rail} by a railway, {kept_pass} by a named pass)")
    return rows


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--pack", type=Path, default=ROOT / "target/map-own/pack")
    ap.add_argument("--no-mountains", action="store_true")
    args = ap.parse_args()
    map_dir = args.pack / "map"
    data = json.loads(STRAITS.read_text(encoding="utf-8"))
    report: list[str] = []
    ids, kind = decode(map_dir)
    adj = province_adjacency(ids)
    comp = landmasses(adj, kind)
    report.append(f"landmasses before crossings: {len(set(comp.values()))}")

    crossings = sea_crossings(ids, kind, comp, report)
    canal_rows, rules = passages(ids, kind, adj, data, report)
    mountains = [] if args.no_mountains else impassable(ids, kind, map_dir, data["passes"], report)

    parent = {c: c for c in set(comp.values())}

    def find(c: int) -> int:
        while parent[c] != c:
            parent[c] = parent[parent[c]]
            c = parent[c]
        return c

    for a, b, _, _ in crossings:
        parent[find(comp[a])] = find(comp[b])
    report.append(f"landmasses after crossings: {len({find(c) for c in parent})}")

    lines = ["From;To;Type;Through;start_x;start_y;stop_x;stop_y;adjacency_rule_name;Comment"]
    for a, b, via, gap in crossings:
        lines.append(f"{a};{b};sea;{via};-1;-1;-1;-1;;crossing {gap:.0f} km")
    for a, b, via, rule, name in canal_rows:
        lines.append(f"{a};{b};sea;{via};-1;-1;-1;-1;{rule};{name}")
    for a, b, why in mountains:
        lines.append(f"{a};{b};impassable;-1;-1;-1;-1;-1;;{why}")
    (map_dir / "adjacencies.csv").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    text = "# Passage rules of the open-data map: closed to a country at war with the controller of the\n"
    text += "# required provinces, open otherwise.\n\n"
    for name in sorted(rules):
        text += RULE_BODY.format(name=name, provinces=" ".join(map(str, sorted(rules[name])))) + "\n"
    (map_dir / "adjacency_rules.txt").write_text(text, encoding="utf-8", newline="\n")
    (OUT / "adjacencies-report.txt").write_text("\n".join(report) + "\n", encoding="utf-8")
    print("\n".join(report))


if __name__ == "__main__":
    main()
