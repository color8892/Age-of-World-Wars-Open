use aoww_core::testkit::observation::*;
// Deferred hourly marine-flight, per-target contact, save and shared-clock witnesses.
use aoww_core::sim::equipment_designs::equipment_designs_valid;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::clear_dynamic_country_state;
// P3 invocation-local memo tests appended below: NOT_COMPILED / NOT_RUN.
// These fixtures are written for the user's final combined test run.
use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::aircraft_service_runtime::ServiceSnapshot;
use aoww_core::aircraft_service_runtime::WingEntry;
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::Wars;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::aircraft_designs;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::naval_air_recon::NavalReconSpot;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::aircraft_combat_group_role;
use aoww_core::testkit::scenarios::fleet_transfer_position;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_recon_ship_zone;
use aoww_core::testkit::scenarios::naval_recon_targets;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::recon_areas;
use aoww_core::testkit::scenarios::schedule_nuclear_strike;
use aoww_core::testkit::scenarios::tick_naval_air_recon;
use aoww_core::testkit::scenarios::tick_naval_air_recon_counted;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

fn scout(w: &mut World, mission: AirMission) -> (u32, u32) {
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(w, CountryId(0), base as u16, AirWingType::Scout, 100);
    wing.mission = mission;
    wing.target_zone = Some(0);
    let id = wing.id;
    let model = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut design = equipment_designs::EquipmentDesign {
        id: model,
        version: 1,
        name: "Marine camera".into(),
        kind: Some(EquipmentType::Scout),
        ready: true,
        allow_without_tech: true,
        ..Default::default()
    };
    design.plan.equipment = "scout_plane_equipment_1".into();
    design.plan.complete = true;
    design.plan.ic_cost = 2000;
    design.plan.stats = BTreeMap::from([
        ("air_range".into(), 10_000.0),
        ("fuel_consumption".into(), 0.26),
        ("surface_detection".into(), 1_000_000.0),
        ("sub_detection".into(), 1_000_000.0),
        ("air_attack".into(), 0.0),
        ("air_defence".into(), 13.0),
        ("air_agility".into(), 25.0),
        ("maximum_speed".into(), 500.0),
        ("reliability".into(), 0.8),
    ]);
    w.equipment.equipment_designs[0].push(design);
    w.pools.scouts[0] = 100;
    w.air.wings.push(wing);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: vec![],
        wings: vec![WingEntry { wing: id, owner: 0, role: ServiceRole::Scout, batches: vec![(Some(model), 100)] }],
    })
    .unwrap();
    (id, model)
}
fn contact(w: &mut World, ship: u64, hour: u64) {
    let runtime = w.naval.runtime.ship(ShipId(ship)).unwrap().fleet.unwrap();
    let fleet = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
    w.naval.air_recon_spots =
        vec![NavalReconSpot { observer: 0, target: 1, ship, zone: 0, fleet, observed_hour: hour, quality_micro: 1_000_000 }];
    w.naval.air_recon_last_hour = Some(hour);
}

#[test]
fn patrol_flies_only_over_water_pays_once_and_settles_enemy_ship_intel_each_hour() {
    let (mut w, _, sub) = navy();
    let (id, _) = scout(&mut w, AirMission::NavalPatrol);
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    assert!(w.pools.fuel[0] < fuel);
    tick_naval_air_recon(&mut w, 24);
    assert!(w.naval.air_recon_spots.iter().any(|r| r.ship == sub));
    let levels = aoww_core::sim::air_recon::air_recon_intel_levels(&w, 0, 1);
    assert!(levels[2] > 0.0);
    assert_eq!([levels[0], levels[1], levels[3]], [0.0; 3]);
    assert!(aoww_core::sim::air_training::air_wing_xp(&w, id) > 0.0 && aoww_core::sim::air_training::air_wing_xp(&w, id) < 0.05);
    let hash = aoww_core::sim::world_day::checksum(&w);
    let fuel = w.pools.fuel[0];
    tick_naval_air_recon(&mut w, 24);
    prepare_air_flights_day(&mut w);
    assert_eq!((aoww_core::sim::world_day::checksum(&w), w.pools.fuel[0]), (hash, fuel));
    for h in 25..48 {
        tick_naval_air_recon(&mut w, h);
    }
    assert!(aoww_core::sim::air_training::air_wing_xp(&w, id) <= 0.051);
    let record = w.air.wing_flights.iter().find(|r| r.wing == id).unwrap();
    assert!(record.naval_sorties_micro <= record.sorties as u64 * 1_000_000);
    assert!(aoww_core::sim::air_recon::air_recon_intel_levels(&w, 0, 1)[2] > levels[2]);
    assert!(recon_areas(&w, &w.air.wings[0]).iter().all(|(p, _)| w.st.map.defs[*p].kind == ProvKind::Sea));
    assert_eq!(aircraft_combat_group_role(&w, &w.air.wings[0]), Some(aoww_air_combat::GroupRole::Bomber));
}

#[test]
fn surface_only_detection_does_not_reveal_the_submarine_in_a_mixed_task_force() {
    let (mut w, _, sub) = navy_with_departure(false);
    let (_, model) = scout(&mut w, AirMission::NavalPatrol);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("sub_detection".into(), 0.0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    let surface = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "search_screen".into(),
            role: ShipRole::Screen,
            hull: "search_screen".into(),
            variant: None,
            name: "Surface".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[1] += 1;
    let old = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().id;
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, sub), Some(port));
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, surface.0), Some(port));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(1), fleet_id: old }),
    );
    assert!(!w.naval.transfer_voyages.contains_key(&sub), "same-port detach needs no voyage");
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(1), port, &[sub, surface.0]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.target_zone = Some(0);
    f.mission = NavalMission::Patrol;
    f.mission_efficiency = 100;
    let runtime = w.naval.fleets[&fleet];
    assert_eq!(w.naval.runtime.ship(ShipId(sub)).unwrap().fleet, Some(runtime));
    assert_eq!(w.naval.runtime.ship(surface).unwrap().fleet, Some(runtime));
    depart_observation_fleets(&mut w);
    observation_hour(&mut w, 49);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 49);
    advance_naval_navigation(&mut w, 49);
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()), Some(0));
    assert_eq!(naval_recon_ship_zone(&w, sub), Some(0));
    assert_eq!(naval_recon_ship_zone(&w, surface.0), Some(0));
    prepare_air_flights_day(&mut w);
    tick_naval_air_recon(&mut w, 49);
    assert!(w.naval.air_recon_spots.iter().any(|r| r.ship == surface.0));
    assert!(!w.naval.air_recon_spots.iter().any(|r| r.ship == sub));
    let targets = naval_recon_targets(&w, &BTreeSet::from([0]), 0, 49);
    assert!(targets.contains(&surface));
    assert!(!targets.contains(&ShipId(sub)));
}

#[test]
fn per_ship_contact_has_native_drop_clock_current_owner_zone_and_observer_gates() {
    let (mut w, _, sub) = navy();
    w.day = 1;
    contact(&mut w, sub, 24);
    assert!(naval_recon_targets(&w, &BTreeSet::from([0]), 0, 35).contains(&ShipId(sub)));
    assert!(naval_recon_targets(&w, &BTreeSet::from([0]), 0, 36).contains(&ShipId(sub)));
    assert_eq!(aoww_core::sim::naval_air_recon::naval_recon_quality(&w, &w.naval.air_recon_spots[0], 36), 2.0 / 3.0);
    assert_eq!(aoww_core::sim::naval_air_recon::naval_recon_quality(&w, &w.naval.air_recon_spots[0], 48), 1.0 / 3.0);
    assert!(naval_recon_targets(&w, &BTreeSet::from([0]), 0, 60).is_empty());
    assert!(naval_recon_targets(&w, &BTreeSet::from([1]), 0, 24).is_empty());
    assert!(naval_recon_targets(&w, &BTreeSet::from([0]), 1, 24).is_empty());
    let fleet = w.naval.air_recon_spots[0].fleet;
    let port = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().base_prov;
    let observation = w.naval.air_recon_spots[0].clone();
    let before = fleet_transfer_position(&w, fleet).unwrap();
    // A new task force anchored at this exact sea cursor can regroup directly;
    // disbanding first would instead order a real, still-busy return voyage.
    let new = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(1), port, &[sub]).unwrap();
    assert_ne!(new, fleet);
    let after = fleet_transfer_position(&w, new).unwrap();
    assert_eq!(after.route[after.leg as usize], before.route[before.leg as usize]);
    assert_eq!(after.progress_mm, before.progress_mm);
    assert!(!w.naval.transfer_voyages.contains_key(&sub));
    assert_eq!(w.naval.air_recon_spots[0], observation);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(1),
            fleet_id: new,
            mission: NavalMission::Patrol,
            target_zone: Some(0),
        }),
    );
    for hour in [25, 49] {
        observation_hour(&mut w, hour);
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, hour);
        advance_naval_navigation(&mut w, hour);
    }
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == new).unwrap()), Some(0));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(1),
            fleet_id: new,
            mission: NavalMission::Hold,
            target_zone: None,
        }),
    );
    assert!(naval_recon_targets(&w, &BTreeSet::from([0]), 0, 49).is_empty());
}

#[test]
fn blocked_patrol_missing_range_or_detection_cannot_mint_observations() {
    let (mut w, _, _) = navy();
    let (_, model) = scout(&mut w, AirMission::NavalPatrol);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.remove("air_range");
    let before = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    tick_naval_air_recon(&mut w, 24);
    assert!(w.naval.air_recon_spots.is_empty());
    assert!(w.naval.air_recon_last_hour.is_none());
    assert_eq!(w.pools.fuel[0], before);
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_range".into(), 10_000.0);
    w.equipment.equipment_designs[0][0].plan.stats.remove("sub_detection");
    w.equipment.equipment_designs[0][0].plan.stats.remove("surface_detection");
    prepare_air_flights_day(&mut w);
    tick_naval_air_recon(&mut w, 25);
    assert!(w.naval.air_recon_spots.is_empty());
    assert!(
        aoww_core::sim::air_recon::air_recon_intel_levels(&w, 0, 1)[2] > 0.0,
        "legal flights still survey the sea, without fabricating a detector stat"
    );
}

#[test]
fn shared_military_hours_settle_air_search_and_named_navy_before_each_land_hour() {
    let (mut w, _, _) = navy();
    let (wing, _) = scout(&mut w, AirMission::NavalPatrol);
    w.divisions.clear();
    aoww_core::testkit::steps::rebuild_front(&mut w);
    prepare_air_flights_day(&mut w);
    aoww_core::testkit::steps::hours(&mut w);
    assert_eq!(w.naval.air_recon_last_hour, Some(47));
    assert_eq!(w.naval.engagements[&0].last_hour, Some(47));
    assert!(aoww_core::sim::air_training::air_wing_xp(&w, wing) > 0.0);
    assert!(w.naval.battles.iter().all(|b| b.hour.is_some()));
}

#[test]
fn a_nuclear_deadline_changes_the_same_days_remaining_marine_sorties() {
    let (mut w, _, _) = navy();
    scout(&mut w, AirMission::NavalPatrol);
    w.divisions.clear();
    aoww_core::testkit::steps::rebuild_front(&mut w);
    prepare_air_flights_day(&mut w);
    let mut control = w.clone();
    let base = aoww_core::sim::raids::setup::air_base_location(&w, w.air.wings[0].base_state as usize).unwrap().province;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).nuclear_damage_range[0] = [0.5, 0.5];
    schedule_nuclear_strike(&mut w, 1, base, 0, false).unwrap();
    aoww_core::testkit::steps::hours(&mut w);
    aoww_core::testkit::steps::hours(&mut control);
    assert_eq!(w.strategic.nuclear_history[0].strike.due_hour, 26);
    assert!(w.air.wing_flights[0].naval_sorties_micro < control.air.wing_flights[0].naval_sorties_micro);
    assert_eq!(w.strategic.nuclear_history[0].aircraft_lost, 100);
    assert_eq!(w.pools.scouts[0], 0);
}

#[test]
fn empty_recon_keeps_checksum_and_nonempty_identity_quality_and_hours_are_folded() {
    let (mut w, _, sub) = navy();
    let original = aoww_core::sim::world_day::checksum(&w);
    tick_naval_air_recon(&mut w, 24);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), original);
    contact(&mut w, sub, 24);
    let current = aoww_core::sim::world_day::checksum(&w);
    assert_ne!(current, original);
    w.naval.air_recon_spots[0].quality_micro -= 1;
    assert_ne!(aoww_core::sim::world_day::checksum(&w), current);
    let current = aoww_core::sim::world_day::checksum(&w);
    w.naval.air_recon_last_hour = Some(25);
    assert_ne!(aoww_core::sim::world_day::checksum(&w), current);
    clear_dynamic_country_state(&mut w, 1);
    assert!(w.naval.air_recon_spots.is_empty());
}

#[test]
fn named_naval_adapter_consumes_ship_contact_but_coarse_fleet_records_do_not_reveal_submarines() {
    let (mut w, _, sub) = navy();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.submarine_revealed_timeout = 0;
    d.submarine_hide_timeout = 0;
    d.naval_all_activate_hours = 0;
    d.naval_capital_activate_hours = 0;
    d.naval_base_hit = 1.0;
    d.naval_min_hit = 1.0;
    d.naval_gun_cooldowns = [1.0; 3];
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().id;
    w.air.recon_spots = vec![aoww_world::state::air_recon::ReconSpot {
        observer: 0,
        target: 1,
        location: fleet,
        naval: true,
        quality_micro: 1_000_000,
        last_day: 1,
    }];
    // A genuine fleet source produces battle contact. Its absence of a
    // submarine detector still cannot discover the enemy boat's identity.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
    tick_naval_search(&mut w, 24);
    let mut coarse = w.clone();
    named_naval_combat_hour(&mut coarse, 24);
    assert!(coarse.naval.battles.last().unwrap().hits.is_empty());
    contact(&mut w, sub, 24);
    named_naval_combat_hour(&mut w, 24);
    assert!(w.naval.battles.last().unwrap().hits.iter().any(|h| h.target == ShipId(sub)));
    let hash = aoww_core::sim::world_day::checksum(&w);
    named_naval_combat_hour(&mut w, 24);
    assert_eq!(hash, aoww_core::sim::world_day::checksum(&w));
    w.day = 2;
    named_naval_combat_hour(&mut w, 60);
    assert!(w.naval.battles.last().unwrap().hits.is_empty(), "contact expired without extending submarine clocks");
}

#[test]
fn a_camera_model_without_native_patrol_capability_cannot_borrow_the_scout_category_permission() {
    let (mut w, _, _) = navy();
    let (wing, model) = scout(&mut w, AirMission::NavalPatrol);
    w.air.air_service.aircraft_design_profiles.push(aircraft_designs::AircraftDesignProfile {
        design: model,
        allowed_missions: vec!["recon".into()],
        ..Default::default()
    });
    assert_eq!(
        aoww_core::sim::aircraft_designs::aircraft_wing_mission_supported(
            &w,
            &AirWing { mission: AirMission::NavalPatrol, ..*w.air.wings.iter().find(|w| w.id == wing).unwrap() }
        ),
        Some(false)
    );
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    tick_naval_air_recon(&mut w, 24);
    assert_eq!(w.pools.fuel[0], fuel);
    assert!(w.naval.air_recon_spots.is_empty());
    assert!(w.naval.air_recon_last_hour.is_none());
}

#[test]
fn maritime_gain_and_contacts_are_independent_of_wing_and_fleet_input_order() {
    let (mut w, _, _) = navy();
    let (_, model) = scout(&mut w, AirMission::NavalPatrol);
    let hoisted = w.air.wings[0].base_state;
    let mut other = new_wing(&mut w, CountryId(0), hoisted, AirWingType::Scout, 50);
    other.mission = AirMission::NavalPatrol;
    other.target_zone = Some(0);
    let mut service = w.air.air_service.aircraft_service.snapshot();
    service.wings.push(WingEntry { wing: other.id, owner: 0, role: ServiceRole::Scout, batches: vec![(Some(model), 50)] });
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(service).unwrap();
    w.pools.scouts[0] += 50;
    w.air.wings.push(other);
    prepare_air_flights_day(&mut w);
    let mut reordered = w.clone();
    reordered.air.wings.reverse();
    reordered.naval.fleet_registry.fleets.reverse();
    for h in 24..30 {
        tick_naval_air_recon(&mut w, h);
        tick_naval_air_recon(&mut reordered, h);
    }
    assert_eq!(w.air.recon_intel, reordered.air.recon_intel);
    assert_eq!(w.naval.air_recon_spots, reordered.naval.air_recon_spots);
    assert_eq!(w.air.wing_flights, reordered.air.wing_flights);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original scout and naval reconnaissance rules")]
fn native_patrol_scouts_detection_normalization_quality_clock_and_fuel_index() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let r = w.st.defines.air_recon;
    assert_eq!(r.naval_spot_drop_hours, 12);
    assert_eq!(r.naval_normalized_airwing_size, 100.0);
    assert_eq!(r.naval_mission_spotting, [1.0, 1.5]);
    assert_eq!(w.st.defines.air_mission_fuel_costs[15], 1.0);
    let plan = data.equipment.resolve_design("scout_plane_equipment_1", None, &Default::default(), &Default::default()).unwrap();
    assert_eq!(plan.stats["surface_detection"], 40.0);
    assert_eq!(plan.stats["sub_detection"], 10.0);
    let catalog = aoww_core::sim::aircraft_designs::aircraft_catalog(&w).expect("installed aircraft catalog");
    let missions = catalog.mission_capabilities("scout_plane_equipment_1", &Default::default()).unwrap();
    assert!(missions.iter().any(|m| m == "naval_patrol"));
    assert!(!missions.iter().any(|m| m == "training"));
    assert!(catalog.mission_capabilities("cv_fighter_equipment_0", &Default::default()).unwrap().iter().any(|m| m == "naval_patrol"));
    assert!(aoww_sim_naval_air::air_operations::air_mission_allowed(AirWingType::Scout, AirMission::NavalPatrol));
    let mut legacy = w.clone();
    let owner = data.tag("GER").unwrap();
    let id = legacy.equipment.next_design_id;
    legacy.equipment.next_design_id += 1;
    let plan = data.equipment.resolve_design("cv_fighter_equipment_0", None, &Default::default(), &Default::default()).unwrap();
    legacy.equipment.equipment_designs[owner as usize].push(equipment_designs::EquipmentDesign {
        id,
        version: 1,
        name: "Legacy patrol fighter".into(),
        kind: Some(EquipmentType::Fighter),
        plan,
        ready: true,
        allow_without_tech: true,
        ..Default::default()
    });
    let base = (0..legacy.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&legacy, s) == owner).unwrap();
    let wing = new_wing(&mut legacy, CountryId(owner), base as u16, AirWingType::Fighter, 1);
    let wing_id = wing.id;
    legacy.air.wings.push(wing);
    legacy.pools.fighters[owner as usize] += 1;
    let mut snapshot = legacy.air.air_service.aircraft_service.snapshot();
    snapshot.wings.push(WingEntry { wing: wing_id, owner, role: ServiceRole::Fighter, batches: vec![(Some(id), 1)] });
    legacy.air.air_service.aircraft_service = AircraftServiceLedger::restore(snapshot).unwrap();
    assert_eq!(
        aoww_core::sim::aircraft_designs::aircraft_wing_mission_supported(
            &legacy,
            &AirWing { mission: AirMission::NavalPatrol, ..*legacy.air.wings.iter().find(|w| w.id == wing_id).unwrap() }
        ),
        Some(true),
        "known fixed aircraft use their declared native capability despite the generic fighter category"
    );
}

fn memo_replace_model(w: &mut World, wing: u32, equipment: &str) -> u32 {
    let id = memo_grant_model(w, equipment);
    let count = w.air.wings.iter().find(|w| w.id == wing).unwrap().count;
    change_named_aircraft_stock(w, CountryId(0), id, EquipmentType::Scout, count as i64).unwrap();
    assign_aircraft_models(w, CountryId(0), wing, &[(Some(id), count)]).unwrap();
    assert!(equipment_designs_valid(w));
    id
}
fn memo_complete_bytes(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("maritime-memo-save");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    aoww_core::save::read(&path).unwrap()
}
fn memo_pair_fixture() -> (World, u32, u32) {
    let (mut w, _, sub) = navy();
    let (wing, model) = memo_scout(&mut w);
    let source = w.naval.runtime.ship(ShipId(sub)).unwrap().clone();
    w.naval
        .runtime
        .register(ShipDraft {
            owner: source.owner,
            class: source.class,
            role: source.role,
            hull: source.hull,
            variant: source.variant,
            name: "Memo second target".into(),
            fleet: source.fleet,
            home_port: source.home_port,
            hp: source.hp,
            hp_max: source.hp_max,
            experience: source.experience,
            pride: false,
        })
        .unwrap();
    w.pools.submarines[1] += 1;
    let runtime = source.fleet.unwrap();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| w.naval.fleets.get(&f.id) == Some(&runtime)).unwrap().submarines += 1;
    (w, wing, model)
}
fn memo_same_state(a: &World, b: &World) {
    assert!(equipment_designs_valid(a) && equipment_designs_valid(b));
    assert_eq!(memo_complete_bytes(a), memo_complete_bytes(b), "complete public save includes Header");
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(a.naval.air_recon_spots, b.naval.air_recon_spots);
    assert_eq!(a.naval.air_recon_last_hour, b.naval.air_recon_last_hour);
    assert_eq!(a.air.wing_flights, b.air.wing_flights);
    assert_eq!(a.air.recon_intel, b.air.recon_intel);
}
#[test]
fn maritime_local_memo_saves_repeated_work_over_many_hours() {
    let (mut warm, _, _) = memo_pair_fixture();
    let mut saved_topology = 0;
    let mut saved_visibility = 0;
    let mut saved_detection = 0;
    for hour in 24..56 {
        warm.day = (hour / 24) as u32;
        warm.event_queue.script_military_hour = Some(hour);
        prepare_air_flights_day(&mut warm);
        let a = tick_naval_air_recon_counted(&mut warm, hour);
        assert!(a.topology_misses <= a.topology_lookups);
        assert!(a.visibility_misses <= a.visibility_lookups);
        assert!(a.detection_misses <= a.detection_lookups);
        saved_topology += a.topology_lookups - a.topology_misses;
        saved_visibility += a.visibility_lookups - a.visibility_misses;
        saved_detection += a.detection_lookups - a.detection_misses;
    }
    assert!(saved_topology > 0 && saved_visibility > 0 && saved_detection > 0, "fixture must exercise actual repeated work");
    // A complete save/reload boundary keeps the memoized ticks' outcome.
    let mut resumed = warm.clone();
    aoww_core::testkit::load_complete(&mut resumed, memo_complete_bytes(&warm)).expect("complete Header reader");
    memo_same_state(&warm, &resumed);
}
#[test]
fn maritime_local_memo_keeps_the_duplicate_hour_guard_after_input_changes() {
    let (mut seed, wing, model) = memo_pair_fixture();
    seed.event_queue.script_military_hour = Some(24);
    prepare_air_flights_day(&mut seed);
    tick_naval_air_recon(&mut seed, 24);
    for change in 0..9 {
        let mut a = seed.clone();
        a.event_queue.script_military_hour = Some(25);
        match change {
            0 => a.wars = Wars::new(a.st.n_countries),
            1 => a.state_grid.weather.fill(WeatherCondition::MonsoonRain),
            2 => {
                let replacement = memo_replace_model(&mut a, wing, "scout_plane_equipment_2");
                assert_ne!(replacement, model);
            }
            3 => {
                let replacement = memo_replace_model(&mut a, wing, "scout_plane_equipment_3");
                assert_ne!(replacement, model);
            }
            4 => {
                a.countries.country_mods[0].air_night_penalty = 0.25;
                a.countries.country_mods[0].air_range_factor = -0.5;
            }
            5 => a.air.wings.iter_mut().find(|w| w.id == wing).unwrap().mission = AirMission::Recon,
            6 => a.naval.fleet_registry.fleets.iter_mut().filter(|f| f.owner == 1).for_each(|f| f.mission = NavalMission::Hold),
            7 => {
                Arc::make_mut(&mut Arc::make_mut(&mut a.st).naval_catalog)
                    .hulls
                    .get_mut("search_sub")
                    .unwrap()
                    .stats
                    .insert("sub_visibility".into(), 0.0);
            }
            _ => {
                let f = a.air.wing_flights.iter_mut().find(|f| f.wing == wing).unwrap();
                f.sorties = 0;
                f.fuel_shortfall = true;
                f.completion_day = None;
                f.completion_sorties_micro = 0;
                f.naval_sorties_micro = 0;
            }
        }
        tick_naval_air_recon(&mut a, 25);
        // Whatever hour the tick accepted, ticking it again changes nothing, even
        // after an external order change (the original duplicate-hour guard).
        a.air.wings.iter_mut().find(|w| w.id == wing).unwrap().mission = AirMission::None;
        let before = a.clone();
        tick_naval_air_recon(&mut a, 25);
        memo_same_state(&a, &before);
    }
}
#[test]
fn maritime_local_memo_no_hostile_targets_still_flies_and_settles_receipts() {
    let (mut a, _, _) = memo_pair_fixture();
    a.wars = Wars::new(a.st.n_countries);
    a.event_queue.script_military_hour = Some(24);
    prepare_air_flights_day(&mut a);
    tick_naval_air_recon(&mut a, 24);
    assert_eq!(a.naval.air_recon_last_hour, Some(24));
    assert!(a.air.wing_flights.iter().any(|r| r.naval_sorties_micro > 0));
    assert!(a.naval.air_recon_spots.is_empty());
}
