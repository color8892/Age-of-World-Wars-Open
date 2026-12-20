//! Deferred witnesses for real repair travel, task-force return and saved clocks.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalForce;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_repair_return::NavalRepairReturn;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_repair_returns;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_work_day;
use aoww_core::testkit::scenarios::reconcile_forces;
use aoww_core::testkit::scenarios::repair_navigation_valid;
use aoww_core::testkit::scenarios::repair_rendezvous;
use aoww_core::testkit::scenarios::sink;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::scenarios::zone_force;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use aoww_sim_naval_air::naval_repair_return::repair_distance_to_rendezvous;
use aoww_sim_naval_air::naval_repair_return::repair_edge_mm;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeMap;

#[test]
fn repair_return_reverse_edge_rendezvous_and_entered_prefix_validate_without_new_loops() {
    let (mut w, port, _) = navy();
    let id = ship(&mut w, 0, port, 100.0);
    let origin = fleet(&mut w, 0, port, &[id]);
    let sea = *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let length = repair_edge_mm(&w.st.map, port, sea).unwrap();
    let runtime = w.naval.fleets[&origin];
    let target = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime.0).unwrap();
    target.route = vec![port, sea];
    target.leg = 0;
    target.progress_mm = length / 2;
    let target = target.clone();
    let route = repair_rendezvous(&w, CountryId(0), origin, sea).unwrap();
    assert_eq!(route, vec![sea, port], "opposite approach meets the target on the existing reverse edge");
    let voyage = NavalRepairReturn {
        ship: id,
        owner: 0,
        origin: Some(origin),
        phase: VoyagePhase::Returning,
        route: route.clone(),
        ..Default::default()
    };
    assert!(repair_navigation_valid(&w, &route, 0, 0));
    assert_eq!(repair_distance_to_rendezvous(&w, &voyage, &target), Some(length - length / 2));
    assert!(repair_navigation_valid(&w, &[port, sea, port], 0, 1), "finish the real entered edge before returning");
    assert!(!repair_navigation_valid(&w, &[port, sea, port], 0, 0), "unentered fresh loops stay invalid");
    assert!(!repair_navigation_valid(&w, &[port, sea, port, sea], 0, 1), "replacement suffix must remain simple");
}

fn navy() -> (World, u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][2] = 4;
    w.naval.repair_limits.fill(4);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let backup = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "return_hull".into(),
        HullDef {
            name: "return_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("lg_attack".into(), 1.0),
                ("surface_visibility".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[port as usize] = 2;
    st.naval_bases[backup as usize] = 2;
    std::sync::Arc::get_mut(&mut st.map).unwrap().adj_len_m.fill(100_000);
    let d = std::sync::Arc::make_mut(&mut st.defines);
    d.naval_repair_strength = 0.5;
    d.naval_search.base = 10_000.0;
    (w, port, backup)
}
fn ship(w: &mut World, owner: u16, port: u32, hp: f32) -> u64 {
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "return_hull".into(),
            variant: None,
            name: format!("Return {}", w.naval.runtime.next_ship_id()),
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
fn fleet(w: &mut World, owner: u16, port: u32, ships: &[u64]) -> u32 {
    let id = aoww_core::sim::naval_ships::create_named_fleet(w, CountryId(owner), port, ships).unwrap();
    let zone =
        w.st.map
            .neighbors(port as usize)
            .iter()
            .filter(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea)
            .map(|&p| w.st.prov_sea_zone[p as usize])
            .find(|&z| z != NONE)
            .unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(zone);
    // Construct an actually departed fleet before the repair-clock witness.
    advance_naval_navigation(w, 0);
    advance_naval_navigation(w, 6);
    assert_eq!(naval_order_zone(w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == id).unwrap()), Some(zone));
    id
}
fn hour(w: &mut World, h: u32) {
    w.day = h / 24;
    advance_naval_navigation(w, h as u64);
    advance_naval_repair_returns(w, h);
    tick_naval_search(w, h as u64);
    named_naval_combat_hour(w, h);
}
fn waiting(w: &mut World, ship: u64) -> u32 {
    for h in 7..31 {
        hour(w, h);
        if w.naval.repair_returns[&ship].phase == VoyagePhase::Docked {
            return h;
        }
    }
    panic!("100-km port route must arrive at actual 10-knot travel speed");
}

#[test]
fn repair_return_elapsed_navigation_repair_and_original_mission() {
    let (mut w, port, _) = navy();
    let damaged = ship(&mut w, 0, port, 40.0);
    let healthy = ship(&mut w, 0, port, 100.0);
    let origin = fleet(&mut w, 0, port, &[damaged, healthy]);
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 2, true).unwrap();
    hour(&mut w, 7);
    let r = &w.naval.repair_returns[&damaged];
    assert_eq!(r.phase, VoyagePhase::Outbound);
    let departure_progress = r.progress_mm;
    assert_eq!(w.naval.runtime.ship(ShipId(damaged)).unwrap().home_port, None);
    assert_eq!(w.naval.runtime.ship(ShipId(healthy)).unwrap().fleet, w.naval.fleets.get(&origin).copied());
    naval_work_day(&mut w, &[4, 0]);
    assert_eq!(w.naval.runtime.ship(ShipId(damaged)).unwrap().hp, 40.0, "no dockyard work while travelling");
    let bytes = aoww_core::testkit::world_bytes(&w);
    hour(&mut w, 7);
    assert_eq!(bytes, aoww_core::testkit::world_bytes(&w));
    assert_eq!(
        w.naval.repair_returns[&damaged].progress_mm, departure_progress,
        "a same-hour retry cannot add a second reserve-voyage movement"
    );
    // Speed changes consume only the next hour, preserving already travelled work.
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("return_hull").unwrap().stats.insert("naval_speed".into(), 20.0);
    let before_hour = w.naval.repair_returns[&damaged].progress_mm;
    hour(&mut w, 8);
    assert_eq!(w.naval.repair_returns[&damaged].progress_mm - before_hour, 37_040_000);
    for h in 9..11 {
        hour(&mut w, h);
    }
    assert_eq!(w.naval.repair_returns[&damaged].phase, VoyagePhase::Docked);
    naval_work_day(&mut w, &[4, 0]);
    assert_eq!(w.naval.runtime.ship(ShipId(damaged)).unwrap().hp, 90.0);
    hour(&mut w, 11);
    assert_eq!(w.naval.repair_returns[&damaged].phase, VoyagePhase::Docked, "partial repair does not rejoin");
    naval_work_day(&mut w, &[4, 0]);
    hour(&mut w, 12);
    assert_eq!(w.naval.repair_returns[&damaged].phase, VoyagePhase::Returning);
    for h in 13..17 {
        hour(&mut w, h);
    }
    assert!(!w.naval.repair_returns.contains_key(&damaged));
    assert_eq!(w.naval.runtime.ship(ShipId(damaged)).unwrap().fleet, w.naval.fleets.get(&origin).copied());
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == origin).unwrap().mission, NavalMission::Patrol);
}

#[test]
fn repair_return_whole_force_preserves_empty_parent_until_all_repaired() {
    let (mut w, port, _) = navy();
    let a = ship(&mut w, 0, port, 10.0);
    let b = ship(&mut w, 0, port, 40.0);
    let origin = fleet(&mut w, 0, port, &[a, b]);
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 3, false).unwrap();
    hour(&mut w, 7);
    assert_eq!(w.naval.repair_returns.len(), 2);
    reconcile_forces(&mut w);
    assert!(w.naval.fleet_registry.fleets.iter().any(|f| f.id == origin));
    for h in 8..14 {
        hour(&mut w, h);
    }
    assert!(w.naval.repair_returns.values().all(|r| r.phase == VoyagePhase::Docked));
    naval_work_day(&mut w, &[1, 0]);
    naval_work_day(&mut w, &[1, 0]);
    hour(&mut w, 14);
    assert_eq!(w.naval.runtime.ship(ShipId(a)).unwrap().hp, 100.0);
    assert_eq!(w.naval.repair_returns[&a].phase, VoyagePhase::Docked, "full sibling still waits for its original group");
    naval_work_day(&mut w, &[2, 0]);
    naval_work_day(&mut w, &[2, 0]);
    hour(&mut w, 15);
    assert!(w.naval.repair_returns.values().all(|r| r.phase == VoyagePhase::Returning));
    for h in 16..23 {
        hour(&mut w, h);
    }
    assert!(w.naval.repair_returns.is_empty());
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == origin).unwrap().screens, 2);
}

#[test]
fn repair_return_ally_wait_limit_and_capture_retarget_physical_route() {
    let (mut w, port, backup) = navy();
    w.diplomacy.factions.leader.fill(Some(0));
    w.controller[port as usize] = aoww_types::CountryId(1);
    w.controller[backup as usize] = aoww_types::CountryId(0);
    w.naval.repair_limits[1] = 0;
    let id = ship(&mut w, 0, port, 40.0);
    let origin = fleet(&mut w, 0, port, &[id]);
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 2, true).unwrap();
    let arrival = waiting(&mut w, id);
    assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().home_port, Some(port));
    for h in arrival + 1..arrival + 48 {
        hour(&mut w, h);
    }
    assert_eq!(w.naval.repair_returns[&id].phase, VoyagePhase::Docked);
    hour(&mut w, arrival + 48);
    assert_eq!(w.naval.repair_returns[&id].phase, VoyagePhase::Outbound);
    assert_eq!(w.naval.repair_returns[&id].destination(), backup);
    assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().home_port, None);
    assert_eq!(w.naval.repair_returns[&id].position(), port, "reassignment has not teleported to the new port");
    let (mut captured, port, backup) = navy();
    captured.controller[backup as usize] = aoww_types::CountryId(0);
    let id = ship(&mut captured, 0, port, 40.0);
    let origin = fleet(&mut captured, 0, port, &[id]);
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut captured, CountryId(0), origin, 2, true).unwrap();
    hour(&mut captured, 7);
    captured.controller[port as usize] = aoww_types::CountryId(1);
    hour(&mut captured, 8);
    assert_eq!(captured.naval.repair_returns[&id].destination(), backup);
    assert!(captured.naval.runtime.ship(ShipId(id)).unwrap().home_port.is_none());
}

#[test]
fn repair_return_transit_named_and_mixed_combat_use_actual_identity() {
    let (mut w, port, enemy_port) = navy();
    let id = ship(&mut w, 0, port, 40.0);
    let origin = fleet(&mut w, 0, port, &[id]);
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 2, true).unwrap();
    let enemy = ship(&mut w, 1, enemy_port, 100.0);
    let enemy_fleet = fleet(&mut w, 1, enemy_port, &[enemy]);
    let zone = w.naval.fleet_registry.fleets.iter().find(|f| f.id == origin).unwrap().target_zone.unwrap();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == enemy_fleet).unwrap().target_zone = Some(zone);
    w.wars.declare(0, 1);
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == enemy_fleet).unwrap()), Some(zone));
    hour(&mut w, 7);
    assert!(
        w.naval.battles.iter().any(|report| report.sides.iter().any(|side| side.ships.iter().any(|s| s.id.0 == id))),
        "repair transit is submitted to the actual hourly battle"
    );
    assert_eq!(zone_force(&w, CountryId(0), zone).screens, 1, "detached ship remains an actual at-sea force");
    sink(&mut w, CountryId(0), zone, NavalForce { screens: 1, ..Default::default() });
    assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().status, ShipStatus::Sunk);
    assert!(!w.naval.repair_returns.contains_key(&id));
    assert_eq!(w.pools.ships[0], 0);
}

#[test]
fn repair_return_policy_permissions_reassignment_and_parent_disband() {
    let (mut w, port, _) = navy();
    let id = ship(&mut w, 0, port, 40.0);
    let origin = fleet(&mut w, 0, port, &[id]);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(1), origin, 2, true).is_err());
    assert!(aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 4, true).is_err());
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 0, true).unwrap();
    hour(&mut w, 7);
    assert!(w.naval.repair_returns.is_empty());
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), origin, 2, true).unwrap();
    hour(&mut w, 8);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[id]).is_err());
    assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[id], None).is_err());
    assert!(aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), id, "return_hull", None, 1).is_err());
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: origin }),
    );
    assert_eq!(w.naval.repair_returns[&id].origin, None);
    for h in 9..15 {
        hour(&mut w, h);
    }
    naval_work_day(&mut w, &[4, 0]);
    naval_work_day(&mut w, &[4, 0]);
    hour(&mut w, 15);
    assert!(w.naval.repair_returns.is_empty());
    assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().home_port, Some(port));
    assert!(w.naval.runtime.ship(ShipId(id)).unwrap().fleet.is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn repair_return_defines_and_localisation_original_sources() {
    let dir = aoww_core::testkit::game_dir().expect("installed data is required");
    let d = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(d.naval_repair_return_strength, [0.45, 0.65, 0.90]);
    assert_eq!(d.naval_repair_return_fraction, [0.2; 3]);
    assert_eq!((d.naval_repair_dying_strength, d.naval_repair_split_size, d.naval_ally_repair_wait_hours), (0.2, 5, 48));
    let source = std::fs::read_to_string(dir.join("localisation/english/core_l_english.yml")).unwrap();
    assert!(source.contains("NAVY_REPAIR_POLICY_SPLIT_DESC:") && source.contains("return to their assigned task forces"));
    assert!(source.contains("NAVY_ALLY_DOCKYARD_REPAIR_INFO:") && source.contains("SHIPS_THAT_AR_BEING_REPAIRED_IN_ALLY_INFO:"));
}
