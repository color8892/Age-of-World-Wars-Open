//! Public player/query witnesses. Synthetic equipment/geography exercise the
//! actual command/day/Hold pipeline, not a native executable calibration.
use super::*;
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::CountryId;
use crate::sim::{Command, NavalMission, WarMode};
use std::sync::Arc;

fn fixture() -> (World, u32, u64) {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.session.human_country = Some(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "shore_player_hull".into(),
        HullDef {
            name: "shore_player_hull".into(),
            ship_kind: Some("capital_ship".into()),
            stats: BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 1000.0),
                ("naval_range".into(), 10000.0),
                ("fuel_consumption".into(), 0.0),
                ("hg_attack".into(), 20.0),
                ("lg_attack".into(), 40.0),
            ]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 2;
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "battleship".into(),
            role: ShipRole::Capital,
            hull: "shore_player_hull".into(),
            variant: None,
            name: "Player shore witness".into(),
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
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    (w, fleet, ship)
}
fn query_navy(w: &World, owner: u16, revision: u64) -> Value {
    query(w, owner, revision, &Query { topic: "navy".into(), limit: Some(100), ..Default::default() }, None).unwrap()
}
fn source(response: &Value, ship: u64) -> Option<Value> {
    response["items"].as_array().unwrap().iter().find(|r| r["kind"] == "shore_source" && r["ship"] == json!(ship)).cloned()
}
fn sail(w: &mut World, fleet: u32) {
    let base = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().base_prov;
    let zone = w.st.coastal_sea_zone[base as usize];
    assert_ne!(zone, crate::sim::NONE);
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(zone),
        })],
    );
    // One bounded real day runs ordinary physical navigation. The hull has an
    // explicitly zero fuel stat, so no synthetic oil or invisible refill is needed.
    aoww_core::sim::world_day::try_step_day(w).unwrap();
    let ship = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().id.0;
    let position = crate::query::app::naval_ship_positions(&crate::query::RULES, w, 0).into_iter().find(|s| s.ship == ship).unwrap();
    assert_eq!(
        w.st.map.defs[position.position.unwrap() as usize].kind,
        crate::map::ProvKind::Sea,
        "the public ordinary navigation caller actually reached sea"
    );
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().mission, NavalMission::Patrol);
}
fn stay_request(fleet: u32, revision: u64) -> ActionRequest {
    serde_json::from_value(json!({"command_id":"shore-player-stay","player_revision":revision,
        "action":{"kind":"fleet_hold","fleet_id":fleet,"stay":true}}))
    .unwrap()
}

#[test]
fn shore_player_rules_and_sources_follow_actual_departure_and_typed_hold_owner_purely() {
    let (mut w, fleet, ship) = fixture();
    assert!(
        crate::query::app::naval_shore_sources(&crate::query::RULES, &w, 0).is_empty(),
        "initial docked Hold cannot bombard from its configured port"
    );
    let rules = query_navy(&w, 0, 0)["items"].as_array().unwrap().iter().find(|r| r["kind"] == "shore_rules").unwrap().clone();
    assert!((rules["cap"].as_f64().unwrap() - 0.33).abs() < 1e-12);
    assert!((rules["heavy_percent"].as_f64().unwrap() - 0.05).abs() < 1e-12);
    assert!((rules["light_percent"].as_f64().unwrap() - 0.025).abs() < 1e-12);
    assert_eq!(rules["commander_bonus_verified"], false);
    assert_eq!(rules["collateral_verified"], false);
    sail(&mut w, fleet);
    assert!(
        crate::query::app::naval_shore_sources(&crate::query::RULES, &w, 0).is_empty(),
        "a Patrol mission is not a claimed Hold contributor"
    );
    let mut runtime = Runtime::from_world(&w);
    let command = stay_request(fleet, runtime.revision);
    let receipt = runtime.execute(&mut w, 0, &command).unwrap();
    assert_eq!(receipt["accepted"], true);
    let typed = crate::query::app::naval_shore_sources(&crate::query::RULES, &w, 0);
    assert_eq!(typed.len(), 1);
    let s = &typed[0];
    assert_eq!((s.ship, s.fleet), (ship, fleet));
    assert_eq!(w.st.map.defs[s.province as usize].kind, crate::map::ProvKind::Sea);
    assert_eq!((s.heavy, s.light), (20.0, 40.0));
    // .05 and .025 are percentage POINTS: 20*.05% + 40*.025% = .02.
    assert!((s.raw_fraction - 0.02).abs() < 1e-12);
    let before = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let own = query_navy(&w, 0, runtime.revision);
    let row = source(&own, ship).unwrap();
    assert_eq!(row["fleet_id"], json!(fleet));
    assert_eq!(row["province"], json!(s.province));
    assert_eq!(row["heavy_attack"].as_f64(), Some(20.0));
    assert_eq!(row["light_attack"].as_f64(), Some(40.0));
    assert!((row["raw_fraction"].as_f64().unwrap() - 0.02).abs() < 1e-12);
    assert!(crate::query::app::naval_shore_sources(&crate::query::RULES, &w, 1).is_empty());
    assert!(query_navy(&w, 1, runtime.revision)["items"].as_array().unwrap().iter().all(|r| r["kind"] != "shore_source"));
    assert_eq!(query_navy(&w, 0, runtime.revision), own);
    assert_eq!(runtime.execute(&mut w, 0, &command).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(w.naval.runtime.active_ships().count(), 1, "queries and Hold replay preserve the physical hull");
}

#[test]
fn shore_player_full_header_fresh_load_preserves_actual_source_and_hold_command_receipt() {
    let (mut w, fleet, ship) = fixture();
    sail(&mut w, fleet);
    let mut runtime = Runtime::from_world(&w);
    let command = stay_request(fleet, runtime.revision);
    let receipt = runtime.execute(&mut w, 0, &command).unwrap();
    let expected = query_navy(&w, 0, runtime.revision);
    let row = source(&expected, ship).unwrap();
    let before = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let path = crate::testkit::TempSave::new("v185-player-shore");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    // The reader begins genuinely docked, with no copied source-world cursor.
    let (mut loaded, _, _) = fixture();
    assert!(crate::query::app::naval_shore_sources(&crate::query::RULES, &loaded, 0).is_empty());
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut restarted = Runtime::from_world(&loaded);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    assert_eq!(query_navy(&loaded, 0, restarted.revision), expected);
    assert_eq!(source(&query_navy(&loaded, 0, restarted.revision), ship), Some(row));
    assert_eq!(restarted.execute(&mut loaded, 0, &command).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    assert_eq!(loaded.naval.runtime.active_ships().count(), 1);
}
