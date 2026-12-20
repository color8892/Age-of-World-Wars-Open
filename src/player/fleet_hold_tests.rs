//! Actual player protocol witnesses for explicit Hold intent. Geography and
//! equipment here are synthetic; native navigation semantics are tested in Core.
use super::*;
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::WarMode;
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
        "hold_json_hull".into(),
        HullDef {
            name: "hold_json_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("build_cost_ic".into(), 20.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    catalog.hulls.insert(
        "hold_json_refit".into(),
        HullDef {
            name: "hold_json_refit".into(),
            ship_kind: Some("screen_ship".into()),
            convert_from: vec!["hold_json_hull".into()],
            stats: BTreeMap::from([("build_cost_ic".into(), 25.0), ("max_strength".into(), 120.0), ("naval_speed".into(), 10.0)]),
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
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "hold_json_hull".into(),
            variant: None,
            name: "JSON Hold hull".into(),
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
fn request(id: &str, revision: u64, action: Value) -> ActionRequest {
    serde_json::from_value(json!({"command_id":id,"player_revision":revision,"action":action})).unwrap()
}
fn fleets(w: &World, owner: u16, revision: u64) -> Value {
    query(w, owner, revision, &Query { topic: "fleets".into(), ..Default::default() }, None).unwrap()
}
fn fleet_row(w: &World, fleet: u32, revision: u64) -> Value {
    fleets(w, 0, revision)["items"].as_array().unwrap().iter().find(|r| r["kind"] == "fleet" && r["id"] == json!(fleet)).unwrap().clone()
}
fn reject_atomic(w: &mut World, runtime: &mut Runtime, owner: u16, request: &ActionRequest) {
    let before = crate::testkit::world_bytes(w);
    let checksum = aoww_core::sim::world_day::checksum(w);
    let revision = runtime.revision;
    assert!(runtime.execute(w, owner, request).is_err());
    assert_eq!(crate::testkit::world_bytes(w), before, "refused Hold changed saved state or receipts");
    assert_eq!(aoww_core::sim::world_day::checksum(w), checksum);
    assert_eq!(runtime.revision, revision, "refused Hold advanced the player revision");
}

#[test]
fn fleet_hold_player_normal_and_typed_stay_receipts_survive_fresh_public_save_load() {
    let (mut w, fleet, ship) = fixture();
    let mut runtime = Runtime::default();
    assert_eq!(fleet_row(&w, fleet, 0)["hold"], Value::Null, "initial Hold has no invented user intent");
    let normal = request("hold-normal", 0, json!({"kind":"fleet_mission","fleet_id":fleet,"mission":"hold","zone":null}));
    let normal_receipt = runtime.execute(&mut w, 0, &normal).unwrap();
    assert_eq!(normal_receipt["accepted"], true);
    assert_eq!(normal_receipt["player_revision"], 1);
    let returned = fleet_row(&w, fleet, 1);
    assert_eq!(returned["mission"], "hold");
    assert_eq!(returned["hold"]["stay"], false);
    assert_eq!(returned["hold"]["blocked"], false);
    assert_eq!(returned["hold"]["port"], json!(w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(ship)).unwrap().home_port.unwrap()));
    crate::testkit::assert_world_unchanged!(w, assert_eq!(runtime.execute(&mut w, 0, &normal).unwrap(), normal_receipt));
    assert_eq!(runtime.revision, 1);
    let stay = request("hold-ctrl-stay", 1, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true}));
    let stay_receipt = runtime.execute(&mut w, 0, &stay).unwrap();
    assert_eq!(stay_receipt["action"]["stay"], true);
    assert_eq!(runtime.revision, 2);
    let row = fleet_row(&w, fleet, 2);
    assert_eq!(row["hold"], json!({"stay":true,"port":null,"blocked":false}));
    let saved = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let path = crate::testkit::TempSave::new("v185-player-hold");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    // A freshly constructed reader cannot inherit the source's unsaved intent.
    let (mut loaded, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::testkit::world_bytes(&loaded), saved);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    let mut restarted = Runtime::from_world(&loaded);
    assert_eq!(restarted.revision, 2);
    assert_eq!(restarted.execute(&mut loaded, 0, &normal).unwrap(), normal_receipt);
    assert_eq!(restarted.execute(&mut loaded, 0, &stay).unwrap(), stay_receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), saved);
    assert_eq!(restarted.revision, 2);
}

#[test]
fn fleet_hold_player_projection_is_owner_only_and_observation_is_pure() {
    let (mut w, fleet, _) = fixture();
    let mut runtime = Runtime::default();
    let command = request("projection-stay", 0, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true}));
    runtime.execute(&mut w, 0, &command).unwrap();
    let before = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let own = fleets(&w, 0, runtime.revision);
    assert_eq!(own["player_revision"], 1);
    assert!(own["items"].as_array().unwrap().iter().any(|r| r["kind"] == "fleet" && r["id"] == json!(fleet) && r["hold"]["stay"] == true));
    assert!(fleets(&w, 1, runtime.revision)["items"].as_array().unwrap().iter().all(|r| r["kind"] != "fleet"));
    assert_eq!(fleets(&w, 0, runtime.revision), own);
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(runtime.revision, 1);
}

#[test]
fn fleet_hold_player_invalid_zone_identity_revision_and_extra_fields_are_atomic() {
    let (mut w, fleet, _) = fixture();
    let mut runtime = Runtime::default();
    let ambiguous = request("hold-zone", 0, json!({"kind":"fleet_mission","fleet_id":fleet,"mission":"hold","zone":0}));
    reject_atomic(&mut w, &mut runtime, 0, &ambiguous);
    let missing = request("hold-missing", 0, json!({"kind":"fleet_hold","fleet_id":u32::MAX,"stay":false}));
    reject_atomic(&mut w, &mut runtime, 0, &missing);
    let stale = request("hold-stale", 1, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true}));
    reject_atomic(&mut w, &mut runtime, 0, &stale);
    // Satisfy actor selection so rejection proves fleet ownership, not merely
    // that the other country is not currently the human player.
    w.session.human_country = Some(1);
    let foreign = request("hold-foreign", 0, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true}));
    reject_atomic(&mut w, &mut runtime, 1, &foreign);
    w.session.human_country = Some(0);
    let before = crate::testkit::world_bytes(&w);
    for action in [
        json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true,"zone":0}),
        json!({"kind":"fleet_mission","fleet_id":fleet,"mission":"hold","zone":null,"stay":true}),
        json!({"kind":"fleet_hold","fleet_id":fleet}),
    ] {
        assert!(serde_json::from_value::<ActionRequest>(json!({"command_id":"bad-json","player_revision":0,"action":action})).is_err());
    }
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(runtime.revision, 0);
    let valid = request("hold-identity", 0, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":false}));
    runtime.execute(&mut w, 0, &valid).unwrap();
    let reused = request("hold-identity", 0, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true}));
    reject_atomic(&mut w, &mut runtime, 0, &reused);
}

#[test]
fn fleet_hold_player_busy_refit_rejects_normal_and_ctrl_without_receipts() {
    let (mut w, _, ship) = fixture();
    let work =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), ship, "hold_json_refit", None, 1).unwrap();
    assert!(w.naval.work.iter().any(|w| w.id == work && w.status != "completed"));
    let fleet = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .find(|f| crate::query::presentation::fleet_orders(&w, 0, f.id).is_some_and(|row| row.ships.iter().any(|s| s.id == ship)))
        .unwrap()
        .id;
    let mut runtime = Runtime::default();
    let normal = request("busy-normal", 0, json!({"kind":"fleet_mission","fleet_id":fleet,"mission":"hold","zone":null}));
    reject_atomic(&mut w, &mut runtime, 0, &normal);
    let stay = request("busy-ctrl", 0, json!({"kind":"fleet_hold","fleet_id":fleet,"stay":true}));
    reject_atomic(&mut w, &mut runtime, 0, &stay);
    assert_eq!(fleet_row(&w, fleet, 0)["refit_return_locked"], true);
}
