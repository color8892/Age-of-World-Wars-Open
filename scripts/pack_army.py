"""Own army content for the minimal pack: one infantry battalion type, its rifle
equipment, three buildings and an opening order of battle for each country.

Every number is our own design (a first pass, not tuned). Where a value has a
real-world anchor, the anchor is named in the comment next to it; the rest is
game balance. The file formats are the engine's own `key = value` script syntax.
"""

UNITS = """\
# Own land unit definitions. The infantry battalion is the only combat unit.
sub_units = {
\tinfantry = {
\t\tabbreviation = "INF"
\t\tsprite = infantry
\t\tmap_icon_category = infantry
\t\tpriority = 600
\t\tai_priority = 200
\t\tactive = no
\t\ttype = { infantry }
\t\tgroup = infantry
\t\tcategories = { category_front_line category_all_infantry category_army }
\t\tcombat_width = 2
\t\t# A 1930s rifle battalion held roughly 800 to 900 men.
\t\tmanpower = 850
\t\tmax_strength = 20
\t\tmax_organisation = 50
\t\tdefault_morale = 0.3
\t\ttraining_time = 70
\t\tsuppression = 1.5
\t\tweight = 0.5
\t\tsupply_consumption = 0.05
\t\tneed = { infantry_equipment = 90 }
\t}
}
"""

EQUIPMENT = """\
# Own infantry equipment: one archetype and its 1936 model.
equipments = {
\tinfantry_equipment = {
\t\tyear = 1936
\t\tis_archetype = yes
\t\tis_buildable = no
\t\ttype = infantry
\t\tgroup_by = archetype
\t\tinterface_category = interface_category_land
\t\tactive = yes
\t\treliability = 0.9
\t\tmaximum_speed = 4
\t\tdefense = 20
\t\tbreakthrough = 2
\t\thardness = 0
\t\tarmor_value = 0
\t\tsoft_attack = 5
\t\thard_attack = 0.5
\t\tap_attack = 1
\t\tair_attack = 0
\t\tlend_lease_cost = 1
\t\tbuild_cost_ic = 0.4
\t}
\tinfantry_equipment_1 = {
\t\tyear = 1936
\t\tarchetype = infantry_equipment
\t\tactive = yes
\t\tpriority = 10
\t\tvisual_level = 1
\t}
\tinfantry_equipment_2 = {
\t\tyear = 1937
\t\tarchetype = infantry_equipment
\t\tparent = infantry_equipment_1
\t\tpriority = 20
\t\tvisual_level = 2
\t\tdefense = 22
\t\tsoft_attack = 6
\t}
}
"""

BUILDINGS = """\
# Own buildings: roads, military factories (equipment) and civilian factories (construction).
buildings = {
\tinfrastructure = {
\t\tbase_cost = 5000
\t\ticon_frame = 3
\t\tinfrastructure = yes
\t\tvalue = 1
\t\tshow_modifier = yes
\t\tallied_build = yes
\t\tinfrastructure_construction_effect = yes
\t\tlevel_cap = { state_max = 5 }
\t}
\tarms_factory = {
\t\tshow_on_map = 6
\t\tbase_cost = 6500
\t\tbase_cost_conversion = 3500
\t\tmilitary_production = 1
\t\ticon_frame = 2
\t\tvalue = 8
\t\tinfrastructure_construction_effect = yes
\t\tlevel_cap = { shares_slots = yes state_max = 15 }
\t}
\tindustrial_complex = {
\t\tshow_on_map = 6
\t\tbase_cost = 9500
\t\tbase_cost_conversion = 8000
\t\tgeneral_production = 1
\t\ticon_frame = 1
\t\tvalue = 5
\t\tinfrastructure_construction_effect = yes
\t\tlevel_cap = { shares_slots = yes state_max = 15 }
\t}
}
"""


TECHNOLOGIES = """# Own technologies: the infantry rifle line and one construction technology.
technologies = {
	infantry_weapons = {
		enable_equipments = { infantry_equipment_1 }
		enable_subunits = { infantry }
		path = { leads_to_tech = infantry_weapons1 research_cost_coeff = 1 }
		research_cost = 1.0
		start_year = 1918
		folder = { name = infantry_folder position = { x = 0 y = 0 } }
		categories = { infantry_weapons }
		ai_will_do = { factor = 1 }
	}
	infantry_weapons1 = {
		enable_equipments = { infantry_equipment_2 }
		research_cost = 1.5
		start_year = 1937
		folder = { name = infantry_folder position = { x = 0 y = 2 } }
		categories = { infantry_weapons }
		ai_will_do = { factor = 2 }
	}
	construction1 = {
		construction_speed = 0.1
		research_cost = 1.0
		start_year = 1936
		folder = { name = industry_folder position = { x = 0 y = 0 } }
		categories = { industry }
		ai_will_do = { factor = 1 }
	}
}
"""


def _law(name, level):
    return (f"\t\t{name} = {{\n\t\t\tcost = 100\n\t\t\tremoval_cost = -1\n\t\t\tlevel = {level}\n"
            "\t\t\tcancel_if_invalid = no\n\t\t}\n")


# The ids are the engine's conscription laws; the share of the population each allows is the engine's rule table.
LAWS = ("ideas = {\n\tmobilization_laws = {\n\t\tlaw = yes\n\t\tuse_list_view = yes\n"
        + _law("volunteer_only", 6) + _law("limited_conscription", 5) + _law("extensive_conscription", 4)
        + "\t}\n}\n")


def order_of_battle(tag, location, number):
    """A national template of six infantry battalions and `number` divisions on `location`."""
    lines = ["division_template = {", f'\tname = "{tag} Infantry Division"', "\tregiments = {"]
    for index in range(6):
        lines.append(f"\t\tinfantry = {{ x = {index // 2} y = {index % 2} }}")
    lines += ["\t}", "}", "", "units = {"]
    for _ in range(number):
        lines += ["\tdivision = {", f"\t\tlocation = {location}", f'\t\tdivision_template = "{tag} Infantry Division"',
                  "\t\tstart_experience_factor = 0.2", "\t\tstart_equipment_factor = 0.6", "\t}"]
    lines.append("}")
    return "\n".join(lines) + "\n"


def write_army(out, capitals):
    """capitals maps tag to the province its divisions start on."""
    for relative, text in (("common/units/infantry.txt", UNITS), ("common/units/equipment/infantry.txt", EQUIPMENT),
                           ("common/buildings/00_buildings.txt", BUILDINGS),
                           ("common/technologies/00_land.txt", TECHNOLOGIES),
                           ("common/ideas/00_laws.txt", LAWS)):
        path = out / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    for tag, location in capitals.items():
        path = out / "history/units" / f"{tag}_1936.txt"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(order_of_battle(tag, location, 2), encoding="utf-8")
