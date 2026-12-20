use crate::naval_ship_runtime::ShipDraft;
use crate::naval_ship_runtime::ShipRole;
use crate::sim::naval_engagement_policy::set_fleet_aggression;
use crate::sim::naval_navigation::naval_order_zone;
use crate::sim::{Arc, WarMode};
use crate::sim::{BTreeMap, CountryId, NavalMission, WeatherCondition, World};
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::scenarios::tick_naval_search;
pub fn hourly_navy() -> World {
    use crate::naval_ship_catalog::{HullDef, ShipCatalog};
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    // The grid fixture starts anonymous patrols. A mixed zone intentionally
    // uses the aggregate adapter; this fixture supplies only actual named ships.
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "clock_hull".into(),
        HullDef {
            name: "clock_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 1_000.0),
                ("lg_attack".into(), 0.25),
                ("naval_speed".into(), 30.0),
                ("surface_visibility".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog = std::sync::Arc::new(catalog);
    for owner in 0..2 {
        let port = w.st.naval_base_provinces.iter().copied().find(|&p| w.controller[p as usize] == owner).unwrap();
        // Coastal grid provinces are candidates only; each side needs an actual naval base.
        std::sync::Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
        assert!(crate::sim::air_navy::is_port_of(&w, port as usize, CountryId(owner)));
        let ship = w
            .naval
            .runtime
            .register(ShipDraft {
                owner,
                class: "clock_screen".into(),
                role: ShipRole::Screen,
                hull: "clock_hull".into(),
                name: format!("Clock {owner}"),
                home_port: Some(port),
                hp: 1_000.0,
                hp_max: 1_000.0,
                variant: None,
                fleet: None,
                experience: 0.0,
                pride: false,
            })
            .unwrap();
        w.pools.ships[owner as usize] += 1;
        let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[ship.0]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
        f.target_zone = Some(0);
        f.mission = NavalMission::Patrol;
        // This fixture isolates weapon clocks and physical settlement from
        // intelligence-dependent engagement choices tested elsewhere.
        set_fleet_aggression(&mut w, CountryId(owner), fleet, 4).unwrap();
    }
    w.pools.fuel.fill(100_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    assert!(w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(&w, f) == Some(0)));
    w.day = 1;
    // Combat-clock tests isolate weapons from the separately tested
    // multi-hour search curve, but still obtain contact through its producer.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
    w.wars.declare(0, 1);
    tick_naval_search(&mut w, 24);
    w
}
