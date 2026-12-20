#!/usr/bin/env python3
"""Write a text overlay that swaps the original game's brand names for ours.

The overlay changes only what the player reads. It never edits `game-data/` and never touches
country, city or person names (those are history, not branding). It is built from the
localisation files on this machine and written to `content/text-overlay/`, which git ignores:
the repository must not carry the original's text.

    python3 scripts/make_text_overlay.py [--game game-data] [--out content/text-overlay]
"""
from __future__ import annotations

import argparse
import re
from pathlib import Path

PRODUCT = {"english": "Age of World Wars", "simp_chinese": "世界战争时代"}
SHORT = {"english": "AoWW", "simp_chinese": "AoWW"}
PUBLISHER = {"english": "the publisher", "simp_chinese": "发行商"}

# Case-sensitive on purpose: "Paradox" the company, not "paradox" the word or a key such as
# `paradisus_paradoxum_tt`. Order matters: longest brand first.
RULES = {
    "english": [
        (r"Hearts of Iron (?:IV|4)", lambda l: PRODUCT[l]),
        (r"Hearts of Iron (?:III|3|II|2)", lambda l: PRODUCT[l]),
        (r"Hearts of Iron", lambda l: PRODUCT[l]),
        (r"HOI ?[234]|HOI ?I{2,3}|HOI ?IV", lambda l: SHORT[l]),
        (r"Paradox Interactive", lambda l: PUBLISHER[l]),
        (r"\bParadox\b", lambda l: PUBLISHER[l]),
    ],
    "simp_chinese": [
        (r"《钢铁雄心(?:IV|4|III|3|II|2)》", lambda l: "《" + PRODUCT[l] + "》"),
        (r"钢铁雄心(?:IV|4|III|3|II|2)", lambda l: PRODUCT[l]),
        (r"Hearts of Iron (?:IV|4)", lambda l: PRODUCT[l]),
        (r"Hearts of Iron (?:III|3|II|2)", lambda l: PRODUCT[l]),
        (r"Hearts of Iron", lambda l: PRODUCT[l]),
        (r"HOI ?[234]|HOI ?I{2,3}|HOI ?IV", lambda l: SHORT[l]),
        (r"\bParadox\b", lambda l: PUBLISHER[l]),
    ],
}
LINE = re.compile(r'^(\s*)([A-Za-z0-9_.\-]+):(\d*)\s+"(.*)"\s*$')


def rewrite(text: str, language: str) -> str:
    for pattern, replacement in RULES[language]:
        text = re.sub(pattern, lambda m: replacement(language), text)
    return text


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--game", default="game-data")
    parser.add_argument("--out", default="content/text-overlay")
    args = parser.parse_args()
    game, out = Path(args.game), Path(args.out)
    total = 0
    for language in PRODUCT:
        entries: dict[str, str] = {}
        for path in sorted((game / "localisation" / language).rglob("*.yml")):
            for raw in path.read_text(encoding="utf-8-sig", errors="replace").split("\n"):
                match = LINE.match(raw)
                if not match:
                    continue
                key, value = match.group(2), match.group(4)
                changed = rewrite(value, language)
                if changed != value:
                    entries[key] = changed  # later files win, like the game
        folder = out / language
        folder.mkdir(parents=True, exist_ok=True)
        body = "".join(f' {key}: "{value}"\n' for key, value in sorted(entries.items()))
        (folder / f"brand_l_{language}.yml").write_text("﻿l_" + language + ":\n" + body, encoding="utf-8", newline="\n")
        print(f"{language}: {len(entries)} keys")
        total += len(entries)
    print(f"{total} keys written to {out}")


if __name__ == "__main__":
    main()
