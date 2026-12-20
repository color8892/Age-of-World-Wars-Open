//! Deferred v154 physical scout, intel, observations and save regression fixtures.
//! These fixtures have not been compiled or executed during feature work.
use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::aircraft_service_runtime::ServiceSnapshot;
use aoww_core::aircraft_service_runtime::WingEntry;
use aoww_core::map::ProvKind;
use aoww_core::save::Bin;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NONE;
use aoww_core::sim::ProductionLine;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::aircraft_designs;
use aoww_core::sim::equipment_designs;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::aircraft_batch_mission_supported;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::receive_cargo_aircraft;
use aoww_core::testkit::scenarios::recon_areas;
use aoww_core::testkit::scenarios::state_air_recon;
use aoww_core::testkit::scenarios::tick_air_recon;
use aoww_core::testkit::steps::draw_cargo_aircraft;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use aoww_sim_naval_air::AirMissionBlock;
use std::collections::BTreeMap;
use std::sync::Arc;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 4, 4);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.pools.transports.fill(0);
    w.pools.fuel.fill(100_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w
}
fn scout(w: &mut World, count: u32) -> (u32, u32) {
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(w, CountryId(0), base as u16, AirWingType::Scout, count);
    wing.mission = AirMission::Recon;
    let id = wing.id;
    let design = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut model = equipment_designs::EquipmentDesign {
        id: design,
        version: 1,
        name: "Camera scout".into(),
        kind: Some(EquipmentType::Scout),
        ready: true,
        allow_without_tech: true,
        ..Default::default()
    };
    model.plan.equipment = "scout_plane_equipment_1".into();
    model.plan.complete = true;
    model.plan.ic_cost = 2000;
    model.plan.stats = BTreeMap::from([
        ("air_attack".into(), 0.0),
        ("air_defence".into(), 13.0),
        ("air_agility".into(), 25.0),
        ("maximum_speed".into(), 500.0),
        ("air_range".into(), 10_000.0),
        ("fuel_consumption".into(), 0.26),
        ("surface_detection".into(), 40.0),
        ("sub_detection".into(), 10.0),
        ("reliability".into(), 0.8),
    ]);
    w.equipment.equipment_designs[0].push(model);
    w.pools.scouts[0] += count as i32;
    w.air.wings.push(wing);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: vec![],
        wings: vec![WingEntry { wing: id, owner: 0, role: ServiceRole::Scout, batches: vec![(Some(design), count)] }],
    })
    .unwrap();
    w.wars.declare(0, 1);
    // Both countries must be physically under the selected observation region.
    let st = Arc::make_mut(&mut w.st);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    w.air.wings[0].target_zone = Some(0);
    (id, design)
}

fn recon_old_loop(w: &World, wing: &AirWing) -> Vec<(usize, u64)> {
    let Some(zone) = wing.target_zone else {
        return Vec::new();
    };
    // Independent pre-optimization algorithm, including both batch helper
    // calls within each province and the original multiply/divide order.
    w.st.prov_air_zone
        .iter()
        .enumerate()
        .filter_map(|(p, &z)| {
            if z != zone {
                return None;
            }
            let capable: u64 = aircraft_wing_batches(w, wing)
                .into_iter()
                .filter(|&(id, n)| n > 0 && aircraft_batch_mission_supported(w, wing, id) && aircraft_batch_reaches(w, wing, id, p))
                .map(|(_, n)| n as u64)
                .sum();
            let weight = aoww_core::testkit::scenarios::province_weight(&w.st, p) as f64 * capable as f64 / wing.count.max(1) as f64;
            (weight > 0.0).then_some((p, weight.to_bits()))
        })
        .collect()
}
fn recon_checked(w: &World, wing: &AirWing) -> Vec<(usize, f64)> {
    let actual = recon_areas(w, wing);
    assert_eq!(actual.iter().map(|&(p, weight)| (p, weight.to_bits())).collect::<Vec<_>>(), recon_old_loop(w, wing));
    assert_eq!(w.day, 0, "these component witnesses never advance simulation time");
    actual
}

#[test]
fn recon_areas_prebuilt_mixed_batches_keep_exact_range_and_physical_count_bits() {
    let mut w = world();
    let (id, short) = scout(&mut w, 100);
    let mut long = w.equipment.equipment_designs[0][0].clone();
    long.id = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    long.plan.stats.insert("air_range".into(), 20.0);
    let long_id = long.id;
    w.equipment.equipment_designs[0].push(long);
    let mut unsupported = w.equipment.equipment_designs[0][0].clone();
    unsupported.id = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let unsupported_id = unsupported.id;
    w.equipment.equipment_designs[0].push(unsupported);
    for design in [short, long_id] {
        w.air.air_service.aircraft_design_profiles.push(aircraft_designs::AircraftDesignProfile {
            design,
            allowed_missions: vec!["recon".into()],
            ..Default::default()
        });
    }
    w.air.air_service.aircraft_design_profiles.push(aircraft_designs::AircraftDesignProfile {
        design: unsupported_id,
        allowed_missions: vec!["training".into()],
        ..Default::default()
    });
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_range".into(), 10.0);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: vec![],
        wings: vec![WingEntry {
            wing: id,
            owner: 0,
            role: ServiceRole::Scout,
            batches: vec![(Some(short), 17), (Some(long_id), 31), (Some(unsupported_id), 23), (None, 29)],
        }],
    })
    .unwrap();
    let wing = w.air.wings[0];
    let base = aircraft_base_location(&w, &wing).unwrap().position;
    {
        let st = Arc::make_mut(&mut w.st);
        Arc::make_mut(&mut st.defines).naval_range_to_ingame_distance = 1.0;
        st.prov_air_zone.fill(1);
        st.prov_air_zone[2] = 0;
        st.prov_air_zone[3] = 0;
        st.prov_air_zone[4] = 0;
        let map = Arc::make_mut(&mut st.map);
        map.width = 100;
        map.centroid[2] = (base.0 + 10.0, base.1);
        map.centroid[3] = (f32::from_bits((base.0 + 10.0).to_bits() + 1), base.1);
        map.centroid[4] = (base.0 + 20.0, base.1);
        map.pixel_count[2] = 3;
        map.pixel_count[3] = 7;
        map.pixel_count[4] = 11;
    }
    assert!(aircraft_batch_reaches(&w, &wing, Some(short), 2));
    assert!(!aircraft_batch_reaches(&w, &wing, Some(short), 3));
    assert!(aircraft_batch_reaches(&w, &wing, Some(long_id), 4));
    assert!(!aircraft_batch_mission_supported(&w, &wing, Some(unsupported_id)));
    let rows = recon_checked(&w, &wing);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].1.to_bits(), (3.0_f64 * 48.0 / 100.0).to_bits());
    assert_eq!(rows[1].1.to_bits(), (7.0_f64 * 31.0 / 100.0).to_bits());
    let zero = AirWing { count: 0, ..wing };
    assert!(!recon_checked(&w, &zero).is_empty(), "nonempty physical ledger is not discarded by a zero display count");
    let none = AirWing { mission: AirMission::None, ..wing };
    assert!(recon_checked(&w, &none).is_empty(), "support gate is stricter than None-mission reach");
    assert!(recon_checked(&w, &AirWing { target_zone: None, ..wing }).is_empty());
    assert!(recon_checked(&w, &AirWing { target_zone: Some(NONE), ..wing }).is_empty());
    assert!(recon_checked(&w, &AirWing { base_state: NONE, ..wing }).is_empty());
}

#[test]
fn recon_areas_prebuilt_inputs_refresh_rewards_mapping_and_anonymous_between_calls() {
    let mut w = world();
    let (_, model) = scout(&mut w, 17);
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_range".into(), 10.0);
    let wing = w.air.wings[0];
    let base = aircraft_base_location(&w, &wing).unwrap().position;
    {
        let st = Arc::make_mut(&mut w.st);
        Arc::make_mut(&mut st.defines).naval_range_to_ingame_distance = 1.0;
        st.prov_air_zone.fill(1);
        st.prov_air_zone[2] = 0;
        let map = Arc::make_mut(&mut st.map);
        map.width = 100;
        map.centroid[2] = (base.0 + 15.0, base.1);
    }
    assert!(recon_checked(&w, &wing).is_empty());
    let reward = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse("add_equipment_bonus={bonus={scout_plane_equipment_1={air_range=1 instant=yes}}}").0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, 0);
    assert_eq!(aircraft_model_stat_for(&w, CountryId(0), model, AirMission::Recon, "air_range"), Some(20.0));
    assert_eq!(recon_checked(&w, &wing).len(), 1, "next call reads the new reward");
    Arc::make_mut(&mut w.st).prov_air_zone[2] = 1;
    assert!(recon_checked(&w, &wing).is_empty(), "next call reads the new target membership");
    Arc::make_mut(&mut w.st).prov_air_zone[2] = 0;
    // Anonymous role-range branch has no named ledger and preserves its own
    // f32 reach conversion and physical count, rather than scout model range.
    let anonymous = AirWing {
        id: w.air.air_service.next_wing_id,
        wing_type: AirWingType::CAS,
        mission: AirMission::CloseAirSupport,
        count: 13,
        ..wing
    };
    assert!(!recon_checked(&w, &anonymous).is_empty());
    assert!(recon_checked(&w, &AirWing { count: 0, ..anonymous }).is_empty());
    let naval = AirWing { mission: AirMission::NavalPatrol, ..wing };
    assert!(recon_checked(&w, &naval).is_empty(), "sea-only gate excludes land targets");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).defs[2].kind = ProvKind::Sea;
    assert!(!recon_checked(&w, &naval).is_empty());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).centroid.truncate(2);
    assert!(recon_checked(&w, &naval).is_empty(), "missing centroid remains unreachable");
}

#[test]
fn actual_recon_debits_fuel_credits_enemy_sectors_xp_and_prevents_repeat() {
    let mut w = world();
    let (wing, _) = scout(&mut w, 100);
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    assert!(w.pools.fuel[0] < fuel);
    tick_air_recon(&mut w);
    let row = w.air.recon_intel.iter().find(|r| r.observer == 0 && r.target == 1).unwrap();
    assert!(row.pool_micro[0] > 0 && row.pool_micro[1] > 0 && row.pool_micro[3] > 0);
    assert_eq!(row.pool_micro[2], 0);
    assert!(aoww_core::sim::air_training::air_wing_xp(&w, wing) > 0.0 && aoww_core::sim::air_training::air_wing_xp(&w, wing) <= 0.05);
    assert_eq!(aoww_core::sim::air_recon::air_recon_intel_levels(&w, 0, 0), [0.0; 4]);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let fuel = w.pools.fuel[0];
    tick_air_recon(&mut w);
    prepare_air_flights_day(&mut w);
    assert_eq!((aoww_core::sim::world_day::checksum(&w), w.pools.fuel[0]), (checksum, fuel));
}

#[test]
fn scouts_require_real_range_and_fuel_and_cannot_train_or_fake_bombing() {
    let mut w = world();
    let (id, model) = scout(&mut w, 100);
    assert!(aoww_core::sim::air_operations::air_mission_order_error(&w, CountryId(0), id, AirMission::Training, None).is_some());
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.remove("air_range");
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    tick_air_recon(&mut w);
    assert_eq!(w.pools.fuel[0], fuel);
    assert!(w.air.recon_intel.is_empty());
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_range".into(), 10_000.0);
    w.equipment.equipment_designs[0][0].plan.stats.remove("fuel_consumption");
    assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::MissingFuelData));
}

#[test]
fn country_intel_decays_without_flights_and_land_observations_expire() {
    let mut w = world();
    let (id, _) = scout(&mut w, 100);
    prepare_air_flights_day(&mut w);
    tick_air_recon(&mut w);
    let before = aoww_core::sim::air_recon::air_recon_intel_levels(&w, 0, 1);
    w.air.wings[0].mission = AirMission::None;
    let province = w.controller.iter().position(|&c| c == 1).unwrap() as u32;
    w.air.recon_spots = vec![aoww_world::state::air_recon::ReconSpot {
        observer: 0,
        target: 1,
        location: province,
        naval: false,
        quality_micro: 1_000_000,
        last_day: w.day,
    }];
    assert!(aoww_core::sim::air_recon::air_recon_visible(&w, 0, province));
    assert!(!aoww_core::sim::air_recon::air_recon_visible(&w, 1, province));
    w.day += 1;
    tick_air_recon(&mut w);
    assert!(aoww_core::sim::air_recon::air_recon_intel_levels(&w, 0, 1)[0] < before[0]);
    assert!(aoww_core::sim::air_recon::air_recon_visible(&w, 0, province));
    w.day += 20;
    assert!(!aoww_core::sim::air_recon::air_recon_visible(&w, 0, province));
    tick_air_recon(&mut w);
    assert!(w.air.recon_spots.is_empty());
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == id).unwrap().completion_day, Some(0));
}

#[test]
fn scout_reserve_draw_and_named_intake_keep_identity_and_other_plane_totals() {
    let mut w = world();
    let (_, model) = scout(&mut w, 20);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    synchronize_aircraft_service(&mut w).unwrap();
    let before = (w.pools.fighters.clone(), w.pools.cas.clone(), w.pools.bombers.clone(), w.pools.transports.clone());
    let (n, lots) = draw_cargo_aircraft(&mut w, CountryId(0), 4, 7, &Default::default());
    assert_eq!(n, 7);
    assert_eq!(lots.0.get(&model), Some(&7));
    let (accepted, kept) = receive_cargo_aircraft(&mut w, CountryId(1), &[0, 0, 0, 0, 7], &lots);
    assert_eq!(accepted[4], 7);
    assert_eq!(kept, lots);
    assert_eq!((w.pools.scouts[0], w.pools.scouts[1]), (13, 7));
    assert_eq!((w.pools.fighters, w.pools.cas, w.pools.bombers, w.pools.transports), before);
}

#[test]
fn recon_checksums_include_stock_pools_dates_and_observation_identity() {
    let mut w = world();
    let base = aoww_core::sim::world_day::checksum(&w);
    w.pools.scouts[0] = 1;
    assert_ne!(aoww_core::sim::world_day::checksum(&w), base);
    w.pools.scouts[0] = 0;
    assert_eq!(aoww_core::sim::world_day::checksum(&w), base);
    let p = w.controller.iter().position(|&c| c == 1).unwrap() as u32;
    w.air.recon_spots.push(aoww_world::state::air_recon::ReconSpot {
        observer: 0,
        target: 1,
        location: p,
        quality_micro: 1,
        naval: false,
        last_day: 0,
    });
    let hash = aoww_core::sim::world_day::checksum(&w);
    assert_ne!(hash, base);
    w.air.recon_spots[0].quality_micro += 1;
    assert_ne!(aoww_core::sim::world_day::checksum(&w), hash);
    let mut bad = Bin::writer();
    w.air.recon_spots[0].last_day = 1;
    state_air_recon(&mut w, &mut bad);
    assert!(bad.written().is_err());
}

#[test]
fn scout_production_enters_its_own_reserve_and_deployment_consumes_that_pool() {
    let mut w = world();
    let before = (w.pools.fighters[0], w.pools.cas[0], w.pools.bombers[0], w.pools.transports[0]);
    let line = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[0] =
        vec![ProductionLine { id: line, equipment_type: EquipmentType::Scout, factories: 4, efficiency: 1000, ..Default::default() }];
    for _ in 0..30 {
        aoww_core::testkit::scenarios::production(&mut w);
        w.day += 1;
    }
    assert!(w.pools.scouts[0] > 0);
    let count = w.pools.scouts[0].min(100) as u32;
    let base = (0..w.st.states.len())
        .find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0 && w.buildings.state_air_base[s] > 0)
        .unwrap();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(0),
            base_state: base as u16,
            wing_type: AirWingType::Scout,
            count,
        }),
    );
    assert_eq!(w.air.wings[0].wing_type, AirWingType::Scout);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[0].scouts, w.pools.scouts[0] - count as i32);
    assert_eq!((w.pools.fighters[0], w.pools.cas[0], w.pools.bombers[0], w.pools.transports[0]), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game equipment and reconnaissance defines")]
fn native_fixed_scout_cost_range_fuel_and_intel_inputs_are_kept_separate() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    for (name, range) in [("scout_plane_equipment_1", 1300.0), ("scout_plane_equipment_2", 1700.0)] {
        assert_eq!(data.equipment.kind_of(name), Some(EquipmentType::Scout));
        let plan = data.equipment.resolve_design(name, None, &Default::default(), &Default::default()).unwrap();
        assert!(plan.complete);
        assert!(plan.modules.is_empty());
        assert_eq!(plan.ic_cost, 2000);
        assert!(
            data.equipment
                .resolve_design(name, None, &BTreeMap::from([("engine_type_slot".into(), "engine_1_1x".into())]), &Default::default())
                .is_err()
        );
        assert!((plan.stats["air_range"] - range).abs() < 1e-6);
        assert_eq!(plan.stats["air_attack"], 0.0);
        assert!((plan.stats["fuel_consumption"] - 0.26).abs() < 1e-6);
    }
    assert_eq!(w.st.defines.air_recon.maximums, [25.0, 20.0, 30.0, 20.0]);
    assert_eq!(w.st.defines.air_recon.land_distribution, [10.0, 6.0, 0.0, 3.0]);
    assert_eq!(w.st.defines.air_recon.sea_distribution, [0.0, 0.0, 10.0, 0.0]);
    assert!(!aoww_sim_naval_air::air_operations::air_mission_allowed(AirWingType::Scout, AirMission::Training));
}
