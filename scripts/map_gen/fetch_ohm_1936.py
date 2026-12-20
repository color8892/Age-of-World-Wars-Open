"""Fetch OpenHistoricalMap 1936-01-01 CC0 / CC BY 4.0 admin_level=2 borders and assign them to stage-2 provinces.

Usage:
    python -I -B scripts/map_gen/fetch_ohm_1936.py [--refresh] [--download-only] [--admin2-geojson]

Reads (the Overpass answers are pinned in `inputs.lock.tsv`; a cache miss needs the network, and raises under
AOWW_MAP_OFFLINE=1; `python -I -B scripts/map_gen/fetch_inputs.py refresh-ohm` is the supported way to refresh):
    - target/map-data/ohm-1936/all_admin2_tags.json, active_1936_body.json, active_1936_way_licenses.json,
      open_1936_geom.json (cached Overpass responses)
    - target/map-proto/out/global-stage2.json (10,169 land province centroids & projection)
    - target/map-proto/out/global-stage3-remap.json (stage-2 idx -> data-global province ID; not in own mode)
    - target/map-proto/data-global/history/states/*.txt (read-only, for 1936 owner comparison; not in own mode)

Writes (never into the input folder, except the Overpass cache files on a download):
    - target/map-proto/out/ohm-1936-owners.json
    - target/map-proto/out/ohm-1936-credits.txt
    - target/map-proto/out/ohm-1936-report.txt
    - target/map-data/ohm-1936/ohm-1936-admin2.geojson only with --admin2-geojson (a debugging copy no stage reads)

--download-only stops after the four Overpass answers are cached (no stage-2 output needed). A refresh downloads all
four answers to temporary names and renames them together at the end, so a failure leaves the old cache whole.
"""
from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
import time
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch_inputs import require_online
from sovereignty_1936 import IGNORED_OHM_IDS, OHM_NAMES, norm

ROOT = Path(__file__).resolve().parents[2]
OHM_DIR = ROOT / "target/map-data/ohm-1936"
OUT_DIR = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-proto/out"))
STATES_DIR = ROOT / "target/map-proto/data-global/history/states"

OVERPASS_URL = "https://overpass-api.openhistoricalmap.org/api/interpreter"
CURL_BIN = "C:/Windows/System32/curl.exe"
TARGET_DATE = (1936, 1, 1)

CC_BY_SPELLINGS = frozenset({
    "ccby40", "ccby4.0", "ccby40international", "creativecommonsby40international",
    "creativecommonsattribution40international", "creativecommonsattribution40internationallicense",
})


def license_class(license_val: str | None) -> str:
    """'cc0' (absent, empty or CC0), 'cc-by' (CC BY 4.0 in any common spelling) or 'other'.

    "CCO 4.0" (letter O) is deliberately 'other': it is ambiguous, and the rule of 2026-12-10 is to skip it.
    """
    if not license_val or not license_val.strip():
        return "cc0"
    low = license_val.strip().lower()
    if low.startswith("cc0"):
        return "cc0"
    flat = re.sub(r"[^a-z0-9]", "", low)
    if flat in CC_BY_SPELLINGS or flat.startswith("ccby40") or flat.startswith("creativecommonsattribution40"):
        return "cc-by"
    return "other"


def is_open(license_val: str | None) -> bool:
    return license_class(license_val) != "other"


def parse_ohm_date(s: str | None, is_end: bool = False) -> tuple[int, int, int] | None:
    """Parse YYYY, YYYY-MM, or YYYY-MM-DD into a comparable (Y, M, D) tuple."""
    if not s:
        return None
    m = re.match(r"^(-?\d{1,4})(?:-(\d{1,2})(?:-(\d{1,2}))?)?$", s.strip())
    if not m:
        return None
    y = int(m.group(1))
    mo = int(m.group(2)) if m.group(2) else (12 if is_end else 1)
    d = int(m.group(3)) if m.group(3) else (31 if is_end else 1)
    return (y, mo, d)


def overpass_failed(answer: dict) -> bool:
    """Overpass reports a timeout or an exhausted memory limit as valid JSON with a `remark` and fewer elements."""
    remark = str(answer.get("remark", "")).lower()
    return "runtime error" in remark or "timed out" in remark or "out of memory" in remark


def overpass_query(query: str, work_file: Path) -> dict:
    """POST one Overpass query with curl.exe into the scratch file `work_file` and return the parsed answer.

    Retries four times; an answer that is not complete JSON, or carries a runtime-error remark, counts as a failure.
    """
    require_online(f"Overpass query for {work_file.name.removesuffix('.part')}")
    work_file.parent.mkdir(parents=True, exist_ok=True)
    for attempt in range(4):
        work_file.unlink(missing_ok=True)
        try:
            res = subprocess.run(
                [
                    CURL_BIN, "-sS", "-f",
                    "--data-urlencode", f"data={query}",
                    "-o", str(work_file),
                    OVERPASS_URL,
                ],
                capture_output=True,
                text=True,
                timeout=240,
            )
            done = res.returncode == 0
        except subprocess.TimeoutExpired:
            done = False
        if done and work_file.exists() and work_file.stat().st_size > 0:
            txt = work_file.read_text(encoding="utf-8")
            if txt.lstrip().startswith("{"):
                try:
                    answer = json.loads(txt)
                except ValueError:
                    answer = None
                if answer is not None and not overpass_failed(answer):
                    return answer
        time.sleep(3 * (attempt + 1))
    work_file.unlink(missing_ok=True)
    raise RuntimeError(f"Overpass query failed after retries: {work_file.name.removesuffix('.part')}")


def overpass_to_file(
    query: str, out_path: Path, refresh: bool = False, staged: list[tuple[Path, Path]] | None = None
) -> dict:
    """The cached Overpass answer in out_path; a miss (or `refresh`) downloads it, which AOWW_MAP_OFFLINE=1 forbids.

    A download lands in `<name>.part`. Without `staged` it is renamed at once; with it the (part, final) pair is
    appended and the caller renames all pairs together with `commit_staged`, so several answers change as a set.
    """
    if out_path.exists() and not refresh:
        return json.loads(out_path.read_text(encoding="utf-8"))
    require_online(f"re-download of {out_path.name} (--refresh)" if out_path.exists() else f"{out_path} is not in the cache")
    part = out_path.with_name(out_path.name + ".part")
    answer = overpass_query(query, part)
    if staged is None:
        os.replace(part, out_path)
    else:
        staged.append((part, out_path))
    return answer


def commit_staged(staged: list[tuple[Path, Path]]) -> None:
    for part, final in staged:
        os.replace(part, final)
    staged.clear()


def assemble_rings(ways: list[list[tuple[float, float]]]) -> tuple[list[list[tuple[float, float]]], int]:
    """Assemble closed rings from way coordinate lists via exact endpoint matching."""
    rings: list[list[tuple[float, float]]] = []
    open_segs: list[list[tuple[float, float]]] = []
    for w in ways:
        if len(w) < 2:
            continue
        if w[0] == w[-1]:
            if len(w) >= 4:
                rings.append(w)
        else:
            open_segs.append(list(w))

    ep: dict[tuple[float, float], list[tuple[int, int]]] = defaultdict(list)
    for i, s in enumerate(open_segs):
        ep[s[0]].append((i, 0))
        ep[s[-1]].append((i, 1))

    used = [False] * len(open_segs)
    unclosed = 0
    for i in range(len(open_segs)):
        if used[i]:
            continue
        used[i] = True
        ring = list(open_segs[i])
        while ring[0] != ring[-1]:
            tail = ring[-1]
            nxt = None
            for cand_i, end_flag in ep[tail]:
                if not used[cand_i]:
                    nxt = (cand_i, end_flag)
                    break
            if nxt is None:
                break
            ci, ef = nxt
            used[ci] = True
            seg = open_segs[ci]
            if ef == 0:
                ring.extend(seg[1:])
            else:
                ring.extend(reversed(seg[:-1]))
        if ring[0] == ring[-1] and len(ring) >= 4:
            rings.append(ring)
        else:
            unclosed += 1
    return rings, unclosed


def ring_bbox(ring: list[tuple[float, float]]) -> tuple[float, float, float, float]:
    lons = [p[0] for p in ring]
    lats = [p[1] for p in ring]
    return min(lons), min(lats), max(lons), max(lats)


def ring_area_deg2(ring: list[tuple[float, float]]) -> float:
    """Shoelace area in deg^2 (used for specificity tie-breaking)."""
    s = 0.0
    for i in range(len(ring) - 1):
        x1, y1 = ring[i]
        x2, y2 = ring[i + 1]
        s += x1 * y2 - x2 * y1
    return abs(s) * 0.5


def point_in_ring(lon: float, lat: float, ring: list[tuple[float, float]]) -> bool:
    """Ray-casting point-in-ring test."""
    inside = False
    n = len(ring)
    for i in range(n - 1):
        x1, y1 = ring[i]
        x2, y2 = ring[i + 1]
        if (y1 > lat) != (y2 > lat):
            x_int = (x2 - x1) * (lat - y1) / (y2 - y1) + x1
            if lon < x_int:
                inside = not inside
    return inside


def inv_projection(proj: dict, cx: float, cy: float, americas: bool) -> tuple[float, float]:
    """Invert global-stage2.json projection (cx, cy) -> (lon, lat)."""
    x0, x1 = proj["x_coeffs"]
    lon = (cx - x0) / x1
    if lon > 180.0:
        lon -= 360.0
    elif lon < -180.0:
        lon += 360.0

    if americas:
        c0, c1, c2 = proj["americas_y_coeffs"]
        disc = max(0.0, c1 * c1 - 4.0 * c2 * (c0 - cy))
        lat = (-c1 - math.sqrt(disc)) / (2.0 * c2) if abs(c2) > 1e-12 else (cy - c0) / c1
    else:
        b0, b1 = proj["row_y_coeffs"]
        sy = (cy - b0) / b1
        z = 2048.0 - sy
        z_rows = proj["z_rows"]
        z_lats = proj["z_lats"]
        lat = z_lats[-1]
        for i in range(len(z_rows) - 1):
            if z <= z_rows[i + 1] or i == len(z_rows) - 2:
                t = (z - z_rows[i]) / (z_rows[i + 1] - z_rows[i])
                lat = z_lats[i] + t * (z_lats[i + 1] - z_lats[i])
                break
    return lon, lat


def load_data_global_owners(land_new_to_idx: dict[int, int]) -> dict[int, str]:
    """Read data-global/history/states/*.txt (read-only) -> {stage2_idx: owner_tag}."""
    owners: dict[int, str] = {}
    for p in STATES_DIR.glob("*.txt"):
        txt = p.read_text(encoding="utf-8", errors="replace")
        m_own = re.search(r"\bowner\s*=\s*([A-Z0-9]{3})\b", txt)
        if not m_own:
            continue
        owner = m_own.group(1)
        m_provs = re.search(r"\bprovinces\s*=\s*\{([^}]*)\}", txt, re.S)
        if not m_provs:
            continue
        for tok in m_provs.group(1).split():
            if tok.isdigit():
                pid = int(tok)
                if pid in land_new_to_idx:
                    owners[land_new_to_idx[pid]] = owner
    return owners


def map_ohm_to_tag(tags: dict) -> str | None:
    """Our 1936 tag for an OHM relation, from its normalised names (the registry in sovereignty_1936.py)."""
    for key in ("name:en", "name", "official_name:en", "short_name:en"):
        val = tags.get(key)
        if val and norm(val) in OHM_NAMES:
            return OHM_NAMES[norm(val)]
    return None


def main() -> None:
    parser = argparse.ArgumentParser(description="Fetch OHM 1936-01-01 CC0 / CC BY 4.0 borders and assign provinces.")
    parser.add_argument("--refresh", action="store_true", help="Re-download Overpass queries instead of using cache.")
    parser.add_argument("--download-only", action="store_true", help="Stop once the four Overpass answers are cached.")
    parser.add_argument("--admin2-geojson", action="store_true", help="Also write ohm-1936-admin2.geojson (82 MB, read by nothing).")
    args = parser.parse_args()

    staged: list[tuple[Path, Path]] = []

    # 1. Fetch all admin_level=2 relation tags & filter to 1936-01-01
    q_all = '[out:json][timeout:120];rel["boundary"="administrative"]["admin_level"="2"];out tags;'
    all_rels = overpass_to_file(q_all, OHM_DIR / "all_admin2_tags.json", refresh=args.refresh, staged=staged)["elements"]

    active_1936 = []
    for r in all_rels:
        t = r.get("tags", {})
        sd = parse_ohm_date(t.get("start_date"), is_end=False)
        if sd is None:
            continue
        ed = parse_ohm_date(t.get("end_date"), is_end=True)
        if sd <= TARGET_DATE and (ed is None or ed >= TARGET_DATE):
            active_1936.append(r)

    active_ids = [r["id"] for r in active_1936]
    id_list = ",".join(str(i) for i in active_ids)

    # 2. Fetch relation member lists & member way licenses, then strictly filter CC0
    rels_body = overpass_to_file(
        f"[out:json][timeout:120];rel(id:{id_list});out body;",
        OHM_DIR / "active_1936_body.json",
        refresh=args.refresh,
        staged=staged,
    )["elements"]
    ways_lic = overpass_to_file(
        f'[out:json][timeout:120];rel(id:{id_list});way(r)["license"];out tags;',
        OHM_DIR / "active_1936_way_licenses.json",
        refresh=args.refresh,
        staged=staged,
    )["elements"]

    non_cc0_ways = {
        w["id"]: w.get("tags", {}).get("license", "")
        for w in ways_lic
        if not is_open(w.get("tags", {}).get("license", ""))
    }
    way_class = {w["id"]: license_class(w.get("tags", {}).get("license", "")) for w in ways_lic}

    cc0_rels_meta = []
    attributions: list[tuple[int, str, str]] = []
    skipped_non_cc0 = []
    for r in rels_body:
        t = r.get("tags", {})
        nm = t.get("name:en") or t.get("name") or str(r["id"])
        r_lic = t.get("license", "")
        if not is_open(r_lic):
            skipped_non_cc0.append((r["id"], nm, f"rel license={r_lic}"))
            continue
        bad_way_lics = sorted({
            non_cc0_ways[m["ref"]]
            for m in r.get("members", [])
            if m.get("type") == "way" and m["ref"] in non_cc0_ways
        })
        if bad_way_lics:
            skipped_non_cc0.append((r["id"], nm, f"member way license={', '.join(bad_way_lics)}"))
            continue
        by_ways = any(way_class.get(m["ref"]) == "cc-by" for m in r.get("members", []) if m.get("type") == "way")
        if license_class(r_lic) == "cc-by" or by_ways:
            attributions.append((r["id"], nm, "member ways: CC BY 4.0" if by_ways else r_lic))
        cc0_rels_meta.append(r)

    cc0_ids = [r["id"] for r in cc0_rels_meta]
    cc0_id_list = ",".join(str(i) for i in cc0_ids)

    # 3. Fetch full geometry for CC0-clean relations and assemble closed polygons
    geom_elems = overpass_to_file(
        f"[out:json][timeout:180];rel(id:{cc0_id_list});out geom;",
        OHM_DIR / "open_1936_geom.json",
        refresh=args.refresh,
        staged=staged,
    )["elements"]
    commit_staged(staged)
    if args.download_only:
        print(f"cached {len(all_rels)} admin_level=2 relations, {len(cc0_ids)} open-licence geometries in {OHM_DIR}")
        return
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    features = []
    poly_records = []  # (rel_id, name_en, name, iso, tag, area_deg2, bbox, [(outer_ring, bbox, [inner_rings])])
    skipped_unclosed = []

    unmapped_polities: list[tuple[int, str]] = []
    for r in geom_elems:
        if r["id"] in IGNORED_OHM_IDS:
            continue
        t = r.get("tags", {})
        nm_en = t.get("name:en") or ""
        nm = t.get("name") or nm_en or str(r["id"])
        display_name = nm_en or nm
        outer_ways = []
        inner_ways = []
        for m in r.get("members", []):
            if m.get("type") != "way" or "geometry" not in m:
                continue
            pts = [(pt["lon"], pt["lat"]) for pt in m["geometry"]]
            if m.get("role") == "inner":
                inner_ways.append(pts)
            else:
                outer_ways.append(pts)

        orings, o_un = assemble_rings(outer_ways)
        irings, i_un = assemble_rings(inner_ways)
        if not orings:
            skipped_unclosed.append((r["id"], display_name, f"0 closed outer rings ({o_un} unclosed)"))
            continue

        outer_items: list[tuple[list[tuple[float, float]], tuple[float, float, float, float], list[list[tuple[float, float]]]]] = [
            (oring, ring_bbox(oring), []) for oring in orings
        ]
        for iring in irings:
            ix, iy = iring[0]
            for oring, obb, holes in outer_items:
                if obb[0] <= ix <= obb[2] and obb[1] <= iy <= obb[3] and point_in_ring(ix, iy, oring):
                    holes.append(iring)
                    break

        total_area = sum(ring_area_deg2(o) for o, _, _ in outer_items) - sum(ring_area_deg2(i) for i in irings)
        rel_bb = (
            min(b[0] for _, b, _ in outer_items),
            min(b[1] for _, b, _ in outer_items),
            max(b[2] for _, b, _ in outer_items),
            max(b[3] for _, b, _ in outer_items),
        )
        iso = t.get("ISO3166-1") or t.get("ISO3166-1:alpha3") or None
        tag = map_ohm_to_tag(t)
        if tag is None:
            unmapped_polities.append((r["id"], display_name))

        poly_coords = [
            [[[lon, lat] for lon, lat in o]] + [[[lon, lat] for lon, lat in h] for h in holes]
            for o, _, holes in outer_items
        ]
        geom_obj = (
            {"type": "Polygon", "coordinates": poly_coords[0]}
            if len(poly_coords) == 1
            else {"type": "MultiPolygon", "coordinates": poly_coords}
        )
        features.append({
            "type": "Feature",
            "properties": {
                "ohm_rel_id": r["id"],
                "name": nm,
                "name_en": nm_en or nm,
                "start_date": t.get("start_date"),
                "end_date": t.get("end_date"),
                "license": t.get("license", "CC0-1.0 (default)"),
                "iso": iso,
                "wikidata": t.get("wikidata"),
                "tag": tag,
                "unclosed_outer_ways": o_un,
                "unclosed_inner_ways": i_un,
            },
            "geometry": geom_obj,
        })
        poly_records.append({
            "rel_id": r["id"],
            "name": display_name,
            "ohm_name": nm,
            "iso": iso,
            "tag": tag,
            "area": max(total_area, 1e-9),
            "bbox": rel_bb,
            "outers": outer_items,
        })

    if unmapped_polities:
        sys.exit("OHM polities without a 1936 tag (add them to sovereignty_1936.OHM_NAMES): "
                 + "; ".join(f"{n} [{i}]" for i, n in unmapped_polities))
    if args.admin2_geojson:
        (OHM_DIR / "ohm-1936-admin2.geojson").write_text(
            json.dumps({"type": "FeatureCollection", "features": features}, ensure_ascii=False),
            encoding="utf-8",
        )

    # 4. Attribution for the CC BY 4.0 relations (the input folder stays untouched: its pins are in inputs.lock.tsv)
    credit_lines = [
        "Borders of 1936-01-01 come from OpenHistoricalMap (https://www.openhistoricalmap.org), CC0 by default.",
        "The following relations include material under CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/); "
        "credit: OpenHistoricalMap contributors.",
        "",
    ] + [f"  {nm} (relation {rid}): {lic}" for rid, nm, lic in sorted(attributions, key=lambda x: x[1])]
    (OUT_DIR / "ohm-1936-credits.txt").write_text(chr(10).join(credit_lines) + chr(10), encoding="utf-8")

    # 5. Point-in-polygon assignment for all 10,169 land province centroids
    s2 = json.loads((OUT_DIR / "global-stage2.json").read_text(encoding="utf-8"))
    proj = s2["projection"]
    own_mode = proj.get("americas_rule") == "none"
    land_provs = [p for p in s2["provinces"] if p["kind"] == "land"]
    if own_mode:
        # Independent pipeline: no stage-3 remap and no original owners to compare with.
        new_ids = {p["idx"]: p["idx"] for p in land_provs}
        dg_owners: dict[int, str] = {}
    else:
        remap = json.loads((OUT_DIR / "global-stage3-remap.json").read_text(encoding="utf-8"))
        new_ids = {int(k): v for k, v in remap["new_ids"].items()}
        land_new_to_idx = {new_ids[p["idx"]]: p["idx"] for p in land_provs}
        dg_owners = load_data_global_owners(land_new_to_idx)

    # Sort polygons by ascending area so smallest (most specific) comes first
    poly_records.sort(key=lambda rec: (rec["area"], rec["rel_id"]))

    prov_results = []
    matched_count = 0
    overlap_count = 0
    unmatched_by_a3: Counter[str] = Counter()
    overlap_pairs: Counter[tuple[str, ...]] = Counter()
    dg_match_pairs: Counter[tuple[str, str | None]] = Counter()
    dg_agree = 0
    dg_disagree = 0
    dg_unmapped_ohm = 0

    for p in land_provs:
        idx = p["idx"]
        am = p["continent"] in (2, 3) and not own_mode
        lon, lat = inv_projection(proj, p["cx"], p["cy"], americas=am)

        hits = []
        for rec in poly_records:
            bb = rec["bbox"]
            if not (bb[0] <= lon <= bb[2] and bb[1] <= lat <= bb[3]):
                continue
            in_poly = False
            for oring, obb, holes in rec["outers"]:
                if not (obb[0] <= lon <= obb[2] and obb[1] <= lat <= obb[3]):
                    continue
                if point_in_ring(lon, lat, oring):
                    if not any(point_in_ring(lon, lat, h) for h in holes):
                        in_poly = True
                        break
            if in_poly:
                hits.append(rec)

        dg_tag = dg_owners.get(idx)
        if not hits:
            unmatched_by_a3[p["a3"]] += 1
            prov_results.append({
                "idx": idx,
                "data_global_id": new_ids[idx],
                "a3": p["a3"],
                "unit": p["unit"],
                "lon": round(lon, 5),
                "lat": round(lat, 5),
                "status": "unmatched",
                "ohm_rel_id": None,
                "ohm_name": None,
                "ohm_iso": None,
                "ohm_tag": None,
                "data_global_owner": dg_tag,
                "overlap_count": 0,
            })
        else:
            matched_count += 1
            primary = hits[0]  # smallest-area polygon
            if len(hits) > 1:
                overlap_count += 1
                pair = tuple(sorted(h["name"] for h in hits[:2]))
                overlap_pairs[pair] += 1
            ohm_tag = primary["tag"]
            if ohm_tag is None:
                dg_unmapped_ohm += 1
            elif dg_tag == ohm_tag:
                dg_agree += 1
            else:
                dg_disagree += 1
                dg_match_pairs[(ohm_tag, dg_tag)] += 1

            prov_results.append({
                "idx": idx,
                "data_global_id": new_ids[idx],
                "a3": p["a3"],
                "unit": p["unit"],
                "lon": round(lon, 5),
                "lat": round(lat, 5),
                "status": "overlap" if len(hits) > 1 else "matched",
                "ohm_rel_id": primary["rel_id"],
                "ohm_name": primary["name"],
                "ohm_iso": primary["iso"],
                "ohm_tag": ohm_tag,
                "data_global_owner": dg_tag,
                "overlap_count": len(hits),
                "candidates": [h["rel_id"] for h in hits] if len(hits) > 1 else None,
            })

    owners_out = {
        "target_date": "1936-01-01",
        "total_land_provinces": len(land_provs),
        "matched_provinces": matched_count,
        "overlap_provinces": overlap_count,
        "unmatched_provinces": len(land_provs) - matched_count,
        "provinces": prov_results,
    }
    (OUT_DIR / "ohm-1936-owners.json").write_text(
        json.dumps(owners_out, ensure_ascii=False),
        encoding="utf-8",
    )

    # 6. Write report
    pct = 100.0 * matched_count / len(land_provs)
    lines = [
        "OpenHistoricalMap 1936-01-01 CC0 Border Verification Report",
        "=" * 60,
        f"Total admin_level=2 relations in OHM: {len(all_rels)}",
        f"Active on 1936-01-01: {len(active_1936)}",
        f"Skipped non-CC0 relations: {len(skipped_non_cc0)}",
        f"CC0-clean relations fetched: {len(cc0_rels_meta)}",
        f"Assembled polygon relations: {len(poly_records)} (skipped non-polygon: {len(skipped_unclosed)})",
        "",
        "Skipped non-CC0 relations:",
    ]
    for rid, nm, reason in sorted(skipped_non_cc0, key=lambda x: x[1]):
        lines.append(f"  - {rid} {nm}: {reason}")
    lines += [
        "",
        "Province Assignment (10,169 land provinces):",
        f"  Matched: {matched_count} / {len(land_provs)} ({pct:.2f}%)",
        f"  Unmatched (uncovered gaps): {len(land_provs) - matched_count} ({100.0 - pct:.2f}%)",
        f"  Overlapping (>1 OHM polygon, resolved by smallest area): {overlap_count}",
        "",
        "Top 20 Unmatched Areas (by stage-2 a3):",
    ]
    for a3, cnt in unmatched_by_a3.most_common(20):
        lines.append(f"  - {a3}: {cnt}")
    lines += [
        "",
        "Top 15 Overlapping OHM Polygon Pairs:",
    ]
    for (a, b), cnt in overlap_pairs.most_common(15):
        lines.append(f"  - {a} <-> {b}: {cnt}")
    lines += [
        "",
        "Comparison vs data-global 1936 owners (on matched provinces with mapped OHM tag):",
        f"  Matched & mapped to 3-letter tag: {dg_agree + dg_disagree} (unmapped OHM tag: {dg_unmapped_ohm})",
        f"  Exact tag agreement: {dg_agree} ({100.0 * dg_agree / max(1, dg_agree + dg_disagree):.2f}%)",
        f"  Tag disagreement: {dg_disagree}",
        "  Top 15 (OHM_tag -> data-global_tag) differences:",
    ]
    for (ot, dt), cnt in dg_match_pairs.most_common(15):
        lines.append(f"  - {ot} -> {dt}: {cnt}")

    report_text = "\n".join(lines) + "\n"
    (OUT_DIR / "ohm-1936-report.txt").write_text(report_text, encoding="utf-8")
    print(report_text.encode("ascii", "replace").decode("ascii"))


if __name__ == "__main__":
    main()
