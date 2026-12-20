#!/usr/bin/env python3
"""Render textures of a generated map, from NOAA ETOPO 2022 and the province raster of the pack.

Exactly one mode must be named:

  --pack [DIR]   write the textures into the content pack DIR (default target/map-own/pack), deriving land,
                 sea, lake and terrain of every pixel from the pack's FINAL province raster, so carved straits
                 and split provinces agree with what the engine loads.
  --legacy       the 2026-12-05 prototype path, unchanged: stage-2 files of the legacy output in
                 target/map-proto/out (env AOWW_MAP_OUT) -> target/map-proto/data-global-own/map. Kept byte
                 for byte for the legacy global_stage3 path; it does not touch a pack.

Pack mode reads (read-only):
  <pack>/map/provinces.bmp, <pack>/map/definition.csv   the final province raster and its table
  <pack>/map/rivers.bmp                                  only its size is checked (written by build_standalone_pack)
  $AOWW_MAP_OUT/global-stage2.json                       the projection (default target/map-own/out)
  target/map-data/etopo2022/ETOPO_2022_v1_60s_N90W180_surface.tif   (21600x10800 float32)
It reads nothing of the original game data and nothing from the legacy prototype tree.

Pack mode writes (all bytes deterministic: hash noise with fixed seeds, no clock, no random, LF text):
  map/heightmap.bmp              5632x2048  8-bit grey      11,535,414 B  water < 95, land >= 100 (byte / 10 = world height)
  map/terrain.bmp                5632x2048  8-bit indexed   11,535,414 B  pixel = terrain_palette.TERRAIN_INDEX
  map/world_normal.bmp           2816x1024  24-bit RGB       8,650,806 B
  map/terrain/colormap_rgb_cityemissivemask_a.dds   2816x1024 BGRA32   11,534,464 B
  map/terrain/colormap_water_0.dds                  2816x1024 BGRA32   11,534,464 B
  map/terrain/atlas0.dds                            2048x2048 BGRA32   16,777,344 B  4x4 tiles of 512 px
  map/terrain/atlas_normal0.dds                     2048x2048 BGRA32   16,777,344 B
  map/terrain/lean1.dds                              512x512  BGRA32    1,048,704 B  water normals
  map/terrain/fow_noise_0.dds                       1024x1024 BGRA32    4,194,432 B
  map/terrain/citylights_rgb_snowmask_a_0.dds        512x512  BGRA32    1,048,704 B
  common/terrain/00_terrain.txt  terrain_palette.terrain_definition_text(): terrain.bmp index -> atlas tile
trees.bmp and cities.bmp are not written (without tree and city meshes they would draw nothing); the loader
treats both as optional. The scalar bitmaps are 8-bit uncompressed with the province raster's pixel count, as
src/gpu/renderer/init.rs requires, and the DDS files are uncompressed BGRA32 with channel masks
(crates/assets/src/assets/image.rs `decode_dds`). The textures are cosmetic; the simulation never reads them.

Legacy mode writes the same files plus trees.bmp and cities.bmp and copies global-rivers.bmp to rivers.bmp.
"""

from __future__ import annotations

import argparse
import ctypes
import io
import json
import math
import os
import shutil
import struct
import sys
import time
from array import array
from pathlib import Path
from typing import Any, NamedTuple

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from terrain_palette import COLORMAP_RGB, TERRAIN_INDEX, TERRAIN_NAMES, TERRAIN_RGB, terrain_definition_text

Image.MAX_IMAGE_PIXELS = None

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "target" / "map-data"
ETOPO_PATH = DATA / "etopo2022" / "ETOPO_2022_v1_60s_N90W180_surface.tif"
DEFAULT_PACK = ROOT / "target" / "map-own" / "pack"
DEFAULT_OUT = ROOT / "target" / "map-own" / "out"
LEGACY_PROTO = ROOT / "target" / "map-proto"
LEGACY_OUT = LEGACY_PROTO / "out"
LEGACY_DST_MAP = LEGACY_PROTO / "data-global-own" / "map"

MAP_W = 5632  # the province raster the legacy path was built for; pack mode takes its size from provinces.bmp
MAP_H = 2048
TREES_W = 1650
TREES_H = 600

# --- Legacy path only ------------------------------------------------------------------------------------
# The palette indices, palette colours and names below keep `--legacy` output byte-identical. They are the index
# layout of the base-game terrain table that the legacy remap path (global_stage3) still carries next to these
# textures, so they are not our own constants and pack mode never reads them. Delete them with the legacy path.
LEGACY_TERRAIN_NAMES = ["plains", "forest", "hills", "mountain", "desert", "jungle", "marsh", "urban", "lakes", "ocean"]
LEGACY_TERRAIN_INDEX = {
    "plains": 0,
    "forest": 1,
    "hills": 17,
    "mountain": 6,
    "desert": 3,
    "jungle": 21,
    "marsh": 9,
    "urban": 13,
    "lakes": 14,
    "ocean": 15,
}

# Palette of the legacy terrain.bmp and cities.bmp (indices above 15 are legacy-only).
LEGACY_TERRAIN_PALETTE = {
    0: (86, 124, 27),
    1: (0, 86, 6),
    2: (112, 74, 31),
    3: (206, 169, 99),
    4: (6, 200, 11),
    5: (255, 255, 168),
    6: (118, 96, 84),
    7: (252, 255, 0),
    8: (180, 140, 80),
    9: (76, 96, 35),
    10: (174, 0, 255),
    11: (92, 83, 76),
    12: (220, 190, 120),
    13: (120, 120, 120),
    14: (58, 91, 255),
    15: (8, 31, 130),
    16: (240, 245, 255),
    17: (132, 255, 0),
    18: (160, 140, 110),
    19: (220, 230, 240),
    20: (58, 131, 82),
    21: (40, 130, 25),
    22: (0, 82, 82),
    27: (100, 110, 80),
    31: (210, 210, 220),
}

LEGACY_TREES_PALETTE = {
    0: (0, 0, 0),
    2: (30, 139, 109),
    3: (18, 100, 78),
    5: (76, 156, 51),
    6: (47, 120, 24),
    11: (255, 255, 0),
    28: (150, 0, 255),
    29: (88, 0, 138),
}
# --- end of legacy-only constants ------------------------------------------------------------------------


class Clock:
    """Prints how long each phase took; the only use of the wall clock, never written to a file."""

    def __init__(self) -> None:
        self.start = self.last = time.perf_counter()

    def lap(self, label: str) -> None:
        now = time.perf_counter()
        print(f"  {label}: {now - self.last:.1f}s", flush=True)
        self.last = now

    def total(self) -> float:
        return time.perf_counter() - self.start


def peak_working_set_mib() -> float | None:
    """Peak resident memory of this process in MiB (Windows PROCESS_MEMORY_COUNTERS), None if unavailable."""

    class Counters(ctypes.Structure):
        _fields_ = [
            ("cb", ctypes.c_ulong),
            ("PageFaultCount", ctypes.c_ulong),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    if sys.platform != "win32":
        return None
    counters = Counters()
    counters.cb = ctypes.sizeof(counters)
    kernel32 = ctypes.windll.kernel32
    kernel32.GetCurrentProcess.restype = ctypes.c_void_p
    psapi = ctypes.windll.psapi
    psapi.GetProcessMemoryInfo.argtypes = [ctypes.c_void_p, ctypes.POINTER(Counters), ctypes.c_ulong]
    if not psapi.GetProcessMemoryInfo(kernel32.GetCurrentProcess(), ctypes.byref(counters), counters.cb):
        return None
    return counters.PeakWorkingSetSize / (1024 * 1024)


def build_palette(entries: dict[int, tuple[int, int, int]]) -> list[int]:
    pal: list[int] = []
    for i in range(256):
        r, g, b = entries.get(i, (i, i, i))
        pal.extend((r, g, b))
    return pal


def bmp_bytes(image: Image.Image) -> bytes:
    """The BMP encoding of `image` (uncompressed; 8-bit images carry a 256-entry palette)."""
    buffer = io.BytesIO()
    image.save(buffer, format="BMP")
    return buffer.getvalue()


def write_file(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def write_dds_bgra(path: Path, width: int, height: int, rgba: bytes | bytearray) -> None:
    """Write an uncompressed 32-bit BGRA DDS file readable by crates/assets/src/assets/image.rs and Pillow."""
    # Convert RGBA -> BGRA
    bgra = bytearray(rgba)
    bgra[0::4], bgra[2::4] = rgba[2::4], rgba[0::4]

    # DDS_HEADER (124 bytes) after 4-byte magic "DDS "
    header = bytearray(128)
    header[0:4] = b"DDS "
    # dwSize=124, dwFlags=CAPS|HEIGHT|WIDTH|PITCH|PIXELFORMAT (0x100F), dwHeight, dwWidth, dwPitchOrLinearSize
    struct.pack_into(
        "<7I",
        header,
        4,
        124,
        0x1 | 0x2 | 0x4 | 0x8 | 0x1000,
        height,
        width,
        width * 4,
        0,
        1,  # dwMipMapCount = 1
    )
    # DDS_PIXELFORMAT at offset 76 (32 bytes): dwSize=32, dwFlags=0x41 (ALPHAPIXELS|RGB), dwFourCC=0, dwRGBBitCount=32, R/G/B/A masks
    struct.pack_into(
        "<8I",
        header,
        76,
        32,
        0x41,
        0,
        32,
        0x00FF0000,
        0x0000FF00,
        0x000000FF,
        0xFF000000,
    )
    # dwCaps = DDSCAPS_TEXTURE (0x1000) at offset 108
    struct.pack_into("<I", header, 108, 0x1000)

    write_file(path, bytes(header) + bytes(bgra))


def inv_shader_y(y: float, z_rows: list[float], z_lats: list[float], height: int) -> float:
    z = height - y
    for i in range(len(z_rows) - 1):
        if z <= z_rows[i + 1] or i == len(z_rows) - 2:
            t = (z - z_rows[i]) / (z_rows[i + 1] - z_rows[i])
            return z_lats[i] + t * (z_lats[i + 1] - z_lats[i])
    return z_lats[-1]


def hash2d(x: int, y: int, seed: int = 0) -> float:
    n = (x * 374761393 + y * 668265263 + seed * 1442695041) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    n = n ^ (n >> 16)
    return n / 4294967295.0


def periodic_value_noise(size: int, period: int, seed: int) -> list[float]:
    """Generate a tileable [0, 1] bilinear value-noise grid of size x size."""
    grid = [[hash2d(gx % period, gy % period, seed) for gx in range(period)] for gy in range(period)]
    scale = period / size
    out = [0.0] * (size * size)
    for y in range(size):
        fy = y * scale
        y0 = int(fy) % period
        y1 = (y0 + 1) % period
        ty = fy - int(fy)
        ty = ty * ty * (3.0 - 2.0 * ty)
        row0 = grid[y0]
        row1 = grid[y1]
        base = y * size
        for x in range(size):
            fx = x * scale
            x0 = int(fx) % period
            x1 = (x0 + 1) % period
            tx = fx - int(fx)
            tx = tx * tx * (3.0 - 2.0 * tx)
            a = row0[x0] + (row0[x1] - row0[x0]) * tx
            b = row1[x0] + (row1[x1] - row1[x0]) * tx
            out[base + x] = a + (b - a) * ty
    return out


def periodic_fbm(size: int, octaves: list[tuple[int, float]], seed: int) -> list[float]:
    acc = [0.0] * (size * size)
    w_sum = 0.0
    for idx, (period, weight) in enumerate(octaves):
        layer = periodic_value_noise(size, period, seed + idx * 97)
        for i in range(size * size):
            acc[i] += layer[i] * weight
        w_sum += weight
    inv = 1.0 / w_sum
    return [v * inv for v in acc]


def generate_atlas_and_normals(atlas_path: Path, normal_path: Path) -> None:
    """Generate 2048x2048 4x4 tileable terrain atlas and matching tangent-space normal atlas."""
    size = 2048
    cell = 512
    # Precompute 3 tileable noise fields at 512x512 for speed and variety
    n_fine = periodic_fbm(cell, [(16, 0.5), (32, 0.35), (64, 0.15)], seed=101)
    n_med = periodic_fbm(cell, [(8, 0.55), (16, 0.3), (32, 0.15)], seed=202)
    n_rock = periodic_fbm(cell, [(12, 0.5), (24, 0.35), (48, 0.15)], seed=303)

    # Per-tile (0..15): base RGB, noise amplitude, bump strength and noise field (base around 115 so that
    # colormap * detail * 2.2 stays balanced). terrain_palette.ATLAS_TILES describes the same tiles in words.
    tile_cfg = [
        ((116, 126, 98), 26, 0.45, n_fine),   # 0: fine-grain grass
        ((112, 124, 92), 28, 0.50, n_med),    # 1: medium-grain grass
        ((122, 120, 96), 36, 0.85, n_rock),   # 2: grey-brown stony ground
        ((128, 116, 92), 38, 0.90, n_rock),   # 3: warm brown stony ground
        ((94, 114, 82), 34, 0.70, n_fine),    # 4: dark green foliage, fine
        ((88, 108, 76), 36, 0.75, n_med),     # 5: dark green foliage, medium
        ((96, 106, 86), 32, 0.55, n_med),     # 6: olive-grey damp ground
        ((118, 114, 106), 44, 1.15, n_rock),  # 7: grey rock
        ((134, 124, 100), 28, 0.60, n_fine),  # 8: sand, fine
        ((130, 120, 98), 24, 0.50, n_med),    # 9: sand, medium
        ((114, 114, 114), 22, 0.65, n_fine),  # 10: grey paving with street grid
        ((116, 112, 108), 48, 1.25, n_rock),  # 11: dark grey rock
        ((136, 126, 102), 26, 0.55, n_fine),  # 12: light sand
        ((120, 116, 112), 46, 1.20, n_rock),  # 13: cool grey rock
        ((126, 118, 96), 34, 0.80, n_rock),   # 14: sandy rock
        ((136, 134, 130), 40, 1.10, n_rock),  # 15: pale grey rock
    ]

    atlas_rgba = bytearray(size * size * 4)
    norm_rgba = bytearray(size * size * 4)

    for tile_idx in range(16):
        tx = (tile_idx % 4) * cell
        ty = (tile_idx // 4) * cell
        (br, bg, bb), amp, bump_s, nfield = tile_cfg[tile_idx]
        is_urban = tile_idx == 10

        for y in range(cell):
            ym1 = (y - 1) % cell
            yp1 = (y + 1) % cell
            row_n = y * cell
            row_ym1 = ym1 * cell
            row_yp1 = yp1 * cell
            out_row = ((ty + y) * size + tx) * 4
            for x in range(cell):
                xm1 = (x - 1) % cell
                xp1 = (x + 1) % cell
                v = nfield[row_n + x] - 0.5
                if is_urban and ((x % 32 < 3) or (y % 32 < 3)):
                    v -= 0.14
                r = max(0, min(255, int(br + v * amp)))
                g = max(0, min(255, int(bg + v * amp)))
                b = max(0, min(255, int(bb + v * amp)))

                dx = (nfield[row_n + xp1] - nfield[row_n + xm1]) * bump_s * 3.0
                dy = (nfield[row_yp1 + x] - nfield[row_ym1 + x]) * bump_s * 3.0
                inv_len = 1.0 / math.sqrt(dx * dx + dy * dy + 1.0)
                nx = int((-dx * inv_len * 0.5 + 0.5) * 255.0)
                ny = int((-dy * inv_len * 0.5 + 0.5) * 255.0)
                nz = int((inv_len * 0.5 + 0.5) * 255.0)

                o = out_row + x * 4
                atlas_rgba[o] = r
                atlas_rgba[o + 1] = g
                atlas_rgba[o + 2] = b
                atlas_rgba[o + 3] = 255
                norm_rgba[o] = nx
                norm_rgba[o + 1] = ny
                norm_rgba[o + 2] = nz
                norm_rgba[o + 3] = 255

    write_dds_bgra(atlas_path, size, size, atlas_rgba)
    write_dds_bgra(normal_path, size, size, norm_rgba)


def generate_lean1(path: Path) -> None:
    """Generate 512x512 seamless water normal map."""
    size = 512
    n_wave = periodic_fbm(size, [(8, 0.4), (16, 0.35), (32, 0.25)], seed=404)
    rgba = bytearray(size * size * 4)
    two_pi = 2.0 * math.pi
    for y in range(size):
        ym1 = (y - 1) % size
        yp1 = (y + 1) % size
        for x in range(size):
            xm1 = (x - 1) % size
            xp1 = (x + 1) % size
            dx = (n_wave[y * size + xp1] - n_wave[y * size + xm1]) * 4.5
            dy = (n_wave[yp1 * size + x] - n_wave[ym1 * size + x]) * 4.5
            # Add gentle directional swell
            dx += 0.12 * math.cos(two_pi * (x * 4 + y * 2) / size)
            dy += 0.12 * math.sin(two_pi * (x * 2 - y * 5) / size)
            inv_len = 1.0 / math.sqrt(dx * dx + dy * dy + 1.0)
            o = (y * size + x) * 4
            rgba[o] = int((-dx * inv_len * 0.5 + 0.5) * 255.0)
            rgba[o + 1] = int((-dy * inv_len * 0.5 + 0.5) * 255.0)
            rgba[o + 2] = int((inv_len * 0.5 + 0.5) * 255.0)
            rgba[o + 3] = 255
    write_dds_bgra(path, size, size, rgba)


def generate_fow_noise(path: Path) -> None:
    """Generate 1024x1024 seamless FOW/cloud/snow noise texture."""
    size = 1024
    noise = periodic_fbm(size, [(6, 0.45), (12, 0.30), (24, 0.15), (48, 0.10)], seed=505)
    rgba = bytearray(size * size * 4)
    for i, v in enumerate(noise):
        c = max(0, min(255, int(v * 255.0)))
        o = i * 4
        rgba[o] = c
        rgba[o + 1] = c
        rgba[o + 2] = c
        rgba[o + 3] = 255
    write_dds_bgra(path, size, size, rgba)


def generate_citylights(path: Path) -> None:
    """Generate 512x512 citylights (RGB) + snowmask (A)."""
    size = 512
    snow = periodic_fbm(size, [(8, 0.5), (16, 0.35), (32, 0.15)], seed=606)
    rgba = bytearray(size * size * 4)
    for y in range(size):
        for x in range(size):
            # Subtle warm city street-grid lights
            gx = x % 16
            gy = y % 16
            on_road = (gx in (0, 1) or gy in (0, 1)) and hash2d(x // 2, y // 2, 707) > 0.35
            spot = hash2d(x // 3, y // 3, 708) > 0.88
            intensity = 1.0 if spot else (0.55 if on_road else 0.0)
            o = (y * size + x) * 4
            rgba[o] = int(255 * intensity)
            rgba[o + 1] = int(205 * intensity)
            rgba[o + 2] = int(115 * intensity)
            rgba[o + 3] = max(0, min(255, int(snow[y * size + x] * 255.0)))
    write_dds_bgra(path, size, size, rgba)


def write_noise_textures(terrain_dir: Path) -> None:
    """The five textures that do not depend on the map: atlas, atlas normals, water normals, noise, city lights."""
    generate_atlas_and_normals(terrain_dir / "atlas0.dds", terrain_dir / "atlas_normal0.dds")
    generate_lean1(terrain_dir / "lean1.dds")
    generate_fow_noise(terrain_dir / "fow_noise_0.dds")
    generate_citylights(terrain_dir / "citylights_rgb_snowmask_a_0.dds")


def half_resolution_maps(
    width: int,
    height: int,
    height_buf: bytearray,
    code_buf: bytearray,
    elev_buf: bytearray,
    base_rgbs: list[tuple[int, int, int]],
    code_urban: int,
    code_lakes: int,
    code_ocean: int,
) -> tuple[bytearray, bytearray, bytearray]:
    """Land colormap (RGBA, alpha = city mask), water colormap (RGBA) and world normals (RGB) at half resolution."""
    half_w = width // 2
    half_rows = height // 2
    half_h = [0.0] * (half_w * half_rows)
    cm_land_rgba = bytearray(half_w * half_rows * 4)
    cm_water_rgba = bytearray(half_w * half_rows * 4)

    for hy in range(half_rows):
        y0 = hy * 2
        y1 = y0 + 1
        r0 = y0 * width
        r1 = y1 * width
        h_off = hy * half_w
        for hx in range(half_w):
            x0 = hx * 2
            x1 = x0 + 1
            i00, i10, i01, i11 = r0 + x0, r0 + x1, r1 + x0, r1 + x1
            avg_h = (height_buf[i00] + height_buf[i10] + height_buf[i01] + height_buf[i11]) * 0.25
            half_h[h_off + hx] = avg_h

            tc = code_buf[i00]
            br, bg, bb = base_rgbs[tc]
            # Subtle elevation tint
            ev = elev_buf[i00]
            if tc not in (code_ocean, code_lakes):
                tint = (ev - 60) * 0.12
                cr = max(0, min(255, int(br + tint)))
                cg = max(0, min(255, int(bg + tint * 0.8)))
                cb = max(0, min(255, int(bb + tint * 0.9)))
            else:
                cr, cg, cb = br, bg, bb

            is_urban = (
                code_buf[i00] == code_urban
                or code_buf[i10] == code_urban
                or code_buf[i01] == code_urban
                or code_buf[i11] == code_urban
            )
            o = (h_off + hx) * 4
            cm_land_rgba[o] = cr
            cm_land_rgba[o + 1] = cg
            cm_land_rgba[o + 2] = cb
            cm_land_rgba[o + 3] = 220 if is_urban else 0

            # Water colormap: shallow coastal turquoise -> deep ocean navy
            depth_t = ev / 255.0  # 255 = shallow (0m), 0 = deep (-6000m)
            wr = int(16 + 26 * depth_t)
            wg = int(42 + 48 * depth_t)
            wb = int(82 + 44 * depth_t)
            cm_water_rgba[o] = wr
            cm_water_rgba[o + 1] = wg
            cm_water_rgba[o + 2] = wb
            cm_water_rgba[o + 3] = 255

    # Compute world_normal from half_h
    wn_rgb = bytearray(half_w * half_rows * 3)
    slope_scale = 0.22
    for hy in range(half_rows):
        ym1 = max(0, hy - 1)
        yp1 = min(half_rows - 1, hy + 1)
        row = hy * half_w
        rm1 = ym1 * half_w
        rp1 = yp1 * half_w
        for hx in range(half_w):
            xm1 = (hx - 1) % half_w
            xp1 = (hx + 1) % half_w
            dh_dx = (half_h[row + xp1] - half_h[row + xm1]) * slope_scale
            dh_dz = (half_h[rp1 + hx] - half_h[rm1 + hx]) * slope_scale
            inv_len = 1.0 / math.sqrt(dh_dx * dh_dx + dh_dz * dh_dz + 1.0)
            nx = -dh_dx * inv_len
            ny = dh_dz * inv_len
            nz = inv_len
            o = (row + hx) * 3
            wn_rgb[o] = max(0, min(255, int((nx * 0.5 + 0.5) * 255.0)))
            wn_rgb[o + 1] = max(0, min(255, int((ny * 0.5 + 0.5) * 255.0)))
            wn_rgb[o + 2] = max(0, min(255, int((nz * 0.5 + 0.5) * 255.0)))
    return cm_land_rgba, cm_water_rgba, wn_rgb


# ---------------------------------------------------------------------------------------------- pack mode


class ProvinceDef(NamedTuple):
    pid: int
    rgb: int  # r | g << 8 | b << 16, the raster colour of the province
    kind: str  # land, lake or sea (definition.csv column 5)
    terrain: str  # definition.csv column 7


UNMAPPED = 0xFFFF  # id stored for a raster colour that definition.csv does not list


def load_definition(path: Path) -> list[ProvinceDef]:
    """Rows of definition.csv (`id;r;g;b;kind;coastal;terrain;continent`), checked for what the textures rely on."""
    defs: list[ProvinceDef] = []
    seen_ids: set[int] = set()
    seen_rgb: dict[int, int] = {}
    for number, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), start=1):
        if not line.strip():
            continue
        fields = line.split(";")
        if len(fields) < 7:
            sys.exit(f"{path}:{number}: expected at least 7 fields, got {len(fields)}")
        try:
            pid, red, green, blue = (int(fields[i]) for i in range(4))
        except ValueError as error:
            raise SystemExit(f"{path}:{number}: id or colour is not a number: {line!r}") from error
        kind, terrain = fields[4], fields[6]
        if not 0 <= pid < UNMAPPED or pid in seen_ids:
            sys.exit(f"{path}:{number}: province id {pid} is out of range or repeated")
        if not all(0 <= c <= 255 for c in (red, green, blue)):
            sys.exit(f"{path}:{number}: colour component outside 0..255")
        rgb = red | green << 8 | blue << 16
        if rgb in seen_rgb:
            sys.exit(f"{path}:{number}: colour of province {pid} is also the colour of province {seen_rgb[rgb]}")
        if terrain not in TERRAIN_INDEX:
            sys.exit(f"{path}:{number}: terrain {terrain!r} has no palette index in terrain_palette.TERRAIN_INDEX")
        if kind not in ("land", "lake", "sea") or (kind == "sea") != (terrain == "ocean") or (kind == "lake") != (terrain == "lakes"):
            sys.exit(f"{path}:{number}: kind {kind!r} and terrain {terrain!r} disagree")
        seen_ids.add(pid)
        seen_rgb[rgb] = pid
        defs.append(ProvinceDef(pid, rgb, kind, terrain))
    if not defs:
        sys.exit(f"{path}: no provinces")
    return defs


def decode_province_ids(path: Path, defs: list[ProvinceDef]) -> tuple[array[int], int, int]:
    """The id of every pixel of the 24-bit province raster (row-major, top row first) and the raster's size."""
    if sys.byteorder != "little":
        raise SystemExit("the colour lookup below reads RGBX words as little-endian")
    lut = {d.rgb: d.pid for d in defs}
    with Image.open(path) as image:
        width, height = image.size
        # RGB + one pad byte per pixel: one native 32-bit word per pixel, red in the low byte.
        words = memoryview(image.convert("RGB").tobytes("raw", "RGBX")).cast("I")
    ids: array[int] = array("H")
    for y in range(height):
        ids.extend([lut.get(word & 0xFFFFFF, UNMAPPED) for word in words[y * width : (y + 1) * width]])
    unmapped = ids.count(UNMAPPED)
    if unmapped:
        first = ids.index(UNMAPPED)
        sys.exit(f"{path}: {unmapped} pixels have a colour that definition.csv does not list (first at x={first % width}, y={first // width})")
    return ids, width, height


def bmp_size(path: Path) -> tuple[int, int, int]:
    """(width, height, bits per pixel) from a BMP header; the height is returned as a positive number."""
    with path.open("rb") as handle:
        head = handle.read(54)
    if len(head) < 54 or head[:2] != b"BM":
        sys.exit(f"{path}: not a BMP")
    width, height = struct.unpack_from("<ii", head, 18)
    (bits,) = struct.unpack_from("<H", head, 28)
    return width, abs(height), bits


def pixel_rasters(
    ids: array[int],
    defs: list[ProvinceDef],
    width: int,
    height: int,
    proj: dict[str, Any],
    etopo: Image.Image,
    clock: Clock,
) -> tuple[bytearray, bytearray, bytearray]:
    """Per pixel: heightmap byte, terrain palette index and an elevation proxy (0..255) for the colormaps.

    Water (sea or lake province in the final raster) gets bytes below 95 from the sea-bed depth, land gets 100 and
    more from the elevation; ETOPO decides only the relief, never which pixel is water.
    """
    ew, eh = etopo.size
    ax, ry, zr, zl = proj["x_coeffs"], proj["row_y_coeffs"], proj["z_rows"], proj["z_lats"]
    col_ex = [int(((x - ax[0]) / ax[1] + 180.0) / 360.0 * ew) % ew for x in range(width)]
    row_ey = [
        max(0, min(eh - 1, int((90.0 - inv_shader_y((y - ry[0]) / ry[1], zr, zl, height)) / 180.0 * eh))) for y in range(height)
    ]
    code_of = bytearray(UNMAPPED + 1)
    water_of = bytearray(UNMAPPED + 1)
    for d in defs:
        code_of[d.pid] = TERRAIN_INDEX[d.terrain]
        water_of[d.pid] = d.kind != "land"
    height_buf = bytearray(width * height)
    elev_buf = bytearray(width * height)
    code_buf = bytearray(width * height)
    for y in range(height):
        base = y * width
        erow = memoryview(etopo.crop((0, row_ey[y], ew, row_ey[y] + 1)).tobytes()).cast("f")
        row_ids = ids[base : base + width]
        code_buf[base : base + width] = bytes(map(code_of.__getitem__, row_ids))
        for x, (pid, ex) in enumerate(zip(row_ids, col_ex)):
            elev = erow[ex]
            i = base + x
            if water_of[pid]:
                # Sea or lake, strictly < 95 (the shader's water level is 9.5)
                if elev < 0.0:
                    height_buf[i] = max(10, min(90, int(90.0 + elev * 80.0 / 6000.0)))
                    elev_buf[i] = max(0, min(255, int(255.0 + elev * 255.0 / 6000.0)))
                else:
                    height_buf[i] = 89
                    elev_buf[i] = 250
            else:
                # Land, strictly >= 100
                e_clamped = max(0.0, elev)
                height_buf[i] = 100 + int(155.0 * min(1.0, e_clamped / 5500.0) ** 0.65)
                elev_buf[i] = min(255, int(255.0 * min(1.0, e_clamped / 5000.0)))
    clock.lap("heightmap and terrain rasters")
    return height_buf, code_buf, elev_buf


def pack_outputs(map_dir: Path, terrain_dir: Path, common_dir: Path) -> list[Path]:
    return [
        map_dir / "heightmap.bmp",
        map_dir / "terrain.bmp",
        map_dir / "world_normal.bmp",
        terrain_dir / "colormap_rgb_cityemissivemask_a.dds",
        terrain_dir / "colormap_water_0.dds",
        terrain_dir / "atlas0.dds",
        terrain_dir / "atlas_normal0.dds",
        terrain_dir / "lean1.dds",
        terrain_dir / "fow_noise_0.dds",
        terrain_dir / "citylights_rgb_snowmask_a_0.dds",
        common_dir / "terrain" / "00_terrain.txt",
    ]


def run_pack(pack: Path) -> None:
    clock = Clock()
    map_dir = pack / "map"
    terrain_dir = map_dir / "terrain"
    out_dir = Path(os.environ.get("AOWW_MAP_OUT", DEFAULT_OUT))
    print(f"render textures: pack {pack}, stage outputs {out_dir}", flush=True)

    stage2 = json.loads((out_dir / "global-stage2.json").read_text(encoding="utf-8"))
    proj: dict[str, Any] = stage2["projection"]
    if proj.get("americas_rule") != "none":
        sys.exit("global-stage2.json is not from the independent (--own) pipeline: americas_rule is not 'none'")

    defs = load_definition(map_dir / "definition.csv")
    ids, width, height = decode_province_ids(map_dir / "provinces.bmp", defs)
    if (width, height) != (stage2["w"], stage2["h"]) or width % 2 or height % 2:
        sys.exit(f"province raster is {width}x{height}; global-stage2.json says {stage2['w']}x{stage2['h']} (and both must be even)")
    rivers = bmp_size(map_dir / "rivers.bmp")
    if rivers[:2] != (width, height) or rivers[2] != 8:
        sys.exit(f"map/rivers.bmp is {rivers[0]}x{rivers[1]} at {rivers[2]} bits; the renderer needs {width}x{height} at 8")
    clock.lap(f"province raster {width}x{height}, {len(defs)} provinces")

    with Image.open(ETOPO_PATH) as etopo:
        clock.lap("ETOPO header")
        height_buf, code_buf, elev_buf = pixel_rasters(ids, defs, width, height, proj, etopo, clock)
    del ids

    write_file(map_dir / "heightmap.bmp", bmp_bytes(Image.frombytes("L", (width, height), bytes(height_buf))))
    terrain_im = Image.frombytes("P", (width, height), bytes(code_buf))
    terrain_im.putpalette(build_palette({TERRAIN_INDEX[n]: TERRAIN_RGB[n] for n in TERRAIN_NAMES}))
    write_file(map_dir / "terrain.bmp", bmp_bytes(terrain_im))
    clock.lap("heightmap.bmp, terrain.bmp")

    cm_land, cm_water, wn_rgb = half_resolution_maps(
        width,
        height,
        height_buf,
        code_buf,
        elev_buf,
        [COLORMAP_RGB[n] for n in TERRAIN_NAMES],
        TERRAIN_INDEX["urban"],
        TERRAIN_INDEX["lakes"],
        TERRAIN_INDEX["ocean"],
    )
    half = (width // 2, height // 2)
    write_file(map_dir / "world_normal.bmp", bmp_bytes(Image.frombytes("RGB", half, bytes(wn_rgb))))
    write_dds_bgra(terrain_dir / "colormap_rgb_cityemissivemask_a.dds", half[0], half[1], cm_land)
    write_dds_bgra(terrain_dir / "colormap_water_0.dds", half[0], half[1], cm_water)
    clock.lap("colormaps and world normals")

    write_noise_textures(terrain_dir)
    clock.lap("atlas, water normals, noise, city lights")

    # The index -> atlas tile table that makes terrain.bmp meaningful to the GPU (see terrain_palette.py).
    write_file(pack / "common" / "terrain" / "00_terrain.txt", terrain_definition_text().encode("utf-8"))

    print("files written:")
    total = 0
    for path in pack_outputs(map_dir, terrain_dir, pack / "common"):
        size = path.stat().st_size
        total += size
        print(f"  {path.relative_to(pack).as_posix():52s}{size:>12,d} B")
    peak = peak_working_set_mib()
    peak_text = "n/a" if peak is None else f"{peak:.0f} MiB"
    print(f"render textures done in {clock.total():.1f}s: {total:,d} bytes ({total / 1048576:.1f} MiB), peak working set {peak_text}")


# ------------------------------------------------------------------------------------------- legacy mode


def run_legacy(dst_map: Path) -> None:
    """The 2026-12-05 prototype path; behaviour and output bytes are unchanged."""
    t0 = time.time()
    dst_terrain = dst_map / "terrain"
    out = Path(os.environ.get("AOWW_MAP_OUT", LEGACY_OUT))
    stage2_prov = out / "global-stage2-prov.png"
    stage2_json = out / "global-stage2.json"
    terrain_json = out / "global-terrain.json"
    rivers_bmp = out / "global-rivers.bmp"
    dst_map.mkdir(parents=True, exist_ok=True)
    dst_terrain.mkdir(parents=True, exist_ok=True)

    print("Loading metadata & province/terrain rasters...")
    stage2 = json.loads(stage2_json.read_text(encoding="utf-8"))
    proj_cfg = stage2["projection"]
    lake_ids = {p["idx"] for p in stage2.get("provinces", []) if p.get("kind") == "lake"}

    terrain_data = json.loads(terrain_json.read_text(encoding="utf-8"))
    prov_terrain: dict[int, str] = {int(k): v for k, v in terrain_data["terrain"].items()}

    # Build dense lookup table for province IDs -> terrain code (0..9)
    max_pid = max(max(prov_terrain.keys(), default=0), max(lake_ids, default=0)) + 1
    # Codes: 0=plains,1=forest,2=hills,3=mountain,4=desert,5=jungle,6=marsh,7=urban,8=lakes,9=ocean
    terrain_names = LEGACY_TERRAIN_NAMES
    name_to_code = {n: i for i, n in enumerate(terrain_names)}
    pid_to_code = bytearray([0] * max_pid)
    for pid, tname in prov_terrain.items():
        pid_to_code[pid] = name_to_code.get(tname, 0)
    for pid in lake_ids:
        if pid < max_pid:
            pid_to_code[pid] = name_to_code["lakes"]

    prov_im = Image.open(stage2_prov).convert("RGB")
    assert prov_im.size == (MAP_W, MAP_H), f"Unexpected prov size {prov_im.size}"
    prov_rgb = prov_im.tobytes()

    print("Loading ETOPO 2022 GeoTIFF...")
    etopo_im = Image.open(ETOPO_PATH)
    ew, eh = etopo_im.size
    etopo_bytes = etopo_im.tobytes()
    etopo = memoryview(etopo_bytes).cast("f")

    # Precompute projection tables per column and per row
    ax = proj_cfg["x_coeffs"]
    ry = proj_cfg["row_y_coeffs"]
    ay = proj_cfg["americas_y_coeffs"]
    zr = proj_cfg["z_rows"]
    zl = proj_cfg["z_lats"]
    c0, c1, c2 = ay

    col_lon = [(x - ax[0]) / ax[1] for x in range(MAP_W)]
    col_ex = [int((lon + 180.0) / 360.0 * ew) % ew for lon in col_lon]
    row_lat_eur = [inv_shader_y((y - ry[0]) / ry[1], zr, zl, MAP_H) for y in range(MAP_H)]
    row_lat_am = []
    for y in range(MAP_H):
        if proj_cfg.get("americas_rule") == "none":
            row_lat_am.append(row_lat_eur[y])
            continue
        disc = max(0.0, c1 * c1 - 4.0 * c2 * (c0 - y))
        row_lat_am.append((-c1 - math.sqrt(disc)) / (2.0 * c2))

    row_ey_eur = [max(0, min(eh - 1, int((90.0 - lat) / 180.0 * eh))) for lat in row_lat_eur]
    row_ey_am = [max(0, min(eh - 1, int((90.0 - lat) / 180.0 * eh))) for lat in row_lat_am]

    print("Generating heightmap.bmp & terrain.bmp & cities.bmp (5632x2048)...")
    height_buf = bytearray(MAP_W * MAP_H)
    terrain_buf = bytearray(MAP_W * MAP_H)
    cities_buf = bytearray(MAP_W * MAP_H)
    # Also store raw terrain code per pixel for half-res colormap & trees
    code_buf = bytearray(MAP_W * MAP_H)
    elev_buf = bytearray(MAP_W * MAP_H)  # 0..255 raw elevation proxy for colormap shading

    code_to_tidx = [LEGACY_TERRAIN_INDEX[n] for n in terrain_names]
    code_ocean = name_to_code["ocean"]
    code_lakes = name_to_code["lakes"]

    for y in range(MAP_H):
        lat_eur = row_lat_eur[y]
        lat_am = row_lat_am[y]
        ey_eur_base = row_ey_eur[y] * ew
        ey_am_base = row_ey_am[y] * ew
        row_off = y * MAP_W
        rgb_off = row_off * 3

        for x in range(MAP_W):
            i = row_off + x
            ro = rgb_off + x * 3
            raw = ((prov_rgb[ro] << 16) | (prov_rgb[ro + 1] << 8) | prov_rgb[ro + 2]) - 0x800000
            if raw <= 0:
                # Sea province
                tcode = code_ocean
                is_water = True
            else:
                tcode = pid_to_code[raw] if raw < max_pid else 0
                is_water = tcode == code_lakes

            lon = col_lon[x]
            if -169.0 <= lon <= -30.0 and not (lon < -120.0 and lat_am < 30.0):
                elev = etopo[ey_am_base + col_ex[x]]
                lat = lat_am
            else:
                elev = etopo[ey_eur_base + col_ex[x]]
                lat = lat_eur

            if is_water:
                # Sea/lake: strictly < 95 (WATER_HEIGHT = 9.5)
                if elev < 0.0:
                    hbyte = max(10, min(90, int(90.0 + elev * 80.0 / 6000.0)))
                else:
                    hbyte = 89
                eb = max(0, min(255, int(255.0 + elev * 255.0 / 6000.0))) if elev < 0.0 else 250
                cstyle = 15
            else:
                # Land: strictly >= 100 (> 98 for objects.rs dry check)
                e_clamped = max(0.0, elev)
                hbyte = 100 + int(155.0 * min(1.0, e_clamped / 5500.0) ** 0.65)
                eb = min(255, int(255.0 * min(1.0, e_clamped / 5000.0)))
                # Regional city architectural style
                if -5.0 <= lon <= 10.0 and 35.0 <= lat <= 51.0:
                    cstyle = 1  # French
                elif lon < -25.0 or (-25.0 <= lon <= 60.0 and lat > 34.0) or (lon > 110.0 and lat < -10.0):
                    cstyle = 15  # Western
                elif lon > 60.0 and lat > 0.0:
                    cstyle = 0  # Asia
                else:
                    cstyle = 2  # Rest of world

            height_buf[i] = hbyte
            eb_val = eb
            elev_buf[i] = eb_val
            code_buf[i] = tcode
            terrain_buf[i] = code_to_tidx[tcode]
            cities_buf[i] = cstyle

    del etopo, etopo_bytes, prov_rgb

    # Save heightmap.bmp (8-bit L)
    hm_im = Image.frombytes("L", (MAP_W, MAP_H), bytes(height_buf))
    write_file(dst_map / "heightmap.bmp", bmp_bytes(hm_im))

    # Save terrain.bmp (8-bit P)
    terr_im = Image.frombytes("P", (MAP_W, MAP_H), bytes(terrain_buf))
    terr_im.putpalette(build_palette(LEGACY_TERRAIN_PALETTE))
    write_file(dst_map / "terrain.bmp", bmp_bytes(terr_im))

    # Save cities.bmp (8-bit P)
    cities_im = Image.frombytes("P", (MAP_W, MAP_H), bytes(cities_buf))
    cities_im.putpalette(build_palette(LEGACY_TERRAIN_PALETTE))
    write_file(dst_map / "cities.bmp", bmp_bytes(cities_im))

    # Copy rivers.bmp from global-rivers.bmp
    shutil.copy2(rivers_bmp, dst_map / "rivers.bmp")

    print("Generating trees.bmp (1650x600)...")
    trees_buf = bytearray(TREES_W * TREES_H)
    code_forest = name_to_code["forest"]
    code_jungle = name_to_code["jungle"]
    code_hills = name_to_code["hills"]
    for ty in range(TREES_H):
        sy = (ty * MAP_H) // TREES_H
        lat_approx = row_lat_eur[sy]
        sy_off = sy * MAP_W
        ty_off = ty * TREES_W
        for tx in range(TREES_W):
            sx = (tx * MAP_W) // TREES_W
            tc = code_buf[sy_off + sx]
            r = hash2d(tx, ty, 909)
            if tc == code_forest and r < 0.55:
                trees_buf[ty_off + tx] = 6 if abs(lat_approx) > 48.0 else 5
            elif tc == code_jungle and r < 0.65:
                trees_buf[ty_off + tx] = 28 if r < 0.35 else 29
            elif tc == code_hills and r < 0.10:
                trees_buf[ty_off + tx] = 6 if abs(lat_approx) > 48.0 else 5
            else:
                trees_buf[ty_off + tx] = 0

    trees_im = Image.frombytes("P", (TREES_W, TREES_H), bytes(trees_buf))
    trees_im.putpalette(build_palette(LEGACY_TREES_PALETTE))
    write_file(dst_map / "trees.bmp", bmp_bytes(trees_im))

    print("Generating world_normal.bmp & colormap DDS files (2816x1024)...")
    cm_land_rgba, cm_water_rgba, wn_rgb = half_resolution_maps(
        MAP_W,
        MAP_H,
        height_buf,
        code_buf,
        elev_buf,
        [COLORMAP_RGB[n] for n in terrain_names],
        name_to_code["urban"],
        code_lakes,
        code_ocean,
    )
    half_w, half_rows = MAP_W // 2, MAP_H // 2
    wn_im = Image.frombytes("RGB", (half_w, half_rows), bytes(wn_rgb))
    write_file(dst_map / "world_normal.bmp", bmp_bytes(wn_im))

    write_dds_bgra(dst_terrain / "colormap_rgb_cityemissivemask_a.dds", half_w, half_rows, cm_land_rgba)
    write_dds_bgra(dst_terrain / "colormap_water_0.dds", half_w, half_rows, cm_water_rgba)

    print("Generating atlas0.dds, atlas_normal0.dds, lean1.dds, fow_noise_0.dds, citylights...")
    write_noise_textures(dst_terrain)

    print(f"Done in {time.time() - t0:.1f}s.")


def main() -> None:
    ap = argparse.ArgumentParser(description="Render textures of a generated map (see the module docstring).")
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--pack",
        nargs="?",
        const=DEFAULT_PACK,
        default=None,
        type=Path,
        metavar="DIR",
        help="write the textures into the content pack DIR (default: target/map-own/pack)",
    )
    mode.add_argument("--legacy", action="store_true", help="the 2026-12-05 prototype path (inputs and destination under target/map-proto)")
    args = ap.parse_args()
    if args.legacy:
        run_legacy(LEGACY_DST_MAP)
    else:
        run_pack(args.pack)


if __name__ == "__main__":
    main()
