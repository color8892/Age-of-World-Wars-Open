"""Build a BMFont (text .fnt plus PNG pages) from an OFL font for crates/assets/src/assets/font.rs.

The UI fonts in ui/fonts/ come from the OFL Noto Sans TC variable font (Version 2.04, its name table carries the
SIL OFL 1.1 notice, see ui/fonts/LICENSE-OFL-noto-sans.txt and art/licenses.tsv). The repository does not carry the
source font; point --font at an installed copy. Typical runs (from the repository root):

  rebuild the committed Traditional atlas and add every character of a generated content pack (the Simplified
  fallback atlas keeps the characters this font lacks, so they are skipped here and only truly absent ones are
  reported):
    python -I -B scripts/build_fonts.py --font C:/Windows/Fonts/NotoSansTC-VF.ttf --size 16 --name ui_sans_tc_16
        --keep-existing --interface --pack target/map-own/pack --skip-fnt ui/fonts/ui_sans_sc_16.fnt
    (repeat with --size 22 / 40 and the matching --name and --skip-fnt)

  check that the committed atlases of every size cover the interface text of this repository (run by
  `python scripts/aoww.py check`; needs no font):
    python -I -B scripts/build_fonts.py --check-committed

  list characters of a pack that no committed atlas defines (needs no font, exit 1 when any is missing):
    python -I -B scripts/build_fonts.py --check ui/fonts/ui_sans_tc_16.fnt --check ui/fonts/ui_sans_sc_16.fnt
        --pack target/map-own/pack

The Simplified fallback atlas (ui_sans_sc_*) is built from Noto Sans SC the same way, with --skip-fnt pointing at the
matching Traditional .fnt, and only needs a rebuild when the pack uses a character that only that font can draw.

--interface adds the characters of the string literals in the Rust sources (the engine texts and everything the panels
draw directly) and of content/own/localisation. Comments, test files and the command-line tools in src/entry and
src/cli do not count. The game skips a character that no atlas defines without any message, so add the missing ones
with a rebuild when the check fails.

--keep-existing makes the build monotonic: every glyph the output .fnt already defines is copied with its bitmap and
metrics and only new characters are drawn, so a rebuild never drops or changes a glyph. This does not depend on the
layout engine: Pillow without FriBiDi cannot draw the 19 accented Latin letters that the font has only as a base letter
plus a mark, and rounds some Latin advances differently. It also holds when the sources that first selected a character
are not at hand (the committed charset was chosen from text that this build does not read). --pack is optional and
defaults to none, so the repository build never needs target/. The .fnt is written with LF line endings because art/licenses.tsv hashes it byte for byte.
"""
from __future__ import annotations

import argparse
import io
import re
import sys
import threading
from collections.abc import Iterable, Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import NamedTuple, TypedDict

from PIL import Image, ImageDraw, ImageFont

PAGE = 2048
PAD = 1


SUFFIXES = ('.yml', '.txt', '.rs')
ROOT = Path(__file__).resolve().parents[1]
SIZES = (16, 22, 40)

# Comments are matched so that quotes inside them do not open a literal; only the named text groups are kept.
RUST_TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/'
    r'|\br(?P<hashes>#*)"(?P<raw>.*?)"(?P=hashes)'
    r'|"(?P<string>(?:\\.|[^"\\])*)"'
    r"|'(?P<char>\\u\{[^}]*\}|\\.|[^'\\])'", re.DOTALL)
RUST_ESCAPE = re.compile(r'\\(?:u\{([0-9a-fA-F_]+)\}|.)', re.DOTALL)

# (char, x, baseline y) of one glyph on a page, and the nine numbers of one .fnt `char` line.
Placement = tuple[str, int, int]
Entry = tuple[int, int, int, int, int, int, int, int, int]


class Kept(NamedTuple):
    """A glyph taken over from an earlier atlas."""
    bitmap: Image.Image
    xoffset: int
    yoffset: int
    xadvance: int


class BuildResult(TypedDict):
    glyphs: int
    pages: int
    missing: list[str]


def charset(paths: Iterable[Path]) -> list[str]:
    """Printable ASCII plus every non-control character used by the given files."""
    chars = set(map(chr, range(32, 127)))
    for path in paths:
        files = sorted(f for f in path.rglob('*') if f.suffix in SUFFIXES) if path.is_dir() else [path]
        for file in files:
            chars.update(c for c in file.read_text(encoding='utf-8-sig', errors='ignore') if c.isprintable())
    return sorted(chars)


def rust_literals(source: str) -> set[str]:
    """Printable characters of the string and character literals of a Rust source, without comments."""
    chars: set[str] = set()
    for token in RUST_TOKEN.finditer(source):
        chars.update(token['raw'] or '')
        # Only \\u{...} names a character that could need a glyph; the other escapes are ASCII.
        escaped = token['string'] or token['char'] or ''
        chars.update(RUST_ESCAPE.sub(lambda m: chr(int(m[1].replace('_', ''), 16)) if m[1] else '', escaped))
    return {c for c in chars if c.isprintable()}


def is_interface_source(path: Path) -> bool:
    """False for tests and for the command-line tools, whose text goes to the terminal."""
    return not ('tests' in path.parts or path.stem.endswith('tests') or path.parts[:2] in (('src', 'entry'), ('src', 'cli')))


def interface_chars(root: Path) -> set[str]:
    """Characters of the text this repository itself can put on screen."""
    chars = set(charset([root / 'content/own/localisation']))
    for tree in ('src', 'crates'):
        for path in (root / tree).rglob('*.rs'):
            if is_interface_source(path.relative_to(root)):
                chars |= rust_literals(path.read_text(encoding='utf-8'))
    return chars


def check_committed(root: Path) -> list[str]:
    """One message per atlas size that cannot draw all of the interface text."""
    chars = sorted(interface_chars(root))
    errors = []
    for size in SIZES:
        absent = uncovered(chars, [root / f'ui/fonts/ui_sans_{script}_{size}.fnt' for script in ('tc', 'sc')])
        if absent:
            errors.append(f'{size} px fonts lack {len(absent)} interface characters: {"".join(absent)} '
                          f'({code_points(absent)}); rebuild them as scripts/build_fonts.py describes')
    return errors


def pack_text(pack: Path) -> Path:
    """The localisation tree of a generated content pack, the only part of it that is drawn as UI text."""
    text = pack / 'localisation'
    if not text.is_dir():
        raise SystemExit(f'--pack {pack}: no localisation directory')
    return text


def has_glyph(font: ImageFont.FreeTypeFont, char: str, missing: tuple[tuple[int, int], bytes]) -> bool:
    """A character is missing when it draws the same bitmap as an unassigned code point."""
    mask = font.getmask(char)
    return mask.size != missing[0] or bytes(mask) != missing[1]


def covered(fnt: Path) -> set[str]:
    """Characters a finished .fnt already defines (empty when the file does not exist yet)."""
    if not fnt.is_file():
        return set()
    lines = fnt.read_text(encoding='utf-8').splitlines()
    return {chr(int(line.split('id=')[1].split()[0])) for line in lines if line.startswith('char ')}


def existing_glyphs(fnt: Path) -> dict[str, Kept]:
    """Every glyph of a finished atlas (empty when the file does not exist yet)."""
    if not fnt.is_file():
        return {}
    pages: dict[int, Image.Image] = {}
    glyphs: dict[str, Kept] = {}
    for line in fnt.read_text(encoding='utf-8').splitlines():
        tag, _, rest = line.partition(' ')
        if tag not in ('page', 'char'):
            continue
        field = dict(part.split('=', 1) for part in rest.split())
        if tag == 'page':
            with Image.open(fnt.parent / field['file'].strip('"')) as page:
                pages[int(field['id'])] = page.convert('RGBA')
            continue
        x, y, width, height = (int(field[key]) for key in ('x', 'y', 'width', 'height'))
        glyphs[chr(int(field['id']))] = Kept(
            pages[int(field['page'])].crop((x, y, x + width, y + height)),
            int(field['xoffset']), int(field['yoffset']), int(field['xadvance']))
    return glyphs


def uncovered(chars: Iterable[str], fnts: Sequence[Path]) -> list[str]:
    """Characters that none of the given .fnt files defines."""
    have: set[str] = set()
    for fnt in fnts:
        have |= covered(fnt)
    return [c for c in chars if c not in have]


def build(font_path: Path, size: int, chars: Sequence[str], out: Path, name: str,
          variation: str | None = None, kept: Mapping[str, Kept] | None = None) -> BuildResult:
    kept = kept or {}
    font = ImageFont.truetype(str(font_path), size)
    if variation:
        font.set_variation_by_name(variation)
    ascent, descent = font.getmetrics()
    line_height = ascent + descent
    blank = font.getmask('\U0010FFFD')
    missing_bitmap = (blank.size, bytes(blank))
    out.mkdir(parents=True, exist_ok=True)
    pages: list[list[Placement]] = []
    entries: list[Entry] = []
    missing: list[str] = []
    x = y = PAGE
    for char in chars:
        old = kept.get(char)
        if old is None and char != ' ' and not has_glyph(font, char, missing_bitmap):
            missing.append(char)
            continue
        if old is not None:
            (width, height), left, top, advance = old.bitmap.size, old.xoffset, old.yoffset - ascent, old.xadvance
        else:
            # Pillow types the box as floats; with an anchor it holds whole pixels, so int() changes no value.
            left, top, right, bottom = (int(v) for v in font.getbbox(char, anchor='ls'))
            width, height, advance = max(right - left, 0), max(bottom - top, 0), round(font.getlength(char))
        if x + width + PAD > PAGE:
            x, y = PAD, y + line_height + PAD
        if y + line_height + PAD > PAGE:
            pages.append([])
            x = y = PAD
        pages[-1].append((char, x - left, y + ascent))
        entries.append((ord(char), x, y + ascent + top, width, height, left, ascent + top, advance, len(pages) - 1))
        x += width + PAD
    thread_local = threading.local()

    def render_page(task: tuple[int, list[Placement]]) -> None:
        index, glyphs = task
        worker_font = getattr(thread_local, 'font', None)
        if worker_font is None:
            worker_font = ImageFont.truetype(str(font_path), size)
            if variation:
                worker_font.set_variation_by_name(variation)
            thread_local.font = worker_font
        page = Image.new('RGBA', (PAGE, PAGE), (255, 255, 255, 0))
        draw = ImageDraw.Draw(page)
        for char, px, py in glyphs:
            old = kept.get(char)
            if old is not None:
                page.paste(old.bitmap, (px + old.xoffset, py - ascent + old.yoffset))
                continue
            draw.text((px, py), char, font=worker_font, fill=(255, 255, 255, 255), anchor='ls')
        page.save(out / f'{name}_{index}.png')

    if pages:
        with ThreadPoolExecutor() as pool:
            list(pool.map(render_page, enumerate(pages)))
    lines = [f'info face="{name}" size={size}',
             f'common lineHeight={line_height} base={ascent} scaleW={PAGE} scaleH={PAGE} pages={len(pages)}']
    for index in range(len(pages)):
        lines.append(f'page id={index} file="{name}_{index}.png"')
    lines.append(f'chars count={len(entries)}')
    lines += ['char id={} x={} y={} width={} height={} xoffset={} yoffset={} xadvance={} page={}'.format(*entry)
              for entry in entries]
    # Bytes, not write_text: Windows would turn the newlines into CRLF and break the ledger hash.
    (out / f'{name}.fnt').write_bytes(('\n'.join(lines) + '\n').encode('utf-8'))
    return {'glyphs': len(entries), 'pages': len(pages), 'missing': missing}


def code_points(chars: Iterable[str]) -> str:
    return ' '.join(f'U+{ord(c):04X}' for c in chars)


def main() -> int:
    if isinstance(sys.stdout, io.TextIOWrapper):
        sys.stdout.reconfigure(encoding='utf-8')  # the report quotes characters a Windows code page lacks
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--font', type=Path, help='the TrueType/OpenType font to rasterise (not needed with --check)')
    parser.add_argument('--size', type=int, default=16)
    parser.add_argument('--name', default='noto_sans_tc_16')
    parser.add_argument('--out', type=Path, default=Path('ui/fonts'))
    parser.add_argument('--variation', default='Regular')
    parser.add_argument('--skip-fnt', type=Path, action='append', default=[],
                        help='characters already defined by this .fnt are left to it (fallback fonts)')
    parser.add_argument('--text', type=Path, action='append', default=[],
                        help='file or directory whose characters must be covered')
    parser.add_argument('--pack', type=Path, default=None,
                        help='generated content pack directory; the characters of its localisation/ must be covered')
    parser.add_argument('--interface', action='store_true',
                        help='also cover the text of the Rust sources and of content/own/localisation')
    parser.add_argument('--check-committed', action='store_true',
                        help='check every committed atlas size against the --interface text, then stop')
    parser.add_argument('--keep-existing', action='store_true',
                        help='also keep every glyph the output .fnt already defines, unchanged')
    parser.add_argument('--check', type=Path, action='append', default=[],
                        help='report characters of --text/--pack that none of these .fnt files defines, then stop')
    args = parser.parse_args()
    if args.check_committed:
        errors = check_committed(ROOT)
        print('\n'.join(errors) if errors else 'interface fonts: every character has a glyph')
        return int(bool(errors))
    paths = list(args.text)
    if args.pack is not None:
        paths.append(pack_text(args.pack))
    chars = charset(paths)
    if args.interface:
        chars = sorted(set(chars) | interface_chars(ROOT))
    if args.check:
        absent = uncovered(chars, args.check)
        detail = f': {code_points(absent)}' if absent else ''
        print(f'{len(chars)} characters needed, {len(absent)} without a glyph{detail}')
        return int(bool(absent))
    if args.font is None:
        parser.error('--font is required unless --check is given')
    kept = existing_glyphs(args.out / f'{args.name}.fnt') if args.keep_existing else {}
    chars = sorted(set(chars) | set(kept))
    for fnt in args.skip_fnt:
        skipped = covered(fnt)
        chars = [c for c in chars if c in kept or c not in skipped]
    result = build(args.font, args.size, chars, args.out, args.name, args.variation, kept)
    missing = result['missing']
    detail = f': {code_points(missing)}' if missing else ''
    print(f"{result['glyphs']} glyphs, {result['pages']} pages, {len(missing)} missing{detail}")
    return int(bool(missing))


if __name__ == '__main__':
    raise SystemExit(main())
