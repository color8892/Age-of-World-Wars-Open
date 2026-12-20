"""Strategic regions for the standalone pack: geography and ownership instead of a square grid.

Engine rules of our own (documented in docs/map-replacement.md):
- Sea: every named sea or ocean basin of data/seas_1936.json seeds one region; each sea province joins the seed
  that reaches it first over the sea graph (shortest-path Voronoi), so a sea region is always water-connected.
  A region of more than SEA_REGION_MAX provinces is split the same way into compass parts. Enclosed pockets that no
  seed reaches, and lakes, join the land region of the nearest land province.
- Land: provinces of one owner that touch form a component; a small component (under MIN_LAND_COMPONENT provinces)
  joins the nearest component of the same owner within MERGE_PX; a component of more than LAND_REGION_MAX
  provinces is split into parts of about LAND_REGION_TARGET provinces. A region is named after the state of its
  central province.
"""
from __future__ import annotations

import heapq
import json
import math
from collections import defaultdict
from pathlib import Path

DATA = Path(__file__).resolve().parent / "data"

SEA_REGION_MAX = 45
LAND_REGION_MAX = 90
LAND_REGION_TARGET = 60
MIN_LAND_COMPONENT = 10
MERGE_PX = 300
SEED_REACH_PX = 80

COMPASS_EN = ("East", "Southeast", "South", "Southwest", "West", "Northwest", "North", "Northeast")
COMPASS_ZH = ("东部", "东南部", "南部", "西南部", "西部", "西北部", "北部", "东北部")
ROMAN = ("", " II", " III", " IV", " V", " VI", " VII", " VIII", " IX", " X")


def load_seas() -> list[dict]:
    return json.loads((DATA / "seas_1936.json").read_text(encoding="utf-8"))["seas"]


def numeral(k: int) -> str:
    return ROMAN[k] if k < len(ROMAN) else f" {k + 1}"


def attach_nearest(items: list[int], cent: list[tuple[float, float]], anchors: list[tuple[float, float, int]]) -> dict[int, int]:
    """For each item, the region index of the nearest anchor (grid search)."""
    cell = 50
    grid: dict[tuple[int, int], list[tuple[float, float, int]]] = defaultdict(list)
    for x, y, r in anchors:
        grid[(int(x // cell), int(y // cell))].append((x, y, r))
    out: dict[int, int] = {}
    for n in items:
        x, y = cent[n]
        cx, cy = int(x // cell), int(y // cell)
        best: tuple[float, int] | None = None
        for ring in range(0, 80):
            for gx in range(cx - ring, cx + ring + 1):
                for gy in range(cy - ring, cy + ring + 1):
                    if max(abs(gx - cx), abs(gy - cy)) != ring:
                        continue
                    for ax, ay, r in grid.get((gx, gy), ()):
                        d = (math.hypot(ax - x, ay - y), r)
                        if best is None or d < best:
                            best = d
            if best is not None and best[0] <= ring * cell:
                break
        if best is None:
            raise SystemExit(f"province {n} has no land region anywhere near it")
        out[n] = best[1]
    return out


def province_graph(pid: list[int], width: int, height: int) -> dict[int, set[int]]:
    adj: dict[int, set[int]] = defaultdict(set)
    for y in range(height):
        row = pid[y * width:(y + 1) * width]
        pairs = {(a, b) for a, b in zip(row, row[1:] + row[:1]) if a != b}
        if y + 1 < height:
            pairs |= {(a, b) for a, b in zip(row, pid[(y + 1) * width:(y + 2) * width]) if a != b}
        for a, b in pairs:
            adj[a].add(b)
            adj[b].add(a)
    return adj


def voronoi(nodes: set[int], adj: dict[int, set[int]], cent: list[tuple[float, float]], seeds: list[int]) -> dict[int, int]:
    """Shortest-path Voronoi over the subgraph induced by `nodes`: node -> index of its seed."""
    owner: dict[int, int] = {}
    heap = [(0.0, i, s) for i, s in enumerate(seeds)]
    heapq.heapify(heap)
    while heap:
        d, i, n = heapq.heappop(heap)
        if n in owner:
            continue
        owner[n] = i
        for m in sorted(adj[n]):
            if m in nodes and m not in owner:
                heapq.heappush(heap, (d + math.hypot(cent[n][0] - cent[m][0], cent[n][1] - cent[m][1]), i, m))
    return owner


def split(nodes: set[int], adj: dict[int, set[int]], cent: list[tuple[float, float]], k: int) -> list[list[int]]:
    """Cut a connected set of provinces into k connected parts (farthest-point seeds, four Lloyd rounds)."""
    ordered = sorted(nodes)
    mx = sum(cent[n][0] for n in ordered) / len(ordered)
    my = sum(cent[n][1] for n in ordered) / len(ordered)

    def dist(a: int, x: float, y: float) -> float:
        return math.hypot(cent[a][0] - x, cent[a][1] - y)

    seeds = [min(ordered, key=lambda n: (dist(n, mx, my), n))]
    while len(seeds) < k:
        seeds.append(max(ordered, key=lambda n: (min(dist(n, cent[s][0], cent[s][1]) for s in seeds), -n)))
    parts: dict[int, int] = {}
    for _ in range(4):
        parts = voronoi(nodes, adj, cent, seeds)
        groups: dict[int, list[int]] = defaultdict(list)
        for n, i in parts.items():
            groups[i].append(n)
        new = []
        for i in range(len(seeds)):
            g = groups.get(i)
            if not g:
                new.append(seeds[i])
                continue
            gx = sum(cent[n][0] for n in g) / len(g)
            gy = sum(cent[n][1] for n in g) / len(g)
            new.append(min(sorted(g), key=lambda n: (dist(n, gx, gy), n)))
        if new == seeds:
            break
        seeds = new
    parts = voronoi(nodes, adj, cent, seeds)
    for n in sorted(nodes - set(parts)):  # islets merged into the set are not reached over the graph
        parts[n] = min(range(len(seeds)), key=lambda i: (dist(n, cent[seeds[i]][0], cent[seeds[i]][1]), i))
    out: dict[int, list[int]] = defaultdict(list)
    for n, i in parts.items():
        out[i].append(n)
    return [sorted(v) for _, v in sorted(out.items())]


def compass(dx: float, dy: float) -> int:
    """Index into COMPASS_*: 0 east, then clockwise; dy grows downwards on the map."""
    return round(math.degrees(math.atan2(dy, dx)) / 45.0) % 8


def label_parts(parts: list[list[int]], cent: list[tuple[float, float]]) -> list[tuple[str, str]]:
    """(English, Chinese) suffixes for the parts of a split region; numbers when the compass repeats."""
    centres = [(sum(cent[n][0] for n in p) / len(p), sum(cent[n][1] for n in p) / len(p)) for p in parts]
    mx = sum(c[0] for c in centres) / len(centres)
    my = sum(c[1] for c in centres) / len(centres)
    names = [compass(c[0] - mx, c[1] - my) for c in centres]
    out = []
    for i, c in enumerate(names):
        if names.count(c) > 1:
            out.append((f"{i + 1}", f"{i + 1}"))
        else:
            out.append((COMPASS_EN[c], COMPASS_ZH[c]))
    return out


def sea_regions(sea: list[int], adj: dict[int, set[int]], cent: list[tuple[float, float]], seas: list[dict],
                shader_xy, report: list[str]) -> tuple[list[tuple[str, str, list[int]]], list[int]]:
    """Named sea regions and the sea provinces no seed reaches (they go to the nearest land region)."""
    nodes = set(sea)
    seeds: list[int] = []
    meta: list[dict] = []
    taken: set[int] = set()
    for s in seas:
        px, py = shader_xy(*s["at"])
        best = min(sea, key=lambda n: (math.hypot(cent[n][0] - px, cent[n][1] - py), n))
        if math.hypot(cent[best][0] - px, cent[best][1] - py) > SEED_REACH_PX:
            report.append(f"sea seed {s['en']}: no sea province within {SEED_REACH_PX} px; skipped")
        elif best in taken:
            report.append(f"sea seed {s['en']}: its province is already another seed's; skipped")
        else:
            taken.add(best)
            seeds.append(best)
            meta.append(s)
    owner = voronoi(nodes, adj, cent, seeds)
    groups: dict[int, list[int]] = defaultdict(list)
    for n, i in owner.items():
        groups[i].append(n)
    regions: list[tuple[str, str, list[int]]] = []
    for i, s in enumerate(meta):
        members = sorted(groups.get(i, []))
        if not members:
            continue
        if len(members) > SEA_REGION_MAX:
            parts = split(set(members), adj, cent, math.ceil(len(members) / SEA_REGION_MAX))
            for part, (en, zh) in zip(parts, label_parts(parts, cent)):
                regions.append((f"{s['en']} ({en})", f"{s['zh']}（{zh}）", part))
        else:
            regions.append((s["en"], s["zh"], members))
    return regions, sorted(nodes - set(owner))


def land_regions(land: list[int], owner_of: dict[int, str], state_name: dict[int, str], adj: dict[int, set[int]],
                 cent: list[tuple[float, float]], owner_names: dict[str, tuple[str, str]], report: list[str]):
    """Land regions as (English name, Chinese name, provinces)."""
    by_owner: dict[str, set[int]] = defaultdict(set)
    for p in land:
        if p in owner_of:
            by_owner[owner_of[p]].add(p)
    comps: list[tuple[str, list[int]]] = []
    for tag in sorted(by_owner):
        left = set(by_owner[tag])
        while left:
            start = min(left)
            comp = [start]
            seen = {start}
            stack = [start]
            while stack:
                n = stack.pop()
                for m in adj[n]:
                    if m in left and m not in seen:
                        seen.add(m)
                        comp.append(m)
                        stack.append(m)
            left -= seen
            comps.append((tag, sorted(comp)))

    def centre(c: list[int]) -> tuple[float, float]:
        return sum(cent[n][0] for n in c) / len(c), sum(cent[n][1] for n in c) / len(c)

    merged = 0
    pool = [(t, c) for t, c in comps]
    while True:
        small = sorted((i for i, (t, c) in enumerate(pool) if len(c) < MIN_LAND_COMPONENT), key=lambda i: (pool[i][0], min(pool[i][1])))
        done = False
        for i in small:
            t, c = pool[i]
            cx, cy = centre(c)
            best = None
            for j, (u, other) in enumerate(pool):
                if j != i and u == t:
                    ox, oy = centre(other)
                    d = math.hypot(ox - cx, oy - cy)
                    if d <= MERGE_PX and (best is None or (d, j) < best):
                        best = (d, j)
            if best is not None:
                pool[best[1]][1].extend(c)
                del pool[i]
                merged += 1
                done = True
                break
        if not done:
            break
    out = pool
    regions: list[tuple[str, str, list[int]]] = []
    used: dict[str, int] = defaultdict(int)
    for tag, c in sorted(out, key=lambda tc: (tc[0], min(tc[1]))):
        parts = [c]
        if len(c) > LAND_REGION_MAX:
            parts = split(set(c), adj, cent, math.ceil(len(c) / LAND_REGION_TARGET))
        for part in parts:
            gx, gy = centre(part)
            mid = min(part, key=lambda n: (math.hypot(cent[n][0] - gx, cent[n][1] - gy), n))
            base = state_name.get(mid, owner_names[tag][0])
            used[base] += 1
            regions.append((base, tag, sorted(part)))
    # Names: the state's name; where it repeats, add the country (then a numeral).
    counts: dict[str, int] = defaultdict(int)
    for base, _, _ in regions:
        counts[base] += 1
    seen_full: dict[str, int] = defaultdict(int)
    named: list[tuple[str, str, list[int]]] = []
    for base, tag, part in regions:
        en = base if counts[base] == 1 else f"{base} ({owner_names[tag][0]})"
        zh = base if counts[base] == 1 else f"{base}（{owner_names[tag][1]}）"
        k = seen_full[en]
        seen_full[en] += 1
        named.append((en + numeral(k), zh + numeral(k), part))
    report.append(f"land regions: {len(named)} from {len(comps)} same-owner components ({merged} small ones merged)")
    return named
