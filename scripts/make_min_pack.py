"""Generate the smallest own content pack under content/own (batch B2 skeleton).

Map: 5x3 grid of 8x8 pixel provinces; the top row is sea, the rest land.
Only data the loader cannot start without is written; everything else is added
one reading point at a time (see docs/data.md, "Minimal own pack").
Usage: python scripts/make_min_pack.py [--out DIR]
"""
import argparse
import struct
from pathlib import Path

from pack_army import write_army

COLS, ROWS, CELL = 5, 3, 8


def color(pid):
    return (pid * 37 % 251 + 3, pid * 91 % 241 + 7, pid * 53 % 239 + 11)


def write_bmp(path, width, height, rows):
    stride = (width * 3 + 3) & ~3
    body = b"".join(b"".join(bytes((b, g, r)) for r, g, b in row).ljust(stride, b"\0") for row in reversed(rows))
    header = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54)
    header += struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(body), 2835, 2835, 0, 0)
    path.write_bytes(header + body)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", default=str(Path(__file__).resolve().parents[1] / "content" / "own"))
    out = Path(parser.parse_args().out)
    (out / "map").mkdir(parents=True, exist_ok=True)
    ids = [[1 + r * COLS + c for c in range(COLS)] for r in range(ROWS)]
    rows = [[color(ids[y // CELL][x // CELL]) for x in range(COLS * CELL)] for y in range(ROWS * CELL)]
    write_bmp(out / "map" / "provinces.bmp", COLS * CELL, ROWS * CELL, rows)
    lines = ["0;0;0;0;land;false;unknown;0"]
    for r in range(ROWS):
        for c in range(COLS):
            pid = ids[r][c]
            kind, terrain = ("sea", "ocean") if r == 0 else ("land", "plains")
            lines.append(f"{pid};{';'.join(map(str, color(pid)))};{kind};{'true' if r <= 1 else 'false'};{terrain};1")
    (out / "map" / "definition.csv").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (out / "map" / "adjacencies.csv").write_text(
        "From;To;Type;Through;start_x;start_y;stop_x;stop_y;adjacency_rule_name;Comment\n", encoding="utf-8")
    # Railways run along the land rows (level, count, provinces); supply hubs sit in each capital region.
    (out / "map" / "railways.txt").write_text("2 4 6 7 8 9\n1 2 9 10\n1 2 11 12\n1 2 12 13\n2 3 13 14 15\n", encoding="utf-8")
    (out / "map" / "supply_nodes.txt").write_text("1 6\n1 11\n1 14\n", encoding="utf-8")
    capitals = write_countries(out, ids)
    write_empty_dirs(out)
    write_army(out, capitals)
    write_peace(out)
    write_defines(out)
    write_manifest(out)


# Population of each country's single state: a large, a medium and a small European nation.
POPULATION = (6_000_000, 4_000_000, 2_000_000)
# Starting conscription law of each country: the large one mobilizes the most, the small one only volunteers.
LAW_IDS = ("extensive_conscription", "limited_conscription", "volunteer_only")
TAGS = (("AAA", (200, 60, 60)), ("BBB", (60, 120, 200)), ("CCC", (80, 170, 90)))


def write_countries(out, ids):
    """Three countries; each owns the land provinces of one state."""
    for sub in ("common/country_tags", "common/countries", "history/countries", "history/states"):
        (out / sub).mkdir(parents=True, exist_ok=True)
    capitals = {}
    land = [pid for row in ids[1:] for pid in row]
    groups = [land[0:4], land[4:7], land[7:10]]
    tags = "".join(f'{tag} = "countries/{tag}.txt"\n' for tag, _ in TAGS)
    (out / "common/country_tags/00_countries.txt").write_text(tags, encoding="utf-8")
    # (military, civilian) factories per country: a large, a medium and a small economy.
    factory_table = ((4, 4), (3, 3), (2, 2))
    for index, ((tag, rgb), provinces) in enumerate(zip(TAGS, groups), start=1):
        factories = factory_table[index - 1]
        (out / f"common/countries/{tag}.txt").write_text(
            "graphical_culture = western_european_gfx\ngraphical_culture_2d = western_european_2d\n"
            f"color = {{ {rgb[0]} {rgb[1]} {rgb[2]} }}\n", encoding="utf-8")
        capitals[tag] = provinces[0]
        (out / f"history/countries/{tag} - {tag}.txt").write_text(
            f'capital = {index}\noob = "{tag}_1936"\nset_technology = {{ infantry_weapons = 1 construction1 = 1 }}\nset_research_slots = 2\nadd_ideas = {LAW_IDS[index - 1]}\n',
            encoding="utf-8")
        state = (f'state={{\n\tid={index}\n\tname="STATE_{index}"\n\tmanpower = {POPULATION[index - 1]}\n\tstate_category = town\n'
                 f"\thistory={{\n\t\towner = {tag}\n\t\tbuildings = {{ infrastructure = 3 arms_factory = {factories[0]} industrial_complex = {factories[1]} }}\n\t\tadd_core_of = {tag}\n\t}}\n"
                 f"\tprovinces={{ {' '.join(map(str, provinces))} }}\n}}\n")
        (out / f"history/states/{index}-State{index}.txt").write_text(state, encoding="utf-8")
    return capitals


# Directories the loaders require to exist. Left empty, each loader sees "no content".
EMPTY_DIRS = tuple(
    f"common/{name}"
    for name in (
        "abilities",
        "aces",
        "ai_areas",
        "ai_equipment",
        "ai_faction_theaters",
        "ai_focuses",
        "ai_navy",
        "ai_strategy",
        "ai_strategy_plans",
        "ai_templates",
        "autonomous_states",
        "bookmarks",
        "bop",
        "buildings",
        "characters",
        "collections",
        "continuous_focus",
        "country_leader",
        "country_tag_aliases",
        "decisions",
        "defines",
        "difficulty_settings",
        "doctrines",
        "dynamic_modifiers",
        "equipment_groups",
        "factions",
        "focus_inlay_windows",
        "frontend",
        "game_rules",
        "generation",
        "idea_tags",
        "ideas",
        "ideologies",
        "intelligence_agencies",
        "intelligence_agency_upgrades",
        "map_modes",
        "medals",
        "military_industrial_organization",
        "modifier_definitions",
        "modifiers",
        "mtth",
        "names",
        "national_focus",
        "occupation_laws",
        "on_actions",
        "operation_phases",
        "operation_tokens",
        "operations",
        "opinion_modifiers",
        "peace_conference",
        "profile_backgrounds",
        "profile_pictures",
        "raids",
        "resistance_activity",
        "resistance_compliance_modifiers",
        "resources",
        "ribbons",
        "scientist_traits",
        "scorers",
        "script_constants",
        "scripted_diplomatic_actions",
        "scripted_effects",
        "scripted_guis",
        "scripted_localisation",
        "scripted_triggers",
        "special_projects",
        "state_category",
        "strategic_locations",
        "synchronized_dynamic_tokens",
        "technologies",
        "technology_sharing",
        "technology_tags",
        "terrain",
        "timed_activities",
        "unit_leader",
        "unit_medals",
        "unit_tags",
        "units",
        "wargoals",
    )
) + ("history/units", "history/general", "events", "map/strategicregions")


def write_empty_dirs(out):
    """Git and the data mount keep files only, so each directory holds one empty script."""
    for sub in EMPTY_DIRS:
        (out / sub).mkdir(parents=True, exist_ok=True)
        (out / sub / "00_empty.txt").write_text("# intentionally empty\n", encoding="utf-8")


def peace_modifiers():
    """Own peace-cost design: ownership claims make taking land cheaper, each ideology
    favours the action it values (democracies resist puppets). Values are ours."""
    core = "FROM.FROM.FROM = { is_core_of = ROOT.FROM }"
    entries = [
        ("generic_is_core", "is_core", "take_states", f"{core}\n    FROM = {{ pc_is_puppeted = no }}", 0.3),
        ("generic_is_core_of_puppet", "is_core", "take_states", f"{core}\n    ROOT.FROM = {{ pc_is_puppeted = yes }}", 0.6),
        ("generic_is_not_losers_core", "is_core", "take_states",
         f"{core}\n    NOT = {{ FROM.FROM.FROM = {{ is_core_of = ROOT.FROM.FROM }} }}", 1.1),
        ("generic_has_claim", "has_claim", "take_states",
         "FROM.FROM.FROM = { is_claimed_by = ROOT.FROM }\n    ROOT.FROM = { is_subject = no }", 0.75),
        ("generic_occupies_state", "occupation", "{ take_states puppet liberate force_government }",
         "FROM.FROM.FROM = { is_controlled_by = ROOT }", 0.7),
    ]
    government = {"fascism": "fascism", "communism": "communism", "democracy": "democratic"}
    factors = {"take_state": ("take_states", 0.85), "puppet": ("puppet", 0.85), "liberate": ("liberate", 0.8)}
    for name, gov in government.items():
        for action, (token, factor) in factors.items():
            if name == "democracy" and action == "puppet":
                factor = 1.35
            entries.append((f"{name}_{action}", "ideology", token, f"ROOT = {{ has_government = {gov} }}", factor))
    out = ["peace_action_modifiers = {"]
    for ident, category, action, condition, multiplier in entries:
        out.append(f"  {ident} = {{\n    category = {category}\n    peace_action_type = {action}\n"
                   f"    enable = {{\n    {condition}\n    }}\n    cost_multiplier = {multiplier}\n  }}")
    out.append("}")
    return "\n".join(out) + "\n"


def write_peace(out):
    target = out / "common/peace_conference/cost_modifiers"
    target.mkdir(parents=True, exist_ok=True)
    (target / "00_peace.txt").write_text(peace_modifiers(), encoding="utf-8")


# Own starting values for the only parameters the loaders refuse to default (the
# peace rules and mobilisation speed). They are a first design, not tuned: the
# engine's built-in defaults for everything else stay in force.
OWN_DEFINES = {
    "STATE_VALUE_BASE": 8, "STATE_VALUE_BUILDING_SLOTS_MULT": 3, "STATE_VALUE_MANPOWER_FACTOR": 0.12,
    "PEACE_SCORE_SCALE_FACTOR": 1.2, "PEACE_SCORE_MINOR_BOOST_FRACTION": 0.06,
    "PEACE_COST_FACTOR_UNCONTESTED_BID_MIN": 1.1, "PEACE_COST_FACTOR_UNCONTESTED_BID_MAX": 1.5,
    "PEACE_COST_FACTOR_UNCONTESTED_BID_STEP": 0.1, "PEACE_COST_FACTOR_UNCONTESTED_MAX": 12,
    "PEACE_COST_FACTOR_CONTESTED_BID": 1.25, "PEACE_COST_FACTOR_CONTESTED_MAX": 12,
    "PEACE_ACTION_MAX_COST": 5000, "BASE_PEACE_PUPPET_FACTOR": 90, "BASE_PEACE_LIBERATE_FACTOR": 90,
    "WAR_SCORE_LOSSES_RATIO": 0.45, "WAR_SCORE_LAND_DAMAGE_FACTOR": 0.12, "WAR_SCORE_LAND_IC_LOSS_FACTOR": 0.1,
    "WAR_SCORE_PROVINCE_FACTOR": 3, "WAR_SCORE_AIR_IC_LOSS_FACTOR": 0.1, "WAR_SCORE_STRATEGIC_BOMBING_FACTOR": 0.03,
    "WAR_SCORE_STRAT_BOMBING_DECAY_PER_CIVILIAN_FACTORY": 0.08,
    "WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR": 0.005, "WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR": 0.04,
    "WAR_SCORE_GAIN_FOR_SUNK_CONVOY": 0.04, "WAR_SCORE_LEND_LEASE_GIVEN_IC_FACTOR": 0.004,
    "WAR_SCORE_LEND_LEASE_RECEIVED_IC_FACTOR": 0.003, "WAR_SCORE_LEND_LEASE_GIVEN_FUEL_FACTOR": 0.004,
    "WAR_SCORE_LEND_LEASE_RECEIVED_FUEL_FACTOR": 0.003, "VICTORY_POINT_WORTH_FACTOR_WARSCORE": 0.25,
    "PROVINCE_WORTH_FROM_STATE_VALUE_FACTOR_WARSCORE": 0.25,
}


def write_defines(out):
    target = out / "common/defines"
    target.mkdir(parents=True, exist_ok=True)
    lines = ["NDefines = {"]
    lines += [f"	{key} = {value}," for key, value in OWN_DEFINES.items()]
    lines += ["	PEACE_SCORE_DISTRIBUTION = { 0.25, 0.25, 0.2, 0.15, 0.15 },",
              "	PEACE_CONTEST_REFUND_FACTOR = { 1.0, 0.9, 0.8, 0.7 },",
              "	NCountry = {", "		BASE_MOBILIZATION_SPEED = 0.012,", "		LOCAL_MANPOWER_ACCESSIBLE_NON_CORE_FACTOR = 0.03,",
              "		MAX_NON_CORE_MANPOWER_FACTOR = 0.9,", "	},",
              "	NSupply = {", "		TRUCK_ATTRITION = 0.04,", "		TRUCK_ATTRITION_FACTOR = 0.2,", "	},", "}"]
    (target / "00_defines.lua").write_text("\n".join(lines) + "\n", encoding="utf-8")


def write_manifest(out):
    lines = ["name = minimal_own", "pack_format = 1", "start_date = 1936.1.1",
             "languages = { english simp_chinese }", "source = own"]
    (out / "pack.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
