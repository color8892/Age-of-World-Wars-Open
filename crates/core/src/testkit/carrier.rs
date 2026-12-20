use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::air_navy::new_wing;
use crate::sim::aircraft_service::operations::change_named_aircraft_stock;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::sim::{AirWingType, CountryId, EquipmentType, World};
use crate::sim::{Arc, BTreeMap, NONE, ProvKind, WarMode, WeatherCondition};
pub fn fixture() -> (World, u32, u32, u64) {
    let air = crate::testkit::aircraft::fixture();
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.naval.runtime = ShipRuntime::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(100_000);
    w.air.experience.fill(50_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let mut planes = crate::sim::aircraft_designs::aircraft_catalog(&air).unwrap().clone();
    planes.airframes.get_mut("test_frame").unwrap().stats.insert("carrier_capable".into(), "yes".into());
    planes.airframes.get_mut("test_plane").unwrap().stats.insert("air_range".into(), "10000".into());
    let mut navy = ShipCatalog::default();
    navy.hulls.insert(
        "test_carrier".into(),
        HullDef {
            name: "test_carrier".into(),
            ship_kind: Some("carrier".into()),
            stats: BTreeMap::from([("carrier_size".into(), 2.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 30.0)]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.aircraft_catalog = Arc::new(Some(planes));
    st.tech = air.st.tech.clone();
    st.naval_catalog = Arc::new(navy);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_sea_zones = 1;
    for (p, z) in st.prov_sea_zone.iter_mut().enumerate() {
        *z = if st.map.defs[p].kind == ProvKind::Sea { 0 } else { NONE };
    }
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    let (model, _) = crate::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Deck fighter",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 10).unwrap();
    let base = (0..w.st.states.len()).find(|&s| crate::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(&mut w, CountryId(0), base as u16, AirWingType::Fighter, 10);
    wing.target_zone = Some(0);
    wing.days_in_zone = 90;
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(model), 10)]).unwrap();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    // The coastal grid lists eligible provinces without historical port levels.
    // Transfers and recoveries require a real operational carrier home port.
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
    assert!(crate::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    // A regular (level 2) crew: green carrier crews take the native -10% fighter sortie malus.
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_carrier".into(),
            variant: None,
            name: "Test carrier".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.3,
            pride: false,
        })
        .unwrap();
    w.pools.ships[0] = 1;
    (w, id, model, ship.0)
}
