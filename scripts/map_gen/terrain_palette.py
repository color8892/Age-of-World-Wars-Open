"""Our own terrain palette for the generated map pack (render side only, no gameplay values).

The pack's terrain names are the ones `map/definition.csv` carries in its seventh column. The renderer draws a
province from two things this module fixes:

- `terrain.bmp` is an 8-bit indexed bitmap whose pixel value is the palette index of the pixel's terrain
  (`TERRAIN_INDEX`).
- `common/terrain/00_terrain.txt` maps a palette index to a tile of the detail atlas
  `map/terrain/atlas0.dds`, a 4x4 grid of 512x512 tiles numbered 0-15 left to right, top to bottom.
  `terrain_definition_text()` returns that file. The GPU reads only blocks of the form
  `name = { color = { N } texture = T }` (src/gpu/map_world.rs, `load_tile_table`): the first block that
  names an index wins, an index no block names and any texture above 15 fall back to tile 0.

Provenance: every number in this module is our own design for the generated pack (chosen 2026-12-11): indices
follow the order of `TERRAIN_NAMES`, and the tile of a terrain is picked from what our generated atlas draws
(`build_render_textures.generate_atlas_and_normals`, table `ATLAS_TILES`). Nothing is a copy of another
game's palette. The file adds no categories block, so the simulation loader (crates/data/src/terrain.rs) still
reads it as "no terrain categories"; movement, combat and supply modifiers per terrain are a game-design
decision for later.

Self-check: `python -I -B scripts/map_gen/terrain_palette.py --check`.
"""

from __future__ import annotations

import argparse
import re
import sys

# Terrain names in palette-index order. The index of a name is its position here.
TERRAIN_NAMES: tuple[str, ...] = (
    "plains",
    "forest",
    "hills",
    "mountain",
    "desert",
    "jungle",
    "marsh",
    "urban",
    "lakes",
    "ocean",
    "unknown",
)

# terrain.bmp pixel value per terrain name. All inside 0..15 so the GPU table never falls back to tile 0 by range.
TERRAIN_INDEX: dict[str, int] = {name: index for index, name in enumerate(TERRAIN_NAMES)}

# Atlas tile per terrain (what our atlas draws, see ATLAS_TILES). Water terrains pick the sandy sea-bed tile,
# which only shows through the shallow shoreline blend of the water shader.
TERRAIN_TILE: dict[str, int] = {
    "plains": 0,
    "forest": 4,
    "hills": 2,
    "mountain": 11,
    "desert": 8,
    "jungle": 5,
    "marsh": 6,
    "urban": 10,
    "lakes": 9,
    "ocean": 9,
    "unknown": 0,
}

# What each tile of our generated atlas draws (documentation of build_render_textures.generate_atlas_and_normals).
ATLAS_TILES: dict[int, str] = {
    0: "fine-grain grass, low contrast",
    1: "medium-grain grass, low contrast",
    2: "grey-brown stony ground, strong relief",
    3: "warm brown stony ground, strong relief",
    4: "dark green foliage, fine grain",
    5: "dark green foliage, medium grain",
    6: "olive-grey damp ground",
    7: "grey rock, strongest relief",
    8: "sand, fine grain",
    9: "sand, medium grain, low contrast",
    10: "grey paving with a street grid",
    11: "dark grey rock, strongest relief",
    12: "light sand, fine grain",
    13: "cool grey rock, strong relief",
    14: "sandy rock, medium relief",
    15: "pale grey rock, strong relief",
}

# Colour of a terrain in the palette of terrain.bmp and in the classifier's preview image.
TERRAIN_RGB: dict[str, tuple[int, int, int]] = {
    "plains": (156, 178, 92),
    "forest": (36, 104, 52),
    "hills": (170, 146, 96),
    "mountain": (128, 118, 112),
    "desert": (224, 196, 128),
    "jungle": (22, 128, 82),
    "marsh": (84, 124, 120),
    "urban": (150, 150, 156),
    "lakes": (74, 128, 214),
    "ocean": (28, 58, 128),
    "unknown": (255, 0, 255),
}

# Large-scale colour of a terrain in colormap_rgb_cityemissivemask_a.dds, before the shader multiplies in the
# atlas detail (map.wgsl: colormap * detail * 2.2).
COLORMAP_RGB: dict[str, tuple[int, int, int]] = {
    "plains": (112, 128, 80),
    "forest": (68, 98, 54),
    "hills": (124, 118, 80),
    "mountain": (112, 104, 96),
    "desert": (166, 138, 98),
    "jungle": (54, 88, 44),
    "marsh": (78, 92, 64),
    "urban": (102, 102, 100),
    "lakes": (36, 72, 116),
    "ocean": (28, 56, 92),
    "unknown": (100, 100, 100),
}

HEADER = """\
# Render-only terrain table of the generated map pack, written by scripts/map_gen/terrain_palette.py.
# color = the palette index a terrain has in map/terrain.bmp; texture = the tile of map/terrain/atlas0.dds
# (4x4 grid, tiles 0-15 left to right, top to bottom) that draws it. No gameplay values.
"""


def terrain_definition_text() -> str:
    """The complete text of common/terrain/00_terrain.txt (LF line ends, ends with a newline)."""
    blocks = [f"{name} = {{\n\tcolor = {{ {TERRAIN_INDEX[name]} }}\n\ttexture = {TERRAIN_TILE[name]}\n}}\n" for name in TERRAIN_NAMES]
    return HEADER + "".join(blocks)


# One block as the GPU reads it: `name = { color = { N } texture = T }`, whitespace and line breaks free.
_BLOCK = re.compile(r"([A-Za-z_]\w*)\s*=\s*\{\s*color\s*=\s*\{\s*(-?\d+)\s*\}\s*texture\s*=\s*(-?\d+)\s*\}")


def parse_blocks(text: str) -> list[tuple[str, int, int]]:
    """(name, color, texture) of every block, in file order; anything that is not a block is an error."""
    stripped = "\n".join(line.split("#", 1)[0] for line in text.split("\n"))
    leftover = _BLOCK.sub("", stripped).strip()
    if leftover:
        raise ValueError(f"text outside the block form: {leftover[:60]!r}")
    return [(m.group(1), int(m.group(2)), int(m.group(3))) for m in _BLOCK.finditer(stripped)]


def tile_table(text: str) -> list[int]:
    """The 256-entry index -> tile table the GPU builds from `text` (src/gpu/map_world.rs `load_tile_table`)."""
    table = [255] * 256
    for _name, color, texture in parse_blocks(text):
        if 0 <= color < 256 and table[color] == 255:
            table[color] = max(0, min(255, texture))
    return [0 if tile > 15 else tile for tile in table]


def check() -> None:
    """Assert the palette is consistent with itself and with what the GPU parser reads from its text."""
    assert set(TERRAIN_INDEX) == set(TERRAIN_TILE) == set(TERRAIN_RGB) == set(COLORMAP_RGB) == set(TERRAIN_NAMES)
    assert len(TERRAIN_NAMES) == len(set(TERRAIN_NAMES)), "duplicate terrain name"
    indices = list(TERRAIN_INDEX.values())
    assert len(indices) == len(set(indices)), "palette indices are not unique"
    assert all(0 <= i <= 15 for i in indices), f"palette index outside 0..15: {sorted(indices)}"
    assert all(t in ATLAS_TILES for t in TERRAIN_TILE.values()), "terrain uses a tile the atlas does not have"
    assert sorted(ATLAS_TILES) == list(range(16))
    text = terrain_definition_text()
    assert text.endswith("\n") and "\r" not in text, "the file must be LF and end with a newline"
    blocks = parse_blocks(text)
    assert [b[0] for b in blocks] == list(TERRAIN_NAMES), "one block per terrain, in palette order"
    assert "categories" not in {b[0] for b in blocks}, "no gameplay categories belong in this file"
    colors = [b[1] for b in blocks]
    assert len(colors) == len(set(colors)) and all(0 <= c <= 15 for c in colors), f"block colours not unique in 0..15: {colors}"
    assert all(0 <= b[2] <= 15 for b in blocks), "texture outside the 16 atlas tiles"
    table = tile_table(text)
    for name in TERRAIN_NAMES:
        assert table[TERRAIN_INDEX[name]] == TERRAIN_TILE[name], f"{name}: parsed tile {table[TERRAIN_INDEX[name]]}"
    print(f"terrain palette OK: {len(blocks)} terrains, indices {min(indices)}..{max(indices)}, {len(text)} bytes of text")
    for name in TERRAIN_NAMES:
        print(f"  {name:9s} index {TERRAIN_INDEX[name]:2d}  tile {TERRAIN_TILE[name]:2d}  {ATLAS_TILES[TERRAIN_TILE[name]]}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0] if __doc__ else None)
    group = ap.add_mutually_exclusive_group(required=True)
    group.add_argument("--check", action="store_true", help="self-check the palette against the GPU table parser")
    group.add_argument("--print", action="store_true", dest="show", help="print the text of common/terrain/00_terrain.txt")
    args = ap.parse_args()
    if args.check:
        check()
    else:
        sys.stdout.buffer.write(terrain_definition_text().encode("utf-8"))  # bytes, so the console keeps LF


if __name__ == "__main__":
    main()
