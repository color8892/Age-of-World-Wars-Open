//! Physical reserve transfers retain the actual ship cursor and fuel.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_transfer_voyages::naval_transfer_positions_equal;
use aoww_core::sim::naval_transfer_voyages::prune_naval_transfer_voyages;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_repair_returns;
use aoww_core::testkit::scenarios::advance_naval_transfer_voyages;
use aoww_core::testkit::scenarios::begin_combat_repair_return;
use aoww_core::testkit::scenarios::begin_naval_refit_voyage;
use aoww_core::testkit::scenarios::fleet_transfer_position;
use aoww_core::testkit::scenarios::move_named_fleet_to;
use aoww_core::testkit::scenarios::state_naval_transfer_voyages;
use std::collections::BTreeMap;

fn fixture() -> (World, u32, Vec<u64>, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.transfer_voyages.clear();
    w.naval.repair_returns.clear();
    w.naval.fleet_repair_policies.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.naval.fuel_activity.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).expect("country has an actual coastal port");

    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "transfer_voyage_hull".into(),
        HullDef {
            name: "transfer_voyage_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("fuel_consumption".into(), 10.0),
                ("lg_attack".into(), 1.0),
                ("surface_visibility".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    let st = std::sync::Arc::make_mut(&mut w.st);
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[port as usize] = 2;
    std::sync::Arc::make_mut(&mut st.map).adj_len_m.fill(250_000);
    w.capital[0] = aoww_types::ProvinceId(port);
    w.pools.fuel[0] = 10_000;
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), port) > 0);
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(&w)[port as usize]);
    assert!(w.supply[port as usize] > 0);

    let mut ships = Vec::new();
    for index in 0..2 {
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "transfer_voyage_hull".into(),
                variant: None,
                name: format!("Transfer witness {index}"),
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
        ships.push(id);
    }
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &ships).unwrap();
    let zone =
        w.st.map
            .neighbors(port as usize)
            .iter()
            .filter(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea)
            .map(|&p| w.st.prov_sea_zone[p as usize])
            .find(|&z| z != NONE)
            .expect("port has adjacent sea zone");
    let row = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    row.mission = NavalMission::Patrol;
    row.target_zone = Some(zone);

    // Real initial hold-to-patrol navigation and fuel payment establish a
    // known, mid-edge ship cursor before any command mutates membership.
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 6);
    advance_naval_navigation(&mut w, 6);
    w.event_queue.script_military_hour = Some(6);
    let nav = fleet_transfer_position(&w, fleet).expect("the fleet has a real navigation row");
    assert!(nav.leg > 0 || nav.progress_mm > 0, "fixture has entered a sea route");
    let origin_fuel = w
        .logistics
        .unit_fuel_buffers
        .iter()
        .find(|b| b.branch == 1 && b.owner == 0 && b.id == fleet)
        .expect("navigation established a real fleet fuel account");
    assert!(origin_fuel.stored_micro > 0);
    assert!(origin_fuel.last_refill_hour.is_some());
    (w, fleet, ships, port)
}

fn nav_for(w: &World, fleet: u32) -> aoww_core::sim::naval_transfer_voyages::NavalTransferPosition {
    fleet_transfer_position(w, fleet).expect("physical fleet navigation row")
}

fn physical_ship_cursor(w: &World, ship: u64) -> Option<aoww_core::sim::naval_transfer_voyages::NavalTransferPosition> {
    aoww_core::sim::naval_transfer_voyages::naval_transfer_position(w, ship)
}

fn advance_hour(w: &mut World, hour: u64) {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, hour);
    advance_naval_navigation(w, hour);
    advance_naval_repair_returns(w, hour as u32);
    advance_naval_transfer_voyages(w, hour);
    w.event_queue.script_military_hour = None;
}

fn stored_total(w: &World) -> u128 {
    w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).map(|b| b.stored_micro as u128).sum::<u128>()
        + w.logistics.repair_ship_fuel.iter().map(|b| b.stored_micro as u128).sum::<u128>()
}

fn conserved(w: &World) {
    for b in w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1) {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
                + b.lost_micro as u128,
            "fleet fuel row {} conserves oil",
            b.id
        );
    }
    for b in &w.logistics.repair_ship_fuel {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
                + b.lost_micro as u128,
            "reserve fuel row {} conserves oil",
            b.ship
        );
    }
}

fn fresh_save(w: &mut World) -> World {
    let path = aoww_core::testkit::TempSave::new("transfer-voyage");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let (mut restored, _, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    restored
}

fn fresh_save_into(w: &mut World, mut restored: World) -> World {
    let path = aoww_core::testkit::TempSave::new("transfer-voyage");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    restored
}

fn rendezvous_fixture() -> (World, u32, u32, u64, u64) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.transfer_voyages.clear();
    w.naval.repair_returns.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.naval.fuel_activity.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    for (hull, speed) in [("transfer_fast_hull", 20.0), ("transfer_slow_hull", 5.0)] {
        catalog.hulls.insert(
            hull.into(),
            HullDef {
                name: hull.into(),
                ship_kind: Some("screen_ship".into()),
                stats: BTreeMap::from([
                    ("max_strength".into(), 100.0),
                    ("naval_speed".into(), speed),
                    ("fuel_consumption".into(), 10.0),
                    ("lg_attack".into(), 1.0),
                    ("surface_visibility".into(), 10.0),
                ]),
                ..Default::default()
            },
        );
    }
    let st = std::sync::Arc::make_mut(&mut w.st);
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[port as usize] = 2;
    std::sync::Arc::make_mut(&mut st.map).adj_len_m.fill(250_000);
    w.capital[0] = aoww_types::ProvinceId(port);
    w.pools.fuel[0] = 100_000;
    aoww_core::testkit::scenarios::supply(&mut w);
    let zone =
        w.st.map
            .neighbors(port as usize)
            .iter()
            .filter(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea)
            .map(|&p| w.st.prov_sea_zone[p as usize])
            .find(|&z| z != NONE)
            .expect("adjacent sea zone");
    let mut make_ship = |hull: &str, name: &str| {
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: hull.into(),
                variant: None,
                name: name.into(),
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
        id
    };
    let fast = make_ship("transfer_fast_hull", "Fast transfer witness");
    let slow = make_ship("transfer_slow_hull", "Slow target witness");
    let source = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[fast]).unwrap();
    let target = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[slow]).unwrap();
    for id in [source, target] {
        let order = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap();
        order.mission = NavalMission::Patrol;
        order.target_zone = Some(zone);
    }
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 6);
    advance_naval_navigation(&mut w, 6);
    w.event_queue.script_military_hour = Some(6);
    let a = fleet_transfer_position(&w, source).unwrap();
    let b = fleet_transfer_position(&w, target).unwrap();
    assert_eq!(a.province(), b.province());
    assert!(a.progress_mm > b.progress_mm, "fast source is ahead on a real edge");
    (w, source, target, fast, slow)
}

#[test]
fn reserve_transfer_fixture_starts_with_real_cursor_source_fuel_and_no_teleport() {
    let (w, fleet, ships, _port) = fixture();
    let nav = nav_for(&w, fleet);
    assert!(nav.progress_mm > 0, "real position is partway through the port-to-sea edge");
    assert_eq!(w.st.map.defs[nav.route[nav.leg as usize + 1] as usize].kind, ProvKind::Sea);
    assert!(ships.iter().all(|&id| physical_ship_cursor(&w, id).is_some()));
    assert!(stored_total(&w) > 0);
    conserved(&w);
}

fn set_hour(w: &mut World, hour: u64) {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
}

#[test]
fn partial_edge_detach_keeps_cursor_sibling_and_fuel_through_fresh_header_load() {
    let (mut w, _fleet, ships, _port) = fixture();
    let selected = ships[0];
    let sibling = ships[1];
    let before = physical_ship_cursor(&w, selected).unwrap();
    let sibling_before = physical_ship_cursor(&w, sibling).unwrap();
    assert!(before.progress_mm > 0);
    assert_eq!(before, sibling_before);
    let oil_before = stored_total(&w);
    let national_before = w.pools.fuel[0];

    set_hour(&mut w, 6);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[selected], None).unwrap();
    let after = physical_ship_cursor(&w, selected).expect("detached hull keeps a voyage cursor");
    assert!(naval_transfer_positions_equal(&w, &before, &after));
    assert_eq!(after.progress_mm, before.progress_mm);
    assert_eq!(physical_ship_cursor(&w, sibling), Some(sibling_before.clone()));
    assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(selected)).unwrap().fleet, None);
    assert_eq!(stored_total(&w), oil_before);
    assert_eq!(w.pools.fuel[0], national_before);
    assert!(w.naval.transfer_voyages.contains_key(&selected));
    conserved(&w);

    let snapshot = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[selected], None).is_err());
    assert!(aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), _port, &[selected]).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), snapshot, "same-hour duplicate is atomic");

    let mut restored = fresh_save(&mut w);
    assert!(naval_transfer_positions_equal(
        &w,
        &physical_ship_cursor(&w, selected).unwrap(),
        &physical_ship_cursor(&restored, selected).unwrap()
    ));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
    w.event_queue.script_military_hour = None;
    restored.event_queue.script_military_hour = None;
    for hour in 7..=120 {
        advance_hour(&mut w, hour);
        advance_hour(&mut restored, hour);
        assert_eq!(
            aoww_core::testkit::world_bytes(&w),
            aoww_core::testkit::world_bytes(&restored),
            "fresh loaded voyage continues identically at hour {hour}"
        );
        if !w.naval.transfer_voyages.contains_key(&selected) {
            break;
        }
    }
    assert!(!w.naval.transfer_voyages.contains_key(&selected));
    let landed = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(selected)).unwrap();
    assert!(landed.fleet.is_none());
    assert!(landed.home_port.is_some(), "reserve only becomes physically docked after arrival");
    let sibling_final = physical_ship_cursor(&w, sibling).expect("the unselected sibling stays in the ordinary fleet");
    assert!(
        sibling_final.last_hour > sibling_before.last_hour,
        "the unselected sibling continues ordinary navigation while the reserve arrives"
    );
    assert!(sibling_final.route.len() >= 2);
    conserved(&w);
}

#[test]
fn disbanded_source_fleet_does_not_own_or_erase_reserve_voyages() {
    let (mut w, fleet, ships, _port) = fixture();
    let cursors: Vec<_> = ships.iter().map(|&ship| physical_ship_cursor(&w, ship).unwrap()).collect();
    let oil_before = stored_total(&w);
    let national_before = w.pools.fuel[0];
    set_hour(&mut w, 6);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: fleet }),
    );
    assert!(!w.naval.fleets.contains_key(&fleet));
    assert!(!w.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet));
    assert!(ships.iter().all(|id| w.naval.transfer_voyages.contains_key(id)));
    for (index, &ship) in ships.iter().enumerate() {
        let now = physical_ship_cursor(&w, ship).unwrap();
        assert!(naval_transfer_positions_equal(&w, &cursors[index], &now));
        assert_eq!(now.progress_mm, cursors[index].progress_mm);
    }
    assert_eq!(stored_total(&w), oil_before);
    assert_eq!(w.pools.fuel[0], national_before);
    conserved(&w);

    let mut resumed = fresh_save(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
    w.event_queue.script_military_hour = None;
    resumed.event_queue.script_military_hour = None;
    for hour in 7..=120 {
        advance_hour(&mut w, hour);
        advance_hour(&mut resumed, hour);
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
        if ships.iter().all(|id| !w.naval.transfer_voyages.contains_key(id)) {
            break;
        }
    }
    assert!(ships.iter().all(|id| !w.naval.transfer_voyages.contains_key(id)));
    assert!(ships.iter().all(|id| {
        let s = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(*id)).unwrap();
        s.fleet.is_none() && s.home_port.is_some()
    }));
    conserved(&w);
}

#[test]
fn missing_sea_cursor_rejects_transfer_atomically() {
    let (mut w, fleet, ships, _) = fixture();
    let runtime = w.naval.fleets[&fleet];
    w.naval.navigation_runtime.fleets.retain(|row| row.fleet != runtime.0);
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ships[0]], None).is_err())
    );
    assert!(!w.naval.transfer_voyages.contains_key(&ships[0]));
}

#[test]
fn foreign_duplicate_and_busy_voyage_commands_reject_without_partial_mutation() {
    let (mut w, _fleet, ships, port) = fixture();
    let selected = ships[0];
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(1), &[selected], None).is_err())
    );

    set_hour(&mut w, 6);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[selected], None).unwrap();
    let before_duplicate = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[selected, selected], None).is_err());
    assert!(aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[selected]).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before_duplicate);
}

#[test]
fn active_repair_and_refit_physical_orders_block_manual_transfer_atomically() {
    let (mut repair, _fleet, ships, _port) = fixture();
    set_hour(&mut repair, 6);
    assert!(begin_combat_repair_return(&mut repair, ships[0], 6));
    assert!(repair.naval.repair_returns.contains_key(&ships[0]));
    aoww_core::testkit::assert_world_unchanged!(
        repair,
        assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut repair, CountryId(0), &[ships[0]], None).is_err())
    );

    let (mut refit, _fleet, ships, port) = fixture();
    set_hour(&mut refit, 6);
    let work = refit.naval.fleet_registry.next_naval_work_id;
    begin_naval_refit_voyage(&mut refit, CountryId(0), ships[0], work, port).unwrap();
    refit.naval.work.push(aoww_core::sim::naval_construction::NavalWorkOrder {
        id: work,
        owner: 0,
        ship: Some(ships[0]),
        hull: "transfer_voyage_hull".into(),
        name: "Atomic refit witness".into(),
        port,
        dockyards: 1,
        cost: 1.0,
        status: "queued".into(),
        ..Default::default()
    });
    refit.naval.fleet_registry.next_naval_work_id = work + 1;
    assert!(refit.naval.refit_voyages.contains_key(&ships[0]));
    aoww_core::testkit::assert_world_unchanged!(
        refit,
        assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut refit, CountryId(0), &[ships[0]], None).is_err())
    );
}

#[test]
fn colocated_known_port_hull_can_split_and_rejoin_without_creating_a_voyage() {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.transfer_voyages.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "transfer_voyage_hull".into(),
        HullDef {
            name: "transfer_voyage_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 10.0), ("fuel_consumption".into(), 10.0)]),
            ..Default::default()
        },
    );
    let st = std::sync::Arc::make_mut(&mut w.st);
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[port as usize] = 1;
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "transfer_voyage_hull".into(),
            variant: None,
            name: "Colocated split witness".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] = 1;
    let first = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let pos = fleet_transfer_position(&w, first).expect("initial Hold has real base proof");
    assert_eq!(pos.province(), Some(port));
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ship], None).unwrap();
    assert!(!w.naval.transfer_voyages.contains_key(&ship));
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(port));
    let second = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    assert_ne!(first, second);
    assert_eq!(aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ship).unwrap().province(), Some(port));
}

#[test]
fn at_sea_fleet_split_preserves_real_edge_fraction_and_same_cursor_merge_is_direct() {
    let (mut w, source, ships, port) = fixture();
    let before = physical_ship_cursor(&w, ships[0]).unwrap();
    let sibling_before = physical_ship_cursor(&w, ships[1]).unwrap();
    assert_eq!(before, sibling_before);
    set_hour(&mut w, 6);
    let split = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ships[0]]).unwrap();
    assert_ne!(split, source);
    assert!(naval_transfer_positions_equal(&w, &before, &fleet_transfer_position(&w, split).unwrap()));
    assert_eq!(
        fleet_transfer_position(&w, split).unwrap().progress_mm,
        before.progress_mm,
        "new fleet inherits the exact physical partial edge"
    );
    assert_eq!(physical_ship_cursor(&w, ships[1]), Some(sibling_before));
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ships[1]], Some(split)).unwrap();
    assert!(!w.naval.transfer_voyages.contains_key(&ships[1]));
    assert_eq!(
        w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(ships[1])).unwrap().fleet,
        w.naval.fleets.get(&split).copied(),
        "co-located join is immediate at the proven cursor"
    );
    assert_eq!(
        aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ships[0]),
        aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ships[1])
    );
    conserved(&w);
}

#[test]
fn create_fleet_uses_minimum_ship_cursor_and_waits_for_remote_rendezvous_after_save() {
    let (mut reversed, _source_a, _source_b, fast, slow) = rendezvous_fixture();
    let (mut ordered, _source_c, _source_d, fast2, slow2) = rendezvous_fixture();
    assert_eq!((fast, slow), (fast2, slow2));
    let port = *aoww_core::sim::logistics_runtime::naval_base_provinces(&reversed)
        .iter()
        .find(|&&p| reversed.controller[p as usize] == 0)
        .expect("owner has a real built port");
    let anchor_before = physical_ship_cursor(&reversed, fast).unwrap();
    let remote_before = physical_ship_cursor(&reversed, slow).unwrap();
    assert_ne!(anchor_before.progress_mm, remote_before.progress_mm);
    let fuel_before = stored_total(&reversed);

    set_hour(&mut reversed, 6);
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut reversed, CountryId(0), port, &[slow, fast]).unwrap();
    set_hour(&mut ordered, 6);
    let ordered_fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut ordered, CountryId(0), port, &[fast2, slow2]).unwrap();
    assert_eq!(fleet, ordered_fleet);
    let target_runtime = reversed.naval.fleets[&fleet];
    assert!(reversed.naval.runtime.fleet(target_runtime).unwrap().members.contains(&fast));
    assert_eq!(
        reversed.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(fast)).unwrap().fleet,
        Some(target_runtime),
        "the minimum ShipId anchors the new task force regardless of picker order"
    );
    assert_eq!(
        ordered.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(fast2)).unwrap().fleet,
        ordered.naval.fleets.get(&ordered_fleet).copied()
    );
    assert!(naval_transfer_positions_equal(&reversed, &anchor_before, &fleet_transfer_position(&reversed, fleet).unwrap()));
    assert!(naval_transfer_positions_equal(
        &reversed,
        &fleet_transfer_position(&ordered, ordered_fleet).unwrap(),
        &fleet_transfer_position(&reversed, fleet).unwrap()
    ));
    let voyage = reversed.naval.transfer_voyages.get(&slow).expect("the remote ship remains a physical transfer voyage");
    assert_eq!(voyage.target, Some(fleet));
    assert!(naval_transfer_positions_equal(&reversed, &remote_before, &physical_ship_cursor(&reversed, slow).unwrap()));
    assert!(reversed.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(slow)).unwrap().fleet.is_none());
    assert_eq!(stored_total(&reversed), fuel_before, "creating the remote orders only reallocates existing fuel");
    conserved(&reversed);

    let mut resumed = fresh_save_into(&mut reversed, rendezvous_fixture().0);
    assert_eq!(aoww_core::testkit::world_bytes(&reversed), aoww_core::testkit::world_bytes(&resumed));
    reversed.event_queue.script_military_hour = None;
    resumed.event_queue.script_military_hour = None;
    for hour in 7..=240 {
        advance_hour(&mut reversed, hour);
        advance_hour(&mut resumed, hour);
        assert_eq!(
            aoww_core::testkit::world_bytes(&reversed),
            aoww_core::testkit::world_bytes(&resumed),
            "remote-created fleet voyage resumes identically at hour {hour}"
        );
        conserved(&reversed);
        if !reversed.naval.transfer_voyages.contains_key(&slow) {
            break;
        }
    }
    assert!(!reversed.naval.transfer_voyages.contains_key(&slow));
    assert_eq!(
        reversed.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(slow)).unwrap().fleet,
        Some(target_runtime),
        "remote hull joins only after reaching the task force's actual cursor"
    );
    let anchor_after = physical_ship_cursor(&reversed, fast).unwrap();
    let joined_after = physical_ship_cursor(&reversed, slow).unwrap();
    assert!(naval_transfer_positions_equal(&reversed, &anchor_after, &joined_after));
    let consumed = reversed.logistics.unit_fuel_buffers.iter().map(|b| b.consumed_micro as u128).sum::<u128>()
        + reversed.logistics.repair_ship_fuel.iter().map(|b| b.consumed_micro as u128).sum::<u128>();
    assert!(consumed > 0, "the remote voyage pays from existing carried fuel");
    conserved(&reversed);
}

#[test]
fn remote_merge_follows_actual_cursor_and_joins_only_at_physical_rendezvous() {
    let (mut w, source, target, moving, target_ship) = rendezvous_fixture();
    let before = aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, moving).unwrap();
    let target_before = aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, target_ship).unwrap();
    set_hour(&mut w, 6);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[moving], Some(target)).unwrap();
    let v = w.naval.transfer_voyages.get(&moving).expect("remote join is a saved voyage");
    assert_eq!(v.target, Some(target));
    assert!(naval_transfer_positions_equal(
        &w,
        &before,
        &aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, moving).unwrap()
    ));
    assert!(naval_transfer_positions_equal(
        &w,
        &target_before,
        &aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, target_ship).unwrap()
    ));
    assert!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(moving)).unwrap().fleet.is_none());
    let mut resumed = fresh_save_into(&mut w, rendezvous_fixture().0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
    w.event_queue.script_military_hour = None;
    resumed.event_queue.script_military_hour = None;
    for hour in 7..=240 {
        advance_hour(&mut w, hour);
        advance_hour(&mut resumed, hour);
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
        if !w.naval.transfer_voyages.contains_key(&moving) {
            break;
        }
    }
    assert!(!w.naval.transfer_voyages.contains_key(&moving), "the faster ship reaches a real rendezvous");
    assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(moving)).unwrap().fleet, w.naval.fleets.get(&target).copied());
    assert!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target_ship)).unwrap().fleet.is_some());
    assert_ne!(source, target);
    conserved(&w);
}

#[test]
fn deleted_merge_target_releases_voyage_to_reserve_port_policy() {
    let (mut w, _source, target, moving, _target_ship) = rendezvous_fixture();
    set_hour(&mut w, 6);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[moving], Some(target)).unwrap();
    assert_eq!(w.naval.transfer_voyages[&moving].target, Some(target));
    let before = physical_ship_cursor(&w, moving).unwrap();
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: target }),
    );
    prune_naval_transfer_voyages(&mut w);
    let voyage = w.naval.transfer_voyages.get(&moving).expect("voyage survives target deletion");
    assert_eq!(voyage.target, None);
    assert!(naval_transfer_positions_equal(&w, &before, &physical_ship_cursor(&w, moving).unwrap()));
    assert!(
        voyage.destination.is_none_or(|p| aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), p) > 0)
    );
    conserved(&w);
}

#[test]
fn target_owner_change_clears_remote_join_without_losing_departure_cursor() {
    let (mut w, _source, target, moving, _target_ship) = rendezvous_fixture();
    set_hour(&mut w, 6);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[moving], Some(target)).unwrap();
    let before = physical_ship_cursor(&w, moving).unwrap();
    move_named_fleet_to(&mut w, target, 1);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == target).unwrap().owner = 1;
    prune_naval_transfer_voyages(&mut w);
    let voyage = w.naval.transfer_voyages.get(&moving).unwrap();
    assert_eq!(voyage.target, None, "foreign target no longer owns this rendezvous");
    assert!(naval_transfer_positions_equal(&w, &before, &physical_ship_cursor(&w, moving).unwrap()));
    conserved(&w);
}

#[test]
fn transfer_codec_refuses_downgrade_and_bad_rows_without_replacing_live_state() {
    let (mut w, _fleet, ships, _) = fixture();
    set_hour(&mut w, 6);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ships[0]], None).unwrap();
    let live = w.naval.transfer_voyages.clone();

    let before_header = aoww_core::testkit::steps::save_header(&w);
    let mut writer = aoww_core::save::Bin::writer();
    let mut header = before_header;
    writer.header(&mut header);
    // Wrap the malformed vector in a normal header so the reader observes the
    // same version negotiation as a save file.
    let mut invalid_row = w.naval.transfer_voyages[&ships[0]].clone();
    invalid_row.leg = u32::MAX;
    writer.vec(&mut vec![invalid_row]);
    let mut input = aoww_core::save::Bin::reader(writer.written().unwrap());
    let mut decoded_header = aoww_core::save::Header::default();
    input.header(&mut decoded_header);
    state_naval_transfer_voyages(&mut w, &mut input);
    assert!(input.done().is_err(), "malformed transfer row is rejected");
    assert_eq!(w.naval.transfer_voyages, live, "failed staged decode preserves live voyages");
}

#[test]
fn reserve_transfer_day_is_byte_identical_on_one_and_eight_threads() {
    let run = |threads: usize| {
        let (mut w, _fleet, ships, _) = fixture();
        set_hour(&mut w, 6);
        aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ships[0]], None).unwrap();
        w.day = 1;
        w.event_queue.script_military_hour = None;
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            aoww_core::sim::world_day::step_day(&mut w);
        });
        (aoww_core::sim::world_day::checksum(&w), aoww_core::testkit::world_bytes(&w))
    };
    let one = run(1);
    let eight = run(8);
    assert_eq!(one.0, eight.0, "checksum is independent of worker count");
    assert_eq!(one.1, eight.1, "saved transfer state is byte-identical");
}
