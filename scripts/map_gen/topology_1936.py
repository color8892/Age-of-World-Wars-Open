"""Topology fixes on the stage-2 province raster of the independent pipeline.

The raster `prov` has one entry per pixel: a positive value is a land or lake province, a negative one a sea
province. At 6 km per pixel the rasteriser makes three kinds of false land contact, which this module removes
before the pack is written (engine rules, documented in docs/map-replacement.md):

1. Islands fused to a neighbour. Natural Earth keeps each island as its own polygon; where two islands touch
   after rasterising, directly or through a cluster of islets, the contact becomes sea (islands are never
   eaten), except at the fixed links of 1936 listed in data/straits_1936.json.
2. Enclosed seas whose strait is narrower than a pixel (Bosporus, Dardanelles, Kerch): a one-pixel-wide
   channel with the least land to cut is carved between two sea points.
3. Provinces made of disconnected pieces: the largest piece keeps the id; every other piece of at least
   MIN_PIECE_PX pixels becomes a province of its own (same state, owner and terrain), smaller ones join their
   most common neighbour.
"""
from __future__ import annotations

import json
from collections import Counter, deque
from pathlib import Path

DATA = Path(__file__).resolve().parent / "data"
MIN_PIECE_PX = 8
MIN_ISLAND_PX = 24  # an island smaller than this is left fused: its pieces join a neighbour anyway
CARVE_MARGIN_PX = 10
MAX_CARVE_PX = 12


def load_straits() -> dict:
    return json.loads((DATA / "straits_1936.json").read_text(encoding="utf-8"))


def _majority(counter: Counter) -> int:
    return min(counter, key=lambda k: (-counter[k], k))


def _sea_neighbours(prov: list[int], width: int, height: int, i: int) -> Counter:
    x, y = i % width, i // width
    found: Counter = Counter()
    for j in (i - 1 if x else i + width - 1, i + 1 if x + 1 < width else i - width + 1,
              i - width if y else -1, i + width if y + 1 < height else -1):
        if j >= 0 and prov[j] < 0:
            found[prov[j]] += 1
    return found


def nearest_sea(prov: list[int], width: int, height: int, x: int, y: int, radius: int = 8) -> int | None:
    best: tuple[int, int] | None = None
    for dy in range(-radius, radius + 1):
        yy = y + dy
        if not 0 <= yy < height:
            continue
        for dx in range(-radius, radius + 1):
            i = yy * width + (x + dx) % width
            if prov[i] < 0:
                d = dx * dx + dy * dy
                if best is None or (d, i) < best:
                    best = (d, i)
    return None if best is None else best[1]


def carve_straits(prov: list[int], width: int, height: int, straits: list[dict], shader_xy, report: list[str]) -> None:
    """Open a one-pixel sea channel through the least land between two sea points (0-1 BFS in a window)."""
    for s in straits:
        ends = []
        for key in ("a", "b"):
            px, py = shader_xy(*s[key])
            i = nearest_sea(prov, width, height, int(px), int(py))
            if i is None:
                raise SystemExit(f"strait {s['name']}: no sea pixel near point {key} {s[key]}")
            ends.append(i)
        ia, ib = ends
        ax, ay, bx, by = ia % width, ia // width, ib % width, ib // width
        x0, x1 = max(0, min(ax, bx) - CARVE_MARGIN_PX), min(width - 1, max(ax, bx) + CARVE_MARGIN_PX)
        y0, y1 = max(0, min(ay, by) - CARVE_MARGIN_PX), min(height - 1, max(ay, by) + CARVE_MARGIN_PX)
        dist = {ia: 0}
        parent: dict[int, int] = {}
        queue = deque([ia])
        while queue:
            i = queue.popleft()
            if i == ib:
                break
            x, y = i % width, i // width
            for j, ok in ((i - 1, x > x0), (i + 1, x < x1), (i - width, y > y0), (i + width, y < y1)):
                if not ok:
                    continue
                w = 1 if prov[j] > 0 else 0
                nd = dist[i] + w
                if nd < dist.get(j, 1 << 30):
                    dist[j] = nd
                    parent[j] = i
                    if w:
                        queue.append(j)
                    else:
                        queue.appendleft(j)
        cost = dist.get(ib)
        if cost is None:
            raise SystemExit(f"strait {s['name']}: the two sea points are not joined inside the window")
        if cost == 0:
            report.append(f"strait {s['name']}: already open")
            continue
        if cost > MAX_CARVE_PX:
            raise SystemExit(f"strait {s['name']}: would cut {cost} px of land (limit {MAX_CARVE_PX}); check the points")
        path = [ib]
        while path[-1] != ia:
            path.append(parent[path[-1]])
        path.reverse()
        cur = prov[ia]
        k = 0
        while k < len(path):
            if prov[path[k]] < 0:
                cur = prov[path[k]]
                k += 1
                continue
            m = k
            while prov[path[m]] > 0:
                m += 1
            nxt = prov[path[m]]
            half = (m - k + 1) // 2
            for n in range(k, m):
                prov[path[n]] = cur if n - k < half else nxt
            k = m
        report.append(f"strait {s['name']}: carved {cost} px of land")


def separate_islands(prov: list[int], polys, width: int, height: int, keep_links: list[dict], shader_xy,
                     report: list[str], contacts_tsv: list[str]) -> None:
    """Cut every false land contact between two different islands (Natural Earth polygons of MIN_ISLAND_PX or more).

    Two islands are in contact when their pixels touch, or when both touch the same cluster of islets (small
    polygons) or of pixels that belong to no polygon. A direct contact is cut by making the pixel of the larger
    polygon sea. A cluster touching several islands stays fused to the largest one; its pixels next to the others
    become sea. Fixed links of 1936 (keep_links) are left alone.
    """
    links = []
    for link in keep_links:
        px, py = shader_xy(*link["at"])
        links.append((px, py, link["radius_px"] ** 2))

    def kept(i: int) -> bool:
        x, y = i % width, i // width
        return any((x - px) ** 2 + (y - py) ** 2 <= r2 for px, py, r2 in links)

    psize = Counter(polys)
    big_poly = {p for p, n in psize.items() if p and n >= MIN_ISLAND_PX}
    total = 0
    skipped = 0
    places: dict[tuple[int, int], list] = {}
    no_sea: Counter = Counter()

    def neighbours(i: int) -> list[int]:
        x, y = i % width, i // width
        out = [i - 1 if x else i + width - 1, i + 1 if x + 1 < width else i - width + 1]
        if y:
            out.append(i - width)
        if y + 1 < height:
            out.append(i + width)
        return out

    def cut(victim: int, bigger: int, smaller: int) -> bool:
        nb = _sea_neighbours(prov, width, height, victim)
        if nb:
            prov[victim] = _majority(nb)
        else:
            near = nearest_sea(prov, width, height, victim % width, victim // width, 2)
            if near is None:
                return False
            prov[victim] = prov[near]
        cell = ((victim % width) // 24, (victim // width) // 24)
        places.setdefault(cell, [0, victim, bigger, smaller])[0] += 1
        return True

    for _ in range(6):
        flipped = 0
        # 1. Direct contacts between two islands.
        found: list[tuple[int, int]] = []
        for y in range(height):
            base = y * width
            row_p = polys[base:base + width]
            row_v = prov[base:base + width]
            nxt_p = row_p[1:] + row_p[:1]
            nxt_v = row_v[1:] + row_v[:1]
            below = y + 1 < height
            dn_p = polys[base + width:base + 2 * width] if below else polys[0:0]
            dn_v = prov[base + width:base + 2 * width] if below else []
            for x in range(width):
                u = row_p[x]
                if u not in big_poly or row_v[x] <= 0:
                    continue
                v = nxt_p[x]
                if v != u and v in big_poly and nxt_v[x] > 0:
                    found.append((base + x, base + (x + 1) % width))
                if below:
                    v = dn_p[x]
                    if v != u and v in big_poly and dn_v[x] > 0:
                        found.append((base + x, base + width + x))
        for i, j in found:
            if prov[i] <= 0 or prov[j] <= 0 or polys[i] == polys[j] or kept(i) or kept(j):
                continue
            big, small = (i, j) if (psize[polys[i]], -polys[i]) >= (psize[polys[j]], -polys[j]) else (j, i)
            if cut(big, psize[polys[big]], psize[polys[small]]) or cut(small, psize[polys[big]], psize[polys[small]]):
                flipped += 1
            else:
                skipped += 1
                no_sea[((i % width) // 24, (i // width) // 24)] += 1
        # 2. Clusters of islets and polygon-less pixels that touch more than one island.
        seen = bytearray(width * height)
        for y in range(height):
            base = y * width
            for x in range(width):
                start = base + x
                if seen[start] or prov[start] <= 0 or polys[start] in big_poly:
                    continue
                seen[start] = 1
                cluster = [start]
                touched: set[int] = set()
                stack = [start]
                while stack:
                    k = stack.pop()
                    for n in neighbours(k):
                        if prov[n] <= 0:
                            continue
                        if polys[n] in big_poly:
                            touched.add(polys[n])
                        elif not seen[n]:
                            seen[n] = 1
                            cluster.append(n)
                            stack.append(n)
                if len(touched) < 2:
                    continue
                order = sorted(touched, key=lambda p: (-psize[p], p))
                keep_poly, drop = order[0], set(order[1:])
                for k in cluster:
                    if prov[k] <= 0 or kept(k):
                        continue
                    for n in neighbours(k):
                        if polys[n] in drop and prov[n] > 0:
                            if cut(k, psize[keep_poly], psize[polys[n]]):
                                flipped += 1
                            elif cut(n, psize[keep_poly], psize[polys[n]]):
                                flipped += 1
                            else:
                                skipped += 1
                                no_sea[((k % width) // 24, (k // width) // 24)] += 1
                            break
        total += flipped
        if not flipped:
            break
    report.append(f"island contacts separated: {total} pixels in {len(places)} places; no sea next to {skipped} contacts")
    for _, (n, i, a, b) in sorted(places.items(), key=lambda kv: -kv[1][0]):
        x, y = i % width, i // width
        contacts_tsv.append(f"{(x - 2794.0) / 15.64:.2f}\t{y}\t{n}\t{a}\t{b}")
    for (cx, cy), n in no_sea.most_common():
        contacts_tsv.append(f"no-sea\t{(cx * 24 + 12 - 2794.0) / 15.64:.2f}\t{cy * 24 + 12}\t{n}")


def _runs(prov: list[int], width: int, height: int):
    """Horizontal runs of equal positive ids: parallel lists (row, start, end, id) and row start offsets."""
    rows: list[int] = []
    starts: list[int] = []
    ends: list[int] = []
    ids: list[int] = []
    row_first: list[int] = []
    for y in range(height):
        row_first.append(len(ids))
        row = prov[y * width:(y + 1) * width]
        x = 0
        while x < width:
            v = row[x]
            if v <= 0:
                x += 1
                continue
            e = x + 1
            while e < width and row[e] == v:
                e += 1
            rows.append(y)
            starts.append(x)
            ends.append(e)
            ids.append(v)
            x = e
    row_first.append(len(ids))
    return rows, starts, ends, ids, row_first


def split_pieces(prov: list[int], width: int, height: int, report: list[str]) -> dict[int, tuple[int, float, float]]:
    """Give every large enough disconnected piece of a province its own id; returns new id -> (parent, cx, cy)."""
    rows, starts, ends, ids, row_first = _runs(prov, width, height)
    n = len(ids)
    link = list(range(n))

    def find(a: int) -> int:
        while link[a] != a:
            link[a] = link[link[a]]
            a = link[a]
        return a

    def union(a: int, b: int) -> None:
        ra, rb = find(a), find(b)
        if ra != rb:
            link[max(ra, rb)] = min(ra, rb)

    for y in range(height):
        lo, hi = row_first[y], row_first[y + 1]
        if hi > lo and starts[lo] == 0 and ends[hi - 1] == width and hi - 1 != lo and ids[lo] == ids[hi - 1]:
            union(lo, hi - 1)  # the map wraps horizontally
        if y == 0:
            continue
        plo, phi = row_first[y - 1], row_first[y]
        a, b = plo, lo
        while a < phi and b < hi:
            if ids[a] == ids[b] and starts[a] < ends[b] and starts[b] < ends[a]:
                union(a, b)
            if ends[a] <= ends[b]:
                a += 1
            else:
                b += 1

    size: Counter = Counter()
    for r in range(n):
        size[find(r)] += ends[r] - starts[r]
    pieces_of: dict[int, list[int]] = {}
    for root in sorted(size):
        pieces_of.setdefault(ids[root], []).append(root)
    members: dict[int, list[int]] = {}
    for r in range(n):
        members.setdefault(find(r), []).append(r)

    children: dict[int, tuple[int, float, float]] = {}
    next_id = max(ids, default=0) + 1
    merged_px = 0
    for pid in sorted(pieces_of):
        roots = pieces_of[pid]
        if len(roots) < 2:
            continue
        roots.sort(key=lambda r: (-size[r], r))
        for root in roots[1:]:
            runs = members[root]
            if size[root] >= MIN_PIECE_PX:
                new = next_id
                next_id += 1
                sx = sum((starts[r] + ends[r] - 1) / 2 * (ends[r] - starts[r]) for r in runs)
                sy = sum(rows[r] * (ends[r] - starts[r]) for r in runs)
                children[new] = (pid, sx / size[root], sy / size[root])
                for r in runs:
                    prov[rows[r] * width + starts[r]:rows[r] * width + ends[r]] = [new] * (ends[r] - starts[r])
            else:
                around: Counter = Counter()
                for r in runs:
                    y = rows[r]
                    for x in range(starts[r], ends[r]):
                        i = y * width + x
                        for j in (i - 1 if x else i + width - 1, i + 1 if x + 1 < width else i - width + 1,
                                  i - width if y else -1, i + width if y + 1 < height else -1):
                            if j >= 0 and prov[j] != pid:
                                around[prov[j]] += 1
                if around:
                    to = _majority(around)
                    for r in runs:
                        prov[rows[r] * width + starts[r]:rows[r] * width + ends[r]] = [to] * (ends[r] - starts[r])
                    merged_px += size[root]
    report.append(f"province pieces: {len(children)} became provinces, {merged_px} px of smaller pieces joined a neighbour")
    return children
