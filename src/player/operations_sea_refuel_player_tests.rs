use super::*;
#[test]
fn player_naval_sea_refuel_real_action_receipt_query_and_checkpoint_replay() {
    let (mut w, fleet, _, port, _) = crate::testkit::sea_refuel_world();
    let mut runtime = crate::player::Runtime::default();
    let request:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"sea-refuel-once","player_revision":0,"action":{"kind":"fleet_refuel","fleet_id":fleet,"source_port":port,"fuel":10}})).unwrap();
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let after = crate::testkit::world_bytes(&w);
    assert_eq!(runtime.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&w), after);
    let rows = query(&w, 0, "sea_refuel");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["fleet"], fleet);
    assert!(rows[0]["loaded_micro"].as_u64().unwrap() > 0);
    assert!(query(&w, 1, "sea_refuel").is_empty());
    let duplicate:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"sea-refuel-another","player_revision":runtime.revision,"action":{"kind":"fleet_refuel","fleet_id":fleet,"source_port":port,"fuel":10}})).unwrap();
    assert!(runtime.execute(&mut w, 0, &duplicate).unwrap_err().contains("already"));
    assert_eq!(crate::testkit::world_bytes(&w), after);
    let path = crate::testkit::TempSave::new("player-sea-refuel");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let bytes = crate::save::read(&path).unwrap();
    let mut loaded = w.clone();
    crate::testkit::load_complete(&mut loaded, bytes).expect("current full Header reader");
    let mut fresh = crate::player::Runtime::from_world(&loaded);
    assert_eq!(fresh.revision, runtime.revision, "restored runtime observes the saved journal revision");
    assert_eq!(fresh.execute(&mut loaded, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), after);
    let cancel:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"sea-refuel-cancel","player_revision":fresh.revision,"action":{"kind":"fleet_refuel_cancel","id":rows[0]["id"]}})).unwrap();
    fresh.execute(&mut loaded, 0, &cancel).unwrap();
    let rows = query(&loaded, 0, "sea_refuel");
    assert_eq!(rows[0]["returning"], true);
    assert_eq!(rows[0]["cancelled"], true);
    assert_eq!(rows[0]["returned_micro"], 0);
}
