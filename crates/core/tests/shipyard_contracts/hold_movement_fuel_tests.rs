//! Native Hold movement factor, using physical navigation rather than home-port intent.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::sim::CountryId;
use aoww_core::sim::Fleet;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_refit_voyages::NavalRefitVoyage;
use aoww_core::sim::unit_fuel::UnitFuelBuffer;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_refit_voyages;
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture() -> (World, u32, u64, u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.engagements.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let to = *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "hold_fuel_hull".into(),
        HullDef {
            name: "hold_fuel_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("fuel_consumption".into(), 10.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    // Candidate coast entries are not built bases in coastal_world.
    st.naval_bases[port as usize] = 1;
    Arc::make_mut(&mut st.defines).supply_routing.navy_hold_mission_movement_cost = 0.375;
    let (fleet, ship) = register_fleet(&mut w, port);
    let runtime = w.naval.fleets[&fleet];
    w.naval.navigation_runtime.fleets = vec![FleetNavigation {
        fleet: runtime.0,
        owner: 0,
        last_hour: 7,
        route: vec![port, to],
        leg: 0,
        progress_mm: 1,
        destination_zone: None,
    }];
    (w, fleet, ship, port, to)
}
fn activity(w: &World, fleet: u32) -> f64 {
    aoww_core::sim::unit_fuel::activity::fleet_fuel_activity(w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap())
}
#[test]
fn hold_movement_fuel_requires_real_movable_remaining_edge() {
    let (mut w, fleet, ship, from, to) = fixture();
    assert_eq!(activity(&w, fleet), 0.375, "same-hour newly queued partial leg is moving");
    let mut sailed = w.clone();
    let before = sailed.naval.navigation_runtime.fleets[0].clone();
    sailed.logistics.unit_fuel_buffers.push(UnitFuelBuffer {
        branch: 1,
        owner: 0,
        id: fleet,
        capacity_micro: 10_000_000,
        stored_micro: 10_000_000,
        transferred_micro: 10_000_000,
        ..Default::default()
    });
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut sailed, 8);
    advance_naval_navigation(&mut sailed, 8);
    let after = &sailed.naval.navigation_runtime.fleets[0];
    assert!(after.leg > before.leg || after.progress_mm > before.progress_mm, "same physical participants actually advance");
    let paid = sailed.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == fleet).unwrap();
    assert_eq!(paid.consumed_micro, 375_000, "Hold movement is paid after physical navigation");
    assert_eq!(paid.stored_micro, 10_000_000 - paid.consumed_micro);
    w.naval.navigation_runtime.fleets[0].progress_mm = 0;
    assert_eq!(activity(&w, fleet), 0.375, "unstarted but legal queued edge");
    let offset = w.st.map.neighbors(from as usize).iter().position(|&p| p == to).unwrap();
    let length = w.st.map.adj_len_m[w.st.map.adj_start[from as usize] as usize + offset].max(1) as u64 * 1000;
    w.naval.navigation_runtime.fleets[0].progress_mm = length;
    assert_eq!(activity(&w, fleet), 0.0, "no remaining distance on a completed edge");
    w.naval.navigation_runtime.fleets[0].progress_mm = 0;
    w.naval.navigation_runtime.fleets[0].leg = 1;
    assert_eq!(activity(&w, fleet), 0.0, "stationary Hold at sea");
    w.naval.navigation_runtime.fleets[0].leg = 0;
    w.naval.runtime.set_dockyard_unavailable(0, ShipId(ship), true).unwrap();
    assert_eq!(activity(&w, fleet), 0.0, "unavailable ship cannot move");
    w.naval.runtime.set_dockyard_unavailable(0, ShipId(ship), false).unwrap();
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.map)
        .sea_passages
        .insert((from.min(to), from.max(to)), aoww_core::sea_passage::Passage { name: "blocked".into(), rule: None });
    assert_eq!(activity(&w, fleet), 0.0, "blocked physical edge");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).sea_passages.clear();
    w.naval.runtime = ShipRuntime::default();
    assert_eq!(activity(&w, fleet), 0.0, "stale navigation without a ship is not movement");
}
#[test]
fn hold_movement_activity_is_only_a_cost_input_until_navigation_settles() {
    let (mut w, fleet, _, _, _) = fixture();
    let stored = 10_000_000;
    w.logistics.unit_fuel_buffers.push(UnitFuelBuffer {
        branch: 1,
        owner: 0,
        id: fleet,
        capacity_micro: stored,
        stored_micro: stored,
        transferred_micro: stored,
        ..Default::default()
    });
    assert_eq!(activity(&w, fleet), 0.375, "the physical Hold edge selects the movement cost");
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 8);
    let b = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == fleet).unwrap();
    assert_eq!(b.consumed_micro, 0, "preflight only reserves/refills; navigation owns consumption");
    assert_eq!(b.stored_micro, stored);
    let before = b.clone();
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 8);
    assert_eq!(w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == fleet), Some(&before));
}
#[test]
fn refit_origin_empty_fleet_keeps_its_physical_fuel_until_voyage_is_removed() {
    let (mut w, fleet, ship, port, _) = fixture();
    let origin = w.naval.fleet_registry.next_fleet_id;
    w.naval.fleet_registry.next_fleet_id += 1;
    w.naval.fleet_registry.fleets.push(Fleet { id: origin, owner: 0, base_prov: port, ..Default::default() });
    w.naval.refit_voyages.insert(ship, NavalRefitVoyage { ship, owner: 0, fleet, port, origin: Some(origin), ..Default::default() });
    w.logistics.unit_fuel_buffers.push(UnitFuelBuffer {
        branch: 1,
        owner: 0,
        id: origin,
        stored_micro: 123,
        transferred_micro: 123,
        ..Default::default()
    });
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    assert_eq!(w.logistics.unit_fuel_buffers[0].stored_micro, 123);
    assert_eq!(w.logistics.unit_fuel_buffers[0].lost_micro, 0);
    w.naval.refit_voyages.clear();
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    assert_eq!(w.logistics.unit_fuel_buffers[0].stored_micro, 0);
    assert_eq!(w.logistics.unit_fuel_buffers[0].lost_micro, 123);
}

#[test]
fn refit_first_outbound_and_return_departures_debit_before_navigation_plans_edges() {
    use aoww_core::naval_ship_catalog::ModuleDef;
    use aoww_core::naval_ship_catalog::NamedVariant;
    use aoww_core::naval_ship_catalog::SlotDef;
    use aoww_core::naval_ship_catalog::VariantCondition;
    let (mut w, origin, ship, port, _) = fixture();
    let other = *w.st.naval_base_provinces.iter().find(|&&p| p != port).unwrap();
    w.controller[other as usize] = aoww_types::CountryId(0);
    let tag = w.st.tags[0].clone();
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[port as usize] = 2;
    st.naval_bases[other as usize] = 2;
    Arc::make_mut(&mut st.map).adj_len_m.fill(1_000);
    let catalog = Arc::make_mut(&mut st.naval_catalog);
    let hull = catalog.hulls.get_mut("hold_fuel_hull").unwrap();
    hull.stats.insert("build_cost_ic".into(), 20.0);
    hull.stats.insert("naval_speed".into(), 100.0);
    hull.default_modules = BTreeMap::from([("gun".into(), "fuel_gun1".into())]);
    hull.slots = Some(BTreeMap::from([("gun".into(), SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() })]));
    for (name, cost) in [("fuel_gun1", 1.0), ("fuel_gun2", 4.0)] {
        catalog.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some("gun".into()),
                add_stats: BTreeMap::from([("build_cost_ic".into(), cost)]),
                ..Default::default()
            },
        );
    }
    catalog.variants.insert(
        (tag.clone(), "hold_fuel_hull".into(), "Fuel refit".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "hold_fuel_hull".into(),
            name: "Fuel refit".into(),
            modules: BTreeMap::from([("gun".into(), "fuel_gun2".into())]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    aoww_core::testkit::set_offsite_dockyards(&mut w, 0, 4);
    w.naval.navigation_runtime.fleets[0].route = vec![port];
    w.naval.navigation_runtime.fleets[0].progress_mm = 0;
    // A real known dock differs from the configured refit destination.
    w.naval.runtime.set_ship_port(0, ShipId(ship), Some(other)).unwrap();
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut w,
        CountryId(0),
        ship,
        "hold_fuel_hull",
        Some("Fuel refit"),
        1,
    )
    .unwrap();
    let fleet = w.naval.refit_voyages[&ship].fleet;
    assert_ne!(fleet, origin);
    assert_eq!(w.naval.refit_voyages[&ship].phase, VoyagePhase::Outbound);
    let runtime = w.naval.fleets[&fleet].0;
    let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime).unwrap();
    assert_eq!(row.route, vec![port]);
    assert_eq!(row.progress_mm, 0);
    w.logistics.unit_fuel_buffers.clear();
    w.logistics.unit_fuel_buffers.push(UnitFuelBuffer {
        branch: 1,
        owner: 0,
        id: fleet,
        stored_micro: 10_000_000,
        transferred_micro: 10_000_000,
        ..Default::default()
    });
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 8);
    advance_naval_navigation(&mut w, 8);
    advance_naval_refit_voyages(&mut w, 8);
    assert_eq!(
        w.logistics.unit_fuel_buffers.iter().find(|b| b.id == fleet).unwrap().consumed_micro,
        375_000,
        "outbound fuel settles after physical movement"
    );
    advance_naval_refit_voyages(&mut w, 8);
    assert_eq!(w.naval.refit_voyages[&ship].phase, VoyagePhase::Docked, "actual outbound navigation arrives");
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(other));
    aoww_core::sim::naval_construction::work_orders::cancel_naval_work(&mut w, CountryId(0), work).unwrap();
    assert_eq!(w.naval.refit_voyages[&ship].phase, VoyagePhase::Returning);
    let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime).unwrap();
    assert!(row.route.get(row.leg as usize + 1).is_none(), "return edge is not planned yet");
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 9);
    advance_naval_navigation(&mut w, 9);
    advance_naval_refit_voyages(&mut w, 9);
    let b = w.logistics.unit_fuel_buffers.iter().find(|b| b.id == fleet).unwrap();
    assert_eq!(b.consumed_micro, 750_000, "first return movement also settles once");
    assert_eq!(
        b.transferred_micro + b.transferred_in_micro,
        b.stored_micro + b.consumed_micro + b.transferred_out_micro + b.returned_micro + b.lost_micro
    );
    advance_naval_navigation(&mut w, 9);
    advance_naval_refit_voyages(&mut w, 9);
    assert_eq!(w.logistics.unit_fuel_buffers.iter().find(|b| b.id == fleet).unwrap().consumed_micro, 750_000);
}

#[test]
fn actual_sea_engagement_settles_combat_fuel_without_movement_charge() {
    use aoww_core::naval_ship_combat::NavalEngagement;
    use aoww_core::naval_ship_combat::ShipEngagementState;
    let (mut w, fleet, ship, port, sea) = fixture();
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, NONE);
    w.naval.navigation_runtime.fleets[0].route = vec![sea, port];
    w.naval.navigation_runtime.fleets[0].progress_mm = 1;
    w.naval.navigation_runtime.fleets[0].last_hour = 0;
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().target_zone = Some(zone);
    w.naval.engagements.insert(
        zone,
        NavalEngagement {
            zone,
            started_hour: 0,
            last_hour: Some(0),
            participants: [vec![ship], vec![]],
            ships: vec![ShipEngagementState { ship, ..Default::default() }],
            ..Default::default()
        },
    );
    assert_eq!(activity(&w, fleet), 2.0, "the actual sea zone and live fleet membership select combat cost");
    w.logistics.unit_fuel_buffers.push(UnitFuelBuffer {
        branch: 1,
        owner: 0,
        id: fleet,
        stored_micro: 10_000_000,
        transferred_micro: 10_000_000,
        ..Default::default()
    });
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    let b = w.logistics.unit_fuel_buffers.iter().find(|b| b.id == fleet).unwrap();
    assert_eq!(b.consumed_micro, 2_000_000, "combat factor replaces movement factor for the actual battle hour");
    assert_eq!(b.transferred_micro, b.stored_micro + b.consumed_micro);
}

fn register_fleet(w: &mut World, port: u32) -> (u32, u64) {
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "hold_fuel_hull".into(),
            variant: None,
            name: "Hold fuel".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(w, CountryId(0), port, &[ship]).unwrap();
    (fleet, ship)
}

#[test]
fn same_zone_replans_share_targets_only_for_the_current_hour() {
    let (mut w, _, _, port, to) = fixture();
    register_fleet(&mut w, port);
    let zone = 7;
    let st = Arc::make_mut(&mut w.st);
    st.prov_sea_zone = vec![NONE; st.map.defs.len()].into();
    st.prov_sea_zone[to as usize] = zone;
    for f in &mut w.naval.fleet_registry.fleets {
        f.mission = aoww_world::types::NavalMission::Patrol;
        f.target_zone = Some(zone);
    }
    let reset = |w: &mut World, hour| {
        for row in &mut w.naval.navigation_runtime.fleets {
            row.route = vec![port];
            row.leg = 0;
            row.progress_mm = 0;
            row.last_hour = hour;
            row.destination_zone = None;
        }
    };
    reset(&mut w, 7);
    advance_naval_navigation(&mut w, 8);
    assert_eq!(w.naval.navigation_runtime.fleets.len(), 2);
    for row in &w.naval.navigation_runtime.fleets {
        assert_eq!(row.route.last(), Some(&to));
        assert_eq!(row.destination_zone, Some(zone));
    }
    reset(&mut w, 8);
    Arc::make_mut(&mut w.st).prov_sea_zone[to as usize] = NONE;
    advance_naval_navigation(&mut w, 9);
    for row in &w.naval.navigation_runtime.fleets {
        assert_eq!(row.route, [port]);
        assert_eq!(row.destination_zone, None);
    }
}
