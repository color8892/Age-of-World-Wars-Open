"""OpenHistoricalMap first-level units (admin_level=4) of 1936-01-01 and the stage-2 provinces they contain.

Usage:
    python -I -B scripts/map_gen/fetch_ohm_units_1936.py [--refresh] [--download-only]

Reads (the Overpass answers are pinned in `inputs.lock.tsv`; a cache miss needs the network, and raises under
AOWW_MAP_OFFLINE=1; `python -I -B scripts/map_gen/fetch_inputs.py refresh-ohm` is the supported way to refresh):
    - target/map-data/ohm-1936/units_admin4_tags.json, units_1936_body.json, units_1936_way_licenses.json,
      units_1936_geom.json (cached Overpass responses; same licence screen as fetch_ohm_1936.py)
    - target/map-own/out/global-stage2.json (province centres and projection)

Writes:
    - target/map-own/out/ohm-1936-units.json: for every land province whose centre lies in an open-licence 1936
      first-level unit, `unit` (its English name) and the OHM relation id; the smallest unit that contains the centre wins
    - target/map-own/out/ohm-1936-units-report.txt, ohm-1936-units-credits.txt

OpenHistoricalMap covers only part of the world at this level (Soviet oblasts and Polish voivodeships in part,
the Indian provinces, the Länder and Prussian provinces, the Latin American states, and so on; nothing for
China, Indochina or Yugoslavia), so a province with no hit keeps its present-day unit.
"""
from __future__ import annotations

import argparse
import csv
import json
import os
import re
import sys
from collections import Counter
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch_ohm_1936 import (
    TARGET_DATE, assemble_rings, commit_staged, inv_projection, is_open, license_class, overpass_to_file,
    parse_ohm_date, point_in_ring, ring_area_deg2, ring_bbox,
)

ROOT = Path(__file__).resolve().parents[2]
OHM_DIR = ROOT / "target/map-data/ohm-1936"
OUT_DIR = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))
# Not first-level units of a state: Swedish hundreds and towns, disputes and neutral zones.
SKIP_NAME = re.compile(r"härad|skeppslag|\bstad\b|dispute|neutral zone|Island dispute", re.IGNORECASE)
LATIN = re.compile(r"^[A-Za-z0-9À-ɏ ().,'’/\-–&]+$")


# Relations whose names are wrong in OpenHistoricalMap, found by looking at the boundaries: relation -> the unit's name.
# 2960363 is named Chernivtsi Oblast, but its wikidata item (Q170672), its start event (Donetsk separated from
# Dnipropetrovsk, 1932) and its outline (31-37E, 46-49N) are those of the Dnipropetrovsk Oblast.
NAME_FIXES: dict[int, str] = {2960363: "Dnipropetrovsk Oblast"}


def unit_name(tags: dict, rel_id: int | None = None) -> str | None:
    if rel_id in NAME_FIXES:
        return NAME_FIXES[rel_id]
    for key in ("name:en", "int_name", "name"):
        value = (tags.get(key) or "").strip()
        if value and LATIN.match(value):
            return value.split(" / ")[0] if " / " in value and key == "name" else value
    return None


def load_manual() -> list[dict]:
    """Rows of data/units_1936_manual.csv: a3, present-day unit (or *), optional box, 1936 unit."""
    path = Path(__file__).resolve().parent / "data" / "units_1936_manual.csv"
    lines = [ln for ln in path.read_text(encoding="utf-8").splitlines() if ln and not ln.startswith("#")]
    rows = []
    for r in csv.DictReader(lines):
        box = {k: float(r[k]) if r[k] else d for k, d in (("lon_min", -181.0), ("lon_max", 181.0), ("lat_min", -91.0), ("lat_max", 91.0))}
        rows.append({"a3": r["a3"], "unit": r["unit"], "unit_1936": r["unit_1936"], **box})
    return rows


def manual_unit(rows: list[dict], a3: str, unit: str, lon: float, lat: float) -> str | None:
    for r in rows:
        if (r["a3"] == a3 and r["unit"] in ("*", unit) and r["lon_min"] <= lon <= r["lon_max"]
                and r["lat_min"] <= lat <= r["lat_max"]):
            return r["unit_1936"]
    return None


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--refresh", action="store_true")
    parser.add_argument("--download-only", action="store_true")
    args = parser.parse_args()
    cast(Any, sys.stdout).reconfigure(encoding="utf-8")
    staged: list[tuple[Path, Path]] = []
    q_all = '[out:json][timeout:180];rel["boundary"="administrative"]["admin_level"="4"];out tags;'
    all_rels = overpass_to_file(q_all, OHM_DIR / "units_admin4_tags.json", refresh=args.refresh, staged=staged)["elements"]
    active = []
    for r in all_rels:
        t = r.get("tags", {})
        sd = parse_ohm_date(t.get("start_date"), False)
        ed = parse_ohm_date(t.get("end_date"), True)
        if sd is not None and sd <= TARGET_DATE and (ed is None or ed >= TARGET_DATE) and not SKIP_NAME.search(t.get("name", "")):
            active.append(r["id"])
    id_list = ",".join(str(i) for i in sorted(active))
    body = overpass_to_file(f"[out:json][timeout:180];rel(id:{id_list});out body;", OHM_DIR / "units_1936_body.json",
                            refresh=args.refresh, staged=staged)["elements"]
    ways_lic = overpass_to_file(f'[out:json][timeout:180];rel(id:{id_list});way(r)["license"];out tags;',
                                OHM_DIR / "units_1936_way_licenses.json", refresh=args.refresh, staged=staged)["elements"]
    bad_ways = {w["id"] for w in ways_lic if not is_open(w.get("tags", {}).get("license", ""))}
    by_ways = {w["id"] for w in ways_lic if license_class(w.get("tags", {}).get("license", "")) == "cc-by"}
    open_ids: list[int] = []
    credits: list[str] = []
    skipped: list[str] = []
    for r in body:
        t = r.get("tags", {})
        name = unit_name(t, r["id"]) or t.get("name") or str(r["id"])
        members = [m["ref"] for m in r.get("members", []) if m.get("type") == "way"]
        if not is_open(t.get("license", "")) or any(m in bad_ways for m in members):
            skipped.append(f"{name} ({r['id']}): licence")
            continue
        open_ids.append(r["id"])
        if license_class(t.get("license", "")) == "cc-by" or any(m in by_ways for m in members):
            credits.append(f"  {name} (relation {r['id']})")
    geom = overpass_to_file(f"[out:json][timeout:240];rel(id:{','.join(map(str, sorted(open_ids)))});out geom;",
                            OHM_DIR / "units_1936_geom.json", refresh=args.refresh, staged=staged)["elements"]
    commit_staged(staged)
    if args.download_only:
        print(f"cached {len(all_rels)} admin_level=4 relations, {len(active)} active in 1936, {len(open_ids)} open")
        return

    records = []
    unnamed = 0
    for r in geom:
        name = unit_name(r.get("tags", {}), r["id"])
        if name is None:
            unnamed += 1
            continue
        outer: list[list[tuple[float, float]]] = []
        inner: list[list[tuple[float, float]]] = []
        for m in r.get("members", []):
            if m.get("type") == "way" and "geometry" in m:
                (inner if m.get("role") == "inner" else outer).append([(p["lon"], p["lat"]) for p in m["geometry"]])
        orings, _ = assemble_rings(outer)
        irings, _ = assemble_rings(inner)
        if not orings:
            continue
        items: list[tuple[list[tuple[float, float]], tuple[float, float, float, float], list[list[tuple[float, float]]]]] = [
            (o, ring_bbox(o), []) for o in orings]
        for ir in irings:
            ix, iy = ir[0]
            for o, bb, holes in items:
                if bb[0] <= ix <= bb[2] and bb[1] <= iy <= bb[3] and point_in_ring(ix, iy, o):
                    holes.append(ir)
                    break
        area = sum(ring_area_deg2(o) for o, _, _ in items) - sum(ring_area_deg2(i) for i in irings)
        bbox = (min(b[0] for _, b, _ in items), min(b[1] for _, b, _ in items), max(b[2] for _, b, _ in items), max(b[3] for _, b, _ in items))
        records.append({"rel": r["id"], "name": name, "area": max(area, 1e-9), "bbox": bbox, "outers": items})
    records.sort(key=lambda rec: (rec["area"], rec["rel"]))

    s2 = json.loads((OUT_DIR / "global-stage2.json").read_text(encoding="utf-8"))
    proj = s2["projection"]
    if proj.get("americas_rule") != "none":
        sys.exit("stage 2 output is not from the independent (--own) pipeline")
    result: dict[str, dict] = {}
    per_country: Counter = Counter()
    manual = load_manual()
    by_hand = 0
    for p in (q for q in s2["provinces"] if q["kind"] == "land"):
        lon, lat = inv_projection(proj, p["cx"], p["cy"], americas=False)
        for rec in records:
            bb = rec["bbox"]
            if not (bb[0] <= lon <= bb[2] and bb[1] <= lat <= bb[3]):
                continue
            if any(obb[0] <= lon <= obb[2] and obb[1] <= lat <= obb[3] and point_in_ring(lon, lat, o)
                   and not any(point_in_ring(lon, lat, h) for h in holes) for o, obb, holes in rec["outers"]):
                result[str(p["idx"])] = {"unit": rec["name"], "rel": rec["rel"]}
                per_country[p["a3"]] += 1
                break
        else:
            name = manual_unit(manual, p["a3"], p["unit"], lon, lat)
            if name:
                result[str(p["idx"])] = {"unit": name, "rel": 0}
                per_country[p["a3"]] += 1
                by_hand += 1
    (OUT_DIR / "ohm-1936-units.json").write_text(json.dumps({"provinces": result}, ensure_ascii=False, sort_keys=True), encoding="utf-8")
    lands = sum(1 for q in s2["provinces"] if q["kind"] == "land")
    report = [f"admin_level=4 relations: {len(all_rels)}; active on 1936-01-01: {len(active)}; open licence: {len(open_ids)}; "
              f"geometries kept: {len(records)}; without a Latin name: {unnamed}",
              f"provinces with a 1936 unit: {len(result)} of {lands} ({by_hand} from units_1936_manual.csv)",
              "by present-day country: " + ", ".join(f"{k} {v}" for k, v in sorted(per_country.items(), key=lambda kv: (-kv[1], kv[0]))[:40]),
              "skipped for licence: " + "; ".join(skipped[:20])]
    (OUT_DIR / "ohm-1936-units-report.txt").write_text("\n".join(report) + "\n", encoding="utf-8")
    (OUT_DIR / "ohm-1936-units-credits.txt").write_text(
        "First-level units of 1936-01-01 come from OpenHistoricalMap (https://www.openhistoricalmap.org), CC0 by default.\n"
        "Relations with material under CC BY 4.0 (credit: OpenHistoricalMap contributors):\n" + "\n".join(credits) + "\n", encoding="utf-8")
    print("\n".join(report))


if __name__ == "__main__":
    main()
