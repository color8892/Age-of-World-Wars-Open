//! `condition_scope_changes_and_characters` and `condition_country_relations` keywords no other test names:
//! subjects and allies, military access, major powers, borders, research slots, characters, leader
//! ideology, wargoal justification and the army strength ratio.
use aoww_core::equipment::DesignPlan;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::naval_construction::{NavalDesign, NavalHistoricalDesign};
use aoww_core::testkit::script;
use std::sync::Arc;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods.fill(Default::default());
    w
}

fn holds(w: &World, text: &str, root: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), root)
}

#[test]
fn subject_conditions_follow_the_overlord_link_in_both_directions() {
    let mut w = world();
    for (text, root) in
        [("is_subject = yes", 1), ("has_subject = yes", 0), ("is_subject_of = GER", 1), ("is_ally_with = POL", 0), ("num_subjects > 0", 0)]
    {
        assert_eq!(holds(&w, text, root), Some(false), "before the link: {text}");
    }
    w.diplomacy.subjects.overlord[1] = Some(0);
    for (text, root, expected) in [
        ("is_subject = yes", 1, true),
        ("is_subject = yes", 0, false),
        ("has_subject = yes", 0, true),
        ("has_subject = yes", 1, false),
        ("is_subject_of = GER", 1, true),
        ("is_subject_of = POL", 1, false),
        ("is_subject_of = POL", 0, false),
        ("num_subjects > 0", 0, true),
        ("num_subjects > 1", 0, false),
        ("num_subjects > 0", 1, false),
        // An overlord and its subject count as allies and give each other military access.
        ("is_ally_with = POL", 0, true),
        ("is_ally_with = GER", 1, true),
        ("gives_military_access_to = POL", 0, true),
        ("gives_military_access_to = GER", 1, true),
    ] {
        assert_eq!(holds(&w, text, root), Some(expected), "{text} for country {root}");
    }
    w.alive[1] = false;
    assert_eq!(holds(&w, "num_subjects > 0", 0), Some(false), "a destroyed subject is not counted");
}

#[test]
fn major_power_and_war_with_a_major_read_the_major_flags_of_the_enemies() {
    let mut w = world();
    {
        let major = &mut Arc::make_mut(&mut w.st).major;
        major[0] = true;
        major[1] = false;
    }
    assert_eq!(holds(&w, "is_major = yes", 0), Some(true));
    assert_eq!(holds(&w, "is_major = yes", 1), Some(false));
    assert_eq!(holds(&w, "has_war_with_major = yes", 0), Some(false), "not at war yet");
    w.wars.declare(0, 1);
    assert_eq!(holds(&w, "has_war_with_major = yes", 0), Some(false), "the enemy is not a major");
    assert_eq!(holds(&w, "has_war_with_major = no", 0), Some(true));
    Arc::make_mut(&mut w.st).major[1] = true;
    assert_eq!(holds(&w, "has_war_with_major = yes", 0), Some(true));
    assert_eq!(holds(&w, "has_war_with_major = yes", 1), Some(true), "major GER is the enemy of POL");
}

#[test]
fn border_research_slot_character_and_leader_ideology_conditions_read_the_live_state() {
    let mut w = world();
    assert_eq!(holds(&w, "is_neighbor_of = POL", 0), Some(true), "the two halves of the fixture share a border");
    w.research.research_slots[0] = 3;
    assert_eq!(holds(&w, "amount_research_slots > 2", 0), Some(true));
    assert_eq!(holds(&w, "amount_research_slots > 3", 0), Some(false));
    w.people.characters[0].insert("Some_Character".into());
    assert_eq!(holds(&w, "has_character = some_character", 0), Some(true), "ids compare case-insensitively");
    assert_eq!(holds(&w, "has_character = other_character", 0), Some(false));
    assert_eq!(holds(&w, "has_character = some_character", 1), Some(false), "characters belong to one country");
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    assert_eq!(holds(&w, "has_country_leader_ideology = fascism", 0), Some(true));
    assert_eq!(holds(&w, "has_country_leader_ideology = communism", 0), Some(false));
}

#[test]
fn justifying_a_wargoal_is_tied_to_the_target() {
    let mut w = world();
    assert_eq!(holds(&w, "is_justifying_wargoal_against = POL", 0), Some(false));
    w.statecraft.war_goals.justifying[0] = Some((1, 10));
    assert_eq!(holds(&w, "is_justifying_wargoal_against = POL", 0), Some(true));
    assert_eq!(holds(&w, "is_justifying_wargoal_against = GER", 0), Some(false), "a different target");
    assert_eq!(holds(&w, "is_justifying_wargoal_against = GER", 1), Some(false), "only the justifying country");
}

#[test]
fn army_strength_ratio_compares_total_combat_power_and_a_bare_value_stays_unknown() {
    let mut w = world();
    // Give the sides different strength so the ratio is not 1.
    w.divisions.retain(|d| d.owner != 1 || d.id % 2 == 0);
    let power = |w: &World, c: u16| w.divisions.iter().filter(|d| d.owner == c).map(|d| d.combat_power()).sum::<i32>();
    let (mine, theirs) = (power(&w, 0), power(&w, 1));
    assert!(mine > 0 && theirs > 0 && mine != theirs, "the fixture needs two unequal armies ({mine} vs {theirs})");
    let ratio = f64::from(mine) / f64::from(theirs);
    let ask =
        |w: &World, r: f64, root: u16, tag: &str| holds(w, &format!("fighting_army_strength_ratio = {{ tag = {tag} ratio > {r} }}"), root);
    assert_eq!(ask(&w, ratio - 0.01, 0, "POL"), Some(true));
    assert_eq!(ask(&w, ratio + 0.01, 0, "POL"), Some(false));
    assert_eq!(ask(&w, 1.0 / ratio - 0.01, 1, "GER"), Some(true), "the inverse from the other side");
    assert_eq!(holds(&w, "fighting_army_strength_ratio = 1", 0), None, "a bare value is unknown, not false");
    w.divisions.retain(|d| d.owner != 1);
    assert_eq!(ask(&w, 998.0, 0, "POL"), Some(true), "an enemy without power gives the maximum ratio");
}

#[test]
fn has_design_based_on_checks_active_equipment_and_naval_designs() {
    let (mut w, _) = aoww_core::testkit::production_world(WarMode::None);
    assert_eq!(holds(&w, "has_design_based_on = infantry_equipment", 0), Some(false));
    assert_eq!(holds(&w, "has_design_based_on = { tag = GER }", 0), None, "non-string operand stays unknown");

    w.equipment.equipment_designs[0].push(EquipmentDesign {
        id: 1,
        name: "Infantry Mk I".into(),
        plan: DesignPlan { equipment: "infantry_equipment_1".into(), ..Default::default() },
        ready: true,
        retired: false,
        ..Default::default()
    });
    assert_eq!(holds(&w, "has_design_based_on = infantry_equipment", 0), Some(true), "matches equipment archetype");
    assert_eq!(holds(&w, "has_design_based_on = infantry_equipment_1", 0), Some(true), "matches exact equipment");
    assert_eq!(holds(&w, "has_design_based_on = light_tank_chassis", 0), Some(false), "unrelated archetype");
    assert_eq!(holds(&w, "has_design_based_on = infantry_equipment", 1), Some(false), "designs belong to one country");

    w.equipment.equipment_designs[0][0].ready = false;
    assert_eq!(holds(&w, "has_design_based_on = infantry_equipment", 0), Some(false), "unready design does not count");
    w.equipment.equipment_designs[0][0].ready = true;
    w.equipment.equipment_designs[0][0].retired = true;
    assert_eq!(holds(&w, "has_design_based_on = infantry_equipment", 0), Some(false), "retired design does not count");

    {
        let hulls = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls;
        hulls.insert("ship_hull_light".into(), HullDef { name: "ship_hull_light".into(), is_archetype: true, ..Default::default() });
        hulls.insert(
            "ship_hull_light_1".into(),
            HullDef { name: "ship_hull_light_1".into(), archetype: Some("ship_hull_light".into()), ..Default::default() },
        );
    }
    w.naval.designs[0].push(NavalDesign {
        id: 1,
        hull: "ship_hull_light_1".into(),
        name: "Destroyer I".into(),
        retired: false,
        ..Default::default()
    });
    assert_eq!(holds(&w, "has_design_based_on = ship_hull_light", 0), Some(true), "matches naval hull archetype");
    assert_eq!(holds(&w, "has_design_based_on = ship_hull_light_1", 0), Some(true), "matches exact naval hull");
    w.naval.designs[0][0].retired = true;
    assert_eq!(holds(&w, "has_design_based_on = ship_hull_light", 0), Some(false), "retired naval design does not count");

    w.naval.historical_designs[0].push(NavalHistoricalDesign {
        hull: "ship_hull_light_1".into(),
        name: "Historical DD".into(),
        pending: true,
        retired: false,
        ..Default::default()
    });
    assert_eq!(holds(&w, "has_design_based_on = ship_hull_light", 0), Some(false), "pending historical naval design does not count");
    w.naval.historical_designs[0][0].pending = false;
    assert_eq!(holds(&w, "has_design_based_on = ship_hull_light", 0), Some(true), "active historical naval design counts");
}

#[test]
fn bilateral_access_and_lowercase_root_are_directional() {
    let mut w = world();
    let tag = w.st.tags[1].clone();
    w.diplomacy.military_access.push((0, 1));
    assert_eq!(holds(&w, &format!("root = {{ gives_military_access_to = {tag} }}"), 0), Some(true));
    assert_eq!(holds(&w, &format!("gives_military_access_to = {}", w.st.tags[0]), 1), Some(false));
}
