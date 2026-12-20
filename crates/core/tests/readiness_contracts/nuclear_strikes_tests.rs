//! Deferred regression fixtures for strike timing, collateral, scopes and saves.
//! Written during development; compilation/execution belongs to the combined run.
use aoww_core::country_ai::BuildingKind;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::template_of;
use aoww_core::testkit::scenarios::activate_army_ability;
use aoww_core::testkit::scenarios::add_victory_points;
use aoww_core::testkit::scenarios::choose_option;
use aoww_core::testkit::scenarios::connect_railways;
use aoww_core::testkit::scenarios::deploy_army_hq;
use aoww_core::testkit::scenarios::event_from_valid;
use aoww_core::testkit::scenarios::fire_events;
use aoww_core::testkit::scenarios::fire_state_on_action;
use aoww_core::testkit::scenarios::queue_repairs;
use aoww_core::testkit::scenarios::refresh_infra;
use aoww_core::testkit::scenarios::refresh_nuclear_supply_at;
use aoww_core::testkit::scenarios::state_used_slots;
use aoww_core::testkit::scenarios::supply_seeds;
use aoww_core::testkit::scenarios::tick_supply_disruption;
use aoww_data::army_ability_data;
use aoww_sim_land::support_companies::support_of;
use aoww_sim_naval_air::air_transport;
use std::collections::VecDeque;
use std::sync::Arc;

use aoww_core::testkit::scenarios::complete_project;
use aoww_core::testkit::scenarios::nuclear_war_support_loss;
use aoww_core::testkit::scenarios::repair_nuclear_building;
use aoww_core::testkit::scenarios::run_build_queue;
use aoww_core::testkit::scenarios::schedule_nuclear_strike;
use aoww_core::testkit::scenarios::state_nuclear_strikes;
use aoww_core::testkit::scenarios::tick_nuclear_strikes;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::synchronize_aircraft_service;
fn world() -> World {
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL", "HUN"], 1, 2);
    data.on_actions.actions.insert(
        "on_nuke_drop".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![script("set_country_flag = dropped FROM = { set_state_flag = nuked }")],
            events: Vec::new(),
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0)
}

#[test]
fn nuclear_consumption_is_atomic_and_detonation_is_once_after_two_hours() {
    let mut w = world();
    let target = w.capital[1];
    w.strategic.nuclear_stock[0] = [1, 0];
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(schedule_nuclear_strike(&mut w, 0, u32::MAX, 0, true).is_err());
    assert!(schedule_nuclear_strike(&mut w, 0, target.raw(), 1, true).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    schedule_nuclear_strike(&mut w, 0, target.raw(), 0, true).unwrap();
    assert_eq!(w.strategic.nuclear_stock[0], [0, 0]);
    assert!(tick_nuclear_strikes(&mut w, 1).is_empty());
    assert!(w.strategic.nuclear_history.is_empty());
    let _ = tick_nuclear_strikes(&mut w, 2);
    assert_eq!(w.strategic.nuclear_history.len(), 1);
    assert!(w.strategic.nuclear_strikes.is_empty());
    let after = aoww_core::sim::world_day::checksum(&w);
    let _ = tick_nuclear_strikes(&mut w, 24);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), after);
}

#[test]
fn extra_medics_nuclear_casualties_use_impact_hour_and_saved_paid_scope_once() {
    let (mut active, scope, hq_template, id) = aoww_core::testkit::hq::fixture();
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut active.st).border_war_traits);
    catalog.traits.get_mut("actual_unlock").unwrap().enabled_abilities.insert("extra_medics".into());
    catalog.abilities.insert(
        "extra_medics".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_EXTRA_MEDICS".into(),
            cost: 0.22,
            duration: 336,
            requires_deployed_hq: true,
            modifiers: [("casualty_trickleback".into(), 0.04)].into(),
            ..Default::default()
        },
    );
    let hoisted = active.capital[0].raw();
    deploy_army_hq(&mut active, CountryId(0), scope, hq_template, hoisted).unwrap();
    active.day = 3;
    active.event_queue.script_military_hour = Some(72);
    activate_army_ability(&mut active, CountryId(0), scope, "extra_medics").unwrap();
    let expires = active.army_command.army_ability_activations[0].expires_hour;
    let target = active
        .controller
        .iter()
        .enumerate()
        .find_map(|(p, &owner)| (owner == 0 && active.st.is_land(p) && p != active.capital[0].index()).then_some(p as u32))
        .unwrap();
    active.divisions.iter_mut().find(|d| d.id == id).unwrap().loc = target;
    assert_eq!(active.divisions.iter().filter(|d| d.loc == target).count(), 1);
    assert_eq!(support_of(&active, active.divisions.iter().find(|d| d.id == id).unwrap()).casualty_trickleback, 0.0);
    Arc::make_mut(&mut Arc::make_mut(&mut active.st).defines).nuclear_damage_range[0] = [0.5, 0.5];
    active.wars.declare(1, 0);
    let total = |w: &World| w.pools.manpower[0] * (FULL as i64 * 1000) + w.countries.trickle_carry[0];
    for due in [74, expires] {
        let mut paid = active.clone();
        paid.day = ((due - 2) / 24) as u32;
        paid.event_queue.script_military_hour = Some(due - 2);
        paid.strategic.nuclear_stock[1][0] = 1;
        schedule_nuclear_strike(&mut paid, 1, target, 0, true).unwrap();
        assert_eq!(paid.strategic.nuclear_stock[1][0], 0);
        assert_eq!(paid.strategic.nuclear_strikes[0].due_hour, due);
        let mut plain = paid.clone();
        plain.army_command.army_ability_activations.clear();
        // At a day-boundary impact, save the still-pending strike at that
        // boundary, after its prior-day launch and before tick(due).
        paid.day = (due / 24) as u32;
        let saved = aoww_core::testkit::encode_world_with_header(&paid).unwrap();
        let mut loaded = paid.clone();
        loaded.army_command.army_ability_activations.clear();
        loaded.strategic.nuclear_strikes.clear();
        aoww_core::testkit::decode_world(&mut loaded, saved).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&paid));
        let before = total(&paid);
        let d = *paid.divisions.iter().find(|d| d.id == id).unwrap();
        let manpower = template_of(&paid.training_state.templates, &d).unwrap().manpower_cost_from(&paid.st.unit_data);
        for w in [&mut paid, &mut plain, &mut loaded] {
            w.day = (due / 24) as u32;
            w.event_queue.script_military_hour = Some(due);
            tick_nuclear_strikes(w, due);
            assert_eq!(w.strategic.nuclear_history.len(), 1);
            assert!(w.strategic.nuclear_strikes.is_empty());
        }
        let lost = d.strength - paid.divisions.iter().find(|d| d.id == id).unwrap().strength;
        assert!(lost > 0);
        assert_eq!(paid.strategic.nuclear_history[0].strength_damage, lost as i64);
        assert_eq!(plain.divisions.iter().find(|d| d.id == id).unwrap().strength, d.strength - lost);
        let expected = if due < expires { lost as i64 * manpower * 40 } else { 0 };
        assert_eq!(total(&paid) - before, expected, "the impact clock, not launch time, controls the timed unit modifier");
        assert_eq!(total(&plain), before, "no hospital/ability cannot create returned men");
        for w in [&mut paid, &mut loaded] {
            let checksum = aoww_core::sim::world_day::checksum(w);
            tick_nuclear_strikes(w, due);
            assert_eq!(aoww_core::sim::world_day::checksum(w), checksum, "replaying the deadline cannot return casualties twice");
            // Full saves use the completed-day clock; an impact at hour 74
            // cannot be serialized while the persisted day still denotes 72.
            w.day = due.div_ceil(24) as u32;
            w.event_queue.script_military_hour = None;
        }
        assert_eq!(aoww_core::testkit::world_bytes(&paid), aoww_core::testkit::world_bytes(&loaded));
    }
}

#[test]
fn script_state_target_prefers_an_enemy_and_bad_operands_do_not_consume_stock() {
    let mut w = world();
    let state = 0;
    let enemy = w.st.states[state].provinces[1];
    declare_war(&mut w, CountryId(0), CountryId(1));
    w.controller[enemy as usize] = aoww_types::CountryId(1);
    w.strategic.nuclear_stock[0] = [2, 2];
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("launch_nuke = {{ state = {id} use_nuke = yes }}")), 0);
    assert_eq!(w.strategic.nuclear_strikes[0].target, enemy);
    assert_eq!(w.strategic.nuclear_stock[0], [1, 2]);
    for source in [
        "launch_nuke = { province = -1 use_nuke = yes }",
        "launch_nuke = { state = -1 use_nuke = yes }",
        "launch_nuke = { province = 1 nuke_type = { invalid = yes } use_nuke = yes }",
        "launch_nuke = { province = 1 controller = { tag = POL } use_nuke = yes }",
        "launch_nuke = { state = 1 province = 1 use_nuke = yes }",
    ] {
        let before = aoww_core::sim::world_day::checksum(&w);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(source), 0);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "{source}");
    }
}

#[test]
fn normal_blast_hits_current_occupants_including_friendly_units_thermo_hits_the_state() {
    for kind in [0, 1] {
        let mut w = world();
        w.divisions.clear();
        let state = aoww_core::sim::world_map_state::state_of_province(&w, w.capital[1].raw()).unwrap();
        let target = w.st.states[state].provinces[0];
        let neighbour = w.st.states[state].provinces[1];
        let elsewhere = w.capital[2];
        for (owner, p) in [(0, target), (1, target), (1, neighbour), (2, elsewhere.raw())] {
            let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), p, DivisionKind::Infantry, 0);
            d.strength = FULL;
            d.org = FULL;
            w.divisions.push(d);
        }
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).nuclear_damage_range[kind as usize] = [0.5, 0.5];
        schedule_nuclear_strike(&mut w, 0, target, kind, false).unwrap();
        let _ = tick_nuclear_strikes(&mut w, 2);
        assert_eq!((w.divisions[0].strength, w.divisions[1].strength), (FULL / 2, FULL / 2));
        assert_eq!(w.divisions[2].strength, if kind == 1 { FULL / 2 } else { FULL });
        assert_eq!(w.divisions[3].strength, FULL);
        assert_eq!(w.divisions[0].org, FULL / 2);
        assert_eq!(w.strategic.nuclear_history[0].strength_damage, FULL as i64 / 2 * if kind == 1 { 3 } else { 2 });
    }
}

#[test]
fn impact_uses_the_current_controller_and_state_from_and_restores_prior_scope() {
    let mut w = world();
    let target = w.capital[1];
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target.raw()).unwrap();
    schedule_nuclear_strike(&mut w, 0, target.raw(), 0, false).unwrap();
    w.controller[target.index()] = aoww_types::CountryId(2);
    w.event_queue.script_from = 1;
    w.event_queue.script_from_state = 0;
    let _ = tick_nuclear_strikes(&mut w, 2);
    assert_eq!(w.strategic.nuclear_history[0].victim, 2);
    assert!(w.script_vars.flags[0].contains("dropped"));
    assert!(w.script_vars.state_flags[state].contains("nuked"));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (1, 0));
}

#[test]
fn damaged_levels_keep_slots_and_caps_and_repair_requires_current_control() {
    let mut w = world();
    let state = 0;
    let p = w.st.states[state].provinces[0];
    w.buildings.state_dock[state] = 3;
    w.buildings.state_air_base[state] = 10;
    w.buildings.coastal_forts[p as usize] = 4;
    let slots = state_used_slots(&w, state);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, 0, BuildingKind::Dockyard, 2);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, 0, BuildingKind::AirBase, 3);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, p, BuildingKind::CoastalFort, 4);
    assert_eq!(state_used_slots(&w, state), slots);
    assert_eq!(aoww_core::country_ai::free_slots(&w, 0, state as u32, BuildingKind::AirBase), 0);
    assert!(!repair_nuclear_building(&mut w, CountryId(1), state as u32, 0, BuildingKind::AirBase));
    let queued = queue_repairs(&mut w, 0);
    assert!(queued >= 9);
    assert_eq!(queue_repairs(&mut w, 0), 0);
    assert!(repair_nuclear_building(&mut w, CountryId(0), state as u32, 0, BuildingKind::AirBase));
    assert_eq!(w.buildings.state_air_base[state], 8);
    let damaged = w.strategic.nuclear_building_damage.iter().find(|d| d.kind == BuildingKind::AirBase).unwrap();
    assert_eq!(damaged.levels, 2);
}

#[test]
fn a_deadline_elsewhere_keeps_daily_land_damage_carry_and_experience() {
    let mut original = world();
    original.divisions.retain(|d| d.owner != 2);
    declare_war(&mut original, CountryId(0), CountryId(1));
    let mut split = original.clone();
    let hoisted = split.capital[2].raw();
    schedule_nuclear_strike(&mut split, 2, hoisted, 0, false).unwrap();
    aoww_core::testkit::steps::rebuild_front(&mut original);
    aoww_core::testkit::steps::rebuild_front(&mut split);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    pool.install(|| aoww_core::testkit::steps::hours(&mut original));
    pool.install(|| aoww_core::testkit::steps::hours(&mut split));
    let divisions = |w: &World| w.divisions.iter().map(|d| (d.id, d.loc, d.next, d.org, d.strength, d.exp)).collect::<Vec<_>>();
    assert_eq!(divisions(&original), divisions(&split));
    assert_eq!(original.experience.army_experience, split.experience.army_experience);
    assert_eq!(original.combat.dmg_carry, split.combat.dmg_carry);
    assert_eq!(original.army_command.front_line, split.army_command.front_line);
}

#[test]
fn state_from_survives_event_delivery_player_queue_and_option_effects() {
    let mut w = world();
    let target = w.capital[1];
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target.raw()).unwrap();
    let events = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    events.insert("nuke.scope".into(), 0);
    events.events.push(aoww_core::events::EventDef {
        id: "nuke.scope".into(),
        news: false,
        state: false,
        leader: false,
        once_marker: "test_once".into(),
        random_tag: None,
        trigger: Some(script("FROM = { has_state_flag = nuked }")),
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: "test".into(),
        desc: "test".into(),
        picture: None,
        hidden: false,
        immediate: Some(script("FROM = { set_state_flag = immediate }")),
        after: Some(script("FROM = { set_state_flag = after }")),
        options: vec![aoww_core::events::EventOption {
            name: "accept".into(),
            ai_chance: None,
            trigger: Some(script("FROM = { has_state_flag = immediate }")),
            effects: script("FROM = { set_state_flag = chosen }"),
        }],
    });
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions)
        .actions
        .get_mut("on_nuke_drop")
        .unwrap()
        .events
        .push(aoww_core::pdx::ScriptValue::Scalar("nuke.scope".into()));
    w.focus.manual[0] = true;
    fire_state_on_action(&mut w, "on_nuke_drop", 0, state);
    fire_events(&mut w);
    let (event, from) = *w.event_queue.player_events[0].front().unwrap();
    assert_eq!(aoww_core::sim::event_from_state(from), Some(state));
    assert_eq!(aoww_core::testkit::scenarios::event_choices(&mut w, event, 0, from), vec![0]);
    let mut writer = Bin::writer();
    writer.header(&mut Header::default());
    writer.vec_len(&mut w.event_queue.player_events, w.st.n_countries);
    let mut restored = w.clone();
    restored.event_queue.player_events.fill(VecDeque::new());
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut Header::default());
    reader.vec_len(&mut restored.event_queue.player_events, restored.st.n_countries);
    assert!(!reader.is_err());
    assert_eq!(restored.event_queue.player_events[0].front(), Some(&(event, from)));
    restored.event_queue.script_from = 2;
    restored.event_queue.script_from_state = 0;
    choose_option(&mut restored, event, 0, from, 0);
    assert!(restored.script_vars.state_flags[state].contains("chosen") && restored.script_vars.state_flags[state].contains("after"));
    assert_eq!((restored.event_queue.script_from, restored.event_queue.script_from_state), (2, 0));
    assert!(!event_from_valid(&restored, 0xfffe));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn installed_nuclear_damage_and_delay_defines_are_loaded() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(defines.nuke_delay_hours, 2);
    assert_eq!(defines.nuclear_damage_range, [[0.1, 0.9], [0.6, 0.9]]);
    assert_eq!(defines.nuclear_war_support, [[0.2, 3.0]; 2]);
}

#[test]
fn conventional_nukes_destroy_grounded_planes_at_the_physical_airport_and_not_the_capital() {
    for hit_airport in [false, true] {
        let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
        let def = data.states.iter().find(|s| s.owner == Some(1)).unwrap();
        let airport = def.provinces[1];
        let mut map = aoww_core::testkit::grid_map(12, 4, 0);
        map.air_bases.insert(def.id, aoww_core::map::AirBaseLocation { province: airport, position: map.centroid[airport as usize] });
        let mut w = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
        let state = aoww_core::sim::world_map_state::state_of_province(&w, airport).unwrap();
        let capital = w.st.states[state].capital;
        assert_ne!(airport, capital);
        w.air.wings.clear();
        w.pools.bombers.fill(0);
        w.air.air_service.aircraft_service = Default::default();
        w.pools.bombers[1] = 10;
        let wing = new_wing(&mut w, CountryId(1), state as u16, AirWingType::StrategicBomber, 10);
        let id = wing.id;
        w.air.wings.push(wing);
        w.buildings.state_air_base[state] = 3;
        assert_eq!(aoww_core::testkit::scenarios::raid_building_level(&w, capital, "air_base"), 0);
        assert_eq!(aoww_core::testkit::scenarios::raid_building_level(&w, airport, "air_base"), 3);
        schedule_nuclear_strike(&mut w, 0, if hit_airport { airport } else { capital }, 0, false).unwrap();
        let _ = tick_nuclear_strikes(&mut w, 2);
        assert_eq!(w.strategic.nuclear_history[0].aircraft_lost, if hit_airport { 10 } else { 0 });
        assert_eq!(w.air.wings.iter().find(|wing| wing.id == id).unwrap().count, if hit_airport { 0 } else { 10 });
        assert_eq!(w.buildings.state_air_base[state], if hit_airport { 0 } else { 3 });
    }
}

#[test]
fn nuclear_collateral_destroys_preparing_raid_cargo_before_cancelling_its_primary_wing() {
    use aoww_core::sim::raids::ActiveRaid;
    use aoww_core::sim::raids::RaidCargo;
    use aoww_core::sim::raids::RaidUnit;
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    data.raids = Arc::new(
        aoww_core::raids::RaidData::from_texts(
            &["test_category = { intel_source = air }"],
            &["test_raid = { category = test_category starting_point = { types = { air_base } } target_type = { province = any }
            unit_requirements = { equipment = { type = strat_bomber_equipment amount = { min = 1 } } }
            additional_equipment = { strat_bomber_equipment = 5 } }"],
        )
        .unwrap(),
    );
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, w.capital[1].raw()).unwrap();
    let airport = aoww_core::sim::raids::setup::air_base_location(&w, state).unwrap().province;
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.bombers.fill(0);
    w.pools.bombers[1] = 15;
    let primary = new_wing(&mut w, CountryId(1), state as u16, AirWingType::StrategicBomber, 10);
    let cargo = new_wing(&mut w, CountryId(1), state as u16, AirWingType::StrategicBomber, 5);
    w.war.conflicts.active_raids.push(ActiveRaid {
        id: 1,
        actor: 1,
        victim: 0,
        target: w.capital[0].raw(),
        source: airport,
        unit: RaidUnit { kind: RaidUnit::WING, id: primary.id },
        cargo: vec![RaidCargo { equipment: "strat_bomber_equipment".into(), amount: 5, wing: Some(cargo.id), ..Default::default() }],
        ..Default::default()
    });
    w.war.conflicts.next_raid_id = 2;
    w.air.wings.extend([primary, cargo]);
    synchronize_aircraft_service(&mut w).unwrap();
    schedule_nuclear_strike(&mut w, 0, airport, 0, false).unwrap();
    let _ = tick_nuclear_strikes(&mut w, 2);
    assert_eq!(w.strategic.nuclear_history[0].aircraft_lost, 15);
    assert_eq!(w.pools.bombers[1], 0);
    assert!(w.war.conflicts.active_raids.is_empty());
    assert!(w.air.wings.iter().all(|wing| wing.count == 0));
}

fn service_building_world() -> (World, usize, u32, u32) {
    let mut data = aoww_core::testkit::grid_data(12, 3, &["GER", "POL", "HUN"], 1, 2);
    let state = data.states.iter().position(|s| s.owner == Some(1)).unwrap();
    let provinces = &data.states[state].provinces;
    let port = provinces[provinces.len() - 2];
    let other = provinces[provinces.len() - 1];
    data.states[state].naval_bases = vec![(port, 4), (other, 2)];
    let mut map = aoww_core::testkit::grid_map(12, 4, 1);
    map.supply_nodes = vec![(1, port), (1, other)];
    let mut w = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    let route = aoww_core::sim::supply::railway::railway_build_route(&w, 1, w.capital[1].raw(), port).unwrap();
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &route, 3));
    (w, state, port, other)
}

#[test]
fn nuclear_ports_and_hubs_follow_weapon_scope_without_mutating_starting_levels() {
    for kind in [0, 1] {
        let (mut w, state, port, other) = service_building_world();
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).nuclear_damage_range[kind as usize] = [0.5, 0.5];
        schedule_nuclear_strike(&mut w, 0, port, kind, false).unwrap();
        let _ = tick_nuclear_strikes(&mut w, 2);
        assert_eq!(aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), 2);
        assert_eq!(aoww_core::sim::nuclear_strikes::supply_hub_level(&w, port), 0);
        assert_eq!(aoww_core::sim::nuclear_strikes::naval_base_level(&w, other), if kind == 1 { 1 } else { 2 });
        assert_eq!(aoww_core::sim::nuclear_strikes::supply_hub_level(&w, other), if kind == 1 { 0 } else { 1 });
        assert_eq!((w.st.naval_bases[port as usize], w.st.naval_bases[other as usize]), (4, 2));
        assert!(w.st.hub[port as usize] && w.st.hub[other as usize]);
        let port_damage =
            w.strategic.nuclear_building_damage.iter().find(|d| d.kind == BuildingKind::NavalBase && d.province == port).unwrap();
        assert_eq!((port_damage.state, port_damage.levels), (state as u32, 2));
    }
}

#[test]
fn nuclear_port_and_hub_damage_caps_repeated_hits_and_rejects_wrong_state() {
    let (mut w, state, port, _) = service_building_world();
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, 0, port, BuildingKind::NavalBase, u32::MAX);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, u32::MAX, BuildingKind::SupplyHub, 1);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::Radar, 1);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    for _ in 0..3 {
        aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::NavalBase, u32::MAX);
        aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::SupplyHub, u32::MAX);
    }
    assert_eq!(
        (aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), aoww_core::sim::nuclear_strikes::supply_hub_level(&w, port)),
        (0, 0)
    );
    assert_eq!(w.strategic.nuclear_building_damage.iter().map(|d| d.levels as u32).sum::<u32>(), 5);
    assert_eq!(
        (aoww_core::sim::nuclear_strikes::naval_base_level(&w, u32::MAX), aoww_core::sim::nuclear_strikes::supply_hub_level(&w, u32::MAX)),
        (0, 0)
    );
}

#[test]
fn nuclear_port_and_hub_repairs_follow_province_control_in_a_divided_state() {
    let (mut w, state, port, _) = service_building_world();
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::NavalBase, 2);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::SupplyHub, 1);
    // The state capital is held by Poland; Hungary holds the physical port.
    w.controller[port as usize] = aoww_types::CountryId(2);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, state), 1);
    assert!(!repair_nuclear_building(&mut w, CountryId(1), state as u32, port, BuildingKind::NavalBase));
    assert_eq!(queue_repairs(&mut w, 2), 3);
    assert_eq!(queue_repairs(&mut w, 2), 0);
    assert!(w.production.build_queue[2].iter().all(|p| p.repair && p.state == state as u32 && p.province == port));
    for project in w.production.build_queue[2].clone() {
        assert!(complete_project(&mut w, 2, project));
    }
    assert_eq!(
        (aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), aoww_core::sim::nuclear_strikes::supply_hub_level(&w, port)),
        (4, 1)
    );
    assert!(w.strategic.nuclear_building_damage.is_empty());
    assert!(!repair_nuclear_building(&mut w, CountryId(2), state as u32, port, BuildingKind::SupplyHub));
}

#[test]
fn province_controlled_nuclear_repairs_survive_the_actual_construction_queue() {
    let (mut w, state, port, _) = service_building_world();
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::NavalBase, 2);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::SupplyHub, 1);
    w.controller[port as usize] = aoww_types::CountryId(2);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, state), 1);
    assert_eq!(queue_repairs(&mut w, 2), 3);
    for project in &mut w.production.build_queue[2] {
        project.progress = i64::MAX / 4;
    }
    run_build_queue(&mut w, 2, 45);
    assert!(w.production.build_queue[2].is_empty());
    assert!(w.strategic.nuclear_building_damage.is_empty());
    assert_eq!(
        (aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), aoww_core::sim::nuclear_strikes::supply_hub_level(&w, port)),
        (4, 1)
    );
}

#[test]
fn nuclear_service_damage_disables_live_port_capacity_and_supply_origins_until_repaired() {
    let (mut w, state, port, _) = service_building_world();
    assert_ne!(w.capital[1], port, "capital supply has its own source semantics");
    connect_railways(&mut w);
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(1), port), 4);
    assert!(supply_seeds(&w).iter().any(|&(p, _)| p == port));
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::NavalBase, 4);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::SupplyHub, 1);
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(1), port), 0);
    assert!(!supply_seeds(&w).iter().any(|&(p, _)| p == port));
    tick_supply_disruption(&mut w);
    assert_eq!(
        (aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), aoww_core::sim::nuclear_strikes::supply_hub_level(&w, port)),
        (0, 0),
        "daily disruption recovery is not physical repair"
    );
    assert!(repair_nuclear_building(&mut w, CountryId(1), state as u32, port, BuildingKind::SupplyHub));
    assert!(supply_seeds(&w).iter().any(|&(p, _)| p == port));
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(1), port), 0);
    assert!(repair_nuclear_building(&mut w, CountryId(1), state as u32, port, BuildingKind::NavalBase));
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(1), port), 1);
}

#[test]
fn nuclear_hourly_supply_refresh_replays_existing_drops_without_extra_sorties_or_fuel() {
    let mut w = world();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, w.capital[1].raw()).unwrap();
    let target = *w.st.states[state].provinces.last().unwrap();
    w.divisions.clear();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), target, DivisionKind::Infantry, 0);
    w.divisions.push(d);
    aoww_core::testkit::scenarios::supply(&mut w);
    let ground = w.supply[target as usize];
    let demand = w.logistics.supply_demand.clone();
    w.pools.transports[1] = 10;
    w.pools.fuel[1] = 1_000;
    let mut wing = new_wing(&mut w, CountryId(1), state as u16, AirWingType::Transport, 10);
    wing.mission = AirMission::AirSupply;
    let id = wing.id;
    w.air.wings.push(wing);
    w.air.supply_drops.push(air_transport::AirSupplyDrop {
        wing: id,
        owner: 1,
        province: target,
        dropped_hour: 0,
        expires_hour: 3,
        supply: 1_000,
    });
    let drops = w.air.supply_drops.clone();
    let sorties = w.logistics.transit.transport_sorties.clone();
    refresh_nuclear_supply_at(&mut w, 2);
    let expected = ground.saturating_add(1_000).min(ground.max(demand[target as usize]));
    assert_eq!(w.supply[target as usize], expected);
    refresh_nuclear_supply_at(&mut w, 2);
    assert_eq!(w.supply[target as usize], expected, "replaying the hourly cache never doubles capacity");
    assert_eq!(w.air.supply_drops, drops);
    assert_eq!(w.logistics.transit.transport_sorties, sorties);
    assert_eq!((w.pools.fuel[1], w.air.wings.iter().find(|w| w.id == id).unwrap().count), (1_000, 10));
    w.divisions[0].loc = w.capital[1].raw();
    refresh_nuclear_supply_at(&mut w, 3);
    assert_eq!(w.supply[target as usize], ground, "a drop expires at its exact hour");
    let mut moved_demand = demand.clone();
    moved_demand[w.capital[1].index()] += moved_demand[target as usize];
    moved_demand[target as usize] = 0;
    assert_eq!(w.logistics.supply_demand, moved_demand, "hourly refresh follows the moved division while conserving demand");
}

#[test]
fn nuclear_service_damage_round_trips_and_refuses_v155_without_losing_starting_identity() {
    let (mut w, state, port, _) = service_building_world();
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::NavalBase, 3);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, port, BuildingKind::SupplyHub, 1);
    let before = aoww_core::sim::world_day::checksum(&w);
    let mut writer = Bin::writer();
    writer.header(&mut Header::default());
    state_nuclear_strikes(&mut w, &mut writer);
    let bytes = writer.written().unwrap();
    let mut restored = w.clone();
    restored.strategic.nuclear_building_damage.clear();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut Header::default());
    state_nuclear_strikes(&mut restored, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), before);
    assert_eq!(
        (
            aoww_core::sim::nuclear_strikes::naval_base_level(&restored, port),
            aoww_core::sim::nuclear_strikes::supply_hub_level(&restored, port)
        ),
        (1, 0)
    );
}

#[test]
fn nuclear_war_support_uses_preimpact_infrastructure_vp_weapon_defines_and_actual_available_support() {
    for kind in [0, 1] {
        for (infrastructure, vp, available, expected) in
            [(5, 3, 900, 200), (5, 9, 900, 200), (2, 1, 900, 27), (0, 3, 900, 0), (5, 0, 900, 0), (5, 3, 17, 17)]
        {
            let mut w = world();
            let target = w.capital[1];
            let state = aoww_core::sim::world_map_state::state_of_province(&w, target.raw()).unwrap();
            let provinces = w.st.states[state].provinces.clone();
            for p in provinces {
                Arc::make_mut(&mut w.st).infra[p as usize] = infrastructure;
            }
            refresh_infra(&mut w);
            let delta = vp - aoww_core::sim::value_flags::vp_of(&w, target.index());
            add_victory_points(&mut w, target.raw(), delta);
            w.politics.war_support[1] = available;
            w.politics.war_support[0] = 800;
            w.politics.war_support[2] = 700;
            schedule_nuclear_strike(&mut w, 0, target.raw(), kind, false).unwrap();
            let _ = tick_nuclear_strikes(&mut w, 2);
            assert_eq!(w.politics.war_support[1], available - expected, "kind={kind}, infra={infrastructure}, vp={vp}");
            assert_eq!(w.strategic.nuclear_history[0].war_support_lost, expected as u16);
            assert_eq!((w.politics.war_support[0], w.politics.war_support[2]), (800, 700));
        }
    }
    let mut w = world();
    let target = w.capital[1];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).nuclear_war_support[1] = [0.1, 6.0];
    assert_eq!(nuclear_war_support_loss(&w, target.raw(), 1), 50, "3/5 infrastructure and 5/6 VP scale the weapon's own 10% maximum");
    schedule_nuclear_strike(&mut w, 0, target.raw(), 1, false).unwrap();
    w.controller[target.index()] = aoww_types::CountryId(2);
    w.politics.war_support[1] = 900;
    w.politics.war_support[2] = 70;
    let _ = tick_nuclear_strikes(&mut w, 2);
    assert_eq!((w.politics.war_support[1], w.politics.war_support[2]), (900, 20));
    assert_eq!((w.strategic.nuclear_history[0].victim, w.strategic.nuclear_history[0].war_support_lost), (2, 50));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn installed_nuclear_port_hub_and_infrastructure_building_limits_are_loaded() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let buildings = aoww_core::buildings::load(&dir.join("common/buildings")).unwrap();
    let port = &buildings.defs[BuildingKind::NavalBase.vanilla_id()];
    assert!(port.is_naval_base && port.only_coastal && port.is_provincial);
    assert_eq!((port.base_cost, port.icon_frame, port.province_max), (5_000, 6, 10));
    let hub = &buildings.defs[BuildingKind::SupplyHub.vanilla_id()];
    assert!(hub.is_supply_node && hub.is_provincial);
    assert_eq!((hub.base_cost, hub.icon_frame, hub.province_max), (20_000, 15, 1));
    assert_eq!(buildings.defs["infrastructure"].state_max, 5);
}
