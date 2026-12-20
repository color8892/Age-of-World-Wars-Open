#!/usr/bin/env python3
"""Audit railway and supply-node connectivity on target/map-proto/data-global."""

import os
from collections import Counter, defaultdict, deque
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
PROTO = ROOT / "target" / "map-proto"
DATA = PROTO / "data-global"
OUT = Path(os.environ.get("AOWW_MAP_OUT", PROTO / "out"))


def load_definitions(path: Path):
    rgb_to_id = {}
    provs = {}
    with path.open("r", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(";")
            if len(parts) < 8:
                continue
            pid = int(parts[0])
            r, g, b = int(parts[1]), int(parts[2]), int(parts[3])
            ptype = parts[4].strip()
            coastal = parts[5].strip().lower() == "true"
            terrain = parts[6].strip()
            continent = int(parts[7])
            rgb_to_id[(r, g, b)] = pid
            provs[pid] = {
                "id": pid,
                "type": ptype,
                "coastal": coastal,
                "terrain": terrain,
                "continent": continent,
            }
    return rgb_to_id, provs


def scan_provinces_bmp(bmp_path: Path, rgb_to_id: dict, provs: dict):
    img = Image.open(bmp_path).convert("RGB")
    w, h = img.size
    raw = img.tobytes()

    # Map each pixel to province ID
    grid = [0] * (w * h)
    px_count: Counter[int] = Counter()
    sum_x: defaultdict[int, int] = defaultdict(int)
    sum_y: defaultdict[int, int] = defaultdict(int)
    unknown_rgb = 0

    for i in range(w * h):
        off = i * 3
        rgb = (raw[off], raw[off + 1], raw[off + 2])
        pid = rgb_to_id.get(rgb, 0)
        if pid == 0 and rgb != (0, 0, 0):
            unknown_rgb += 1
        grid[i] = pid
        if pid != 0:
            px_count[pid] += 1
            x = i % w
            y = i // w
            sum_x[pid] += x
            sum_y[pid] += y

    land_adj = defaultdict(set)
    coastal_from_bmp = set()

    for y in range(h):
        row_off = y * w
        for x in range(w):
            p = grid[row_off + x]
            if p == 0:
                continue
            p_type = provs.get(p, {}).get("type")
            # Right neighbor (with horizontal wrap)
            nx = (x + 1) % w
            q = grid[row_off + nx]
            if q != p and q != 0:
                q_type = provs.get(q, {}).get("type")
                if p_type == "land" and q_type == "land":
                    land_adj[p].add(q)
                    land_adj[q].add(p)
                elif p_type == "land" and q_type == "sea":
                    coastal_from_bmp.add(p)
                elif q_type == "land" and p_type == "sea":
                    coastal_from_bmp.add(q)
            # Down neighbor
            if y + 1 < h:
                q = grid[(y + 1) * w + x]
                if q != p and q != 0:
                    q_type = provs.get(q, {}).get("type")
                    if p_type == "land" and q_type == "land":
                        land_adj[p].add(q)
                        land_adj[q].add(p)
                    elif p_type == "land" and q_type == "sea":
                        coastal_from_bmp.add(p)
                    elif q_type == "land" and p_type == "sea":
                        coastal_from_bmp.add(q)

    centroids = {}
    for pid, cnt in px_count.items():
        centroids[pid] = (sum_x[pid] / cnt, sum_y[pid] / cnt)

    return w, h, px_count, centroids, land_adj, coastal_from_bmp, unknown_rgb


def load_adjacencies(path: Path, provs: dict, land_adj: dict):
    crossings = 0
    impassable = 0
    bad_refs = 0
    with path.open("r", encoding="utf-8", errors="replace") as f:
        for idx, line in enumerate(f):
            line = line.strip()
            if idx == 0 or not line or line.startswith("#"):
                continue
            parts = line.split(";")
            if len(parts) < 3:
                continue
            try:
                a = int(parts[0])
                b = int(parts[1])
            except ValueError:
                continue
            if a < 0 or b < 0:
                continue
            atype = parts[2].strip().lower()
            if a not in provs or b not in provs:
                bad_refs += 1
                continue
            if atype == "impassable":
                land_adj[a].discard(b)
                land_adj[b].discard(a)
                impassable += 1
            else:
                if provs[a]["type"] == "land" and provs[b]["type"] == "land":
                    land_adj[a].add(b)
                    land_adj[b].add(a)
                    crossings += 1
    return crossings, impassable, bad_refs


def load_railways(path: Path, provs: dict, land_adj: dict):
    lines_count = 0
    rail_adj = defaultdict(set)
    rail_valid_adj = defaultdict(set)
    total_hops = 0
    valid_hops = 0
    broken_hops = []
    non_land_refs = 0
    rail_provs = set()

    with path.open("r", encoding="utf-8", errors="replace") as f:
        for line in f:
            toks = line.strip().split()
            if len(toks) < 3:
                continue
            lines_count += 1
            seq = [int(t) for t in toks[2:]]
            for p in seq:
                if provs.get(p, {}).get("type") != "land":
                    non_land_refs += 1
                else:
                    rail_provs.add(p)
            for i in range(len(seq) - 1):
                u, v = seq[i], seq[i + 1]
                if u == v:
                    continue
                total_hops += 1
                rail_adj[u].add(v)
                rail_adj[v].add(u)
                if v in land_adj.get(u, ()):
                    valid_hops += 1
                    rail_valid_adj[u].add(v)
                    rail_valid_adj[v].add(u)
                else:
                    broken_hops.append((u, v))
    return {
        "lines": lines_count,
        "rail_provs": rail_provs,
        "rail_adj": rail_adj,
        "rail_valid_adj": rail_valid_adj,
        "total_hops": total_hops,
        "valid_hops": valid_hops,
        "broken_hops": broken_hops,
        "non_land_refs": non_land_refs,
    }


def load_supply_nodes(path: Path, provs: dict):
    nodes = set()
    non_land = []
    with path.open("r", encoding="utf-8", errors="replace") as f:
        for line in f:
            toks = line.strip().split()
            if len(toks) != 2:
                continue
            pid = int(toks[1])
            if provs.get(pid, {}).get("type") == "land":
                nodes.add(pid)
            else:
                non_land.append(pid)
    return nodes, non_land


def load_state_owners_and_naval_bases(states_dir: Path, provs: dict):
    import re
    nb_provs: dict[int, int] = {}
    prov_owner = {}
    owner_pat = re.compile(r"\bowner\s*=\s*([A-Z0-9]{3})\b")
    provs_pat = re.compile(r"provinces\s*=\s*\{([^}]*)\}", re.S)
    nb_pat = re.compile(r"(\d+)\s*=\s*\{\s*[^}]*?naval_base\s*=\s*(\d+)", re.S)
    for p in sorted(states_dir.glob("*.txt")):
        txt = p.read_text(encoding="utf-8", errors="replace")
        om = owner_pat.search(txt)
        owner = om.group(1) if om else "???"
        pm = provs_pat.search(txt)
        if pm:
            for tok in pm.group(1).split():
                if tok.isdigit():
                    prov_owner[int(tok)] = owner
        for m in nb_pat.finditer(txt):
            pid = int(m.group(1))
            lvl = int(m.group(2))
            if pid in provs:
                nb_provs[pid] = max(nb_provs.get(pid, 0), lvl)
    return prov_owner, nb_provs


def connected_components(nodes, adj):
    seen = set()
    comps = []
    for n in nodes:
        if n in seen:
            continue
        q = deque([n])
        seen.add(n)
        comp = []
        while q:
            u = q.popleft()
            comp.append(u)
            for v in adj.get(u, ()):
                if v in nodes and v not in seen:
                    seen.add(v)
                    q.append(v)
        comps.append(comp)
    comps.sort(key=len, reverse=True)
    return comps


def bfs_distances(sources, adj, valid_nodes):
    dist = {}
    q = deque()
    for s in sources:
        if s in valid_nodes:
            dist[s] = 0
            q.append(s)
    while q:
        u = q.popleft()
        d = dist[u] + 1
        for v in adj.get(u, ()):
            if v in valid_nodes and v not in dist:
                dist[v] = d
                q.append(v)
    return dist


def main():
    import argparse
    parser = argparse.ArgumentParser(description="Audit railway and supply-node connectivity.")
    parser.add_argument("--data", type=Path, default=DATA, help="Target map data directory")
    args = parser.parse_args()
    data_dir = args.data

    rgb_to_id, provs = load_definitions(data_dir / "map/definition.csv")
    land_ids = {pid for pid, p in provs.items() if p["type"] == "land"}
    sea_ids = {pid for pid, p in provs.items() if p["type"] == "sea"}
    lake_ids = {pid for pid, p in provs.items() if p["type"] == "lake"}

    w, h, px_count, centroids, land_adj, coastal_bmp, unknown_rgb = scan_provinces_bmp(
        data_dir / "map/provinces.bmp", rgb_to_id, provs
    )
    crossings, impassable, adj_bad = load_adjacencies(
        data_dir / "map/adjacencies.csv", provs, land_adj
    )

    land_in_bmp = {pid for pid in land_ids if px_count[pid] > 0}
    rails = load_railways(data_dir / "map/railways.txt", provs, land_adj)
    supply_nodes, supply_non_land = load_supply_nodes(data_dir / "map/supply_nodes.txt", provs)
    prov_owner, naval_bases = load_state_owners_and_naval_bases(data_dir / "history/states", provs)

    # Land components
    land_comps = connected_components(land_in_bmp, land_adj)
    land_comp_with_supply = sum(1 for c in land_comps if any(p in supply_nodes for p in c))
    provs_in_supply_comp = sum(len(c) for c in land_comps if any(p in supply_nodes for p in c))
    provs_stranded_no_supply = len(land_in_bmp) - provs_in_supply_comp

    # Distances from supply nodes on land graph
    dist_supply = bfs_distances(supply_nodes, land_adj, land_in_bmp)
    within_3 = sum(1 for p in land_in_bmp if dist_supply.get(p, 999) <= 3)
    within_5 = sum(1 for p in land_in_bmp if dist_supply.get(p, 999) <= 5)
    over_5 = sum(1 for p in land_in_bmp if p in dist_supply and dist_supply[p] > 5)
    unreachable_supply = len(land_in_bmp) - len(dist_supply)

    # Railway graph components (both listed edges and valid-adjacent-only edges)
    rail_comps_listed = connected_components(rails["rail_provs"], rails["rail_adj"])
    rail_comps_valid = connected_components(rails["rail_provs"], rails["rail_valid_adj"])

    nodes_on_rail = supply_nodes & rails["rail_provs"]
    nodes_off_rail = supply_nodes - rails["rail_provs"]
    nodes_off_rail_inland = nodes_off_rail - coastal_bmp

    # Check supply nodes in largest valid rail component vs others
    largest_valid_rail = set(rail_comps_valid[0]) if rail_comps_valid else set()
    nodes_in_largest_valid_rail = len(supply_nodes & largest_valid_rail)

    # Naval base audit
    nb_coastal = sum(1 for p in naval_bases if p in coastal_bmp)
    nb_on_rail = sum(1 for p in naval_bases if p in rails["rail_provs"])
    nb_on_supply = sum(1 for p in naval_bases if p in supply_nodes)

    # Continent breakdown of disconnected supply nodes / rail coverage
    cont_names = {
        1: "europe", 2: "north_america", 3: "south_america",
        4: "australia", 5: "africa", 6: "asia", 7: "middle_east", 0: "none"
    }
    cont_stats = defaultdict(lambda: {"land": 0, "rail_provs": 0, "supply_nodes": 0, "nodes_on_rail": 0, "coastal_ports": 0})
    for p in land_in_bmp:
        c = cont_names.get(provs[p]["continent"], str(provs[p]["continent"]))
        cont_stats[c]["land"] += 1
        if p in rails["rail_provs"]:
            cont_stats[c]["rail_provs"] += 1
        if p in supply_nodes:
            cont_stats[c]["supply_nodes"] += 1
            if p in rails["rail_provs"]:
                cont_stats[c]["nodes_on_rail"] += 1
        if p in naval_bases:
            cont_stats[c]["coastal_ports"] += 1

    # Load stage2 metadata if present to see which countries have broken rail hops
    stage2_path = OUT / "global-stage2.json"
    if stage2_path.exists():
        # Note: global-stage3-remap.json or definition order isn't idx, so we can just report IDs + coords
        pass

    print("=== DATA-GLOBAL RAILWAY & SUPPLY AUDIT ===")
    print(f"Map: {w}x{h}, unknown RGB pixels: {unknown_rgb}")
    print(f"Provinces in definition.csv: land={len(land_ids)} (in bmp={len(land_in_bmp)}), sea={len(sea_ids)}, lake={len(lake_ids)}")
    print(f"Adjacencies.csv: crossings={crossings}, impassable={impassable}, bad_refs={adj_bad}")
    print()
    print(f"Land graph components: {len(land_comps)}")
    print(f"  Largest land component: {len(land_comps[0])} provs")
    print(f"  Components with >=1 supply_node: {land_comp_with_supply} ({provs_in_supply_comp} provs)")
    print(f"  Stranded land provinces (component has NO supply_node): {provs_stranded_no_supply} ({len(land_comps) - land_comp_with_supply} components)")
    print(f"  Supply-node hop distance on land graph: <=3 hops: {within_3}, <=5 hops: {within_5}, >5 hops: {over_5}, unreachable: {unreachable_supply}")
    print()
    print(f"Supply nodes (supply_nodes.txt): {len(supply_nodes)} land, {len(supply_non_land)} non-land")
    print(f"  On railway graph: {len(nodes_on_rail)} / {len(supply_nodes)} ({100*len(nodes_on_rail)/max(1,len(supply_nodes)):.1f}%)")
    print(f"  Off railway graph: {len(nodes_off_rail)} (coastal: {len(nodes_off_rail & coastal_bmp)}, inland stranded: {len(nodes_off_rail_inland)})")
    print(f"  In largest valid rail component: {nodes_in_largest_valid_rail} / {len(supply_nodes)}")
    print()
    print(f"Railways (railways.txt): {rails['lines']} lines, {len(rails['rail_provs'])} unique land provinces ({100*len(rails['rail_provs'])/max(1,len(land_in_bmp)):.1f}% of land)")
    print(f"  Non-land province refs in railways.txt: {rails['non_land_refs']}")
    print(f"  Total rail hops: {rails['total_hops']}, valid adjacent hops: {rails['valid_hops']}, BROKEN (non-adjacent) hops: {len(rails['broken_hops'])}")
    print(f"  Railway components (listed edges): {len(rail_comps_listed)} (top 5 sizes: {[len(c) for c in rail_comps_listed[:5]]})")
    print(f"  Railway components (valid-adjacent edges only): {len(rail_comps_valid)} (top 10 sizes: {[len(c) for c in rail_comps_valid[:10]]})")
    print()
    print(f"Naval bases (history/states): {len(naval_bases)} provinces (coastal in bmp: {nb_coastal}, on rail: {nb_on_rail}, also supply_node: {nb_on_supply})")
    print()
    print("Per-continent breakdown:")
    for cname, st in sorted(cont_stats.items()):
        print(f"  {cname:14s}: land={st['land']:4d}, rail_provs={st['rail_provs']:4d} ({100*st['rail_provs']/max(1,st['land']):4.1f}%), "
              f"supply_nodes={st['supply_nodes']:3d} (on_rail={st['nodes_on_rail']:3d}), naval_bases={st['coastal_ports']:3d}")

    if rails["broken_hops"]:
        broken_by_owner = Counter()
        for u, v in rails["broken_hops"]:
            ou = prov_owner.get(u, "???")
            ov = prov_owner.get(v, "???")
            key = ou if ou == ov else f"{ou}-{ov}"
            broken_by_owner[key] += 1
        print()
        print("Top 12 owners/borders with broken rail hops:")
        for k, cnt in broken_by_owner.most_common(12):
            print(f"  {k:12s}: {cnt}")

    stranded_comps = [c for c in land_comps if not any(p in supply_nodes for p in c)]
    if stranded_comps:
        print()
        print(f"Top 10 stranded land components (no supply_node, total {len(stranded_comps)}):")
        for c in stranded_comps[:10]:
            owners = Counter(prov_owner.get(p, "???") for p in c)
            top_owner = owners.most_common(1)[0][0]
            p0 = c[0]
            cx, cy = centroids.get(p0, (0, 0))
            print(f"  size={len(c):3d} provs, top_owner={top_owner}, sample={p0} ({cx:.0f},{cy:.0f})")

    if nodes_off_rail_inland:
        off_owners = Counter(prov_owner.get(p, "???") for p in nodes_off_rail_inland)
        print()
        print("Inland supply_nodes off railway by owner:", dict(off_owners.most_common(12)))


if __name__ == "__main__":
    main()
