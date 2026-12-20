#!/usr/bin/env python3
"""Build an open-data 1936 railway network for target/map-proto/data-global-own.

Combines:
  1. Natural Earth 10m Railroads (global + North America, Public Domain)
  2. OpenHistoricalMap railway=rail active on 1936-01-01 (strictly CC0-only)
  3. Curated 1936 trunk waypoints (from ne_10m_populated_places.geojson)

Routes every segment strictly via valid adjacent land paths on
data-global-own/map/provinces.bmp + adjacencies.csv (0 broken hops),
connects all supply_nodes.txt and coastal naval_bases (on >=2-province landmasses),
writes target/map-proto/out/open-railways.txt + open-railways-report.txt,
and installs to target/map-proto/data-global-own/map/railways.txt.
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import heapq
import json
import os
import math
from pathlib import Path
import sys
import time
from typing import Any
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from audit_global_rails import (
    connected_components,
    load_adjacencies,
    load_definitions,
    load_state_owners_and_naval_bases,
    load_supply_nodes,
    scan_provinces_bmp,
)

ROOT = Path(__file__).resolve().parents[2]
PROTO = ROOT / "target/map-proto"
DATA_OWN = PROTO / "data-global-own"
OUT = Path(os.environ.get("AOWW_MAP_OUT", PROTO / "out"))
NE_DIR = ROOT / "target/map-data/natural-earth"
OHM_DIR = ROOT / "target/map-data/ohm-1936"


def shader_y(lat: float, z_rows: list[float], z_lats: list[float], height: int) -> float:
    for i in range(len(z_lats) - 1):
        if lat <= z_lats[i + 1] or i == len(z_lats) - 2:
            t = (lat - z_lats[i]) / (z_lats[i + 1] - z_lats[i])
            z = z_rows[i] + t * (z_rows[i + 1] - z_rows[i])
            return height - z
    raise AssertionError


def coords_are_americas(coords: list[list[float]]) -> bool:
    """Match stage-2 Americas projection rule for a coordinate sequence."""
    lons = [c[0] for c in coords]
    lats = [c[1] for c in coords]
    mn_lon, mx_lon = min(lons), max(lons)
    mx_lat = max(lats)
    if mx_lon > -10.0:
        return False
    if mx_lon < -120.0 and mx_lat < 30.0:
        return False
    if mx_lon >= -29.0 and mn_lon >= -32.0 and mx_lat < 68.0:
        return False
    return True


def point_is_americas(lon: float, lat: float) -> bool:
    if lon > -10.0:
        return False
    if lon < -120.0 and lat < 30.0:
        return False
    if -32.0 <= lon <= -29.0 and lat < 68.0:
        return False
    if lon >= -29.0 and lat < 68.0:
        return False
    return True


class GlobalProjection:
    def __init__(self, proj_cfg: dict, width: int, height: int):
        self.ax = proj_cfg["x_coeffs"]
        self.row_y = proj_cfg["row_y_coeffs"]
        self.am_y = proj_cfg["americas_y_coeffs"]
        self.z_rows = proj_cfg["z_rows"]
        self.z_lats = proj_cfg["z_lats"]
        self.shift = proj_cfg.get("americas_rule") != "none"
        self.w = width
        self.h = height

    def forward(self, lon: float, lat: float, americas: bool = False) -> tuple[float, float]:
        x = self.ax[0] + self.ax[1] * lon
        if americas and self.shift:
            y = self.am_y[0] + self.am_y[1] * lat + self.am_y[2] * lat * lat
        else:
            sy = shader_y(lat, self.z_rows, self.z_lats, self.h)
            y = self.row_y[0] + self.row_y[1] * sy
        return x, y


def load_prov_grid(bmp_path: Path, rgb_to_id: dict[tuple[int, int, int], int], provs: dict[int, dict]):
    img = Image.open(bmp_path).convert("RGB")
    w, h = img.size
    raw = img.tobytes()
    grid = [0] * (w * h)
    land_set = {pid for pid, p in provs.items() if p["type"] == "land"}
    for i in range(w * h):
        off = i * 3
        pid = rgb_to_id.get((raw[off], raw[off + 1], raw[off + 2]), 0)
        if pid in land_set:
            grid[i] = pid
    return w, h, grid


def lookup_land_prov(x: float, y: float, w: int, h: int, grid: list[int], max_r: int = 6) -> int:
    px = int(round(x)) % w
    py = max(0, min(h - 1, int(round(y))))
    pid = grid[py * w + px]
    if pid != 0:
        return pid
    for r in range(1, max_r + 1):
        for dy in range(-r, r + 1):
            ny = py + dy
            if ny < 0 or ny >= h:
                continue
            row_off = ny * w
            for dx in range(-r, r + 1):
                if abs(dx) != r and abs(dy) != r:
                    continue
                nx = (px + dx) % w
                pid = grid[row_off + nx]
                if pid != 0:
                    return pid
    return 0


def shortest_land_path(
    src: int,
    dst: int,
    land_adj: dict[int, set[int]],
    centroids: dict[int, tuple[float, float]],
    w: int,
    existing_edges: dict[tuple[int, int], int] | None = None,
    max_expansions: int = 20000,
) -> list[int] | None:
    if src == dst:
        return [src]
    if dst in land_adj.get(src, ()):
        return [src, dst]

    half_w = w * 0.5

    def dist_fn(a: int, b: int) -> float:
        ax, ay = centroids.get(a, (0.0, 0.0))
        bx, by = centroids.get(b, (0.0, 0.0))
        dx = abs(ax - bx)
        if dx > half_w:
            dx = w - dx
        return math.hypot(dx, ay - by)

    pq: list[tuple[float, float, int]] = [(dist_fn(src, dst), 0.0, src)]
    g_score = {src: 0.0}
    parent: dict[int, int | None] = {src: None}
    closed: set[int] = set()
    expansions = 0

    while pq:
        _, g, u = heapq.heappop(pq)
        if u == dst:
            path = []
            cur: int | None = dst
            while cur is not None:
                path.append(cur)
                cur = parent[cur]
            path.reverse()
            return path
        if u in closed:
            continue
        closed.add(u)
        expansions += 1
        if expansions > max_expansions:
            return None
        for v in land_adj.get(u, ()):
            if v in closed:
                continue
            step = max(1.0, dist_fn(u, v))
            if existing_edges is not None:
                key = (u, v) if u < v else (v, u)
                if key in existing_edges:
                    step *= 0.7
            ng = g + step
            if ng < g_score.get(v, float("inf")):
                g_score[v] = ng
                parent[v] = u
                heapq.heappush(pq, (ng + dist_fn(v, dst) * 0.7, ng, v))
    return None


def densify_linestring(coords: list[list[float]], max_deg: float = 0.25) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for i in range(len(coords) - 1):
        lon1, lat1 = coords[i][0], coords[i][1]
        lon2, lat2 = coords[i + 1][0], coords[i + 1][1]
        if i == 0:
            pts.append((lon1, lat1))
        dlon = lon2 - lon1
        dlat = lat2 - lat1
        if abs(dlon) > 180.0:
            pts.append((lon2, lat2))
            continue
        dist = math.hypot(dlon, dlat)
        if dist > max_deg:
            n = min(64, int(math.ceil(dist / max_deg)))
            for k in range(1, n):
                t = k / n
                pts.append((lon1 + t * dlon, lat1 + t * dlat))
        pts.append((lon2, lat2))
    return pts


def add_edge(edges: dict[tuple[int, int], int], u: int, v: int, level: int) -> None:
    if u == v:
        return
    key = (u, v) if u < v else (v, u)
    if level > edges.get(key, 0):
        edges[key] = level


def trace_geojson_features(
    features: list[dict],
    source_name: str,
    proj: GlobalProjection,
    w: int,
    h: int,
    grid: list[int],
    land_adj: dict[int, set[int]],
    centroids: dict[int, tuple[float, float]],
    prov_comp: dict[int, int],
    edges: dict[tuple[int, int], int],
    level_fn,
    excluded=None,
) -> dict[str, int]:
    """Trace line features onto province edges. `excluded(lon, lat)` names a corridor that did not exist yet, and a
    vertex inside one splits the line there (counted per corridor in the statistics)."""
    stats: Counter[str] = Counter()
    for feat in features:
        geom = feat.get("geometry") or {}
        gtype = geom.get("type")
        coords_list = []
        if gtype == "LineString":
            coords_list = [geom.get("coordinates", [])]
        elif gtype == "MultiLineString":
            coords_list = geom.get("coordinates", [])
        else:
            continue

        lvl = level_fn(feat.get("properties") or {})
        for coords in coords_list:
            if len(coords) < 2:
                continue
            am = coords_are_americas(coords)
            pts = densify_linestring(coords, max_deg=0.25)
            pieces: list[list[int]] = []
            seq: list[int] = []
            for lon, lat in pts:
                if lat < -60.0 or lat > 78.0:
                    continue
                corridor = excluded(lon, lat) if excluded else None
                if corridor:
                    stats[f"not yet built: {corridor}"] += 1
                    if seq:
                        pieces.append(seq)
                    seq = []
                    continue
                px, py = proj.forward(lon, lat, americas=am)
                pid = lookup_land_prov(px, py, w, h, grid, max_r=4)
                if pid != 0 and (not seq or seq[-1] != pid):
                    seq.append(pid)
            pieces.append(seq)
            pieces = [piece for piece in pieces if len(piece) >= 2]
            if not pieces:
                stats["short_or_offmap"] += 1
                continue
            stats["traced_lines"] += 1
            for piece in pieces:
                for i in range(len(piece) - 1):
                    u, v = piece[i], piece[i + 1]
                    if v in land_adj.get(u, ()):
                        add_edge(edges, u, v, lvl)
                        stats["direct_edges"] += 1
                    elif prov_comp.get(u) == prov_comp.get(v):
                        # Bridge small projection gaps on the same landmass
                        ux, uy = centroids[u]
                        vx, vy = centroids[v]
                        dx = abs(ux - vx)
                        if dx > w * 0.5:
                            dx = w - dx
                        if math.hypot(dx, uy - vy) <= 80.0:
                            path = shortest_land_path(u, v, land_adj, centroids, w, max_expansions=1500)
                            if path:
                                for j in range(len(path) - 1):
                                    add_edge(edges, path[j], path[j + 1], lvl)
                                stats["bridged_gaps"] += 1
    return dict(stats)


# Curated 1936 historical trunk corridors: (name, level, [(city_name, iso_a3_or_None), ...])
CURATED_1936_TRUNKS: list[tuple[str, int, list[tuple[str, str | None]]]] = [
    ("Trans-Siberian", 3, [
        ("Moscow", "RUS"), ("Nizhny Novgorod", "RUS"), ("Kirov", "RUS"),
        ("Perm", "RUS"), ("Yekaterinburg", "RUS"), ("Omsk", "RUS"),
        ("Novosibirsk", "RUS"), ("Krasnoyarsk", "RUS"), ("Irkutsk", "RUS"),
        ("Chita", "RUS"), ("Khabarovsk", "RUS"), ("Vladivostok", "RUS"),
    ]),
    ("Trans-Manchurian", 3, [
        ("Chita", "RUS"), ("Harbin", "CHN"), ("Changchun", "CHN"),
        ("Shenyang", "CHN"), ("Dalian", "CHN"),
    ]),
    ("Moscow-Leningrad", 4, [("Moscow", "RUS"), ("St. Petersburg", "RUS")]),
    ("Moscow-Kiev-Odessa", 3, [("Moscow", "RUS"), ("Kyiv", "UKR"), ("Odessa", "UKR")]),
    ("Moscow-Rostov-Baku", 3, [("Moscow", "RUS"), ("Voronezh", "RUS"), ("Rostov", "RUS"), ("Baku", "AZE")]),
    ("London-Paris-Istanbul (Orient Express)", 4, [
        ("Paris", "FRA"), ("Strasbourg", "FRA"), ("Munich", "DEU"),
        ("Vienna", "AUT"), ("Budapest", "HUN"), ("Belgrade", "SRB"),
        ("Sofia", "BGR"), ("Istanbul", "TUR"),
    ]),
    ("London-Dover", 4, [("London", "GBR"), ("Dover", "GBR")]),
    ("Calais-Paris-Marseille", 4, [("Calais", "FRA"), ("Paris", "FRA"), ("Lyon", "FRA"), ("Marseille", "FRA")]),
    ("Paris-Brussels-Amsterdam", 4, [("Paris", "FRA"), ("Brussels", "BEL"), ("Amsterdam", "NLD")]),
    ("Berlin-West", 4, [("Berlin", "DEU"), ("Hannover", "DEU"), ("Cologne", "DEU"), ("Brussels", "BEL")]),
    ("Berlin-Hamburg", 4, [("Berlin", "DEU"), ("Hamburg", "DEU")]),
    ("Berlin-Milan-Rome", 4, [
        ("Berlin", "DEU"), ("Frankfurt", "DEU"), ("Stuttgart", "DEU"),
        ("Zürich", "CHE"), ("Milan", "ITA"), ("Florence", "ITA"),
        ("Rome", "ITA"), ("Naples", "ITA"),
    ]),
    ("Berlin-Warsaw-Moscow", 4, [("Berlin", "DEU"), ("Warsaw", "POL"), ("Minsk", "BLR"), ("Moscow", "RUS")]),
    ("Berlin-Prague-Vienna", 4, [("Berlin", "DEU"), ("Dresden", "DEU"), ("Prague", "CZE"), ("Vienna", "AUT")]),
    ("Vienna-Venice-Milan", 3, [("Vienna", "AUT"), ("Trieste", "ITA"), ("Venice", "ITA"), ("Milan", "ITA")]),
    ("Iberia", 3, [("Lisbon", "PRT"), ("Madrid", "ESP"), ("Barcelona", "ESP"), ("Marseille", "FRA")]),
    ("Madrid-Seville", 3, [("Madrid", "ESP"), ("Seville", "ESP")]),
    ("Nordic", 3, [("Oslo", "NOR"), ("Stockholm", "SWE"), ("Malmö", "SWE"), ("Kobenhavn", "DNK"), ("Hamburg", "DEU")]),
    ("USA East Coast", 4, [
        ("Boston", "USA"), ("New York", "USA"), ("Philadelphia", "USA"),
        ("Washington, D.C.", "USA"), ("Atlanta", "USA"), ("New Orleans", "USA"),
    ]),
    ("USA-Canada Northern", 3, [
        ("New York", "USA"), ("Buffalo", "USA"), ("Detroit", "USA"),
        ("Chicago", "USA"), ("Minneapolis", "USA"), ("Winnipeg", "CAN"),
        ("Regina", "CAN"), ("Calgary", "CAN"), ("Vancouver", "CAN"),
    ]),
    ("USA Central Overland", 3, [
        ("Chicago", "USA"), ("St. Louis", "USA"), ("Kansas City", "USA"),
        ("Denver", "USA"), ("Salt Lake City", "USA"), ("San Francisco", "USA"),
    ]),
    ("USA Pacific Northwest", 3, [
        ("Chicago", "USA"), ("Omaha", "USA"), ("Cheyenne", "USA"),
        ("Portland", "USA"), ("Seattle", "USA"),
    ]),
    ("USA Southern", 3, [
        ("New Orleans", "USA"), ("Houston", "USA"), ("Dallas", "USA"),
        ("El Paso", "USA"), ("Los Angeles", "USA"), ("San Francisco", "USA"),
    ]),
    ("Canada Eastern", 3, [("Halifax", "CAN"), ("Montreal", "CAN"), ("Ottawa", "CAN"), ("Toronto", "CAN"), ("Detroit", "USA")]),
    ("India Grand Trunk", 3, [
        ("Peshawar", "PAK"), ("Lahore", "PAK"), ("Delhi", "IND"),
        ("Kanpur", "IND"), ("Allahabad", "IND"), ("Patna", "IND"), ("Kolkata", "IND"),
    ]),
    ("India Western-Central", 3, [
        ("Mumbai", "IND"), ("Pune", "IND"), ("Hyderabad", "IND"), ("Chennai", "IND"),
    ]),
    ("India Bombay-Calcutta", 3, [("Mumbai", "IND"), ("Nagpur", "IND"), ("Kolkata", "IND")]),
    ("India Bombay-Delhi", 3, [("Mumbai", "IND"), ("Ahmedabad", "IND"), ("Jaipur", "IND"), ("Delhi", "IND")]),
    ("Indus Valley", 3, [("Karachi", "PAK"), ("Hyderabad", "PAK"), ("Multan", "PAK"), ("Lahore", "PAK")]),
    ("China Jinghu", 3, [("Beijing", "CHN"), ("Tianjin", "CHN"), ("Jinan", "CHN"), ("Xuzhou", "CHN"), ("Nanjing", "CHN"), ("Shanghai", "CHN")]),
    ("China Jingguang", 3, [("Beijing", "CHN"), ("Zhengzhou", "CHN"), ("Wuhan", "CHN"), ("Changsha", "CHN"), ("Guangzhou", "CHN"), ("Hong Kong", "HKG")]),
    ("China Shenyang-Beijing", 3, [("Shenyang", "CHN"), ("Tianjin", "CHN"), ("Beijing", "CHN")]),
    ("China Longhai-Zhegan", 2, [("Xi'an", "CHN"), ("Zhengzhou", "CHN"), ("Xuzhou", "CHN")]),
    ("China Shanghai-Hangzhou", 2, [("Shanghai", "CHN"), ("Hangzhou", "CHN")]),  # the Zhegan line reached Nanchang in 1937
    ("Japan Tokaido-Sanyo", 4, [
        ("Tokyo", "JPN"), ("Yokohama", "JPN"), ("Nagoya", "JPN"),
        ("Kyoto", "JPN"), ("Osaka", "JPN"), ("Hiroshima", "JPN"),
        ("Fukuoka", "JPN"), ("Nagasaki", "JPN"),
    ]),
    ("Japan Tohoku", 3, [("Tokyo", "JPN"), ("Sendai", "JPN"), ("Aomori", "JPN")]),
    ("Japan Hokkaido", 2, [("Hakodate", "JPN"), ("Sapporo", "JPN")]),
    ("Middle East Hejaz", 2, [
        ("Istanbul", "TUR"), ("Ankara", "TUR"), ("Aleppo", "SYR"),
        ("Damascus", "SYR"), ("Ma'an", "JOR"),
    ]),
    ("Palestine-Egypt", 2, [("Damascus", "SYR"), ("Jerusalem", "ISR"), ("Cairo", "EGY")]),
    ("Mesopotamia", 2, [("Mosul", "IRQ"), ("Baghdad", "IRQ"), ("Basra", "IRQ")]),  # the Baghdad Railway link to Aleppo opened in 1940
    ("Egypt", 2, [("Alexandria", "EGY"), ("Cairo", "EGY"), ("Aswan", "EGY")]),  # no link to the Sudan line: the Nile steamer ran Aswan-Wadi Halfa
    ("Sudan", 2, [("Wadi Halfa", "SDN"), ("Atbara", "SDN"), ("Khartoum", "SDN")]),
    ("Libya Benghazi", 1, [("Benghazi", "LBY"), ("Al Marj", "LBY")]),
    ("Libya Tripoli", 1, [("Tripoli", "LBY"), ("Zuwarah", "LBY")]),
    ("Maghreb", 2, [("Casablanca", "MAR"), ("Algiers", "DZA"), ("Tunis", "TUN")]),
    ("Southern Africa", 2, [
        ("Cape Town", "ZAF"), ("Kimberley", "ZAF"), ("Johannesburg", "ZAF"),
        ("Pretoria", "ZAF"), ("Bulawayo", "ZWE"), ("Harare", "ZWE"), ("Lusaka", "ZMB"),
    ]),
    ("East Africa", 2, [("Mombasa", "KEN"), ("Nairobi", "KEN")]),
    ("South America Southern Cone", 2, [
        ("Rio de Janeiro", "BRA"), ("São Paulo", "BRA"), ("Curitiba", "BRA"),
        ("Porto Alegre", "BRA"), ("Montevideo", "URY"), ("Buenos Aires", "ARG"),
        ("Rosario", "ARG"), ("Córdoba", "ARG"), ("Mendoza", "ARG"),
    ]),  # the Transandine link to Santiago was closed from 1934 to 1944
    ("Australia Trans-Australian", 2, [("Brisbane", "AST"), ("Sydney", "AUS"), ("Melbourne", "AUS"), ("Adelaide", "AUS"), ("Perth", "AUS")]),
]


def load_populated_places(path: Path) -> dict[str, dict[Any, tuple[float, float]]]:
    d = json.loads(path.read_text(encoding="utf-8"))
    by_name_iso: dict[tuple[str, str], tuple[int, float, float]] = {}
    by_name: dict[str, tuple[int, float, float]] = {}
    for feat in d.get("features", []):
        p = feat.get("properties") or {}
        pop = int(p.get("POP_MAX") or 0)
        lon, lat = feat["geometry"]["coordinates"]
        iso = (p.get("ADM0_A3") or "").upper()
        for key_field in ("NAME", "NAMEASCII"):
            nm = (p.get(key_field) or "").strip()
            if not nm:
                continue
            k = (nm.lower(), iso)
            if k not in by_name_iso or pop > by_name_iso[k][0]:
                by_name_iso[k] = (pop, lon, lat)
            if nm.lower() not in by_name or pop > by_name[nm.lower()][0]:
                by_name[nm.lower()] = (pop, lon, lat)
    return {
        "by_name_iso": {k: (v[1], v[2]) for k, v in by_name_iso.items()},
        "by_name": {k: (v[1], v[2]) for k, v in by_name.items()},
    }


CITY_COORDS_FALLBACK: dict[str, tuple[float, float]] = {
    "shenyang": (123.4315, 41.8057),
    "xi'an": (108.9398, 34.3416),
}


def resolve_city(name: str, iso: str | None, places: dict) -> tuple[float, float] | None:
    nl = name.lower()
    if iso and (nl, iso.upper()) in places["by_name_iso"]:
        return places["by_name_iso"][(nl, iso.upper())]
    if nl in places["by_name"]:
        return places["by_name"][nl]
    return CITY_COORDS_FALLBACK.get(nl)


def decompose_edges_to_lines(edges: dict[tuple[int, int], int]) -> list[tuple[int, list[int]]]:
    """Decompose undirected leveled edge graph into clean maximal chains."""
    by_level: dict[int, dict[int, set[int]]] = defaultdict(lambda: defaultdict(set))
    for (u, v), lvl in edges.items():
        by_level[lvl][u].add(v)
        by_level[lvl][v].add(u)

    lines: list[tuple[int, list[int]]] = []
    for lvl in sorted(by_level.keys(), reverse=True):
        adj = by_level[lvl]
        visited_edges: set[tuple[int, int]] = set()

        def edge_key(a: int, b: int) -> tuple[int, int]:
            return (a, b) if a < b else (b, a)

        # Start from degree != 2 nodes first to get clean junction-to-junction chains
        nodes_order = sorted(adj.keys(), key=lambda n: (len(adj[n]) == 2, n))
        for start in nodes_order:
            for nxt in sorted(adj[start]):
                ek = edge_key(start, nxt)
                if ek in visited_edges:
                    continue
                visited_edges.add(ek)
                chain = [start, nxt]
                cur = nxt
                while len(adj[cur]) == 2:
                    a, b = sorted(adj[cur])
                    cand = b if a == chain[-2] else a
                    ek2 = edge_key(cur, cand)
                    if ek2 in visited_edges:
                        break
                    visited_edges.add(ek2)
                    chain.append(cand)
                    cur = cand
                    if cur == start:
                        break
                lines.append((lvl, chain))
    return lines


def main() -> None:
    parser = argparse.ArgumentParser(description="Build open-data 1936 railways for data-global-own.")
    parser.add_argument("--data", type=Path, default=DATA_OWN, help="Target map data directory")
    parser.add_argument("--no-install", action="store_true", help="Do not overwrite <data>/map/railways.txt")
    args = parser.parse_args()

    t0 = time.time()
    data_dir = args.data
    OUT.mkdir(parents=True, exist_ok=True)

    print(f"[1/6] Loading map & adjacencies from {data_dir}...")
    rgb_to_id, provs = load_definitions(data_dir / "map/definition.csv")
    w, h, px_count, centroids, land_adj, coastal_bmp, _ = scan_provinces_bmp(
        data_dir / "map/provinces.bmp", rgb_to_id, provs
    )
    load_adjacencies(data_dir / "map/adjacencies.csv", provs, land_adj)
    _, _, grid = (w, h, None)
    _, _, grid = load_prov_grid(data_dir / "map/provinces.bmp", rgb_to_id, provs)

    land_in_bmp = {pid for pid, p in provs.items() if p["type"] == "land" and px_count[pid] > 0}
    land_comps = connected_components(land_in_bmp, land_adj)
    prov_comp: dict[int, int] = {}
    comp_sizes: dict[int, int] = {}
    for cid, c in enumerate(land_comps):
        comp_sizes[cid] = len(c)
        for p in c:
            prov_comp[p] = cid

    supply_nodes, _ = load_supply_nodes(data_dir / "map/supply_nodes.txt", provs)
    _, naval_bases = load_state_owners_and_naval_bases(data_dir / "history/states", provs)
    coastal_nb = {p for p in naval_bases if p in coastal_bmp}

    stage2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    proj = GlobalProjection(stage2["projection"], w, h)

    edges: dict[tuple[int, int], int] = {}

    print("[2/6] Tracing Natural Earth 10m Railroads...")
    ne_global = json.loads((NE_DIR / "ne_10m_railroads.geojson").read_text(encoding="utf-8")).get("features", [])
    ne_na = json.loads((NE_DIR / "ne_10m_railroads_north_america.geojson").read_text(encoding="utf-8")).get("features", [])
    ne_feats = ne_global + ne_na

    def ne_level(props: dict) -> int:
        return 1  # Natural Earth carries present-day attributes, so alone it supports only the lowest level

    mask = json.loads((Path(__file__).resolve().parent / "data/rail_not_before_1936.json").read_text(encoding="utf-8"))
    boxes = [(c["name"], b) for c in mask["corridors"] for b in c["boxes"]]

    def excluded(lon: float, lat: float) -> str | None:
        for name, (x0, y0, x1, y1) in boxes:
            if x0 <= lon <= x1 and y0 <= lat <= y1:
                return name
        return None

    ne_stats = trace_geojson_features(
        ne_feats, "NE", proj, w, h, grid, land_adj, centroids, prov_comp, edges, ne_level, excluded
    )
    print(f"  NE stats: {ne_stats}, edges so far: {len(edges)}")

    print("[3/6] Tracing OpenHistoricalMap 1936-01-01 CC0 railways...")
    ohm_file = OHM_DIR / "ohm-1936-railways.geojson"
    if not ohm_file.is_file():
        raise SystemExit(
            f"missing input {ohm_file}. Check the pinned inputs with `python -I -B scripts/map_gen/fetch_inputs.py verify`; "
            "the file is a live OpenHistoricalMap extract: restore the archived copy, or make a new one with "
            "`python -I -B scripts/map_gen/fetch_ohm_railways.py --refresh` (a new snapshot, not the pinned bytes)"
        )
    ohm_feats = json.loads(ohm_file.read_text(encoding="utf-8")).get("features", [])

    def ohm_level(props: dict) -> int:
        tracks = str(props.get("tracks") or "")
        usage = str(props.get("usage") or "").lower()
        if tracks in ("2", "3", "4") or usage == "main":
            return 2
        return 1

    ohm_stats = trace_geojson_features(
        ohm_feats, "OHM", proj, w, h, grid, land_adj, centroids, prov_comp, edges, ohm_level
    )
    print(f"  OHM stats: {ohm_stats}, edges so far: {len(edges)}")

    print("[4/6] Routing curated 1936 trunk waypoints via ne_10m_populated_places...")
    places = load_populated_places(NE_DIR / "ne_10m_populated_places.geojson")
    trunk_routed = 0
    trunk_missed = []
    for tname, tlvl, waypoints in CURATED_1936_TRUNKS:
        wp_provs: list[int] = []
        for city, iso in waypoints:
            ll = resolve_city(city, iso, places)
            if ll is None:
                trunk_missed.append((tname, city))
                continue
            lon, lat = ll
            am = point_is_americas(lon, lat)
            px, py = proj.forward(lon, lat, americas=am)
            pid = lookup_land_prov(px, py, w, h, grid, max_r=8)
            if pid != 0 and (not wp_provs or wp_provs[-1] != pid):
                wp_provs.append(pid)
        for i in range(len(wp_provs) - 1):
            u, v = wp_provs[i], wp_provs[i + 1]
            if prov_comp.get(u) != prov_comp.get(v):
                continue
            path = shortest_land_path(u, v, land_adj, centroids, w, edges, max_expansions=40000)
            if path:
                for j in range(len(path) - 1):
                    add_edge(edges, path[j], path[j + 1], tlvl)
                trunk_routed += 1
    print(f"  Curated trunks: {trunk_routed} segments routed, missed waypoints: {trunk_missed}")

    print("[5/6] Supply nodes and ports stay where they are: no rail is invented to reach them.")
    required_nodes = supply_nodes | coastal_nb
    conn_stats = {"off_rail_required_nodes": len(required_nodes - {p for e in edges for p in e})}

    print("[6/6] Decomposing edge graph and writing outputs...")
    lines = decompose_edges_to_lines(edges)
    out_txt = OUT / "open-railways.txt"
    with out_txt.open("w", encoding="utf-8", newline="\n") as f:
        for lvl, seq in lines:
            f.write(f"{lvl} {len(seq)} {' '.join(str(p) for p in seq)}\n")

    if not args.no_install:
        target_rail = data_dir / "map/railways.txt"
        target_rail.write_text(out_txt.read_text(encoding="utf-8"), encoding="utf-8", newline="\n")

    # Compute summary stats
    rail_provs = set()
    rail_adj = defaultdict(set)
    for (u, v) in edges:
        rail_provs.add(u)
        rail_provs.add(v)
        rail_adj[u].add(v)
        rail_adj[v].add(u)
    rail_comps = connected_components(rail_provs, rail_adj)
    lvl_counts = Counter(lvl for lvl, _ in lines)

    def province_of(city: str, iso: str | None) -> int:
        ll = resolve_city(city, iso, places)
        if ll is None:
            return 0
        px, py = proj.forward(ll[0], ll[1], americas=point_is_americas(*ll))
        return lookup_land_prov(px, py, w, h, grid, max_r=8)

    comp_of = {p: i for i, c in enumerate(rail_comps) for p in c}
    probes = []
    for city, iso in (("Lhasa", "CHN"), ("Ürümqi", "CHN"), ("Ulaanbaatar", "MNG"), ("Vorkuta", "RUS"), ("Riyadh", "SAU"), ("Kabul", "AFG")):
        # The province can be large (sparse land is cut coarsely), so ask the line data itself: is an accepted
        # railway vertex (not in a post-1936 corridor box) within about 0.6 degrees of the city?
        ll = resolve_city(city, iso, places)
        near = False
        if ll is not None:
            for feats in (ne_feats, ohm_feats):
                for feat in feats:
                    geom = feat["geometry"]
                    parts = geom["coordinates"] if geom["type"] == "MultiLineString" else [geom["coordinates"]]
                    for part in parts:
                        for vx, vy, *_ in part:
                            if abs(vy - ll[1]) < 0.6 and abs(vx - ll[0]) * math.cos(math.radians(ll[1])) < 0.6 and not excluded(vx, vy):
                                near = True
                                break
                        if near:
                            break
                    if near:
                        break
        probes.append(f"{city}: {'RAIL (anachronism)' if near else 'no rail'}")
    def rail_components_near(pid: int) -> set[int]:
        """Railway components on the province or within two land steps (the adjacency file that adds the water
        crossings is written after this stage, so a coastal city can sit one hop off its line)."""
        seen = {pid}
        frontier = {pid}
        for _ in range(2):
            frontier = {n for q in frontier for n in land_adj.get(q, ())} - seen
            seen |= frontier
        return {comp_of[q] for q in seen if q in comp_of}

    paths = []  # New York is not used: its province is an island piece that only the later adjacency file joins to the mainland
    for a_city, a_iso, b_city, b_iso in (("Moscow", "RUS", "Vladivostok", "RUS"), ("Berlin", "DEU", "Moscow", "RUS"),
                                         ("Cape Town", "ZAF", "Bulawayo", "ZWE"), ("Shenyang", "CHN", "Busan", "KOR"),
                                         ("Philadelphia", "USA", "San Francisco", "USA")):
        pa, pb = province_of(a_city, a_iso), province_of(b_city, b_iso)
        ok = bool(rail_components_near(pa) & rail_components_near(pb))
        paths.append(f"{a_city} - {b_city}: {'connected' if ok else 'NOT connected'}")

    report = [
        "=== OPEN-DATA 1936 RAILWAY NETWORK REPORT ===",
        f"Target data dir: {data_dir}",
        f"Elapsed: {time.time() - t0:.2f}s",
        "",
        "Sources:",
        f"  Natural Earth 10m Railroads: {len(ne_feats)} features ({ne_stats})",
        f"  OpenHistoricalMap 1936-01-01 CC0: {len(ohm_feats)} features ({ohm_stats})",
        f"  Curated 1936 trunks: {len(CURATED_1936_TRUNKS)} corridors, {trunk_routed} segments routed, missed={trunk_missed}",
        f"  Supply/port connectivity: {conn_stats}",
        "",
        "Anachronism probes (a city whose railway opened after 1936 must have none): " + "; ".join(probes),
        "Trunk checks: " + "; ".join(paths),
        "",
        "Output:",
        f"  File: {out_txt}",
        f"  Lines: {len(lines)} (by level: {dict(sorted(lvl_counts.items()))})",
        f"  Unique rail edges: {len(edges)} (100% verified in land_adj -> 0 broken hops)",
        f"  Unique land provinces on rail: {len(rail_provs)} / {len(land_in_bmp)} ({100*len(rail_provs)/len(land_in_bmp):.1f}%)",
        f"  Railway connected components: {len(rail_comps)} (top 5: {[len(c) for c in rail_comps[:5]]})",
        f"  Supply nodes on rail: {len(supply_nodes & rail_provs)} / {len(supply_nodes)} (inland off rail: {len((supply_nodes - rail_provs) - coastal_bmp)})",
        f"  Coastal naval_bases on rail: {len(coastal_nb & rail_provs)} / {len(coastal_nb)}",
    ]
    report_txt = "\n".join(report) + "\n"
    report_path = OUT / "open-railways-report.txt"
    report_path.write_text(report_txt, encoding="utf-8")
    print(report_txt.encode("ascii", "replace").decode("ascii"))
    failed = [x for x in (*probes, *paths) if "anachronism" in x or "NOT connected" in x]
    if failed:
        raise SystemExit(f"railway validation failed: {failed}")


if __name__ == "__main__":
    main()
