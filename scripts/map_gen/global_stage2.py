"""Global map prototype stage 2: partition the world into provinces at target density.

Usage:
    python -I target/map-proto/tools/global_stage2.py

Reads `target/map-proto/out/global-stage1.json`, `global-stage1-mask.png`,
Natural Earth 10m GeoJSONs, and `game-data/map/` (read-only, for sea provinces
and original per-continent province counts).

Outputs in `target/map-proto/out/`:
    global-stage2-provinces.png  5632x2048 visual province preview with dark borders
    global-stage2-prov.png       5632x2048 lossless 24-bit RGB encoding of signed `prov`
                                 (val = prov + 0x800000; >0 new land/lake idx, <0 -(old sea id))
    global-stage2-stats.txt      global & per-continent province density and water stats
    global-stage2.json           province metadata list + projection + raster reference
"""
import heapq
import json
import os
import math
import time
from collections import Counter, defaultdict, deque
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "game-data"
NE = ROOT / "target/map-data/natural-earth"
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))

WIDTH = 5632
HEIGHT = 2048
N_PIX = WIDTH * HEIGHT

LAKE_MIN = 12
MERGE_BELOW = 0.5
MIN_PROVINCE_PX = 18
MICRO_STATES = {
    "VAT", "MCO", "SMR", "JEY", "GGY", "LIE", "AND", "IMN", "MLT", "GIB",
    "SGP", "BHR", "MDV", "NRU", "TUV", "PLW", "MHL", "KNA", "VCT", "LCA",
    "GRD", "ATG", "BRB", "DMA", "SYC", "STP", "COM", "MUS", "CPV", "MAC", "HKG",
}

# Own design: about this many land provinces worldwide. Province size is not uniform: each land pixel carries a mass
# (km2 of the pixel x relevance, see `pixel_mass`) and a province gets about 1/TARGET_PROVINCES of the world's mass,
# so empty polar, desert and tundra land is cut into large provinces and populated land into small ones.
TARGET_PROVINCES = 10500
MASS_SPREAD = 1.06  # offsets the rounding and island splits, as the old per-continent scale did

# Relevance by absolute latitude (piecewise linear): the cold edge of the world is mostly ice, tundra and taiga.
LAT_RELEVANCE = ((50.0, 1.0), (60.0, 0.6), (66.0, 0.35), (72.0, 0.15), (78.0, 0.05))
# Populated-place density: a cell of 16 px, blurred twice by a box of radius 3 cells, floor and ceiling of relevance.
DENSITY_CELL = 16
DENSITY_BLUR = 3
DENSITY_FLOOR = 0.12
DENSITY_CEIL = 6.0
DENSITY_REF_PCT = 0.985  # the density that earns the ceiling: this percentile of land cells
# Whatever the latitude and the density, a pixel is worth at least this much, so no province exceeds ~10x the typical one.
RELEVANCE_FLOOR = 0.15
# Populated places add sqrt(population)/1000, population capped at 5 million.
POP_CAP = 5_000_000

# A railway lifts the relevance of its surroundings: a cell of the density grid with a 1936 line in it or next to it
# is worth (1 + RAIL_BOOST) times as much. Lines of the post-1936 corridors in `rail_not_before_1936.json` do not count.
RAIL_BOOST = 0.5
# Rivers of Natural Earth scalerank <= MAJOR_RIVER_RANK (the large classes of rivers.bmp) act as walls of soft
# cost when provinces are cut: crossing one costs RIVER_PENALTY (squared pixels), so borders prefer the river.
MAJOR_RIVER_RANK = 4
RIVER_PENALTY = 8000

WT: list[float] = []  # mass of every pixel, filled by main()
RIVER = bytearray()  # 1 on a major-river pixel, filled by main()


def lat_relevance(lat: float) -> float:
    a = abs(lat)
    pts = LAT_RELEVANCE
    if a <= pts[0][0]:
        return pts[0][1]
    for (l0, v0), (l1, v1) in zip(pts, pts[1:]):
        if a <= l1:
            return v0 + (v1 - v0) * (a - l0) / (l1 - l0)
    return pts[-1][1]


def mass_of(pixels: list[int]) -> float:
    return sum(WT[i] for i in pixels)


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


def shader_y(lat: float, z_rows: list[float], z_lats: list[float]) -> float:
    for i in range(len(z_lats) - 1):
        if lat <= z_lats[i + 1] or i == len(z_lats) - 2:
            t = (lat - z_lats[i]) / (z_lats[i + 1] - z_lats[i])
            z = z_rows[i] + t * (z_rows[i + 1] - z_rows[i])
            return HEIGHT - z
    raise AssertionError


def poly_is_americas(ring: list[list[float]]) -> bool:
    lons = [c[0] for c in ring]
    lats = [c[1] for c in ring]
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
    return (-169.0 <= lon <= -30.0) and not (lon < -120.0 and lat < 30.0)


def ring_area(ring: list[list[float]]) -> float:
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:])))


def continent_id(props: dict) -> int:
    c = props.get("CONTINENT") or ""
    sub = props.get("SUBREGION") or ""
    if c == "Europe":
        return 1
    if c == "North America":
        return 2
    if c == "South America":
        return 3
    if c == "Oceania":
        return 4
    if c == "Africa":
        return 5
    if c == "Asia":
        return 7 if sub == "Western Asia" else 6
    if c == "Seven seas (open ocean)":
        if "Africa" in sub:
            return 5
        if "Asia" in sub:
            return 6
        if "America" in sub:
            return 2
    return 0


def components(pixels: list[int], w: int = WIDTH) -> list[list[int]]:
    """Connected components (4-neighbour) of a pixel index list; largest first."""
    left = set(pixels)
    comps = []
    for start in sorted(pixels):
        if start not in left:
            continue
        left.discard(start)
        comp = [start]
        queue = deque([start])
        while queue:
            i = queue.popleft()
            x = i % w
            for j in (i - 1 if x else -1, i + 1 if x + 1 < w else -1, i - w, i + w):
                if j in left:
                    left.discard(j)
                    comp.append(j)
                    queue.append(j)
        comps.append(comp)
    comps.sort(key=lambda c: (-len(c), min(c)))
    return comps


def split_component_bfs(
    comp: list[int],
    k: int,
    target: float,
    city_at: dict[int, list[tuple[float, str]]],
) -> list[list[int]]:
    """Split a connected pixel component into k connected provinces via multi-source Voronoi BFS."""
    if k <= 1 or len(comp) < 2:
        return [comp]
    comp_set = set(comp)
    spacing2_scale = 0.5625 * target  # a city seed keeps 0.75 of a typical province radius from the others

    # 1. City seeds (largest POP_MAX first, spaced >= 0.75 * sqrt(target))
    seeds: list[tuple[int, int]] = []
    cities = sorted(
        ((pop, nm, i) for i in comp for pop, nm in city_at.get(i, [])),
        key=lambda t: (-t[0], t[2]),
    )
    for _, _, i in cities:
        if len(seeds) == k:
            break
        sx, sy = i % WIDTH, i // WIDTH
        spacing2 = spacing2_scale / max(WT[i], 1e-9)
        if all((sx - a) ** 2 + (sy - b) ** 2 >= spacing2 for a, b in seeds):
            seeds.append((sx, sy))

    if not seeds:
        mx = sum(i % WIDTH for i in comp) / len(comp)
        my = sum(i // WIDTH for i in comp) / len(comp)
        p0 = min(comp, key=lambda i: ((i % WIDTH - mx) ** 2 + (i // WIDTH - my) ** 2, i))
        seeds.append((p0 % WIDTH, p0 // WIDTH))

    # 2. Farthest-point seeds via incremental Euclidean distance update
    if len(seeds) < k:
        dist = {i: min((i % WIDTH - a) ** 2 + (i // WIDTH - b) ** 2 for a, b in seeds) for i in comp}
        while len(seeds) < k:
            best_i = max(comp, key=lambda i: (dist[i] * WT[i], -i))
            if dist[best_i] == 0:
                break
            sx, sy = best_i % WIDTH, best_i // WIDTH
            seeds.append((sx, sy))
            # Update distances
            for i in comp:
                d = (i % WIDTH - sx) ** 2 + (i // WIDTH - sy) ** 2
                if d < dist[i]:
                    dist[i] = d

    # 3. Multi-source Voronoi Dijkstra inside comp_set -> guaranteed connected & isotropic
    best_d2: dict[int, int] = {}
    owner: dict[int, int] = {}
    pen_at: dict[int, int] = {}
    heap: list[tuple[int, int, int]] = []
    for s_idx, (sx, sy) in enumerate(seeds):
        si = sy * WIDTH + sx
        best_d2[si] = 0
        pen_at[si] = 0
        owner[si] = s_idx
        heapq.heappush(heap, (0, s_idx, si))

    while heap:
        d2, s_idx, i = heapq.heappop(heap)
        if d2 > best_d2.get(i, 1 << 60):
            continue
        sx, sy = seeds[s_idx]
        x = i % WIDTH
        for j in (
            i - 1 if x else -1,
            i + 1 if x + 1 < WIDTH else -1,
            i - WIDTH if i >= WIDTH else -1,
            i + WIDTH if i + WIDTH < N_PIX else -1,
        ):
            if j in comp_set:
                jx, jy = j % WIDTH, j // WIDTH
                pen = pen_at[i] + (RIVER_PENALTY if RIVER[j] and not RIVER[i] else 0)
                nd2 = (jx - sx) ** 2 + (jy - sy) ** 2 + pen
                prev = best_d2.get(j)
                if prev is None or nd2 < prev or (nd2 == prev and s_idx < owner[j]):
                    best_d2[j] = nd2
                    pen_at[j] = pen
                    owner[j] = s_idx
                    heapq.heappush(heap, (nd2, s_idx, j))

    regions: dict[int, list[int]] = defaultdict(list)
    for i in comp:
        regions[owner[i]].append(i)
    return [regions[o] for o in sorted(regions, key=lambda o: min(regions[o]))]


SEA_FINE_STEP = 40     # seed spacing in the coastal band (px)
SEA_COARSE_STEP = 80   # seed spacing in open ocean (px)
SEA_COAST_BAND = 100   # px from land counted as coastal band


def own_sea_seeds(prov: list[int]) -> list[int]:
    """Deterministic sea seeds: a fine grid near land, a coarse grid in open water.

    `prov` holds 0 for unassigned (sea) pixels and non-zero for land and lake pixels.
    """
    dist = bytearray([255]) * N_PIX
    queue: deque[int] = deque()
    for i in range(N_PIX):
        if prov[i] != 0:
            dist[i] = 0
            queue.append(i)
    while queue:
        i = queue.popleft()
        d = dist[i] + 1
        if d >= SEA_COAST_BAND + 1:
            continue
        x = i % WIDTH
        for j in (
            i - 1 if x > 0 else i + WIDTH - 1,
            i + 1 if x + 1 < WIDTH else i - WIDTH + 1,
            i - WIDTH if i >= WIDTH else -1,
            i + WIDTH if i + WIDTH < N_PIX else -1,
        ):
            if j >= 0 and dist[j] == 255:
                dist[j] = d
                queue.append(j)
    seeds = []
    for y in range(SEA_FINE_STEP // 2, HEIGHT, SEA_FINE_STEP):
        for x in range(SEA_FINE_STEP // 2, WIDTH, SEA_FINE_STEP):
            i = y * WIDTH + x
            if prov[i] == 0 and dist[i] <= SEA_COAST_BAND:
                seeds.append(i)
    for y in range(SEA_COARSE_STEP // 2, HEIGHT, SEA_COARSE_STEP):
        for x in range(SEA_COARSE_STEP // 2, WIDTH, SEA_COARSE_STEP):
            i = y * WIDTH + x
            if prov[i] == 0 and dist[i] > SEA_COAST_BAND:
                seeds.append(i)
    return seeds


NO_AMERICAS_SHIFT = False


def main():
    global NO_AMERICAS_SHIFT
    t0 = time.time()
    s1 = json.loads((OUT / "global-stage1.json").read_text(encoding="utf-8"))
    NO_AMERICAS_SHIFT = s1["projection"].get("americas_rule") == "none"
    own_mode = s1.get("mode") == "own"
    proj_cfg = s1["projection"]
    ax = proj_cfg["x_coeffs"]
    ay_r = proj_cfg["row_y_coeffs"]
    ay_a = proj_cfg["americas_y_coeffs"]
    z_rows = proj_cfg["z_rows"]
    z_lats = proj_cfg["z_lats"]

    def fwd(lon: float, lat: float, americas: bool) -> tuple[float, float]:
        x = ax[0] + ax[1] * lon
        if americas and not NO_AMERICAS_SHIFT:
            y = ay_a[0] + ay_a[1] * lat + ay_a[2] * lat * lat
        else:
            y = ay_r[0] + ay_r[1] * shader_y(lat, z_rows, z_lats)
        return x, y

    mask_b = Image.open(OUT / s1["mask_file"]).tobytes()

    # 1. Lakes: keep connected lake components >= LAKE_MIN
    lake_px = [i for i in range(N_PIX) if mask_b[i] == 8]
    lake_comps = [c for c in components(lake_px, WIDTH) if len(c) >= LAKE_MIN]
    is_lake = bytearray(N_PIX)
    for c in lake_comps:
        for i in c:
            is_lake[i] = 1
    # Land pixels: mask 1..7 (plus tiny <LAKE_MIN lakes inside land)
    land = bytearray(N_PIX)
    for i in range(N_PIX):
        if mask_b[i] != 0 and not is_lake[i]:
            land[i] = 1
    print(f"Lakes: {len(lake_comps)} (>= {LAKE_MIN} px); land px: {sum(land):,} ({time.time() - t0:.2f}s)")

    # 2. Rasterise admin-0 (fallback) + admin-1 units
    t1 = time.time()
    a0_feats = []
    a3_to_cid = {}
    for feat in json.loads((NE / "ne_10m_admin_0_countries.geojson").read_text(encoding="utf-8"))["features"]:
        pr = feat["properties"]
        a3 = pr.get("ADM0_A3") or pr.get("SOV_A3") or "UNK"
        cid = continent_id(pr)
        if cid:
            a3_to_cid[a3] = cid
        g = feat["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        area = sum(ring_area(p[0]) for p in polys if len(p[0]) >= 3)
        a0_feats.append((area, a3, pr.get("ADMIN") or a3, cid or 6, polys))
    a0_feats.sort(key=lambda t: -t[0])

    a1_feats = []
    for feat in json.loads((NE / "ne_10m_admin_1_states_provinces.geojson").read_text(encoding="utf-8"))["features"]:
        pr = feat["properties"]
        a3 = pr.get("adm0_a3") or "UNK"
        nm = pr.get("name") or a3
        lon_rep = pr.get("longitude")
        cid = a3_to_cid.get(a3, 6)
        if a3 == "RUS" and lon_rep is not None and lon_rep >= 60.0:
            cid = 6  # Asian Russia (east of Urals)
        g = feat["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        area = sum(ring_area(p[0]) for p in polys if len(p[0]) >= 3)
        a1_feats.append((area, a3, nm, cid, polys))
    a1_feats.sort(key=lambda t: -t[0])

    unit_img = Image.new("I", (WIDTH, HEIGHT), 0)
    unit_draw = ImageDraw.Draw(unit_img)
    meta: list[dict | None] = [None]

    for _, a3, nm, cid, polys in a0_feats:
        uid = len(meta)
        meta.append({"a3": a3, "name": nm, "cid": cid})
        for poly in polys:
            if len(poly[0]) < 3:
                continue
            am = poly_is_americas(poly[0])
            unit_draw.polygon([fwd(lon, lat, am) for lon, lat in poly[0]], fill=uid)
            for hole in poly[1:]:
                if len(hole) >= 3:
                    unit_draw.polygon([fwd(lon, lat, am) for lon, lat in hole], fill=0)

    for _, a3, nm, cid, polys in a1_feats:
        uid = len(meta)
        meta.append({"a3": a3, "name": nm, "cid": cid})
        for poly in polys:
            if len(poly[0]) < 3:
                continue
            am = poly_is_americas(poly[0])
            unit_draw.polygon([fwd(lon, lat, am) for lon, lat in poly[0]], fill=uid)
            for hole in poly[1:]:
                if len(hole) >= 3:
                    unit_draw.polygon([fwd(lon, lat, am) for lon, lat in hole], fill=0)

    units = list(unit_img.get_flattened_data())

    # Fill any uncovered land pixels (e.g. tiny coastal slivers) from nearest covered land pixel
    uncovered = [i for i in range(N_PIX) if land[i] and units[i] == 0]
    if uncovered:
        q = deque(i for i in range(N_PIX) if land[i] and units[i] > 0)
        while q:
            i = q.popleft()
            x = i % WIDTH
            for j in (
                i - 1 if x else -1,
                i + 1 if x + 1 < WIDTH else -1,
                i - WIDTH if i >= WIDTH else -1,
                i + WIDTH if i + WIDTH < N_PIX else -1,
            ):
                if j >= 0 and land[j] and units[j] == 0:
                    units[j] = units[i]
                    q.append(j)
        # Fallback for isolated islands outside admin-0/admin-1: use stage1 mask continent
        for i in uncovered:
            if units[i] == 0:
                cid = mask_b[i] if 1 <= mask_b[i] <= 7 else 6
                uid = len(meta)
                meta.append({"a3": f"ISL{cid}", "name": "Island", "cid": cid})
                units[i] = uid
    print(f"Rasterised admin-0/admin-1 in {time.time() - t1:.2f}s (uncovered land filled: {len(uncovered)})")

    # 3. Pixel mass: km2 of the pixel x latitude relevance x populated-place density; one province is about
    #    MASS_SPREAD / TARGET_PROVINCES of the world's land mass.
    t_mass = time.time()

    def lat_at(y: float, americas: bool) -> float:
        lo, hi = -60.0, 85.0
        for _ in range(40):
            mid = (lo + hi) / 2
            try:
                ym = fwd(0.0, mid, americas)[1]
            except AssertionError:
                ym = fwd(0.0, max(-60.0, min(85.0, mid)), americas)[1]
            if ym > y:
                lo = mid
            else:
                hi = mid
        return (lo + hi) / 2

    row_lat = [[lat_at(y + 0.5, am) for y in range(HEIGHT)] for am in (False, True)]
    row_km2 = []
    for am in (0, 1):
        lats = row_lat[am]
        row_km2.append([
            math.cos(math.radians(lats[y])) * abs((lats[max(0, y - 1)] - lats[min(HEIGHT - 1, y + 1)]) / 2.0)
            for y in range(HEIGHT)
        ])
    km2_scale = max(max(r) for r in row_km2)
    row_km2 = [[v / km2_scale for v in r] for r in row_km2]

    # Major rivers (walls of soft cost for the cuts) and 1936 railways (a relevance boost), both drawn straight
    # from the open line data, so they exist before any province does.
    river_img = Image.new("L", (WIDTH, HEIGHT), 0)
    rdraw = ImageDraw.Draw(river_img)
    n_rivers = 0
    for feat in json.loads((NE / "ne_10m_rivers_lake_centerlines.geojson").read_text(encoding="utf-8"))["features"]:
        pr = feat["properties"]
        if pr.get("featurecla") != "River" or (pr.get("scalerank") if pr.get("scalerank") is not None else 99) > MAJOR_RIVER_RANK:
            continue
        g = feat["geometry"]
        for coords in (g["coordinates"] if g["type"] == "MultiLineString" else [g["coordinates"]]):
            if len(coords) >= 2:
                am = poly_is_americas(coords)
                rdraw.line([fwd(lon, lat, am) for lon, lat in coords], fill=1, width=3)
                n_rivers += 1
    RIVER[:] = river_img.tobytes()

    mask_boxes = [tuple(b) for c in json.loads((Path(__file__).resolve().parent / "data/rail_not_before_1936.json")
                  .read_text(encoding="utf-8"))["corridors"] for b in c["boxes"]]
    rail_img = Image.new("L", (WIDTH, HEIGHT), 0)
    rail_draw = ImageDraw.Draw(rail_img)
    n_rails = 0
    rail_sources = [NE / "ne_10m_railroads.geojson", NE / "ne_10m_railroads_north_america.geojson",
                    ROOT / "target/map-data/ohm-1936/ohm-1936-railways.geojson"]
    for src in rail_sources:
        if not src.exists():
            continue
        for feat in json.loads(src.read_text(encoding="utf-8")).get("features", []):
            g = feat.get("geometry") or {}
            if g.get("type") not in ("LineString", "MultiLineString"):
                continue
            for coords in (g["coordinates"] if g["type"] == "MultiLineString" else [g["coordinates"]]):
                kept = [(c[0], c[1]) for c in coords
                        if not any(b[0] <= c[0] <= b[2] and b[1] <= c[1] <= b[3] for b in mask_boxes)]
                if len(kept) >= 2:
                    am = point_is_americas(*kept[0])
                    rail_draw.line([fwd(lon, lat, am) for lon, lat in kept], fill=255, width=1)
                    n_rails += 1
    rail_cell = rail_img.reduce(DENSITY_CELL).tobytes()  # mean of each cell, > 0 where a line touches it

    gw, gh = WIDTH // DENSITY_CELL, HEIGHT // DENSITY_CELL
    near_rail = bytearray(gw * gh)
    for gy in range(gh):
        for gx in range(gw):
            if rail_cell[gy * gw + gx]:
                for dy in (-1, 0, 1):
                    for dx in (-1, 0, 1):
                        if 0 <= gx + dx < gw and 0 <= gy + dy < gh:
                            near_rail[(gy + dy) * gw + gx + dx] = 1
    print(f"Major rivers drawn: {n_rivers}; railway lines drawn: {n_rails}; cells near a railway: {sum(near_rail)}")
    grid = [0.0] * (gw * gh)
    for feat in json.loads((NE / "ne_10m_populated_places.geojson").read_text(encoding="utf-8"))["features"]:
        pr = feat["properties"]
        lon, lat = pr["LONGITUDE"], pr["LATITUDE"]
        x, y = fwd(lon, lat, point_is_americas(lon, lat))
        gx, gy = int(x) // DENSITY_CELL, int(y) // DENSITY_CELL
        if 0 <= gx < gw and 0 <= gy < gh:
            grid[gy * gw + gx] += math.sqrt(max(0, min(pr.get("POP_MAX") or 0, POP_CAP))) / 1000.0
    for _ in range(2):
        for horizontal in (True, False):
            nxt = [0.0] * len(grid)
            for gy in range(gh):
                for gx in range(gw):
                    acc = 0.0
                    for d in range(-DENSITY_BLUR, DENSITY_BLUR + 1):
                        ix, iy = (gx + d, gy) if horizontal else (gx, gy + d)
                        if 0 <= ix < gw and 0 <= iy < gh:
                            acc += grid[iy * gw + ix]
                    nxt[gy * gw + gx] = acc / (2 * DENSITY_BLUR + 1)
            grid = nxt
    cell_km2 = [row_km2[0][min(HEIGHT - 1, gy * DENSITY_CELL + DENSITY_CELL // 2)] for gy in range(gh)]
    dens = [grid[gy * gw + gx] / max(cell_km2[gy], 1e-6) for gy in range(gh) for gx in range(gw)]
    land_cells_d = sorted(
        dens[gy * gw + gx] for gy in range(gh) for gx in range(gw)
        if land[(gy * DENSITY_CELL + DENSITY_CELL // 2) * WIDTH + gx * DENSITY_CELL + DENSITY_CELL // 2]
    )
    d_ref = land_cells_d[int(DENSITY_REF_PCT * len(land_cells_d))] or 1.0
    WT[:] = [0.0] * N_PIX
    for i in range(N_PIX):
        if not land[i]:
            continue
        y, x = divmod(i, WIDTH)
        am = 1 if meta[units[i]]["cid"] in (2, 3) else 0
        d = dens[(y // DENSITY_CELL if y // DENSITY_CELL < gh else gh - 1) * gw + (x // DENSITY_CELL if x // DENSITY_CELL < gw else gw - 1)]
        cell = (y // DENSITY_CELL if y // DENSITY_CELL < gh else gh - 1) * gw + (x // DENSITY_CELL if x // DENSITY_CELL < gw else gw - 1)
        rel = (DENSITY_FLOOR + (DENSITY_CEIL - DENSITY_FLOOR) * min(1.0, d / d_ref)) * (1.0 + RAIL_BOOST * near_rail[cell])
        WT[i] = max(RELEVANCE_FLOOR, lat_relevance(row_lat[am][y]) * rel) * row_km2[am][y]
    total_mass = sum(WT)
    t_target = MASS_SPREAD * total_mass / TARGET_PROVINCES
    cont_land_px = Counter(meta[units[i]]["cid"] for i in range(N_PIX) if land[i])
    print(f"Pixel mass: total {total_mass:,.0f}, one province about {t_target:.2f} (density ref {d_ref:.4f}) "
          f"in {time.time() - t_mass:.1f}s; land px per continent {dict(cont_land_px)}")

    # 4. Merge small admin-1 units inside same country
    t2 = time.time()
    area: dict[int, float] = defaultdict(float)
    for i in range(N_PIX):
        if land[i]:
            area[units[i]] += WT[i]
    nbr: dict[int, set[int]] = defaultdict(set)
    for i in range(N_PIX):
        if not land[i]:
            continue
        u = units[i]
        x = i % WIDTH
        if x + 1 < WIDTH and land[i + 1] and units[i + 1] != u:
            v = units[i + 1]
            if meta[u]["a3"] == meta[v]["a3"]:
                nbr[u].add(v)
                nbr[v].add(u)
        if i + WIDTH < N_PIX and land[i + WIDTH] and units[i + WIDTH] != u:
            v = units[i + WIDTH]
            if meta[u]["a3"] == meta[v]["a3"]:
                nbr[u].add(v)
                nbr[v].add(u)

    parent = {u: u for u in area}

    def find(u: int) -> int:
        while parent[u] != u:
            parent[u] = parent[parent[u]]
            u = parent[u]
        return u

    for u in sorted(area, key=lambda u: (area[u], u)):
        ru = find(u)
        lim = MERGE_BELOW * t_target
        while area[ru] < lim:
            cands = sorted({find(v) for v in nbr[ru]} - {ru}, key=lambda v: (area[v], v))
            if not cands:
                break
            rv = cands[0]
            parent[ru] = rv
            area[rv] += area[ru]
            nbr[rv] |= nbr[ru]
            ru = rv

    groups: dict[int, list[int]] = defaultdict(list)
    for i in range(N_PIX):
        if land[i]:
            groups[find(units[i])].append(i)
    print(f"Merged small units -> {len(groups)} groups in {time.time() - t2:.2f}s")

    # 5. Load populated places as seeds and split large groups via BFS
    t3 = time.time()
    city_at: dict[int, list[tuple[float, str]]] = defaultdict(list)
    for feat in json.loads((NE / "ne_10m_populated_places.geojson").read_text(encoding="utf-8"))["features"]:
        p = feat["properties"]
        lon, lat = p["LONGITUDE"], p["LATITUDE"]
        x, y = fwd(lon, lat, point_is_americas(lon, lat))
        xi, yi = int(x), int(y)
        if 0 <= xi < WIDTH and 0 <= yi < HEIGHT:
            city_at[yi * WIDTH + xi].append((p.get("POP_MAX") or 0, p.get("NAME") or ""))

    land_cells: list[list] = []  # [cells, a3, unit_name, cid]
    for root in sorted(groups, key=lambda g: min(groups[g])):
        pix = groups[root]
        cid = meta[root]["cid"]
        tgt = t_target
        k = max(1, round(mass_of(pix) / tgt))
        if k == 1:
            # A group of one province keeps its small islets, but an island of its own size (>= MIN_PROVINCE_PX) is
            # a province: Rhodes must not be absorbed into the Cyclades because the whole South Aegean is light.
            comps1 = components(pix, WIDTH)
            pieces = [c for c in comps1 if len(c) >= MIN_PROVINCE_PX]
            if len(pieces) > 1:
                rest = [i for c in comps1 if len(c) < MIN_PROVINCE_PX for i in c]
                pieces[0] = pieces[0] + rest
            else:
                pieces = [pix]
            for cells in pieces:
                unit_names = Counter(meta[units[i]]["name"] for i in cells)
                land_cells.append([cells, meta[root]["a3"], unit_names.most_common(1)[0][0], cid])
            continue
        comps = components(pix, WIDTH)
        if len(comps) == 1:
            parts = split_component_bfs(comps[0], k, tgt, city_at)
        else:
            # Allocate k seeds across components >= MIN_PROVINCE_PX proportional to area
            big = [c for c in comps if len(c) >= MIN_PROVINCE_PX] or [comps[0]]
            big_area = sum(mass_of(c) for c in big)
            parts = []
            # Tiny island components stay as small cells to be merged in step 6
            for c in comps:
                if c not in big:
                    parts.append(c)
            rem_k = k
            for idx_c, c in enumerate(big):
                if idx_c == len(big) - 1:
                    kc = max(1, rem_k)
                else:
                    kc = max(1, round(k * mass_of(c) / big_area))
                    rem_k = max(1, rem_k - kc)
                parts.extend(split_component_bfs(c, kc, tgt, city_at))
        for cells in parts:
            unit_names = Counter(meta[units[i]]["name"] for i in cells)
            land_cells.append([cells, meta[root]["a3"], unit_names.most_common(1)[0][0], cid])
    print(f"Split groups -> {len(land_cells)} raw land cells in {time.time() - t3:.2f}s")

    # 6. Merge tiny slivers/islands (< MIN_PROVINCE_PX, excluding micro-states) into nearest same-country land
    t4 = time.time()
    by_a3: dict[str, list[int]] = defaultdict(list)
    for idx_c, (_, a3, _, _) in enumerate(land_cells):
        by_a3[a3].append(idx_c)

    for a3, idxs in by_a3.items():
        if a3 in MICRO_STATES or len(idxs) <= 1:
            continue
        # Precompute centroids
        cents = {}
        for m in idxs:
            c = land_cells[m][0]
            cents[m] = [sum(i % WIDTH for i in c) / len(c), sum(i // WIDTH for i in c) / len(c)]
        while True:
            small = [m for m in idxs if land_cells[m][0] and len(land_cells[m][0]) < MIN_PROVINCE_PX]
            if not small:
                break
            alive = [m for m in idxs if land_cells[m][0]]
            if len(alive) <= 1:
                break
            m_small = min(small, key=lambda m: (len(land_cells[m][0]), m))
            cx0, cy0 = cents[m_small]
            tgt = min(
                (m for m in alive if m != m_small),
                key=lambda m: ((cents[m][0] - cx0) ** 2 + (cents[m][1] - cy0) ** 2, m),
            )
            n_t = len(land_cells[tgt][0])
            n_s = len(land_cells[m_small][0])
            cents[tgt][0] = (cents[tgt][0] * n_t + cx0 * n_s) / (n_t + n_s)
            cents[tgt][1] = (cents[tgt][1] * n_t + cy0 * n_s) / (n_t + n_s)
            land_cells[tgt][0].extend(land_cells[m_small][0])
            land_cells[m_small][0] = []

    prov = [0] * N_PIX
    provinces = []
    for cells, a3, unit_name, cid in land_cells:
        if not cells:
            continue
        idx = len(provinces) + 1
        for i in cells:
            prov[i] = idx
        provinces.append({
            "idx": idx,
            "kind": "land",
            "a3": a3,
            "unit": unit_name,
            "continent": cid,
            "px": len(cells),
            "cx": round(sum(i % WIDTH for i in cells) / len(cells), 2),
            "cy": round(sum(i // WIDTH for i in cells) / len(cells), 2),
        })
    for c in lake_comps:
        idx = len(provinces) + 1
        for i in c:
            prov[i] = idx
        provinces.append({
            "idx": idx,
            "kind": "lake",
            "a3": None,
            "unit": None,
            "continent": 0,
            "px": len(c),
            "cx": round(sum(i % WIDTH for i in c) / len(c), 2),
            "cy": round(sum(i // WIDTH for i in c) / len(c), 2),
        })
    print(f"Merged tiny slivers -> {len(provinces)} land+lake provinces in {time.time() - t4:.2f}s")

    # 7. Sea assignment
    t5 = time.time()
    queue: deque[int] = deque()
    kinds: dict[int, str] = {}
    if own_mode:
        seeds = own_sea_seeds(prov)
        for k, i in enumerate(seeds, start=1):
            prov[i] = -k
            queue.append(i)
        print(f"Own sea: {len(seeds)} seeds in {time.time() - t5:.2f}s")
    else:
        colour_to_pid = {}
        for line in (DATA / "map/definition.csv").read_text(encoding="utf-8", errors="replace").splitlines():
            f = line.split(";")
            if len(f) >= 8 and f[0].strip().isdigit():
                pid = int(f[0])
                colour_to_pid[(int(f[1]), int(f[2]), int(f[3]))] = pid
                kinds[pid] = f[4].strip()

        sea_lut = [0] * (1 << 24)
        for (r, g, b), pid in colour_to_pid.items():
            if kinds.get(pid) == "sea":
                sea_lut[(r << 16) | (g << 8) | b] = pid

        raw = Image.open(DATA / "map/provinces.bmp").convert("RGB").tobytes()
        mv = memoryview(raw)
        for i in range(N_PIX):
            if prov[i] == 0:
                ri = i * 3
                old_sea = sea_lut[(mv[ri] << 16) | (mv[ri + 1] << 8) | mv[ri + 2]]
                if old_sea:
                    prov[i] = -old_sea
                    queue.append(i)

    while queue:
        i = queue.popleft()
        x = i % WIDTH
        val = prov[i]
        left_j = i - 1 if x > 0 else i + WIDTH - 1
        right_j = i + 1 if x + 1 < WIDTH else i - WIDTH + 1
        for j in (left_j, right_j, i - WIDTH if i >= WIDTH else -1, i + WIDTH if i + WIDTH < N_PIX else -1):
            if j >= 0 and prov[j] == 0:
                prov[j] = val
                queue.append(j)

    stranded = [i for i in range(N_PIX) if prov[i] == 0]
    stranded_comps = components(stranded, WIDTH)
    stranded_lakes = 0
    stranded_merged = 0
    next_own_sea = max((-v for v in prov if v < 0), default=0) + 1 if own_mode else 0
    for c in stranded_comps:
        if own_mode and len(c) >= LAKE_MIN:
            for i in c:
                prov[i] = -next_own_sea
            next_own_sea += 1
        elif len(c) >= LAKE_MIN:
            idx = len(provinces) + 1
            for i in c:
                prov[i] = idx
            provinces.append({
                "idx": idx,
                "kind": "lake",
                "a3": None,
                "unit": None,
                "continent": 0,
                "px": len(c),
                "cx": round(sum(i % WIDTH for i in c) / len(c), 2),
                "cy": round(sum(i // WIDTH for i in c) / len(c), 2),
            })
            lake_comps.append(c)
            stranded_lakes += 1
        else:
            for i in c:
                x, y = i % WIDTH, i // WIDTH
                best = 0
                for rad in range(1, 60):
                    for j in (
                        i - rad if x - rad >= 0 else -1,
                        i + rad if x + rad < WIDTH else -1,
                        i - rad * WIDTH if y - rad >= 0 else -1,
                        i + rad * WIDTH if y + rad < HEIGHT else -1,
                    ):
                        if j >= 0 and prov[j] > 0:
                            best = prov[j]
                            break
                    if best:
                        break
                if best:
                    prov[i] = best
                    provinces[best - 1]["px"] += 1
                    stranded_merged += 1

    sea_ids = Counter(-p for p in prov if p < 0)
    all_old_sea = set(sea_ids) if own_mode else {pid for pid, k in kinds.items() if k == "sea"}
    lost_sea = sorted(all_old_sea - set(sea_ids))
    print(
        f"Assigned sea in {time.time() - t5:.2f}s "
        f"(used={len(sea_ids)}, lost={len(lost_sea)}, stranded_lakes={stranded_lakes}, stranded_merged={stranded_merged})"
    )

    # 8. Save preview PNG, lossless 24-bit prov PNG, stats, and JSON
    t6 = time.time()
    # Lossless 24-bit signed encoding: val = prov + 0x800000
    prov_bytes = bytearray(N_PIX * 3)
    prev_bytes = bytearray(N_PIX * 3)
    # Precompute preview colours per province id
    land_col = {}
    for p in provinces:
        if p["kind"] == "lake":
            land_col[p["idx"]] = (65, 120, 200)
        else:
            hsh = (p["idx"] * 2654435761) & 0xFFFFFF
            land_col[p["idx"]] = (90 + (hsh & 0x7F), 95 + ((hsh >> 8) & 0x7F), 80 + ((hsh >> 16) & 0x5F))

    for i in range(N_PIX):
        pv = prov[i]
        enc = pv + 0x800000
        bi = i * 3
        prov_bytes[bi] = (enc >> 16) & 0xFF
        prov_bytes[bi + 1] = (enc >> 8) & 0xFF
        prov_bytes[bi + 2] = enc & 0xFF
        if pv < 0:
            hsh = ((-pv) * 2654435761) & 0xFFFFFF
            r, g, b = 20 + (hsh & 0x1F), 45 + ((hsh >> 8) & 0x2F), 95 + ((hsh >> 16) & 0x3F)
        elif pv > 0:
            r, g, b = land_col[pv]
        else:
            r, g, b = 0, 0, 0
        # Darken 1-px province borders
        x = i % WIDTH
        if (x + 1 < WIDTH and prov[i + 1] != pv) or (i + WIDTH < N_PIX and prov[i + WIDTH] != pv):
            r //= 2
            g //= 2
            b //= 2
        prev_bytes[bi] = r
        prev_bytes[bi + 1] = g
        prev_bytes[bi + 2] = b

    Image.frombytes("RGB", (WIDTH, HEIGHT), bytes(prov_bytes)).save(OUT / "global-stage2-prov.png")
    Image.frombytes("RGB", (WIDTH, HEIGHT), bytes(prev_bytes)).save(OUT / "global-stage2-provinces.png")

    land_provs = [p for p in provinces if p["kind"] == "land"]
    land_sizes = sorted(p["px"] for p in land_provs)
    by_cont = defaultdict(list)
    for p in land_provs:
        by_cont[p["continent"]].append(p["px"])
    per_country = Counter(p["a3"] for p in land_provs)

    lines = [
        "Global Stage 2: worldwide province partitioning",
        f"Land provinces: {len(land_provs):,} (design target {TARGET_PROVINCES:,})",
        f"  size px: median {land_sizes[len(land_sizes) // 2]}, min {land_sizes[0]}, max {land_sizes[-1]}, "
        f"under 20 px: {sum(s < 20 for s in land_sizes)}",
        f"Lakes: {len(lake_comps)} (>= {LAKE_MIN} px)",
        f"Sea provinces used: {len(sea_ids)} / {len(all_old_sea)} "
        f"(lost: {len(lost_sea)}, stranded->lake: {stranded_lakes}, stranded->land px: {stranded_merged})",
        "",
        "Per-continent land provinces:",
    ]
    cont_summary = {}
    for cid in range(1, 8):
        arr = sorted(by_cont[cid])
        med_px = arr[len(arr) // 2] if arr else 0
        lines.append(
            f"  {cid} ({CONT_NAMES[cid]:<13s}): new={len(arr):4d}, "
            f"med={med_px:4d} px, min={arr[0] if arr else 0}, max={arr[-1] if arr else 0}"
        )
        cont_summary[CONT_NAMES[cid]] = {
            "id": cid,
            "new_provinces": len(arr),
            "median_px": med_px,
        }
    lines += [
        "",
        "Top 20 countries by province count: " + ", ".join(f"{k} {v}" for k, v in per_country.most_common(20)),
    ]
    (OUT / "global-stage2-stats.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (OUT / "global-stage2.json").write_text(
        json.dumps(
            {
                "w": WIDTH,
                "h": HEIGHT,
                "projection": proj_cfg,
                "prov_file": "global-stage2-prov.png",
                "preview_file": "global-stage2-provinces.png",
                "land_provinces": len(land_provs),
                "lake_provinces": len(lake_comps),
                "sea_provinces_used": len(sea_ids),
                "per_continent": cont_summary,
                "provinces": provinces,
            },
            separators=(",", ":"),
        ),
        encoding="utf-8",
    )
    print(f"Saved outputs in {time.time() - t6:.2f}s (total {time.time() - t0:.2f}s)")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
