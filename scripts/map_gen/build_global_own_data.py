#!/usr/bin/env python3
"""Build target/map-proto/data-global-own from data-global + own-states.json + ohm-1936-owners.json.

Does NOT modify game-data/ or target/map-proto/data-global/.
Writes:
  - target/map-proto/data-global-own/
  - target/map-proto/out/own-data-report.txt
"""

from __future__ import annotations

import json
import re
import shutil
import time
from collections import Counter, defaultdict
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
PROTO = ROOT / "target" / "map-proto"
OUT = PROTO / "out"
SRC_DATA = PROTO / "data-global"
DST_DATA = PROTO / "data-global-own"

# Natural Earth adm0_a3 -> 1936 HoI4 country tag
A3_TO_1936_OWNER: dict[str, str] = {
    # Soviet Union
    "RUS": "SOV", "UKR": "SOV", "BLR": "SOV", "KAZ": "SOV", "UZB": "SOV",
    "TKM": "SOV", "KGZ": "SOV", "TJK": "SOV", "GEO": "SOV", "ARM": "SOV",
    "AZE": "SOV", "KAB": "SOV",
    # Yugoslavia
    "SRB": "YUG", "HRV": "YUG", "SVN": "YUG", "BIH": "YUG", "MKD": "YUG",
    "MNE": "YUG", "KOS": "YUG",
    # Czechoslovakia
    "CZE": "CZE", "SVK": "CZE",
    # Austria / Germany / Italy / France / Spain / Portugal / Benelux / Nordics / Baltics / Balkans
    "AUT": "AUS", "DEU": "GER", "ITA": "ITA", "SMR": "ITA", "VAT": "ITA",
    "FRA": "FRA", "MCO": "FRA", "AND": "FRA",
    "ESP": "SPR", "ESH": "SPR", "SAH": "SPR", "GNQ": "SPR",
    "PRT": "POR", "AGO": "POR", "MOZ": "POR", "GNB": "POR", "CPV": "POR",
    "STP": "POR", "TLS": "POR", "MAC": "POR",
    "BEL": "BEL", "COD": "BEL", "RWA": "BEL", "BDI": "BEL",
    "NLD": "HOL", "SUR": "HOL", "CUW": "HOL", "ABW": "HOL",
    "IDN": "INS", "ATC": "INS",
    "LUX": "LUX", "CHE": "SWI", "LIE": "SWI",
    "DNK": "DEN", "GRL": "DEN", "FRO": "DEN",
    "NOR": "NOR", "SWE": "SWE", "FIN": "FIN", "ALD": "FIN", "ISL": "ICE",
    "EST": "EST", "LVA": "LAT", "LTU": "LIT", "POL": "POL",
    "HUN": "HUN", "ROU": "ROM", "MDA": "ROM", "BGR": "BUL",
    "GRC": "GRE", "ALB": "ALB", "TUR": "TUR", "IRL": "IRE",
    # British Empire & Dominions & Mandates
    "GBR": "ENG", "IMN": "ENG", "JEY": "ENG", "GGY": "ENG", "GIB": "ENG",
    "MLT": "ENG", "CYP": "ENG", "CYN": "ENG", "ESB": "ENG", "HKG": "ENG",
    "LKA": "ENG", "MDV": "ENG", "SGP": "ENG", "BRN": "ENG", "NGA": "ENG",
    "GHA": "ENG", "KEN": "ENG", "UGA": "ENG", "TZA": "ENG", "ZMB": "ENG",
    "ZWE": "ENG", "MWI": "ENG", "SDN": "ENG", "SDS": "ENG", "SLE": "ENG",
    "GMB": "ENG", "BWA": "ENG", "EGY": "ENG", "PSE": "ENG", "ISR": "ENG",
    "PSX": "ENG", "JOR": "ENG", "KWT": "ENG", "BHR": "ENG", "QAT": "ENG",
    "ARE": "ENG", "GUY": "ENG", "BLZ": "ENG", "JAM": "ENG", "BHS": "ENG",
    "BMU": "ENG", "CYM": "ENG", "TCA": "ENG", "VGB": "ENG", "AIA": "ENG",
    "MSR": "ENG", "ATG": "ENG", "KNA": "ENG", "DMA": "ENG", "LCA": "ENG",
    "VCT": "ENG", "BRB": "ENG", "GRD": "ENG", "TTO": "ENG", "FLK": "ENG",
    "SGS": "ENG", "SHN": "ENG", "PCN": "ENG", "IOA": "ENG", "IOT": "ENG",
    "FJI": "ENG", "SLB": "ENG", "SOL": "ENG", "TUV": "ENG", "KIR": "ENG",
    "NRU": "AST", "BJN": "ENG", "SER": "ENG", "WSB": "ENG",
    "IND": "RAJ", "PAK": "RAJ", "BGD": "RAJ", "MMR": "RAJ", "KAS": "RAJ",
    "MYS": "MAL", "PGA": "MAL",
    "CAN": "CAN", "AUS": "AST", "CSI": "AST", "NFK": "AST",
    "NZL": "NZL", "NIU": "NZL", "COK": "NZL", "TON": "NZL", "WLF": "NZL",
    "ZAF": "SAF", "NAM": "SAF", "LSO": "SAF", "SWZ": "SAF",
    # French Empire & Mandates
    "DZA": "FRA", "TUN": "FRA", "MAR": "FRA", "SEN": "FRA", "MLI": "FRA",
    "NER": "FRA", "TCD": "FRA", "CAF": "FRA", "COG": "FRA", "GAB": "FRA",
    "CMR": "FRA", "BEN": "FRA", "TGO": "FRA", "CIV": "FRA", "BFA": "FRA",
    "GIN": "FRA", "MRT": "FRA", "MDG": "FRA", "COM": "FRA", "DJI": "FRA",
    "SYR": "FRA", "LBN": "FRA", "VNM": "FRA", "LAO": "FRA", "KHM": "FRA",
    "GUF": "FRA", "GLP": "FRA", "MTQ": "FRA", "BLM": "FRA", "MAF": "FRA",
    "SXM": "FRA", "SPM": "FRA", "REU": "FRA", "MYT": "FRA", "NCL": "FRA",
    "PYF": "FRA", "VUT": "FRA", "ATF": "FRA",
    # Italian Colonies
    "LBY": "ITA", "ERI": "ITA", "SOM": "ITA",
    # Japanese Empire
    "JPN": "JAP", "KOR": "JAP", "PRK": "JAP", "TWN": "JAP",
    "PLW": "JAP", "MNP": "JAP", "FSM": "JAP", "MHL": "JAP",
    # USA & Territories
    "USA": "USA", "PRI": "USA", "GUM": "USA", "VIR": "USA", "ASM": "USA",
    "UMI": "USA", "WSM": "USA", "PHL": "PHI", "SCR": "PHI",
    # Independent Asia / Middle East / Africa
    "AFG": "AFG", "IRN": "PER", "IRQ": "IRQ", "SAU": "SAU", "OMN": "OMA",
    "YEM": "YEM", "ETH": "ETH", "LBR": "LIB", "NPL": "NEP", "BTN": "BHU",
    "THA": "SIA", "MNG": "MON", "CHN": "CHI",
    # Americas
    "MEX": "MEX", "CLP": "MEX", "GTM": "GUA", "SLV": "ELS", "HND": "HON",
    "NIC": "NIC", "CRI": "COS", "PAN": "PAN", "CUB": "CUB", "USG": "CUB",
    "HTI": "HAI", "DOM": "DOM", "COL": "COL", "VEN": "VEN", "ECU": "ECU",
    "PER": "PRU", "BOL": "BOL", "BRA": "BRA", "PRY": "PAR", "URY": "URG",
    "ARG": "ARG", "CHL": "CHL", "SPI": "CHL",
}

# Local core tag when owned by a colonial metropole in 1936
A3_LOCAL_CORE: dict[str, str] = {
    "DZA": "ALG", "TUN": "TUN", "MAR": "MOR", "SYR": "SYR", "LBN": "LEB",
    "PSE": "PAL", "ISR": "PAL", "PSX": "PAL", "JOR": "JOR", "EGY": "EGY",
    "KWT": "KUW", "SDN": "SUD", "NGA": "NGA", "GHA": "GHA", "KEN": "KEN",
    "UGA": "UGA", "TZA": "TZN", "ZMB": "ZAM", "ZWE": "ZIM", "MWI": "MLW",
    "BWA": "BOT", "SLE": "SIE", "GMB": "GAM", "SEN": "SEN", "MLI": "MLI",
    "NER": "NGR", "TCD": "CHA", "CAF": "CAR", "COG": "RCG", "GAB": "GAB",
    "CMR": "CMR", "BEN": "DAH", "TGO": "TOG", "CIV": "IVO", "BFA": "VOL",
    "GIN": "GNA", "MRT": "MRT", "MDG": "MAD", "DJI": "DJI", "LBY": "LBA",
    "ERI": "ERI", "SOM": "SOM", "COD": "COG", "RWA": "RWA", "BDI": "BRD",
    "AGO": "ANG", "MOZ": "MZB", "GNB": "GNB", "MMR": "BRM", "LKA": "SRL",
    "VNM": "VIN", "LAO": "LAO", "KHM": "CAM", "KOR": "KOR", "PRK": "KOR",
    "TWN": "CHI", "NAM": "NMB", "LSO": "LES", "SWZ": "SWA", "YEM": "YEM",
    "HKG": "CHI", "MAC": "CHI", "CYP": "CYP", "MLT": "MLT",
}

STATE_CAT_SLOTS = {
    "wasteland": 0,
    "enclave": 0,
    "tiny_island": 0,
    "pastoral": 1,
    "rural": 2,
    "town": 4,
    "large_town": 5,
    "city": 6,
    "large_city": 8,
    "metropolis": 10,
    "megalopolis": 12,
}
SLOT_ORDER = [
    "wasteland", "pastoral", "rural", "town", "large_town",
    "city", "large_city", "metropolis", "megalopolis",
]

RESOURCES = ("oil", "aluminium", "rubber", "tungsten", "steel", "chromium")
STATE_BUILDINGS = (
    "arms_factory", "industrial_complex", "dockyard", "air_base",
    "anti_air_building", "radar_station", "synthetic_refinery",
    "fuel_silo", "rocket_site", "nuclear_reactor",
)

CHINA_WARLORD_TAGS = {"CHI", "PRC", "GXC", "YUN", "SHX", "XSM", "SIK", "MAN", "MEN", "TIB"}


def load_valid_tags(data_dir: Path) -> set[str]:
    tags: set[str] = set()
    for p in (data_dir / "common" / "country_tags").glob("*.txt"):
        for line in p.read_text(encoding="utf-8-sig", errors="replace").splitlines():
            line = line.split("#", 1)[0].strip()
            m = re.match(r"^([A-Z0-9]{3})\s*=", line)
            if m:
                tags.add(m.group(1))
    return tags


def load_coastal_provinces(data_dir: Path) -> set[int]:
    rgb_to_id: dict[tuple[int, int, int], int] = {}
    provs: dict[int, tuple[str, bool]] = {}
    with (data_dir / "map" / "definition.csv").open("r", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(";")
            if len(parts) < 8:
                continue
            pid = int(parts[0])
            rgb = (int(parts[1]), int(parts[2]), int(parts[3]))
            ptype = parts[4].strip()
            coastal_def = parts[5].strip().lower() == "true"
            rgb_to_id[rgb] = pid
            provs[pid] = (ptype, coastal_def)

    img = Image.open(data_dir / "map" / "provinces.bmp").convert("RGB")
    w, h = img.size
    raw = img.tobytes()
    grid = [rgb_to_id.get((raw[i * 3], raw[i * 3 + 1], raw[i * 3 + 2]), 0) for i in range(w * h)]

    coastal_bmp: set[int] = set()
    for y in range(h):
        off = y * w
        for x in range(w):
            p = grid[off + x]
            if p == 0:
                continue
            pt = provs.get(p, ("", False))[0]
            nx = (x + 1) % w
            q = grid[off + nx]
            if q != p and q != 0:
                qt = provs.get(q, ("", False))[0]
                if pt == "land" and qt == "sea":
                    coastal_bmp.add(p)
                elif qt == "land" and pt == "sea":
                    coastal_bmp.add(q)
            if y + 1 < h:
                q = grid[(y + 1) * w + x]
                if q != p and q != 0:
                    qt = provs.get(q, ("", False))[0]
                    if pt == "land" and qt == "sea":
                        coastal_bmp.add(p)
                    elif qt == "land" and pt == "sea":
                        coastal_bmp.add(q)

    return {pid for pid in coastal_bmp if provs.get(pid, ("", False))[1]}


def find_matching_brace(text: str, start_after_open: int) -> int:
    """Return index of the '}' matching an already-opened '{' at `start_after_open - 1`."""
    depth = 1
    pos = start_after_open
    n = len(text)
    while pos < n and depth > 0:
        ch = text[pos]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
        pos += 1
    return pos - 1


def parse_buildings_block(body: str) -> tuple[dict[str, int], list[tuple[int, str, int]]]:
    """Parse a state's `buildings = { ... }` body, handling nested blocks like `naval_headquarters`."""
    clean = re.sub(r"#[^\n]*", "", body)
    state_bldg: dict[str, int] = defaultdict(int)
    prov_bldg: list[tuple[int, str, int]] = []
    pos = 0
    n = len(clean)
    while pos < n:
        while pos < n and clean[pos].isspace():
            pos += 1
        if pos >= n:
            break
        m = re.match(r"(\w+)\s*=\s*", clean[pos:])
        if not m:
            pos += 1
            continue
        key = m.group(1)
        pos += m.end()
        if pos < n and clean[pos] == "{":
            end = find_matching_brace(clean, pos + 1)
            sub = clean[pos + 1 : end]
            pos = end + 1
            if key.isdigit():
                pid = int(key)
                p2 = 0
                ns = len(sub)
                while p2 < ns:
                    while p2 < ns and sub[p2].isspace():
                        p2 += 1
                    if p2 >= ns:
                        break
                    m2 = re.match(r"(\w+)\s*=\s*", sub[p2:])
                    if not m2:
                        p2 += 1
                        continue
                    bk = m2.group(1)
                    p2 += m2.end()
                    if p2 < ns and sub[p2] == "{":
                        end2 = find_matching_brace(sub, p2 + 1)
                        sub2 = sub[p2 + 1 : end2]
                        p2 = end2 + 1
                        ml = re.search(r"\blevel\s*=\s*(\d+)", sub2)
                        if ml:
                            prov_bldg.append((pid, bk, int(ml.group(1))))
                    else:
                        mv = re.match(r"(\d+)", sub[p2:])
                        if mv:
                            prov_bldg.append((pid, bk, int(mv.group(1))))
                            p2 += mv.end()
            else:
                ml = re.search(r"\blevel\s*=\s*(\d+)", sub)
                if ml:
                    state_bldg[key] += int(ml.group(1))
        else:
            mv = re.match(r"(\d+)", clean[pos:])
            if mv:
                state_bldg[key] += int(mv.group(1))
                pos += mv.end()
    return dict(state_bldg), prov_bldg


def parse_old_states(states_dir: Path) -> dict[int, dict]:
    old_states: dict[int, dict] = {}
    for p in sorted(states_dir.glob("*.txt")):
        txt = p.read_text(encoding="utf-8-sig", errors="replace")
        m_id = re.search(r"\bid\s*=\s*(\d+)", txt)
        if not m_id:
            continue
        sid = int(m_id.group(1))
        m_mp = re.search(r"\bmanpower\s*=\s*(\d+)", txt)
        manpower = int(m_mp.group(1)) if m_mp else 0
        m_cat = re.search(r"\bstate_category\s*=\s*(\w+)", txt)
        cat = m_cat.group(1) if m_cat else "rural"
        m_ls = re.search(r"\blocal_supplies\s*=\s*([0-9.]+)", txt)
        local_supplies = float(m_ls.group(1)) if m_ls else 0.0
        m_own = re.search(r"\bowner\s*=\s*([A-Z0-9]{3})", txt)
        owner = m_own.group(1) if m_own else ""
        cores = re.findall(r"\badd_core_of\s*=\s*([A-Z0-9]{3})", txt)
        dmz = bool(re.search(r"\bset_demilitarized_zone\s*=\s*yes", txt))

        m_prov = re.search(r"\bprovinces\s*=\s*\{([^}]*)\}", txt, re.S)
        provs = [int(x) for x in m_prov.group(1).split()] if m_prov else []

        resources: dict[str, int] = {}
        m_res = re.search(r"\bresources\s*=\s*\{([^}]*)\}", txt, re.S)
        if m_res:
            for rk, rv in re.findall(r"(\w+)\s*=\s*([0-9.]+)", m_res.group(1)):
                resources[rk] = int(float(rv))

        vps: list[tuple[int, int]] = []
        for m_vp in re.finditer(r"\bvictory_points\s*=\s*\{([^}]*)\}", txt, re.S):
            nums = [int(float(x)) for x in m_vp.group(1).split()]
            for i in range(0, len(nums) - 1, 2):
                vps.append((nums[i], nums[i + 1]))

        state_bldg: dict[str, int] = {}
        prov_bldg: list[tuple[int, str, int]] = []
        m_bldg = re.search(r"\bbuildings\s*=\s*\{", txt)
        if m_bldg:
            end = find_matching_brace(txt, m_bldg.end())
            body = txt[m_bldg.end() : end]
            state_bldg, prov_bldg = parse_buildings_block(body)

        old_states[sid] = {
            "id": sid,
            "manpower": manpower,
            "state_category": cat,
            "local_supplies": local_supplies,
            "owner": owner,
            "cores": cores,
            "dmz": dmz,
            "provinces": provs,
            "resources": resources,
            "vps": vps,
            "state_bldg": dict(state_bldg),
            "prov_bldg": prov_bldg,
        }
    return old_states


def hamilton_apportion(total: int, weights: list[tuple[int, float]]) -> dict[int, int]:
    """Apportion integer `total` across `(key, weight)` using largest-remainder rounding."""
    if total <= 0 or not weights:
        return {}
    w_sum = sum(w for _, w in weights)
    if w_sum <= 0:
        return {}
    exact = [(k, total * w / w_sum) for k, w in weights]
    floored = {k: int(v) for k, v in exact}
    rem = total - sum(floored.values())
    order = sorted(exact, key=lambda kv: (kv[1] - int(kv[1]), kv[0]), reverse=True)
    for k, _ in order[:rem]:
        floored[k] += 1
    return {k: v for k, v in floored.items() if v > 0}


def resolve_1936_owner_and_cores(
    state: dict,
    ohm_provs: dict[int, dict],
    valid_tags: set[str],
    old_states: dict[int, dict],
    dg_to_old: dict[int, int],
    idx_to_dg: dict[int, int],
) -> tuple[str, list[str], bool]:
    a3 = state["a3"]
    name = state["name"]
    provs = state["provinces"]

    ohm_votes: Counter[str] = Counter()
    dg_votes: Counter[str] = Counter()
    for idx in provs:
        op = ohm_provs[idx]
        if op.get("ohm_tag"):
            ohm_votes[op["ohm_tag"]] += 1
        if op.get("data_global_owner"):
            dg_votes[op["data_global_owner"]] += 1

    top_ohm = ohm_votes.most_common(1)[0][0] if ohm_votes else None
    top_dg = dg_votes.most_common(1)[0][0] if dg_votes else None

    owner = A3_TO_1936_OWNER.get(a3)

    # Sub-national 1936 historical overrides
    if a3 == "ISL6":
        owner = top_ohm if (top_ohm and top_ohm in valid_tags) else top_dg
    elif a3 == "CAN" and "Newfoundland" in name:
        owner = "ENG"
    elif a3 == "RUS" and "Kaliningrad" in name:
        owner = "GER"
    elif a3 == "RUS" and ("Tuva" in name or "Tyva" in name):
        owner = "TAN"
    elif a3 == "POL":
        if top_ohm == "DNZ":
            owner = "DNZ"
        elif top_dg == "GER":
            owner = "GER"
        else:
            owner = "POL"
    elif a3 in ("BLR", "UKR", "LTU"):
        if top_dg == "POL":
            owner = "POL"
        elif top_dg == "CZE" or top_ohm == "CZE":
            owner = "CZE"
        elif top_dg == "ROM" or top_ohm == "ROM":
            owner = "ROM"
    elif a3 == "CHN":
        if top_ohm == "TIB" and ("Xizang" in name or "Tibet" in name):
            owner = "TIB"
        elif top_dg in CHINA_WARLORD_TAGS:
            owner = top_dg
        else:
            owner = "CHI"
    elif a3 == "MAR" and top_dg == "SPR":
        owner = "SPR"
    elif a3 == "YEM" and top_dg == "ENG":
        owner = "ENG"
    elif a3 == "FIN" and top_dg == "SOV":
        owner = "SOV"
    elif a3 == "NOR" and "Jan Mayen" in name:
        owner = "NOR"

    if not owner or owner not in valid_tags:
        owner = top_dg if (top_dg and top_dg in valid_tags) else "ENG"

    # Cores
    cores: list[str] = []
    local_core = A3_LOCAL_CORE.get(a3)
    if local_core and local_core in valid_tags and local_core != owner:
        cores.append(local_core)
    elif owner == "SOV" and a3 in ("UKR", "BLR", "GEO", "ARM", "AZE", "KAZ", "UZB", "TKM", "KGZ", "TJK"):
        cores.append("SOV")
        ssr = {"TKM": "TMS", "KGZ": "KYR", "TJK": "TAJ"}.get(a3, a3)
        if ssr in valid_tags:
            cores.append(ssr)
    else:
        cores.append(owner)

    # Check DMZ (Rhineland)
    dmz = False
    if owner == "GER":
        for idx in provs:
            oid = dg_to_old.get(idx_to_dg[idx])
            if oid and old_states[oid]["dmz"]:
                dmz = True
                break

    return owner, cores, dmz


def sanitize_comment(s: str) -> str:
    return re.sub(r"[^\x20-\x7E]", "", s).strip() or "State"


def remap_text_state_ids(
    text: str,
    primary: dict[int, int],
    multi: dict[int, list[int]],
    is_history_country: bool = False,
    country_default_cap: int | None = None,
    owned_by_tag: set[int] | None = None,
) -> tuple[str, int]:
    """Remap state IDs in Paradox script text safely."""
    changes = 0

    def _map_single(old_id: int) -> int:
        return primary.get(old_id, old_id)

    # 1. Single-value state keys
    single_pat = re.compile(
        r"\b(state|is_in_state|capital)\s*=\s*(\d+)"
    )

    def _repl_single(m: re.Match) -> str:
        nonlocal changes
        key, num_s = m.group(1), m.group(2)
        old_id = int(num_s)
        if key == "capital" and is_history_country:
            new_id = _map_single(old_id)
            if owned_by_tag and new_id not in owned_by_tag and country_default_cap is not None:
                new_id = country_default_cap
            if new_id != old_id:
                changes += 1
            return f"{key} = {new_id}"
        if 1 <= old_id <= 1081:
            new_id = _map_single(old_id)
            if new_id != old_id:
                changes += 1
            return f"{key} = {new_id}"
        return m.group(0)

    text = single_pat.sub(_repl_single, text)

    # 2. Territorial / effect keys (use primary or multi; for predicates/effects, single line stays single)
    effect_pat = re.compile(
        r"\b(controls_state|owns_state|has_full_control_of_state|transfer_state|"
        r"set_state_owner|set_state_controller|add_state_core|remove_state_core|"
        r"add_state_claim|remove_state_claim|add_extra_state_shared_building_slots)\s*=\s*(\d+)"
    )

    def _repl_effect(m: re.Match) -> str:
        nonlocal changes
        key, num_s = m.group(1), m.group(2)
        old_id = int(num_s)
        if 1 <= old_id <= 1081:
            new_id = _map_single(old_id)
            if new_id != old_id:
                changes += 1
            return f"{key} = {new_id}"
        return m.group(0)

    text = effect_pat.sub(_repl_effect, text)

    # 3. Context-filtered `N = {` state scope blocks
    state_scope_keys = (
        "manpower", "state_category", "add_building_construction",
        "set_demilitarized_zone", "add_core_of", "remove_core_of",
        "set_state_flag", "has_state_flag", "add_claim_by",
        "is_controlled_by", "is_owned_by", "add_extra_state_shared_building_slots",
    )
    scope_pat = re.compile(r"(^[ \t]*)(\d+)([ \t]*=[ \t]*\{)", re.MULTILINE)
    out_parts: list[str] = []
    last = 0
    for m in scope_pat.finditer(text):
        old_id = int(m.group(2))
        if not (1 <= old_id <= 1081):
            continue
        # Peek inside block up to matching '}' (capped at 1500 chars)
        start = m.end()
        depth = 1
        pos = start
        limit = min(len(text), start + 1500)
        while pos < limit and depth > 0:
            ch = text[pos]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
            pos += 1
        snippet = text[start:pos]
        if any(k in snippet for k in state_scope_keys):
            new_id = _map_single(old_id)
            if new_id != old_id:
                out_parts.append(text[last : m.start()])
                out_parts.append(f"{m.group(1)}{new_id}{m.group(3)}")
                last = m.end()
                changes += 1
    if last > 0:
        out_parts.append(text[last:])
        text = "".join(out_parts)

    return text, changes


def choose_air_wing_state(
    old_id: int,
    block_owner: str,
    old_to_new_weights: dict[int, list[tuple[int, float]]],
    new_owner: dict[int, str],
    new_bldg: dict[int, Counter[str]],
    primary: dict[int, int],
) -> int:
    """Pick the best new state ID for an `air_wings` state entry."""
    weights = sorted(old_to_new_weights.get(old_id, []), key=lambda x: (-x[1], x[0]))
    if not weights:
        return primary.get(old_id, old_id)
    # 1. Same owner AND already has air_base
    if block_owner:
        for nid, _ in weights:
            if new_owner.get(nid) == block_owner and new_bldg[nid]["air_base"] > 0:
                return nid
    # 2. Same owner (air_base will be ensured if original state had one)
    if block_owner:
        for nid, _ in weights:
            if new_owner.get(nid) == block_owner:
                return nid
    # 3. Any overlapping state with air_base
    for nid, _ in weights:
        if new_bldg[nid]["air_base"] > 0:
            return nid
    return weights[0][0]


def remap_air_wings_text(
    text: str,
    default_tag: str,
    old_to_new_weights: dict[int, list[tuple[int, float]]],
    new_owner: dict[int, str],
    new_bldg: dict[int, Counter[str]],
    primary: dict[int, int],
) -> tuple[str, int, list[tuple[int, int]]]:
    """Remap `<state_id> = { ... }` keys inside `air_wings = { ... }` blocks."""
    changes = 0
    mappings: list[tuple[int, int]] = []
    out_parts: list[str] = []
    last = 0

    for m_aw in re.finditer(r"\bair_wings\s*=\s*\{", text):
        aw_start = m_aw.end()
        aw_end = find_matching_brace(text, aw_start)
        body = text[aw_start:aw_end]

        b_parts: list[str] = []
        b_last = 0
        pos = 0
        n = len(body)
        depth = 0
        while pos < n:
            ch = body[pos]
            if ch == "#":
                nl = body.find("\n", pos)
                pos = n if nl == -1 else nl + 1
                continue
            if ch == '"':
                end_q = body.find('"', pos + 1)
                pos = n if end_q == -1 else end_q + 1
                continue
            if ch == "{":
                depth += 1
                pos += 1
                continue
            if ch == "}":
                depth -= 1
                pos += 1
                continue
            if depth == 0:
                km = re.match(r"(\d+)([ \t]*=[ \t]*\{)", body[pos:])
                if km:
                    old_id = int(km.group(1))
                    sub_open = pos + km.end()
                    sub_end = find_matching_brace(body, sub_open)
                    sub_body = body[sub_open:sub_end]
                    om = re.search(r'\bowner\s*=\s*"?([A-Z0-9]{3})"?', sub_body)
                    block_owner = om.group(1) if om else default_tag
                    new_id = choose_air_wing_state(
                        old_id, block_owner, old_to_new_weights, new_owner, new_bldg, primary
                    )
                    mappings.append((old_id, new_id))
                    if new_id != old_id:
                        b_parts.append(body[b_last:pos])
                        b_parts.append(f"{new_id}{km.group(2)}")
                        b_last = pos + km.end()
                        changes += 1
                    pos = sub_end + 1
                    continue
            pos += 1

        if b_last > 0:
            b_parts.append(body[b_last:])
            out_parts.append(text[last:aw_start])
            out_parts.append("".join(b_parts))
            last = aw_end

    if last > 0:
        out_parts.append(text[last:])
        text = "".join(out_parts)

    return text, changes, mappings


def main() -> None:
    t0 = time.perf_counter()

    # 1. Load inputs
    own_data = json.loads((OUT / "own-states.json").read_text(encoding="utf-8"))
    own_states: list[dict] = own_data["states"]
    ohm_data = json.loads((OUT / "ohm-1936-owners.json").read_text(encoding="utf-8"))
    ohm_provs = {p["idx"]: p for p in ohm_data["provinces"]}
    idx_to_dg = {p["idx"]: p["data_global_id"] for p in ohm_data["provinces"]}

    gs2 = json.loads((OUT / "global-stage2.json").read_text(encoding="utf-8"))
    gs2_provs = gs2["provinces"]
    if isinstance(gs2_provs, list):
        idx_to_px = {p["idx"]: max(1, int(p["px"])) for p in gs2_provs}
    else:
        idx_to_px = {int(k): max(1, int(v["px"])) for k, v in gs2_provs.items()}

    valid_tags = load_valid_tags(SRC_DATA)
    coastal_provs = load_coastal_provinces(SRC_DATA)
    old_states = parse_old_states(SRC_DATA / "history" / "states")

    # 2. Build province & pixel overlap maps
    dg_to_new: dict[int, int] = {}
    new_coastal_provs: dict[int, list[int]] = {}
    for s in own_states:
        nid = s["id"]
        c_list = []
        for idx in s["provinces"]:
            dg = idx_to_dg[idx]
            dg_to_new[dg] = nid
            if dg in coastal_provs:
                c_list.append(dg)
        new_coastal_provs[nid] = sorted(c_list)

    dg_to_old: dict[int, int] = {}
    old_total_px: Counter[int] = Counter()
    overlap_px: dict[tuple[int, int], int] = Counter()
    dg_to_idx = {v: k for k, v in idx_to_dg.items()}

    for oid, os_d in old_states.items():
        for dg in os_d["provinces"]:
            dg_to_old[dg] = oid
            px = idx_to_px.get(dg_to_idx[dg], 1)
            old_total_px[oid] += px
            nid = dg_to_new[dg]
            overlap_px[(oid, nid)] += px

    primary_map: dict[int, int] = {}
    multi_map: dict[int, list[int]] = {}
    old_to_new_weights: dict[int, list[tuple[int, float]]] = defaultdict(list)

    for (oid, nid), px in overlap_px.items():
        old_to_new_weights[oid].append((nid, float(px)))

    for oid in old_states:
        weights = sorted(old_to_new_weights[oid], key=lambda x: (-x[1], x[0]))
        prim = weights[0][0]
        primary_map[oid] = prim
        tot = max(1, old_total_px[oid])
        m_list = [nid for nid, w in weights if w / tot >= 0.25]
        if prim not in m_list:
            m_list.insert(0, prim)
        multi_map[oid] = sorted(set(m_list))

    # 3. Apportion resources, buildings, manpower, VPs, naval_bases, supply_nodes
    new_resources: dict[int, Counter[str]] = defaultdict(Counter)
    new_bldg: dict[int, Counter[str]] = defaultdict(Counter)
    new_manpower: Counter[int] = Counter()
    new_infra_num: dict[int, float] = defaultdict(float)
    new_infra_den: dict[int, float] = defaultdict(float)
    new_local_supplies: dict[int, float] = defaultdict(float)
    new_vps: dict[int, list[tuple[int, int]]] = defaultdict(list)
    new_prov_bldg: dict[int, dict[int, Counter[str]]] = defaultdict(lambda: defaultdict(Counter))

    for oid, os_d in old_states.items():
        weights = old_to_new_weights[oid]
        # Manpower
        for nid, val in hamilton_apportion(os_d["manpower"], weights).items():
            new_manpower[nid] += val
        # Resources
        for rk, rv in os_d["resources"].items():
            for nid, val in hamilton_apportion(rv, weights).items():
                new_resources[nid][rk] += val
        # State buildings
        for bk in STATE_BUILDINGS:
            bv = os_d["state_bldg"].get(bk, 0)
            if bv > 0:
                for nid, val in hamilton_apportion(bv, weights).items():
                    new_bldg[nid][bk] += val
        # Infrastructure & local_supplies (weighted average)
        infra = os_d["state_bldg"].get("infrastructure", 1)
        ls = os_d["local_supplies"]
        for nid, w in weights:
            new_infra_num[nid] += infra * w
            new_infra_den[nid] += w
            new_local_supplies[nid] += ls * (w / max(1, old_total_px[oid]))
        # VPs
        for dg_p, vp_val in os_d["vps"]:
            nid = dg_to_new.get(dg_p)
            if nid:
                new_vps[nid].append((dg_p, vp_val))
        # Province buildings (naval_base, supply_node, etc.)
        for dg_p, bk, bv in os_d["prov_bldg"]:
            nid = dg_to_new.get(dg_p)
            if not nid:
                continue
            if bk == "naval_base":
                if dg_p in coastal_provs:
                    new_prov_bldg[nid][dg_p][bk] = max(new_prov_bldg[nid][dg_p][bk], bv)
                elif new_coastal_provs[nid]:
                    target_p = new_coastal_provs[nid][0]
                    new_prov_bldg[nid][target_p][bk] = max(new_prov_bldg[nid][target_p][bk], bv)
            else:
                new_prov_bldg[nid][dg_p][bk] = max(new_prov_bldg[nid][dg_p][bk], bv)

    # Best overlapping old_state for each new_state (for state_category)
    new_best_old: dict[int, tuple[int, int]] = {}
    for (oid, nid), px in overlap_px.items():
        if nid not in new_best_old or px > new_best_old[nid][1]:
            new_best_old[nid] = (oid, px)

    # 4. Copy base data-global -> data-global-own
    if DST_DATA.exists():
        shutil.rmtree(DST_DATA)
    shutil.copytree(SRC_DATA, DST_DATA)

    dst_states_dir = DST_DATA / "history" / "states"
    for f in dst_states_dir.glob("*.txt"):
        f.unlink()

    # 4b. Pre-resolve 1936 owner/cores/dmz so air_wings remapping can match owners
    #     and ensure target air_wings states have air_base >= 1 before writing states.
    resolved_states: dict[int, tuple[str, list[str], bool]] = {}
    new_owner: dict[int, str] = {}
    for s in own_states:
        nid = s["id"]
        owner, cores, dmz = resolve_1936_owner_and_cores(
            s, ohm_provs, valid_tags, old_states, dg_to_old, idx_to_dg
        )
        resolved_states[nid] = (owner, cores, dmz)
        new_owner[nid] = owner

    air_wings_airbases_added = 0
    src_units_dir = SRC_DATA / "history" / "units"
    if src_units_dir.exists():
        for p in src_units_dir.rglob("*.txt"):
            txt = p.read_text(encoding="utf-8-sig", errors="replace")
            if "air_wings" not in txt:
                continue
            tm = re.match(r"^([A-Z0-9]{3})_", p.name)
            default_tag = tm.group(1) if tm else ""
            _, _, mappings = remap_air_wings_text(
                txt, default_tag, old_to_new_weights, new_owner, new_bldg, primary_map
            )
            for old_id, new_id in mappings:
                had_ab = old_states.get(old_id, {}).get("state_bldg", {}).get("air_base", 0) > 0
                if had_ab and new_bldg[new_id]["air_base"] == 0:
                    new_bldg[new_id]["air_base"] = 1
                    air_wings_airbases_added += 1

    # 5. Write 1,246 new state files
    owner_counts: Counter[str] = Counter()
    owner_states: dict[str, list[tuple[int, int]]] = defaultdict(list)
    total_naval_bases = 0

    for s in own_states:
        nid = s["id"]
        owner, cores, dmz = resolved_states[nid]
        owner_counts[owner] += 1
        mp = new_manpower.get(nid, 0) or s.get("manpower", 1000)
        owner_states[owner].append((nid, mp))

        best_oid = new_best_old[nid][0]
        cat = old_states[best_oid]["state_category"]
        if cat not in STATE_CAT_SLOTS:
            cat = "rural"
        shared_used = (
            new_bldg[nid]["industrial_complex"]
            + new_bldg[nid]["arms_factory"]
            + new_bldg[nid]["dockyard"]
        )
        if STATE_CAT_SLOTS[cat] < shared_used:
            for cand in SLOT_ORDER:
                if STATE_CAT_SLOTS[cand] >= shared_used:
                    cat = cand
                    break
            else:
                cat = "megalopolis"

        infra = max(1, min(5, round(new_infra_num[nid] / max(1.0, new_infra_den[nid]))))
        ls = round(new_local_supplies[nid], 1)
        dg_provs = [idx_to_dg[idx] for idx in s["provinces"]]

        lines = [
            "state={",
            f"\tid={nid}",
            f'\tname="STATE_{nid}" # {sanitize_comment(s["a3"] + " - " + s["name"])}',
            f"\tmanpower = {mp}",
            f"\tstate_category = {cat}",
        ]
        if new_resources[nid]:
            lines.append("\tresources={")
            for rk in RESOURCES:
                if new_resources[nid][rk] > 0:
                    lines.append(f"\t\t{rk}={new_resources[nid][rk]}")
            lines.append("\t}")
        lines.append("\thistory={")
        lines.append(f"\t\towner = {owner}")
        if dmz:
            lines.append("\t\tset_demilitarized_zone = yes")
        for vp_p, vp_v in sorted(new_vps[nid]):
            lines.append(f"\t\tvictory_points = {{ {vp_p} {vp_v} }}")
        lines.append("\t\tbuildings = {")
        lines.append(f"\t\t\tinfrastructure = {infra}")
        for bk in STATE_BUILDINGS:
            if new_bldg[nid][bk] > 0:
                lines.append(f"\t\t\t{bk} = {new_bldg[nid][bk]}")
        for p_id in sorted(new_prov_bldg[nid]):
            lines.append(f"\t\t\t{p_id} = {{")
            for bk, bv in sorted(new_prov_bldg[nid][p_id].items()):
                lines.append(f"\t\t\t\t{bk} = {bv}")
                if bk == "naval_base":
                    total_naval_bases += 1
            lines.append("\t\t\t}")
        lines.append("\t\t}")
        for c in cores:
            lines.append(f"\t\tadd_core_of = {c}")
        lines.append("\t}")
        lines.append("\tprovinces={")
        lines.append("\t\t" + " ".join(str(p) for p in dg_provs))
        lines.append("\t}")
        lines.append(f"\tlocal_supplies={ls}")
        lines.append("}")

        fname = f"{nid}-{re.sub(r'[^A-Za-z0-9_-]', '_', s['a3'])}.txt"
        (dst_states_dir / fname).write_text("\n".join(lines) + "\n", encoding="utf-8")

    # Best default capital per tag (highest manpower owned state)
    tag_default_cap = {
        tag: max(st_list, key=lambda x: (x[1], -x[0]))[0]
        for tag, st_list in owner_states.items()
    }
    tag_owned_set = {tag: {nid for nid, _ in st_list} for tag, st_list in owner_states.items()}

    # 6. Remap map/buildings.txt (cap per-(state, building_type) multiplicity to original max)
    bldg_path = DST_DATA / "map" / "buildings.txt"
    orig_bldg_lines = bldg_path.read_text(encoding="utf-8-sig", errors="replace").splitlines()
    orig_state_type_counts: dict[tuple[str, str], int] = Counter()
    for line in orig_bldg_lines:
        parts = line.split(";")
        if len(parts) >= 7 and parts[0].strip().isdigit():
            orig_state_type_counts[(parts[0].strip(), parts[1].strip())] += 1
    max_per_state_type: dict[str, int] = defaultdict(int)
    for (_, bt), cnt in orig_state_type_counts.items():
        if cnt > max_per_state_type[bt]:
            max_per_state_type[bt] = cnt

    bldg_lines_out: list[str] = []
    seen_state_type: dict[tuple[int, str], int] = Counter()
    bldg_remapped = 0
    bldg_dropped = 0
    for line in orig_bldg_lines:
        parts = line.split(";")
        if len(parts) >= 7 and parts[0].strip().isdigit():
            old_sid = int(parts[0].strip())
            bt = parts[1].strip()
            prov_id = int(parts[6].strip()) if parts[6].strip().isdigit() else 0
            new_sid = dg_to_new.get(prov_id) or primary_map.get(old_sid, old_sid)
            cap = max_per_state_type.get(bt, 999)
            if seen_state_type[(new_sid, bt)] >= cap:
                bldg_dropped += 1
                continue
            seen_state_type[(new_sid, bt)] += 1
            if new_sid != old_sid:
                bldg_remapped += 1
            parts[0] = str(new_sid)
            bldg_lines_out.append(";".join(parts))
        else:
            bldg_lines_out.append(line)
    bldg_path.write_text("\n".join(bldg_lines_out) + "\n", encoding="utf-8")

    # 7. Remap map/supplyareas/*.txt
    sa_remapped = 0
    for sa_file in (DST_DATA / "map" / "supplyareas").glob("*.txt"):
        txt = sa_file.read_text(encoding="utf-8-sig", errors="replace")
        def _repl_sa(m: re.Match) -> str:
            nonlocal sa_remapped
            ids = [int(x) for x in m.group(1).split() if x.isdigit()]
            out_ids: list[int] = []
            seen: set[int] = set()
            for oid in ids:
                for nid in multi_map.get(oid, [oid]):
                    if nid not in seen:
                        seen.add(nid)
                        out_ids.append(nid)
            sa_remapped += len(ids)
            return "states={\n\t\t" + " ".join(str(x) for x in out_ids) + "\n\t}"
        new_txt = re.sub(r"states\s*=\s*\{([^}]*)\}", _repl_sa, txt, flags=re.S)
        sa_file.write_text(new_txt, encoding="utf-8")

    # 8. Remap common/, events/, history/ (excluding history/states)
    script_files_changed = 0
    script_hits_changed = 0
    for sub in ("common", "events", "history"):
        sub_dir = DST_DATA / sub
        if not sub_dir.exists():
            continue
        for p in sub_dir.rglob("*.txt"):
            if p.parent == dst_states_dir:
                continue
            txt = p.read_text(encoding="utf-8-sig", errors="replace")
            is_hc = p.parent.name == "countries" and p.parent.parent.name == "history"
            tag = p.name.split(" - ")[0].strip() if is_hc else ""
            new_txt, ch = remap_text_state_ids(
                txt,
                primary_map,
                multi_map,
                is_history_country=is_hc,
                country_default_cap=tag_default_cap.get(tag),
                owned_by_tag=tag_owned_set.get(tag),
            )
            if p.parent.name == "units" and "air_wings" in new_txt:
                tm = re.match(r"^([A-Z0-9]{3})_", p.name)
                default_tag = tm.group(1) if tm else ""
                new_txt, aw_ch, _ = remap_air_wings_text(
                    new_txt, default_tag, old_to_new_weights, new_owner, new_bldg, primary_map
                )
                ch += aw_ch
            if ch > 0:
                p.write_text(new_txt, encoding="utf-8")
                script_files_changed += 1
                script_hits_changed += ch

    # 9. Update state_names_l_english.yml
    eng_yml = DST_DATA / "localisation" / "english" / "state_names_l_english.yml"
    if eng_yml.exists():
        yml_lines = ["l_english:"]
        for s in own_states:
            nid = s["id"]
            sname = s["name"].replace('"', "'")
            yml_lines.append(f' STATE_{nid}:0 "{sname}"')
        eng_yml.write_text("\n".join(yml_lines) + "\n", encoding="utf-8-sig")

    elapsed = time.perf_counter() - t0

    # 10. Verification & Report
    old_mp = sum(o["manpower"] for o in old_states.values())
    new_mp_sum = sum(new_manpower.values())
    old_civ = sum(o["state_bldg"].get("industrial_complex", 0) for o in old_states.values())
    new_civ = sum(new_bldg[s["id"]]["industrial_complex"] for s in own_states)
    old_mil = sum(o["state_bldg"].get("arms_factory", 0) for o in old_states.values())
    new_mil = sum(new_bldg[s["id"]]["arms_factory"] for s in own_states)
    old_dock = sum(o["state_bldg"].get("dockyard", 0) for o in old_states.values())
    new_dock = sum(new_bldg[s["id"]]["dockyard"] for s in own_states)

    report = [
        "=== build_global_own_data.py Report ===",
        f"Elapsed: {elapsed:.2f}s",
        f"Source: {SRC_DATA}",
        f"Output: {DST_DATA}",
        f"Own states generated: {len(own_states)} (1..{len(own_states)})",
        f"Distinct 1936 owner tags: {len(owner_counts)}",
        f"Top 15 owners: {owner_counts.most_common(15)}",
        f"Manpower balance: old={old_mp:,} -> new={new_mp_sum:,}",
        f"Civilian factories: old={old_civ} -> new={new_civ}",
        f"Military factories: old={old_mil} -> new={new_mil}",
        f"Dockyards: old={old_dock} -> new={new_dock}",
        f"Coastal naval_base provinces placed: {total_naval_bases}",
        f"map/buildings.txt lines remapped: {bldg_remapped}",
        f"map/supplyareas IDs remapped: {sa_remapped}",
        f"Air_wings fallback air_bases ensured: {air_wings_airbases_added}",
        f"Script files updated (common/events/history): {script_files_changed} ({script_hits_changed} ID hits)",
    ]
    report_txt = "\n".join(report) + "\n"
    (OUT / "own-data-report.txt").write_text(report_txt, encoding="utf-8")
    print(report_txt)


if __name__ == "__main__":
    main()
