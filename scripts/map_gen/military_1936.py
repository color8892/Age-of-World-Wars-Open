"""Our own 1936 military geography for the standalone pack: victory points, ports, air bases, forts, demilitarised
zones and supply nodes.

Nothing here is taken from any game. The inputs are history and geography (the 1936 city table of
`fetch_cities_1936.py`, the places in `data/military_1936.json`) and every number below is our own rule.

Rules (all constants are named and meant to be tuned):

* Victory points. A province with 100,000 or more inhabitants in cities gets round(3 * sqrt(pop / 100,000)) points,
  at most 30. Every state also gets at least one point, at the province of its largest town (its centre when it has
  none). The capital province of a country gets max(its own + 5, the highest of the others + 1), so the capital is
  always the unique highest, which is how the engine chooses a capital.
* Ports. A coastal province (or the nearest coastal province of the same state within 60 px, for river ports) holding
  a city gets a naval base by city size, 40,000 and up; the historic fleet bases of the data file raise it. Every
  landmass of one owner with two or more provinces gets at least one level-1 port.
* Air bases. A state holding a city of 500,000 or more gets level 1 to 3, a capital state at least 2, and the
  airfields of the data file are added. One per state.
* Forts. Polylines of land forts and points of coastal forts from the data file, by province.
* Demilitarised zones. A state of the named owner with a quarter of its provinces, or its main province, inside the polygon.
* Supply nodes. Capitals, then provinces by victory points, taken while no node of the same owner is nearer than 55 px;
  then one for every state without a node within 90 px, and one for every landmass of two provinces or more.
"""
from __future__ import annotations

import csv
import json
import math
from collections import defaultdict
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA_FILE = Path(__file__).resolve().parent / "data/military_1936.json"
CITIES_FILE = ROOT / "target/map-data/cities-1936/cities_1936.csv"

VP_SCALE = 3.0
VP_MAX = 30
VP_MIN_POP = 100_000
CAPITAL_BONUS = 5
PORT_TIERS = ((2_000_000, 6), (1_000_000, 5), (500_000, 4), (250_000, 3), (100_000, 2), (40_000, 1))
PORT_RIVER_MIN_POP = 100_000
PORT_REACH_PX = 60.0
AIR_TIERS = ((2_000_000, 3), (1_000_000, 2), (500_000, 1))
CAPITAL_AIR_LEVEL = 2
SNAP_RADIUS_PX = 6
FORT_STEP_PX = 1.5
NODE_SEP_PX = 55.0
STATE_NODE_REACH_PX = 90.0


def load_data() -> dict:
    return json.loads(DATA_FILE.read_text(encoding="utf-8"))


def load_cities() -> list[tuple[str, str, float, float, int]]:
    """(name, Chinese name, lon, lat, estimated 1936 population); both names are Natural Earth's (public domain)."""
    with CITIES_FILE.open(encoding="utf-8", newline="") as f:
        return [(r["name"], r["name_zh"], float(r["lon"]), float(r["lat"]), int(r["pop_1936"])) for r in csv.DictReader(f)]


def tier(value: int, tiers: tuple[tuple[int, int], ...]) -> int:
    return next((level for floor, level in tiers if value >= floor), 0)


class Geo:
    """The province raster with the lookups the rules need."""

    def __init__(self, pid: list[int], width: int, height: int, kind: list[str], coastal: list[bool],
                 centroid: list[tuple[float, float]], project: Callable[[float, float], tuple[float, float]]):
        self.pid, self.width, self.height = pid, width, height
        self.kind, self.coastal, self.centroid, self.project = kind, coastal, centroid, project

    def pixel(self, lon: float, lat: float) -> tuple[float, float]:
        x, y = self.project(lon, lat)
        return x % self.width, y

    def province_at(self, x: float, y: float) -> int:
        ix, iy = int(math.floor(x)) % self.width, min(max(int(math.floor(y)), 0), self.height - 1)
        return self.pid[iy * self.width + ix]

    def locate(self, lon: float, lat: float, coastal_only: bool = False, radius: int = SNAP_RADIUS_PX,
               accept: Callable[[int], bool] | None = None) -> tuple[int, float, float] | None:
        """The nearest land province to a point (that `accept` allows), with the centre of the pixel found; None
        beyond `radius` px."""
        x, y = self.pixel(lon, lat)
        cx, cy = int(math.floor(x)), int(math.floor(y))
        for r in range(radius + 1):
            best: tuple[float, int, int, int] | None = None
            for dy in range(-r, r + 1):
                yy = cy + dy
                if not 0 <= yy < self.height:
                    continue
                for dx in (range(-r, r + 1) if abs(dy) == r else (-r, r)):
                    xx = (cx + dx) % self.width
                    p = self.pid[yy * self.width + xx]
                    if self.kind[p] != "land" or (coastal_only and not self.coastal[p]) or (accept and not accept(p)):
                        continue
                    d = (xx + 0.5 - x) ** 2 + (yy + 0.5 - y) ** 2
                    if best is None or (d, p) < best[:2]:
                        best = (d, p, xx, yy)
            if best is not None:
                return best[1], best[2] + 0.5, best[3] + 0.5
        return None


def allowed(owner_spec: str, owner: str | None) -> bool:
    return owner is not None and owner in owner_spec.split("|")


def clamp(value: int, low: int, high: int) -> int:
    return max(low, min(high, value))


def build(geo: Geo, states: list[dict], capital_prov: dict[str, int], graph: dict[int, set[int]],
          report: list[str]) -> dict:
    """Everything the state files, `map/buildings.txt` and `map/supply_nodes.txt` need."""
    data = load_data()
    state_of = {q: st for st in states for q in st["provinces"]}
    owner_of = {q: st["owner"] for q, st in state_of.items()}

    def cx(q: int) -> float:
        return geo.centroid[q][0]

    def cy(q: int) -> float:
        return geo.centroid[q][1]

    def dist(a: int, b: int) -> float:
        return math.hypot(cx(a) - cx(b), cy(a) - cy(b))

    def owned_by(spec: str) -> Callable[[int], bool]:
        return lambda p: allowed(spec, owner_of.get(p))

    # Cities by province
    city_pop: dict[int, int] = defaultdict(int)
    city_sites: dict[int, list[tuple[str, int, float, float, str]]] = defaultdict(list)  # (name, pop, x, y, Chinese name)
    unplaced = 0
    for name, name_zh, lon, lat, pop in load_cities():
        found = geo.locate(lon, lat)
        if found is None or found[0] not in state_of:
            unplaced += 1
            continue
        p, x, y = found
        city_pop[p] += pop
        city_sites[p].append((name, pop, x, y, name_zh))
    report.append(f"cities placed in provinces: {sum(len(v) for v in city_sites.values())} ({unplaced} outside any state)")

    # Victory points
    vp: dict[int, int] = {}
    for p, pop in city_pop.items():
        if pop >= VP_MIN_POP:
            vp[p] = clamp(round(VP_SCALE * math.sqrt(pop / 100_000)), 1, VP_MAX)
    for st in states:
        if not any(q in vp for q in st["provinces"]):
            town = max(st["provinces"], key=lambda q: (city_pop.get(q, 0), -abs(q - st["capital"]), -q))
            vp[town if city_pop.get(town, 0) else st["capital"]] = 1
    by_owner: dict[str, list[int]] = defaultdict(list)
    for q, tag in owner_of.items():
        by_owner[tag].append(q)
    for tag, q in sorted(capital_prov.items()):
        others = max((vp.get(p, 0) for p in by_owner[tag] if p != q), default=0)
        vp[q] = max(vp.get(q, 0) + CAPITAL_BONUS, others + 1)
    histogram: dict[int, int] = defaultdict(int)
    for v in vp.values():
        histogram[min(v // 5 * 5, 30)] += 1
    report.append(f"victory points: {sum(vp.values())} in {len(vp)} provinces; by size "
                  + ", ".join(f"{k}-{k + 4 if k < 30 else 30}: {n}" for k, n in sorted(histogram.items())))

    # Ports
    ports: dict[int, int] = {}

    def coastal_near(p: int, reach: float) -> int | None:
        if geo.coastal[p]:
            return p
        st = state_of[p]
        options = [q for q in st["provinces"] if geo.coastal[q] and dist(p, q) <= reach]
        return min(options, key=lambda q: (dist(p, q), q)) if options else None

    for p, pop in sorted(city_pop.items()):
        level = tier(pop, PORT_TIERS)
        if not level:
            continue
        port = coastal_near(p, PORT_REACH_PX if pop >= PORT_RIVER_MIN_POP else 0.0)
        if port is not None:
            ports[port] = max(ports.get(port, 0), level)
    fleet_notes: list[str] = []
    for base in data["fleet_bases"]:
        found = geo.locate(base["lon"], base["lat"], coastal_only=True, radius=8, accept=owned_by(base["owner"]))
        if found is None:
            fleet_notes.append(f"{base['name']}: no coastal province")
        elif not allowed(base["owner"], owner_of.get(found[0])):
            fleet_notes.append(f"{base['name']}: owned by {owner_of.get(found[0])}, expected {base['owner']}")
        else:
            ports[found[0]] = max(ports.get(found[0], 0), base["level"])
    # one port for every landmass of one owner with two provinces or more
    seen: set[int] = set()
    landmass_ports = 0
    for start in sorted(owner_of):
        if start in seen:
            continue
        tag = owner_of[start]
        group, stack = [], [start]
        seen.add(start)
        while stack:
            p = stack.pop()
            group.append(p)
            for q in graph.get(p, ()):
                if q not in seen and owner_of.get(q) == tag:
                    seen.add(q)
                    stack.append(q)
        shore = [p for p in group if geo.coastal[p]]
        if len(group) >= 2 and shore and not any(p in ports for p in shore):
            ports[max(shore, key=lambda p: (city_pop.get(p, 0), -p))] = 1
            landmass_ports += 1
    report.append(f"naval bases: {len(ports)} (levels " + ", ".join(
        f"{lv}: {sum(1 for v in ports.values() if v == lv)}" for lv in range(1, 9)) + f"); landmass minimum added {landmass_ports}")
    report.extend(f"fleet base skipped: {n}" for n in fleet_notes)

    # Air bases: one per state, at the province that earned it
    air: dict[int, tuple[int, float, float, int]] = {}  # state id -> (level, x, y, province)

    def offer(state_id: int, level: int, p: int, x: float, y: float) -> None:
        if level > air.get(state_id, (0, 0, 0, 0))[0]:
            air[state_id] = (level, x, y, p)

    for p, pop in sorted(city_pop.items()):
        level = tier(pop, AIR_TIERS)
        if level:
            _, _, x, y, _ = max(city_sites[p], key=lambda s: s[1])
            offer(state_of[p]["id"], level, p, x, y)
    for _tag, q in sorted(capital_prov.items()):
        site = max(city_sites[q], key=lambda s: s[1]) if city_sites.get(q) else None
        x, y = (site[2], site[3]) if site else geo.centroid[q]
        offer(state_of[q]["id"], CAPITAL_AIR_LEVEL, q, x, y)
    air_notes: list[str] = []
    for field in data["airfields"]:
        found = geo.locate(field["lon"], field["lat"], accept=owned_by(field["owner"]))
        if found is None or not allowed(field["owner"], owner_of.get(found[0])):
            air_notes.append(f"{field['name']}: owned by {owner_of.get(found[0]) if found else None}, expected {field['owner']}")
        else:
            offer(state_of[found[0]]["id"], field["level"], found[0], found[1], found[2])
    report.append(f"air bases: {len(air)} states (levels " + ", ".join(
        f"{lv}: {sum(1 for v in air.values() if v[0] == lv)}" for lv in range(1, 4)) + ")")
    report.extend(f"airfield skipped: {n}" for n in air_notes)

    # Forts
    land_forts: dict[int, int] = {}
    coastal_forts: dict[int, int] = {}
    fort_notes: list[str] = []
    for fort in data["land_forts"]:
        pts = [geo.pixel(lon, lat) for lon, lat in fort["line"]]
        samples = list(pts)
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
            n = max(1, int(math.hypot(x1 - x0, y1 - y0) / FORT_STEP_PX))
            samples += [(x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n) for i in range(1, n)]
        hits: set[int] = set()
        for x, y in samples:
            p = geo.province_at(x, y)
            if geo.kind[p] == "land":
                hits.add(p)
        if len(fort["line"]) == 1 and not hits:
            found = geo.locate(fort["line"][0][0], fort["line"][0][1])
            if found:
                hits.add(found[0])
        kept = [p for p in sorted(hits) if allowed(fort["owner"], owner_of.get(p))]
        if not kept:
            fort_notes.append(f"{fort['name']}: no province owned by {fort['owner']}")
        for p in kept:
            land_forts[p] = max(land_forts.get(p, 0), fort["level"])
    for fort in data["coastal_forts"]:
        found = geo.locate(fort["lon"], fort["lat"], coastal_only=True, radius=8, accept=owned_by(fort["owner"]))
        if found is None or not allowed(fort["owner"], owner_of.get(found[0])):
            fort_notes.append(f"{fort['name']} (coastal): owned by {owner_of.get(found[0]) if found else None}, expected {fort['owner']}")
        else:
            coastal_forts[found[0]] = max(coastal_forts.get(found[0], 0), fort["level"])
    report.append(f"land forts: {len(land_forts)} provinces; coastal forts: {len(coastal_forts)}")
    report.extend(f"fort skipped: {n}" for n in fort_notes)

    # Demilitarised zones
    demilitarised: set[int] = set()
    zone_notes: list[str] = []
    for zone in data["demilitarised"]:
        poly = [geo.pixel(lon, lat) for lon, lat in zone["polygon"]]
        hit: list[int] = []
        near: list[str] = []
        for st in states:
            if st["owner"] != zone["owner"]:
                continue
            inside = sum(1 for q in st["provinces"] if inside_polygon(cx(q), cy(q), poly))
            if inside:
                near.append(f"{st['id']} {inside}/{len(st['provinces'])}")
            if inside * 4 >= len(st["provinces"]) or inside_polygon(cx(st["capital"]), cy(st["capital"]), poly):
                hit.append(st["id"])
        demilitarised.update(hit)
        zone_notes.append(f"{zone['name']}: states {hit} (states touching it, inside/all: {', '.join(near)})")
    report.append("demilitarised zones: " + "; ".join(zone_notes))

    # Supply nodes
    nodes: list[int] = []
    by_priority = sorted(owner_of, key=lambda p: (-(10_000 if p in capital_prov.values() else 0) - vp.get(p, 0), p))
    for p in by_priority:
        if p in capital_prov.values() or vp.get(p, 0) >= 3:
            if all(owner_of[n] != owner_of[p] or dist(p, n) >= NODE_SEP_PX for n in nodes):
                nodes.append(p)
    for st in sorted(states, key=lambda s: s["id"]):
        if all(dist(st["capital"], n) > STATE_NODE_REACH_PX or owner_of[n] != st["owner"] for n in nodes):
            town = max(st["provinces"], key=lambda q: (vp.get(q, 0), -q))
            nodes.append(town)
    node_set = set(nodes)
    seen.clear()
    for start in sorted(owner_of):
        if start in seen:
            continue
        group, stack = [], [start]
        seen.add(start)
        while stack:
            p = stack.pop()
            group.append(p)
            for q in graph.get(p, ()):
                if q not in seen and owner_of.get(q) == owner_of[start]:
                    seen.add(q)
                    stack.append(q)
        if len(group) >= 2 and not node_set.intersection(group):
            best = max(group, key=lambda p: (vp.get(p, 0), -p))
            node_set.add(best)
    nodes = sorted(node_set)
    report.append(f"supply nodes: {len(nodes)} (one per {len(owner_of) / len(nodes):.1f} land provinces)")
    return {"vp": vp, "city_pop": dict(city_pop), "city_sites": dict(city_sites), "ports": ports, "air": air,
            "land_forts": land_forts, "coastal_forts": coastal_forts, "demilitarised": demilitarised, "nodes": nodes,
            "wars": data["wars_at_start"]}


def inside_polygon(x: float, y: float, poly: list[tuple[float, float]]) -> bool:
    inside = False
    for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
        if (y0 > y) != (y1 > y) and x < x0 + (y - y0) * (x1 - x0) / (y1 - y0):
            inside = not inside
    return inside
