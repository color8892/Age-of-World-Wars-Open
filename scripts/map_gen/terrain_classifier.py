"""Open-data terrain classifier for global-stage2 provinces (pure Python + PIL).

Reads:
  - target/map-proto/out/global-stage2-prov.png (5632x2048 24-bit signed province IDs)
  - target/map-proto/out/global-stage2.json (projection & province metadata)
  - target/map-data/etopo2022/ETOPO_2022_v1_60s_N90W180_surface.tif (21600x10800 float32)
  - target/map-data/koppen-geiger/Beck_KG_V1_present_0p083.tif (Koeppen-Geiger classes 1-30, 4320x2160; Beck et al. 2018, CC BY 4.0)
  - target/map-data/natural-earth/ne_10m_urban_areas.geojson
  - target/map-data/natural-earth/ne_10m_rivers_lake_centerlines.geojson

Outputs:
  - target/map-proto/out/global-terrain.json
  - target/map-proto/out/global-terrain.png
"""

from __future__ import annotations

import array
import csv
import io
import json
import math
import os
import sys
import time
import zipfile
from collections import Counter, defaultdict
from pathlib import Path
from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))
from terrain_palette import TERRAIN_RGB as TERRAIN_COLORS

Image.MAX_IMAGE_PIXELS = None

BIG_CITY_POP = 250_000  # our own tier: the smallest 1936 city that makes a province urban

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target" / "map-proto" / "out"))
DATA = ROOT / "target" / "map-data"

ETOPO_PATH = DATA / "etopo2022" / "ETOPO_2022_v1_60s_N90W180_surface.tif"
KOPPEN_ZIP = DATA / "koppen-geiger" / "Beck_KG_V1.zip"
KOPPEN_MEMBER = "Beck_KG_V1_present_0p083.tif"
KOPPEN_CELLS_PER_DEGREE = 12.0
URBAN_PATH = DATA / "natural-earth" / "ne_10m_urban_areas.geojson"
RIVER_PATH = DATA / "natural-earth" / "ne_10m_rivers_lake_centerlines.geojson"
STAGE2_JSON = OUT / "global-stage2.json"
STAGE2_PROV = OUT / "global-stage2-prov.png"

# Preview colours of global-terrain.png: our own palette (terrain_palette.TERRAIN_RGB, the same colours the
# generated terrain.bmp carries). They are a display choice only; the classification below does not use them.


KOPPEN_CLASSES = ("", "Af", "Am", "Aw", "BWh", "BWk", "BSh", "BSk", "Csa", "Csb", "Csc", "Cwa", "Cwb", "Cwc", "Cfa",
                  "Cfb", "Cfc", "Dsa", "Dsb", "Dsc", "Dsd", "Dwa", "Dwb", "Dwc", "Dwd", "Dfa", "Dfb", "Dfc", "Dfd",
                  "ET", "EF")  # legend.txt of Beck et al. (2018): the value of a cell is its index here


def load_koppen() -> tuple[bytes, int]:
    """The present-day Koeppen-Geiger class of every 1/12 degree cell (row 0 = 90N, column 0 = 180W), and its width."""
    with zipfile.ZipFile(KOPPEN_ZIP) as archive, archive.open(KOPPEN_MEMBER) as member:
        image = Image.open(io.BytesIO(member.read()))
    assert image.mode == "P" and image.size == (4320, 2160), (image.mode, image.size)
    return image.tobytes(), image.size[0]


def koppen_at(grid: bytes, width: int, lon: float, lat: float, reach: int = 0) -> int:
    """Class at a point; with `reach` > 0 and no class there (sea), the nearest class within that many cells."""
    col = int((lon + 180.0) * KOPPEN_CELLS_PER_DEGREE) % width
    row = max(0, min(width // 2 - 1, int((90.0 - lat) * KOPPEN_CELLS_PER_DEGREE)))
    for r in range(reach + 1):
        for dy in range(-r, r + 1):
            for dx in range(-r, r + 1):
                if max(abs(dx), abs(dy)) != r:
                    continue
                y = row + dy
                if 0 <= y < width // 2 and (v := grid[y * width + (col + dx) % width]):
                    return v
    return 0


def shader_y(lat: float, z_rows: list[float], z_lats: list[float], height: int) -> float:
    for i in range(len(z_lats) - 1):
        if lat <= z_lats[i + 1] or i == len(z_lats) - 2:
            t = (lat - z_lats[i]) / (z_lats[i + 1] - z_lats[i])
            z = z_rows[i] + t * (z_rows[i + 1] - z_rows[i])
            return height - z
    raise AssertionError


def inv_shader_y(y: float, z_rows: list[float], z_lats: list[float], height: int) -> float:
    z = height - y
    for i in range(len(z_rows) - 1):
        if z <= z_rows[i + 1] or i == len(z_rows) - 2:
            t = (z - z_rows[i]) / (z_rows[i + 1] - z_rows[i])
            return z_lats[i] + t * (z_lats[i + 1] - z_lats[i])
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


def make_proj(proj_cfg: dict, height: int):
    ax = proj_cfg["x_coeffs"]
    ry = proj_cfg["row_y_coeffs"]
    ay = proj_cfg["americas_y_coeffs"]
    zr = proj_cfg["z_rows"]
    zl = proj_cfg["z_lats"]
    shift = proj_cfg.get("americas_rule") != "none"

    def fwd(lon: float, lat: float, americas: bool) -> tuple[float, float]:
        x = ax[0] + ax[1] * lon
        if americas and shift:
            y = ay[0] + ay[1] * lat + ay[2] * lat * lat
        else:
            y = ry[0] + ry[1] * shader_y(lat, zr, zl, height)
        return x, y

    def inv(x: float, y: float, americas: bool) -> tuple[float, float]:
        lon = (x - ax[0]) / ax[1]
        if americas and shift:
            c0, c1, c2 = ay
            disc = max(0.0, c1 * c1 - 4.0 * c2 * (c0 - y))
            lat = (-c1 - math.sqrt(disc)) / (2.0 * c2) if abs(c2) > 1e-12 else (y - c0) / c1
        else:
            sy = (y - ry[0]) / ry[1]
            lat = inv_shader_y(sy, zr, zl, height)
        return lon, lat

    return fwd, inv


def rasterize_geojson_masks(width: int, height: int, fwd) -> tuple[bytes, bytes]:
    urban_img = Image.new("L", (width, height), 0)
    udraw = ImageDraw.Draw(urban_img)
    urban_gj = json.loads(URBAN_PATH.read_text(encoding="utf-8"))
    for feat in urban_gj["features"]:
        geom = feat.get("geometry")
        if not geom:
            continue
        polys = [geom["coordinates"]] if geom["type"] == "Polygon" else geom["coordinates"]
        for poly in polys:
            if not poly or len(poly[0]) < 3:
                continue
            am = poly_is_americas(poly[0])
            udraw.polygon([fwd(lon, lat, am) for lon, lat in poly[0]], fill=1)
            for hole in poly[1:]:
                if len(hole) >= 3:
                    udraw.polygon([fwd(lon, lat, am) for lon, lat in hole], fill=0)

    river_img = Image.new("L", (width, height), 0)
    rdraw = ImageDraw.Draw(river_img)
    river_gj = json.loads(RIVER_PATH.read_text(encoding="utf-8"))
    for feat in river_gj["features"]:
        geom = feat.get("geometry")
        if not geom:
            continue
        lines = [geom["coordinates"]] if geom["type"] == "LineString" else geom["coordinates"]
        for line in lines:
            if len(line) < 2:
                continue
            am = poly_is_americas(line)
            pts = [fwd(lon, lat, am) for lon, lat in line]
            rdraw.line(pts, fill=1, width=3)

    return urban_img.tobytes(), river_img.tobytes()


def classify_biome(lon: float, lat: float, med_elev: float, med_relief: float,
                   urban_frac: float, river_frac: float, px: int, big_city: bool, climate: int = 0) -> str:
    # 1. Urban centres: a province that held a city of BIG_CITY_POP or more in 1936 and is built up around it
    #    (today's urban footprints alone no longer make a province urban)
    if big_city and (urban_frac >= 0.08 or px <= 300):
        return "urban"

    # 2. Topographic relief -> mountain / hills
    if med_elev >= 1650.0 or med_relief >= 450.0:
        return "mountain"
    if med_relief >= 135.0 or (med_elev >= 650.0 and med_relief >= 75.0):
        return "hills"

    # 3. Marsh / major wetlands & flat river deltas / peatlands
    if med_relief <= 24.0 and 0.0 <= med_elev <= 160.0:
        if river_frac >= 0.24:
            return "marsh"
        # Pripyat marshes, West Siberian peatlands, Hudson Bay lowlands, Pantanal, Sudd
        if (50.0 <= lat <= 53.0 and 23.0 <= lon <= 32.0 and med_relief <= 15.0) or \
           (57.0 <= lat <= 66.0 and 62.0 <= lon <= 84.0 and med_relief <= 18.0) or \
           (51.0 <= lat <= 57.0 and -90.0 <= lon <= -79.0 and med_relief <= 18.0) or \
           (-20.0 <= lat <= -15.0 and -59.0 <= lon <= -55.0 and med_relief <= 18.0) or \
           (6.0 <= lat <= 10.0 and 29.0 <= lon <= 33.0 and med_relief <= 18.0):
            return "marsh"

    # 4. Climate (Koeppen-Geiger class of the province's land samples, 0 = none found): the lowland parts of the
    #    temperate and cold zones are farmland, the rest forest; tropical wet is jungle, savannah and steppe plains.
    lowland = med_elev < 500.0 and med_relief < 60.0
    name = KOPPEN_CLASSES[climate] if 0 < climate < len(KOPPEN_CLASSES) else ""
    if name in ("BWh", "BWk"):
        return "desert"
    if name in ("Af", "Am"):
        return "jungle"
    if name in ("Aw", "BSh", "BSk", "ET", "EF"):
        return "plains"
    if name.startswith("Cs"):
        return "plains"
    if name[:1] in ("C", "D"):
        if lowland and name[2:3] in ("a", "b"):
            return "plains"
        return "forest"
    return "plains"


def main():
    t0 = time.time()
    meta = json.loads(STAGE2_JSON.read_text(encoding="utf-8"))
    width, height = meta["w"], meta["h"]
    n_pix = width * height
    fwd, inv = make_proj(meta["projection"], height)

    print("Loading global-stage2-prov.png...")
    prov_raw = Image.open(STAGE2_PROV).convert("RGB").tobytes()
    prov = array.array("i", [0]) * n_pix
    for i in range(n_pix):
        bi = i * 3
        prov[i] = ((prov_raw[bi] << 16) | (prov_raw[bi + 1] << 8) | prov_raw[bi + 2]) - 0x800000
    del prov_raw

    # Provinces holding a 1936 city of BIG_CITY_POP or more (the table of fetch_cities_1936)
    big_city_provs: set[int] = set()
    cities_path = DATA / "cities-1936" / "cities_1936.csv"
    with cities_path.open(encoding="utf-8", newline="") as fh:
        for row in csv.DictReader(fh):
            if int(row["pop_1936"] or 0) < BIG_CITY_POP:
                continue
            clon, clat = float(row["lon"]), float(row["lat"])
            cx, cy = fwd(clon, clat, -169.0 <= clon <= -30.0 and clat > -57.0)
            xi, yi = int(cx), int(cy)
            if 0 <= xi < width and 0 <= yi < height and prov[yi * width + xi] > 0:
                big_city_provs.add(prov[yi * width + xi])
    print(f"Provinces with a 1936 city of {BIG_CITY_POP:,} or more: {len(big_city_provs)}")

    print("Rasterizing Natural Earth urban & river masks...")
    urban_mask, river_mask = rasterize_geojson_masks(width, height, fwd)

    print("Loading Koeppen-Geiger classes...")
    koppen, koppen_w = load_koppen()
    climate_hits: dict[int, list[int]] = defaultdict(lambda: [0] * len(KOPPEN_CLASSES))

    print("Loading ETOPO 2022 60s GeoTIFF...")
    etopo_im = Image.open(ETOPO_PATH)
    etopo_bytes = etopo_im.tobytes()
    etopo = memoryview(etopo_bytes).cast("f")
    ew, eh = etopo_im.size  # 21600, 10800

    # Accumulate per-province stats (stride 1 for small, stride 2 for large)
    land_provs = {p["idx"]: p for p in meta["provinces"] if p["kind"] == "land"}
    elev_samples: dict[int, list[float]] = defaultdict(list)
    relief_samples: dict[int, list[float]] = defaultdict(list)
    urban_hits: Counter[int] = Counter()
    river_hits: Counter[int] = Counter()
    total_hits: Counter[int] = Counter()

    print("Sampling ETOPO & masks across land provinces...")
    for y in range(height):
        row_off = y * width
        for x in range(width):
            idx = row_off + x
            pv = prov[idx]
            if pv not in land_provs:
                continue
            total_hits[pv] += 1
            if urban_mask[idx]:
                urban_hits[pv] += 1
            if river_mask[idx]:
                river_hits[pv] += 1

            # Sample elevation & 5x5 relief (~7.4 km window)
            if ((x + y) & 1) == 0 or land_provs[pv]["px"] < 40:
                pinfo = land_provs[pv]
                cont = pinfo["continent"]
                lon_est = (x - meta["projection"]["x_coeffs"][0]) / meta["projection"]["x_coeffs"][1]
                am = False
                if cont in (2, 3) and -169.0 <= lon_est <= -30.0:
                    _, lat_tmp = inv(x, y, False)
                    if not (lon_est < -120.0 and lat_tmp < 30.0):
                        am = True
                lon, lat = inv(x, y, am)
                ex = int((lon + 180.0) * 60.0) % ew
                ey = max(2, min(eh - 3, int((90.0 - lat) * 60.0)))
                e_center = etopo[ey * ew + ex]
                mn = e_center
                mx = e_center
                for dy in (-2, 0, 2):
                    rbase = (ey + dy) * ew
                    for dx in (-2, 0, 2):
                        v = etopo[rbase + ((ex + dx) % ew)]
                        if v < mn:
                            mn = v
                        if v > mx:
                            mx = v
                k = koppen_at(koppen, koppen_w, lon, lat)
                if k:
                    climate_hits[pv][k] += 1
                elev_samples[pv].append(e_center)
                relief_samples[pv].append(mx - mn)

    del etopo, etopo_bytes

    terrain_map: dict[str, str] = {}
    counts: Counter[str] = Counter()
    for pv, pinfo in land_provs.items():
        es = sorted(elev_samples[pv])
        rs = sorted(relief_samples[pv])
        med_e = es[len(es) // 2] if es else 0.0
        med_r = rs[len(rs) // 2] if rs else 0.0
        n_tot = total_hits[pv] or 1
        u_frac = urban_hits[pv] / n_tot
        r_frac = river_hits[pv] / n_tot

        cont = pinfo["continent"]
        lon_est = (pinfo["cx"] - meta["projection"]["x_coeffs"][0]) / meta["projection"]["x_coeffs"][1]
        am = (cont in (2, 3)) and (-169.0 <= lon_est <= -30.0)
        lon, lat = inv(pinfo["cx"], pinfo["cy"], am)
        if am and lon < -120.0 and lat < 30.0:
            lon, lat = inv(pinfo["cx"], pinfo["cy"], False)

        hist = climate_hits.get(pv)
        if hist and max(hist) > 0:
            climate = hist.index(max(hist))  # the commonest class; the lowest index wins a tie
        else:
            climate = koppen_at(koppen, koppen_w, lon, lat, reach=8)
        terr = classify_biome(lon, lat, med_e, med_r, u_frac, r_frac, pinfo["px"], pv in big_city_provs, climate)
        terrain_map[str(pv)] = terr
        counts[terr] += 1

    out_json = {
        "source": "ETOPO_2022_v1_60s_N90W180_surface.tif + Beck_KG_V1_present_0p083.tif + ne_10m_urban_areas + ne_10m_rivers_lake_centerlines",
        "land_provinces": len(terrain_map),
        "counts": dict(counts),
        "terrain": terrain_map,
    }
    (OUT / "global-terrain.json").write_text(json.dumps(out_json, indent=2), encoding="utf-8")

    # Render preview PNG
    prev = bytearray(n_pix * 3)
    for i in range(n_pix):
        pv = prov[i]
        bi = i * 3
        if pv < 0:
            r, g, b = TERRAIN_COLORS["ocean"]
        elif pv == 0:
            r, g, b = TERRAIN_COLORS["unknown"]
        elif pv in land_provs:
            r, g, b = TERRAIN_COLORS[terrain_map[str(pv)]]
        else:
            r, g, b = TERRAIN_COLORS["lakes"]
        x = i % width
        if (x + 1 < width and prov[i + 1] != pv) or (i + width < n_pix and prov[i + width] != pv):
            r = (r * 3) // 4
            g = (g * 3) // 4
            b = (b * 3) // 4
        prev[bi] = r
        prev[bi + 1] = g
        prev[bi + 2] = b

    Image.frombytes("RGB", (width, height), bytes(prev)).save(OUT / "global-terrain.png")
    print(f"Done in {time.time() - t0:.2f}s. Terrain counts: {dict(counts)}")


if __name__ == "__main__":
    main()
