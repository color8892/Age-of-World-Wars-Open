"""Our own 1936 city table: Natural Earth populated places (public domain) plus Wikidata (CC0).

Usage:
    python -I -B scripts/map_gen/fetch_cities_1936.py [--out-dir DIR]
    python -I -B scripts/map_gen/fetch_cities_1936.py --refresh [--snapshot-only]    (live Wikidata, see below)

Reads (no network):
    - target/map-data/natural-earth/ne_10m_populated_places.geojson and ne_10m_admin_0_countries.geojson
    - scripts/map_gen/data/wikidata_cities_1936.tsv, the committed snapshot of the Wikidata statements used (population
      P1082 with its date P585, inception P571; CC0, numbers and years only). Its sha256 is pinned in inputs.lock.tsv.

Writes (default --out-dir target/map-data/cities-1936):
    - cities_1936.csv
    - report.txt

--refresh asks the public Wikidata SPARQL service again (the only network path; AOWW_MAP_OFFLINE=1 forbids it) and
rewrites the snapshot; use `python -I -B scripts/map_gen/fetch_inputs.py refresh-wikidata`, which also rewrites the lock row.
The snapshot lists qids in numeric order; within a qid the population rows keep the order of the query answer, because
the calibration below takes the first value of each decade (a re-sorted file gives a different table).

One row per city that existed in 1936: name, lon, lat, owner polity code of today (only a hint), the estimated
population in 1936, how it was estimated, and whether it is a capital today. The estimate is our own rule:

  dated   a Wikidata population dated 1925..1947, the closest year, grown or shrunk by 1.2 % a year to 1936
  bracket Wikidata values dated before and after 1936 (1890..1960), log-linear between them
  anchored the earliest Wikidata value of 1950..1989 times the median 1936/that-decade ratio of the cities
          with both, taken from the city's UN subregion, else its continent, else the world (at least 8 samples)
  census  the Natural Earth 1950 figure (UN data) times the median 1936/1950 ratio of the dated cities of the region
  ratio   the present-day city-proper figure (Natural Earth POP_MIN) times the median 1936/present ratio of
          the dated cities of the same region

A city whose Wikidata inception is later than 1936 is left out.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import statistics
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path
from typing import Any, cast

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch_inputs import require_online

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
NE_FILE = ROOT / "target/map-data/natural-earth/ne_10m_populated_places.geojson"
SNAPSHOT = HERE / "data/wikidata_cities_1936.tsv"
SNAPSHOT_COLUMNS = ("qid", "kind", "year", "value")
ROW_FIELDS = {"none": 2, "inception": 3, "population": 4}  # rows have no empty trailing field (git diff --check)
SNAPSHOT_COMMENTS = (
    "# Wikidata statements about the cities of the Natural Earth populated places (10 m; POP_MAX or POP1950 of 20,000 or more).",
    "# CC0 (https://www.wikidata.org/wiki/Wikidata:Licensing): only numbers and years are kept, no label or description.",
    "# Written by `python -I -B scripts/map_gen/fetch_inputs.py refresh-wikidata` (fetch_cities_1936.py --refresh);",
    "# the pinned sha256 and the retrieval date are in inputs.lock.tsv. Rows are sorted by qid number.",
    "# kind inception: year of P571 (distinct years; no value field). kind population: year of the P585 qualifier and the",
    "# P1082 value; a statement without a usable date is not kept. The order within a qid is the order of the query answer",
    "# and the 1936 estimate depends on it (first value of a decade): never re-sort. kind none: asked, no usable statement",
    "# (qid and kind only).",
)
OUT = ROOT / "target/map-data/cities-1936"
CURL_BIN = "C:/Windows/System32/curl.exe"
ENDPOINT = "https://query.wikidata.org/sparql"
USER_AGENT = "open-map-pipeline/1.0 (offline game map generator)"
CHUNK = 300
MIN_POP_FETCH = 20000
YEAR = 1936
DATED_WINDOW = (1925, 1947)
BRACKET_WINDOW = (1890, 1960)
GROWTH_PER_YEAR = 0.012
CENSUS_FACTOR = 0.8
MIN_GROUP_SAMPLES = 8
OVERRIDES = HERE / "data/city_overrides_1936.csv"  # our own approximate figures for places the generic rule gets far wrong
MIN_POP_KEEP = 1000
RATIO_CAP = 300000  # a figure from the present day alone never makes a metropolis of 1936
ANCHOR_YEARS = (1950, 1989)
COUNTRIES_FILE = ROOT / "target/map-data/natural-earth/ne_10m_admin_0_countries.geojson"


def qid_number(qid: str) -> int:
    return int(qid[1:])


def load_places() -> list[dict]:
    data = json.loads(NE_FILE.read_text(encoding="utf-8"))
    places = []
    for f in data["features"]:
        p = f["properties"]
        lon, lat = f["geometry"]["coordinates"][:2]
        places.append({
            "name": p.get("NAME_EN") or p.get("NAME"), "ascii": p.get("NAMEASCII"), "zh": p.get("NAME_ZH") or "",
            "lon": lon, "lat": lat, "a3": p.get("ADM0_A3"), "capital": int(p.get("ADM0CAP") or 0),
            "pop_max": int(p.get("POP_MAX") or 0), "pop_min": int(p.get("POP_MIN") or 0), "pop1950": int(p.get("POP1950") or 0) * 1000,  # NE gives thousands
            "qid": p.get("WIKIDATAID") or "",
        })
    return places


def query_text(qids: list[str]) -> str:
    values = " ".join(f"wd:{q}" for q in qids)
    return (
        "SELECT ?c ?pop ?t ?inc WHERE { VALUES ?c { " + values + " } "
        "OPTIONAL { ?c p:P1082 ?s . ?s ps:P1082 ?pop . OPTIONAL { ?s pq:P585 ?t } } "
        "OPTIONAL { ?c wdt:P571 ?inc } }"
    )


def fetch_chunk(scratch: Path, index: int, qids: list[str]) -> dict:
    """One SPARQL answer from the live service (curl.exe), kept only in the scratch folder."""
    target = scratch / f"chunk-{index:03d}.json"
    query_file = scratch / f"query-{index:03d}.rq"
    query_file.write_text(query_text(qids), encoding="utf-8")
    for attempt in range(5):
        target.unlink(missing_ok=True)
        done = subprocess.run(
            [CURL_BIN, "-s", "-m", "170", "-A", USER_AGENT, "-H", "Accept: application/sparql-results+json",
             "--data-urlencode", f"query@{query_file}", ENDPOINT, "-o", str(target)],
            capture_output=True, text=True, check=False)
        try:
            answer = json.loads(target.read_text(encoding="utf-8"))
            if "results" in answer:
                return answer
        except (OSError, ValueError):
            pass
        print(f"chunk {index}: attempt {attempt + 1} failed ({done.returncode}); waiting", file=sys.stderr)
        time.sleep(10 * (attempt + 1))
    sys.exit(f"Wikidata chunk {index} failed five times; the snapshot was not changed, rerun --refresh")


def query_wikidata(qids: list[str]) -> list[dict]:
    require_online("Wikidata SPARQL queries (--refresh)")
    with tempfile.TemporaryDirectory(prefix="aoww-wikidata-") as scratch:
        return [fetch_chunk(Path(scratch), index, qids[start:start + CHUNK])
                for index, start in enumerate(range(0, len(qids), CHUNK))]


def year_of(stamp: str) -> int | None:
    try:
        return int(stamp[:4]) if not stamp.startswith("-") else None
    except ValueError:
        return None


def wanted_qids(places: list[dict]) -> list[str]:
    return sorted({p["qid"] for p in places if p["qid"] and max(p["pop_max"], p["pop1950"]) >= MIN_POP_FETCH}, key=qid_number)


def facts_of(answers: list[dict]) -> tuple[dict[str, list[tuple[int, float]]], dict[str, set[int]]]:
    """Per qid: dated populations (answer order, repeats dropped) and inception years. Every asked qid is a key."""
    dated: dict[str, list[tuple[int, float]]] = {}
    inception: dict[str, set[int]] = {}
    for answer in answers:
        for row in answer["results"]["bindings"]:
            qid = row["c"]["value"].rsplit("/", 1)[-1]
            values = dated.setdefault(qid, [])
            years = inception.setdefault(qid, set())
            if "inc" in row and (y := year_of(row["inc"]["value"])) is not None:
                years.add(y)
            if "pop" in row and "t" in row and (y := year_of(row["t"]["value"])) is not None:
                value = float(row["pop"]["value"])
                if value > 0 and (y, value) not in values:
                    values.append((y, value))
    return dated, inception


def format_value(value: float) -> str:
    return str(int(value)) if value == int(value) and abs(value) < 1e15 else repr(value)


def snapshot_text(dated: dict[str, list[tuple[int, float]]], inception: dict[str, set[int]]) -> str:
    rows: list[str] = []
    for qid in sorted(dated, key=qid_number):
        if not dated[qid] and not inception[qid]:
            rows.append("\t".join((qid, "none")))
        rows += ["\t".join((qid, "inception", str(y))) for y in sorted(inception[qid])]
        rows += ["\t".join((qid, "population", str(y), format_value(v))) for y, v in dated[qid]]
    return "\n".join([*SNAPSHOT_COMMENTS, "\t".join(SNAPSHOT_COLUMNS), *rows]) + "\n"


def write_snapshot(path: Path, answers: list[dict]) -> None:
    dated, inception = facts_of(answers)
    part = path.with_name(path.name + ".part")
    part.write_bytes(snapshot_text(dated, inception).encode("utf-8"))  # LF, bytes: the pinned sha256 must not depend on the OS
    part.replace(path)


def read_snapshot(path: Path) -> tuple[dict[str, list[tuple[int, float]]], dict[str, int], set[str]]:
    """(dated populations in file order, earliest inception year, every qid the snapshot asked about)."""
    dated: dict[str, list[tuple[int, float]]] = defaultdict(list)
    inception: dict[str, int] = {}
    asked: set[str] = set()
    for number, line in enumerate(path.read_bytes().decode("utf-8").replace("\r\n", "\n").split("\n"), 1):
        if not line or line.startswith("#"):
            continue
        fields = line.split("\t")
        if tuple(fields) == SNAPSHOT_COLUMNS:
            continue
        if len(fields) < 2 or ROW_FIELDS.get(fields[1]) != len(fields):
            sys.exit(f"{path}:{number}: not a snapshot row: {line!r}")
        qid, kind = fields[0], fields[1]
        asked.add(qid)
        if kind == "inception":
            inception[qid] = min(int(fields[2]), inception.get(qid, int(fields[2])))
        elif kind == "population":
            dated[qid].append((int(fields[2]), float(fields[3])))
    return dated, inception, asked


def collect(places: list[dict]) -> tuple[dict[str, list[tuple[int, float]]], dict[str, int]]:
    """The Wikidata facts of the committed snapshot; no network."""
    if not SNAPSHOT.exists():
        sys.exit(f"{SNAPSHOT} is missing: restore it from git, or write it with `--refresh` (live Wikidata)")
    dated, inception, asked = read_snapshot(SNAPSHOT)
    missing = [q for q in wanted_qids(places) if q not in asked]
    if missing:
        print(f"warning: {len(missing)} Natural Earth cities (e.g. {', '.join(missing[:5])}) are not in "
              f"{SNAPSHOT.name}; they get no Wikidata figure. Run `fetch_inputs.py refresh-wikidata` after a Natural Earth update.",
              file=sys.stderr)
    return dated, inception


def estimate(values: list[tuple[int, float]]) -> tuple[float, str] | None:
    near = [(abs(y - YEAR), y, v) for y, v in values if DATED_WINDOW[0] <= y <= DATED_WINDOW[1]]
    if near:
        _, y, v = min(near)
        return v * (1.0 + GROWTH_PER_YEAR) ** (YEAR - y), "dated"
    before = [(y, v) for y, v in values if BRACKET_WINDOW[0] <= y < DATED_WINDOW[0]]
    after = [(y, v) for y, v in values if DATED_WINDOW[1] < y <= BRACKET_WINDOW[1]]
    if before and after:
        (y0, v0), (y1, v1) = max(before), min(after)
        k = (YEAR - y0) / (y1 - y0)
        return math.exp(math.log(v0) * (1 - k) + math.log(v1) * k), "bracket"
    return None


def anchor_of(values: list[tuple[int, float]]) -> tuple[int, float] | None:
    """The earliest dated value in the decades 1950..1989 as (decade, value)."""
    later = sorted((y, v) for y, v in values if ANCHOR_YEARS[0] <= y <= ANCHOR_YEARS[1])
    if not later:
        return None
    y, v = later[0]
    return y // 10 * 10, v


def country_groups() -> dict[str, tuple[str, str]]:
    data = json.loads(COUNTRIES_FILE.read_text(encoding="utf-8"))
    return {f["properties"]["ADM0_A3"]: (f["properties"]["SUBREGION"] or "", f["properties"]["CONTINENT"] or "")
            for f in data["features"]}


def pick_ratio(table: dict[tuple, list[float]], key: tuple, group: tuple[str, str]) -> float | None:
    """Median of the samples of the city's subregion, else its continent, else the world."""
    for level, name in ((1, group[0]), (2, group[1]), (3, "")):
        samples = table.get((key, level, name), [])
        if len(samples) >= MIN_GROUP_SAMPLES:
            return statistics.median(samples)
    return None


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--refresh", action="store_true", help="ask Wikidata again and rewrite the committed snapshot")
    parser.add_argument("--snapshot-only", action="store_true", help="with --refresh: stop after rewriting the snapshot")
    parser.add_argument("--out-dir", type=Path, default=OUT, help="where cities_1936.csv and report.txt go")
    args = parser.parse_args()
    if args.snapshot_only and not args.refresh:
        parser.error("--snapshot-only needs --refresh")
    cast(Any, sys.stdout).reconfigure(encoding="utf-8")
    places = load_places()
    if args.refresh:
        write_snapshot(SNAPSHOT, query_wikidata(wanted_qids(places)))
        print(f"wrote {SNAPSHOT}")
        if args.snapshot_only:
            return
    dated, inception = collect(places)
    groups = country_groups()

    # Calibration: cities with a figure close to 1936 give the 1936 / later-figure ratios of their region.
    ratios: dict[tuple, list[float]] = defaultdict(list)
    for p in places:
        p["group"] = groups.get(p["a3"], ("", ""))
        p["values"] = dated.get(p["qid"], []) if p["qid"] else []
        p["after_1936"] = inception.get(p["qid"], 0) > YEAR
        found = estimate(p["values"])
        p["pop"], p["how"] = found if found else (0.0, "")
        if p["how"] != "dated":
            continue
        samples = [(("anchor", y // 10 * 10), v) for y, v in p["values"] if ANCHOR_YEARS[0] <= y <= ANCHOR_YEARS[1]]
        base = p["pop_min"] or p["pop_max"]
        if base > 0:
            samples.append((("base", 0), float(base)))
        if p["pop1950"] > 0:
            samples.append((("census", 0), float(p["pop1950"])))
        seen_keys = set()
        for key, v in samples:
            if key in seen_keys:
                continue
            seen_keys.add(key)
            for level, name in ((1, p["group"][0]), (2, p["group"][1]), (3, "")):
                ratios[(key, level, name)].append(p["pop"] / v)

    with OVERRIDES.open(encoding="utf-8", newline="") as f:
        overrides = {(r["name"], r["adm0_a3"]): int(r["pop_1936"]) for r in csv.DictReader(line for line in f if not line.startswith("#"))}
    rows: list[dict] = []
    skipped = []
    for p in places:
        if not p["how"]:
            anchor = anchor_of(p["values"])
            ratio = pick_ratio(ratios, ("anchor", anchor[0]), p["group"]) if anchor else None
            base = p["pop_min"] or p["pop_max"]
            if anchor and ratio:
                p["pop"], p["how"] = anchor[1] * ratio, "anchored"
            elif p["pop1950"] > 0:
                p["pop"], p["how"] = p["pop1950"] * (pick_ratio(ratios, ("census", 0), p["group"]) or CENSUS_FACTOR), "census"
            elif base > 0:
                p["pop"], p["how"] = min(base * (pick_ratio(ratios, ("base", 0), p["group"]) or 0.3), RATIO_CAP), "ratio"
        if (p["name"], p["a3"]) in overrides:
            p["pop"], p["how"] = float(overrides[(p["name"], p["a3"])]), "override"
        if p["after_1936"]:
            skipped.append(p["name"])
        elif p["pop"] >= MIN_POP_KEEP:
            rows.append(p)
    rows.sort(key=lambda p: (-p["pop"], p["name"] or ""))
    out_dir: Path = args.out_dir
    out_dir.mkdir(parents=True, exist_ok=True)
    with (out_dir / "cities_1936.csv").open("w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["name", "name_zh", "lon", "lat", "adm0_a3", "pop_1936", "how", "capital_today"])
        for p in rows:
            w.writerow([p["name"], p["zh"], f"{p['lon']:.4f}", f"{p['lat']:.4f}", p["a3"], round(p["pop"]), p["how"], p["capital"]])
    kinds: dict[str, int] = defaultdict(int)
    for p in rows:
        kinds[p["how"]] += 1
    report = [f"cities written: {len(rows)}; founded after {YEAR} and left out: {len(skipped)}",
              "how estimated: " + ", ".join(f"{k} {v}" for k, v in sorted(kinds.items())),
              "calibration samples: " + ", ".join(f"{k[0][0]}{k[0][1] or ''}/{k[2] or 'world'} {len(v)}" for k, v in sorted(ratios.items(), key=lambda kv: (kv[0][1], str(kv[0]))) if k[1] == 3),
              "largest: " + "; ".join(f"{p['name']} {p['pop'] / 1e6:.2f}M ({p['how']})" for p in rows[:30]),
              "left out (sample): " + ", ".join(skipped[:30])]
    (out_dir / "report.txt").write_text("\n".join(report) + "\n", encoding="utf-8")
    print("\n".join(report))


if __name__ == "__main__":
    main()
