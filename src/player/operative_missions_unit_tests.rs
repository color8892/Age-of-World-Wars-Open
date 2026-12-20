use super::*;
use crate::player::{ActionRequest, Runtime};
use crate::sim::{Agency, Operative, WarMode};
use std::sync::Arc;
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(12, 3, &["AAA", "BBB"], 0, 20);
    data.states[0].id = 71;
    data.states[2].id = 913;
    Arc::make_mut(&mut data.intel_data).agencies.push(crate::intelligence::AgencyDef::default());
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    w.session.human_country = Some(0);
    w.people.agency[0] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    w
}
fn request(rt: &Runtime, id: &str, action: Value) -> ActionRequest {
    serde_json::from_value(json!({"command_id":format!("mission-{id}-{}",rt.revision),"player_revision":rt.revision,"action":action}))
        .unwrap()
}
#[test]
fn operative_missions_json_native_state_busy_refusal_receipt_replay_and_recall() {
    let mut w = fixture();
    let mut rt = Runtime::default();
    let invalid =
        request(&rt, "invalid", json!({"kind":"operative_mission_assign","slot":0,"mission":"control_trade","target":"BBB","state":1}));
    let before = crate::testkit::world_bytes(&w);
    assert!(rt.execute(&mut w, 0, &invalid).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let assign =
        request(&rt, "assign", json!({"kind":"operative_mission_assign","slot":0,"mission":"control_trade","target":"BBB","state":913}));
    let receipt = rt.execute(&mut w, 0, &assign).unwrap();
    let rows = crate::player::query(&w, 0, rt.revision, &Query { topic: "operative_missions".into(), ..Default::default() }, None).unwrap();
    assert_eq!(rows["items"][0]["state"], 913);
    assert_eq!(rows["items"][0]["mission"], "control_trade");
    let busy = request(&rt, "busy", json!({"kind":"operative_mission_assign","slot":0,"mission":"counter_intelligence"}));
    let before = crate::testkit::world_bytes(&w);
    assert!(rt.execute(&mut w, 0, &busy).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let dir = std::path::Path::new("target/validation/parallel-projects/tmp");
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("json-mission-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    let before = crate::testkit::world_bytes(&loaded);
    let mut resumed = Runtime::from_world(&loaded);
    assert_eq!(resumed.execute(&mut loaded, 0, &assign).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    let recall = request(&resumed, "recall", json!({"kind":"operative_mission_recall","slot":0}));
    resumed.execute(&mut loaded, 0, &recall).unwrap();
    let rows =
        crate::player::query(&loaded, 0, resumed.revision, &Query { topic: "operative_missions".into(), ..Default::default() }, None)
            .unwrap();
    assert_eq!(rows["total"], 0);
    let choices = crate::player::query(
        &loaded,
        0,
        resumed.revision,
        &Query { topic: "operative_mission_choices".into(), target: Some(1), available_only: true, ..Default::default() },
        None,
    )
    .unwrap();
    assert!(choices["items"].as_array().unwrap().iter().any(|r| r["mission"] == "control_trade"));
    assert!(choices["items"].as_array().unwrap().iter().all(|r| r["available"] == true));
}
