//! Mega admission is a native unit declaration, not a blanket CV flag override.
use aoww_core::aircraft_service_runtime::ServicePropertyEntry;
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::sim::AirMission;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::aircraft_base_available;
use aoww_core::testkit::scenarios::carrier_model_allowed_on;
use aoww_core::testkit::scenarios::carrier_model_capable;
use aoww_core::testkit::scenarios::mega_carrier_refit_check;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::record_carrier_recovery;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use std::sync::Arc;
fn fixture() -> (World, u32, u32, u64) {
    aoww_core::testkit::mega_carrier_world()
}
#[test]
fn mega_land_model_admission_refuses_ordinary_decks_and_destructive_refit() {
    let (mut w, wing, model, ship) = fixture();
    assert!(!carrier_model_capable(&w, model));
    assert!(aoww_core::sim::carrier_platforms::mega_carrier_platform(&w, ship));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 30);
    assert!(carrier_model_allowed_on(&w, ship, model));
    assert_eq!(
        aoww_core::sim::air_wing_sizes::air_wing_native_spec(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()).unwrap().unwrap().size,
        10
    );
    let ordinary = w.naval.runtime.active_ships().find(|s| s.id.0 != ship).unwrap().id.0;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ordinary).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let target =
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, w.naval.runtime.ship(ShipId(ordinary)).unwrap())
            .unwrap();
    assert!(mega_carrier_refit_check(&w, ship, &target).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn mega_partial_diversion_transfers_actual_aircraft_without_stock_substitution() {
    let (mut w, wing, model, ship) = fixture();
    let port = w.naval.runtime.ship(ShipId(ship)).unwrap().home_port;
    let alt = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_mega".into(),
            variant: None,
            name: "Alternate mega deck".into(),
            fleet: None,
            home_port: port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    // A different same-model reserve batch must not replace the returning planes.
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 10).unwrap();
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[ServicePropertyEntry {
            owner: 0,
            role: ServiceRole::Fighter,
            wing: None,
            model: Some(model),
            sender: Some(1),
            reliability_delta_ppm: 100_000,
            count: 10,
        }])
        .unwrap();
    let physical = w.air.air_service.aircraft_service.wing_physical_batches(wing);
    let stock = w.air.air_service.aircraft_service.snapshot().stock;
    let total = w.pools.fighters[0];
    record_carrier_recovery(&mut w, wing, ship, 0, vec![(model, 4)]);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_some());
    w.naval.runtime.set_ship_port(0, ShipId(ship), None).unwrap();
    tick_carrier_recoveries(&mut w, 3);
    let child = w.naval.carrier_air_wings.iter().find(|r| r.ship == Some(alt)).unwrap().wing;
    assert_ne!(child, wing);
    assert_eq!(w.air.wings.iter().find(|r| r.id == wing).unwrap().count, 6);
    let returned = w.air.air_service.aircraft_service.wing_physical_batches(child);
    assert_eq!(returned.iter().map(|r| r.count).sum::<u32>(), 4);
    assert_eq!((returned[0].sender, returned[0].reliability_delta_ppm), (physical[0].sender, physical[0].reliability_delta_ppm));
    assert_eq!(w.air.air_service.aircraft_service.snapshot().stock, stock);
    assert_eq!(w.pools.fighters[0], total);
    assert!(w.naval.carrier_air_wings.iter().filter(|r| r.wing == wing || r.wing == child).all(|r| r.mega_carrier));
}
#[test]
fn mega_regional_flights_consume_paid_fuel_once() {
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
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    assert!(w.pools.fuel[0] < fuel);
    let receipt = w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap();
    assert!(receipt.sorties > 0 && receipt.fuel_used > 0);
    let paid = aoww_core::sim::world_day::checksum(&w);
    prepare_air_flights_day(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), paid);
}
#[test]
fn mega_non_cv_fighters_enter_actual_naval_cycle_and_return_before_relaunch() {
    let (mut w, wing, _, ship) = fixture();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[port as usize] = 1;
    st.sea_zone_air_zone = vec![0];
    let d = Arc::make_mut(&mut st.defines);
    d.naval_carrier_activate_hours = 0;
    d.carrier_sortie_efficiency = 1.0;
    d.air_accident_chance_base = 0.0;
    let enemy = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_carrier".into(),
            variant: None,
            name: "Opposing deck".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[1] += 1;
    for (owner, id) in [(0, ship), (1, enemy)] {
        let port = w.naval.runtime.ship(ShipId(id)).unwrap().home_port.unwrap();
        let fleet_id = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[id]).unwrap();
        let fleet = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet_id).unwrap();
        fleet.mission = NavalMission::Patrol;
        fleet.target_zone = Some(0);
        fleet.mission_efficiency = 100;
    }
    w.wars.declare(0, 1);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    w.day = 1;
    aoww_core::testkit::deck::settle(&mut w, wing);
    w.air.wings.iter_mut().find(|a| a.id == wing).unwrap().mission = AirMission::AirSuperiority;
    aoww_core::testkit::deck::cycle(&mut w, ship, enemy, 0, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ship).unwrap().last_cycle_hour, Some(24));
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_some());
    let fuel = w.pools.fuel.clone();
    aoww_core::testkit::deck::cycle(&mut w, ship, enemy, 0, false);
    assert_eq!(w.pools.fuel, fuel);
    tick_carrier_recoveries(&mut w, 27);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_none());
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), Some(ship));
}
