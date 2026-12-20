use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::NavalMission;
use crate::sim::{Arc, BTreeMap, CountryId, NONE, ProvKind, WarMode, World};
pub fn add_ship(w: &mut World, owner: u16, port: u32) -> (u32, u64) {
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "activity_hull".into(),
            variant: None,
            name: format!("Activity {}", w.naval.runtime.ships().count()),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[owner as usize] += 1;
    let fleet = crate::sim::naval_ships::create_named_fleet(w, CountryId(owner), port, &[ship]).unwrap();
    let runtime = w.naval.fleets[&fleet].0;
    assert_eq!(
        w.naval.navigation_runtime.fleets.iter().filter(|r| r.fleet == runtime).count(),
        1,
        "creation retains its physical dock cursor"
    );
    (fleet, ship)
}

pub fn fixture() -> (World, u32, u64, u32, u32, u16) {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.engagements.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let sea = *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, NONE);
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "activity_hull".into(),
        HullDef {
            name: "activity_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 100.0),
                ("fuel_consumption".into(), 10.0),
                ("naval_speed".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 2;
    // Remain on the first real edge, including with full fuel; no arrival rounding ambiguity.
    Arc::make_mut(&mut st.map).adj_len_m.fill(100_000);
    w.pools.fuel.fill(1000);
    w.pools.max_fuel.fill(100_000);
    w.air.fuel_carry.fill(0);
    w.supply.fill(1000);
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_ratio.fill(1000);
    let (fleet, ship) = add_ship(&mut w, 0, port);
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::StrikeForce;
    f.target_zone = Some(zone);
    (w, fleet, ship, port, sea, zone)
}

pub fn preflight(w: &mut World, hour: u64) {
    w.event_queue.script_military_hour = Some(hour);
    let reach = vec![true; w.controller.len()];
    crate::sim::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach(w, hour, &reach);
}
