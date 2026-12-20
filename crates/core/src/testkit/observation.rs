use crate::sim::{
    AirMission, AirWingType, Arc, BTreeMap, Command, CountryId, EquipmentType, NONE, NavalMission, ProvKind, WarMode, WeatherCondition,
    World, equipment_designs,
};

use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::air_navy::new_wing;
use crate::sim::aircraft_service::operations::change_named_aircraft_stock;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::sim::equipment_designs::equipment_designs_valid;
use crate::sim::equipment_designs::grant_equipment_design;
use crate::sim::naval_navigation::naval_effective_ship_speed;
use crate::sim::naval_navigation::naval_order_zone;
use crate::sim::naval_spotting::reconcile_naval_search;
use crate::sim::sea_access::sea_edge_allowed;
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::scenarios::advance_naval_transfer_voyages;
/// Select a legal short native route for two actual capital task forces.
pub fn depart_real_naval_pair(w: &mut World, own: u16, enemy: u16) -> u32 {
    depart_real_naval_pair_by(w, own, enemy, |capitals, _, _| capitals > 0, |capitals, _, _| capitals > 0)
}

/// As [`depart_real_naval_pair`], choosing each side's fleet by its (capitals, screens, submarines).
pub fn depart_real_naval_pair_by(
    w: &mut World,
    own: u16,
    enemy: u16,
    own_fleet: impl Fn(u32, u32, u32) -> bool,
    enemy_fleet: impl Fn(u32, u32, u32) -> bool,
) -> u32 {
    w.pools.fuel[own as usize] = 1_000_000;
    w.pools.fuel[enemy as usize] = 1_000_000;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let departure = w.day as u64 * 24;
    // Establish initial OOB Hold cursors before selecting or funding a
    // departure. The first Patrol tick itself is a paid mission hour, so a
    // pre-payment speed estimate is not an arrival deadline.
    advance_naval_navigation(w, departure);
    crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(w, departure);
    let mut choices = Vec::new();
    for a in w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == own && own_fleet(f.capitals, f.screens, f.submarines) && w.naval.fleets.contains_key(&f.id))
    {
        for &sea in w.st.map.neighbors(a.base_prov as usize) {
            let zone = w.st.prov_sea_zone[sea as usize];
            if w.st.map.defs[sea as usize].kind != ProvKind::Sea || zone == NONE {
                continue;
            }
            let targets =
                w.st.prov_sea_zone
                    .iter()
                    .enumerate()
                    .filter_map(|(p, &z)| (z == zone && w.st.map.defs[p].kind == ProvKind::Sea).then_some(p as u32))
                    .collect::<Vec<_>>();
            for b in w
                .naval
                .fleet_registry
                .fleets
                .iter()
                .filter(|f| f.owner == enemy && enemy_fleet(f.capitals, f.screens, f.submarines) && w.naval.fleets.contains_key(&f.id))
            {
                let travel = [a, b]
                    .into_iter()
                    .map(|f| {
                        let route = crate::sea_route::find_navigation(&w.st.map, f.base_prov, &targets, |p, q| {
                            sea_edge_allowed(w, CountryId(f.owner), p, q, true)
                        })?;
                        let runtime = w.naval.fleets[&f.id];
                        let speed = w
                            .naval
                            .runtime
                            .active_ships()
                            .filter(|s| s.fleet == Some(runtime))
                            .map(|s| naval_effective_ship_speed(w, s.id.0, f.base_prov))
                            .fold(f64::INFINITY, f64::min);
                        (speed > 0.0 && speed.is_finite()).then_some(route.distance_m as f64 / (speed * 1852.0))
                    })
                    .collect::<Option<Vec<_>>>();
                if let Some(travel) = travel {
                    let hours = travel.into_iter().fold(0.0, f64::max);
                    choices.push((hours, a.id, b.id, zone));
                }
            }
        }
    }
    choices.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2, a.3).cmp(&(b.1, b.2, b.3))));
    let (hours, a, b, zone) = choices.into_iter().next().expect("native fleets have a legal shared sea route");
    for f in &mut w.naval.fleet_registry.fleets {
        if f.id != a && f.id != b {
            f.mission = NavalMission::Hold;
            f.target_zone = None;
        }
    }
    for (owner, fleet_id) in [(own, a), (enemy, b)] {
        crate::sim::world_commands::apply(
            w,
            &Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
                owner: CountryId(owner),
                fleet_id,
                mission: NavalMission::Patrol,
                target_zone: Some(zone),
            }),
        );
        let fleet = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet_id).unwrap();
        assert_eq!((fleet.mission, fleet.target_zone), (NavalMission::Patrol, Some(zone)));
        fleet.mission_efficiency = 100;
    }
    w.pools.fuel[own as usize] = 1_000_000;
    w.pools.fuel[enemy as usize] = 1_000_000;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    // Bound travel with the actual native dry-tank speed floor, rather than
    // assuming the initially funded speed persists after hourly consumption.
    let floor = (1.0 + w.st.defines.supply_routing.navy_out_of_fuel_speed_factor as f64).min(1.0);
    assert!(floor > 0.0, "fixture requires a positive native dry-tank movement floor");
    let deadline = departure + (hours / floor).ceil() as u64 + 2;
    let arrived = |w: &World| {
        [a, b].into_iter().all(|engine| {
            let runtime = w.naval.fleets[&engine];
            let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.id == engine).unwrap();
            naval_order_zone(w, fleet) == Some(zone)
                && w.naval
                    .navigation_runtime
                    .fleets
                    .iter()
                    .any(|r| r.fleet == runtime.0 && r.progress_mm == 0 && r.leg as usize + 1 == r.route.len())
        })
    };
    let mut arrival = departure;
    while !arrived(w) && arrival < deadline {
        arrival += 1;
        w.day = (arrival / 24) as u32;
        w.event_queue.script_military_hour = Some(arrival);
        crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(w, arrival);
        advance_naval_navigation(w, arrival);
    }
    assert!(
        arrived(w),
        "native pair did not physically reach zone {zone} by {deadline}: {:?}",
        w.naval.navigation_runtime.fleets.iter().filter(|r| [a, b].iter().any(|id| w.naval.fleets[id].0 == r.fleet)).collect::<Vec<_>>()
    );
    w.day = arrival.div_ceil(24) as u32;
    w.event_queue.script_military_hour = None;
    w.day * 24
}

pub fn observation_hour(w: &mut World, hour: u64) {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
}

pub fn depart_observation_fleets(w: &mut World) {
    observation_hour(w, 0);
    crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(w, 0);
    advance_naval_navigation(w, 0);
    observation_hour(w, 24);
    advance_naval_navigation(w, 24);
    assert!(w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(w, f) == Some(0)));
    w.event_queue.script_military_hour = None;
}

pub fn navy() -> (World, u64, u64) {
    navy_with_departure(true)
}

pub fn navy_with_departure(depart: bool) -> (World, u64, u64) {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.transports.fill(0);
    w.pools.scouts.fill(0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.naval.runtime = ShipRuntime::default();
    w.pools.fuel.fill(100_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let mut catalog = ShipCatalog::default();
    for (name, kind) in [("search_screen", "screen_ship"), ("search_sub", "submarine")] {
        catalog.hulls.insert(
            name.into(),
            HullDef {
                name: name.into(),
                ship_kind: Some(kind.into()),
                stats: BTreeMap::from([
                    ("max_strength".into(), 1000.0),
                    ("sub_attack".into(), 1.0),
                    ("naval_speed".into(), 30.0),
                    ("surface_visibility".into(), 10.0),
                    ("sub_visibility".into(), 5.0),
                ]),
                ..Default::default()
            },
        );
    }
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_sea_zones = 1;
    for (p, z) in st.prov_sea_zone.iter_mut().enumerate() {
        *z = if st.map.defs[p].kind == ProvKind::Sea { 0 } else { NONE };
    }
    let mut ids = Vec::new();
    for (owner, role, hull) in [(0, ShipRole::Screen, "search_screen"), (1, ShipRole::Submarine, "search_sub")] {
        let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == owner).unwrap();
        // Coastal grid provinces are candidates only; each side needs an actual naval base.
        Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
        assert!(crate::sim::air_navy::is_port_of(&w, port as usize, CountryId(owner)));
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner,
                class: hull.into(),
                role,
                hull: hull.into(),
                variant: None,
                name: hull.into(),
                fleet: None,
                home_port: Some(port),
                hp: 1000.0,
                hp_max: 1000.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap();
        if role == ShipRole::Submarine {
            w.pools.submarines[owner as usize] += 1;
        } else {
            w.pools.ships[owner as usize] += 1;
        }
        let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[id.0]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
        f.target_zone = Some(0);
        f.mission = NavalMission::Patrol;
        f.mission_efficiency = 100;
        ids.push(id.0);
    }
    // Target orders alone are not a physical sea position. Run the actual
    // coastal departure before exercising the independent contact clocks.
    if depart {
        depart_observation_fleets(&mut w);
    }
    w.wars.declare(0, 1);
    (w, ids[0], ids[1])
}

/// Finish a real detached return. The deadline comes from this fixture's
/// actual route lengths and slowest effective speed, not an arbitrary sleep.
pub fn return_observation_ship_to_port(w: &mut World, ship: u64) -> u64 {
    let voyage = w.naval.transfer_voyages[&ship].clone();
    assert_eq!(voyage.target, None);
    assert!(voyage.destination.is_some());
    let mut distance = 0u64;
    for edge in voyage.route[voyage.leg as usize..].windows(2) {
        let offset = w.st.map.neighbors(edge[0] as usize).iter().position(|&p| p == edge[1]).unwrap();
        distance += w.st.map.adj_len_m[w.st.map.adj_start[edge[0] as usize] as usize + offset].max(1) as u64 * 1000;
    }
    let remaining = distance.saturating_sub(voyage.progress_mm);
    let speed = voyage.route.iter().map(|&p| naval_effective_ship_speed(w, ship, p)).fold(f64::INFINITY, f64::min);
    assert!(speed.is_finite() && speed > 0.0);
    let hours = (remaining as f64 / (speed * 1_852_000.0)).ceil() as u64 + 2;
    assert!(hours <= 1000, "synthetic return route must have a bounded deadline");
    let mut hour = voyage.last_hour;
    while w.naval.transfer_voyages.contains_key(&ship) && hour < voyage.last_hour + hours {
        hour += 1;
        observation_hour(w, hour);
        crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(w, hour);
        advance_naval_navigation(w, hour);
        advance_naval_transfer_voyages(w, hour);
        reconcile_naval_search(w);
    }
    assert!(!w.naval.transfer_voyages.contains_key(&ship), "physical return did not finish by its route deadline");
    assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(w, ship), voyage.destination);
    hour
}

// Invocation-local P3 memo: the disabled facade uses the same pure helpers and
// live original batch reducer. Existing regression/checkpoint witnesses remain
// necessary to prove the extraction's arithmetic independently of this oracle.
// Only the three new memo witnesses use this catalog-backed aircraft fixture.
// The older scout helper intentionally remains unchanged for its existing tests.
pub fn memo_scout(w: &mut World) -> (u32, u32) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("aoww-maritime-memo-model-{}-{serial}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("equipment.txt");
    std::fs::write(
        &path,
        r#"equipments={
        scout_plane_equipment={is_archetype=yes type=scout_plane build_cost_ic=20
            air_range=10000 fuel_consumption=0.26 surface_detection=1000000 sub_detection=1000000
            air_attack=0 air_defence=13 air_agility=25 maximum_speed=500 reliability=0.8
            allow_mission_type={recon naval_patrol}}
        scout_plane_equipment_1={archetype=scout_plane_equipment}
        scout_plane_equipment_2={archetype=scout_plane_equipment sub_detection=-0.0}
        scout_plane_equipment_3={archetype=scout_plane_equipment air_range=0}
    }"#,
    )
    .unwrap();
    let equipment = crate::equipment::load(&dir).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert!(w.equipment.equipment_designs.iter().all(Vec::is_empty));
    Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
    let model = memo_grant_model(w, "scout_plane_equipment_1");
    // Intake first, then assign the real batch through the regular ledger API.
    change_named_aircraft_stock(w, CountryId(0), model, EquipmentType::Scout, 100).unwrap();
    let base = (0..w.st.states.len()).find(|&s| crate::sim::world_map_state::state_holder(w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(w, CountryId(0), base as u16, AirWingType::Scout, 100);
    wing.mission = AirMission::NavalPatrol;
    wing.target_zone = Some(0);
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(w, CountryId(0), id, &[(Some(model), 100)]).unwrap();
    assert!(equipment_designs_valid(w));
    (id, model)
}

pub fn memo_grant_model(w: &mut World, equipment: &str) -> u32 {
    let mut design =
        equipment_designs::EquipmentDesign { name: format!("Memo {equipment}"), allow_without_tech: true, ..Default::default() };
    design.plan.equipment = equipment.into();
    let id = grant_equipment_design(w, CountryId(0), design, &Default::default(), &Default::default(), 0).unwrap();
    assert!(equipment_designs_valid(w));
    id
}
