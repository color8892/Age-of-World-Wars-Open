#!/usr/bin/env python3
"""Group 10,169 stage-2 land provinces into ~1,000-1,300 contiguous own states.

Reads:
  - target/map-proto/out/global-stage2.json
  - target/map-proto/out/global-stage2-prov.png
  - target/map-data/natural-earth/ne_10m_admin_1_states_provinces.geojson
  - target/map-data/natural-earth/ne_10m_populated_places.geojson

Writes:
  - target/map-proto/out/own-states.json
  - target/map-proto/out/own-states.png
  - target/map-proto/out/own-states-report.txt
"""

from __future__ import annotations

import array
import json
import math
import os
import time
from collections import Counter, defaultdict, deque
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target" / "map-proto" / "out"))
NE_DIR = ROOT / "target" / "map-data" / "natural-earth"

CONT_NAMES = {
    0: "none",
    1: "europe",
    2: "north_america",
    3: "south_america",
    4: "australia",
    5: "africa",
    6: "asia",
    7: "middle_east",
}

MEGA_THRESHOLD = 16
SPLIT_TARGET = 14
SMALL_THRESHOLD = 4
ISLAND_MAX_SIZE = 12


def point_is_americas(lon: float, lat: float) -> bool:
    return (-169.0 <= lon <= -30.0) and not (lon < -120.0 and lat < 30.0)


def shader_y(lat: float, z_rows: list[float], z_lats: list[float], height: int) -> float:
    for i in range(len(z_lats) - 1):
        if lat <= z_lats[i + 1] or i == len(z_lats) - 2:
            t = (lat - z_lats[i]) / (z_lats[i + 1] - z_lats[i])
            return height - (z_rows[i] + t * (z_rows[i + 1] - z_rows[i]))
    raise AssertionError("lat out of range")


def make_fwd(proj: dict, height: int):
    ax = proj["x_coeffs"]
    ay_r = proj["row_y_coeffs"]
    ay_a = proj["americas_y_coeffs"]
    z_rows = proj["z_rows"]
    z_lats = proj["z_lats"]
    shift = proj.get("americas_rule") != "none"

    def fwd(lon: float, lat: float) -> tuple[float, float]:
        x = ax[0] + ax[1] * lon
        if shift and point_is_americas(lon, lat):
            y = ay_a[0] + ay_a[1] * lat + ay_a[2] * lat * lat
        else:
            y = ay_r[0] + ay_r[1] * shader_y(lat, z_rows, z_lats, height)
        return x, y

    return fwd


def u32_from_idx(idx: int) -> int:
    val = idx + 0x800000
    r = (val >> 16) & 0xFF
    g = (val >> 8) & 0xFF
    b = val & 0xFF
    return 0xFF000000 | (b << 16) | (g << 8) | r


def extract_adjacency(
    arr: array.array, w: int, h: int, u32_to_pv: dict[int, int]
) -> tuple[dict[int, set[int]], Counter]:
    adj: dict[int, set[int]] = defaultdict(set)
    edge_w: Counter = Counter()

    for y in range(h):
        row = y * w
        prev = arr[row]
        for x in range(1, w):
            cur = arr[row + x]
            if cur != prev:
                p1 = u32_to_pv.get(prev)
                if p1 is not None:
                    p2 = u32_to_pv.get(cur)
                    if p2 is not None:
                        adj[p1].add(p2)
                        adj[p2].add(p1)
                        a, b = (p1, p2) if p1 < p2 else (p2, p1)
                        edge_w[(a, b)] += 1
                prev = cur
        p1 = u32_to_pv.get(arr[row])
        p2 = u32_to_pv.get(arr[row + w - 1])
        if p1 is not None and p2 is not None and p1 != p2:
            adj[p1].add(p2)
            adj[p2].add(p1)
            a, b = (p1, p2) if p1 < p2 else (p2, p1)
            edge_w[(a, b)] += 1

    for y in range(h - 1):
        r1 = y * w
        r2 = (y + 1) * w
        for x in range(w):
            c1 = arr[r1 + x]
            c2 = arr[r2 + x]
            if c1 != c2:
                p1 = u32_to_pv.get(c1)
                if p1 is not None:
                    p2 = u32_to_pv.get(c2)
                    if p2 is not None:
                        adj[p1].add(p2)
                        adj[p2].add(p1)
                        a, b = (p1, p2) if p1 < p2 else (p2, p1)
                        edge_w[(a, b)] += 1

    return adj, edge_w


def connected_components(nodes: set[int], adj: dict[int, set[int]]) -> list[set[int]]:
    seen: set[int] = set()
    comps: list[set[int]] = []
    for s in sorted(nodes):
        if s in seen:
            continue
        q = deque([s])
        seen.add(s)
        comp: set[int] = set()
        while q:
            u = q.popleft()
            comp.add(u)
            for v in adj[u]:
                if v in nodes and v not in seen:
                    seen.add(v)
                    q.append(v)
        comps.append(comp)
    return comps


def split_mega_component(
    pset: set[int],
    adj: dict[int, set[int]],
    provs: dict[int, dict],
    prov_city: dict[int, tuple[float, str]],
) -> list[set[int]]:
    if len(pset) <= MEGA_THRESHOLD:
        return [pset]

    k = max(2, math.ceil(len(pset) / SPLIT_TARGET))

    def bfs_dist(sources: list[int]) -> dict[int, int]:
        dist = {s: 0 for s in sources}
        q = deque(sources)
        while q:
            u = q.popleft()
            d = dist[u] + 1
            for v in adj[u]:
                if v in pset and v not in dist:
                    dist[v] = d
                    q.append(v)
        return dist

    city_cands = sorted(
        (p for p in pset if p in prov_city),
        key=lambda p: (-prov_city[p][0], p),
    )
    seeds: list[int] = []
    for c in city_cands:
        if len(seeds) >= k:
            break
        if not seeds:
            seeds.append(c)
        else:
            d = bfs_dist(seeds)
            if d.get(c, 999) >= 2:
                seeds.append(c)

    while len(seeds) < k:
        if not seeds:
            seeds.append(min(pset))
        else:
            d = bfs_dist(seeds)
            far = max(pset, key=lambda p: (d.get(p, 0), provs[p]["px"], -p))
            seeds.append(far)

    owner: dict[int, int] = {}
    q: deque[int] = deque()
    for si, s in enumerate(seeds):
        owner[s] = si
        q.append(s)

    while q:
        u = q.popleft()
        oi = owner[u]
        for v in sorted(adj[u]):
            if v in pset and v not in owner:
                owner[v] = oi
                q.append(v)

    buckets: dict[int, set[int]] = defaultdict(set)
    for p, oi in owner.items():
        buckets[oi].add(p)

    out: list[set[int]] = []
    for si in sorted(buckets):
        b = buckets[si]
        if len(b) > MEGA_THRESHOLD and len(b) < len(pset):
            out.extend(split_mega_component(b, adj, provs, prov_city))
        else:
            out.append(b)
    return out


def wrap_dist(c1: tuple[float, float], c2: tuple[float, float], width: int) -> float:
    dx = abs(c1[0] - c2[0])
    if dx > width / 2:
        dx = width - dx
    dy = c1[1] - c2[1]
    return math.hypot(dx, dy)


def main() -> None:
    t0 = time.time()
    s2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    w, h = int(s2["w"]), int(s2["h"])
    provs = {p["idx"]: p for p in s2["provinces"] if p["kind"] == "land"}
    lake_ids = {p["idx"] for p in s2["provinces"] if p["kind"] == "lake"}

    u32_to_pv = {u32_from_idx(idx): idx for idx in provs}
    u32_lakes = {u32_from_idx(idx) for idx in lake_ids}

    img = Image.open(OUT / s2["prov_file"]).convert("RGBA")
    arr = array.array("I")
    arr.frombytes(img.tobytes())

    adj, edge_w = extract_adjacency(arr, w, h, u32_to_pv)

    # Global land connected components
    land_comp: dict[int, int] = {}
    for cid, comp in enumerate(connected_components(set(provs.keys()), adj), start=1):
        for p in comp:
            land_comp[p] = cid

    # Natural Earth admin-1 metadata
    ne1 = json.loads((NE_DIR / "ne_10m_admin_1_states_provinces.geojson").read_text(encoding="utf-8"))
    ne_map = {
        (f["properties"].get("adm0_a3"), f["properties"].get("name")): f["properties"]
        for f in ne1["features"]
    }

    # Natural Earth populated places -> province cities
    fwd = make_fwd(s2["projection"], h)
    places = json.loads((NE_DIR / "ne_10m_populated_places.geojson").read_text(encoding="utf-8"))["features"]
    prov_city: dict[int, tuple[float, str]] = {}
    prov_city_sum: Counter = Counter()

    for f in places:
        pr = f["properties"]
        pop = float(pr.get("POP_MAX") or 0)
        name = pr.get("NAMEASCII") or pr.get("NAME") or ""
        a3_p = pr.get("ADM0_A3") or ""
        lon, lat = f["geometry"]["coordinates"]
        x, y = fwd(lon, lat)
        ix = int(round(x)) % w
        iy = max(0, min(h - 1, int(round(y))))
        pv = u32_to_pv.get(arr[iy * w + ix])
        if pv is None:
            for r in range(1, 6):
                cand = None
                for dy in range(-r, r + 1):
                    ny = iy + dy
                    if 0 <= ny < h:
                        xs = (-r, r) if abs(dy) < r else range(-r, r + 1)
                        for dx in xs:
                            nx = (ix + dx) % w
                            p2 = u32_to_pv.get(arr[ny * w + nx])
                            if p2 is not None:
                                if provs[p2]["a3"] == a3_p:
                                    cand = p2
                                    break
                                if cand is None:
                                    cand = p2
                        if cand is not None and provs[cand]["a3"] == a3_p:
                            break
                if cand is not None:
                    pv = cand
                    break
        if pv is not None:
            prov_city_sum[pv] += int(pop)
            cur = prov_city.get(pv)
            if cur is None or pop > cur[0]:
                prov_city[pv] = (pop, name)

    # 1936 first-level units (fetch_ohm_units_1936.py): a province whose centre lies in one takes its name as `unit`
    units_file = OUT / "ohm-1936-units.json"
    if units_file.exists():
        renamed = 0
        for key, rec in json.loads(units_file.read_text(encoding="utf-8"))["provinces"].items():
            if int(key) in provs:
                provs[int(key)]["unit"] = rec["unit"]
                renamed += 1
        print(f"1936 first-level units applied to {renamed} provinces")

    # 1. Seed connected components per (a3, unit) and split mega-units (> 16)
    by_unit: dict[tuple[str, str], list[int]] = defaultdict(list)
    for idx, p in provs.items():
        by_unit[(p["a3"], p["unit"])].append(idx)

    states: list[dict | None] = []
    for (a3, unit), pids in sorted(by_unit.items()):
        ne = ne_map.get((a3, unit), {})
        reg = ne.get("region") or ""
        geo = ne.get("geonunit") or a3
        for comp in connected_components(set(pids), adj):
            for part in split_mega_component(comp, adj, provs, prov_city):
                states.append(
                    {
                        "a3": a3,
                        "unit": unit,
                        "region": reg,
                        "geonunit": geo,
                        "provs": part,
                    }
                )

    # 2. Merge small units (< 4, then < 6 within same region/geonunit up to 12)
    prov_to_st: dict[int, int] = {}
    for si, st in enumerate(states):
        assert st is not None
        for p in st["provs"]:
            prov_to_st[p] = si

    for thresh, max_sz, req_same_reg in [(SMALL_THRESHOLD, 16, False), (6, 12, True)]:
        changed = True
        while changed:
            changed = False
            def _small_key(si: int) -> tuple[int, int, int]:
                s = states[si]
                assert s is not None
                return (len(s["provs"]), sum(provs[p]["px"] for p in s["provs"]), si)

            order = sorted(
                (si for si, st in enumerate(states) if st is not None and len(st["provs"]) < thresh),
                key=_small_key,
            )
            for si in order:
                st = states[si]
                if st is None or len(st["provs"]) >= thresh:
                    continue
                nbrs: Counter = Counter()
                for p in st["provs"]:
                    for q in adj[p]:
                        sj = prov_to_st[q]
                        ns = states[sj]
                        if sj != si and ns is not None and ns["a3"] == st["a3"]:
                            if req_same_reg:
                                same_reg = (st["region"] and ns["region"] == st["region"]) or (
                                    not st["region"] and st["geonunit"] == ns["geonunit"]
                                )
                                if not same_reg or len(ns["provs"]) + len(st["provs"]) > max_sz:
                                    continue
                            a, b = (p, q) if p < q else (q, p)
                            nbrs[sj] += edge_w[(a, b)]
                if not nbrs:
                    continue

                st_provs = st["provs"]
                st_reg = st["region"]
                st_geo = st["geonunit"]

                def score(sj: int) -> tuple:
                    ns = states[sj]
                    assert ns is not None
                    sz = len(ns["provs"]) + len(st_provs)
                    over = 10000 if sz > max_sz else 0
                    reg_b = -1000 if (st_reg and ns["region"] == st_reg) else 0
                    geo_b = -500 if (st_geo and ns["geonunit"] == st_geo) else 0
                    return (over, reg_b + geo_b + len(ns["provs"]) * 10, -nbrs[sj], sj)

                best = min(nbrs, key=score)
                target = states[best]
                assert target is not None
                for p in st["provs"]:
                    target["provs"].add(p)
                    prov_to_st[p] = best
                states[si] = None
                changed = True

    # 3. Group small (< 4) disconnected same-country island clusters cleanly
    def st_centroid(st: dict) -> tuple[float, float]:
        tot_px = sum(provs[p]["px"] for p in st["provs"])
        cx = sum(provs[p]["cx"] * provs[p]["px"] for p in st["provs"]) / tot_px
        cy = sum(provs[p]["cy"] * provs[p]["px"] for p in st["provs"]) / tot_px
        return cx, cy

    by_a3_st: dict[str, list[int]] = defaultdict(list)
    for si, st in enumerate(states):
        if st is not None:
            by_a3_st[st["a3"]].append(si)

    for _a3, sis in sorted(by_a3_st.items()):
        if len(sis) <= 1:
            continue
        small_pairs = [
            (si, s) for si in sis if (s := states[si]) is not None and len(s["provs"]) < SMALL_THRESHOLD
        ]
        small_pairs.sort(key=lambda item: (len(item[1]["provs"]), item[0]))
        for si, _ in small_pairs:
            st = states[si]
            if st is None or len(st["provs"]) >= SMALL_THRESHOLD:
                continue
            c1 = st_centroid(st)
            lcs1 = {land_comp[p] for p in st["provs"]}
            best = None
            best_sc = None
            for sj in sis:
                ns = states[sj]
                if sj == si or ns is None:
                    continue
                if len(ns["provs"]) + len(st["provs"]) > ISLAND_MAX_SIZE:
                    continue
                lcs2 = {land_comp[p] for p in ns["provs"]}
                if lcs1 & lcs2:
                    continue
                d = wrap_dist(c1, st_centroid(ns), w)
                max_d = 120.0 if (st["unit"] == ns["unit"] or (st["geonunit"] and st["geonunit"] == ns["geonunit"])) else 80.0
                if d > max_d:
                    continue
                unit_b = -200 if st["unit"] == ns["unit"] else 0
                reg_b = -100 if (st["region"] and st["region"] == ns["region"]) else 0
                sc = (unit_b + reg_b + d, len(ns["provs"]), sj)
                if best_sc is None or sc < best_sc:
                    best_sc = sc
                    best = sj
            if best is not None:
                target = states[best]
                assert target is not None
                for p in st["provs"]:
                    target["provs"].add(p)
                states[si] = None

    # 4. Finalize metadata, sort deterministically, assign IDs 1..N
    raw_states = [st for st in states if st is not None]
    prepared = []
    for st in raw_states:
        pset = st["provs"]
        assert len(pset) > 0
        tot_px = sum(provs[p]["px"] for p in pset)
        cx = sum(provs[p]["cx"] * provs[p]["px"] for p in pset) / tot_px
        cy = sum(provs[p]["cy"] * provs[p]["px"] for p in pset) / tot_px

        cont_px: Counter = Counter()
        unit_px: Counter = Counter()
        for p in pset:
            cont_px[provs[p]["continent"]] += provs[p]["px"]
            unit_px[provs[p]["unit"]] += provs[p]["px"]
        maj_cont = cont_px.most_common(1)[0][0]
        maj_unit = unit_px.most_common(1)[0][0]

        ne = ne_map.get((st["a3"], maj_unit), {})
        region = ne.get("region") or ne.get("geonunit") or st["region"] or st["geonunit"] or ""

        city_provs = sorted((p for p in pset if p in prov_city), key=lambda p: (-prov_city[p][0], p))
        top_city = prov_city[city_provs[0]][1] if city_provs else ""
        city_pop = sum(prov_city_sum[p] for p in pset)
        manpower = max(10000, int(city_pop * 0.5 + tot_px * 250))

        comps = connected_components(pset, adj)
        lcs = [land_comp[p] for p in pset]
        same_landmass_disconn = len(comps) > len(set(lcs))

        prepared.append(
            {
                "a3": st["a3"],
                "maj_unit": maj_unit,
                "top_city": top_city,
                "region": region,
                "continent": maj_cont,
                "continent_name": CONT_NAMES[maj_cont],
                "provinces": sorted(pset),
                "province_count": len(pset),
                "px": tot_px,
                "cx": round(cx, 2),
                "cy": round(cy, 2),
                "manpower": manpower,
                "city_pop": city_pop,
                "land_components": len(comps),
                "is_contiguous": len(comps) == 1,
                "same_landmass_disconnected": same_landmass_disconn,
            }
        )

    prepared.sort(key=lambda s: (s["continent"], s["a3"], s["cy"], s["cx"], s["provinces"][0]))

    # Assign unique deterministic names
    unit_counts = Counter((s["a3"], s["maj_unit"]) for s in prepared)
    used_names: Counter = Counter()
    final_states = []
    for idx, s in enumerate(prepared, start=1):
        base = s["maj_unit"]
        if unit_counts[(s["a3"], s["maj_unit"])] > 1 and s["top_city"]:
            cand = f"{base} - {s['top_city']}"
        else:
            cand = base
        used_names[(s["a3"], cand)] += 1
        if used_names[(s["a3"], cand)] > 1:
            name = f"{cand} {used_names[(s['a3'], cand)]}"
        else:
            name = cand

        final_states.append(
            {
                "id": idx,
                "name": name,
                "a3": s["a3"],
                "region": s["region"],
                "continent": s["continent"],
                "continent_name": s["continent_name"],
                "provinces": s["provinces"],
                "province_count": s["province_count"],
                "px": s["px"],
                "cx": s["cx"],
                "cy": s["cy"],
                "manpower": s["manpower"],
                "is_contiguous": s["is_contiguous"],
                "land_components": s["land_components"],
            }
        )

    # Verify 100% coverage & 0 empty states
    covered = []
    for st in final_states:
        assert st["province_count"] > 0
        covered.extend(st["provinces"])
    assert len(covered) == len(provs), f"Coverage mismatch: {len(covered)} != {len(provs)}"
    assert len(set(covered)) == len(provs), "Duplicate province assignment"

    out_json = {
        "w": w,
        "h": h,
        "total_states": len(final_states),
        "total_land_provinces": len(provs),
        "continents": CONT_NAMES,
        "states": final_states,
    }
    (OUT / "own-states.json").write_text(json.dumps(out_json, indent=2, ensure_ascii=False), encoding="utf-8")

    # 5. Render own-states.png
    u32_to_st: dict[int, int] = {}
    st_col: dict[int, tuple[int, int, int]] = {}
    for st in final_states:
        sid = st["id"]
        hsh = (sid * 2654435761) & 0xFFFFFF
        st_col[sid] = (75 + (hsh & 0x9F), 80 + ((hsh >> 8) & 0x9F), 70 + ((hsh >> 16) & 0x7F))
        for p in st["provinces"]:
            u32_to_st[u32_from_idx(p)] = sid

    n_pix = w * h
    px_sid = array.array("i", [0]) * n_pix
    for i in range(n_pix):
        u = arr[i]
        sid = u32_to_st.get(u)
        if sid is not None:
            px_sid[i] = sid
        elif u in u32_lakes:
            px_sid[i] = -1

    prev_bytes = bytearray(n_pix * 3)
    for i in range(n_pix):
        sv = px_sid[i]
        if sv > 0:
            r, g, b = st_col[sv]
        elif sv == -1:
            r, g, b = 65, 120, 200
        else:
            r, g, b = 18, 38, 72

        x = i % w
        if (x + 1 < w and px_sid[i + 1] != sv) or (i + w < n_pix and px_sid[i + w] != sv):
            if sv > 0 or (x + 1 < w and px_sid[i + 1] > 0) or (i + w < n_pix and px_sid[i + w] > 0):
                r //= 3
                g //= 3
                b //= 3

        bi = i * 3
        prev_bytes[bi] = r
        prev_bytes[bi + 1] = g
        prev_bytes[bi + 2] = b

    Image.frombytes("RGB", (w, h), bytes(prev_bytes)).save(OUT / "own-states.png")

    # 6. Write own-states-report.txt
    sizes = sorted(st["province_count"] for st in final_states)
    pxs = sorted(st["px"] for st in final_states)
    n_st = len(final_states)
    contig_cnt = sum(1 for st in final_states if st["is_contiguous"])
    multi_cnt = n_st - contig_cnt
    same_lm_disconn = sum(1 for s in prepared if s["same_landmass_disconnected"])

    lines = [
        "Own States Generation Report",
        "============================",
        f"Total states: {n_st}",
        f"Total land provinces covered: {len(covered)} / {len(provs)} (100.0%, 0 empty states, 0 duplicates)",
        "",
        "Provinces per state:",
        f"  min:    {sizes[0]}",
        f"  p10:    {sizes[int(0.1 * n_st)]}",
        f"  median: {sizes[n_st // 2]}",
        f"  mean:   {sum(sizes) / n_st:.2f}",
        f"  p90:    {sizes[int(0.9 * n_st)]}",
        f"  max:    {sizes[-1]}",
        f"  <4 provs: {sum(1 for x in sizes if x < 4)} (==1: {sum(1 for x in sizes if x == 1)})",
        "",
        "Pixel area (px) per state:",
        f"  min:    {pxs[0]}",
        f"  median: {pxs[n_st // 2]}",
        f"  max:    {pxs[-1]}",
        "",
        "Contiguity check:",
        f"  Strictly 1-component land-contiguous states: {contig_cnt} / {n_st} ({100.0 * contig_cnt / n_st:.1f}%)",
        f"  Multi-component island/archipelago states:   {multi_cnt} / {n_st}",
        f"  Same-landmass disconnected states:           {same_lm_disconn}",
        "",
        "Per-continent breakdown:",
    ]

    by_cont: dict[int, list[int]] = defaultdict(list)
    for st in final_states:
        by_cont[st["continent"]].append(st["province_count"])
    for cid in sorted(by_cont):
        cs = sorted(by_cont[cid])
        lines.append(
            f"  {CONT_NAMES[cid]:14s}: {len(cs):4d} states, {sum(cs):5d} provs "
            f"(min={cs[0]}, median={cs[len(cs)//2]}, max={cs[-1]})"
        )

    a3_counts = Counter(st["a3"] for st in final_states)
    lines.append("")
    lines.append("Top 15 countries (a3) by state count:")
    for a3, cnt in a3_counts.most_common(15):
        lines.append(f"  {a3}: {cnt}")

    lines.append("")
    lines.append(f"Elapsed: {time.time() - t0:.2f}s")

    (OUT / "own-states-report.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
