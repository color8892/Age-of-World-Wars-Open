"""Check the names of the OpenHistoricalMap first-level units against their wikidata labels (needs curl and a network).

Reads target/map-data/ohm-1936/units_1936_geom.json (written by fetch_ohm_units_1936.py), asks wikidata for the English,
Russian, Ukrainian, German and Polish labels and aliases of every relation's `wikidata` item in batches of 50, and lists the
relations whose name shares no word (nor a 5-letter prefix) with any of them, with their extent and dates. A mislabelled
relation shows up as a name that has nothing to do with the label and an extent that fits the label (the "Chernivtsi
Oblast" that was the Dnipropetrovsk Oblast). Most hits are only historical names of the same place (Parahyba, Goyaz,
Mamuret-ul-Aziz), so read the list; it changes no file but `target/validation/ohm-name-check/`.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
import time
import unicodedata
import urllib.parse
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch_ohm_units_1936 import unit_name

ROOT = Path(__file__).resolve().parents[2]
GEOM = ROOT / "target/map-data/ohm-1936/units_1936_geom.json"
OUT = ROOT / "target/validation/ohm-name-check"
STOP = {"oblast", "province", "region", "krai", "republic", "assr", "ssr", "state", "governorate", "voivodeship",
        "prefecture", "county", "district", "autonomous", "soviet", "socialist", "of", "the", "okrug", "kray",
        "government", "department", "territory", "vilayet", "gubernia"}


def norm(text: str) -> str:
    text = unicodedata.normalize("NFKD", text.lower())
    text = "".join(c for c in text if not unicodedata.combining(c))
    return re.sub(r"[^a-z0-9а-яёіїє]+", " ", text).strip()


def words(text: str) -> set[str]:
    return {t for t in norm(text).split() if t not in STOP and len(t) > 2}


def fetch_labels(ids: list[str]) -> dict[str, list[str]]:
    labels: dict[str, list[str]] = {}
    for i in range(0, len(ids), 50):
        query = urllib.parse.urlencode({"action": "wbgetentities", "ids": "|".join(ids[i:i + 50]),
                                        "props": "labels|aliases", "languages": "en|ru|uk|de|pl", "format": "json"})
        raw = subprocess.run(["curl", "-s", "-A", "aoww-map-pack-check/1.0", "https://www.wikidata.org/w/api.php?" + query],
                             capture_output=True, check=True).stdout
        for key, item in json.loads(raw).get("entities", {}).items():
            names = [lab["value"] for lab in item.get("labels", {}).values()]
            names += [a["value"] for aliases in item.get("aliases", {}).values() for a in aliases]
            labels[key] = names
        time.sleep(1)
    return labels


def main() -> None:
    rels = [r for r in json.loads(GEOM.read_text(encoding="utf-8"))["elements"]
            if r["type"] == "relation" and r.get("tags", {}).get("wikidata")]
    labels = fetch_labels(sorted({r["tags"]["wikidata"] for r in rels}))
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "labels.json").write_text(json.dumps(labels, ensure_ascii=False), encoding="utf-8")
    lines = []
    for r in rels:
        tags = r["tags"]
        name = unit_name(tags, r["id"]) or tags.get("name", "")
        mine = words(name) | words(tags.get("name", ""))
        agrees = any(
            (tw := words(w)) and mine and (tw & mine or any(a[:5] == b[:5] for a in tw for b in mine))
            for w in labels.get(tags["wikidata"], [])
        )
        if not agrees:
            b = r.get("bounds") or {}
            box = [round(b.get(k, 0), 1) for k in ("minlon", "maxlon", "minlat", "maxlat")]
            lines.append(f"{name} (relation {r['id']}, {tags['wikidata']}: {labels.get(tags['wikidata'], [])[:3]}) "
                         f"extent {box}, {tags.get('start_date')} to {tags.get('end_date')}")
    report = f"{len(rels)} relations with a wikidata item, {len(lines)} whose name shares nothing with its labels\n" + "\n".join(lines)
    (OUT / "report.txt").write_text(report + "\n", encoding="utf-8")
    print(report)


if __name__ == "__main__":
    cast(Any, sys.stdout).reconfigure(encoding="utf-8")
    main()
