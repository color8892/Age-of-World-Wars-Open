"""Audit an AOWW_MARKET_DAYS trace or compare two runs without repeating the simulation."""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from collections.abc import Iterable, Iterator
from itertools import zip_longest
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import sys

RESOURCES = ("oil", "aluminium", "rubber", "tungsten", "steel", "chromium", "coal")
REASONS = {"NoWholeLot", "Access", "SeaRoute", "Convoys", "Factories", "Manual", "Shipment"}
WIDTHS = {"MARKET_DEAL": 10, "MARKET_LINE": 11, "MARKET_ACCOUNT": 16, "WORLD_MARKET": 10}
Account = tuple[int, str, int]


@dataclass(frozen=True)
class Balance:
    day: int
    resource: str
    production: int
    need: int
    imports: int
    exports: int
    shortage: int
    physical_gap: int
    undelivered: int
    sea_imports: int
    short_countries: int
    reasons: dict[str, int]


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def matching_rows(left: Iterable[str], right: Iterable[str]) -> Iterator[str]:
    """Compare all market records in order, leaving worker/timing messages out."""
    def records(lines: Iterable[str]) -> Iterator[str]:
        for line in lines:
            if line.startswith(("MARKET_", "WORLD_MARKET,")):
                yield line.rstrip("\r\n")

    for n, (a, b) in enumerate(zip_longest(records(left), records(right)), 1):
        if a != b:
            raise ValueError(f"market row {n} differs, first={a or '<end>'} other={b or '<end>'}")
        if a is not None:
            yield a


def audit(lines: Iterable[str], days: set[int] | None = None) -> list[Balance]:
    """Rebuild the two sides of every contract and all seven world totals."""
    incoming: Counter[Account] = Counter()
    outgoing: Counter[Account] = Counter()
    lost: Counter[Account] = Counter()
    production_lines: Counter[Account] = Counter()
    sea: Counter[tuple[int, str]] = Counter()
    accounts: dict[Account, tuple[list[int], str]] = {}
    world: dict[tuple[int, str], list[int]] = {}
    seen_days: set[int] = set()
    for n, raw in enumerate(lines, 1):
        if not raw.startswith(("MARKET_", "WORLD_MARKET,")):
            continue
        fields = raw.strip().split(",")
        kind = fields[0]
        require(len(fields) == WIDTHS.get(kind), f"line {n}: malformed {kind}")
        day = int(fields[1])
        resource = fields[2 if kind == "WORLD_MARKET" else 3]
        require(day > 0 and resource in RESOURCES, f"line {n}: unknown day or resource")
        seen_days.add(day)
        if kind == "WORLD_MARKET":
            require((day, resource) not in world, f"line {n}: duplicate world total, use one run per log")
            world[day, resource] = list(map(int, fields[3:]))
            continue
        country = int(fields[2])
        key = (day, resource, country)
        require(country >= 0, f"line {n}: invalid country")
        if kind == "MARKET_DEAL":
            seller, factories = map(int, fields[4:6])
            awarded, received = map(int, fields[8:])
            require(all(x in ("true", "false") for x in fields[6:8]), f"{key}: invalid trade flags")
            require(seller >= 0 and seller != country and factories > 0, f"{key}: invalid contract")
            require(0 <= received <= awarded, f"{key}: invalid delivery")
            if fields[6] == "true":
                sea[day, resource] += received
            else:
                require(received == awarded, f"{key}: inland shipment loss")
            incoming[key] += received
            outgoing[day, resource, seller] += received
            lost[key] += awarded - received
        elif kind == "MARKET_LINE":
            *details, units = map(int, fields[4:])
            require(min(details) >= 0 and units > 0, f"{key}: invalid line")
            production_lines[key] += units
        else:
            require(key not in accounts, f"{key}: duplicate account")
            accounts[key] = (list(map(int, fields[4:-1])), fields[-1])
    require(bool(world), "no market totals found")
    if days is not None:
        require(seen_days == days, f"expected days {sorted(days)}, found {sorted(seen_days)}")
    for ledger in (incoming, outgoing, lost, production_lines):
        for key, amount in ledger.items():
            require(not amount or key in accounts, f"{key}: missing account")
    totals: dict[tuple[int, str], Counter[str]] = defaultdict(Counter)
    reasons: dict[tuple[int, str], Counter[str]] = defaultdict(Counter)
    for key, (values, reason) in accounts.items():
        day, resource, country = key
        made, naval, energy, used, state, projects, need, imp, exp, short, unshipped = values
        require(min(made, naval, energy, used, projects, need, imp, exp, short, unshipped) >= 0, f"{key}: negative amount")
        require(resource == "coal" or not energy, f"{key}: non-coal energy")
        require(used == production_lines[key], f"{key}: production line mismatch")
        require(naval + energy + used + state + projects == need, f"{key}: demand mismatch")
        require((imp, exp, unshipped) == (incoming[key], outgoing[key], lost[key]), f"{key}: receipt mismatch")
        require(exp <= max(0, made - need), f"{key}: exports consume domestic demand")
        require(short == max(0, need - made - imp + exp), f"{key}: shortage mismatch")
        if short:
            cause = reason.removeprefix("Some(").removesuffix(")")
            require(cause in REASONS and reason == f"Some({cause})", f"{key}: missing or unknown shortage reason")
            require(cause != "Shipment" or unshipped >= short, f"{key}: unexplained shipment gap")
            reasons[day, resource][cause] += 1
        else:
            require(reason == "None", f"{key}: spurious shortage reason")
        totals[day, resource].update(made=made, need=need, imp=imp, exp=exp, short=short, lost=unshipped)
    results = []
    for day in sorted(seen_days):
        for resource in RESOURCES:
            k = (day, resource)
            t = totals[k]
            gap = max(0, t["need"] - t["made"])
            check = (t["made"], t["need"], t["imp"], t["exp"], t["short"], gap, t["lost"])
            require(world.get(k) == list(check), f"{k}: missing or inconsistent world total")
            require(t["imp"] == t["exp"] and gap <= t["short"], f"{k}: world balance mismatch")
            results.append(Balance(day, resource, *check, sea[k], reasons[k].total(), dict(sorted(reasons[k].items()))))
    return results


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path, help="complete stdout/stderr log for one run")
    parser.add_argument("--compare", type=Path, help="require identical ordered market records in a second log")
    parser.add_argument("--days", help="expected comma-separated days, e.g. 1,30,31,150")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)
    try:
        days = {int(d) for d in args.days.split(",")} if args.days else None
        with args.log.open(encoding="utf-8-sig", errors="replace") as f:
            if args.compare is None:
                rows = audit(f, days)
            else:
                with args.compare.open(encoding="utf-8-sig", errors="replace") as other:
                    rows = audit(matching_rows(f, other), days)
    except (OSError, ValueError) as exc:
        print(f"market audit failed: {exc}", file=sys.stderr)
        return 1
    if args.json:
        print(json.dumps([asdict(row) for row in rows], indent=2))
    else:
        print("day resource produced need traded sea short physical unshipped countries reasons")
        for r in rows:
            print(r.day, r.resource, r.production, r.need, r.imports, r.sea_imports, r.shortage,
                  r.physical_gap, r.undelivered, r.short_countries, r.reasons)
    return 0


if __name__ == "__main__":
    sys.exit(main())
