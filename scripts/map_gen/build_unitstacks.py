#!/usr/bin/env python3
"""Unit anchors of a generated pack: writes map/unitstacks.txt so counters stand on the terrain.

Usage: python -I -B scripts/map_gen/build_unitstacks.py [--pack DIR]     (DIR defaults to target/map-own/pack)
Run it after `build_render_textures.py --pack`, which writes the heightmap this stage samples.

Reads  <pack>/map/provinces.bmp, <pack>/map/definition.csv, <pack>/map/heightmap.bmp.
Writes <pack>/map/unitstacks.txt, ASCII, LF, one line per province with at least one pixel, ascending id.

Format, as the engine reads it (crates/query/src/query/presentation/catalog.rs `unit_positions`, used by
src/gpu/units.rs for counters and by the soldier, order-arrow and screenshot code):

    province;type;x;y;z

- `type` 0 is the only type read: the anchor of the divisions standing in the province. Any other type, and
  any field after `z`, is ignored by the engine, so none is written (we have nothing honest to put there).
- `x` is the map pixel column. `y` is the world height of the terrain (heightmap byte / 10, the shader's
  HEIGHT_SCALE); the engine's own fallback is 9.5 for every province, which sinks counters into land that
  reaches 25.5. `z` counts up from the bottom of the map: the engine uses `map height - z` as the pixel row.
- A province with no line falls back to its centroid at height 9.5, so every province with pixels gets one.

Engine rules written here (our own design):
- Anchor = the province's centroid (mean pixel position, the same as the engine's), except where that point lies
  in another province (a crescent, an island group, a province cut by the map's seam): then the province's own
  pixel nearest to it, ties to the lowest row, then the lowest column. A province that touches both edges of the
  map (the map wraps horizontally) is averaged with its columns right of the map's middle moved one map width to
  the left, so it gets one centre near the seam instead of one in the middle of the map (the engine's own mean
  would put it there); the x written is that centre taken modulo the map width.
- Centres are rounded to the two decimals the file carries before the anchor pixel is chosen, so the pixel the
  file implies is the one that was tested and sampled.
- Height: a land province stands at the highest heightmap byte within 4 pixels of the anchor (the terrain mesh
  is a vertex grid of up to 4 pixels, so the surface between vertices never rises above it), at least 9.5.
  A sea or lake province stands at the water level 9.5.
"""

from __future__ import annotations

import argparse
import math
import sys
import time
from array import array
from collections.abc import Iterator
from itertools import groupby
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_render_textures import DEFAULT_PACK, decode_province_ids, load_definition, peak_working_set_mib

Image.MAX_IMAGE_PIXELS = None

WATER_HEIGHT = 9.5  # src/gpu/map.wgsl WATER_HEIGHT
HEIGHT_SCALE = 0.1  # heightmap byte -> world units (map.wgsl HEIGHT_SCALE)
WINDOW = 4  # pixels; the full-resolution terrain mesh step is 1, the default one 4 (src/gpu/graphics.rs `step`)


def load_heightmap(path: Path, width: int, height: int) -> bytes:
    """Heightmap bytes as the renderer reads them: the red palette entry of an indexed pixel, else the pixel."""
    with Image.open(path) as image:
        if image.size != (width, height):
            sys.exit(f"{path}: {image.size[0]}x{image.size[1]}, the province raster is {width}x{height}")
        if image.mode == "P":
            palette = image.getpalette() or []
            lut = bytes(palette[3 * i] if 3 * i < len(palette) else i for i in range(256))
            return image.tobytes().translate(lut)
        return image.convert("L").tobytes()


def runs(ids: array[int], width: int, height: int) -> Iterator[tuple[int, int, int, int]]:
    """(province, row, first column, length) of every horizontal run of one province, row by row."""
    for y in range(height):
        x = 0
        for pid, group in groupby(ids[y * width : (y + 1) * width]):
            n = len(list(group))
            yield pid, y, x, n
            x += n


def pixel_of(x: float, row: float, width: int, height: int) -> tuple[int, int]:
    """The pixel (column, row) a position stands on; columns wrap, rows clamp."""
    return math.floor(x + 0.5) % width, min(height - 1, max(0, math.floor(row + 0.5)))


def build_anchors(ids: array[int], width: int, height: int) -> dict[int, tuple[float, float, int, int, bool]]:
    """Province -> (x, row, pixel column, pixel row, moved off the centroid) of its unit anchor."""
    half = width // 2
    seam = {ids[y * width] for y in range(height) if ids[y * width] == ids[(y + 1) * width - 1]}
    count: dict[int, int] = {}
    sum_x: dict[int, int] = {}
    sum_y: dict[int, int] = {}
    for pid, y, x0, n in runs(ids, width, height):
        if pid in seam and x0 + n > half:
            # Columns right of the middle count as left of column 0, so a province on the seam gets one blob.
            left = max(0, min(n, half - x0))
            right = n - left
            total = left * (2 * x0 + left - 1) // 2 + right * (2 * (x0 + left - width) + right - 1) // 2
        else:
            total = n * (2 * x0 + n - 1) // 2
        count[pid] = count.get(pid, 0) + n
        sum_x[pid] = sum_x.get(pid, 0) + total
        sum_y[pid] = sum_y.get(pid, 0) + y * n

    # Centroids at the precision of the file (two decimals), so the pixel chosen below is the one the file implies.
    centre = {pid: (round(sum_x[pid] / count[pid], 2), round(sum_y[pid] / count[pid], 2)) for pid in count}
    outside: set[int] = set()
    for pid, (cx, cy) in centre.items():
        col, row = pixel_of(cx, cy, width, height)
        if ids[row * width + col] != pid:
            outside.add(pid)

    # Where the centroid is in another province: the province's own pixel nearest to it.
    best: dict[int, tuple[float, int, int]] = {}
    for pid, y, x0, n in runs(ids, width, height):
        if pid not in outside:
            continue
        cx, cy = centre[pid]
        for shift in (-width, 0, width):  # the run and its copies on the neighbouring map copies
            lo = x0 + shift
            col = min(max(math.floor(cx + 0.5), lo), lo + n - 1)
            candidate = ((col - cx) ** 2 + (y - cy) ** 2, y, col % width)
            if pid not in best or candidate < best[pid]:
                best[pid] = candidate

    anchors: dict[int, tuple[float, float, int, int, bool]] = {}
    for pid in sorted(count):
        if pid == 0:
            continue
        if pid in best:
            _, row, col = best[pid]
            anchors[pid] = (float(col), float(row), col, row, True)
        else:
            cx, cy = centre[pid]
            col, row = pixel_of(cx, cy, width, height)
            anchors[pid] = (cx % width, cy, col, row, False)
    return anchors


def window_max(heights: bytes, width: int, height: int, col: int, row: int) -> int:
    top = max(0, row - WINDOW)
    bottom = min(height - 1, row + WINDOW)
    best = 0
    for y in range(top, bottom + 1):
        for dx in range(-WINDOW, WINDOW + 1):  # the map wraps horizontally
            best = max(best, heights[y * width + (col + dx) % width])
    return best


def run(pack: Path) -> None:
    started = time.perf_counter()
    map_dir = pack / "map"
    defs = load_definition(map_dir / "definition.csv")
    ids, width, height = decode_province_ids(map_dir / "provinces.bmp", defs)
    heights = load_heightmap(map_dir / "heightmap.bmp", width, height)
    kind_of = {d.pid: d.kind for d in defs}
    anchors = build_anchors(ids, width, height)

    lines: list[str] = []
    raised = 0
    peak = WATER_HEIGHT
    for pid, (x, row, col, pixel_row, _moved) in anchors.items():
        if kind_of[pid] == "land":
            y = max(WATER_HEIGHT, window_max(heights, width, height, col, pixel_row) * HEIGHT_SCALE)
        else:
            y = WATER_HEIGHT
        raised += y > WATER_HEIGHT
        peak = max(peak, y)
        lines.append(f"{pid};0;{x:.2f};{y:.1f};{height - row:.2f}")
    target = map_dir / "unitstacks.txt"
    target.write_bytes(("\n".join(lines) + "\n").encode("ascii"))

    moved = sum(1 for a in anchors.values() if a[4])
    print(
        f"unitstacks: {len(lines)} provinces ({moved} anchors moved off a centroid that lies in another province, "
        f"{raised} above the water level, highest y {peak:.1f}), {target.stat().st_size:,d} bytes, "
        f"{time.perf_counter() - started:.1f}s, peak working set {peak_working_set_mib() or 0:.0f} MiB"
    )


def main() -> None:
    ap = argparse.ArgumentParser(description="Write map/unitstacks.txt for a generated pack (see the module docstring).")
    ap.add_argument("--pack", type=Path, default=DEFAULT_PACK, metavar="DIR", help="the content pack (default: target/map-own/pack)")
    run(ap.parse_args().pack)


if __name__ == "__main__":
    main()
