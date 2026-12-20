"""Assemble a standalone content pack from the independent open-data map pipeline.

Reads only the pipeline's own outputs (never `game-data/`):
    $AOWW_MAP_OUT/global-stage2.json, global-stage2-prov.png   provinces (stage 2, `--own` projection)
    $AOWW_MAP_OUT/global-terrain.json                          terrain per land province
    $AOWW_MAP_OUT/global-rivers.bmp                            rivers
    $AOWW_MAP_OUT/own-states.json                              states
    $AOWW_MAP_OUT/ohm-1936-owners.json                         1936 owners (OpenHistoricalMap, CC0 and CC BY 4.0)
    $AOWW_MAP_OUT/ohm-1936-credits.txt                         attribution for the CC BY 4.0 borders
and the rules of the own minimal pack (`content/own`), which this pack extends; the 1936 tag registry lives
in sovereignty_1936.py.

Writes `target/map-own/pack` (or `--out`): the own pack with its map, states, countries and orders of
battle replaced by the generated ones. Railways are added afterwards by build_open_railways.py --data.

Engine rules used here (documented in docs/map-replacement.md):
- Owner of a province: its OpenHistoricalMap 1936 polity, folded to a tag by sovereignty_1936.OHM_NAMES.
  Where OHM has no polygon: the 1936 owner of its present-day country (sovereignty_1936.A3_OWNER); scattered
  islands take the owner of the nearest owned province. Any other country code stops the build.
- A state never has two owners: a state that spans several is split into one state per owner, the manpower
  shared by province count.
- Capital of a country: the state holding the owned province nearest the 1936 capital's coordinates in the
  registry; that state gets the starting factories and the country's army.
- Strategic regions, topology: regions_1936.py and topology_1936.py. Victory points, ports, air bases, forts,
  demilitarised zones, supply nodes and the wars at the start: military_1936.py (rules in its docstring).

The pack describes itself and can start a game (map replacement M2):
- `pack.txt` carries the static manifest keys (PACK_MANIFEST); it is part of the simulation digest, so it holds
  nothing that changes between builds (no date, commit or checksum).
- `CREDITS-open-data.txt` names every dataset the pipeline reads (credits_text).
- Names: state names are Natural Earth admin-1 names cleaned of generator artefacts (state_display_names);
  victory-point places are named after Natural Earth cities (victory_point_names); the keys the interface shows for
  terrain, buildings and parties and the scenario texts are in the `open_map_ui` files.
- `common/bookmarks/open_map_1936.txt` is the 1936 scenario of the country-selection screens (bookmark_text).
- `common/terrain/00_terrain.txt` comes from terrain_palette.terrain_definition_text().
- The bytes of the pack do not depend on the machine: text is written as LF bytes, and the files copied from
  `content/own` are normalised to LF whatever core.autocrlf did to the working copy.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import os
import re
import shutil
import stat
import sys
from array import array
from collections import Counter, defaultdict
from pathlib import Path
from types import ModuleType

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
from global_stage1 import shader_xy  # noqa: E402
from economy_1936 import DATA as INDUSTRY_TABLE  # noqa: E402
from economy_1936 import build as build_economy  # noqa: E402
from military_1936 import Geo  # noqa: E402
from military_1936 import build as build_military  # noqa: E402
from pack_army import order_of_battle  # noqa: E402
from regions_1936 import COMPASS_EN, COMPASS_ZH, attach_nearest, compass, land_regions, load_seas, numeral, province_graph, sea_regions  # noqa: E402
from sovereignty_1936 import A3_OWNER, NEAREST_OWNER_CODES, REGISTRY, norm  # noqa: E402
from enclaves_1936 import carve_enclaves, load_enclaves  # noqa: E402
from topology_1936 import carve_straits, load_straits, separate_islands, split_pieces  # noqa: E402

OUT = Path(os.environ.get("AOWW_MAP_OUT", ROOT / "target/map-own/out"))
OWN_PACK = ROOT / "content/own"

INFRASTRUCTURE = 2  # replaced from the railways by build_economy_1936.py
DIVISIONS_PER_COUNTRY = 2
MILITARY_BUILDINGS = """# Own definitions of the buildings the generated states use (docs/map-replacement.md, Batch 7).
buildings = {
	dockyard = {
		naval_production = 1
		only_coastal = yes
		base_cost = 6000
		icon_frame = 4
		value = 6
		infrastructure_construction_effect = yes
		level_cap = { shares_slots = yes state_max = 15 }
	}
	naval_base = {
		naval_base = yes
		only_coastal = yes
		base_cost = 3000
		icon_frame = 5
		value = 4
		level_cap = { province_max = 10 }
	}
	air_base = {
		air_base = yes
		base_cost = 1250
		icon_frame = 6
		value = 3
		level_cap = { state_max = 10 }
	}
	bunker = {
		base_cost = 500
		icon_frame = 7
		value = 1
		level_cap = { province_max = 10 }
	}
	coastal_bunker = {
		only_coastal = yes
		base_cost = 500
		icon_frame = 8
		value = 1
		level_cap = { province_max = 10 }
	}
	supply_node = {
		supply_node = yes
		base_cost = 2000
		icon_frame = 9
		value = 3
		level_cap = { province_max = 1 }
	}
}
"""

FAR_CAPITAL_PX = 150  # a capital further than this from its registry point is reported (geometry problem)

PACK_NAME = "open_map_1936"
LANGUAGES = ("english", "simp_chinese")
CREDITS_FILE = "CREDITS-open-data.txt"
# The manifest is in the simulation digest (crates/core/src/data_mount_own.rs): static text only. The engine's
# parser reads name, pack_format, start_date, languages and source and ignores every other key
# (crates/data/src/pack.rs parse_manifest), so the descriptive keys below are for people and tools.
PACK_MANIFEST = (
    f"name = {PACK_NAME}\n"
    "pack_format = 1\n"
    "start_date = 1936.1.1\n"
    f"languages = {{ {' '.join(LANGUAGES)} }}\n"
    "source = own\n"
    'description = "The world on 1 January 1936, generated from open geographic and historical data: provinces, '
    "states, strategic regions, countries, starting industry and armies. The rules and numbers are the project's "
    'own."\n'
    f'licence = "PUBLIC-DOMAIN AND CC0-1.0 AND CC-BY-4.0 for the adapted open data (see {CREDITS_FILE}); '
    'the project\'s own rules and numbers are covered by the project LICENSE"\n'
    f'credits_file = "{CREDITS_FILE}"\n'
    'generator = "scripts/map_gen/run_own_pipeline.py"\n'
)

# Text files get LF line ends when copied from the working copy of content/own.
TEXT_SUFFIXES = frozenset({".txt", ".csv", ".yml", ".lua", ".gui", ".gfx", ".json", ".md"})

# State names: Natural Earth spelling errors, and the place the generator numbers or doubles.
STATE_NAME_FIXES = {"Sjaælland": "Sjælland"}  # Natural Earth's admin-1 spelling of Zealand
NUMBER_SUFFIX = re.compile(r" \d+$")
CAPITAL_NAME_REACH_PX = 10.0  # a capital's Natural Earth city must lie this close to the registry point

# Scenario: the bookmark of the country-selection screens. The seven economies of the Bairoch rows of
# data/industry_1936.csv are the major powers; the next MINOR_COUNT by share fill the row of other countries.
MAJOR_TAGS = ("USA", "GER", "ENG", "SOV", "FRA", "JAP", "ITA")
DEFAULT_COUNTRY = "GER"  # also the engine's default --country (src/entry.rs), which must exist in any pack
MINOR_COUNT = 8  # the minor row of the selection screen holds eight (src/gpu/frontend.rs)
BOOKMARK_PICTURE = "GFX_bookmark_open_map_1936"  # no image shipped: art placeholders draw it, original art mode skips it

# Names of the keys the interface looks up, (English, Simplified Chinese). Chinese building names are the
# interface's own wording (src/gpu/construction_ui.rs building_label).
TERRAIN_TEXT = {
    "plains": ("Plains", "平原"), "forest": ("Forest", "森林"), "hills": ("Hills", "丘陵"), "mountain": ("Mountains", "山地"),
    "desert": ("Desert", "沙漠"), "jungle": ("Jungle", "丛林"), "marsh": ("Marsh", "沼泽"), "urban": ("Urban", "城区"),
    "lakes": ("Lake", "湖泊"), "ocean": ("Ocean", "海洋"), "unknown": ("Unknown", "未知"),
}
BUILDING_TEXT = {
    "infrastructure": ("Infrastructure", "基础设施"), "arms_factory": ("Military factory", "军用工厂"),
    "industrial_complex": ("Civilian factory", "民用工厂"), "dockyard": ("Dockyard", "船坞"),
    "naval_base": ("Naval base", "海军基地"), "air_base": ("Air base", "空军基地"), "bunker": ("Land fort", "陆上要塞"),
    "coastal_bunker": ("Coastal fort", "海岸炮台"), "supply_node": ("Supply hub", "补给枢纽"),
}
PARTY_TEXT = {
    "democratic": ("Democracy", "民主"), "fascism": ("Fascism", "法西斯主义"), "communism": ("Communism", "共产主义"),
    "neutrality": ("Neutrality", "中立"),
}
# Keys of the country-selection screen (src/gpu/frontend.rs draw_countries) that no own string file defines.
SELECTION_TEXT = {
    "TRIGGER_HAS_ELECTIONS": ("Elections are held", "举行选举"), "POLITICS_NOELECTIONS": ("No elections", "不举行选举"),
}
BOOKMARK_TEXT = {
    "OPENMAP_BOOKMARK_1936_NAME": ("The interwar world, 1936", "战间期的世界·1936"),
    "OPENMAP_BOOKMARK_1936_DESC": (
        "The world on 1 January 1936, built from open geographic and historical data. Borders follow the "
        "OpenHistoricalMap polygons of that date; industry, armies and victory points are the project's own estimates.",
        "1936年1月1日的世界，由开放的地理与历史数据生成。边界取自该日期的 OpenHistoricalMap 多边形；"
        "工业、军队与胜利点均为本项目自行估算。"),
}
# The party a country has when its history sets none (crates/query/src/query/presentation/catalog.rs): the
# selection screen then shows the key `<TAG>_neutrality_party`.
DEFAULT_PARTY = "neutrality"
DEFAULT_PARTY_TEXT = ("Non-party government", "无党派政府")


def colour(pid: int) -> tuple[int, int, int]:
    """A unique colour per province id (id < 65536): r and g together encode the id."""
    return ((pid * 167) & 0xFF, (pid >> 8) * 4 + 2, (pid * 59) % 199 + 40)


def tag_colour(tag: str) -> tuple[int, int, int]:
    h = 2166136261
    for ch in tag.encode():
        h = ((h ^ ch) * 16777619) & 0xFFFFFFFF
    return (60 + (h & 0x9F), 60 + ((h >> 8) & 0x9F), 60 + ((h >> 16) & 0x9F))


def resolve_owners(owner_rows: list[dict], stage_provs: dict[int, dict]) -> tuple[dict[int, str], Counter]:
    """Stage-2 land idx -> owner tag, by the rules in the module docstring; also how many came from each source."""
    owners: dict[int, str] = {}
    sources: Counter = Counter()
    unknown: Counter = Counter()
    scattered = []
    for row in owner_rows:
        a3 = row["a3"] or ""
        if row["ohm_tag"]:
            owners[row["idx"]] = row["ohm_tag"]
            sources["OHM 1936 polygon"] += 1
        elif a3 in A3_OWNER:
            owners[row["idx"]] = A3_OWNER[a3]
            sources["country table"] += 1
        elif a3 in NEAREST_OWNER_CODES:
            scattered.append(row["idx"])
        else:
            unknown[a3] += 1
    if unknown:
        sys.exit(f"country codes with no 1936 owner (add them to sovereignty_1936.A3_OWNER): {dict(unknown)}")
    anchors = sorted((stage_provs[i]["cx"], stage_provs[i]["cy"], t) for i, t in owners.items())
    for idx in scattered:
        p = stage_provs[idx]
        best = min(anchors, key=lambda a: ((a[0] - p["cx"]) ** 2 + (a[1] - p["cy"]) ** 2, a[2]))
        owners[idx] = best[2]
        sources["nearest owned province"] += 1
    by_idx = {r["idx"]: r for r in owner_rows}
    for rule in load_owner_overrides():
        hit = 0
        for idx, tag in sorted(owners.items()):
            row = by_idx[idx]
            if (rule["lon_min"] <= row["lon"] <= rule["lon_max"] and rule["lat_min"] <= row["lat"] <= rule["lat_max"]
                    and tag in rule["from"] and tag != rule["tag"]):
                owners[idx] = rule["tag"]
                hit += 1
        sources[f"override: {rule['name']}"] = hit
    unregistered = sorted({t for t in owners.values() if t not in REGISTRY})
    if unregistered:
        sys.exit(f"owner tags missing from the registry: {unregistered}")
    return owners, sources


def load_owner_overrides() -> list[dict]:
    """Rows of data/owner_overrides_1936.csv (own boxes for leased and protectorate territory)."""
    import csv
    path = Path(__file__).resolve().parent / "data" / "owner_overrides_1936.csv"
    lines = [ln for ln in path.read_text(encoding="utf-8").splitlines() if ln and not ln.startswith("#")]
    rules = []
    for r in csv.DictReader(lines):
        rules.append({"name": r["name"], "tag": r["tag"], "from": set(r["from"].split("|")),
                      **{k: float(r[k]) for k in ("lon_min", "lon_max", "lat_min", "lat_max")}})
        if r["tag"] not in REGISTRY:
            sys.exit(f"owner override {r['name']}: tag {r['tag']} is not in the registry")
    return rules


def decode_prov(path: Path, width: int, height: int) -> list[int]:
    raw = Image.open(path).convert("RGB").tobytes()
    mv = memoryview(raw)
    return [((mv[i] << 16) | (mv[i + 1] << 8) | mv[i + 2]) - 0x800000 for i in range(0, width * height * 3, 3)]


def force_rmtree(path: Path) -> None:
    """Delete a tree even where Windows marks folders read-only."""

    def retry(func, target, _exc):
        os.chmod(target, stat.S_IWRITE)
        func(target)

    shutil.rmtree(path, onexc=retry)


def write_text(path: Path, text: str, bom: bool = False) -> None:
    """Write UTF-8 as bytes with LF line ends, so the file does not depend on the machine's newline handling."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes((("﻿" if bom else "") + text.replace("\r\n", "\n")).encode("utf-8"))


def copy_rules_pack(src: Path, dst: Path) -> int:
    """Copy `content/own` file by file; text files are normalised to LF (the working copy has CRLF under
    core.autocrlf). Returns how many files were changed by the normalisation."""
    dst.mkdir(parents=True, exist_ok=True)
    changed = 0
    for path in sorted(src.rglob("*")):
        target = dst / path.relative_to(src)
        if path.is_dir():
            target.mkdir(parents=True, exist_ok=True)
            continue
        data = path.read_bytes()
        if path.suffix.lower() in TEXT_SUFFIXES and b"\r\n" in data:
            data = data.replace(b"\r\n", b"\n")
            changed += 1
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    return changed


def load_terrain_palette() -> ModuleType:
    """scripts/map_gen/terrain_palette.py (TERRAIN_INDEX, terrain_definition_text()); a clear stop when it is missing."""
    try:
        import terrain_palette
    except ImportError as error:
        raise SystemExit(
            "scripts/map_gen/terrain_palette.py is missing or broken: the pack's common/terrain/00_terrain.txt comes "
            f"from terrain_palette.terrain_definition_text() ({error})") from error
    for name in ("TERRAIN_INDEX", "terrain_definition_text"):
        if not hasattr(terrain_palette, name):
            raise SystemExit(f"scripts/map_gen/terrain_palette.py has no {name}")
    return terrain_palette


# ---- Names ---------------------------------------------------------------------------------------------------


def loc_line(key: str, value: str) -> str:
    """One entry of a localisation file. The loader (crates/assets/src/assets/loc.rs parse_line) takes the text between the first
    and the last quote of the line and turns an escaped quote back into a quote; it knows no other escape, so
    backslashes and line breaks are dropped."""
    text = value.replace("\\", "").replace("\n", " ").replace('"', '\\"')
    return f' {key}: "{text}"'


def table_rows(table: dict[str, tuple[str, str]]) -> list[tuple[str, str, str]]:
    return [(key, en, zh) for key, (en, zh) in table.items()]


# Traditional forms that Natural Earth's Chinese columns and our own tables still carry, mapped to the Simplified ones
# (the 88 ideographs that Big5 has and GB 2312 lacks; 潟 and 菈 are used in Simplified text as they are).
SIMPLIFIED = str.maketrans("亞倫傑兒內凱勞區喬國圖奧屬島峽帶幾庫彥徹愛戶揚時東極淺滿漢澤灘灣烏熱爾玆瓊盧祿約紅納紐維緬縣羅義聖聯脫臘與茲華萊萬葉蓋薩蘇蘭誕諾謝貝貢賓賴達遜邁鎮門開陽際韋馬魯麗麥麼黃龍龐欽贊溫紹費賈齊", "亚伦杰儿内凯劳区乔国图奥属岛峡带几库彦彻爱户扬时东极浅满汉泽滩湾乌热尔兹琼卢禄约红纳纽维缅县罗义圣联脱腊与兹华莱万叶盖萨苏兰诞诺谢贝贡宾赖达逊迈镇门开阳际韦马鲁丽麦么黄龙庞钦赞温绍费贾齐")


def simplified(text: str) -> str:
    return text.translate(SIMPLIFIED)


def write_localisation(out: Path, part: str, rows: list[tuple[str, str, str]]) -> None:
    """localisation/<language>/open_map_<part>_l_<language>.yml from (key, English, Simplified Chinese) rows."""
    for column, lang in enumerate(LANGUAGES, start=1):
        lines = [f"l_{lang}:"] + [loc_line(row[0], simplified(row[column]) if lang == "simp_chinese" else row[column]) for row in rows]
        write_text(out / f"localisation/{lang}/open_map_{part}_l_{lang}.yml", "\n".join(lines) + "\n", bom=True)


# Names the pack must never show (modern units and towns that did not exist on 1 January 1936); a build that
# produces one stops. The renames live in data/names_1936.csv.
ANACHRONISMS = ("Nunavut", "Telangana", "Chhattisgarh", "Uttarakhand", "Ladakh", "Tocantins", "Rondônia", "Kaliningrad",
                "Donets'k", "Luhans'k", "Iqaluit", "Novy Urengoy", "Prudhoe Bay", "Volgograd", "Yekaterinburg",
                "Nur-Sultan", "Ji-Paraná")


def load_names_1936() -> dict[str, dict[str, tuple[str, str]]]:
    """kind -> present-day name -> (1936 name, Simplified Chinese name); a `drop` row maps to ("", "")."""
    path = Path(__file__).resolve().parent / "data" / "names_1936.csv"
    lines = [ln for ln in path.read_text(encoding="utf-8").splitlines() if ln and not ln.startswith("#")]
    table: dict[str, dict[str, tuple[str, str]]] = {"region": {}, "city": {}, "drop": {}}
    for r in csv.DictReader(lines):
        table[r["kind"]][r["present"]] = (r["name_1936"], r["zh"] or r["name_1936"])
    return table


NAMES_1936 = load_names_1936()


def ne_admin1_zh() -> dict[str, str]:
    """Natural Earth first-level unit name (local and English) -> Simplified Chinese name (public domain)."""
    path = ROOT / "target/map-data/natural-earth/ne_10m_admin_1_states_provinces.geojson"
    out: dict[str, str] = {}
    for f in json.loads(path.read_text(encoding="utf-8"))["features"]:
        pr = f["properties"]
        zh = pr.get("name_zh")
        if zh:
            for key in (pr.get("name_en"), pr.get("name")):
                if key:
                    out.setdefault(key, zh)
    return out


def ne_city_zh() -> dict[str, str]:
    """Natural Earth populated place name (ASCII and plain) -> Simplified Chinese name, the most populous place first."""
    path = ROOT / "target/map-data/natural-earth/ne_10m_populated_places.geojson"
    out: dict[str, str] = {}
    places = sorted(json.loads(path.read_text(encoding="utf-8"))["features"],
                    key=lambda f: (-(f["properties"].get("POP_MAX") or 0), f["properties"].get("NAMEASCII") or ""))
    for f in places:
        pr = f["properties"]
        if pr.get("NAME_ZH"):
            for key in (pr.get("NAMEASCII"), pr.get("NAME")):
                if key:
                    out.setdefault(key, pr["NAME_ZH"])
    return out


# Names Natural Earth has no Chinese form for (our own translations of plain facts).
ZH_EXTRA = {"Tangier": "丹吉尔", "Spanish Morocco": "西属摩洛哥", "Ifni": "伊夫尼", "Cape Juby": "朱比角", "Goa": "果阿",
            "Pondicherry": "本地治里", "Panama Canal Zone": "巴拿马运河区", "AIA": "安圭拉", "Aland": "奥兰", "Bajo Nuevo Bank (Petrel Is.)": "巴霍努埃沃礁", "Scarborough Reef": "斯卡伯勒礁",
            "Serranilla Bank": "塞拉纳浅滩", "Sjælland": "西兰岛", "Copenhagen": "哥本哈根", "Roskilde": "罗斯基勒"}

NUMERAL_TAIL = re.compile(r"^(.*?)((?: [IVX]+)?)$")


def chinese_state_name(en: str, base_zh: dict[str, str], city_zh: dict[str, str], country_zh: dict[str, str],
                       sea_zh: dict[str, str]) -> str | None:
    """Simplified Chinese form of a generated English state or region name, or None where a part has no Chinese
    name. The English name is `<unit>[ - <city>][ (<compass or country>)][ <numeral>]` (see label_group)."""
    body, numeral_tail = NUMERAL_TAIL.fullmatch(en).groups()  # type: ignore[union-attr]
    suffix = ""
    tail = re.fullmatch(r"(.*) \(([^()]*)\)", body)
    if tail:
        qualifier = {e: z for e, z in zip(COMPASS_EN, COMPASS_ZH)}.get(tail.group(2)) or country_zh.get(tail.group(2))
        if qualifier:
            body, suffix = tail.group(1), f"（{qualifier}）"
    if body.endswith(" islands") and body[:-8] in sea_zh:
        return sea_zh[body[:-8]] + "诸岛" + suffix + numeral_tail
    pieces = body.split(" - ")
    for cut in range(1, len(pieces)):
        head, city = " - ".join(pieces[:cut]), " - ".join(pieces[cut:])
        if head in base_zh and city in city_zh:
            return f"{base_zh[head]}·{city_zh[city]}{suffix}{numeral_tail}"
    if body in base_zh:
        return base_zh[body] + suffix + numeral_tail
    return None


# Engine rule for the share of a polity's 1936 population each of its states holds: the towns of the 1936 city table are
# counted as they are (their estimates are absolute numbers), scaled down only where they would exceed URBAN_MAX of the
# polity's people; everyone else is spread over the land by habitability (terrain, latitude, true area).
HABITABILITY = {"plains": 1.0, "urban": 1.5, "hills": 0.6, "forest": 0.5, "jungle": 0.35, "marsh": 0.4, "mountain": 0.2,
                "desert": 0.05, "lakes": 0.0}
URBAN_MAX = 0.6
STATE_POPULATION_FLOOR = 1000


def effective_latitude(lon: float, lat: float) -> float:
    """Europe west of the Urals is as habitable as land 8 degrees further south (the Atlantic's warmth)."""
    return lat - 8.0 * (lat > 0) if -15.0 <= lon <= 45.0 else lat


def latitude_factor(lat: float) -> float:
    """Cold land holds fewer people per area: our own steps by absolute latitude."""
    a = abs(lat)
    return 0.0003 if a >= 70 else 0.001 if a >= 66 else 0.003 if a >= 60 else 0.03 if a >= 55 else 0.15 if a >= 50 else 1.0


def load_population_1936() -> dict[tuple[str, str], int]:
    """(owner tag, present-day country code or `*`) -> population around 1936 in persons (data/population_1936.csv)."""
    path = Path(__file__).resolve().parent / "data" / "population_1936.csv"
    lines = [ln for ln in path.read_text(encoding="utf-8").splitlines() if ln and not ln.startswith("#")]
    table: dict[tuple[str, str], int] = {}
    for r in csv.DictReader(lines):
        key = (r["tag"], r["a3"])
        if key in table:
            sys.exit(f"population_1936.csv: duplicate row {key}")
        table[key] = int(r["population"])
    return table


def largest_remainder(total: int, weights: list[float], floor: int) -> list[int]:
    """Split `total` by weight into whole numbers that add up to exactly `total`, each at least `floor` when the total
    allows it; the rounding goes to the largest fractions, ties to the earlier entry."""
    n = len(weights)
    base = floor if total >= floor * n else 0
    rest = total - base * n
    sw = sum(weights) or float(n)
    ws = weights if sum(weights) else [1.0] * n
    exact = [rest * w / sw for w in ws]
    out = [int(x) for x in exact]
    for i in sorted(range(n), key=lambda i: (-(exact[i] - out[i]), i))[: rest - sum(out)]:
        out[i] += 1
    return [base + x for x in out]


# A table row may name a part of a country: the states of (owner, country) whose mean province position lies in the box
# (lon_min, lon_max, lat_min, lat_max) are a group of their own, with the row's total and not the country row's.
SUBGROUPS: dict[tuple[str, str], list[tuple[str, tuple[float, float, float, float]]]] = {
    ("USA", "USA"): [("USA-AK", (-180.0, -128.0, 50.0, 75.0))],
    ("SOV", "RUS"): [("RUS-E", (64.0, 190.0, 40.0, 80.0))],
    ("CAN", "CAN"): [("CAN-N", (-180.0, -50.0, 60.0, 85.0))],
    ("CHI", "CHN"): [("CHN-XJ", (73.0, 96.5, 35.0, 49.5)), ("CHN-NW", (96.5, 103.0, 28.5, 49.0)),
                     ("CHN-IM", (103.0, 121.0, 40.0, 47.0)), ("CHN-NX", (103.0, 108.0, 36.5, 40.0))],
}


# A table row `owner,U:<1936 unit>` is the population of the states of that unit (the part of the state name before
# ` - `), whatever country group they would fall in; the country row then covers the rest.
UNIT_ROW_PREFIX = "U:"


def subgroup_of(owner: str, a3: str, lon: float, lat: float, table: dict[tuple[str, str], int]) -> str:
    for name, (lo0, lo1, la0, la1) in SUBGROUPS.get((owner, a3), []):
        if (owner, name) in table and lo0 <= lon <= lo1 and la0 <= lat <= la1:
            return name
    return a3


def apportion_population(states: list[dict], table: dict[tuple[str, str], int], province_px: dict[int, int],
                         province_terrain: dict[int, str], province_lat: dict[int, float],
                         town_pop: dict[int, int], province_lon: dict[int, float] | None = None) -> list[str]:
    """Set each state's `manpower` (its population) so every (owner, country) group adds up to its table row.
    Provinces are keyed by pack province id. Returns report lines."""
    groups: dict[tuple[str, str], list[dict]] = defaultdict(list)
    for st in states:
        qs = st["provinces"]
        lon = sum(province_lon[q] for q in qs) / len(qs) if province_lon else 0.0
        lat = sum(province_lat[q] for q in qs) / len(qs)
        unit_key = (st["owner"], UNIT_ROW_PREFIX + st.get("name", "").partition(" - ")[0])
        groups[unit_key if unit_key in table else (st["owner"], subgroup_of(st["owner"], st["a3"], lon, lat, table))].append(st)
    missing = []
    for key in sorted(groups):
        if key not in table and (key[0], "*") not in table:
            missing.append(f"{key[0]}/{key[1] or '-'} ({len(groups[key])} states)")
    if missing:
        sys.exit("population_1936.csv has no row for: " + "; ".join(missing))
    # A `*` row covers every group of its owner that has no row of its own, pooled.
    pools: dict[tuple[str, str], list[dict]] = defaultdict(list)
    for key, sts in sorted(groups.items()):
        pools[key if key in table else (key[0], "*")].extend(sts)
    used = set(pools)
    unused = sorted(set(table) - used)
    if unused:
        # A row can lose its states when a cut changes (a sliver of a country, or a country row whose every state has a
        # unit row of its own); its people are simply not placed, so say so loudly instead of stopping the build.
        print(f"WARNING population_1936.csv rows that match no state (ignored): {unused}", file=sys.stderr)
    for key, sts in sorted(pools.items()):
        sts.sort(key=lambda st: st["id"])
        rural = [sum(province_px[q] * math.cos(math.radians(min(abs(province_lat[q]), 85.0)))
                     * HABITABILITY.get(province_terrain[q], 0.5) * latitude_factor(province_lat[q])
                     for q in st["provinces"]) for st in sts]
        town = [sum(town_pop.get(q, 0) for q in st["provinces"]) for st in sts]
        scale = min(1.0, URBAN_MAX * table[key] / sum(town)) if sum(town) else 0.0
        urban = [int(t * scale) for t in town]
        for st, u, share in zip(sts, urban, largest_remainder(table[key] - sum(urban), rural, STATE_POPULATION_FLOOR)):
            st["manpower"] = u + share
    total = sum(st["manpower"] for st in states)
    source_total = sum(table.values())
    unplaced = sum(table[key] for key in unused)
    if total + unplaced != source_total:
        sys.exit(f"population allocation mismatch: {total:,} placed + {unplaced:,} unmatched != {source_total:,} input")
    return [
        f"population: {total:,} over {len(states)} states from {len(used)}/{len(table)} table rows "
        f"(input {source_total:,}, unplaced {unplaced:,})",
        *(f"population unplaced: {owner}/{group} = {table[owner, group]:,} (no matching state)" for owner, group in unused),
    ]


def era_base(name: str) -> str:
    """A state base name in its 1936 form: the region renamed, the city after ` - ` renamed or dropped."""
    head, sep, tail = name.partition(" - ")
    head = NAMES_1936["region"].get(head, (head, ""))[0]
    if not sep:
        return head
    if tail in NAMES_1936["drop"]:
        return head
    tail = NAMES_1936["city"].get(tail, (tail, ""))[0]
    return head if norm(head) == norm(tail) else f"{head} - {tail}"


def era_sites(city_sites: dict[int, list[tuple]]) -> dict[int, list[tuple]]:
    """city_sites with the 1936 names (and Chinese names) and without the towns founded later."""
    out: dict[int, list[tuple]] = {}
    for p, sites in city_sites.items():
        kept = []
        for name, pop, x, y, zh in sites:
            if name in NAMES_1936["drop"]:
                continue
            en, zh_era = NAMES_1936["city"].get(name, (name, zh))
            kept.append((en, pop, x, y, zh_era))
        if kept:
            out[p] = kept
    return out


def clean_state_name(raw: str) -> str:
    """The generator's state name without its artefacts: Natural Earth typos, the trailing number it adds where a name
    repeats, and `X - X` where the region and its city share a name."""
    name = raw
    for bad, good in STATE_NAME_FIXES.items():
        name = name.replace(bad, good)
    name = NUMBER_SUFFIX.sub("", name)
    head, sep, tail = name.partition(" - ")
    if sep and norm(head) == norm(tail):
        name = head
    return name


def conflict_groups(items: list[dict]) -> list[list[dict]]:
    """States of one base name that would be taken for each other: the same owner, or pieces of one state that the
    owner split cut apart (same `origin`). Homonyms of two countries are not a conflict."""
    groups: list[list[dict]] = []
    for item in sorted(items, key=lambda s: s["id"]):
        merged = [item]
        for group in [g for g in groups if any(o["owner"] == item["owner"] or o["origin"] == item["origin"] for o in g)]:
            merged += group
            groups.remove(group)
        groups.append(sorted(merged, key=lambda s: s["id"]))
    return sorted(groups, key=lambda g: g[0]["id"])


def label_group(base: str, group: list[dict], top_city: dict[int, str]) -> list[tuple[int, str, str]]:
    """(state id, name, rule) for states that share `base`. In order: the state holding the city that gives the
    base its name keeps it; a state with a city of its own of another name becomes `base - city`; one state left
    keeps the base; several left get the compass direction of their centre from the anchor (the keeper, else the
    centre of those left), with a numeral where the direction repeats."""
    if len(group) == 1:
        return [(group[0]["id"], base, "unique")]
    out: dict[int, tuple[str, str]] = {}
    left = list(group)
    anchor: tuple[float, float] | None = None

    def city_of(state: dict) -> str:
        return top_city.get(state["id"], "")

    keepers = [s for s in left if city_of(s) and norm(city_of(s)) == norm(base)]
    if len(keepers) == 1:
        out[keepers[0]["id"]] = (base, "keeps the name")
        left.remove(keepers[0])
        anchor = (keepers[0]["cx"], keepers[0]["cy"])
    if " - " not in base:
        labels = {s["id"]: f"{base} - {city_of(s)}" for s in left if city_of(s) and norm(city_of(s)) != norm(base)}
        counts = Counter(labels.values())
        for s in list(left):
            if s["id"] in labels and counts[labels[s["id"]]] == 1:
                out[s["id"]] = (labels[s["id"]], "city")
                left.remove(s)
    if len(left) == 1 and all(name != base for name, _ in out.values()):
        out[left[0]["id"]] = (base, "unique")
    elif left:
        if anchor is None:
            anchor = (sum(s["cx"] for s in left) / len(left), sum(s["cy"] for s in left) / len(left))
        seen: Counter[str] = Counter()
        for s in sorted(left, key=lambda s: s["id"]):
            direction = COMPASS_EN[compass(s["cx"] - anchor[0], s["cy"] - anchor[1])]
            k = seen[direction]
            seen[direction] += 1
            out[s["id"]] = (f"{base} ({direction}){numeral(k)}", "compass" if k == 0 else "numeral")
    return [(s["id"], out[s["id"]][0], out[s["id"]][1]) for s in group]


def state_display_names(states: list[dict], top_city: dict[int, str], base_override: dict[int, str]) -> tuple[dict[int, str], Counter]:
    """State id -> name shown to the player, and how many names each rule produced. A state dict needs id, name,
    owner, origin (the state it was split from), cx and cy. No two states of one owner share a name."""
    base_of = {s["id"]: base_override.get(s["id"], era_base(clean_state_name(s["name"]))) for s in states}
    by_base: dict[str, list[dict]] = defaultdict(list)
    for s in sorted(states, key=lambda s: s["id"]):
        by_base[base_of[s["id"]]].append(s)
    names: dict[int, str] = {}
    how: Counter = Counter()
    for base in sorted(by_base):
        for group in conflict_groups(by_base[base]):
            for sid, name, rule in label_group(base, group, top_city):
                names[sid] = name
                how[rule] += 1
    seen_full: Counter[tuple[str, str]] = Counter()  # safety net: a repeat within one owner gets a numeral
    for s in sorted(states, key=lambda s: s["id"]):
        key = (names[s["id"]], s["owner"])
        k = seen_full[key]
        seen_full[key] += 1
        if k:
            names[s["id"]] += numeral(k)
            how["numeral"] += 1
    return names, how


def island_bases(states: list[dict], seas: list[dict]) -> dict[int, str]:
    """`<nearest named sea> islands` for the scattered-island states the generator calls plain `Island`."""
    seeds = [(*shader_xy(*s["at"]), s["en"]) for s in seas]
    out: dict[int, str] = {}
    for st in states:
        if clean_state_name(st["name"]) == "Island":
            sea = min(seeds, key=lambda e: (math.hypot(e[0] - st["cx"], e[1] - st["cy"]), e[2]))
            out[st["id"]] = f"{sea[2]} islands"
    return out


def top_cities(states: list[dict], city_sites: dict[int, list[tuple]]) -> dict[int, str]:
    """State id -> its most populous city (Natural Earth name), for the states that have one."""
    out: dict[int, str] = {}
    for st in states:
        sites = [site for q in st["provinces"] for site in city_sites.get(q, ())]
        if sites:
            out[st["id"]] = min(sites, key=lambda s: (-s[1], s[0]))[0]
    return out


def victory_point_names(vp: dict[int, int], city_sites: dict[int, list[tuple]],
                        capitals: dict[int, tuple[str, float, float]]) -> dict[int, tuple[str, str]]:
    """Province -> (English, Chinese) name of the place that holds its victory points. A capital province takes the
    registry's capital name (the 1936 name) and the Chinese name of the Natural Earth city at that point; any other
    province takes its most populous Natural Earth city (names are Natural Earth's, public domain, present-day
    spellings). A province with no city has no name, and the interface then shows none."""
    out: dict[int, tuple[str, str]] = {}
    for p in sorted(vp):
        sites = city_sites.get(p, [])
        if p in capitals:
            cap_name, x, y = capitals[p]
            near = min(sites, key=lambda s: (math.hypot(s[2] - x, s[3] - y), -s[1], s[0]), default=None)
            zh = near[4] if near is not None and near[4] and math.hypot(near[2] - x, near[3] - y) <= CAPITAL_NAME_REACH_PX else cap_name
            out[p] = (cap_name, zh)
        elif sites:
            best = min(sites, key=lambda s: (-s[1], s[0]))
            out[p] = (best[0], best[4] or best[0])
    return out


def traditional_only(text: str) -> list[str]:
    """Distinct ideographs that exist in Big5 but not in GB 2312, which is a stdlib-only test for 'Traditional form only'."""
    found = set()
    for ch in text:
        if "一" <= ch <= "鿿":
            try:
                ch.encode("gb2312")
            except UnicodeEncodeError:
                try:
                    ch.encode("big5")
                except UnicodeEncodeError:
                    continue
                found.add(ch)
    return sorted(found)


# ---- Scenario ------------------------------------------------------------------------------------------------


def bookmark_tags(tags: list[str]) -> tuple[list[str], list[str]]:
    """(major, minor) tags of the 1936 bookmark: MAJOR_TAGS, then the MINOR_COUNT largest other industrial shares."""
    absent = [t for t in (*MAJOR_TAGS, DEFAULT_COUNTRY) if t not in tags]
    if absent:
        sys.exit(f"the 1936 bookmark needs these tags in the pack: {absent}")
    with INDUSTRY_TABLE.open(encoding="utf-8", newline="") as f:
        ranked = sorted((-float(r["share"]), r["tag"]) for r in csv.DictReader(f))
    return list(MAJOR_TAGS), [t for _, t in ranked if t in tags and t not in MAJOR_TAGS][:MINOR_COUNT]


def bookmark_text(majors: list[str], minors: list[str]) -> str:
    """common/bookmarks/open_map_1936.txt in the format of crates/query/src/query/presentation/catalog.rs
    load_bookmarks: a 1936 date, name and description keys, a default country and one block per listed country."""
    lines = ["# The 1936 scenario of the country-selection screens (generated by build_standalone_pack.py).",
             "bookmarks = {", "\tbookmark = {", '\t\tname = "OPENMAP_BOOKMARK_1936_NAME"', '\t\tdesc = "OPENMAP_BOOKMARK_1936_DESC"',
             "\t\tdate = 1936.1.1", f'\t\tpicture = "{BOOKMARK_PICTURE}"', f'\t\tdefault_country = "{DEFAULT_COUNTRY}"']
    for tag in majors:
        lines.append(f'\t\t{tag} = {{ history = "OPENMAP_HISTORY_{tag}" }}')
    for tag in minors:
        lines.append(f'\t\t{tag} = {{ minor = yes history = "OPENMAP_HISTORY_{tag}" }}')
    lines += ["\t}", "}"]
    return "\n".join(lines) + "\n"


def country_history_rows(tags: list[str], states_of: dict[str, int], civ: dict[str, int], mil: dict[str, int]
                         ) -> list[tuple[str, str, str]]:
    """One line of history text for the country-selection screen, from numbers the pack itself holds."""
    return [(f"OPENMAP_HISTORY_{tag}",
             f"{states_of[tag]} states; {civ[tag]} civilian and {mil[tag]} military factories at the start.",
             f"共 {states_of[tag]} 个州；开局民用工厂 {civ[tag]} 座，军用工厂 {mil[tag]} 座。") for tag in tags]


# ---- Credits -------------------------------------------------------------------------------------------------


def credits_text(ohm_credits: str) -> str:
    """CREDITS-open-data.txt: every dataset the pipeline reads, with its licence and what it was used for. The OHM
    rows of the CC BY 4.0 relations are the generated file, unchanged. Static text: nothing here changes between
    builds."""
    title = f"Open data used to build the map pack {PACK_NAME}"
    head = f"""{title}
{"=" * len(title)}

The provinces, states, strategic regions, countries, railways, starting industry and armies of this pack are
generated by scripts/map_gen/run_own_pipeline.py from the open datasets below. The data was adapted: rasterised,
classified, merged into provinces and states and combined with other sources, so the pack is not a copy of any one
dataset. The rules, tiers, tables and numbers of the pack are the project's own.

Natural Earth (public domain), https://www.naturalearthdata.com
  Made with Natural Earth. Free vector and raster map data @ naturalearthdata.com.
  Terms of use: http://www.naturalearthdata.com/about/terms-of-use/
  Layers used at 1:10m: land, lakes, admin 0 countries, admin 1 states and provinces, populated places, rivers and
  lake centerlines, urban areas, railroads and railroads of North America.
  Used for: coasts and lake outlines; the present-day country and region units that provinces and states follow, and
  the names of those regions; city names, positions and population fields, which are the input of the city table
  below and give the names of victory-point places; rivers; urban areas for terrain; and the railway network that
  is combined with the railways below.

NOAA National Centers for Environmental Information (CC0-1.0)
  ETOPO 2022 15 Arc-Second Global Relief Model, DOI 10.25921/fd45-gt74 (https://doi.org/10.25921/fd45-gt74).
  The 60 arc-second surface grid of version 1 was used (ETOPO_2022_v1_60s_N90W180_surface.tif).
  Used for: elevation and bathymetry, hence sea provinces, terrain classes, impassable mountain borders and the
  render textures.

Wikidata (CC0-1.0), https://www.wikidata.org
  Populations with their reference dates (property P1082 with P585) and inception dates (P571) of cities, read
  through the public query service. Only numbers and dates are used, never labels or descriptions as text.
  Together with the Natural Earth fields they give the estimated 1936 population of each city in
  scripts/map_gen/fetch_cities_1936.py; the estimates are the project's own and are not statistics.

OpenHistoricalMap contributors, https://www.openhistoricalmap.org
  Country borders of 1 January 1936 (admin_level=2 relations) and railway lines active on that date. The data is CC0
  by default. Border relations that include material under CC BY 4.0 are listed below with the attribution that
  licence asks for. A feature carrying any other licence tag, including the ambiguous "CCO 4.0", is not used; the
  railway lines used are CC0 ones.

Published tables
  Shares of world manufacturing output around 1938 for the seven largest economies are rounded from Bairoch (1982),
  as recorded in scripts/map_gen/data/industry_1936.csv. The other country rows of that file are the project's own
  estimates and are marked as such there.

Historical places
  The fleet bases, airfields, fortification lines, demilitarised zones and the war at the start named in
  scripts/map_gen/data/military_1936.json are historical facts; the levels given to them are the project's own.

Borders of 1936 from OpenHistoricalMap, in detail:
"""
    return head + "\n" + ohm_credits.replace("\r\n", "\n").rstrip() + "\n"


# ---- Main ----------------------------------------------------------------------------------------------------


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=ROOT / "target/map-own/pack")
    out = ap.parse_args().out
    palette = load_terrain_palette()

    s2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    if s2["projection"].get("americas_rule") != "none":
        sys.exit("stage 2 output is not from the independent (--own) pipeline")
    width, height = s2["w"], s2["h"]
    stage_provs = {p["idx"]: p for p in s2["provinces"]}
    terrain = {int(k): v for k, v in json.loads((OUT / "global-terrain.json").read_text(encoding="utf-8"))["terrain"].items()}
    states_in = json.loads((OUT / "own-states.json").read_text(encoding="utf-8"))["states"]
    owner_rows = json.loads((OUT / "ohm-1936-owners.json").read_text(encoding="utf-8"))["provinces"]
    prov = decode_prov(OUT / "global-stage2-prov.png", width, height)

    # Topology: false land contacts, closed straits, provinces in several pieces (topology_1936.py).
    polys_file = OUT / "global-stage1-polys.bin"
    if not polys_file.exists():
        sys.exit("stage 1 has not written the polygon raster; run global_stage1.py --own first")
    polys = array("i")
    polys.frombytes(polys_file.read_bytes())
    straits = load_straits()
    topo_report: list[str] = []
    contacts_tsv = ["lon\trow\tpixels\tlarger_polygon_px\tsmaller_polygon_px"]
    carve_straits(prov, width, height, straits["carve"], shader_xy, topo_report)
    separate_islands(prov, polys, width, height, straits["keep_links"], shader_xy, topo_report, contacts_tsv)
    enclaves = carve_enclaves(prov, width, height, load_enclaves(), shader_xy,
                              {i: p["a3"] for i, p in stage_provs.items() if p["kind"] == "land"}, topo_report)
    children = split_pieces(prov, width, height, topo_report)
    present = {v for v in prov if v > 0}
    state_of = {i: st for st in states_in for i in st["provinces"]}
    row_of = {r["idx"]: r for r in owner_rows}
    enclave_name: dict[int, tuple[str, str]] = {}
    for e in enclaves:
        parent = e["parent"]
        stage_provs[e["idx"]] = {**stage_provs[parent], "idx": e["idx"], "px": e["px"], "cx": e["cx"], "cy": e["cy"]}
        for q, n in e["taken"].items():
            stage_provs[q] = {**stage_provs[q], "px": stage_provs[q]["px"] - n}
        if parent in terrain:
            terrain[e["idx"]] = terrain[parent]
        if parent in state_of:
            state_of[parent]["provinces"].append(e["idx"])
            state_of[e["idx"]] = state_of[parent]
        owner_rows.append({**row_of[parent], "idx": e["idx"], "unit": e["name"], "lon": e["lon"], "lat": e["lat"],
                           "ohm_tag": e["tag"], "status": "enclave"})
        row_of[e["idx"]] = owner_rows[-1]
        enclave_name[e["idx"]] = (e["name"], e["zh"])
    for new, (parent, cx, cy) in sorted(children.items()):
        stage_provs[new] = {**stage_provs[parent], "idx": new, "cx": cx, "cy": cy}
        if parent in terrain:
            terrain[new] = terrain[parent]
        if parent in state_of:
            state_of[parent]["provinces"].append(new)
        if parent in row_of:
            owner_rows.append({**row_of[parent], "idx": new})
    for st in states_in:
        st["provinces"] = [i for i in st["provinces"] if i in present]
    states_in = [st for st in states_in if st["provinces"]]
    owner_rows = [r for r in owner_rows if r["idx"] in present]
    write_text(OUT / "topology-report.txt", "\n".join(topo_report) + "\n")
    write_text(OUT / "topology-contacts.tsv", "\n".join(contacts_tsv) + "\n")
    print("\n".join(topo_report))

    # Compact province ids: land and lakes in stage-2 order, then sea.
    land_idx = sorted({v for v in prov if v > 0})
    sea_idx = sorted({-v for v in prov if v < 0})
    if any(v == 0 for v in prov):
        sys.exit("stage 2 left unassigned pixels")
    pid_of_land = {idx: n for n, idx in enumerate(land_idx, start=1)}
    pid_of_sea = {k: len(land_idx) + n for n, k in enumerate(sea_idx, start=1)}
    pid = [pid_of_land[v] if v > 0 else pid_of_sea[-v] for v in prov]
    total = len(land_idx) + len(sea_idx)
    kind = [""] * (total + 1)
    for idx, n in pid_of_land.items():
        kind[n] = stage_provs[idx]["kind"]
    for n in pid_of_sea.values():
        kind[n] = "sea"

    # Coastal: a land province touching a sea pixel (4-neighbour, horizontal wrap); a sea one touching land.
    coastal = [False] * (total + 1)
    sx = [0.0] * (total + 1)
    sy = [0.0] * (total + 1)
    cnt = [0] * (total + 1)
    for i, a in enumerate(pid):
        x = i % width
        sx[a] += x
        sy[a] += i // width
        cnt[a] += 1
        right = pid[i + 1] if x + 1 < width else pid[i - width + 1]
        down = pid[i + width] if i + width < len(pid) else a
        for b in (right, down):
            if b != a and {kind[a], kind[b]} == {"land", "sea"}:
                coastal[a] = coastal[b] = True
    centroid = [(sx[n] / cnt[n], sy[n] / cnt[n]) if cnt[n] else (0.0, 0.0) for n in range(total + 1)]

    # Start from the own rules pack, drop its tiny map and countries.
    if out.exists():
        force_rmtree(out)
    normalised = copy_rules_pack(OWN_PACK, out)
    for sub in ("map", "history/states", "history/countries", "history/units", "common/countries"):
        force_rmtree(out / sub)
    (out / "map/strategicregions").mkdir(parents=True)
    for sub in ("history/states", "history/countries", "history/units", "common/countries"):
        (out / sub).mkdir(parents=True, exist_ok=True)
    write_text(out / "pack.txt", PACK_MANIFEST)

    # provinces.bmp and definition.csv
    lut = [colour(n) for n in range(total + 1)]
    rgb = bytearray(len(pid) * 3)
    for i, a in enumerate(pid):
        rgb[i * 3 : i * 3 + 3] = bytes(lut[a])
    Image.frombytes("RGB", (width, height), bytes(rgb)).save(out / "map/provinces.bmp", "BMP")
    lines = ["0;0;0;0;land;false;unknown;0"]
    used_terrain: set[str] = set()
    for idx, n in pid_of_land.items():
        p = stage_provs[idx]
        if p["kind"] == "lake":
            used_terrain.add("lakes")
            lines.append(f"{n};{';'.join(map(str, lut[n]))};lake;false;lakes;0")
        else:
            t = terrain.get(idx, "plains")
            used_terrain.add(t)
            lines.append(f"{n};{';'.join(map(str, lut[n]))};land;{str(coastal[n]).lower()};{t};{p['continent']}")
    for n in pid_of_sea.values():
        used_terrain.add("ocean")
        lines.append(f"{n};{';'.join(map(str, lut[n]))};sea;{str(coastal[n]).lower()};ocean;0")
    write_text(out / "map/definition.csv", "\n".join(lines) + "\n")
    write_text(out / "map/adjacencies.csv", "From;To;Type;Through;start_x;start_y;stop_x;stop_y;adjacency_rule_name;Comment\n")
    shutil.copyfile(OUT / "global-rivers.bmp", out / "map/rivers.bmp")
    undefined = sorted(used_terrain - set(palette.TERRAIN_INDEX))
    if undefined:
        sys.exit(f"map/definition.csv uses terrains that terrain_palette.TERRAIN_INDEX does not define: {undefined}")
    write_text(out / "common/terrain/00_terrain.txt", palette.terrain_definition_text())

    # Owners and states
    owners, owner_sources = resolve_owners(owner_rows, stage_provs)
    a3_of = {r["idx"]: r["a3"] or "" for r in owner_rows}
    states: list[dict] = []
    next_state_id = max(st["id"] for st in states_in) + 1
    split_states = 0
    for st in sorted(states_in, key=lambda s: s["id"]):
        groups: dict[str, list[int]] = defaultdict(list)
        for i in st["provinces"]:
            groups[owners[i]].append(i)
        if len(groups) > 1:
            split_states += 1
        ordered = sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0]))
        for k, (owner, idxs) in enumerate(ordered):
            sid = st["id"] if k == 0 else next_state_id
            if k:
                next_state_id += 1
            provs = sorted(pid_of_land[i] for i in idxs)
            cx = sum(centroid[q][0] for q in provs) / len(provs)
            cy = sum(centroid[q][1] for q in provs) / len(provs)
            centre = min(provs, key=lambda q: ((centroid[q][0] - cx) ** 2 + (centroid[q][1] - cy) ** 2, q))
            enclave_here = [enclave_name[i] for i in idxs if i in enclave_name]
            name_here = enclave_here[0][0] if len(enclave_here) == len(idxs) else st["name"]
            states.append({"id": sid, "origin": st["id"], "name": name_here, "manpower": round(st["manpower"] * len(idxs) / len(st["provinces"])),
                           "owner": owner, "provinces": provs, "cx": cx, "cy": cy, "capital": centre,
                           "a3": Counter(a3_of.get(i, "") for i in idxs).most_common(1)[0][0]})
    by_tag: dict[str, list[dict]] = defaultdict(list)
    for st in states:
        by_tag[st["owner"]].append(st)
    state_of_prov = {q: st for st in states for q in st["provinces"]}
    cap_state: dict[str, int] = {}
    capital_prov: dict[str, int] = {}
    capital_site: dict[int, tuple[str, float, float]] = {}  # capital province -> registry name and point (pixels)
    far_capitals: list[str] = []
    for tag, sts in by_tag.items():
        _, _, _, cap_name, lon, lat = REGISTRY[tag]
        px, py = shader_xy(lon, lat)
        owned = [q for st in sts for q in st["provinces"]]
        q = min(owned, key=lambda n: ((centroid[n][0] - px) ** 2 + (centroid[n][1] - py) ** 2, n))
        dist = ((centroid[q][0] - px) ** 2 + (centroid[q][1] - py) ** 2) ** 0.5
        if dist > FAR_CAPITAL_PX:
            far_capitals.append(f"{tag} {cap_name} {dist:.0f}px")
        capital_prov[tag] = q
        capital_site[q] = (cap_name, px % width, py)
        cap_state[tag] = state_of_prov[q]["id"]
    graph = province_graph(pid, width, height)
    military_report: list[str] = []
    mil = build_military(Geo(pid, width, height, kind, coastal, centroid, shader_xy), states, capital_prov, graph, military_report)
    idx_of_pid = {n: i for i, n in pid_of_land.items()}
    row_of = {r["idx"]: r for r in owner_rows}
    military_report += apportion_population(
        states, load_population_1936(),
        {q: stage_provs[idx_of_pid[q]]["px"] for st in states for q in st["provinces"]},
        {q: terrain.get(idx_of_pid[q], "plains") for st in states for q in st["provinces"]},
        {q: effective_latitude(row_of[idx_of_pid[q]]["lon"], row_of[idx_of_pid[q]]["lat"]) for st in states for q in st["provinces"]},
        mil["city_pop"], {q: row_of[idx_of_pid[q]]["lon"] for st in states for q in st["provinces"]})
    economy = build_economy(states, mil["city_pop"], mil["ports"], military_report)

    # What the player reads: state names without generator artefacts, victory-point places
    seas = load_seas()
    sites_1936 = era_sites(mil["city_sites"])
    base_zh = {**ne_admin1_zh(), **ZH_EXTRA, **{era: zh for era, zh in NAMES_1936["region"].values()}}
    city_zh = {**ne_city_zh(), **ZH_EXTRA}
    city_zh.update({en: zh for sites in sites_1936.values() for en, _, _, _, zh in sites if zh})
    city_zh.update({en: zh for en, zh in NAMES_1936["city"].values()})
    country_zh = {REGISTRY[t][0]: REGISTRY[t][2] for t in REGISTRY}
    sea_zh = {s["en"]: s["zh"] for s in seas}
    state_names, name_rules = state_display_names(states, top_cities(states, sites_1936), island_bases(states, seas))
    place_names = victory_point_names(mil["vp"], sites_1936, capital_site)
    anachronisms = sorted({n for n in [*state_names.values(), *(v[0] for v in place_names.values())]
                           for bad in ANACHRONISMS if bad in n})
    if anachronisms:
        sys.exit(f"names that did not exist in 1936 (add them to data/names_1936.csv): {anachronisms}")

    for st in states:
        buildings = f"infrastructure = {INFRASTRUCTURE}"
        plan = economy[st["id"]]
        for building, count in (("arms_factory", plan.mil), ("industrial_complex", plan.civ), ("dockyard", plan.dock)):
            if count:
                buildings += f" {building} = {count}"
        if st["id"] in mil["air"]:
            buildings += f" air_base = {mil['air'][st['id']][0]}"
        for q in st["provinces"]:
            placed = {k: table[q] for k, table in (("naval_base", mil["ports"]), ("bunker", mil["land_forts"]),
                                                    ("coastal_bunker", mil["coastal_forts"])) if q in table}
            if placed:
                buildings += f" {q} = {{ " + " ".join(f"{k} = {v}" for k, v in placed.items()) + " }"
        hist = f"\t\towner = {st['owner']}\n\t\tadd_core_of = {st['owner']}\n"
        hist += "".join(f"\t\tvictory_points = {{ {q} {mil['vp'][q]} }}\n" for q in st["provinces"] if q in mil["vp"])
        if st["id"] in mil["demilitarised"]:
            hist += "\t\tset_demilitarized_zone = yes\n"
        text = (f"state={{\n\tid={st['id']}\n\tname=\"STATE_{st['id']}\"\n\tmanpower = {st['manpower']}\n"
                f"\tstate_category = {plan.category}\n\thistory={{\n{hist}\t\tbuildings = {{ {buildings} }}\n\t}}\n"
                f"\tprovinces={{ {' '.join(map(str, st['provinces']))} }}\n}}\n")
        write_text(out / f"history/states/{st['id']}-State{st['id']}.txt", text)

    # Countries and opening armies
    tags = sorted(by_tag)
    write_text(out / "common/country_tags/00_countries.txt", "".join(f'{t} = "countries/{t}.txt"\n' for t in tags))
    for tag in tags:
        r, g, b = tag_colour(tag)
        write_text(out / f"common/countries/{tag}.txt",
                   "graphical_culture = western_european_gfx\ngraphical_culture_2d = western_european_2d\n"
                   f"color = {{ {r} {g} {b} }}\n")
        write_text(out / f"history/countries/{tag} - {tag}.txt",
                   f'capital = {cap_state[tag]}\noob = "{tag}_1936"\nset_technology = {{ infantry_weapons = 1 construction1 = 1 }}\n'
                   "set_research_slots = 2\nadd_ideas = limited_conscription\n"
                   + "".join(f"declare_war_on = {{ target = {w['target']} type = {w['type']} }}\n"
                             for w in mil["wars"] if w["attacker"] == tag and w["target"] in by_tag))
        write_text(out / f"history/units/{tag}_1936.txt", order_of_battle(tag, capital_prov[tag], DIVISIONS_PER_COUNTRY))
    write_text(out / "history/units/00_empty.txt", "# intentionally empty\n")

    # Supply nodes, air base placements and the building definitions (military_1936.py)
    write_text(out / "map/supply_nodes.txt", "".join(f"1 {p}\n" for p in mil["nodes"]))
    write_text(out / "map/buildings.txt", "".join(
        f"{sid};air_base;{x:.2f};0.00;{height - y:.2f};0.00;0\n" for sid, (_, x, y, _) in sorted(mil["air"].items())))
    (out / "common/buildings").mkdir(parents=True, exist_ok=True)
    write_text(out / "common/buildings/01_military.txt", MILITARY_BUILDINGS)
    write_text(out / "map/railways.txt", "")

    # Strategic regions (regions_1936.py)
    region_report: list[str] = list(military_report)
    owner_of = {q: st["owner"] for st in states for q in st["provinces"]}
    state_name = {q: state_names[st["id"]] for st in states for q in st["provinces"]}
    land_named = land_regions(sorted(owner_of), owner_of, state_name, graph, centroid,
                              {t: (REGISTRY[t][0], REGISTRY[t][2]) for t in tags}, region_report)
    sea_named, pockets = sea_regions(sorted(pid_of_sea.values()), graph, centroid, seas, shader_xy, region_report)
    land_regions_list = [[en, zh, list(provs)] for en, zh, provs in land_named]
    anchors = [(centroid[q][0], centroid[q][1], i) for i, (_, _, provs) in enumerate(land_regions_list) for q in provs]
    lakes = [n for n in range(1, total + 1) if kind[n] == "lake"]
    attached = attach_nearest(lakes + pockets, centroid, anchors)
    for q, i in attached.items():
        land_regions_list[i][2].append(q)
    regions = [(en, zh, sorted(provs)) for en, zh, provs in land_regions_list] + sea_named
    covered = Counter(q for _, _, provs in regions for q in provs)
    missing = [n for n in range(1, total + 1) if covered[n] != 1]
    if missing:
        detail = [(n, kind[n], covered[n], n in owner_of) for n in missing[:12]]
        sys.exit(f"provinces not in exactly one strategic region: {detail} ({len(missing)})")
    for region_id, (_, _, provs) in enumerate(regions, start=1):
        write_text(out / f"map/strategicregions/{region_id}-Region.txt",
                   f"strategic_region={{\n\tid={region_id}\n\tname=\"STRATEGICREGION_{region_id}\"\n"
                   f"\tprovinces={{ {' '.join(map(str, provs))} }}\n}}\n")
    region_report.append(f"sea regions: {len(sea_named)}; lakes and sea pockets attached to land regions: {len(attached)}")

    # Names: the registry's English and Chinese names; admin-1 names for states (public domain). State names have
    # no Chinese form (Natural Earth's admin-1 layer is used for its Latin names only), so both files repeat them.
    def zh_of(en: str) -> str:
        return chinese_state_name(en, base_zh, city_zh, country_zh, sea_zh) or en

    name_rows: list[tuple[str, str, str]] = [(f"STATE_{s['id']}", state_names[s["id"]], zh_of(state_names[s["id"]])) for s in states]
    for tag in tags:
        en_name, en_adj, zh_name = REGISTRY[tag][0], REGISTRY[tag][1], REGISTRY[tag][2]
        name_rows += [(tag, en_name, zh_name), (f"{tag}_DEF", en_name, zh_name), (f"{tag}_ADJ", en_adj, zh_name)]
    name_rows += [(f"STRATEGICREGION_{i}", r[0], r[1] if r[1] != r[0] else zh_of(r[0])) for i, r in enumerate(regions, start=1)]
    untranslated = sorted({row[1] for row in name_rows if row[0].startswith("STATE_") and row[1] == row[2]})
    write_localisation(out, "names", name_rows)
    place_rows = [(f"VICTORY_POINTS_{q}", en, zh) for q, (en, zh) in sorted(place_names.items())]
    write_localisation(out, "places", place_rows)

    # What the interface looks up for the content above: terrain, buildings, parties and the scenario
    terrain_keys = sorted(set(palette.TERRAIN_INDEX) | used_terrain | {"unknown"})
    ui_rows: list[tuple[str, str, str]] = table_rows({k: TERRAIN_TEXT.get(k) or (k.title(), k.title()) for k in terrain_keys})
    ui_rows += table_rows(BUILDING_TEXT) + table_rows(PARTY_TEXT)
    ui_rows += [(f"{tag}_{DEFAULT_PARTY}_party", DEFAULT_PARTY_TEXT[0], DEFAULT_PARTY_TEXT[1]) for tag in tags]
    ui_rows += table_rows(SELECTION_TEXT) + table_rows(BOOKMARK_TEXT)
    majors, minors = bookmark_tags(tags)
    civ = {t: sum(economy[s["id"]].civ for s in by_tag[t]) for t in tags}
    mil_factories = {t: sum(economy[s["id"]].mil for s in by_tag[t]) for t in tags}
    ui_rows += country_history_rows(majors + minors, {t: len(by_tag[t]) for t in tags}, civ, mil_factories)
    write_localisation(out, "ui", ui_rows)
    write_text(out / "common/bookmarks/open_map_1936.txt", bookmark_text(majors, minors))

    write_text(out / CREDITS_FILE, credits_text((OUT / "ohm-1936-credits.txt").read_text(encoding="utf-8")))

    zh_text = "".join(simplified(row[2]) for rows in (name_rows, place_rows, ui_rows) for row in rows)
    traditional = traditional_only(zh_text)
    renamed = sum(1 for s in states if state_names[s["id"]] != s["name"])
    homonyms = Counter(state_names.values())
    report = [
        f"provinces: {total} ({sum(1 for k in kind if k == 'land')} land, {sum(1 for k in kind if k == 'lake')} lake, "
        f"{len(sea_idx)} sea)",
        f"states: {len(states)} (split from mixed-owner states: {split_states})",
        f"countries: {len(tags)}",
        "owners by source: " + ", ".join(f"{k} {v}" for k, v in sorted(owner_sources.items())),
        f"strategic regions: {len(regions)} ({len(land_named)} land, {len(sea_named)} sea)",
        *region_report,
        f"supply nodes: {len(mil['nodes'])}",
        "largest countries by states: " + ", ".join(f"{t} {len(by_tag[t])}" for t in sorted(tags, key=lambda t: -len(by_tag[t]))[:25]),
        f"capitals further than {FAR_CAPITAL_PX} px from their 1936 point ({len(far_capitals)}): " + "; ".join(far_capitals),
        f"state names: {renamed} of {len(states)} differ from the generator's; by rule: "
        + ", ".join(f"{k} {v}" for k, v in sorted(name_rules.items()))
        + f"; names shared by states of different countries: {sum(1 for n in homonyms.values() if n > 1)}",
        f"state names with no Chinese form (shown in English): {len(untranslated)}" + (": " + "; ".join(untranslated[:40]) if untranslated else ""),
        f"victory-point places named: {len(place_rows)} of {len(mil['vp'])} provinces with points (the others hold no city)",
        f"terrains: {', '.join(terrain_keys)}",
        f"1936 bookmark: default {DEFAULT_COUNTRY}; major {', '.join(majors)}; minor {', '.join(minors)}",
        f"files normalised from CRLF to LF while copying the own rules pack: {normalised}",
        f"characters of the simp_chinese files that exist only in Traditional form (Big5 but not GB 2312): {len(traditional)}",
    ]
    write_text(OUT / "standalone-pack-report.txt", "\n".join(report) + "\n")
    print("\n".join(report))


if __name__ == "__main__":
    main()
