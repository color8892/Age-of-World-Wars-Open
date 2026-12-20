use aoww_core::testkit::raid::*;
// Physical raid reservations, visibility, outcome scopes and persistence. Execution is deferred.
use aoww_core::save::Bin;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::KINDS;
use aoww_core::sim::NONE;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_readiness;
use aoww_core::sim::raid_routes::raid_path;
use aoww_core::sim::raids::RaidUnit;
use aoww_core::testkit::scenarios::cancel_raid;
use std::collections::BTreeMap;
use std::sync::Arc;

use aoww_core::testkit::scenarios::raidable_convoys;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::scenarios::state_aircraft_service;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;

#[test]
fn cancelling_returns_stock_and_command_power_and_restores_orders() {
    let (mut w, unit, source, target) = world();
    let d = w.divisions.iter_mut().find(|d| d.id == unit.id).unwrap();
    d.manual = false;
    d.front = aoww_types::CountryId(1);
    d.order = target;
    let cp = w.experience.command_power[0];
    let cap = aoww_core::sim::world_country::command_power_cap(&w, 0);
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[0][1]), (80, 90));
    assert_eq!(aoww_core::sim::world_country::command_power_cap(&w, 0), cap - 1_000);
    assert_eq!(w.experience.command_power[0], cp - 1_000);
    assert!(aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).is_err());
    cancel_raid(&mut w, 0, id).unwrap();
    assert_eq!(
        (
            w.equipment.stockpiles[0][0],
            w.equipment.stockpiles[0][1],
            w.experience.command_power[0],
            aoww_core::sim::world_country::command_power_cap(&w, 0)
        ),
        (100, 100, cp, cap)
    );
    let d = w.divisions.iter().find(|d| d.id == unit.id).unwrap();
    assert_eq!((d.manual, d.front, d.order), (false, aoww_types::CountryId(1), target));
    assert!(cancel_raid(&mut w, 0, id).is_err(), "no second refund");
}

#[test]
fn missing_essential_stock_and_unauthorized_cancel_are_atomic() {
    let (mut w, unit, source, target) = world();
    w.equipment.stockpiles[0][1] = 9;
    let before = aoww_core::sim::save_state::saved_state_hash(&w);
    assert!(aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).is_err());
    assert_eq!(aoww_core::sim::save_state::saved_state_hash(&w), before);
    w.equipment.stockpiles[0][1] = 10;
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    let before = aoww_core::sim::save_state::saved_state_hash(&w);
    assert!(cancel_raid(&mut w, 1, id).is_err());
    assert_eq!(aoww_core::sim::save_state::saved_state_hash(&w), before);
}

#[test]
fn successful_return_keeps_deficits_applies_scopes_and_records_one_cooldown() {
    let (mut w, unit, source, target) = world();
    let original = *w.divisions.iter().find(|d| d.id == unit.id).unwrap();
    w.equipment
        .equipment_deficits
        .insert(unit.id, equipment_readiness::EquipmentDeficit { division: unit.id, strength: original.strength, missing: [1; KINDS] });
    let pp = w.politics.political_power[1];
    // The cooldown runs from the outcome; keep it longer than this fixture's 67-day return.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].cooldown_days = Some(365);
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.war.conflicts.active_raids[0].remaining_hours = 1;
    w.war.conflicts.active_raids[0].travel = None; // shortened fixture flight, no invented frozen stats
    w.war.conflicts.active_raids[0].route = None;
    w.event_queue.script_military_hour = Some(1);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 1);
    assert!(w.war.conflicts.active_raids[0].returning);
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    complete_return(&mut w, id);
    let d = w.divisions.iter().find(|d| d.id == unit.id).unwrap();
    assert_eq!(
        (d.org, d.strength),
        (original.org - (original.org as f64 * 0.25).round() as i32, original.strength - (original.strength as f64 * 0.25).round() as i32)
    );
    assert!(w.equipment.equipment_deficits.contains_key(&unit.id), "travel must not repair missing gear");
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[0][1]), (90, 100), "only half the additional gear was lost");
    assert_eq!(w.politics.political_power[1] - pp, 700);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = raid_actor"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = raid_victim"), 1), Some(true));
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    assert_eq!(w.war.conflicts.raid_history[0].id, id);
    assert!(aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).is_err());
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
}

#[test]
fn malformed_catalog_numbers_and_outcome_ratios_are_rejected() {
    for replacement in ["command_power = nope", "command_power = -1", "command_power = nan"] {
        let source = TYPE.replace("command_power = 10", replacement);
        assert!(aoww_core::raids::RaidData::from_texts(&[CATEGORY], &[&source]).is_err());
    }
    let source = TYPE.replace("destroy_additional_equipment = 0.5", "destroy_additional_equipment = 1.5");
    assert!(aoww_core::raids::RaidData::from_texts(&[CATEGORY], &[&source]).is_err());
}

#[test]
fn raid_clock_charges_elapsed_hours_once_and_daily_preparation_does_not_move_a_flight() {
    let (mut w, unit, source, target) = world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].speed_multiplier = 20.0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).raid_unit_speed_multiplier = 1.0;
    w.event_queue.script_military_hour = Some(7);
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    let duration = w.war.conflicts.active_raids[0].remaining_hours;
    assert!(duration > 1);
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, duration);
    w.event_queue.script_military_hour = Some(8);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 8);
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, duration - 1);
    let hash = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 8);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
    let arrival = 7 + duration as u64;
    w.event_queue.script_military_hour = Some(arrival - 1);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, arrival - 1);
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, 1);
    assert!(w.war.conflicts.raid_history.is_empty());
    w.event_queue.script_military_hour = Some(arrival);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, arrival);
    assert!(w.war.conflicts.active_raids[0].returning);
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    complete_return(&mut w, id);
    assert!(w.war.conflicts.active_raids.is_empty());
    assert_eq!(w.war.conflicts.raid_history[0].hour, arrival);
    let hash = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, arrival);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
}

#[test]
fn a_same_day_raid_outcome_schedules_its_nuke_from_the_actual_arrival_hour() {
    let (mut w, unit, source, target) = world();
    let mut catalog = (*w.st.raids).clone();
    let def = &mut catalog.types[0];
    def.speed_multiplier = 1_000_000.0;
    def.outcomes[2].actor_effects = Some(script("launch_nuke = { province = var:target_province }"));
    Arc::make_mut(&mut w.st).raids = Arc::new(catalog);
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, 1);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    pool.install(|| aoww_core::testkit::steps::hours(&mut w));
    assert_eq!(w.war.conflicts.raid_history[0].hour, 1);
    assert_eq!(w.strategic.nuclear_history.len(), 1);
    assert_eq!((w.strategic.nuclear_history[0].strike.launched_hour, w.strategic.nuclear_history[0].strike.due_hour), (1, 3));
    assert!(w.strategic.nuclear_strikes.is_empty());
    assert!(w.war.conflicts.active_raids.is_empty());
}

fn named_air_raid() -> (World, RaidUnit, u32, u32) {
    use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
    use aoww_core::aircraft_service_runtime::ServiceRole;
    use aoww_core::aircraft_service_runtime::ServiceSnapshot;
    use aoww_core::aircraft_service_runtime::WingEntry;
    let (mut w, _, source, target) = world();
    let mut catalog = (*w.st.raids).clone();
    catalog.types[0].unit_requirements = vec![aoww_core::raids::UnitRequirement {
        equipment_types: vec!["test_plane".into()],
        amount: aoww_core::raids::Bounds { min: 2.0, max: None },
        ..Default::default()
    }];
    Arc::make_mut(&mut w.st).raids = Arc::new(catalog);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).raid_unit_speed_multiplier = 1.0;
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.fighters[0] = 2;
    for (id, speed, range) in [(101, 400.0, 1_000.0), (102, 200.0, 600.0)] {
        let mut d = equipment_designs::EquipmentDesign { id, ready: true, kind: Some(EquipmentType::Fighter), ..Default::default() };
        d.plan.equipment = "test_plane".into();
        d.plan.ic_cost = 100;
        d.plan.stats = [("air_attack", 1.0), ("air_defence", 1.0), ("air_agility", 1.0), ("maximum_speed", speed), ("air_range", range)]
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect();
        w.equipment.equipment_designs[0].push(d);
    }
    let hoisted = aoww_core::sim::world_map_state::state_of_province(&w, source).unwrap() as u16;
    let wing = new_wing(&mut w, CountryId(0), hoisted, AirWingType::Fighter, 2);
    let unit = RaidUnit { kind: RaidUnit::WING, id: wing.id };
    w.air.wings.push(wing);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        wings: vec![WingEntry { wing: unit.id, owner: 0, role: ServiceRole::Fighter, batches: vec![(Some(101), 1), (Some(102), 1)] }],
        ..Default::default()
    })
    .unwrap();
    (w, unit, source, target)
}

#[test]
fn raid_range_and_speed_use_each_physical_model_and_launch_rechecks_changed_stats() {
    let (mut w, unit, source, target) = named_air_raid();
    let def = &w.st.raids.types[0];
    let t = aoww_core::sim::raids::execution::raid_travel(&w, 0, def, source, target, unit, &[]).unwrap();
    assert_eq!((t.range_km, t.speed_kmh), (Some(600.0), 200.0));
    assert_eq!(t.hours, (t.distance_km / 200.0).ceil().max(1.0) as u32);
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == 102).unwrap().plan.stats.insert("air_range".into(), 1.0);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("actual unit range"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == 102).unwrap().plan.stats.insert("air_range".into(), 600.0);
    w.countries.country_mods[0].air_range_factor = 1.0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].range_factor = 2.0;
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    assert_eq!(w.war.conflicts.active_raids[0].travel.unwrap().range_km, Some(2_400.0));
}

#[test]
fn wing_candidates_use_the_airport_and_launch_refuses_its_loss() {
    let (mut w, unit, source, target) = named_air_raid();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, source).unwrap();
    let other = *w.st.states[state].provinces.iter().find(|&&p| p != source).unwrap();
    assert!(aoww_core::sim::raids::setup::raid_create_error(&w, 0, 0, target, other, unit, 0).unwrap().contains("starting point"));
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    w.controller[source as usize] = aoww_types::CountryId(1);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("starting point"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn max_distance_is_applied_in_path_units_and_naval_commando_range_is_not_unlimited() {
    let (mut w, unit, source, target) = world();
    let distance =
        aoww_core::sim::raids::execution::raid_travel(&w, 0, &w.st.raids.types[0], source, target, unit, &[]).unwrap().distance_km;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].max_distance = Some(distance / aoww_core::map::KM_PER_PIXEL + 0.01);
    assert!(aoww_core::sim::raids::setup::raid_create_error(&w, 0, 0, target, source, unit, 0).is_none());
    let (mut w, unit, source, target) = coastal_raid();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].arrow = "naval".into();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).raid_naval_commando_distance = 1.0;
    assert!(aoww_core::sim::raids::setup::raid_create_error(&w, 0, 0, target, source, unit, 0).unwrap().contains("actual unit range"));
}

#[test]
fn frozen_flight_deadlines_survive_saves_and_inconsistent_clocks_are_refused() {
    let (mut w, unit, source, target) = world();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 24);
    w.event_queue.script_military_hour = None;
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut w, &mut writer);
    let mut restored = w.clone();
    restored.war.conflicts.active_raids.clear();
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut restored, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    for corrupt in [0, 1] {
        let mut bad = restored.clone();
        if corrupt == 0 {
            bad.war.conflicts.active_raids[0].travel_hour = 25;
        } else {
            bad.war.conflicts.active_raids[0].travel.as_mut().unwrap().hours += 1;
        }
        let mut writer = Bin::writer();
        writer.header(&mut aoww_core::save::Header::default());
        aoww_core::testkit::scenarios::state_raids(&mut bad, &mut writer);
        assert!(writer.written().is_err());
    }
}

fn launch_coastal_raid(w: &mut World, unit: RaidUnit, source: u32, target: u32) -> u32 {
    let id = aoww_core::sim::raids::setup::create_raid(w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(w, id);
    aoww_core::sim::raids::execution::launch_raid(w, 0, id).unwrap();
    id
}

#[test]
fn land_raid_uses_connected_edges_and_cannot_cross_an_uncontrolled_barrier() {
    let (mut w, unit, source, target) = world();
    let path = raid_path(&w, 0, &w.st.raids.types[0], source, target, unit, &[]).unwrap().unwrap();
    assert!(path.provinces.windows(2).all(|e| w.st.map.neighbors(e[0] as usize).contains(&e[1])));
    assert_eq!(path.provinces.first(), Some(&source));
    assert_eq!(path.provinces.last(), Some(&target));
    assert_eq!(path, raid_path(&w, 0, &w.st.raids.types[0], source, target, unit, &[]).unwrap().unwrap());
    for row in 0..4 {
        w.controller[1 + row * 12 + 5] = aoww_types::CountryId(NONE);
    }
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap_err().contains("land route"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "failed routing must not reserve resources");
}

#[test]
fn sea_raid_cannot_shortcut_across_land_and_uses_convoy_speed_and_state_coast() {
    let (mut w, unit, source, target) = coastal_raid();
    let (t, route) = aoww_core::sim::raids::execution::raid_assessment(&w, 0, &w.st.raids.types[0], source, target, unit, &[]).unwrap();
    let route = route.unwrap();
    assert_eq!(route.provinces, std::iter::once(source).chain(73..=84).chain(std::iter::once(target)).collect::<Vec<_>>());
    assert!((t.speed_kmh - 12.0 * 1.852).abs() < 0.001);
    assert_eq!(t.distance_km, route.distance_m as f64 / 1000.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].targets = vec![aoww_core::raids::RaidTarget::State(script("always = yes"))];
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let inland = w.st.states[state].capital;
    assert!(!w.st.map.defs[inland as usize].coastal);
    let route = raid_path(&w, 0, &w.st.raids.types[0], source, inland, unit, &[]).unwrap().unwrap();
    assert_eq!(aoww_core::sim::world_map_state::state_of_province(&w, *route.provinces.last().unwrap()), Some(state));
    assert!(w.st.map.defs[*route.provinces.last().unwrap() as usize].coastal);
}

#[test]
fn raid_convoy_reservations_share_capacity_and_cancel_never_mints_ships() {
    let (mut w, unit, source, target) = coastal_raid();
    w.pools.convoys[0] = 55;
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    assert_eq!(
        (
            aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0)),
            aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(0)),
            w.pools.convoys[0]
        ),
        (55, 0, 55)
    );
    assert!(aoww_core::sim::raids::execution::raid_launch_error(&w, 0, id).unwrap().contains("collecting convoy"));
    w.pools.convoys[0] = 60;
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(
        (
            aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0)),
            aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(0))
        ),
        (60, 0)
    );
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0)), 60, "daily refresh cannot reserve twice");
    cancel_raid(&mut w, 0, id).unwrap();
    assert_eq!(
        (
            w.pools.convoys[0],
            aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(0)),
            w.equipment.stockpiles[0][0],
            w.equipment.stockpiles[0][1]
        ),
        (60, 60, 100, 100)
    );
}

#[test]
fn canal_closure_pauses_a_saved_raid_and_reopening_does_not_replay_blocked_hours() {
    let (mut w, unit, source, target) = coastal_raid();
    launch_coastal_raid(&mut w, unit, source, target);
    let edge = (source, 73);
    Arc::get_mut(&mut Arc::make_mut(&mut w.st).map)
        .expect("fixture owns the map")
        .sea_passages
        .insert(edge, aoww_core::sea_passage::Passage { name: "test canal".into(), rule: None });
    let expected = w.war.conflicts.active_raids[0].route.clone();
    let duration = w.war.conflicts.active_raids[0].remaining_hours;
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 24);
    w.event_queue.script_military_hour = None;
    assert_eq!(w.war.conflicts.active_raids[0].route, expected);
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, duration);
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut w, &mut writer);
    let mut restored = w.clone();
    restored.war.conflicts.active_raids.clear();
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut restored, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    drop(w);
    Arc::get_mut(&mut Arc::make_mut(&mut restored.st).map).expect("restored fixture owns the map").sea_passages.remove(&edge);
    restored.event_queue.script_military_hour = Some(25);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut restored, 25);
    let route = restored.war.conflicts.active_raids[0].route.as_ref().unwrap();
    assert_eq!((route.leg, route.progress_mm), (0, route.speed_mm_per_hour));
    assert_eq!(restored.war.conflicts.active_raids[0].remaining_hours, duration - 1);
}

#[test]
fn convoy_exposure_follows_the_current_sea_province_and_losses_destroy_carried_gear() {
    let (mut w, unit, source, target) = coastal_raid();
    let id = launch_coastal_raid(&mut w, unit, source, target);
    assert_eq!(raidable_convoys(&w, CountryId(0), None), 0, "preparing or still at port is not at sea");
    w.event_queue.script_military_hour = Some(4);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 4);
    let strength = w.war.conflicts.active_raids[0].division.as_ref().unwrap().strength;
    assert_eq!(raidable_convoys(&w, CountryId(0), Some(0)), 60);
    assert_eq!(raidable_convoys(&w, CountryId(0), Some(1)), 0);
    assert_eq!(sink_convoys(&mut w, CountryId(0), 30, Some(0)), 30);
    assert_eq!((w.pools.convoys[0], aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0))), (70, 30));
    let raid = w.war.conflicts.active_raids.iter().find(|r| r.id == id).unwrap();
    assert_eq!(raid.division.as_ref().unwrap().strength, strength / 2);
    assert_eq!(raid.cargo.iter().find(|c| c.equipment == "support_equipment").unwrap().amount, 5);
    assert_eq!(raid.cargo.iter().find(|c| c.equipment == "infantry_equipment").unwrap().amount, 10);
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[0][1]), (80, 90), "sunk cargo is not drawn twice");
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 24);
    w.event_queue.script_military_hour = None;
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut w, &mut writer);
    assert!(writer.written().is_ok(), "partial transport losses remain saveable");
}

#[test]
fn losing_all_raid_transports_forces_failure_and_refunds_neither_troops_nor_gear() {
    let (mut w, unit, source, target) = coastal_raid();
    launch_coastal_raid(&mut w, unit, source, target);
    w.event_queue.script_military_hour = Some(4);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, 4);
    assert_eq!(sink_convoys(&mut w, CountryId(0), 100, Some(0)), 60);
    assert_eq!(w.pools.convoys[0], 40);
    assert!(w.war.conflicts.active_raids.is_empty());
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[0][1]), (80, 90));
    assert_eq!(
        (w.war.conflicts.raid_history.len(), w.war.conflicts.raid_history[0].outcome, w.war.conflicts.raid_history[0].hour),
        (1, 0, 4)
    );
    assert_eq!(sink_convoys(&mut w, CountryId(0), 100, Some(0)), 0);
    assert_eq!(w.pools.convoys[0], 40);
}

#[test]
fn missing_cargo_delays_preparation_and_early_launch_is_atomic_in_every_entry() {
    let (mut w, unit, source, target) = world();
    w.equipment.stockpiles[0][0] = 10;
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(w.war.conflicts.active_raids[0].preparation, 0, "days assembling equipment do not count as preparation");
    assert!(aoww_core::sim::raids::execution::raid_launch_error(&w, 0, id).unwrap().contains("collecting infantry_equipment"));
    w.equipment.stockpiles[0][0] += 10;
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(w.war.conflicts.active_raids[0].preparation, 1);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("still preparing"));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Operations(aoww_core::sim::OperationsCommand::LaunchRaid { owner: CountryId(0), id }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let mut b = Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut w, &mut b);
    let mut restored = w.clone();
    restored.war.conflicts.active_raids.clear();
    let mut b = Bin::reader(b.written().unwrap());
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut restored, &mut b);
    b.done().unwrap();
    assert_eq!(restored.war.conflicts.active_raids[0].preparation, 1);
    aoww_core::testkit::scenarios::tick_raids(&mut restored);
    assert_eq!(restored.war.conflicts.active_raids[0].preparation, 2);
    assert!(aoww_core::sim::raids::execution::raid_launch_error(&restored, 0, id).is_none());
    aoww_core::sim::raids::execution::launch_raid(&mut restored, 0, id).unwrap();
    assert!(restored.war.conflicts.active_raids[0].launched.is_some());
}

#[test]
fn zero_preparation_days_still_require_real_additional_cargo() {
    let (mut w, unit, source, target) = world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].days_to_prepare = 0;
    w.equipment.stockpiles[0][0] = 0;
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    aoww_core::assert_world_unchanged!(w, {
        assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("collecting infantry_equipment"));
    });
    w.equipment.stockpiles[0][0] = 20;
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    assert_eq!(w.war.conflicts.active_raids[0].preparation, 0);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
}

#[test]
fn embarked_named_aircraft_cannot_use_their_retained_land_base_for_a_raid() {
    let (mut w, wing, _, ship) = aoww_core::testkit::carrier::fixture();
    let raid = TYPE.replace(
        "unit_requirements = { battalion_types = { infantry = { min = 1 } } }",
        "unit_requirements = { equipment = { type = { test_plane } amount = { min = 1 } } }",
    );
    Arc::make_mut(&mut w.st).raids = Arc::new(aoww_core::raids::RaidData::from_texts(&[CATEGORY], &[&raid]).unwrap());
    w.equipment.stockpiles[0][0] = 100;
    w.equipment.stockpiles[0][1] = 100;
    w.experience.command_power[0] = aoww_core::sim::world_country::command_power_cap(&w, 0);
    let unit = RaidUnit { kind: RaidUnit::WING, id: wing };
    let state = w.air.wings.iter().find(|x| x.id == wing).unwrap().base_state;
    let source = aoww_core::sim::raids::setup::air_base_location(&w, state as usize).unwrap().province;
    let target = w.capital[1];
    assert!(aoww_core::sim::raids::setup::raid_create_error(&w, 0, 0, target.raw(), source, unit, 0).is_none());
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
    assert_eq!(w.air.wings.iter().find(|x| x.id == wing).unwrap().base_state, state);
    assert!(aoww_core::sim::raids::setup::air_base_location(&w, state as usize).is_some(), "the old airport still exists");
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target.raw(), source, unit, 0).unwrap_err().contains("unit unavailable")
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

fn named_aircraft_cargo() -> (World, RaidUnit, u32, u32) {
    let (mut w, unit, source, target) = named_air_raid();
    let def = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0];
    def.essential_equipment = BTreeMap::from([("fighter_equipment".into(), 3)]);
    def.additional_equipment = BTreeMap::from([("fighter_equipment".into(), 6)]);
    def.outcomes[2].actor_effects = None;
    def.outcomes[2].victim_effects = None;
    change_named_aircraft_stock(&mut w, CountryId(0), 101, EquipmentType::Fighter, 3).unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), 102, EquipmentType::Fighter, 5).unwrap();
    (w, unit, source, target)
}

#[test]
fn named_aircraft_cargo_reserves_maximum_once_and_cancel_returns_the_same_models() {
    let (mut w, unit, source, target) = named_aircraft_cargo();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    let cargo_wings: Vec<_> = w.war.conflicts.active_raids[0].cargo.iter().filter_map(|c| c.wing).collect();
    assert_eq!(
        w.war.conflicts.active_raids[0].cargo.iter().map(|c| c.amount).sum::<u32>(),
        6,
        "essential and additional amounts use max, not addition"
    );
    assert_eq!(w.pools.fighters[0], 10, "reservation moves planes without creating or destroying them");
    for &wing in &cargo_wings {
        let assignment = w.air.air_service.aircraft_service.wing_assignment(wing).unwrap();
        assert_eq!(assignment.anonymous, 0);
        assert!(assignment.named.keys().all(|m| [101, 102].contains(m)));
        assert!(aoww_core::sim::raids::setup::raid_unit_busy(&w, RaidUnit { kind: RaidUnit::WING, id: wing }));
    }
    prepare_raid(&mut w, id);
    assert_eq!(w.war.conflicts.active_raids[0].cargo.iter().map(|c| c.amount).sum::<u32>(), 6);
    cancel_raid(&mut w, 0, id).unwrap();
    assert_eq!((w.air.air_service.aircraft_service.named_stock(0, 101), w.air.air_service.aircraft_service.named_stock(0, 102)), (3, 5));
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(w.air.wings.len(), 1);
    assert!(cargo_wings.iter().all(|&wing| w.air.air_service.aircraft_service.wing_assignment(wing).is_none()));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(cancel_raid(&mut w, 0, id).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn named_aircraft_cargo_survives_reservation_save_and_losses_are_never_refunded() {
    let (mut w, unit, source, target) = named_aircraft_cargo();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    let snapshot = w.air.air_service.aircraft_service.snapshot();
    let mut b = Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut w, &mut b);
    state_aircraft_service(&mut w, &mut b);
    let mut restored = w.clone();
    restored.war.conflicts.active_raids.clear();
    restored.air.air_service.aircraft_service = Default::default();
    let mut b = Bin::reader(b.written().unwrap());
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut restored, &mut b);
    state_aircraft_service(&mut restored, &mut b);
    b.done().unwrap();
    assert_eq!(restored.air.air_service.aircraft_service.snapshot(), snapshot);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    aoww_core::sim::raids::execution::launch_raid(&mut restored, 0, id).unwrap();
    let arrival = restored.war.conflicts.active_raids[0].remaining_hours as u64;
    restored.day = (arrival / 24) as u32;
    restored.event_queue.script_military_hour = Some(arrival);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut restored, arrival);
    assert!(restored.war.conflicts.active_raids[0].returning);
    assert_eq!(restored.pools.fighters[0], 7);
    assert!(
        restored.war.conflicts.active_raids[0]
            .cargo
            .iter()
            .filter_map(|c| c.wing)
            .all(|wing| aoww_core::sim::raids::setup::raid_unit_busy(&restored, RaidUnit { kind: RaidUnit::WING, id: wing }))
    );
    complete_return(&mut restored, id);
    assert!(restored.war.conflicts.active_raids.is_empty());
    assert_eq!(restored.war.conflicts.raid_history[0].outcome, 2);
    assert_eq!(restored.pools.fighters[0], 7, "half of six aircraft are lost; two physical batches must not round the loss twice");
    assert_eq!(restored.air.wings.len(), 1);
    assert_eq!(restored.air.wings[0].id, unit.id);
    let stocks =
        [restored.air.air_service.aircraft_service.named_stock(0, 101), restored.air.air_service.aircraft_service.named_stock(0, 102)];
    assert_eq!(stocks.iter().sum::<u32>(), 5);
    assert!(stocks[0] <= 3 && stocks[1] <= 5);
    assert_eq!(restored.air.air_service.aircraft_service.wing_assignment(unit.id).unwrap().total(), 2);
    let before = aoww_core::sim::world_day::checksum(&restored);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut restored, arrival);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), before);
}
