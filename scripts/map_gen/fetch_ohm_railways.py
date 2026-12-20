"""OpenHistoricalMap railways of 1936-01-01, strictly CC0: target/map-data/ohm-1936/ohm-1936-railways.geojson.

Usage:
    python -I -B scripts/map_gen/fetch_ohm_railways.py --check-existing   no network: validate the pinned file
    python -I -B scripts/map_gen/fetch_ohm_railways.py --refresh          live Overpass: new tag list and geometry
    python -I -B scripts/map_gen/fetch_ohm_railways.py --resume           reuse the cached tag list and chunks of a failed run

`python -I -B scripts/map_gen/fetch_inputs.py refresh-ohm` runs --refresh and then rewrites the lock rows. OHM is live
data: a new file never has the bytes of the old one, so a refresh changes the pack's railways (and every checksum
after it). The reader is `build_open_railways.py` (stage 9), which needs a FeatureCollection of LineStrings.

How the pinned file was made (reconstructed on 2026-12-11 from the cache `railways_all_tags.json`, whose 193,619
elements are all `way["railway"="rail"]`; the one-off script of 2026-12-05 was not kept) and what this producer does:

  1. tag list    way["railway"="rail"]; out tags;   cached as ohm-1936/railways_all_tags.json
  2. selection   start_date parses and is <= 1936-01-01; end_date absent, unparseable or >= 1936-01-01 (the same rule as
                 the borders: `parse_ohm_date`, `TARGET_DATE`); licence screening "strictly CC0": `license_class` is
                 "cc0" (tag absent, empty, CC0 or CC0-1.0), so CC BY and every other licence is left out. Checked: this
                 rule applied to the cached tag list gives exactly the 113,441 distinct ids of the pinned file.
  3. geometry    way(id:...); out geom;   in chunks of 2,000 ids
  4. features    sorted by osm_id, one per id; properties osm_id, name (name:en, else name), start_date, end_date, tracks,
                 usage, service, electrified, license (a missing tag is ""); coordinates [lon, lat] rounded to 5 decimals,
                 consecutive equal points kept; compact ASCII JSON without a trailing newline (the pinned file is
                 reproduced byte for byte from its own features by `serialize`).

The pinned file has one id twice (200387891, two different geometries; the cached tag list holds it twice too); this
producer keeps the first. Step 3 was not run against the live service when this file was written (the offline test
used a synthetic Overpass answer); the answer layout is the documented `out geom` one.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
from collections import Counter
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fetch_ohm_1936 as ohm

OUTPUT = ohm.OHM_DIR / "ohm-1936-railways.geojson"
TAGS_CACHE = ohm.OHM_DIR / "railways_all_tags.json"
CHUNK_DIR = ohm.OHM_DIR / "railways-chunks"
TAGS_QUERY = '[out:json][timeout:300];way["railway"="rail"];out tags;'
CHUNK_IDS = 2000
PROPERTY_KEYS = ("osm_id", "name", "start_date", "end_date", "tracks", "usage", "service", "electrified", "license")
STRING_KEYS = PROPERTY_KEYS[1:]
DECIMALS = 5


def is_wanted(tags: dict[str, str]) -> bool:
    """A railway=rail way that existed on 1936-01-01 and whose licence tag allows only CC0."""
    if tags.get("railway") != "rail":
        return False
    start = ohm.parse_ohm_date(tags.get("start_date"), is_end=False)
    if start is None:
        return False
    end = ohm.parse_ohm_date(tags.get("end_date"), is_end=True)
    if not (start <= ohm.TARGET_DATE and (end is None or end >= ohm.TARGET_DATE)):
        return False
    return ohm.license_class(tags.get("license", "")) == "cc0"


def select_ids(elements: list[dict[str, Any]]) -> list[int]:
    return sorted({e["id"] for e in elements if e.get("type") == "way" and is_wanted(e.get("tags") or {})})


def make_feature(element: dict[str, Any]) -> dict[str, Any] | None:
    """One GeoJSON feature from an Overpass `out geom` way, or None when it has fewer than two points."""
    tags = element.get("tags") or {}
    points = [[round(p["lon"], DECIMALS), round(p["lat"], DECIMALS)] for p in element.get("geometry") or [] if p]
    if len(points) < 2:
        return None
    properties: dict[str, Any] = {"osm_id": element["id"], "name": tags.get("name:en") or tags.get("name") or ""}
    for key in STRING_KEYS[1:]:
        properties[key] = tags.get(key, "")
    return {"type": "Feature", "properties": properties, "geometry": {"type": "LineString", "coordinates": points}}


def serialize(features: list[dict[str, Any]]) -> bytes:
    return json.dumps({"type": "FeatureCollection", "features": features}, separators=(",", ":")).encode("ascii")


def chunk_features(index: int, ids: list[int], stamp: str) -> dict[str, Any]:
    """The features of one chunk of ids, from the chunk cache or from Overpass (cached when done)."""
    name = hashlib.sha256((stamp + "|" + ",".join(map(str, ids))).encode("ascii")).hexdigest()[:12]
    cached = CHUNK_DIR / f"chunk-{index:04d}-{name}.json"
    if cached.exists():
        return json.loads(cached.read_text(encoding="ascii"))
    query = f"[out:json][timeout:180];way(id:{','.join(map(str, ids))});out geom;"
    answer = ohm.overpass_query(query, cached.with_name(cached.name + ".part"))
    found: dict[str, Any] = {
        "features": [], "asked": len(ids), "returned": 0, "dropped": 0,
        "base": answer.get("osm3s", {}).get("timestamp_osm_base", ""),
    }
    for element in answer.get("elements", []):
        if element.get("type") != "way":
            continue
        found["returned"] += 1
        feature = make_feature(element) if is_wanted(element.get("tags") or {}) else None
        if feature is None:
            found["dropped"] += 1  # edited since the tag list was taken, or no usable geometry
        else:
            found["features"].append(feature)
    cached.write_text(json.dumps(found, separators=(",", ":")), encoding="ascii")
    cached.with_name(cached.name + ".part").unlink(missing_ok=True)
    return found


def build(refresh: bool) -> dict[str, Any]:
    """Write OUTPUT; `refresh` starts over (new tag list, no chunk cache), otherwise cached parts are reused."""
    if refresh:
        shutil.rmtree(CHUNK_DIR, ignore_errors=True)
    tags = ohm.overpass_to_file(TAGS_QUERY, TAGS_CACHE, refresh=refresh)
    stamp = str(tags.get("osm3s", {}).get("timestamp_osm_base", ""))
    ids = select_ids(tags["elements"])
    CHUNK_DIR.mkdir(parents=True, exist_ok=True)
    by_id: dict[int, dict[str, Any]] = {}
    totals: Counter[str] = Counter()
    bases: set[str] = set()
    for index, start in enumerate(range(0, len(ids), CHUNK_IDS)):
        part = ids[start:start + CHUNK_IDS]
        found = chunk_features(index, part, stamp)
        for key in ("asked", "returned", "dropped"):
            totals[key] += found[key]
        bases.add(found["base"])
        for feature in found["features"]:
            by_id.setdefault(feature["properties"]["osm_id"], feature)
        print(f"chunk {index + 1}/{-(-len(ids) // CHUNK_IDS)}: {len(by_id)} features", flush=True)
    features = [by_id[i] for i in sorted(by_id)]
    part_path = OUTPUT.with_name(OUTPUT.name + ".part")
    part_path.write_bytes(serialize(features))
    os.replace(part_path, OUTPUT)
    shutil.rmtree(CHUNK_DIR, ignore_errors=True)
    return {
        "tag_snapshot": stamp, "geometry_snapshots": sorted(b for b in bases if b), "selected_ids": len(ids),
        "asked": totals["asked"], "returned": totals["returned"], "dropped": totals["dropped"], "features": len(features),
    }


def check_existing(path: Path, tags_path: Path | None) -> int:
    """Validate a railways file against what build_open_railways.py needs; 1 on any violation, else 0."""
    problems: Counter[str] = Counter()
    examples: dict[str, str] = {}

    def bad(kind: str, detail: str) -> None:
        problems[kind] += 1
        examples.setdefault(kind, detail)

    data = json.loads(path.read_text(encoding="utf-8"))
    features = data.get("features") if isinstance(data, dict) else None
    if not isinstance(data, dict) or data.get("type") != "FeatureCollection" or not isinstance(features, list) or not features:
        print(f"{path}: not a non-empty FeatureCollection")
        return 1
    ids: list[int] = []
    licences: Counter[str] = Counter()
    usages: Counter[str] = Counter()
    points = 0
    for position, feature in enumerate(features):
        where = f"feature {position}"
        properties = feature.get("properties") if isinstance(feature, dict) else None
        geometry = feature.get("geometry") if isinstance(feature, dict) else None
        if not isinstance(feature, dict) or feature.get("type") != "Feature" or not isinstance(properties, dict):
            bad("not a Feature with properties", where)
            continue
        if tuple(properties) != PROPERTY_KEYS:
            bad("property keys differ from the schema", f"{where}: {tuple(properties)}")
            continue
        if not isinstance(properties["osm_id"], int) or isinstance(properties["osm_id"], bool):
            bad("osm_id is not an integer", where)
            continue
        ids.append(properties["osm_id"])
        where = f"osm_id {properties['osm_id']}"
        if any(not isinstance(properties[key], str) for key in STRING_KEYS):
            bad("a string property is not a string", where)
            continue
        licences[properties["license"]] += 1
        usages[properties["usage"]] += 1
        if ohm.license_class(properties["license"]) != "cc0":
            bad("licence is not strictly CC0", f"{where}: {properties['license']!r}")
        start = ohm.parse_ohm_date(properties["start_date"], is_end=False)
        end = ohm.parse_ohm_date(properties["end_date"], is_end=True)
        if start is None or start > ohm.TARGET_DATE:
            bad("start_date missing, unparseable or after 1936-01-01", f"{where}: {properties['start_date']!r}")
        if end is not None and end < ohm.TARGET_DATE:
            bad("end_date before 1936-01-01", f"{where}: {properties['end_date']!r}")
        if not isinstance(geometry, dict) or geometry.get("type") != "LineString":
            bad("geometry is not a LineString", where)
            continue
        coordinates = geometry.get("coordinates")
        if not isinstance(coordinates, list) or len(coordinates) < 2:
            bad("fewer than two points", where)
            continue
        points += len(coordinates)
        for point in coordinates:
            ok = (
                isinstance(point, list) and len(point) == 2
                and all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in point)
                and -180 <= point[0] <= 180 and -90 <= point[1] <= 90
            )
            if not ok:
                bad("a point is not [lon, lat] in range", f"{where}: {point!r}")
                break
    print(f"{path}: {len(features)} features, {len(set(ids))} distinct osm_id, {points} points")
    print(f"  licence values: {dict(licences.most_common())}")
    print(f"  usage values (>= 100): {dict((k, v) for k, v in usages.most_common() if v >= 100)}")
    if ids != sorted(ids):
        print("  note: features are not sorted by osm_id (the reader does not mind)")
    repeated = sorted(i for i, n in Counter(ids).items() if n > 1)
    if repeated:
        print(f"  warning: osm_id repeated: {repeated} (the reader keeps both; the producer keeps the first)")
    if serialize(features) == path.read_bytes():
        print("  format: byte-identical to this producer's serialization of its own features")
    else:
        print("  format: differs from this producer's serialization (compact ASCII JSON, no newline); the reader parses either")
    if tags_path is not None and tags_path.exists():
        tag_ids = set(select_ids(json.loads(tags_path.read_text(encoding="utf-8"))["elements"]))
        extra, missing = sorted(set(ids) - tag_ids), sorted(tag_ids - set(ids))
        print(
            f"  selection rule on {tags_path.name}: {len(tag_ids)} ids; in the file but not selected: {len(extra)}; "
            f"selected but not in the file: {len(missing)}"
        )
    for kind, count in problems.items():
        print(f"  VIOLATION x{count}: {kind} (first: {examples[kind]})")
    print("  schema: " + ("FAIL" if problems else "PASS"))
    return 1 if problems else 0


def main() -> int:
    cast(Any, sys.stdout).reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description="1936 railway ways of OpenHistoricalMap, strictly CC0.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check-existing", action="store_true", help="validate the pinned file; no network")
    mode.add_argument("--refresh", action="store_true", help="re-download the tag list and all geometry (live Overpass)")
    mode.add_argument("--resume", action="store_true", help="continue from the cached tag list and chunks (fetches only misses)")
    parser.add_argument("--file", type=Path, default=OUTPUT, help="--check-existing: the file to validate")
    args = parser.parse_args()
    if args.check_existing:
        return check_existing(args.file, TAGS_CACHE)
    summary = build(refresh=args.refresh)
    for key, value in summary.items():
        print(f"{key}: {value}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
