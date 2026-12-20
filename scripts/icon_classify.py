"""Classify sprites by the directory of their texture in the game's interface definitions.

The original `.gfx` files name each sprite's texture; the directory it sits in says what the
picture is (`gfx/interface/goals` holds national-focus icons, `gfx/leaders` portraits). This
writes one exact mapping per sprite that `art/sprite-metadata.tsv` lists, `art/icon-mappings.pdx`
does not classify yet, and whose texture directory has a rule below. Sprites without a texture
or in a directory with no rule stay unclassified. The generated block sits between markers and
is replaced on every run, so the tool can be rerun after the data changes.

Usage: python scripts/icon_classify.py [--game game-data] [--art art] [--check]
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

BEGIN = "# BEGIN texture-directory classification (scripts/icon_classify.py)"
END = "# END texture-directory classification"

# (texture path prefix, category, shared target); the longest matching prefix wins.
RULES: list[tuple[str, str, str]] = [
    ("gfx/interface/ideas/", "idea", "idea_default"),
    ("gfx/interface/technologies/", "technology", "technology_default"),
    ("gfx/interface/goals/", "focus", "focus_default"),
    ("gfx/interface/decisions/", "decision", "decision_default"),
    ("gfx/interface/traits/", "trait", "trait_default"),
    ("gfx/interface/portraits/", "portrait", "portrait_default"),
    ("gfx/interface/military_industrial_organization/", "mio", "interface_default"),
    ("gfx/interface/military_raids/", "raid", "interface_default"),
    ("gfx/event_pictures/", "event", "event_default"),
    ("gfx/leaders/", "portrait", "portrait_default"),
    ("gfx/aces/", "portrait", "portrait_default"),
    ("gfx/flags/", "flag", "flag_default"),
    ("gfx/interface/", "interface", "interface_default"),
    ("gfx/texticons/", "interface", "interface_default"),
    ("gfx/keyicons/", "interface", "interface_default"),
]

SPRITE = re.compile(r'name\s*=\s*"?(GFX_[\w\-.]+)"?([^{}]*?)texturefile\s*=\s*"?([^"\s}]+)', re.S | re.I)


def normalized(path: str) -> str:
    """Lower-case, forward slashes, no doubled separators (`gfx//interface`)."""
    return re.sub(r"/+", "/", path.replace("\\", "/")).lower()


def textures(game: Path) -> dict[str, str]:
    """First texture each sprite name is defined with, in sorted file order."""
    out: dict[str, str] = {}
    for gfx in sorted((game / "interface").rglob("*.gfx")):
        text = re.sub(r"#[^\n]*", "", gfx.read_text(encoding="utf-8-sig", errors="replace"))
        for match in SPRITE.finditer(text):
            out.setdefault(match.group(1), normalized(match.group(3)))
    return out


def rule_for(path: str) -> tuple[str, str] | None:
    best: tuple[str, str, str] | None = None
    for prefix, category, target in RULES:
        if path.startswith(prefix) and (best is None or len(prefix) > len(best[0])):
            best = (prefix, category, target)
    return (best[1], best[2]) if best else None


def split_existing(text: str) -> str:
    """The hand-made and earlier exact mappings, without a previous generated block."""
    if BEGIN not in text:
        return text.rstrip("\n") + "\n"
    head, _, rest = text.partition(BEGIN)
    _, _, tail = rest.partition(END)
    return (head.rstrip("\n") + "\n" + tail.lstrip("\n")).rstrip("\n") + "\n"


def generate(game: Path, art: Path) -> tuple[str, dict[str, int], int]:
    mappings_path = art / "icon-mappings.pdx"
    base = split_existing(mappings_path.read_text(encoding="utf-8"))
    classified = set(re.findall(r'name = "([^"]+)"', base))
    names = [line.split("\t", 1)[0] for line in (art / "sprite-metadata.tsv").read_text(encoding="utf-8").splitlines()[1:] if line]
    tex = textures(game)
    lines: list[str] = []
    counts: dict[str, int] = {}
    left = 0
    for name in sorted(set(names) - classified):
        path = tex.get(name)
        rule = rule_for(path) if path else None
        if rule is None:
            left += 1
            continue
        category, target = rule
        counts[category] = counts.get(category, 0) + 1
        lines.append(f'mapping = {{ name = "{name}" category = "{category}" shared_target = "{target}" }}')
    block = "\n".join([BEGIN, *lines, END]) + "\n"
    return base + block, counts, left


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--game", type=Path, default=Path("game-data"))
    parser.add_argument("--art", type=Path, default=Path("art"))
    parser.add_argument("--check", action="store_true", help="fail when the file is out of date instead of writing")
    args = parser.parse_args(argv)
    text, counts, left = generate(args.game, args.art)
    target = args.art / "icon-mappings.pdx"
    summary = ", ".join(f"{k} {v}" for k, v in sorted(counts.items()))
    print(f"classified {sum(counts.values())} ({summary}); unclassified {left}")
    if args.check:
        if target.read_text(encoding="utf-8") != text:
            print("art/icon-mappings.pdx is out of date; run scripts/icon_classify.py", file=sys.stderr)
            return 1
        return 0
    target.write_text(text, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
