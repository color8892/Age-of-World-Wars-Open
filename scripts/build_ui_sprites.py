"""Build the Material 3 interface sprites in ui/gfx/m3/ and their ui/interface/m3.gfx.

Shapes are drawn here (rounded rectangles in the colour roles of docs/ui-style.md);
icons are rasterized from Material Symbols SVGs (Apache-2.0) copied into ui/icons/.
The same run refreshes the icon rows of art/licenses.tsv.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import shutil
from pathlib import Path

from PIL import Image, ImageDraw

import svg_path

ROLES = {
    'surface_low': '#211F19', 'surface': '#2A2720', 'surface_high': '#35322A', 'surface_highest': '#4A4739',
    'on_surface': '#E8E2D4', 'on_surface_variant': '#B2AB9B', 'primary': '#E9C16C', 'on_primary': '#3E2E00',
    'primary_hover': '#F2CF86', 'primary_pressed': '#C9A55E', 'background': '#1D1B16',
}
ICON_SIZE = 24
# icon name -> whether a filled "selected" variant is also built
ICONS = {
    'science': True, 'factory': True, 'construction': True, 'handshake': True, 'shield': True, 'directions_boat': True,
    'flight': True, 'account_balance': True, 'calendar_month': False, 'groups': False, 'monitoring': False, 'flag': False,
    'pause': False, 'play_arrow': False, 'fast_forward': False, 'settings': False, 'save': False, 'folder_open': False,
    'close': False, 'logout': False, 'help': False, 'arrow_back': False, 'check': False, 'error': False, 'play_circle': False,
    'more_vert': False, 'tune': False, 'volume_up': False,
}
# Sprite names the game code draws dialogs and lists with, skinned with our shapes so
# code-drawn windows (save/load, audio, command bar) take the Material 3 look too.
ALIASES = {
    'GFX_tiled_window': 'dialog', 'GFX_tiled_bg': 'dialog', 'GFX_tiled_plain_bg': 'card', 'GFX_mini_tooltip': 'card',
    'GFX_main_lobby_button': 'button_tonal', 'GFX_standard_button_142': 'button_tonal', 'GFX_header_bg': 'bar',
    'yearslider_slider2': 'slider_thumb',
}
SOURCE_URL = 'https://github.com/google/material-design-icons/tree/{commit}/symbols/web/{name}/materialsymbolsrounded'


def rgb(role):
    h = ROLES[role].lstrip('#')
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def blend(base, over, amount):
    return tuple(round(b + (o - b) * amount) for b, o in zip(base, over))


def rounded(size, radius, color, alpha=255):
    """One rounded rectangle, anti-aliased by 4x supersampling."""
    w, h = size
    mask = Image.new('L', (w * 4, h * 4), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, w * 4 - 1, h * 4 - 1], radius * 4, fill=alpha)
    out = Image.new('RGBA', (w, h), tuple(color) + (0,))
    out.putalpha(mask.resize((w, h), Image.LANCZOS))
    return out


def card_frame(level):
    """A 160x200 card overlay: level 1 = hover/selected outline, 2 = pressed."""
    out = Image.new('RGBA', (160, 200), (0, 0, 0, 0))
    if level:
        color = rgb('primary')
        fill = rounded((160, 200), 16, color, 22 * level)
        out.alpha_composite(fill)
        ring = Image.new('L', (640, 800), 0)
        d = ImageDraw.Draw(ring)
        d.rounded_rectangle([0, 0, 639, 799], 64, fill=255)
        d.rounded_rectangle([12, 12, 627, 787], 52, fill=0)
        edge = Image.new('RGBA', (160, 200), color + (0,))
        edge.putalpha(ring.resize((160, 200), Image.LANCZOS))
        out.alpha_composite(edge)
    return out


def checkbox(checked):
    """24x24 box: outlined when off, primary with a check mark when on."""
    s = 24 * 4
    layer = Image.new('RGBA', (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    if checked:
        d.rounded_rectangle([8, 8, s - 9, s - 9], 16, fill=rgb('primary'))
        d.line([(28, 50), (42, 66), (68, 32)], fill=rgb('on_primary'), width=9, joint='curve')
    else:
        d.rounded_rectangle([8, 8, s - 9, s - 9], 16, outline=rgb('on_surface_variant'), width=8)
    return layer.resize((24, 24), Image.LANCZOS)


def slider_track():
    """64x32 with a 6 px pill in the middle rows."""
    s = 4
    layer = Image.new('RGBA', (64 * s, 32 * s), (0, 0, 0, 0))
    ImageDraw.Draw(layer).rounded_rectangle([0, 13 * s, 64 * s - 1, 19 * s - 1], 3 * s, fill=rgb('surface_highest'))
    return layer.resize((64, 32), Image.LANCZOS)


def slider_thumb():
    """32x32 handle: a 20 px primary circle with margin, so its travel matches the click mapping."""
    s = 4
    layer = Image.new('RGBA', (32 * s, 32 * s), (0, 0, 0, 0))
    ImageDraw.Draw(layer).ellipse([6 * s, 6 * s, 26 * s - 1, 26 * s - 1], fill=rgb('primary'))
    return layer.resize((32, 32), Image.LANCZOS)


def strip(frames):
    w, h = frames[0].size
    out = Image.new('RGBA', (w * len(frames), h), (0, 0, 0, 0))
    for i, frame in enumerate(frames):
        out.paste(frame, (i * w, 0))
    return out


def state_fills(base, on, disabled):
    """Normal, hover (+8% content colour), pressed (+12%), disabled."""
    return [base, blend(base, on, 0.08), blend(base, on, 0.12), disabled]


def shapes():
    surf_hi, surf_highest = rgb('surface_high'), rgb('surface_highest')
    primary = rgb('primary')
    pill = (64, 40)
    builders = {
        'dialog': lambda: rounded((64, 64), 24, rgb('surface')),
        'background': lambda: rounded((8, 8), 0, rgb('background')),
        'checkbox': lambda: strip([checkbox(False), checkbox(True)]),
        'slider_track': slider_track,
        'slider_thumb': slider_thumb,
        # Selectable card: transparent, then a primary outline with a light fill for hover and selected.
        'card_select': lambda: strip([card_frame(a) for a in (0, 1, 2, 0)]),
        'card': lambda: rounded((64, 64), 16, surf_hi),
        'bar': lambda: rounded((8, 8), 0, rgb('surface_low')),
        'scrim': lambda: rounded((8, 8), 0, (0, 0, 0), 153),
        'nav_indicator': lambda: rounded((64, 32), 16, surf_highest),
        'progress_track': lambda: rounded((32, 12), 6, surf_highest),
        'progress_fill': lambda: rounded((32, 12), 6, primary),
        'button_primary': lambda: strip([rounded(pill, 20, c) for c in state_fills(primary, rgb('on_primary'), surf_hi)]),
        'button_tonal': lambda: strip([rounded(pill, 20, c) for c in state_fills(surf_highest, rgb('on_surface'), surf_hi)]),
        'button_tonal_small': lambda: strip([rounded((64, 32), 16, c) for c in state_fills(surf_highest, rgb('on_surface'), surf_hi)]),
        # Navigation item: only the state layer (8% hover, 12% pressed) of the content colour shows.
        'nav_item': lambda: strip([rounded((120, 72), 16, rgb('on_surface'), a) for a in (0, 20, 31, 0)]),
    }
    with ThreadPoolExecutor() as pool:
        rendered = list(pool.map(lambda item: (item[0], item[1]()), builders.items()))
    return dict(rendered)


TECH_FOLDERS = ['infantry_folder', 'support_folder', 'armour_folder', 'artillery_folder', 'naval_folder',
                'air_techs_folder', 'electronics_folder', 'industry_folder']
# Alert frames the game code uses (src/gpu/mod.rs, app_session.rs) and the icon each shows.
ALERT_ICONS = {12: 'flag', 13: 'flag', 14: 'handshake', 42: 'factory', 56: 'error'}


def disc(size, color, alpha=255):
    image = Image.new('RGBA', (size[0] * 4, size[1] * 4), (0, 0, 0, 0))
    ImageDraw.Draw(image).ellipse((0, 0, size[0] * 4 - 1, size[1] * 4 - 1), fill=color + (alpha,))
    return image.resize(size, Image.LANCZOS)


def ring(size, color, width):
    image = Image.new('RGBA', (size[0] * 4, size[1] * 4), (0, 0, 0, 0))
    ImageDraw.Draw(image).ellipse((0, 0, size[0] * 4 - 1, size[1] * 4 - 1), outline=color + (255,), width=width * 4)
    return image.resize(size, Image.LANCZOS)


def centred(base, over):
    out = base.copy()
    out.alpha_composite(over, ((base.width - over.width) // 2, (base.height - over.height) // 2))
    return out


def plus(size, color, thickness=4):
    image = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(image)
    d.rectangle(((size - thickness) // 2, 0, (size + thickness) // 2 - 1, size - 1), fill=color + (255,))
    d.rectangle((0, (size - thickness) // 2, size - 1, (size + thickness) // 2 - 1), fill=color + (255,))
    return image


def arrow(size, color):
    image = Image.new('RGBA', (size * 4, size * 4), (0, 0, 0, 0))
    s = size * 4
    ImageDraw.Draw(image).polygon([(s * 0.5, s * 0.1), (s * 0.85, s * 0.8), (s * 0.5, s * 0.62), (s * 0.15, s * 0.8)], fill=color + (255,))
    return image.resize((size, size), Image.LANCZOS)


def interface_art(icon):
    """Our own pictures under the names the game code draws its interface with.

    Returns name -> (image, frames, border); a border makes a corner-tiled sprite that stretches.
    Sizes follow what the code lays out with (map atlas cells, tab strips, alert slots).
    """
    on, primary, error = rgb('on_surface'), rgb('primary'), (0xF2, 0xB8, 0xB5)
    surf_high, surf_highest, surf_low = rgb('surface_high'), rgb('surface_highest'), rgb('surface_low')
    fixed_builders = {
        'GFX_closebutton': lambda: (centred(disc((32, 32), surf_highest), icon('close', on)), 1, None),
        'GFX_government_button': lambda: (rounded((64, 36), 18, surf_highest), 1, (18, 17)),
        'GFX_add_pol_idea_button': lambda: (centred(disc((63, 63), surf_highest), plus(22, on)), 1, None),
        'GFX_red_alert_glow': lambda: (strip([ring((47, 42), error, 3), ring((47, 42), error, 2)]), 2, None),
        'GFX_on_map_supply_values_bg': lambda: (rounded((52, 32), 10, surf_low, 230), 1, None),
        'GFX_onmap_unit_counter': lambda: (strip([rounded((66, 27), 6, c, 235) for c in (surf_highest, (0x7A, 0x2E, 0x2A), surf_high)]), 3, None),
        'GFX_mapicon_land_combat': lambda: (centred(disc((38, 37), surf_low), icon('shield', on)), 1, None),
        'GFX_mapicon_land_combat_frame': lambda: (strip([ring((38, 37), primary, 2), ring((38, 37), error, 2)]), 2, None),
        'GFX_battle_indicator_direction': lambda: (arrow(70, primary), 1, None),
        'GFX_supply_hub_button_bg_strip': lambda: (strip([disc((36, 36), c) for c in (surf_highest, surf_highest, primary, surf_high, surf_low)]), 5, None),
        'GFX_supply_hub_icon_strip': lambda: (strip([centred(Image.new('RGBA', (36, 36)), icon('flag', on))] * 5), 5, None),
        'GFX_supply_hub_disconnected': lambda: (centred(disc((36, 36), surf_low), icon('error', error)), 1, None),
        'GFX_supply_hub_motorization_strip': lambda: (strip([centred(Image.new('RGBA', (36, 36)), plus(10 + 6 * i, on, 3)) for i in range(3)]), 3, None),
        'GFX_occupation_policy_icon_strip': lambda: (strip([centred(Image.new('RGBA', (30, 30)), icon('shield', on))] * 17), 17, None),
    }

    def build_alert_frame(frame):
        base = disc((40, 40), (0x7A, 0x2E, 0x2A) if frame == 13 else surf_highest)
        slot = Image.new('RGBA', (47, 42), (0, 0, 0, 0))
        slot.alpha_composite(centred(base, icon(ALERT_ICONS.get(frame, 'error'), on)), (3, 1))
        return slot

    doctrine_tasks = [
        (tab_icon, fill)
        for _, tab_icon in (('land', 'shield'), ('naval', 'directions_boat'), ('air', 'flight'))
        for fill in (blend(surf_highest, primary, 0.35), surf_high)  # frame 1: the open folder
    ]

    def build_doctrine_frame(task):
        tab_icon, fill = task
        frame = centred(rounded((256, 61), 20, fill), Image.new('RGBA', (256, 61)))
        frame.alpha_composite(icon(tab_icon, on), (20, 18))
        return frame

    # Technology cards: one look per research state, at every name the tree asks for.
    fills = {'researched': blend(surf_highest, primary, 0.45), 'currently_researching': blend(surf_highest, primary, 0.25),
             'available': surf_highest, 'unavailable': surf_high}
    tech_tasks = [
        (name, fill)
        for state, fill in fills.items()
        for name in ([f'GFX_technology_{state}_item_bg'] + [f'GFX_technology_{f}{s}_{state}_item_bg' for f in TECH_FOLDERS for s in ('', '_small')])
    ]

    with ThreadPoolExecutor() as pool:
        fixed_fut = [pool.submit(lambda k, fn: (k, fn()), name, fn) for name, fn in fixed_builders.items()]
        alerts_fut = list(pool.map(build_alert_frame, range(1, 71)))
        doctrine_frames = list(pool.map(build_doctrine_frame, doctrine_tasks))
        tech_cards = list(pool.map(lambda task: (task[0], (rounded((64, 64), 12, task[1]), 1, (12, 12))), tech_tasks))

    art = dict(f.result() for f in fixed_fut)
    art['GFX_global_alert_icons'] = (strip(alerts_fut), 70, None)
    for idx, kind in enumerate(('land', 'naval', 'air')):
        art[f'GFX_{kind}doctrine_tab_large'] = (strip(doctrine_frames[idx * 2:idx * 2 + 2]), 2, None)
    art.update(tech_cards)
    return art


GFX = '''# Material 3 sprites, generated by scripts/build_ui_sprites.py. Do not edit by hand.
spriteTypes = {{
{sprites}
}}
'''


def cornered(name, tex, size, border, frames=1):
    return (f'\tcorneredTileSpriteType = {{ name = "{name}" texturefile = "{tex}" noOfFrames = {frames} '
            f'size = {{ x = {size[0]} y = {size[1]} }} borderSize = {{ x = {border[0]} y = {border[1]} }} tilingCenter = yes }}')


def plain(name, tex, frames=1):
    return f'\tspriteType = {{ name = "{name}" texturefile = "{tex}" noOfFrames = {frames} }}'


def build(root, icons_src):
    ui = root / 'ui'
    gfx_dir = ui / 'gfx' / 'm3'
    icon_dir = ui / 'icons'
    (gfx_dir / 'icons').mkdir(parents=True, exist_ok=True)
    icon_dir.mkdir(parents=True, exist_ok=True)
    sprites = []
    images = shapes()
    meta = {  # name -> (size, border, frames)
        'dialog': ((64, 64), (24, 24), 1), 'card': ((64, 64), (16, 16), 1), 'bar': ((8, 8), (0, 0), 1), 'scrim': ((8, 8), (0, 0), 1),
        # A pill leaves no centre row to tile, so the vertical border is one pixel short of half the height.
        'nav_indicator': ((64, 32), (16, 15), 1), 'progress_track': ((32, 12), (6, 5), 1), 'progress_fill': ((32, 12), (6, 5), 1),
        'button_primary': ((64, 40), (20, 19), 4), 'button_tonal': ((64, 40), (20, 19), 4),
        'button_tonal_small': ((64, 32), (16, 15), 4), 'nav_item': ((120, 72), (16, 16), 4),
        'background': ((8, 8), (0, 0), 1), 'card_select': ((160, 200), (16, 16), 4),
        'checkbox': ((48, 24), (0, 0), 2), 'slider_track': ((64, 32), (16, 15), 1), 'slider_thumb': ((32, 32), (0, 0), 1),
    }
    with ThreadPoolExecutor() as pool:
        list(pool.map(lambda item: item[1].save(gfx_dir / f'{item[0]}.png'), images.items()))
    for name in images:
        size, border, frames = meta[name]
        sprites.append(cornered(f'GFX_m3_{name}', f'gfx/m3/{name}.png', size, border, frames) if border != (0, 0)
                       else plain(f'GFX_m3_{name}', f'gfx/m3/{name}.png', frames))
    for alias, shape in ALIASES.items():
        size, border, frames = meta[shape]
        tex = f'gfx/m3/{shape}.png'
        sprites.append(cornered(alias, tex, size, border, frames) if border != (0, 0) else plain(alias, tex, frames))
    commit = (icons_src / 'COMMIT.txt').read_text(encoding='utf-8').strip()
    rows = []
    icon_tasks = [
        (name, prefix, color)
        for name, has_selected in ICONS.items()
        for prefix, color in ([('', rgb('on_surface'))] + ([('fill1_', rgb('primary'))] if has_selected else []))
    ]

    def build_icon(task):
        name, prefix, color = task
        file = f'{name}_{prefix}24px.svg'
        shutil.copyfile(icons_src / file, icon_dir / file)
        suffix = '_selected' if prefix else ''
        svg_bytes = (icon_dir / file).read_bytes()
        rendered_icon = svg_path.icon(svg_bytes.decode('utf-8'), ICON_SIZE, color)
        rendered_icon.save(gfx_dir / 'icons' / f'{name}{suffix}.png')
        sprite = plain(f'GFX_m3_icon_{name}{suffix}', f'gfx/m3/icons/{name}{suffix}.png')
        row = (f'material-symbols-{name}{suffix}', 'icon', f'ui/icons/{file}',
               f'Material Symbols: {name}{" (filled)" if prefix else ""}',
               'Google', SOURCE_URL.format(commit=commit, name=name), 'Apache-2.0',
               hashlib.sha256(svg_bytes).hexdigest())
        return sprite, row

    with ThreadPoolExecutor() as pool:
        for sprite, row in pool.map(build_icon, icon_tasks):
            sprites.append(sprite)
            rows.append(row)
    shutil.copyfile(icons_src / 'LICENSE', icon_dir / 'LICENSE-material-symbols.txt')
    # Interface art the game code draws by name; identical pictures share one file.
    def icon(name, color):
        return svg_path.icon((icon_dir / f'{name}_24px.svg').read_text(encoding='utf-8'), ICON_SIZE, color)
    art_dir = gfx_dir / 'interface'
    art_dir.mkdir(exist_ok=True)
    art_items = sorted(interface_art(icon).items())
    with ThreadPoolExecutor() as pool:
        hashes = list(pool.map(
            lambda item: hashlib.sha256(item[1][0].tobytes() + repr(item[1][0].size).encode()).hexdigest(),
            art_items,
        ))
    files = {}
    to_save = []
    for (name, (image, frames, border)), key in zip(art_items, hashes):
        if key not in files:
            files[key] = f'gfx/m3/interface/{name.removeprefix("GFX_").lower()}.png'
            to_save.append((image, root / 'ui' / files[key]))
        tex = files[key]
        size = (image.width // frames, image.height)
        sprites.append(cornered(name, tex, size, border, frames) if border else plain(name, tex, frames))
    with ThreadPoolExecutor() as pool:
        list(pool.map(lambda pair: pair[0].save(pair[1]), to_save))
    (ui / 'interface' / 'm3.gfx').write_text(GFX.format(sprites='\n'.join(sprites)), encoding='utf-8', newline='\n')
    update_ledger(root / 'art' / 'licenses.tsv', rows)
    return len(images), len(rows)


def update_ledger(path, rows):
    lines = path.read_text(encoding='utf-8').rstrip('\n').split('\n')
    lines = [line for line in lines if not line.startswith('material-symbols-')]
    for row in rows:
        lines.append('\t'.join([row[0], row[1], row[2], row[3], row[4], row[5], row[6], '2026-11-07', row[7]]))
    path.write_text('\n'.join(lines) + '\n', encoding='utf-8', newline='\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--icons-src', type=Path, required=True, help='folder of downloaded Material Symbols SVGs with COMMIT.txt and LICENSE')
    args = parser.parse_args()
    shapes_built, icons_built = build(args.root, args.icons_src)
    print(f'{shapes_built} shapes, {icons_built} icon files')


if __name__ == '__main__':
    main()
