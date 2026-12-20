//! Effects the 1100-day script audit reported as unknown: party popularity and random values,
//! `set_variable_to_random`, `random_list` weight modifiers, `retire_character = PREV`, and
//! character-role and trait effects written for another scope. See
//! docs/scripting.md#script-country-and-global-variables.
use crate::sim::WarMode;
use aoww_core::script::contract::Scope;
use aoww_core::sim::World;

fn aircraft_stock_world() -> (World, u16) {
    use crate::{
        aircraft_catalog::AircraftCatalog,
        tech::{TechData, Technology},
    };
    use std::collections::BTreeMap;
    use std::sync::Arc;

    const AIRFRAMES: &str = r#"equipments = {
        small_plane_airframe = { is_archetype = yes type = fighter type_override = fixed_main_weapon_slot
            air_range = 500 air_defence = 10 air_agility = 20 maximum_speed = 300 weight = 1
            allowed_types = { fighter cas }
            module_slots = {
                fixed_main_weapon_slot = { required = yes allowed_module_categories = { fighter_weapon cas_weapon } }
                engine_type_slot = { required = yes allowed_module_categories = { plane_engine_type } }
            }
            default_modules = { fixed_main_weapon_slot = empty engine_type_slot = engine_1 }
        }
    }"#;
    const DUPLICATE_AIRFRAMES: &str = r#"duplicate_archetypes = {
        small_plane_cas_airframe = { archetype = small_plane_airframe type = cas
            variant_name = { small_plane_cas_airframe_1 = CAS_equipment_1 }
        }
    }
    equipments = { small_plane_cas_airframe_1 = { archetype = small_plane_cas_airframe year = 1936 } }"#;
    const MODULES: &str = r#"equipment_modules = {
        engine_1 = { category = plane_engine_type add_stats = { thrust = 10 build_cost_ic = 3 } }
        bombs = { category = cas_weapon add_equipment_type = cas xp_cost = 2 allow_mission_type = { cas }
            add_stats = { build_cost_ic = 1 }
            mission_type_stats = { limit = { cas } add_stats = { air_ground_attack = 6 } }
        }
    }"#;

    static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root =
        temp.join(format!("aoww-script-aircraft-{}-{}", std::process::id(), SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir_all(root.join("common/units/equipment/modules")).unwrap();
    std::fs::write(root.join("common/units/equipment/plane_airframes.txt"), AIRFRAMES).unwrap();
    std::fs::write(root.join("common/units/equipment/x_plane_airframes.txt"), DUPLICATE_AIRFRAMES).unwrap();
    std::fs::write(root.join("common/units/equipment/modules/00_plane_modules.txt"), MODULES).unwrap();
    let catalog = AircraftCatalog::load(&root).unwrap();
    assert!(catalog.issues.is_empty(), "{:?}", catalog.issues);
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(root).unwrap();

    let (mut w, data) = crate::testkit::world(WarMode::None);
    let pol = data.tag("POL").unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.aircraft_catalog = Arc::new(Some(catalog));
    st.tech = Arc::new(TechData {
        techs: vec![Technology {
            id: "script_aircraft_fixture".into(),
            enables: vec!["small_plane_cas_airframe_1".into()],
            enables_modules: vec!["engine_1".into(), "bombs".into()],
            ..Default::default()
        }],
        ..Default::default()
    });
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    w.air.experience.fill(50_000);
    let modules =
        BTreeMap::from([("fixed_main_weapon_slot".to_owned(), "bombs".to_owned()), ("engine_type_slot".to_owned(), "engine_1".to_owned())]);
    let semantics = crate::sim::aircraft_designs::aircraft_catalog(&w)
        .unwrap()
        .semantics(
            "small_plane_cas_airframe_1",
            &modules,
            w.st.defines.aircraft_thrust_weight_agility_factor,
            w.st.defines.aircraft_single_naval_armament_category,
        )
        .expect("the fixture supplies a complete physical aircraft");
    assert_eq!(semantics.types, ["cas"]);
    crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(pol), "small_plane_cas_airframe_1", "A-17", &modules).unwrap();
    (w, pol)
}

use crate::sim::CountryId;
use crate::testkit::script;

fn var(w: &World, c: u16, name: &str) -> Option<f64> {
    w.script_vars.country_vars[c as usize].get(name).copied()
}

#[test]
fn state_controller_and_owner_read_the_previous_state_and_live_levels() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let state = 0;
    w.state_owner[state] = crate::sim::CountryId(0);
    w.controller[w.st.states[state].capital as usize] = crate::sim::CountryId(1);
    w.buildings.state_civ[state] = 7;
    let owned = w.state_owner.iter().filter(|c| c.raw() == 0).count() as f64;
    let p = w.st.states[state].provinces[0] as usize;
    w.buildings.infra_eff[p] = 3;
    aoww_core::script::contract::effects(
        &mut w,
        &script(
            "
        controller = { set_variable = { controller_civs = PREV.industrial_complex_level } }
        owner = { set_variable = { roads = PREV.infrastructure_level } set_variable = { count = num_owned_states } }
        add_to_variable = { ROOT.civs = industrial_complex_level }
    ",
        ),
        0,
        Scope::State(state),
    );
    assert_eq!(var(&w, 1, "controller_civs"), Some(7.0));
    assert_eq!(var(&w, 0, "controller_civs"), None);
    assert_eq!(var(&w, 0, "roads"), Some(3.0));
    assert_eq!(var(&w, 0, "count"), Some(owned));
    assert_eq!(var(&w, 0, "civs"), Some(7.0));
}

#[test]
fn negative_scorer_operands_subtract_instead_of_dropping_the_candidate() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let definition = script("targets = { targets = { ROOT } score = { base = 2 modifier = { add = -penalty } } }");
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).country_scorers).insert("test_score".into(), definition);
    let effect = script("get_highest_scored_country = { scorer = test_score var = winner }");
    for (cost, expected) in [(1.0, Some(0.0)), (2.0, None)] {
        w.script_vars.country_vars[0].insert("penalty".into(), cost);
        super::effect_dispatch::run_effects(&mut w, &effect, 0);
        assert_eq!(var(&w, 0, "winner"), expected);
    }
}

#[test]
fn party_popularity_and_random_values_resolve_repeatably() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    // `PARTIES` order: democratic, fascism, communism, neutrality.
    w.politics.popularity[0] = [0.1, 0.2, 0.3, 0.4];
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { a = party_popularity_100@communism } set_variable = { var = b value = party_popularity@neutrality } set_variable = { r = random }",
        ),
        0,
    );
    assert!((var(&w, 0, "a").unwrap() - 30.0).abs() < 1e-9);
    assert!((var(&w, 0, "b").unwrap() - 0.4).abs() < 1e-9);
    let r = var(&w, 0, "r").unwrap();
    assert!((0.0..1.0).contains(&r));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { unknown = party_popularity@anarchism }"), 0);
    assert_eq!(var(&w, 0, "unknown"), None, "an unknown party is not guessed");

    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable_to_random = { var = x min = 2 max = 5 integer = yes } set_variable_to_random = { var = y min = -0.1 max = 0.25 }",
        ),
        0,
    );
    let (x, y) = (var(&w, 0, "x").unwrap(), var(&w, 0, "y").unwrap());
    assert!(x.fract() == 0.0 && (2.0..=5.0).contains(&x), "{x}");
    assert!((-0.1..0.25).contains(&y), "{y}");
    let mut again = w.clone();
    crate::script::effect_dispatch::run_effects(
        &mut again,
        &script("set_variable_to_random = { var = x min = 2 max = 5 integer = yes } set_variable = { r = random }"),
        0,
    );
    assert_eq!((var(&again, 0, "x"), var(&again, 0, "r")), (Some(x), Some(r)), "same day and country, same values");
    let before = crate::sim::world_day::checksum(&w);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_variable_to_random = { var = z min = 5 max = 1 }"), 0);
    assert_eq!(crate::sim::world_day::checksum(&w), before, "an empty range changes nothing");
}

#[test]
fn random_list_modifiers_weight_branches_and_are_not_run_as_effects() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let list = "random_list = {
        10 = { modifier = { factor = 0 always = yes } set_country_flag = never_picked }
        10 = { set_country_flag = picked }
    }";
    for day in 0..60 {
        w.day = day;
        w.script_vars.flags[0].clear();
        crate::script::effect_dispatch::run_effects(&mut w, &script(list), 0);
        assert!(w.script_vars.flags[0].contains("picked") && !w.script_vars.flags[0].contains("never_picked"), "day {day}");
    }
    // A modifier whose conditions fail, or are unknown, leaves the weight alone: both branches occur.
    for conditions in ["always = no", "completely_unknown_trigger_xyz = yes"] {
        let list = format!(
            "random_list = {{ 10 = {{ modifier = {{ factor = 0 {conditions} }} set_country_flag = first }} 10 = {{ set_country_flag = second }} }}"
        );
        let mut seen = std::collections::BTreeSet::new();
        for day in 0..60 {
            w.day = day;
            w.script_vars.flags[0].clear();
            crate::script::effect_dispatch::run_effects(&mut w, &script(&list), 0);
            seen.extend(w.script_vars.flags[0].iter().cloned());
        }
        assert_eq!(seen.len(), 2, "{conditions}: {seen:?}");
    }
    // `add` raises a zero weight; fractional weights still pick.
    for day in 0..30 {
        w.day = day;
        w.script_vars.flags[0].clear();
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script("random_list = { 0 = { modifier = { add = 2.5 always = yes } set_country_flag = added } }"),
            0,
        );
        assert!(w.script_vars.flags[0].contains("added"));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn purges_role_removal_and_country_scoped_traits_reach_the_character() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    // Soviet purges: `PREV = { retire_character = PREV }` in a character's scope retires that character.
    let sov = data.tag("SOV").unwrap();
    let held = w.people.characters[sov as usize]
        .iter()
        .find(|id| w.people.character_data.by_id.contains_key(id.as_str()))
        .cloned()
        .expect("a Soviet character");
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{held} = {{ PREV = {{ retire_character = PREV }} }}")), sov);
    assert!(!w.people.characters[sov as usize].contains(&held), "{held} retired");

    // `remove_country_leader_role = { ideology = X }` in the character's scope.
    let (c, entry) = (0..w.st.n_countries as u16)
        .find_map(|c| {
            w.people.leader_roster[c as usize]
                .iter()
                .find(|e| w.people.character_data.by_id.contains_key(&e.leader.character))
                .map(|e| (c, e.clone()))
        })
        .expect("a roster leader with a character file");
    let before = w.people.leader_roster[c as usize].len();
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{} = {{ remove_country_leader_role = {{ ideology = {} }} }}", entry.leader.character, entry.ideology)),
        c,
    );
    assert!(w.people.leader_roster[c as usize].len() < before, "{} lost the {} role", entry.leader.character, entry.ideology);

    // `add_trait = { character = X trait = Y ideology = Z }` written in the country scope.
    let can = data.tag("CAN").unwrap();
    let before = crate::sim::world_day::checksum(&w);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_trait = { character = CAN_mackenzie_king trait = CAN_father_of_the_canadian_welfare_state ideology = liberalism }"),
        can,
    );
    assert_ne!(crate::sim::world_day::checksum(&w), before, "the trait reached Mackenzie King");
}

#[test]
fn global_variables_in_capitals_overlord_scopes_and_aircraft_stockpiles() {
    let (mut w, pol) = aircraft_stock_world();
    // `GLOBAL.name` is the global variable `global.name`.
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { GLOBAL.NORDIC_war_threshold = 3 }"), 0);
    assert_eq!(crate::script::conditions::trigger(&w, &script("check_variable = { global.NORDIC_war_threshold = 3 }"), 1), Some(true));
    // `overlord = { ... }` runs in the subject's overlord.
    w.diplomacy.subjects.overlord[1] = Some(0);
    crate::script::effect_dispatch::run_effects(&mut w, &script("overlord = { set_country_flag = told_by_subject }"), 1);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_flag = told_by_subject"), 0), Some(true));
    // Airframes count as the sim's aircraft kinds, convoys as convoys.
    let (cas, fighters, convoys) = (w.pools.cas[0], w.pools.fighters[0], w.pools.convoys[0]);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"add_equipment_to_stockpile = { type = small_plane_cas_airframe_1 amount = 50 producer = POL variant_name = "A-17" }
        add_equipment_to_stockpile = { type = medium_plane_fighter_airframe_1 amount = 20 producer = POL }
        add_equipment_to_stockpile = { type = convoy amount = 50 producer = POL }"#,
        ),
        0,
    );
    assert_eq!((w.pools.cas[0] - cas, w.pools.fighters[0] - fighters, w.pools.convoys[0] - convoys), (50, 20, 50));
    let a17 = w.equipment.equipment_designs[pol as usize].iter().find(|d| d.name == "A-17").expect("POL has the named CAS design").id;
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a17), 50);
    // `send_equipment` of an airframe moves planes not flying in a wing.
    w.air.wings.retain(|x| x.owner != 0);
    let (mine, theirs) = (w.pools.cas[0], w.pools.cas[1]);
    assert!(mine - 50 >= 25, "the initial anonymous reserve covers this category transfer");
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("send_equipment = { target = POL type = small_plane_cas_airframe amount = 25 }"),
        0,
    );
    assert_eq!((w.pools.cas[0], w.pools.cas[1]), (mine - 25, theirs + 25));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a17), 50, "category transfers draw anonymous reserves first");
    assert_eq!(w.air.air_service.aircraft_service.named_stock(pol, a17), 0);
    // Exhaust the remaining category stock to exercise the named part too.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("send_equipment = {{ target = POL type = small_plane_cas_airframe amount = {} }}", mine - 25)),
        0,
    );
    assert_eq!((w.pools.cas[0], w.pools.cas[1]), (0, theirs + mine));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a17), 0);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(pol, a17), 50, "the CAS archetype transfer preserves every A-17 identity");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn commanders_are_promoted_demoted_and_given_random_traits() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let general = (0..w.people.character_data.characters.len() as u32)
        .find(|&c| {
            w.people.characters[ger as usize].contains(&w.people.character_data.characters[c as usize].id)
                && w.people.character_data.characters[c as usize].leader.as_ref().is_some_and(|l| !l.is_field_marshal())
        })
        .unwrap();
    let marshal = |w: &World| w.people.character_data.characters[general as usize].leader.as_ref().map(|l| l.is_field_marshal());
    aoww_core::script::contract::effects(&mut w, &script("promote_leader = yes"), ger, Scope::Character(general));
    assert_eq!(marshal(&w), Some(true));
    assert_eq!(
        w.st.character_data.characters[general as usize].leader.as_ref().map(|l| l.is_field_marshal()),
        Some(false),
        "the game files stay as they are"
    );
    // Saved and rebuilt (v126).
    let bytes = crate::testkit::encode_world(&w).unwrap();
    let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_eq!(marshal(&loaded), Some(true));
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    aoww_core::script::contract::effects(&mut w, &script("demote_leader = yes"), ger, Scope::Character(general));
    assert_eq!(marshal(&w), Some(false));
    // One trait the commander lacks, from the list.
    let before: Vec<bool> =
        ["brave", "old_guard"].iter().map(|t| aoww_core::testkit::scenarios::unit_leader_has_trait(&w, general, t)).collect();
    aoww_core::script::contract::effects(&mut w, &script("add_random_trait = { brave old_guard }"), ger, Scope::Character(general));
    let after: Vec<bool> =
        ["brave", "old_guard"].iter().map(|t| aoww_core::testkit::scenarios::unit_leader_has_trait(&w, general, t)).collect();
    assert_eq!(after.iter().filter(|&&x| x).count(), before.iter().filter(|&&x| x).count() + 1);
    aoww_core::script::contract::effects(&mut w, &script("remove_unit_leader_role = yes"), ger, Scope::Character(general));
    assert_eq!(marshal(&w), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn ledger_triggers_read_the_advisor_roles_ledger() {
    let Some((w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let sov = data.tag("SOV").unwrap();
    let ch = |id: &str| *w.people.character_data.by_id.get(id).unwrap();
    // Judged in the character's scope through an `if` that sets a flag when it holds.
    let check = |c: u32, text: &str| {
        let mut x = w.clone();
        aoww_core::script::contract::effects(
            &mut x,
            &script(&format!("if = {{ limit = {{ {text} }} set_country_flag = ledger_ok }}")),
            sov,
            Scope::Character(c),
        );
        x.script_vars.flags[sov as usize].contains("ledger_ok")
    };
    // Zhukov's theorist role is `ledger = army` in SOV.txt.
    let zhukov = ch("SOV_georgy_zhukov");
    assert!(check(zhukov, "has_army_ledger = yes"));
    assert!(!check(zhukov, "has_navy_ledger = yes"));
    assert!(check(zhukov, "has_air_ledger = no"));
    assert!(w.people.character_data.characters.iter().flat_map(|c| &c.advisors).any(|a| a.ledger.as_deref() == Some("navy")));
}
