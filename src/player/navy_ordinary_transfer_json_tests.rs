use super::*;
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use std::collections::BTreeMap;
use std::sync::Arc;
#[test]
fn navy_json_real_remote_merge_projects_position_separately_and_is_owner_only_pure() {
    let (mut w, _) = crate::testkit::coastal_world(crate::sim::WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let ports: Vec<_> = w.st.naval_base_provinces.iter().copied().filter(|&p| w.controller[p as usize] == 0).take(2).collect();
    assert_eq!(ports.len(), 2);
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "ordinary_json_hull".into(),
        HullDef {
            name: "ordinary_json_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("build_cost_ic".into(), 20.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    for &port in &ports {
        st.naval_bases[port as usize] = 2;
    }
    let mut ids = Vec::new();
    let mut fleets = Vec::new();
    for &port in &ports {
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "ordinary_json_hull".into(),
                variant: None,
                name: format!("JSON {}", ids.len()),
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
        ids.push(id);
        fleets.push(aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[id]).unwrap());
    }
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ids[0]], Some(fleets[1])).unwrap();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let rows = query(&w, 0);
    let row = rows.iter().find(|r| r["kind"] == "ship_position" && r["ship"] == json!(ids[0])).unwrap();
    assert_eq!(row["transfer_kind"], "merge");
    assert_eq!(row["status"], "merging");
    assert_eq!(row["target_fleet"], json!(fleets[1]));
    assert_eq!(row["position"], json!(ports[0]));
    assert_eq!(row["physical_port"], Value::Null);
    assert_eq!(row["reserve_ready"], false);
    assert_eq!(row["manual_transfer_available"], false);
    let ship_row = rows.iter().find(|r| r["kind"] == "ship" && r["id"] == json!(ids[0])).unwrap();
    assert_eq!(ship_row["status"], "merging");
    assert_eq!(ship_row["position"], json!(ports[0]));
    assert_eq!(ship_row["physical_port"], Value::Null);
    assert!(query(&w, 1).iter().all(|r| r["kind"] != "ship_position"));
    assert_eq!(query(&w, 0), rows);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}
#[test]
fn navy_json_ship_position_keeps_full_ship_id_and_explicit_blocked_unknown_status() {
    let ship = u32::MAX as u64 + 101;
    let blocked = ship_position_json(crate::view::navy::NavalShipPositionView {
        ship,
        configured_port: Some(10),
        position: Some(20),
        next: Some(21),
        progress_mm: Some(7),
        transfer_kind: Some("reserve"),
        status: "blocked",
        blocked: Some(true),
        ..Default::default()
    });
    assert_eq!(blocked["ship"].as_u64(), Some(ship));
    assert_eq!(blocked["configured_port"], 10);
    assert_eq!(blocked["position"], 20);
    assert_eq!(blocked["progress_mm"], 7);
    assert_eq!(blocked["blocked"], true);
    let unknown = ship_position_json(crate::view::navy::NavalShipPositionView { ship, status: "unknown", ..Default::default() });
    assert_eq!(unknown["status"], "unknown");
    assert_eq!(unknown["position"], Value::Null);
    assert_eq!(unknown["blocked"], Value::Null);
    assert_eq!(unknown["reserve_ready"], false);
}
