"""Global map prototype stage 1: global projection fit and full-canvas rasterisation.

Usage:
    python -I scripts/map_gen/global_stage1.py          # fit against the original map (legacy)
    python -I scripts/map_gen/global_stage1.py --own    # engine shader mapping only, reads no game-data

Reads `game-data/` read-only and Natural Earth 10m GeoJSONs under
`target/map-data/natural-earth/`. Writes outputs to `target/map-proto/out/`:
    global-stage1.png       5632x2048 visual land/sea/lake/continent preview
    global-stage1-mask.png  5632x2048 8-bit mask (0=sea, 1..7=land continent, 8=lake)
    global-stage1-stats.txt worldwide & per-continent VP residuals and land/sea agreement
    global-stage1.json      fitted projection parameters and summary metrics
"""
import argparse
import json
import os
import math
import re
import time
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "game-data"
NE = ROOT / "target/map-data/natural-earth"
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))

WIDTH = 5632
HEIGHT = 2048

# Shader piecewise latitude mapping from src/gpu/map.wgsl
Z_ROWS = [0.0, 120.0, 650.0, 1150.0, 1565.0, 1733.0, 1958.0, 2048.0]
Z_LATS = [-45.0, -34.0, 0.0, 30.0, 52.0, 60.0, 69.0, 73.0]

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

CONT_COLORS = {
    0: (28, 56, 110),     # sea
    1: (115, 165, 110),   # europe
    2: (165, 145, 95),    # north_america
    3: (110, 155, 130),   # south_america
    4: (185, 125, 95),    # australia
    5: (190, 170, 105),   # africa
    6: (155, 165, 100),   # asia
    7: (195, 150, 115),   # middle_east
    8: (65, 120, 200),    # lake
}


def shader_xy(lon: float, lat: float) -> tuple[float, float]:
    """Forward of the shader mapping in src/gpu/map.wgsl (top-origin y)."""
    x = lon * 15.64 + 2794.0
    for i in range(len(Z_LATS) - 1):
        if lat <= Z_LATS[i + 1] or i == len(Z_LATS) - 2:
            t = (lat - Z_LATS[i]) / (Z_LATS[i + 1] - Z_LATS[i])
            z = Z_ROWS[i] + t * (Z_ROWS[i + 1] - Z_ROWS[i])
            return x, HEIGHT - z
    raise AssertionError


def inv_shader_y(y: float) -> float:
    """Inverse of shader_xy's latitude mapping: top-origin y -> lat."""
    z = HEIGHT - y
    for i in range(len(Z_ROWS) - 1):
        if z <= Z_ROWS[i + 1] or i == len(Z_ROWS) - 2:
            t = (z - Z_ROWS[i]) / (Z_ROWS[i + 1] - Z_ROWS[i])
            return Z_LATS[i] + t * (Z_LATS[i + 1] - Z_LATS[i])
    raise AssertionError


def poly_is_americas(ring: list[list[float]]) -> bool:
    """Classify a whole polygon as Americas (shifted north) vs Rest of World.

    Classifying per-polygon avoids splitting Greenland (lon -30) or Chukotka (lon -169).
    """
    lons = [c[0] for c in ring]
    lats = [c[1] for c in ring]
    mn_lon, mx_lon = min(lons), max(lons)
    mx_lat = max(lats)
    if mx_lon > -10.0:
        return False  # Eurasia, Africa, Australia, etc. (includes Chukotka)
    if mx_lon < -120.0 and mx_lat < 30.0:
        return False  # Hawaii, French Polynesia, Samoa, Pitcairn
    if mx_lon >= -29.0 and mn_lon >= -32.0 and mx_lat < 68.0:
        return False  # Iceland, Azores, Cape Verde, Madeira, Canaries
    return True


def solve(rows: list[list[float]], ys: list[float]) -> list[float]:
    """Ordinary least squares via normal equations with partial pivoting."""
    n = len(rows[0])
    a = [[sum(r[i] * r[j] for r in rows) for j in range(n)] for i in range(n)]
    b = [sum(r[i] * y for r, y in zip(rows, ys)) for i in range(n)]
    for c in range(n):
        piv = max(range(c, n), key=lambda k: abs(a[k][c]))
        a[c], a[piv], b[c], b[piv] = a[piv], a[c], b[piv], b[c]
        for k in range(c + 1, n):
            f = a[k][c] / a[c][c]
            for j in range(c, n):
                a[k][j] -= f * a[c][j]
            b[k] -= f * b[c]
    x = [0.0] * n
    for c in range(n - 1, -1, -1):
        x[c] = (b[c] - sum(a[c][j] * x[j] for j in range(c + 1, n))) / a[c][c]
    return x


def fold(s: str) -> str:
    s = unicodedata.normalize("NFKD", s).encode("ascii", "ignore").decode().lower()
    return re.sub(r"[^a-z]", "", s)


def iter_trim(pts, fx_fn, fy_fn, init_max=None):
    """Iteratively fit (ax, ay) and trim VP name-mismatch outliers."""
    keep = [p for p in pts if init_max is None or p[9] < init_max]
    ax = ay = res = None
    for _ in range(5):
        ax = solve([fx_fn(p[3], p[4]) for p in keep], [p[5] for p in keep])
        ay = solve([fy_fn(p[3], p[4]) for p in keep], [p[6] for p in keep])
        res = [
            math.hypot(
                sum(a * v for a, v in zip(ax, fx_fn(p[3], p[4]))) - p[5],
                sum(a * v for a, v in zip(ay, fy_fn(p[3], p[4]))) - p[6],
            )
            for p in keep
        ]
        med = sorted(res)[len(res) // 2]
        lim = max(25.0, 3.5 * med)
        nxt = [p for p, r in zip(keep, res) if r <= lim]
        if len(nxt) == len(keep):
            break
        keep = nxt
    return keep, ax, ay, res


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


def ring_area(ring: list[list[float]]) -> float:
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:])))


class GlobalProjection:
    """Separable global projection with Americas north-shift matching provinces.bmp."""

    def __init__(self, ax: list[float], row_y: list[float], am_y: list[float]):
        self.ax = ax          # [x0, x1] -> x = x0 + x1 * lon
        self.row_y = row_y    # [b0, b1] -> y = b0 + b1 * shader_y(lat)
        self.am_y = am_y      # [c0, c1, c2] -> y = c0 + c1 * lat + c2 * lat^2

    def forward(self, lon: float, lat: float, americas: bool = False) -> tuple[float, float]:
        x = self.ax[0] + self.ax[1] * lon
        if americas:
            y = self.am_y[0] + self.am_y[1] * lat + self.am_y[2] * lat * lat
        else:
            _, sy = shader_xy(lon, lat)
            y = self.row_y[0] + self.row_y[1] * sy
        return x, y

    def inverse(self, x: float, y: float, americas: bool = False) -> tuple[float, float]:
        lon = (x - self.ax[0]) / self.ax[1]
        if americas:
            c0, c1, c2 = self.am_y
            disc = max(0.0, c1 * c1 - 4.0 * c2 * (c0 - y))
            # dy/dlat < 0, so take the root with +sqrt(disc) when c2 < 0
            lat = (-c1 - math.sqrt(disc)) / (2.0 * c2) if abs(c2) > 1e-12 else (y - c0) / c1
        else:
            sy = (y - self.row_y[0]) / self.row_y[1]
            lat = inv_shader_y(sy)
        return lon, lat


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--own", action="store_true", help="use the engine shader mapping; read no game-data")
    own = ap.parse_args().own
    if own:
        main_own()
        return
    main_legacy()


def main_own():
    """Independent mode: the engine's own lon/lat mapping, no original provinces or cities."""
    t0 = time.time()
    OUT.mkdir(parents=True, exist_ok=True)
    proj = GlobalProjection([2794.0, 15.64], [0.0, 1.0], [0.0, 0.0, 0.0])
    land_b, lake_b, cont_b, poly_b = rasterise(proj, force_row=True)
    (OUT / "global-stage1-polys.bin").write_bytes(poly_b)  # int32 per pixel, native order
    mask_b = bytearray(WIDTH * HEIGHT)
    preview_b = bytearray(WIDTH * HEIGHT * 3)
    color_lut = [CONT_COLORS[i] for i in range(9)]
    land_px = lake_px = 0
    for p in range(WIDTH * HEIGHT):
        if lake_b[p]:
            mval = 8
            lake_px += 1
        elif land_b[p]:
            mval = cont_b[p] or 6
            land_px += 1
        else:
            mval = 0
        mask_b[p] = mval
        preview_b[p * 3 : p * 3 + 3] = bytes(color_lut[mval])
    Image.frombytes("L", (WIDTH, HEIGHT), bytes(mask_b)).save(OUT / "global-stage1-mask.png")
    Image.frombytes("RGB", (WIDTH, HEIGHT), bytes(preview_b)).save(OUT / "global-stage1.png")
    payload = {
        "width": WIDTH,
        "height": HEIGHT,
        "mode": "own",
        "projection": {
            "x_coeffs": [2794.0, 15.64],
            "row_y_coeffs": [0.0, 1.0],
            "americas_y_coeffs": [0.0, 0.0, 0.0],
            "z_rows": Z_ROWS,
            "z_lats": Z_LATS,
            "americas_rule": "none",
        },
        "continents": CONT_NAMES,
        "mask_file": "global-stage1-mask.png",
        "preview_file": "global-stage1.png",
        "land_px": land_px,
        "lake_px": lake_px,
    }
    (OUT / "global-stage1.json").write_text(json.dumps(payload, indent=2), encoding="utf-8")
    print(f"own projection: land {land_px:,} px, lake {lake_px:,} px, {time.time() - t0:.1f}s")


def rasterise(proj, force_row=False):
    """Rasterise Natural Earth land, lakes and continents; returns (land, lake, continent) byte planes."""

    def is_am(ring):
        return False if force_row else poly_is_americas(ring)

    land_img = Image.new("L", (WIDTH, HEIGHT), 0)
    land_draw = ImageDraw.Draw(land_img)
    # Which Natural Earth land polygon covers each pixel (0 = none): lets later stages tell a real island from
    # an island the rasteriser has fused to its neighbour.
    poly_img = Image.new("I", (WIDTH, HEIGHT), 0)
    poly_draw = ImageDraw.Draw(poly_img)
    poly_id = 0
    for feat in json.loads((NE / "ne_10m_land.geojson").read_text(encoding="utf-8"))["features"]:
        g = feat["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        for poly in polys:
            if len(poly[0]) < 3:
                continue
            am = is_am(poly[0])
            poly_id += 1
            land_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in poly[0]], fill=1)
            poly_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in poly[0]], fill=poly_id)
            for hole in poly[1:]:
                if len(hole) >= 3:
                    land_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in hole], fill=0)
                    poly_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in hole], fill=0)

    lake_img = Image.new("L", (WIDTH, HEIGHT), 0)
    lake_draw = ImageDraw.Draw(lake_img)
    for feat in json.loads((NE / "ne_10m_lakes.geojson").read_text(encoding="utf-8"))["features"]:
        g = feat["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        for poly in polys:
            if len(poly[0]) < 3:
                continue
            am = is_am(poly[0])
            lake_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in poly[0]], fill=1)
            for hole in poly[1:]:
                if len(hole) >= 3:
                    lake_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in hole], fill=0)

    cont_feats = []
    for feat in json.loads((NE / "ne_10m_admin_0_countries.geojson").read_text(encoding="utf-8"))["features"]:
        cid = continent_id(feat["properties"])
        if cid == 0:
            continue
        g = feat["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        area = sum(ring_area(p[0]) for p in polys if len(p[0]) >= 3)
        cont_feats.append((area, cid, polys))
    cont_feats.sort(key=lambda t: -t[0])
    cont_img = Image.new("L", (WIDTH, HEIGHT), 0)
    cont_draw = ImageDraw.Draw(cont_img)
    for _, cid, polys in cont_feats:
        for poly in polys:
            if len(poly[0]) < 3:
                continue
            am = is_am(poly[0])
            cont_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in poly[0]], fill=cid)
            for hole in poly[1:]:
                if len(hole) >= 3:
                    cont_draw.polygon([proj.forward(lon, lat, americas=am) for lon, lat in hole], fill=0)

    return land_img.tobytes(), lake_img.tobytes(), cont_img.tobytes(), poly_img.tobytes()


def main_legacy():
    t0 = time.time()
    OUT.mkdir(parents=True, exist_ok=True)

    # 1. Load original provinces.bmp + definition.csv
    colour_to_pid = {}
    kinds = {}
    conts = {}
    for line in (DATA / "map/definition.csv").read_text(encoding="utf-8", errors="replace").splitlines():
        f = line.split(";")
        if len(f) < 8 or not f[0].strip().isdigit():
            continue
        pid = int(f[0])
        colour_to_pid[(int(f[1]), int(f[2]), int(f[3]))] = pid
        kinds[pid] = f[4].strip()
        conts[pid] = int(f[7])

    # Build fast 24-bit RGB -> (kind_code, cont_id) lookup table and compute centroids
    # kind_code: 0=sea, 1=land, 2=lake
    kind_map = {"sea": 0, "land": 1, "lake": 2}
    rgb_lut = bytearray(1 << 24)  # packed (kind_code << 4) | cont_id
    pid_lut = [0] * (1 << 24)
    for (r, g, b), pid in colour_to_pid.items():
        key = (r << 16) | (g << 8) | b
        kc = kind_map.get(kinds.get(pid, "sea"), 0)
        cid = conts.get(pid, 0)
        rgb_lut[key] = (kc << 4) | (cid & 0xF)
        pid_lut[key] = pid

    raw = Image.open(DATA / "map/provinces.bmp").convert("RGB").tobytes()
    sx = Counter()
    sy = Counter()
    cnt = Counter()
    old_packed = bytearray(WIDTH * HEIGHT)
    mv = memoryview(raw)
    for p in range(WIDTH * HEIGHT):
        i = p * 3
        key = (mv[i] << 16) | (mv[i + 1] << 8) | mv[i + 2]
        old_packed[p] = rgb_lut[key]
        pid = pid_lut[key]
        if pid:
            sx[pid] += p % WIDTH
            sy[pid] += p // WIDTH
            cnt[pid] += 1
    cx = {p: sx[p] / cnt[p] for p in cnt}
    cy = {p: sy[p] / cnt[p] for p in cnt}
    print(f"Loaded provinces.bmp & centroids in {time.time() - t0:.2f}s")

    # 2. Match global VP cities against Natural Earth populated places
    names = {}
    for line in (DATA / "localisation/english/victory_points_l_english.yml").read_text(encoding="utf-8-sig").splitlines():
        m = re.match(r'\s*VICTORY_POINTS_(\d+):\d*\s+"(.*)"', line)
        if m:
            names[int(m[1])] = m[2]
    vp = set()
    for path in (DATA / "history/states").glob("*.txt"):
        text = path.read_text(encoding="utf-8-sig", errors="replace")
        for block in re.findall(r"victory_points\s*=\s*\{([^}]*)\}", text):
            nums = block.split()
            vp.update(int(nums[i]) for i in range(0, len(nums) - 1, 2) if nums[i].isdigit())

    places = defaultdict(list)
    for feat in json.loads((NE / "ne_10m_populated_places.geojson").read_text(encoding="utf-8"))["features"]:
        p = feat["properties"]
        lon, lat = p["LONGITUDE"], p["LATITUDE"]
        for key in {fold(p.get("NAME") or ""), fold(p.get("NAMEASCII") or "")} - {""}:
            places[key].append((p.get("POP_MAX") or 0, lon, lat, p.get("NAME")))

    pts = []
    for pid in sorted(vp):
        if pid not in cx:
            continue
        cands = places.get(fold(names.get(pid, "")), [])
        if len(cands) == 1 or (len(cands) > 1 and sorted(cands)[-1][0] > 5 * sorted(cands)[-2][0]):
            _, lon, lat, nm = max(cands)
            shx, shy = shader_xy(lon, lat)
            pts.append((pid, conts.get(pid, 0), nm, lon, lat, cx[pid], cy[pid], shx - cx[pid], shy - cy[pid],
                        math.hypot(shx - cx[pid], shy - cy[pid])))

    # 3. Fit global separable projection:
    #    - Shared linear x(lon) across all kept VP cities
    #    - Non-Americas y = b0 + b1 * shader_y(lat)
    #    - Americas y = c0 + c1 * lat + c2 * lat^2
    row_pts = [p for p in pts if p[1] in (1, 4, 5, 6, 7)]
    am_pts = [p for p in pts if p[1] in (2, 3)]
    keep_r, _, ay_r, _ = iter_trim(
        row_pts,
        lambda lon, lat: [1.0, lon],
        lambda lon, lat: [1.0, shader_xy(lon, lat)[1]],
        init_max=200.0,
    )
    keep_a, _, ay_a, _ = iter_trim(
        am_pts,
        lambda lon, lat: [1.0, lon],
        lambda lon, lat: [1.0, lat, lat * lat],
        init_max=600.0,
    )
    all_keep = keep_r + keep_a
    ax_global = solve([[1.0, p[3]] for p in all_keep], [p[5] for p in all_keep])
    proj = GlobalProjection(ax_global, ay_r, ay_a)

    # Check invertibility roundtrip error on all kept points
    rt_errs = []
    for p in all_keep:
        am = p[1] in (2, 3)
        px, py = proj.forward(p[3], p[4], americas=am)
        ilon, ilat = proj.inverse(px, py, americas=am)
        rt_errs.append(math.hypot(ilon - p[3], ilat - p[4]))

    # Per-continent VP residuals (shader vs fitted)
    med = lambda v: sorted(v)[len(v) // 2]
    p90 = lambda v: sorted(v)[int(len(v) * 0.9)]
    vp_by_cont = defaultdict(list)
    for p in all_keep:
        am = p[1] in (2, 3)
        fx, fy = proj.forward(p[3], p[4], americas=am)
        fit_r = math.hypot(fx - p[5], fy - p[6])
        sh_r = p[9]
        vp_by_cont[p[1]].append((fit_r, sh_r))

    t1 = time.time()
    land_b, lake_b, cont_b, _ = rasterise(proj)
    print(f"Rasterised land/lakes/continents in {time.time() - t1:.2f}s")

    # 5. Compare worldwide & per-continent land/sea/lake agreement
    t2 = time.time()

    mask_b = bytearray(WIDTH * HEIGHT)
    # Build RGB preview bytes directly
    preview_b = bytearray(WIDTH * HEIGHT * 3)
    color_lut = [CONT_COLORS[i] for i in range(9)]

    global_stats = Counter()
    cont_stats = defaultdict(Counter)
    # Map old kind_code (0=sea, 1=land, 2=lake) and new_code (0=sea, 1=land, 2=lake)
    for p in range(WIDTH * HEIGHT):
        op = old_packed[p]
        ok = op >> 4
        oc = op & 0xF
        if lake_b[p]:
            nk = 2
            mval = 8
        elif land_b[p]:
            nk = 1
            mval = cont_b[p] or 6  # fallback to 6 if tiny island outside admin-0
        else:
            nk = 0
            mval = 0
        mask_b[p] = mval
        r, g, b = color_lut[mval]
        pi = p * 3
        preview_b[pi] = r
        preview_b[pi + 1] = g
        preview_b[pi + 2] = b

        global_stats[(ok, nk)] += 1
        ref_c = oc if oc != 0 else (cont_b[p] if nk == 1 else 0)
        cont_stats[ref_c][(ok, nk)] += 1

    Image.frombytes("L", (WIDTH, HEIGHT), bytes(mask_b)).save(OUT / "global-stage1-mask.png")
    Image.frombytes("RGB", (WIDTH, HEIGHT), bytes(preview_b)).save(OUT / "global-stage1.png")
    print(f"Compared & saved images in {time.time() - t2:.2f}s")

    # 6. Write stats and JSON
    total_px = WIDTH * HEIGHT
    agree_px = global_stats[(0, 0)] + global_stats[(1, 1)] + global_stats[(2, 2)]
    land_only_agree = global_stats[(1, 1)] + global_stats[(0, 0)]
    all_fit_r = [r for vs in vp_by_cont.values() for r, _ in vs]
    all_sh_r = [s for vs in vp_by_cont.values() for _, s in vs]

    lines = [
        "Global Stage 1: projection fit & worldwide rasterisation",
        f"VP cities: total={len(vp)}, matched={len(pts)}, kept={len(all_keep)} "
        f"(Non-Americas={len(keep_r)}, Americas={len(keep_a)})",
        f"Projection x(lon) = {ax_global[0]:.4f} + {ax_global[1]:.6f} * lon",
        f"Projection y_non_americas(lat) = {ay_r[0]:.4f} + {ay_r[1]:.6f} * shader_y(lat)",
        f"Projection y_americas(lat) = {ay_a[0]:.4f} + {ay_a[1]:.6f} * lat + {ay_a[2]:.6f} * lat^2",
        f"Roundtrip (lon,lat)->(x,y)->(lon,lat) max error: {max(rt_errs):.2e} deg",
        "",
        f"Worldwide VP residual (fitted): median {med(all_fit_r):.2f} px, p90 {p90(all_fit_r):.2f} px, max {max(all_fit_r):.2f} px",
        f"Worldwide VP residual (raw shader): median {med(all_sh_r):.2f} px, p90 {p90(all_sh_r):.2f} px, max {max(all_sh_r):.2f} px",
        "",
        "Per-continent VP residuals (fitted vs raw shader):",
    ]
    per_cont_summary = {}
    for cid in sorted(vp_by_cont):
        fits = [r for r, _ in vp_by_cont[cid]]
        shs = [s for _, s in vp_by_cont[cid]]
        lines.append(
            f"  {cid} ({CONT_NAMES[cid]:<13s}, n={len(fits):3d}): "
            f"fitted med={med(fits):5.2f} p90={p90(fits):5.2f} max={max(fits):5.2f} | "
            f"shader med={med(shs):6.2f} max={max(shs):6.2f}"
        )
        per_cont_summary[CONT_NAMES[cid]] = {
            "id": cid,
            "vp_kept": len(fits),
            "vp_fitted_median_px": round(med(fits), 2),
            "vp_fitted_p90_px": round(p90(fits), 2),
            "vp_shader_median_px": round(med(shs), 2),
        }

    kname = {0: "sea", 1: "land", 2: "lake"}
    lines += [
        "",
        f"Worldwide pixel agreement (5632x2048 = {total_px:,} px):",
        f"  exact (sea/land/lake): {agree_px:,} / {total_px:,} ({agree_px / total_px:.3%})",
        f"  sea<->sea + land<->land: {land_only_agree:,} / {total_px:,} ({land_only_agree / total_px:.3%})",
        "  confusion (old -> new):",
    ]
    for (ok, nk), v in sorted(global_stats.items()):
        lines.append(f"    {kname[ok]:>4s} -> {kname[nk]:<4s}: {v:>10,}")

    lines.append("")
    lines.append("Per-continent land/sea agreement (by original continent id, or new continent for new land):")
    for cid in range(1, 8):
        st = cont_stats[cid]
        tot = sum(st.values())
        if not tot:
            continue
        ag = st[(1, 1)] + st[(2, 2)]
        old_land = st[(1, 0)] + st[(1, 1)] + st[(1, 2)]
        new_land = st[(0, 1)] + st[(1, 1)] + st[(2, 1)]
        recall = st[(1, 1)] / max(1, old_land)
        prec = st[(1, 1)] / max(1, new_land)
        lines.append(
            f"  {cid} ({CONT_NAMES[cid]:<13s}): old_land={old_land:>7,} new_land={new_land:>7,} "
            f"overlap={st[(1,1)]:>7,} (recall={recall:.2%}, prec={prec:.2%}, exact={ag/tot:.2%})"
        )
        per_cont_summary[CONT_NAMES[cid]].update({
            "old_land_px": old_land,
            "new_land_px": new_land,
            "overlap_land_px": st[(1, 1)],
            "land_recall": round(recall, 4),
            "land_precision": round(prec, 4),
        })

    (OUT / "global-stage1-stats.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")

    payload = {
        "width": WIDTH,
        "height": HEIGHT,
        "projection": {
            "x_coeffs": ax_global,
            "row_y_coeffs": ay_r,
            "americas_y_coeffs": ay_a,
            "z_rows": Z_ROWS,
            "z_lats": Z_LATS,
            "americas_rule": "per-polygon: mx_lon <= -10, not (mx_lon < -120 and mx_lat < 30), not (mx_lon >= -29 and mn_lon >= -32 and mx_lat < 68)",
        },
        "continents": CONT_NAMES,
        "mask_file": "global-stage1-mask.png",
        "preview_file": "global-stage1.png",
        "vp_matched": len(pts),
        "vp_kept": len(all_keep),
        "vp_fitted_median_px": round(med(all_fit_r), 2),
        "vp_shader_median_px": round(med(all_sh_r), 2),
        "worldwide_exact_agreement": round(agree_px / total_px, 5),
        "per_continent": per_cont_summary,
    }
    (OUT / "global-stage1.json").write_text(json.dumps(payload, indent=2), encoding="utf-8")
    print(f"Done in {time.time() - t0:.2f}s")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
