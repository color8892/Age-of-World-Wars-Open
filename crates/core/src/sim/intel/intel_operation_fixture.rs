//! Shared synthetic physical fixture, compiled by core test-support for App tests.
use super::{
    Agency, AirMission, AirWingType, Arc, BTreeMap, NONE, NavalMission, Operative, WarMode, WeatherCondition, World, air_operations,
};
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::CountryId;
use crate::sim::air_hour_runtime::air_combat_interval;
use crate::sim::air_navy::new_wing;
use crate::sim::aircraft_designs::aircraft_coverage_fraction;
use crate::sim::naval_navigation::naval_order_zone;
use crate::sim::port_strike::ships_at_sea_in;
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::scenarios::air_search_hour;
use crate::testkit::scenarios::tick_naval_search;
fn navy() -> (World, u32, usize) {
    navy_countries(&["GER", "POL"])
}
fn navy_countries(tags: &[&str]) -> (World, u32, usize) {
    let data = crate::testkit::grid_data(12, 6, tags, 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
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
    assert!(crate::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    let state = crate::sim::world_map_state::state_of_province(&w, port).unwrap();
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

fn physical_air_ship_world(mission: AirMission, factor: f32) -> (World, u32, u64, u64, usize, u16) {
    let (mut w, port, state) = navy();
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(1_000_000);
    let target = ship(&mut w, 0, port, 100.0);
    w.wars.declare(0, 1);
    let (province, zone) = if mission == AirMission::NavalStrike {
        let hull = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("hull").unwrap();
        hull.stats.insert("surface_visibility".into(), 25.0);
        hull.stats.insert("surface_detection".into(), 100.0);
        let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[target]).unwrap();
        let sea = (0..w.st.num_sea_zones as u16).find(|&z| w.st.prov_sea_zone.contains(&z)).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
        f.mission = NavalMission::Patrol;
        f.target_zone = Some(sea);
        let enemy_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
        Arc::make_mut(&mut w.st).naval_bases[enemy_port as usize] = 1;
        let observer = ship(&mut w, 1, enemy_port, 100.0);
        let observing = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(1), enemy_port, &[observer]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == observing).unwrap();
        f.mission = NavalMission::Patrol;
        f.target_zone = Some(sea);
        crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(&mut w, 0);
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
            crate::sim::world_map_state::state_holder(&w, s) == 1 && air_operations::reaches(&w.st, AirWingType::CAS, s as u16, province)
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
    crate::testkit::fuel_fixture_lift_flow_cap(&mut w);
    if mission == AirMission::NavalStrike {
        tick_naval_search(&mut w, start);
    }
    air_search_hour(&mut w, start);
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == wing).unwrap().next_strike, hour);
    assert_eq!(aircraft_coverage_fraction(&w, &w.air.wings[0], province), 1.0);
    (w, wing, target, hour, province, zone)
}

pub(crate) fn intel_operation_physical_fixture() -> (World, usize, u32, u64, u16) {
    let (mut w, wing, ship, _, _, region) = physical_air_ship_world(AirMission::PortStrike, 1.0);
    w.wars.end(0, 1);
    w.session.human_country = Some(1);
    w.statecraft.world_tension.tension = 10000;
    w.politics.ideology[1] = crate::country_ai::Ideology::Fascism;
    w.statecraft.war_goals.wargoals[1].push(0);
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let operation = intel.operations.len();
    intel.operations.push(crate::intelligence::OperationDef {
        id: "operation_coordinated_strike".into(),
        operatives: 1,
        days: 1,
        covert_attacks: 12,
        ..Default::default()
    });
    w.people.agency[1] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    w.event_queue.script_military_hour = None;
    (w, operation, wing, ship, region)
}
#[cfg(feature = "test-support")]
pub(crate) fn intel_operation_naval_fixture() -> (World, u32, u64, u16) {
    let (w, wing, ship, _, _, region) = physical_air_ship_world(AirMission::NavalStrike, 1.0);
    (w, wing, ship, region)
}
