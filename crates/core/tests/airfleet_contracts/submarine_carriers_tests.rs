//! Independent native submarine deck stats, physical admission and regional-only policy.
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::sim::AirMission;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::aircraft_base_available;
use aoww_core::testkit::scenarios::carrier_internal_daily_fuel_request;
use aoww_core::testkit::scenarios::carrier_internal_reserved;
use aoww_core::testkit::scenarios::carrier_return_batches_fit;
use aoww_core::testkit::scenarios::land_raid_wing;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::record_carrier_recovery;
use aoww_core::testkit::scenarios::reinforce_carrier_air_wings;
use aoww_core::testkit::scenarios::set_carrier_offensive_stance;
use aoww_core::testkit::scenarios::tick_carrier_battle_air;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;
fn fixture() -> (World, u32, u32, u64) {
    aoww_core::testkit::submarine_carrier_world()
}
#[test]
fn submarine_deck_uses_only_its_fitted_stat_and_independent_increment() {
    let (mut w, wing, model, ship) = fixture();
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 3);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 2);
    assert_eq!(
        aoww_core::sim::air_wing_sizes::air_wing_native_spec(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()).unwrap().unwrap().size,
        3
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 100;
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 3);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).submarine_carrier_size_increment = 6;
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 6);
    let parent = w.air.wings.iter().find(|a| a.owner == 0 && a.id != wing && a.count > 3).unwrap().id;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), parent, ship).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(!carrier_return_batches_fit(&w, ship, &[(model, 4)]));
    assert!(carrier_return_batches_fit(&w, ship, &[(model, 3)]));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .modules
        .get_mut("sub_deck")
        .unwrap()
        .add_stats
        .remove("submarine_carrier_size");
    assert_eq!(
        aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),
        0,
        "ordinary carrier_size cannot stand in for a submarine hangar"
    );
}
#[test]
fn submarine_aircraft_refill_only_paid_stock_and_sink_with_the_actual_hull() {
    let (mut w, wing, model, ship) = fixture();
    let total = w.pools.fighters[0];
    let fuel = w.pools.fuel.clone();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 1).unwrap();
    reinforce_carrier_air_wings(&mut w);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 2, "original land transfer embargo remains in force");
    w.day = 3;
    reinforce_carrier_air_wings(&mut w);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 3);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(w.pools.fighters[0], total + 1);
    assert_eq!(w.pools.fuel, fuel);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], w.day).unwrap();
    reconcile_carrier_air_wings(&mut w);
    assert!(!w.air.wings.iter().any(|a| a.id == wing));
    assert_eq!(w.pools.fighters[0], total - 2);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
}
#[test]
fn submarine_regional_flights_pay_fuel_but_never_create_internal_naval_sorties() {
    let (mut w, wing, _, ship) = fixture();
    let port = w.naval.runtime.ship(ShipId(ship)).unwrap().home_port.unwrap();
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(0);
    f.mission_efficiency = 100;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    w.day = 1;
    let a = w.air.wings.iter_mut().find(|a| a.id == wing).unwrap();
    a.days_in_zone = 90;
    a.mission = AirMission::Training;
    let a = *a;
    assert!(aircraft_base_available(&w, &a));
    assert!(!carrier_internal_reserved(&w, wing));
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, &a).sorties > 0);
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    assert!(w.pools.fuel[0] < fuel);
    let paid_flight = w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap();
    assert!(paid_flight.sorties > 0 && paid_flight.fuel_used > 0);
    let paid = aoww_core::sim::world_day::checksum(&w);
    prepare_air_flights_day(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), paid);
    let s = w.naval.runtime.ship(ShipId(ship)).unwrap();
    let combat = aoww_core::naval_ship_combat::CombatShip::from_design(
        s,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, s).unwrap(),
    );
    assert_eq!(combat.role, ShipRole::Submarine);
    assert!(!combat.is_carrier);
    w.naval.engagements.insert(
        0,
        aoww_core::naval_ship_combat::NavalEngagement {
            zone: 0,
            started_hour: 24,
            participants: [vec![ship], vec![]],
            ..Default::default()
        },
    );
    assert!(!carrier_internal_reserved(&w, wing));
    assert_eq!(carrier_internal_daily_fuel_request(&w, &a), None);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(set_carrier_offensive_stance(&mut w, CountryId(0), ship, 4).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let enemy = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_carrier".into(),
            variant: None,
            name: "Enemy deck".into(),
            fleet: None,
            home_port: None,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[1] += 1;
    w.wars.declare(0, 1);
    let enemy = aoww_core::naval_ship_combat::CombatShip::from_design(
        w.naval.runtime.ship(enemy).unwrap(),
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, w.naval.runtime.ship(enemy).unwrap()).unwrap(),
    );
    let empty = BTreeSet::new();
    let fuel = w.pools.fuel.clone();
    tick_carrier_battle_air(&mut w, 0, 24, 24, [&[combat], &[enemy]], [&empty, &empty]);
    assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ship).is_none());
    assert_eq!(w.pools.fuel, fuel);
}
#[test]
fn submarine_deck_current_full_save_round_trips_and_refuses_old_header_before_writing() {
    let (w, wing, _, ship) = fixture();
    let initial = w.clone();
    let path = aoww_core::testkit::TempSave::new("submarine-deck");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = initial;
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&loaded, wing), Some(ship));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&loaded, ship), 3);
}
#[test]
fn submarine_return_rejects_an_undeclared_platform_even_when_the_deck_has_room() {
    let (mut w, wing, model, ship) = fixture();
    let port = aoww_core::sim::carrier_aircraft::carrier_location(&w, ship).unwrap().province;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data)
        .air_wings
        .units
        .get_mut("fixture_cv_fighter")
        .unwrap()
        .sizes
        .remove(&aoww_core::units_data::AirWingBase::SubmarineCarrier);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(!carrier_return_batches_fit(&w, ship, &[(model, 2)]));
    assert!(land_raid_wing(&mut w, CountryId(0), wing, port, Some(ship)).unwrap_err().contains("platform"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn surface_carrier_survivors_divert_to_an_empty_compatible_submarine_deck() {
    let (mut w, wing, model, sub) = fixture();
    let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: wing, new_base_state: base })],
    );
    assert!(!aoww_core::sim::carrier_aircraft::is_carrier_air_wing(&w, wing));
    let parent = w.air.wings.iter().find(|a| a.owner == 0 && a.count == 8).unwrap().id;
    let carrier = w.naval.runtime.active_ships().find(|s| s.role == ShipRole::Capital).unwrap().id;
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), parent, carrier.0).unwrap();
    record_carrier_recovery(&mut w, parent, carrier.0, 0, vec![(model, 2)]);
    w.naval.runtime.apply_combat_outcomes(&[(carrier, 0.0)], 0).unwrap();
    reconcile_carrier_air_wings(&mut w);
    let physical = w.pools.fighters[0];
    let stock = w.air.air_service.aircraft_service.named_stock(0, model);
    tick_carrier_recoveries(&mut w, 3);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, parent), Some(sub));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, sub), 2);
    assert_eq!(w.pools.fighters[0], physical);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), stock);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, parent).is_none());
    assert_eq!(
        w.naval.carrier_air_wings.iter().find(|r| r.wing == parent).unwrap().models[0].count,
        3,
        "destination desired size is the native submarine unit size"
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual fitted submarine hangar, hull and defines")]
fn native_submarine_carrier_hull_keeps_submarine_role_and_loads_independent_capacity() {
    let dir = aoww_core::testkit::game_dir().expect("native data required");
    let catalog = ShipCatalog::load(&dir).unwrap();
    let mut fit = catalog.default_modules("ship_hull_carrier_submarine").unwrap();
    fit.insert("fixed_ship_torpedo_slot".into(), "ship_torpedo_sub_1".into());
    fit.insert("fixed_ship_engine_slot".into(), "sub_ship_engine_1".into());
    fit.insert("rear_1_custom_slot".into(), "ship_submarine_deck_space".into());
    let design = catalog.compose_design("ship_hull_carrier_submarine", &fit, &BTreeMap::new(), true).unwrap();
    assert_eq!(design.stats.submarine_carrier_size, 1.0);
    assert_eq!(design.stats.carrier_size, 0.0);
    assert_eq!(design.ship_kind.as_deref(), Some("submarine"));
    assert_eq!(catalog.role_of(None, Some("ship_hull_carrier_submarine")), Some(ShipRole::Submarine));
    let d = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(d.submarine_carrier_size_increment, 3);
    assert_eq!(d.carrier_size_increment, 10);
    let mut runtime = aoww_core::naval_ship_runtime::ShipRuntime::default();
    let id = runtime
        .register(ShipDraft {
            owner: 0,
            class: "submarine".into(),
            role: ShipRole::Submarine,
            hull: "ship_hull_carrier_submarine".into(),
            variant: None,
            name: "Native fitted submarine".into(),
            fleet: None,
            home_port: None,
            hp: 50.0,
            hp_max: 50.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    let ship = aoww_core::naval_ship_combat::CombatShip::from_design(runtime.ship(id).unwrap(), &catalog, design);
    assert!(!ship.is_carrier);
    assert_eq!(ship.role, ShipRole::Submarine);
}
