"""Global map prototype: rasterise Natural Earth 10m rivers into HOI4-compatible rivers.bmp.

Usage:
    python -I target/map-proto/tools/build_rivers.py

Reads (read-only):
    target/map-proto/out/global-stage1.json
    target/map-proto/out/global-stage2.json
    target/map-proto/out/global-stage2-prov.png
    target/map-data/natural-earth/ne_10m_rivers_lake_centerlines.geojson

Writes to target/map-proto/out/:
    global-rivers.bmp        5632x2048 8-bit indexed BMP matching engine rivers.bmp format
    global-rivers.png        5632x2048 visual preview
    global-rivers-stats.txt  river pixel counts, source/flow/merge counts, placement checks
"""
import json
import os
import struct
import time
from collections import Counter
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
NE = ROOT / "target/map-data/natural-earth"
OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))

WIDTH = 5632
HEIGHT = 2048
N_PIX = WIDTH * HEIGHT

IDX_SOURCE = 0
IDX_MERGE = 1
IDX_SPLIT = 2
IDX_LAND = 255
IDX_WATER = 254

# The engine reads only the index values of rivers.bmp (0 source, 1 merge, 2 split, 3..11 widths,
# 254 water, 255 land); the colours are for human viewing. Defined here so no game file is read.
RIVER_COLOURS = {
    0: (0, 255, 0), 1: (255, 0, 0), 2: (255, 252, 0),
    3: (0, 225, 255), 4: (0, 200, 255), 5: (0, 150, 255), 6: (0, 100, 255), 7: (0, 0, 255),
    8: (0, 0, 225), 9: (0, 0, 200), 10: (0, 0, 150), 11: (0, 0, 100),
    254: (122, 122, 122), 255: (255, 255, 255),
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


class GlobalProjection:
    def __init__(self, proj_cfg: dict):
        self.ax = proj_cfg["x_coeffs"]
        self.row_y = proj_cfg["row_y_coeffs"]
        self.am_y = proj_cfg["americas_y_coeffs"]
        self.z_rows = proj_cfg["z_rows"]
        self.z_lats = proj_cfg["z_lats"]
        self.no_americas_shift = proj_cfg.get("americas_rule") == "none"

    def forward(self, lon: float, lat: float, americas: bool = False) -> tuple[float, float]:
        x = self.ax[0] + self.ax[1] * lon
        if americas and not self.no_americas_shift:
            y = self.am_y[0] + self.am_y[1] * lat + self.am_y[2] * lat * lat
        else:
            sy = shader_y(lat, self.z_rows, self.z_lats)
            y = self.row_y[0] + self.row_y[1] * sy
        return x, y


def scalerank_to_width_idx(sr) -> int:
    """Map Natural Earth scalerank (0..10) to rivers.bmp width index (3..11).

    In crates/core: indices 0..6 are small rivers (class 0), 7..11 are large rivers (class 1).
    """
    if sr is None:
        return 3
    if sr <= 2:
        return 11
    if sr == 3:
        return 9
    if sr == 4:
        return 7
    if sr == 5:
        return 6
    if sr == 6:
        return 4
    return 3


def bresenham_4conn(x0: int, y0: int, x1: int, y1: int):
    """Yield 4-connected integer pixels from (x0, y0) to (x1, y1) inclusive."""
    dx = abs(x1 - x0)
    dy = abs(y1 - y0)
    sx = 1 if x0 < x1 else -1
    sy = 1 if y0 < y1 else -1
    x, y = x0, y0
    yield x, y
    err = dx - dy
    while x != x1 or y != y1:
        e2 = 2 * err
        if e2 > -dy and e2 < dx:
            # Diagonal step: emit an orthogonal intermediate pixel for 4-connectivity
            if dx >= dy:
                x += sx
                err -= dy
                yield x, y
                y += sy
                err += dx
            else:
                y += sy
                err += dx
                yield x, y
                x += sx
                err -= dy
        elif e2 > -dy:
            err -= dy
            x += sx
        else:
            err += dx
            y += sy
        yield x, y


def verify_bmp(path: Path, expected_w: int, expected_h: int) -> None:
    data = path.read_bytes()
    assert len(data) >= 54 and data[:2] == b"BM", "not a BMP file"
    offset = struct.unpack_from("<i", data, 10)[0]
    w, h = struct.unpack_from("<ii", data, 18)
    bpp = struct.unpack_from("<H", data, 28)[0]
    comp = struct.unpack_from("<i", data, 30)[0]
    assert bpp == 8 and comp == 0, f"expected uncompressed 8-bit BMP, got bpp={bpp} comp={comp}"
    assert w == expected_w and abs(h) == expected_h, f"size mismatch: {w}x{h}"
    stride = (w + 3) & ~3
    assert len(data) >= offset + stride * abs(h), "truncated BMP"


def main():
    t0 = time.time()
    OUT.mkdir(parents=True, exist_ok=True)

    stage1 = json.loads((OUT / "global-stage1.json").read_text(encoding="utf-8"))
    proj = GlobalProjection(stage1["projection"])

    stage2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    lake_ids = {p["idx"] for p in stage2["provinces"] if p["kind"] == "lake"}

    # Decode global-stage2-prov.png into is_land mask and signed prov_id array
    prov_img = Image.open(OUT / "global-stage2-prov.png").convert("RGB")
    assert prov_img.size == (WIDTH, HEIGHT), f"unexpected prov size: {prov_img.size}"
    prov_raw = prov_img.tobytes()
    is_land = bytearray(N_PIX)
    prov_ids = [0] * N_PIX
    mv = memoryview(prov_raw)
    for i in range(N_PIX):
        j = i * 3
        val = (mv[j] << 16) | (mv[j + 1] << 8) | mv[j + 2]
        pid = val - 0x800000
        prov_ids[i] = pid
        if pid > 0 and pid not in lake_ids:
            is_land[i] = 1

    palette: list[int] = []
    for k in range(256):
        palette.extend(RIVER_COLOURS.get(k, (0, 0, 0)))

    # Initialize output buffer: 255 on land, 254 on water (sea/lake)
    grid = bytearray(IDX_LAND if is_land[i] else IDX_WATER for i in range(N_PIX))

    # Load Natural Earth rivers (exclude Lake Centerlines)
    ne_rivers = json.loads((NE / "ne_10m_rivers_lake_centerlines.geojson").read_text(encoding="utf-8"))
    river_feats = [
        f for f in ne_rivers["features"]
        if f["properties"].get("featurecla") == "River"
    ]
    # Draw narrowest first so wider mainstems win on overlap
    river_feats.sort(key=lambda f: scalerank_to_width_idx(f["properties"].get("scalerank")))

    segments_drawn = 0
    for feat in river_feats:
        w_idx = scalerank_to_width_idx(feat["properties"].get("scalerank"))
        geom = feat["geometry"]
        lines = geom["coordinates"] if geom["type"] == "MultiLineString" else [geom["coordinates"]]
        for coords in lines:
            if len(coords) < 2:
                continue
            am = poly_is_americas(coords)
            pts = []
            for lon, lat in coords:
                fx, fy = proj.forward(lon, lat, americas=am)
                ix = int(round(fx)) % WIDTH
                iy = max(0, min(HEIGHT - 1, int(round(fy))))
                pts.append((ix, iy))
            for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
                if abs(x1 - x0) > WIDTH // 2:
                    continue
                segments_drawn += 1
                for px, py in bresenham_4conn(x0, y0, x1, y1):
                    idx = py * WIDTH + px
                    if is_land[idx]:
                        cur = grid[idx]
                        if cur == IDX_LAND or w_idx > cur:
                            grid[idx] = w_idx

    # Classify sources (0) and merges (1) on land river pixels
    # Snapshot width values before marking 0/1 so neighbor degree checks are clean
    is_riv = bytearray(1 if grid[i] < 254 else 0 for i in range(N_PIX))
    sources = 0
    merges = 0
    for y in range(HEIGHT):
        row_off = y * WIDTH
        for x in range(WIDTH):
            i = row_off + x
            if not is_riv[i]:
                continue
            xm = (x - 1) % WIDTH
            xp = (x + 1) % WIDTH
            n_riv = is_riv[row_off + xm] + is_riv[row_off + xp]
            n_water = (0 if is_land[row_off + xm] else 1) + (0 if is_land[row_off + xp] else 1)
            if y > 0:
                up = (y - 1) * WIDTH + x
                n_riv += is_riv[up]
                if not is_land[up]:
                    n_water += 1
            if y + 1 < HEIGHT:
                dn = (y + 1) * WIDTH + x
                n_riv += is_riv[dn]
                if not is_land[dn]:
                    n_water += 1

            if n_riv == 1 and n_water == 0:
                grid[i] = IDX_SOURCE
                sources += 1
            elif n_riv >= 3:
                # Avoid adjacent merge pixels
                has_adj_merge = (
                    grid[row_off + xm] == IDX_MERGE
                    or grid[row_off + xp] == IDX_MERGE
                    or (y > 0 and grid[(y - 1) * WIDTH + x] == IDX_MERGE)
                    or (y + 1 < HEIGHT and grid[(y + 1) * WIDTH + x] == IDX_MERGE)
                )
                if not has_adj_merge:
                    grid[i] = IDX_MERGE
                    merges += 1

    # Save 8-bit indexed BMP
    out_bmp = OUT / "global-rivers.bmp"
    bmp_img = Image.frombytes("P", (WIDTH, HEIGHT), bytes(grid))
    bmp_img.putpalette(palette)
    bmp_img.save(out_bmp, format="BMP")
    verify_bmp(out_bmp, WIDTH, HEIGHT)

    # Save visual preview PNG (darkened land/water background so rivers pop clearly)
    vis_pal = list(palette)
    vis_pal[IDX_WATER * 3 : IDX_WATER * 3 + 3] = [24, 42, 72]
    vis_pal[IDX_LAND * 3 : IDX_LAND * 3 + 3] = [52, 66, 52]
    vis_img = Image.frombytes("P", (WIDTH, HEIGHT), bytes(grid))
    vis_img.putpalette(vis_pal)
    out_png = OUT / "global-rivers.png"
    vis_img.convert("RGB").save(out_png)

    # Compute stats & placement checks
    counts = Counter(grid)
    river_on_water = sum(1 for i in range(N_PIX) if grid[i] < 254 and not is_land[i])
    total_river_px = sum(c for k, c in counts.items() if k < 254)
    small_px = sum(counts.get(k, 0) for k in range(0, 7))
    large_px = sum(counts.get(k, 0) for k in range(7, 12))

    # Count province borders with river crossings (matching load_river_edges logic)
    river_borders = {}
    for y in range(HEIGHT):
        row_off = y * WIDTH
        for x in range(WIDTH):
            i = row_off + x
            a = prov_ids[i]
            if a == 0:
                continue
            ri = grid[i]
            # right neighbor
            j = row_off + ((x + 1) % WIDTH)
            b = prov_ids[j]
            if b != 0 and a != b:
                r = max((v for v in (ri, grid[j]) if v < 254), default=255)
                if r < 254:
                    pair = (a, b) if a < b else (b, a)
                    if pair not in river_borders or r > river_borders[pair]:
                        river_borders[pair] = r
            # bottom neighbor
            if y + 1 < HEIGHT:
                j = (y + 1) * WIDTH + x
                b = prov_ids[j]
                if b != 0 and a != b:
                    r = max((v for v in (ri, grid[j]) if v < 254), default=255)
                    if r < 254:
                        pair = (a, b) if a < b else (b, a)
                        if pair not in river_borders or r > river_borders[pair]:
                            river_borders[pair] = r

    small_borders = sum(1 for v in river_borders.values() if v <= 6)
    large_borders = sum(1 for v in river_borders.values() if 7 <= v <= 11)

    lines = [
        "Global Rivers Stats",
        "===================",
        f"Features processed (River): {len(river_feats)}",
        f"Line segments drawn:        {segments_drawn}",
        f"Canvas size:                {WIDTH}x{HEIGHT} ({N_PIX:,} px)",
        f"Land background (idx 255):  {counts.get(IDX_LAND, 0):,} px",
        f"Water background (idx 254): {counts.get(IDX_WATER, 0):,} px",
        f"Total river pixels (0..11): {total_river_px:,} px",
        f"  Sources (idx 0):          {counts.get(IDX_SOURCE, 0):,} px",
        f"  Merges  (idx 1):          {counts.get(IDX_MERGE, 0):,} px",
        f"  Splits  (idx 2):          {counts.get(IDX_SPLIT, 0):,} px",
        f"  Small body (idx 3..6):    {sum(counts.get(k, 0) for k in range(3, 7)):,} px",
        f"  Large body (idx 7..11):   {large_px:,} px",
        f"  Total small (0..6):       {small_px:,} px",
        f"  Total large (7..11):      {large_px:,} px",
        "",
        "Per-index breakdown:",
    ]
    for idx in sorted(counts.keys()):
        lines.append(f"  idx {idx:3d}: {counts[idx]:>9,}")
    lines.extend([
        "",
        "Placement & topology checks:",
        f"  River pixels on water/lake: {river_on_water}",
        f"  Province borders w/ river:  {len(river_borders):,} (small={small_borders:,}, large={large_borders:,})",
        f"  Elapsed:                    {time.time() - t0:.2f}s",
    ])
    out_stats = OUT / "global-rivers-stats.txt"
    out_stats.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
