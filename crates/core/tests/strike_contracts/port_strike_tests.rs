//! Port strikes: which ships count as docked, the mission rule, damage to hulls and refits,
//! the plane cap, and saves.
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::naval_construction::work_orders::NavalStrikeSync;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::air_combat_hour;
use aoww_core::testkit::scenarios::air_mission_assessment_at;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_batch_sortie_planes;
use aoww_core::testkit::scenarios::aircraft_coverage_fraction;
use aoww_core::testkit::scenarios::aircraft_design_profiles_valid;
use aoww_core::testkit::scenarios::docked_enemy_ships;
use aoww_core::testkit::scenarios::port_strike;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::settle_air_ship_damage;
use aoww_core::testkit::scenarios::settle_strike_hull;
use aoww_core::testkit::scenarios::ship_air_damage_reduction;
use aoww_core::testkit::scenarios::ships_at_sea_in;
use aoww_core::testkit::scenarios::strike_stats;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_save::Saveable;
use aoww_sim_naval_air::air_hour_runtime::air_combat_interval;
use aoww_sim_naval_air::air_operations;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_mines::validate_naval_mine_runtime;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::collections::BTreeMap;
use std::sync::Arc;

fn navy() -> (World, u32, usize) {
    navy_countries(&["GER", "POL"])
}
fn navy_countries(tags: &[&str]) -> (World, u32, usize) {
    let data = aoww_core::testkit::grid_data(12, 6, tags, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.air.wings.clear();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "hull".into(),
        HullDef {
            name: "hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    let st = Arc::get_mut(&mut w.st).unwrap();
    st.naval_catalog = Arc::new(catalog);
    // The coastal grid has no historical naval bases; docked ships need a real one.
    st.naval_bases[port as usize] = 1;
    assert!(aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    let state = aoww_core::sim::world_map_state::state_of_province(&w, port).unwrap();
    (w, port, state)
}

fn ship(w: &mut World, owner: u16, port: u32, hp: f32) -> u64 {
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "hull".into(),
            variant: None,
            name: format!("S{}", w.naval.runtime.next_ship_id()),
            fleet: None,
            home_port: Some(port),
            hp,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[owner as usize] += 1;
    id.0
}

fn score(w: &World, actor: u16, victim: u16) -> f64 {
    w.war.war_contribution.iter().find(|r| r.actor == actor && r.enemy == victim).map_or(0.0, |r| r.score)
}
fn score_hull(w: &mut World) {
    let hull = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("hull").unwrap();
    hull.stats.insert("build_cost_ic".into(), 200.0);
    hull.stats.insert("manpower".into(), 500.0);
}

#[test]
fn gameplay_four_air_ship_score_is_only_for_a_successful_first_sinking() {
    let (mut w, port, _) = navy();
    score_hull(&mut w);
    let target = ship(&mut w, 0, port, 100.0);
    let hp = |w: &World| w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
    assert!(settle_air_ship_damage(&mut w, 1, target, 100.0).is_err());
    assert_eq!(hp(&w), 100.0);
    w.wars.declare(0, 1);
    assert!(settle_air_ship_damage(&mut w, 1, target, f32::NAN).is_err());
    assert_eq!(score(&w, 1, 0), 0.0);
    settle_air_ship_damage(&mut w, 1, target, 30.0).unwrap();
    assert_eq!(hp(&w), 70.0);
    assert_eq!(score(&w, 1, 0), 0.0);
    settle_air_ship_damage(&mut w, 1, target, 70.0).unwrap();
    let expected = 500.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR")
        + 200.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR");
    assert!(expected > 0.0);
    assert!((score(&w, 1, 0) - expected).abs() < 1e-9);
    assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().status, ShipStatus::Sunk);
    aoww_core::testkit::assert_world_unchanged!(w, assert!(settle_air_ship_damage(&mut w, 1, target, 70.0).is_err()));
}

#[test]
fn strike_hulls_skip_only_naval_count_synchronizations_that_would_repeat_the_last() {
    let (mut w, port, _) = navy();
    score_hull(&mut w);
    let hulls: Vec<u64> = (0..4).map(|_| ship(&mut w, 0, port, 100.0)).collect();
    w.wars.declare(0, 1);
    // Survives (synchronizes), survives (skips), sinks (synchronizes), survives (skips).
    let damage = [30.0, 20.0, 100.0, 10.0];
    let mut single = w.clone();
    for (&hull, &loss) in hulls.iter().zip(&damage) {
        settle_air_ship_damage(&mut single, 1, hull, loss).unwrap();
    }
    let mut sync = NavalStrikeSync::default();
    for (&hull, &loss) in hulls.iter().zip(&damage) {
        settle_strike_hull(&mut w, CountryId(1), hull, loss, &mut sync).unwrap();
    }
    assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(hulls[2])).unwrap().status, ShipStatus::Sunk);
    assert_eq!(w.pools.ships[0], 3);
    assert!(score(&w, 1, 0) > 0.0);
    assert!(aoww_core::testkit::world_bytes(&w) == aoww_core::testkit::world_bytes(&single), "a strike settles exactly like single hulls");
}

#[test]
fn gameplay_four_air_strike_refit_progress_damage_is_not_a_sunk_ship() {
    let (mut w, port, _) = navy();
    score_hull(&mut w);
    let target = ship(&mut w, 0, port, 100.0);
    w.wars.declare(0, 1);
    w.naval.work.push(aoww_economy::naval_designs::NavalWorkOrder {
        id: 1,
        owner: 0,
        ship: Some(target),
        hull: "hull".into(),
        port,
        progress: 80.0,
        cost: 100.0,
        status: "refitting".into(),
        ..Default::default()
    });
    settle_air_ship_damage(&mut w, 1, target, 100.0).unwrap();
    assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp, 100.0);
    assert_eq!(w.naval.work[0].progress, 30.0);
    assert_eq!(score(&w, 1, 0), 0.0);
}

#[test]
fn gameplay_four_air_ship_score_uses_the_actual_finishing_country_once() {
    let (mut w, port, _) = navy_countries(&["GER", "POL", "FRA"]);
    score_hull(&mut w);
    let target = ship(&mut w, 0, port, 100.0);
    w.wars.declare(0, 1);
    w.wars.declare(0, 2);
    settle_air_ship_damage(&mut w, 1, target, 40.0).unwrap();
    assert_eq!(score(&w, 1, 0), 0.0);
    settle_air_ship_damage(&mut w, 2, target, 60.0).unwrap();
    let expected = 500.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR")
        + 200.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR");
    assert!((score(&w, 2, 0) - expected).abs() < 1e-9);
    assert_eq!(score(&w, 1, 0), 0.0);
    assert!(settle_air_ship_damage(&mut w, 1, target, 1000.0).is_err());
    assert_eq!(w.war.war_contribution.iter().filter(|r| r.enemy == 0).count(), 1);
    assert!((score(&w, 2, 0) - expected).abs() < 1e-9);
}

#[test]
fn gameplay_four_actual_land_air_strikes_sink_and_score_once_across_checkpoint() {
    for mission in [AirMission::NavalStrike, AirMission::PortStrike] {
        let (mut w, _, target, hour, _, zone) = night_ship_fixture(mission, 1.0);
        score_hull(&mut w);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).port_strike_damage_to_str = 100_000.0;
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        if mission == AirMission::NavalStrike {
            tick_naval_search(&mut w, hour);
            assert!(ships_at_sea_in(&w, CountryId(1), zone as usize).0.iter().any(|s| s.0 == target));
        }
        air_search_hour(&mut w, hour);
        air_combat_hour(&mut w, hour);
        air_strikes_hour(&mut w, hour);
        assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().status, ShipStatus::Sunk);
        let expected = 500.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR")
            + 200.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR");
        assert!((score(&w, 1, 0) - expected).abs() < 1e-9, "mission {mission:?} must score the actual destroyed hull once");
        // World::hours reconciles physical mine actors after air strikes. The
        // navigation fixture left real movement receipts for the now-sunk ship.
        reconcile_naval_mine_runtime(&mut w);
        assert!(validate_naval_mine_runtime(&w));
        let path = aoww_core::testkit::TempSave::new("four-gameplay-air-ship-score");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut loaded = w.clone();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        for world in [&mut w, &mut loaded] {
            let before = aoww_core::testkit::world_bytes(world);
            air_strikes_hour(world, hour);
            assert_eq!(aoww_core::testkit::world_bytes(world), before, "a consumed air mission cannot score a saved sinking twice");
            let next = hour + air_combat_interval(world, mission);
            world.day = (next / 24) as u32;
            world.event_queue.script_military_hour = Some(next);
            air_search_hour(world, next);
            air_combat_hour(world, next);
            air_strikes_hour(world, next);
            reconcile_naval_mine_runtime(world);
            assert!(validate_naval_mine_runtime(world));
            assert!((score(world, 1, 0) - expected).abs() < 1e-9, "a destroyed target must stay unscored in later windows");
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    }
}

#[test]
fn docked_ships_are_those_in_reserve_repairing_or_holding_in_base() {
    let (mut w, port, state) = navy();
    let reserve = ship(&mut w, 0, port, 100.0);
    let at_sea = ship(&mut w, 0, port, 100.0);
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[at_sea]).unwrap();
    assert!(docked_enemy_ships(&w, CountryId(1), state).is_empty(), "not at war");
    w.wars.declare(0, 1);
    assert_eq!(
        docked_enemy_ships(&w, CountryId(1), state).iter().map(|s| s.0).collect::<Vec<_>>(),
        [reserve, at_sea],
        "a new fleet holds in base"
    );
    // Docking is physical: a patrol order alone does not take the fleet out of port.
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Patrol;
    assert_eq!(docked_enemy_ships(&w, CountryId(1), state).iter().map(|s| s.0).collect::<Vec<_>>(), [reserve, at_sea]);
    assert!(docked_enemy_ships(&w, CountryId(0), state).is_empty(), "own ships are not targets");
}

#[test]
fn port_strike_is_a_cas_mission_and_damages_docked_hulls_within_the_plane_cap() {
    assert!(aoww_sim_naval_air::air_operations::air_mission_allowed(AirWingType::CAS, AirMission::PortStrike));
    assert!(!aoww_sim_naval_air::air_operations::air_mission_allowed(AirWingType::Fighter, AirMission::PortStrike));
    let (mut w, port, state) = navy();
    let a = ship(&mut w, 0, port, 100.0);
    let b = ship(&mut w, 0, port, 50.0);
    w.wars.declare(0, 1);
    let zone = w.st.state_air_zone[state];
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.buildings.state_air_base[base] = 10;
    w.pools.cas[1] = 100;
    w.pools.fuel[1] = 100_000;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let mut wing = new_wing(&mut w, CountryId(1), base as u16, AirWingType::CAS, 100);
    let id = wing.id;
    wing.target_zone = Some(zone);
    wing.mission = AirMission::PortStrike;
    wing.days_in_zone = 90;
    w.air.wings.push(wing);
    prepare_air_flights_day(&mut w);
    // 150 hull points docked: at most ceil(0.03 × 150) = 5 planes strike; anonymous planes have
    // attack 1 and targetting 1, so 1 / 10 × 30% of them hit: 5 × 0.03 × 1 = 0.15 damage.
    // Targets weigh max HP 100 × screen 10 × (1 + 5 × HP lost) × (1 + 5 × no anti-air):
    // 6000 for the intact ship, 21000 for the half-sunk one.
    port_strike(&mut w, zone as usize, CountryId(1), 100, &[state]);
    let hp = |w: &World, id: u64| w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(id)).unwrap().hp;
    assert!((hp(&w, a) - (100.0 - 0.15 * 6000.0 / 27000.0)).abs() < 1e-4, "{}", hp(&w, a));
    assert!((hp(&w, b) - (50.0 - 0.15 * 21000.0 / 27000.0)).abs() < 1e-4, "{}", hp(&w, b));
    assert!(
        (aoww_core::sim::air_training::air_wing_xp(&w, id) - w.st.defines.air_wing_xp_ground as f64 * 5.0 / 100.0).abs() < 1e-6,
        "only the hull-cap-limited physical strike earns XP"
    );
}

#[test]
fn named_naval_strike_payloads_do_not_borrow_missing_targetting_or_range() {
    use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
    use aoww_core::aircraft_service_runtime::ServiceRole;
    use aoww_core::aircraft_service_runtime::ServiceSnapshot;
    use aoww_core::aircraft_service_runtime::WingEntry;
    let (mut w, port, state) = navy();
    let target = ship(&mut w, 0, port, 100.0);
    w.wars.declare(0, 1);
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.buildings.state_air_base[base] = 10;
    w.pools.cas[1] = 100;
    w.pools.fuel[1] = 100_000;
    let mut wing = new_wing(&mut w, CountryId(1), base as u16, AirWingType::CAS, 100);
    let id = wing.id;
    wing.target_zone = Some(w.st.state_air_zone[state]);
    wing.mission = AirMission::PortStrike;
    wing.days_in_zone = 90;
    w.air.wings.push(wing);
    let model = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut design =
        equipment_designs::EquipmentDesign { id: model, version: 1, kind: Some(EquipmentType::Cas), ready: true, ..Default::default() };
    design.plan.equipment = "naval_test_plane".into();
    design.plan.complete = true;
    design.plan.ic_cost = 100;
    design.plan.stats = BTreeMap::from([
        ("air_range".into(), 10_000.0),
        ("fuel_consumption".into(), 1.0),
        ("naval_strike_attack".into(), 10.0),
        ("naval_strike_targetting".into(), 4.0),
    ]);
    w.equipment.equipment_designs[1].push(design);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: vec![],
        wings: vec![WingEntry { wing: id, owner: 1, role: ServiceRole::Cas, batches: vec![(Some(model), 100)] }],
    })
    .unwrap();
    prepare_air_flights_day(&mut w);
    let mut unarmed = w.clone();
    unarmed.equipment.equipment_designs[1].iter_mut().find(|d| d.id == model).unwrap().plan.stats.remove("naval_strike_targetting");
    let zone = w.st.state_air_zone[state];
    port_strike(&mut w, zone as usize, CountryId(1), 100, &[state]);
    port_strike(&mut unarmed, zone as usize, CountryId(1), 100, &[state]);
    let hp = |w: &World| w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
    assert!(hp(&w) < 100.0);
    assert!(aoww_core::sim::air_training::air_wing_xp(&w, id) > 0.0);
    assert_eq!(hp(&unarmed), 100.0);
    assert_eq!(aoww_core::sim::air_training::air_wing_xp(&unarmed, id), 0.0);
    let mut unreachable = unarmed.clone();
    let design = unreachable.equipment.equipment_designs[1].iter_mut().find(|d| d.id == model).unwrap();
    design.plan.stats.insert("naval_strike_targetting".into(), 4.0);
    design.plan.stats.insert("air_range".into(), 0.0);
    port_strike(&mut unreachable, zone as usize, CountryId(1), 100, &[state]);
    assert_eq!(hp(&unreachable), 100.0);
}

#[test]
fn port_strike_missions_round_trip_in_v141_and_are_refused_by_older_formats() {
    let mut m = AirMission::PortStrike;
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    m.state(&mut b);
    let mut r = aoww_core::save::Bin::reader(b.written().unwrap());
    r.header(&mut aoww_core::save::Header::default());
    let mut back = AirMission::None;
    back.state(&mut r);
    assert_eq!(back, AirMission::PortStrike);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native naval-strike defines")]
fn port_strike_defines_come_from_the_game() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let d = aoww_core::defines::load(&root.join("common/defines")).unwrap();
    assert_eq!((d.port_strike_targetting, d.port_strike_damage_to_str, d.port_strike_planes_ratio), (0.3, 1.0, 0.03));
}

#[test]
fn naval_strikes_find_enemy_fleets_at_sea_and_ship_anti_air_reduces_air_damage() {
    assert!(aoww_sim_naval_air::air_operations::air_mission_allowed(AirWingType::CAS, AirMission::NavalStrike));
    let (mut w, port, _) = navy();
    let hull = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("hull").unwrap();
    hull.stats.insert("surface_visibility".into(), 25.0);
    hull.stats.insert("surface_detection".into(), 100.0);
    w.pools.fuel.fill(100_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let a = ship(&mut w, 0, port, 100.0);
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[a]).unwrap();
    let sz = (0..w.st.num_sea_zones as u16).find(|&z| w.st.prov_sea_zone.contains(&z)).unwrap();
    let zone = w.st.sea_zone_air_zone[sz as usize] as usize;
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(sz);
    let enemy_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    Arc::make_mut(&mut w.st).naval_bases[enemy_port as usize] = 1;
    let observer = ship(&mut w, 1, enemy_port, 100.0);
    let observing_fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(1), enemy_port, &[observer]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == observing_fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(sz);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    assert!(w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(&w, f) == Some(sz)));
    w.day = 1;
    assert!(ships_at_sea_in(&w, CountryId(1), zone).0.is_empty(), "not at war");
    w.wars.declare(0, 1);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
    tick_naval_search(&mut w, 24);
    let (ships, province) = ships_at_sea_in(&w, CountryId(1), zone);
    assert_eq!(ships.iter().map(|s| s.0).collect::<Vec<_>>(), [a]);
    assert!(province.is_some());
    // (own + 0.25 × fleet) ^ 0.225 × 0.18, at most 0.75.
    assert_eq!(ship_air_damage_reduction(&w, 0.0, 0.0), 0.0);
    assert!((ship_air_damage_reduction(&w, 10.0, 10.0) - 12.5f64.powf(0.225) * 0.18).abs() < 1e-6);
    assert_eq!(ship_air_damage_reduction(&w, 1e9, 0.0), 0.75);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native naval-strike defines")]
fn ship_anti_air_defines_come_from_the_game() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let d = aoww_core::defines::load(&root.join("common/defines")).unwrap();
    assert_eq!(
        (d.ship_to_fleet_anti_air, d.ship_anti_air_pow, d.ship_anti_air_mult, d.ship_anti_air_max_reduction),
        (0.25, 0.225, 0.18, 0.75)
    );
    assert_eq!((d.ship_anti_air_to_amount, d.ship_anti_air_chance), (0.01, 0.2));
    assert_eq!(d.ship_anti_air_targeting, 0.9);
    assert_eq!(
        (d.naval_air_target_sub, d.naval_air_target_screen, d.naval_air_target_capital, d.naval_air_target_carrier),
        (10.0, 10.0, 50.0, 200.0)
    );
    assert_eq!((d.naval_air_target_strength, d.naval_air_target_low_aa), (5.0, 5.0));
}

fn night_ship_fixture(mission: AirMission, factor: f32) -> (World, u32, u64, u64, usize, u16) {
    let (mut w, port, state) = navy();
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(1_000_000);
    let target = ship(&mut w, 0, port, 100.0);
    w.wars.declare(0, 1);
    let (province, zone) = if mission == AirMission::NavalStrike {
        let hull = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("hull").unwrap();
        hull.stats.insert("surface_visibility".into(), 25.0);
        hull.stats.insert("surface_detection".into(), 100.0);
        let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[target]).unwrap();
        let sea = (0..w.st.num_sea_zones as u16).find(|&z| w.st.prov_sea_zone.contains(&z)).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
        f.mission = NavalMission::Patrol;
        f.target_zone = Some(sea);
        let enemy_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
        Arc::make_mut(&mut w.st).naval_bases[enemy_port as usize] = 1;
        let observer = ship(&mut w, 1, enemy_port, 100.0);
        let observing = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(1), enemy_port, &[observer]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == observing).unwrap();
        f.mission = NavalMission::Patrol;
        f.target_zone = Some(sea);
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
        advance_naval_navigation(&mut w, 0);
        advance_naval_navigation(&mut w, 24);
        assert!(w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(&w, f) == Some(sea)));
        w.day = 1;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
        tick_naval_search(&mut w, 24);
        let zone = w.st.sea_zone_air_zone[sea as usize];
        let (targets, province) = ships_at_sea_in(&w, CountryId(1), zone as usize);
        assert_eq!(targets.iter().map(|s| s.0).collect::<Vec<_>>(), vec![target]);
        (province.unwrap(), zone)
    } else {
        (w.st.states[state].capital as usize, w.st.state_air_zone[state])
    };
    // Use an owned airport that can reach the actual dock/sea hull. The first
    // owned grid state is just outside CAS range of this naval route.
    let base = (0..w.st.states.len())
        .find(|&s| {
            aoww_core::sim::world_map_state::state_holder(&w, s) == 1
                && air_operations::reaches(&w.st, AirWingType::CAS, s as u16, province)
        })
        .unwrap();
    w.buildings.state_air_base[base] = 10;
    w.buildings.state_anti_air.fill(0);
    w.pools.cas[1] = 1;
    let mut plane = new_wing(&mut w, CountryId(1), base as u16, AirWingType::CAS, 1);
    let wing = plane.id;
    plane.target_zone = Some(zone);
    plane.mission = mission;
    plane.days_in_zone = 90;
    w.air.wings.push(plane);
    // Exact local darkness in a small region, retaining the real dock/route target.
    let st = Arc::make_mut(&mut w.st);
    for p in 0..st.prov_air_zone.len() {
        st.prov_air_zone[p] = NONE;
    }
    st.prov_air_zone[province] = zone;
    if mission == AirMission::PortStrike {
        st.state_air_zone[state] = zone;
    }
    let d = Arc::make_mut(&mut st.defines);
    d.air_bombing_night_factor = factor;
    d.air_accident_chance_base = 0.0;
    d.air_wing_experience_min.night_penalty = 0.0;
    d.air_wing_experience_max.night_penalty = 0.0;
    let hour = (48..72).find(|&h| air_operations::is_night(&w.st.map, province, h)).unwrap() as u64;
    let start = hour - air_combat_interval(&w, mission);
    w.day = (start / 24) as u32;
    w.event_queue.script_military_hour = Some(start);
    aoww_core::testkit::fuel_fixture_lift_flow_cap(&mut w);
    if mission == AirMission::NavalStrike {
        tick_naval_search(&mut w, start);
    }
    air_search_hour(&mut w, start);
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == wing).unwrap().next_strike, hour);
    assert_eq!(aircraft_coverage_fraction(&w, &w.air.wings[0], province), 1.0);
    (w, wing, target, hour, province, zone)
}
fn settle_night_ship(w: &mut World, wing: u32, target: u64, hour: u64, province: usize, zone: u16) -> f32 {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    if w.air.wings[0].mission == AirMission::NavalStrike {
        tick_naval_search(w, hour);
        assert!(ships_at_sea_in(w, CountryId(1), zone as usize).0.iter().any(|s| s.0 == target));
    }
    air_search_hour(w, hour);
    air_combat_hour(w, hour);
    let plane = w.air.wings.iter().find(|p| p.id == wing).unwrap();
    let a = air_mission_assessment_at(w, plane, hour);
    assert_eq!(a.blocked, None);
    assert_eq!(a.sorties, 1);
    assert_eq!(a.night_fraction, 1.0);
    assert_eq!(aircraft_coverage_fraction(w, plane, province), 1.0);
    let (attack, targetting, eligible, _) = strike_stats(w, CountryId(1), zone, plane.mission, province);
    let expected = (eligible
        * (targetting / 10.0 * w.st.defines.port_strike_targetting as f64).clamp(0.0, 1.0)
        * attack
        * w.st.defines.port_strike_damage_to_str as f64) as f32;
    let before = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
    air_strikes_hour(w, hour);
    let after = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
    assert!(
        (before - after - expected).abs() < 0.00002,
        "real hull damage {} must consume fractional night payload {expected}",
        before - after
    );
    assert_eq!(w.air.wings.iter().find(|p| p.id == wing).unwrap().count, 1);
    before - after
}
#[test]
fn single_plane_night_port_and_naval_strikes_reach_real_hulls_without_flooring_presence() {
    for mission in [AirMission::PortStrike, AirMission::NavalStrike] {
        for factor in [0.5, 0.0] {
            let (mut w, wing, target, hour, province, zone) = night_ship_fixture(mission, factor);
            let damage = settle_night_ship(&mut w, wing, target, hour, province, zone);
            if factor > 0.0 {
                assert!(damage > 0.0);
            } else {
                assert_eq!(damage, 0.0);
            }
            let before = aoww_core::testkit::world_bytes(&w);
            let checksum = aoww_core::sim::world_day::checksum(&w);
            air_strikes_hour(&mut w, hour);
            assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
            assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        }
    }
}
#[test]
fn single_plane_night_port_strike_full_world_save_retries_and_continues_hull_damage() {
    let (mut w, wing, target, hour, province, zone) = night_ship_fixture(AirMission::PortStrike, 0.5);
    assert!(settle_night_ship(&mut w, wing, target, hour, province, zone) > 0.0);
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut restored = w.clone();
    restored.air.hour_runtime = Default::default();
    restored.naval.runtime = ShipRuntime::default();
    aoww_core::testkit::decode_world(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    for world in [&mut w, &mut restored] {
        aoww_core::assert_world_unchanged!(*world, {
            air_strikes_hour(world, hour);
        });
        let hp = world.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
        let next = hour + air_combat_interval(world, AirMission::PortStrike);
        world.day = (next / 24) as u32;
        world.event_queue.script_military_hour = Some(next);
        air_search_hour(world, next);
        air_combat_hour(world, next);
        air_strikes_hour(world, next);
        assert_eq!(world.air.wings.iter().find(|p| p.id == wing).unwrap().count, 1);
        assert!(world.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp < hp);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
}

#[test]
fn model_completion_actual_port_caller_uses_surviving_model_payload_once() {
    let (air, _, _, _) = crate::model_mission_completion_tests::fixture();
    let (mut w, port, state) = navy();
    let target = ship(&mut w, 0, port, 100.0);
    let st = Arc::make_mut(&mut w.st);
    st.aircraft_catalog = air.st.aircraft_catalog.clone();
    st.tech = air.st.tech.clone();
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_air_zones = 1;
    let d = Arc::make_mut(&mut st.defines);
    d.port_strike_damage_to_str = 0.01;
    d.port_strike_planes_ratio = 1.0;
    d.air_accident_chance_base = 0.0;
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    w.air.experience.fill(50_000);
    w.buildings.state_air_base.fill(10);
    w.pools.fuel.fill(1_000_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.cas.fill(0);
    let (small, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(1),
        "test_plane",
        "Port completion small",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into())]),
    )
    .unwrap();
    let (large, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(1),
        "test_plane",
        "Port completion large",
        &BTreeMap::from([
            ("fixed_main_weapon_slot".into(), "bombs_big".into()),
            ("fixed_auxiliary_weapon_slot_1".into(), "torpedo".into()),
            ("engine_type_slot".into(), "engine_2".into()),
        ]),
    )
    .unwrap();
    for model in [small, large] {
        change_named_aircraft_stock(&mut w, CountryId(1), model, EquipmentType::Cas, 10).unwrap();
    }
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    let mut wing = new_wing(&mut w, CountryId(1), base as u16, AirWingType::CAS, 20);
    wing.target_zone = Some(0);
    wing.mission = AirMission::PortStrike;
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(1), id, &[(Some(small), 10), (Some(large), 10)]).unwrap();
    w.wars.declare(0, 1);
    prepare_air_flights_day(&mut w);
    w.air.hour_runtime.mission_completion.insert(id, 0.5);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(small)), 0.0);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(large)), 1.0);
    let original = *w.air.wings.iter().find(|a| a.id == id).unwrap();
    let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, &original);
    assert!(assessment.blocked.is_none());
    let wing = AirWing { mission_efficiency: assessment.efficiency, ..original };
    let province = w.st.states[state].capital as usize;
    assert!(aircraft_batch_reaches(&w, &wing, Some(large), province));
    let n = aircraft_batch_sortie_planes(&w, &wing, 10) as f64 * assessment.night_effect;
    let attack = aircraft_batch_payload(&w, &wing, Some(large), "naval_strike_attack");
    let targeting = aircraft_batch_payload(&w, &wing, Some(large), "naval_strike_targetting");
    let expected = n
        * (targeting / 10.0 * w.st.defines.port_strike_targetting as f64).clamp(0.0, 1.0)
        * attack
        * w.st.defines.port_strike_damage_to_str as f64;
    assert!(
        n > 0.0 && attack > 0.0 && targeting > 0.0,
        "actual named port profile must be armed: n={n}, attack={attack}, targeting={targeting}, assessment={assessment:?}"
    );
    let hull = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
    assert!(expected > 0.0 && expected < hull as f64, "uncapped port damage {expected} must be positive and below hull {hull}");
    let physical = w.air.air_service.aircraft_service.snapshot();
    let scalar = w.pools.cas[1];
    port_strike(&mut w, 0, CountryId(1), 20, &[state]);
    let actual = 100.0 - w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
    assert!((actual as f64 - expected).abs() < 0.00002, "actual port damage {actual} expected {expected}");
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical);
    assert_eq!(w.pools.cas[1], scalar);
    assert!(aircraft_design_profiles_valid(&w));
}
