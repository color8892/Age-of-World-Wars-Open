use crate::query::app::naval_ship_positions;
use aoww_core::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use aoww_core::naval_ship_runtime::{ShipDraft, ShipRuntime};
use aoww_core::sim::CountryId;
use aoww_core::sim::{WarMode, World};
use std::sync::Arc;

fn register(w: &mut World, port: Option<u32>, role: ShipRole) -> u64 {
    let hull = if role == ShipRole::Capital { "position_capital" } else { "position_screen" };
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "projection".into(),
            role,
            hull: hull.into(),
            variant: None,
            name: format!("Position {}", w.naval.runtime.ships().count()),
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
    id
}
fn fixture() -> (World, u64, u32, u32, u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let ports: Vec<_> = w.st.naval_base_provinces.iter().copied().filter(|&p| w.controller[p as usize] == 0).take(2).collect();
    assert_eq!(ports.len(), 2);
    let (port, other) = (ports[0], ports[1]);
    let sea =
        *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == aoww_core::map::ProvKind::Sea).unwrap();
    let mut catalog = ShipCatalog::default();
    for (name, kind) in [("position_screen", "screen_ship"), ("position_capital", "capital_ship")] {
        catalog.hulls.insert(
            name.into(),
            HullDef {
                name: name.into(),
                ship_kind: Some(kind.into()),
                stats: std::collections::BTreeMap::from([
                    ("build_cost_ic".into(), 20.0),
                    ("max_strength".into(), 100.0),
                    ("naval_speed".into(), 10.0),
                    ("fuel_consumption".into(), 10.0),
                ]),
                ..Default::default()
            },
        );
    }
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 2;
    st.naval_bases[other as usize] = 2;
    Arc::make_mut(&mut st.map).adj_len_m.fill(100_000);
    let ship = register(&mut w, Some(port), ShipRole::Screen);
    let anchor = register(&mut w, Some(other), ShipRole::Screen);
    let source = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let target = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), other, &[anchor]).unwrap();
    (w, ship, source, target, port, sea)
}
fn enter_edge(w: &mut World, fleet: u32, port: u32, sea: u32) {
    let runtime = w.naval.fleets[&fleet].0;
    let row = if let Some(i) = w.naval.navigation_runtime.fleets.iter().position(|r| r.fleet == runtime) {
        i
    } else {
        w.naval.navigation_runtime.fleets.push(Default::default());
        let row = w.naval.navigation_runtime.fleets.last_mut().unwrap();
        row.fleet = runtime;
        row.owner = 0;
        w.naval.navigation_runtime.fleets.sort_by_key(|r| r.fleet);
        w.naval.navigation_runtime.fleets.iter().position(|r| r.fleet == runtime).unwrap()
    };
    let r = &mut w.naval.navigation_runtime.fleets[row];
    r.route = vec![port, sea];
    r.leg = 0;
    r.progress_mm = 1_000;
    r.last_hour = 0;
}
#[test]
fn ordinary_reserve_projection_keeps_real_partial_cursor_blocked_and_unknown_owner_only() {
    let (mut w, ship, source, _, port, sea) = fixture();
    enter_edge(&mut w, source, port, sea);
    let before = naval_ship_positions(&aoww::query::RULES, &w, 0).into_iter().find(|r| r.ship == ship).unwrap();
    assert_eq!(before.configured_port, Some(port));
    assert_eq!(before.configured_base, Some(port));
    assert_eq!(before.physical_port, None);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ship], None).unwrap();
    let unknown = register(&mut w, None, ShipRole::Screen);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let voyages = w.naval.transfer_voyages.clone();
    let rows = naval_ship_positions(&aoww::query::RULES, &w, 0);
    let row = rows.iter().find(|r| r.ship == ship).unwrap();
    assert_eq!(row.transfer_kind, Some("reserve"));
    assert_eq!(row.status, "returning_to_reserve");
    assert_eq!(row.position, Some(port));
    assert_eq!(row.next, Some(sea));
    assert_eq!(row.progress_mm, Some(1_000));
    assert_eq!(row.physical_port, None);
    assert!(!row.reserve_ready);
    assert!(!row.manual_transfer_available);
    assert_eq!(
        crate::query::presentation::naval_yard(&aoww::query::RULES, &w, 0).ships.iter().find(|s| s.id == ship).unwrap().status,
        "returning_to_reserve"
    );
    let row = rows.iter().find(|r| r.ship == unknown).unwrap();
    assert_eq!(row.status, "unknown");
    assert_eq!(row.position, None);
    assert!(!row.reserve_ready);
    assert!(naval_ship_positions(&aoww::query::RULES, &w, 1).is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(w.naval.transfer_voyages, voyages);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert((port.min(sea), port.max(sea)), aoww_core::sea_passage::Passage { name: "projection blocked".into(), rule: None });
    let row = naval_ship_positions(&aoww::query::RULES, &w, 0).into_iter().find(|r| r.ship == ship).unwrap();
    assert_eq!(row.blocked, Some(true));
    assert_eq!(row.status, "blocked");
    assert_eq!(row.progress_mm, Some(1_000));
    assert_eq!(
        crate::query::presentation::naval_yard(&aoww::query::RULES, &w, 0).ships.iter().find(|s| s.id == ship).unwrap().status,
        "blocked"
    );
}
#[test]
fn ordinary_merge_projection_uses_actual_command_target_without_claiming_remote_arrival() {
    let (mut w, ship, source, target, port, sea) = fixture();
    enter_edge(&mut w, source, port, sea);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ship], Some(target)).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let row = naval_ship_positions(&aoww::query::RULES, &w, 0).into_iter().find(|r| r.ship == ship).unwrap();
    assert_eq!(row.transfer_kind, Some("merge"));
    assert_eq!(row.target_fleet, Some(target));
    assert_eq!(row.status, "merging");
    assert_eq!(row.position, Some(port));
    assert_eq!(row.progress_mm, Some(1_000));
    assert_eq!(row.physical_port, None);
    assert!(!row.reserve_ready);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(
        crate::query::presentation::naval_yard(&aoww::query::RULES, &w, 0).ships.iter().find(|s| s.id == ship).unwrap().status,
        "merging"
    );
}
#[test]
fn navy_named_split_preflight_requires_a_known_physical_source_and_preserves_selection() {
    let (mut w, ship, source, _, port, _) = fixture();
    let sibling = register(&mut w, Some(port), ShipRole::Screen);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[sibling], Some(source)).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let command = crate::query::client::named_fleet_split(&aoww::query::RULES, &w, 0, source).expect("co-located legal split");
    let aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::CreateNamedFleet { ships, base_prov, .. }) = command else {
        panic!("named split expected")
    };
    assert_eq!(ships, vec![ship]);
    assert_eq!(base_prov, port);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let runtime = w.naval.fleets[&source].0;
    w.naval.navigation_runtime.fleets.retain(|r| r.fleet != runtime);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == source).unwrap().mission = aoww_world::types::NavalMission::Patrol;
    assert!(
        crate::query::client::named_fleet_split(&aoww::query::RULES, &w, 0, source).is_none(),
        "unknown Patrol location cannot be silently split at home"
    );
    assert!(crate::query::client::named_fleet_split(&aoww::query::RULES, &w, 1, source).is_none());
}
#[test]
fn navy_map_deploy_uses_local_ready_named_capital_and_keeps_unknown_estimates_out() {
    let (mut w, ship, source, _, port, _) = fixture();
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ship], None).unwrap();
    let capital = register(&mut w, Some(port), ShipRole::Capital);
    let unknown = register(&mut w, None, ShipRole::Screen);
    w.pools.ships[0] += 50; // Explicit anonymous estimate has no physical deployment witness.
    assert_eq!(crate::query::client::fleet_deploy_reserve(&aoww::query::RULES, &w, 0, false), 2);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let command = crate::query::client::map_unit_command(
        &aoww::query::RULES,
        &w,
        &snap,
        0,
        crate::view::client::MapUnitOrder::FleetDeploy(false),
        port as usize,
        0,
        &[],
    )
    .ok()
    .flatten()
    .expect("local ready deployment");
    let aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::CreateNamedFleet { ships, .. }) = command else {
        panic!("actual named candidates required")
    };
    assert_eq!(ships, vec![ship, capital]);
    assert!(!ships.contains(&unknown));
    assert!(crate::query::client::named_fleet_split(&aoww::query::RULES, &w, 0, source).is_none());
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = naval_ship_positions(&aoww::query::RULES, &w, 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
