"""Our own 1936 starting industry for the standalone pack: factories, dockyards and state categories.

Every number is our own rule, tuned only to the order of magnitude of a plausible world (about 1,100 factories),
never to the per-country or per-state values of any game. The shares of the large economies are rounded
published estimates of world manufacturing output around 1938 (Bairoch 1982); the others are our own estimates,
marked in `data/industry_1936.csv`, to be replaced by the League of Nations tables when they are digitised.

* A country gets WORLD_FACTORIES * sqrt(share) / sum(sqrt(share)) factories, at least 3 (the square root keeps the
  United States from taking a third of the world). Its military fraction comes from the same table.
* Inside a country the factories go to its home states (no folded colony, see HOME_A3) in proportion to urban
  population plus a tenth of the manpower, at most STATE_CAP per state, by largest remainder.
* Dockyards: a fifth of the country's factories, if it has a naval base of level 4 or more (one if it has level 3
  and at least 6 factories), in the states holding the most port levels, at most 6 per state.
* State category (the engine's fixed names): by the largest city, and never fewer slots than the buildings need
  plus one.
"""
from __future__ import annotations

import csv
import math
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path

DATA = Path(__file__).resolve().parent / "data/industry_1936.csv"

WORLD_FACTORIES = 1100
MIN_COUNTRY_FACTORIES = 3
STATE_CAP = 14
DOCKYARD_FRACTION = 0.2
DOCKYARD_STATE_CAP = 6
MANPOWER_WEIGHT = 0.1
# Present-day countries that were home territory of a tag that held colonies in 1936. Tags not listed have no colony.
HOME_A3 = {
    "ENG": {"GBR", "GGY", "JEY", "IMN"}, "FRA": {"FRA"}, "POR": {"PRT"}, "USA": {"USA"}, "AST": {"AUS"},
    "NLD": {"NLD"}, "BEL": {"BEL"}, "ITA": {"ITA"}, "ESP": {"ESP"}, "DEN": {"DNK"}, "ZAF": {"ZAF"}, "NZL": {"NZL"},
    "JAP": {"JPN", "KOR", "PRK", "TWN"},
}
# (slots, name) of the engine's state categories; the thresholds below are our own.
CATEGORIES = ((1, "pastoral"), (2, "rural"), (3, "large_island"), (4, "town"), (5, "large_town"), (6, "city"),
              (8, "large_city"), (10, "metropolis"), (12, "megalopolis"))
CITY_CATEGORY = ((2_500_000, "megalopolis"), (1_200_000, "metropolis"), (600_000, "large_city"), (250_000, "city"),
                 (100_000, "large_town"), (30_000, "town"), (5_000, "rural"))
SLOTS = {name: slots for slots, name in CATEGORIES}


@dataclass
class Plan:
    civ: int = 0
    mil: int = 0
    dock: int = 0
    category: str = ""


def load_table() -> dict[str, tuple[float, float]]:
    with DATA.open(encoding="utf-8", newline="") as f:
        return {r["tag"]: (float(r["share"]), float(r["military"])) for r in csv.DictReader(f)}


def allocate(total: int, weights: dict[int, float], caps: dict[int, int]) -> dict[int, int]:
    """Largest-remainder apportionment of `total` over `weights`, no key above its cap, deterministic."""
    out = {k: 0 for k in weights}
    free = {k: w for k, w in weights.items() if w > 0 and caps.get(k, 0) > 0}
    remaining = total
    while remaining > 0 and free:
        weight_sum = sum(free.values())
        quotas = {k: remaining * w / weight_sum for k, w in free.items()}
        given = 0
        for k in sorted(free):
            take = min(int(quotas[k]), caps[k] - out[k])
            out[k] += take
            given += take
        remaining -= given
        if remaining > 0:
            for k in sorted(free, key=lambda k: (-(quotas[k] - int(quotas[k])), k)):
                if remaining == 0:
                    break
                if out[k] < caps[k]:
                    out[k] += 1
                    remaining -= 1
        free = {k: w for k, w in free.items() if out[k] < caps[k]}
    return out


def category_for(top_city: int, used: int) -> str:
    named = next((name for floor, name in CITY_CATEGORY if top_city >= floor), "pastoral")
    for slots, name in CATEGORIES:
        if slots >= used + 1 and slots >= SLOTS[named]:
            return name
    return "megalopolis"


def build(states: list[dict], city_pop: dict[int, int], ports: dict[int, int], report: list[str]) -> dict[int, Plan]:
    """state id -> its starting industry. A state dict needs id, owner, provinces, manpower and a3."""
    table = load_table()
    default = table["DEFAULT"]
    by_tag: dict[str, list[dict]] = defaultdict(list)
    for st in states:
        by_tag[st["owner"]].append(st)
    root = {t: math.sqrt(table.get(t, default)[0]) for t in by_tag}
    total_root = sum(root.values())
    urban = {st["id"]: sum(city_pop.get(q, 0) for q in st["provinces"]) for st in states}
    top_city = {st["id"]: max((city_pop.get(q, 0) for q in st["provinces"]), default=0) for st in states}
    plan = {st["id"]: Plan() for st in states}
    world_mil = world_civ = world_dock = colonial_skipped = 0
    for tag, sts in sorted(by_tag.items()):
        share, military = table.get(tag, default)
        count = max(MIN_COUNTRY_FACTORIES, round(WORLD_FACTORIES * root[tag] / total_root))
        home = [st for st in sts if tag not in HOME_A3 or st["a3"] in HOME_A3[tag]] or sts
        colonial_skipped += len(sts) - len(home)
        weights = {st["id"]: urban[st["id"]] + MANPOWER_WEIGHT * st["manpower"] for st in home}
        placed = allocate(count, weights, {k: STATE_CAP for k in weights})
        mil_total = round(count * military)
        mil_left = allocate(mil_total, {k: float(n) for k, n in placed.items()}, placed)
        for k, n in placed.items():
            plan[k].mil = mil_left[k]
            plan[k].civ = n - mil_left[k]
        # dockyards
        best = max((ports.get(q, 0) for st in sts for q in st["provinces"]), default=0)
        dock_total = round(DOCKYARD_FRACTION * count) if best >= 4 else (1 if best >= 3 and count >= 6 else 0)
        port_levels = {st["id"]: sum(ports.get(q, 0) for q in st["provinces"] if ports.get(q, 0) >= 3) for st in home}
        room = {k: min(DOCKYARD_STATE_CAP, STATE_CAP - placed.get(k, 0)) for k in port_levels}
        for k, n in allocate(dock_total, {k: float(v) for k, v in port_levels.items()}, room).items():
            plan[k].dock = n
        world_mil += sum(plan[st["id"]].mil for st in sts)
        world_civ += sum(plan[st["id"]].civ for st in sts)
        world_dock += sum(plan[st["id"]].dock for st in sts)
    for st in states:
        p = plan[st["id"]]
        p.category = category_for(top_city[st["id"]], p.civ + p.mil + p.dock)
    shown = sorted(by_tag, key=lambda t: -sum(plan[s["id"]].civ + plan[s["id"]].mil for s in by_tag[t]))[:8]
    report.append(f"industry: {world_civ} civilian and {world_mil} military factories, {world_dock} dockyards; "
                  f"states in folded colonies without factories: {colonial_skipped}; largest: "
                  + ", ".join(f"{t} {sum(plan[s['id']].civ + plan[s['id']].mil for s in by_tag[t])}" for t in shown))
    cats: dict[str, int] = defaultdict(int)
    for p in plan.values():
        cats[p.category] += 1
    report.append("state categories: " + ", ".join(f"{name} {cats[name]}" for _, name in CATEGORIES if cats[name]))
    return plan
