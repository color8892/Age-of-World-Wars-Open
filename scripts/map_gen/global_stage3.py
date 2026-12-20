"""Global map prototype stage 3: ids, prototype data copy, and content remaps.

Usage:
    python -I target/map-proto/tools/global_stage3.py

Reads `target/map-proto/out/global-stage2.json`, `global-stage2-prov.png`,
optional `global-terrain.json` (fallback: majority old terrain or 'plains'),
and `game-data/` (read-only).

Writes `target/map-proto/data-global/` (copy of `game-data/` without
`gfx/`, `music/`, `sound/`), plus `target/map-proto/out/global-stage3-report.txt`
and `target/map-proto/out/global-stage3-remap.json`.
"""
import json
import os
import re
import shutil
import time
from collections import Counter, defaultdict
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "game-data"
DST = ROOT / "target/map-proto/data-global"
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))
SKIP_DIRS = {"gfx", "music", "sound"}
PROV_KEYS = (
    r"province|controls_province|target_province|start_province|"
    r"reset_province_name|to_province|set_province_controller"
)


def ids_in(block: str) -> list[int]:
    """Province ids in a { } block, ignoring # comments."""
    return [int(t) for t in re.sub(r"#[^\n]*", "", block).split() if t.isdigit()]


def read(path: Path) -> str:
    return path.read_bytes().decode("utf-8", errors="surrogateescape")


def write(path: Path, text: str) -> None:
    path.write_bytes(text.encode("utf-8", errors="surrogateescape"))


def find_matching_brace(text: str, open_pos: int) -> int:
    """Return index of matching '}' for '{' at open_pos, ignoring # comments and strings."""
    depth = 0
    i = open_pos
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "#":
            nl = text.find("\n", i)
            i = n if nl < 0 else nl + 1
            continue
        if ch == '"':
            i += 1
            while i < n and text[i] != '"':
                if text[i] == "\\":
                    i += 1
                i += 1
            i += 1
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def merge_prov_building_bodies(body_a: str, body_b: str) -> str:
    """Merge two province building block bodies, taking max for duplicate numeric building keys."""
    kv_re = re.compile(r"^([ \t]*)([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(\d+)\b(.*)$")
    lines_a = body_a.splitlines()
    vals: dict[str, int] = {}
    for line in lines_a:
        m = kv_re.match(line.strip())
        if m:
            vals[m[2]] = int(m[3])
    extra = []
    for line in body_b.splitlines():
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        m = kv_re.match(s)
        if m:
            k, v = m[2], int(m[3])
            if k in vals:
                if v > vals[k]:
                    vals[k] = v
            else:
                vals[k] = v
                extra.append(line)
        elif s not in body_a:
            extra.append(line)
    out_lines = []
    for line in lines_a:
        m = kv_re.match(line.strip())
        if m and m[2] in vals:
            indent = line[: len(line) - len(line.lstrip(" 	"))]
            out_lines.append(f"{indent}{m[2]} = {vals[m[2]]}{m[4]}")
        else:
            out_lines.append(line)
    if extra:
        while out_lines and not out_lines[-1].strip():
            out_lines.pop()
        out_lines.extend(extra)
        out_lines.append("\t\t\t")
    return "\n".join(out_lines)


def remap_buildings_in_state(text, dropped_set, remap, state_new, coastal_new, centre):
    """Scope building province key remapping to buildings = { ... } blocks and merge duplicates."""
    moved_naval = merged_bkeys = 0
    out = []
    pos = 0
    for bm in re.finditer(r"\bbuildings\s*=\s*\{", text):
        if bm.start() < pos:
            continue
        open_pos = bm.end() - 1
        close_pos = find_matching_brace(text, open_pos)
        if close_pos < 0:
            continue
        out.append(text[pos : open_pos + 1])
        blk = text[open_pos + 1 : close_pos]
        items = []
        seen_idx = {}
        bpos = 0
        i = 0
        bn = len(blk)
        depth = 0
        while i < bn:
            ch = blk[i]
            if ch == "#":
                nl = blk.find("\n", i)
                i = bn if nl < 0 else nl + 1
                continue
            if ch == '"':
                i += 1
                while i < bn and blk[i] != '"':
                    if blk[i] == "\\":
                        i += 1
                    i += 1
                i += 1
                continue
            if ch == "{":
                depth += 1
                i += 1
                continue
            if ch == "}":
                depth -= 1
                i += 1
                continue
            if depth == 0:
                pm = re.match(r"(?<![\d.])(\d+)(\s*=\s*\{)", blk[i:])
                if pm:
                    if i > bpos:
                        items.append(["raw", None, blk[bpos:i], ""])
                    sub_open = i + pm.end() - 1
                    sub_close = find_matching_brace(blk, sub_open)
                    if sub_close < 0:
                        i += pm.end()
                        continue
                    o = int(pm[1])
                    body = blk[sub_open + 1 : sub_close]
                    nid = remap[o] if o in dropped_set else o
                    if o in dropped_set and "naval_base" in body and nid not in coastal_new:
                        cands = [q for q in state_new if q in coastal_new]
                        if cands:
                            cx, cy = centre[nid]
                            nid = min(
                                cands,
                                key=lambda q: ((centre[q][0] - cx) ** 2 + (centre[q][1] - cy) ** 2, q),
                            )
                            moved_naval += 1
                    if nid in seen_idx:
                        merged_bkeys += 1
                        prev = items[seen_idx[nid]]
                        prev[2] = merge_prov_building_bodies(prev[2], body)
                    else:
                        seen_idx[nid] = len(items)
                        items.append(["prov", nid, body, pm[2]])
                    i = sub_close + 1
                    bpos = i
                    continue
            i += 1
        if bpos < bn:
            items.append(["raw", None, blk[bpos:], ""])
        rebuilt = [body if kind == "raw" else f"{nid}{eq}{body}}}" for kind, nid, body, eq in items]
        out.append("".join(rebuilt))
        pos = close_pos
    out.append(text[pos:])
    return "".join(out), moved_naval, merged_bkeys


def load_external_terrain() -> dict[int, str]:
    """Load global-terrain.json if present; return {province_idx: terrain_token}."""
    tpath = OUT / "global-terrain.json"
    if not tpath.exists():
        return {}
    data = json.loads(tpath.read_text(encoding="utf-8"))
    if isinstance(data, dict):
        for key in ("terrain", "provinces"):
            if key in data and isinstance(data[key], dict):
                data = data[key]
                break
    res = {}
    if isinstance(data, dict):
        for k, v in data.items():
            if str(k).isdigit():
                res[int(k)] = v if isinstance(v, str) else v.get("terrain", "plains")
    return res


def main():
    t0 = time.time()
    report = []
    s2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    w, h, provinces = s2["w"], s2["h"], s2["provinces"]
    n = w * h
    ext_terrain = load_external_terrain()
    terrain_source = "global-terrain.json" if ext_terrain else "fallback (majority old terrain / plains)"
    print(f"Loaded global-stage2.json ({len(provinces)} provinces); terrain source: {terrain_source}")

    # 1. Decode signed 24-bit prov raster
    prov_raw = Image.open(OUT / s2["prov_file"]).convert("RGB").tobytes()
    pmv = memoryview(prov_raw)
    prov = [0] * n
    for i in range(n):
        bi = i * 3
        prov[i] = ((pmv[bi] << 16) | (pmv[bi + 1] << 8) | pmv[bi + 2]) - 0x800000

    # 2. Load original definition.csv and provinces.bmp
    rows, colour_of, kind_of, terrain_of, cont_of = {}, {}, {}, {}, {}
    for line in read(SRC / "map/definition.csv").splitlines():
        f = line.split(";")
        if len(f) >= 8 and f[0].strip().isdigit():
            pid = int(f[0])
            rows[pid] = f
            colour_of[pid] = (int(f[1]), int(f[2]), int(f[3]))
            kind_of[pid] = f[4].strip()
            terrain_of[pid] = f[6].strip()
            cont_of[pid] = f[7].strip()
    max_id = max(rows)
    dropped = sorted(p for p, k in kind_of.items() if p > 0 and k in ("land", "lake"))
    dropped_set = set(dropped)

    pid_lut = [0] * (1 << 24)
    for pid, (r, g, b) in colour_of.items():
        pid_lut[(r << 16) | (g << 8) | b] = pid

    old_raw = Image.open(SRC / "map/provinces.bmp").convert("RGB").tobytes()
    omv = memoryview(old_raw)
    old = [0] * n
    sx, sy, cnt = Counter(), Counter(), Counter()
    old_overlap: dict[int, Counter] = defaultdict(Counter)
    for i in range(n):
        bi = i * 3
        o = pid_lut[(omv[bi] << 16) | (omv[bi + 1] << 8) | omv[bi + 2]]
        old[i] = o
        if o:
            sx[o] += i % w
            sy[o] += i // w
            cnt[o] += 1
        pv = prov[i]
        if pv > 0 and kind_of.get(o) in ("land", "lake"):
            old_overlap[pv][o] += 1

    # 3. Assign new ids and unique RGB colours
    new_id = {p["idx"]: max_id + p["idx"] for p in provinces}
    used_cols = set(colour_of.values()) | {(0, 0, 0)}
    colours: dict[int, tuple[int, int, int]] = {}
    seq = 0
    for p in provinces:
        while True:
            seq += 1
            c = ((seq * 97) % 251 + 3, (seq * 57) % 241 + 7, (seq * 31) % 239 + 11)
            if c not in used_cols:
                used_cols.add(c)
                colours[p["idx"]] = c
                break

    final = [new_id[prov[i]] if prov[i] > 0 else -prov[i] for i in range(n)]

    # 4. Load original states and strategic regions
    state_of, state_files, state_owner = {}, {}, {}
    for path in sorted((SRC / "history/states").glob("*.txt")):
        text = read(path)
        sid = int(re.search(r"\bid\s*=\s*(\d+)", text)[1])
        state_files[sid] = path
        own = re.search(r"\bowner\s*=\s*([A-Z0-9]{3})", text)
        if own:
            state_owner[sid] = own[1]
        blk = re.search(r"\bprovinces\s*=\s*\{([^}]*)\}", text)
        for tok in (ids_in(blk[1]) if blk else []):
            state_of[tok] = sid

    region_of, region_files = {}, {}
    for path in sorted((SRC / "map/strategicregions").glob("*.txt")):
        text = read(path)
        rid = int(re.search(r"\bid\s*=\s*(\d+)", text)[1])
        region_files[rid] = path
        blk = re.search(r"\bprovinces\s*=\s*\{([^}]*)\}", text)
        for tok in (ids_in(blk[1]) if blk else []):
            region_of[tok] = rid

    # 5. Per new province: state, region, terrain, continent
    info = {}
    for p in provinces:
        idx = p["idx"]
        terr = Counter()
        st = Counter()
        reg = Counter()
        for o, c in old_overlap[idx].items():
            if kind_of.get(o) == "land":
                terr[terrain_of[o]] += c
                if o in state_of:
                    st[state_of[o]] += c
            if o in region_of:
                reg[region_of[o]] += c
        if p["kind"] == "lake":
            t_val = "lakes"
        elif idx in ext_terrain:
            t_val = ext_terrain[idx]
        elif terr:
            t_val = terr.most_common(1)[0][0]
        else:
            t_val = "plains"
        info[idx] = {
            "terrain": t_val,
            "continent": str(p["continent"]),
            "state": st.most_common(1)[0][0] if st else None,
            "region": reg.most_common(1)[0][0] if reg else None,
        }

    land_with_state = [q for q in provinces if q["kind"] == "land" and info[q["idx"]]["state"] is not None]
    land_with_reg = [q for q in provinces if q["kind"] == "land" and info[q["idx"]]["region"] is not None]

    for p in provinces:
        idx = p["idx"]
        cx, cy = p["cx"], p["cy"]
        if p["kind"] == "land" and info[idx]["state"] is None:
            best = min(land_with_state, key=lambda q: ((q["cx"] - cx) ** 2 + (q["cy"] - cy) ** 2, q["idx"]))
            info[idx]["state"] = info[best["idx"]]["state"]
        if info[idx]["region"] is None:
            best = min(land_with_reg, key=lambda q: ((q["cx"] - cx) ** 2 + (q["cy"] - cy) ** 2, q["idx"]))
            info[idx]["region"] = info[best["idx"]]["region"]

    # 6. Old -> new province map (old centroid; nearest new land if it fell into water)
    land_provs = [p for p in provinces if p["kind"] == "land"]
    # Spatial grid index (64x64 px cells) for fast nearest-land lookup
    CELL = 64
    grid: dict[tuple[int, int], list[dict]] = defaultdict(list)
    for q in land_provs:
        grid[(int(q["cx"]) // CELL, int(q["cy"]) // CELL)].append(q)

    def nearest_land(fx: float, fy: float) -> dict:
        gx, gy = int(fx) // CELL, int(fy) // CELL
        for r in range(0, 90):
            cands: list[dict] = []
            for dx in range(-r, r + 1):
                for dy in (-r, r) if r else (0,):
                    cands.extend(grid.get((gx + dx, gy + dy), ()))
            if r > 0:
                for dy in range(-r + 1, r):
                    cands.extend(grid.get((gx - r, gy + dy), ()))
                    cands.extend(grid.get((gx + r, gy + dy), ()))
            if cands:
                return min(cands, key=lambda q: ((q["cx"] - fx) ** 2 + (q["cy"] - fy) ** 2, q["idx"]))
        return min(land_provs, key=lambda q: ((q["cx"] - fx) ** 2 + (q["cy"] - fy) ** 2, q["idx"]))

    remap = {}
    for o in dropped:
        if cnt[o] > 0:
            cx, cy = int(sx[o] / cnt[o]), int(sy[o] / cnt[o])
            v = prov[cy * w + cx]
            if v > 0 and provinces[v - 1]["kind"] == "land":
                remap[o] = new_id[v]
            else:
                remap[o] = new_id[nearest_land(cx, cy)["idx"]]
        else:
            remap[o] = new_id[land_provs[0]["idx"]]

    # Ensure every original state keeps at least 1 province
    members: dict[int, list[int]] = defaultdict(list)
    for p in land_provs:
        members[info[p["idx"]]["state"]].append(p["idx"])
    for sid in sorted(state_files):
        if not members[sid]:
            old_provs = [q for q in dropped if state_of.get(q) == sid]
            if not old_provs:
                continue
            biggest = max(old_provs, key=lambda q: (cnt[q], -q))
            ref_idx = remap[biggest] - max_id
            rx, ry = provinces[ref_idx - 1]["cx"], provinces[ref_idx - 1]["cy"]
            if len(members[info[ref_idx]["state"]]) > 1:
                pick = provinces[ref_idx - 1]
            else:
                pick = min(
                    (q for q in land_provs if len(members[info[q["idx"]]["state"]]) > 1),
                    key=lambda q: ((q["cx"] - rx) ** 2 + (q["cy"] - ry) ** 2, q["idx"]),
                )
            idx = pick["idx"]
            donor = info[idx]["state"]
            members[donor].remove(idx)
            members[sid].append(idx)
            info[idx]["state"] = sid
    empty_states = sorted(sid for sid in state_files if not members[sid])

    # 7. Coastal flags (4-neighbour with horizontal wrap)
    sea_ids = {p for p, k in kind_of.items() if k == "sea"}
    touches_sea = set()
    for i in range(n):
        a = final[i]
        x = i % w
        right = i + 1 if x + 1 < w else i - w + 1
        for j in (right, i + w if i + w < n else -1):
            if j >= 0:
                b = final[j]
                if a != b:
                    if b in sea_ids:
                        touches_sea.add(a)
                    if a in sea_ids:
                        touches_sea.add(b)

    # 8. Copy data tree (once)
    if not DST.exists():
        t_cp = time.time()
        shutil.copytree(SRC, DST, ignore=lambda d, names: [x for x in names if Path(d) == SRC and x in SKIP_DIRS])
        print(f"Copied game-data -> data-global in {time.time() - t_cp:.2f}s")

    # 9. Write provinces.bmp
    rgb_bytes = bytearray(n * 3)
    final_col_lut = {pid: colour_of[pid] for pid in sea_ids}
    for p in provinces:
        final_col_lut[new_id[p["idx"]]] = colours[p["idx"]]
    black = 0
    for i in range(n):
        r, g, b = final_col_lut[final[i]]
        if r == 0 and g == 0 and b == 0:
            black += 1
        bi = i * 3
        rgb_bytes[bi] = r
        rgb_bytes[bi + 1] = g
        rgb_bytes[bi + 2] = b
    Image.frombytes("RGB", (w, h), bytes(rgb_bytes)).save(DST / "map/provinces.bmp", "BMP")

    # 9b. Copy global-rivers.bmp when present
    rivers_src = OUT / "global-rivers.bmp"
    if rivers_src.exists():
        shutil.copy2(rivers_src, DST / "map/rivers.bmp")
        rivers_source = str(rivers_src.name)
    else:
        rivers_source = "game-data/map/rivers.bmp (fallback)"

    # 10. Write definition.csv (keep id 0 + sea provinces, append new land/lake provinces)
    out_rows = []
    for pid in sorted(rows):
        if pid in dropped_set:
            continue
        out_rows.append(";".join(rows[pid]))
    for p in provinces:
        nid = new_id[p["idx"]]
        r, g, b = colours[p["idx"]]
        coastal = "true" if (p["kind"] == "land" and nid in touches_sea) else "false"
        out_rows.append(
            f"{nid};{r};{g};{b};{p['kind']};{coastal};{info[p['idx']]['terrain']};{info[p['idx']]['continent']}"
        )
    write(DST / "map/definition.csv", "\n".join(out_rows) + "\n")

    # 11. Strategic regions
    add_region: dict[int, list[int]] = defaultdict(list)
    for p in provinces:
        add_region[info[p["idx"]]["region"]].append(new_id[p["idx"]])
    reg_seen: dict[int, int] = Counter()
    for rid, path in region_files.items():
        text = read(path)
        m = re.search(r"(\bprovinces\s*=\s*\{)([^}]*)(\})", text)
        if not m:
            continue
        kept = [t for t in ids_in(m[2]) if t not in dropped_set]
        new_list = add_region.get(rid, [])
        all_ids = kept + new_list
        for x in all_ids:
            reg_seen[x] += 1
        ids_str = [str(t) for t in all_ids]
        text = text[: m.start(2)] + "\n\t\t" + " ".join(ids_str) + " \n\t" + text[m.end(2) :]
        write(DST / "map/strategicregions" / path.name, text)

    # 12. States: provinces, victory points, building keys
    coastal_new = {new_id[p["idx"]] for p in land_provs if new_id[p["idx"]] in touches_sea}
    centre = {new_id[p["idx"]]: (p["cx"], p["cy"]) for p in provinces}
    by_state = {sid: sorted(new_id[i] for i in idxs) for sid, idxs in members.items()}
    moved_naval = dup_keys = 0
    state_seen: dict[int, int] = Counter()
    for sid in sorted(state_files):
        path = state_files[sid]
        text = read(path)
        m = re.search(r"(\bprovinces\s*=\s*\{)([^}]*)(\})", text)
        if m:
            ids = [str(x) for x in by_state.get(sid, [])]
            for x in by_state.get(sid, []):
                state_seen[x] += 1
            text = text[: m.start(2)] + "\n\t\t" + " ".join(ids) + "\n\t" + text[m.end(2) :]

        def vp(mm):
            toks = re.sub(r"#[^\n]*", "", mm[2]).split()
            pairs = [(remap.get(int(a), int(a)), b) for a, b in zip(toks[::2], toks[1::2]) if a.isdigit()]
            return mm[1] + "\n" + "".join(f"\t\t\t{a} {b}\n" for a, b in pairs) + "\t\t}"

        text = re.sub(r"(\bvictory_points\s*=\s*\{)([^}]*)\}", vp, text)
        state_new = set(by_state.get(sid, []))
        text, mn, mk = remap_buildings_in_state(text, dropped_set, remap, state_new, coastal_new, centre)
        moved_naval += mn
        dup_keys += mk
        write(DST / "history/states" / path.name, text)

    # 13. Railways & supply nodes
    rail_out, rail_drop = [], 0
    for line in read(SRC / "map/railways.txt").splitlines():
        t = line.split()
        if len(t) < 3:
            rail_out.append(line)
            continue
        seq_ids = []
        for tok in t[2:]:
            v = remap.get(int(tok), int(tok))
            if not seq_ids or seq_ids[-1] != v:
                seq_ids.append(v)
        if len(seq_ids) < 2:
            rail_drop += 1
            continue
        rail_out.append(f"{t[0]} {len(seq_ids)} " + " ".join(map(str, seq_ids)) + " ")
    write(DST / "map/railways.txt", "\n".join(rail_out) + "\n")

    nodes, seen_nodes = [], set()
    for line in read(SRC / "map/supply_nodes.txt").splitlines():
        t = line.split()
        if len(t) == 2:
            v = remap.get(int(t[1]), int(t[1]))
            if v in seen_nodes:
                continue
            seen_nodes.add(v)
            nodes.append(f"{t[0]} {v}")
        else:
            nodes.append(line)
    write(DST / "map/supply_nodes.txt", "\n".join(nodes) + "\n")

    # 14. adjacencies.csv & adjacency_rules.txt
    adj_out, adj_drop = [], 0
    for k, line in enumerate(read(SRC / "map/adjacencies.csv").splitlines()):
        f = line.split(";")
        if k and len(f) > 2 and f[0].lstrip("-").isdigit() and int(f[0]) >= 0:
            a, b = remap.get(int(f[0]), int(f[0])), remap.get(int(f[1]), int(f[1]))
            if a == b:
                adj_drop += 1
                continue
            f[0], f[1] = str(a), str(b)
            if f[3].lstrip("-").isdigit() and int(f[3]) in dropped_set:
                f[3] = str(remap[int(f[3])])
        adj_out.append(";".join(f))
    write(DST / "map/adjacencies.csv", "\n".join(adj_out) + "\n")

    adj_rules_hits = 0
    adj_rules_text = read(SRC / "map/adjacency_rules.txt")

    def remap_req_provs(mm):
        nonlocal adj_rules_hits
        out_ids, seen_r = [], set()
        for tok in mm[2].split():
            if tok.isdigit():
                o = int(tok)
                v = remap.get(o, o)
                if v != o:
                    adj_rules_hits += 1
                if v not in seen_r:
                    seen_r.add(v)
                    out_ids.append(str(v))
            else:
                out_ids.append(tok)
        return f"{mm[1]} " + " ".join(out_ids) + f" {mm[3]}"

    adj_rules_text = re.sub(r"(\brequired_provinces\s*=\s*\{)([^}]*)(\})", remap_req_provs, adj_rules_text)

    def remap_icon(mm):
        nonlocal adj_rules_hits
        o = int(mm[2])
        if o in dropped_set:
            adj_rules_hits += 1
            return f"{mm[1]}{remap[o]}"
        return mm[0]

    adj_rules_text = re.sub(r"(\bicon\s*=\s*)(\d+)\b", remap_icon, adj_rules_text)
    write(DST / "map/adjacency_rules.txt", adj_rules_text)

    # 15. map/buildings.txt: snap out-of-land buildings to nearest land pixel of same state
    land_new_ids = {new_id[p["idx"]] for p in land_provs}
    state_land_pts: dict[int, list[tuple[int, int]]] = defaultdict(list)
    for i in range(n):
        if prov[i] > 0 and provinces[prov[i] - 1]["kind"] == "land":
            x, y = i % w, i // w
            if (x + y) & 1 == 0:  # subsample 50% for memory/speed
                state_land_pts[info[prov[i]]["state"]].append((x, y))
    # Fallback for any tiny 1-px state missed by checkerboard
    for i in range(n):
        if prov[i] > 0 and provinces[prov[i] - 1]["kind"] == "land":
            sid_p = info[prov[i]]["state"]
            if not state_land_pts[sid_p]:
                state_land_pts[sid_p].append((i % w, i // w))

    bld_snapped = 0
    bld_out = []
    for line in read(SRC / "map/buildings.txt").splitlines():
        f = line.split(";")
        if len(f) >= 7 and f[0].isdigit():
            sid_b = int(f[0])
            btype = f[1].strip()
            if btype != "floating_harbor" and f[6].strip() == "0" and state_land_pts.get(sid_b):
                bx = float(f[2])
                bz = float(f[4])
                xi = max(0, min(w - 1, int(bx)))
                yi = max(0, min(h - 1, h - 1 - int(bz)))
                fid = final[yi * w + xi]
                if fid not in land_new_ids:
                    nx, ny = min(
                        state_land_pts[sid_b],
                        key=lambda pt: ((pt[0] - bx) ** 2 + (pt[1] - (h - 1 - bz)) ** 2, pt[1], pt[0]),
                    )
                    f[2] = f"{nx:.2f}"
                    f[4] = f"{(h - 1 - ny):.2f}"
                    bld_snapped += 1
                    line = ";".join(f)
        bld_out.append(line)
    write(DST / "map/buildings.txt", "\n".join(bld_out) + "\n")

    # 16. Province references in common/, events/, history/ (excluding history/states)
    pat = re.compile(
        rf"\b({PROV_KEYS})(\s*=\s*)(\d+)\b|\b((?:set_province_name|province)\s*=\s*\{{\s*id\s*=\s*)(\d+)"
    )
    loc = re.compile(r"\b(location\s*=\s*)(\d+)\b")
    ref_hits = Counter()
    oob_owner_fixed = 0
    land_by_owner = defaultdict(list)
    for p in land_provs:
        own = state_owner.get(info[p["idx"]]["state"])
        if own:
            land_by_owner[own].append(p)

    for base in ("common", "events", "history"):
        for path in sorted((DST / base).rglob("*.txt")):
            rel = path.relative_to(DST)
            if rel.parts[:2] == ("history", "states"):
                continue
            text = read(path)

            def sub(mm):
                if mm[3] is not None:
                    o = int(mm[3])
                    if o in dropped_set:
                        ref_hits[mm[1]] += 1
                        return f"{mm[1]}{mm[2]}{remap[o]}"
                else:
                    o = int(mm[5])
                    if o in dropped_set:
                        ref_hits["{ id }"] += 1
                        return f"{mm[4]}{remap[o]}"
                return mm[0]

            new = pat.sub(sub, text)
            if rel.parts[:2] == ("history", "units"):
                def lsub(mm):
                    nonlocal oob_owner_fixed
                    o = int(mm[2])
                    if o in dropped_set:
                        ref_hits["location"] += 1
                        nid = remap[o]
                        old_own = state_owner.get(state_of.get(o))
                        new_own = state_owner.get(info[nid - max_id]["state"])
                        if old_own and new_own != old_own and land_by_owner.get(old_own):
                            fx = sx[o] / cnt[o] if cnt[o] else 0.0
                            fy = sy[o] / cnt[o] if cnt[o] else 0.0
                            q = min(
                                land_by_owner[old_own],
                                key=lambda p: ((p["cx"] - fx) ** 2 + (p["cy"] - fy) ** 2, p["idx"]),
                            )
                            nid = new_id[q["idx"]]
                            oob_owner_fixed += 1
                        return f"{mm[1]}{nid}"
                    return mm[0]

                new = loc.sub(lsub, new)
            if new != text:
                write(path, new)

    # 17. Structural verification
    sea_missing_reg = sorted(s for s in sea_ids if reg_seen[s] == 0)
    land_bad_state = sum(1 for nid in land_new_ids if state_seen[nid] != 1)
    land_bad_reg = sum(1 for nid in land_new_ids if reg_seen[nid] != 1)

    terr_counts = Counter(info[p["idx"]]["terrain"] for p in land_provs)
    report += [
        f"terrain source: {terrain_source}; rivers source: {rivers_source} (elapsed {time.time() - t0:.2f}s)",
        "land terrain counts: " + ", ".join(f"{k} {v}" for k, v in terr_counts.most_common()),
        f"original max id {max_id}; dropped old land/lake ids {len(dropped)}; new provinces {len(provinces)} "
        f"(ids {max_id + 1}..{max_id + len(provinces)})",
        f"black (0,0,0) pixels in provinces.bmp: {black} (must be 0)",
        f"states total {len(state_files)}; empty states: {len(empty_states)} {empty_states[:10]}",
        f"structural check: sea missing region={len(sea_missing_reg)}, land not in 1 state={land_bad_state}, land not in 1 region={land_bad_reg}",
        f"naval bases moved {moved_naval}; duplicate building keys merged {dup_keys}",
        f"railways dropped {rail_drop}; adjacencies dropped {adj_drop}; "
        f"adjacency_rules refs {adj_rules_hits}; buildings.txt coords snapped {bld_snapped}",
        f"OOB location owner-fixed {oob_owner_fixed}; content refs remapped: "
        + ", ".join(f"{k} {v}" for k, v in ref_hits.most_common()),
        f"coastal new land provinces {len(coastal_new)}",
    ]
    (OUT / "global-stage3-report.txt").write_text("\n".join(report) + "\n", encoding="utf-8")
    (OUT / "global-stage3-remap.json").write_text(
        json.dumps({"remap": remap, "new_ids": {str(p["idx"]): new_id[p["idx"]] for p in provinces}}),
        encoding="utf-8",
    )
    print("\n".join(report))


if __name__ == "__main__":
    main()
