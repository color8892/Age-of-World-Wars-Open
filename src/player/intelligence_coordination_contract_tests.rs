use super::*;
use crate::player::{ActionRequest, Runtime};
fn run(w: &mut World, rt: &mut Runtime, owner: u16, id: &str, value: Value) -> (ActionRequest, Value) {
    // New requests must originate from the active human actor, including
    // allied consent/revocation requests in this multi-country scenario.
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) })],
    );
    let request = ActionRequest { command_id: id.into(), player_revision: rt.revision, action: serde_json::from_value(value).unwrap() };
    let receipt = rt.execute(w, owner, &request).expect("player action must apply");
    (request, receipt)
}
#[test]
fn json_actions_and_queries_have_real_effects_and_replay_receipts_do_not_double_charge() {
    let mut w = crate::testkit::intelligence_coordination_world();
    let mut rt = Runtime::default();
    let tag = w.st.tags[1].clone();
    let logos = aoww_core::sim::intelligence_coordination::agency_emblems(&w);
    let (request, receipt) = run(&mut w, &mut rt, 0, "office", json!({"kind":"spymaster_set","country":tag}));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), Some(1));
    let bytes = crate::testkit::world_bytes(&w);
    assert_eq!(rt.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&w), bytes);
    let path = crate::testkit::TempSave::new("coordination-player-receipt");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let saved = std::fs::read(&path).unwrap();
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    aoww_core::sim::save_state::save_to(&restored, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    let before = crate::testkit::world_bytes(&restored);
    let mut restarted = Runtime::from_world(&restored);
    assert_eq!(restarted.execute(&mut restored, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&restored), before);
    run(&mut w, &mut rt, 0, "emblem", json!({"kind":"agency_emblem_set","picture":logos[1]}));
    assert_eq!(aoww_core::sim::intelligence_coordination::agency_emblem(&w, CountryId(0)), Some(logos[1].as_str()));
    run(&mut w, &mut rt, 1, "consent", json!({"kind":"plan_sharing_set","enabled":true}));
    run(&mut w, &mut rt, 0, "display", json!({"kind":"allied_plans_visible","enabled":true}));
    let q = |topic: &str| Query { topic: topic.into(), ..Default::default() };
    let bytes = crate::testkit::world_bytes(&w);
    let offices = query(&w, 0, &q("intelligence_coordination"), None).unwrap();
    assert_eq!(offices[0]["spymaster"], 1);
    assert_eq!(offices[0]["show_allied_plans"], true);
    let plans = query(&w, 0, &q("allied_battle_plans"), None).unwrap();
    assert!(!plans.is_empty());
    assert!(plans.iter().all(|p| p["owner"] == 1 && p["read_only"] == true && p.get("divisions").is_none()));
    assert_eq!(crate::testkit::world_bytes(&w), bytes);
    run(&mut w, &mut rt, 1, "revoke", json!({"kind":"plan_sharing_set","enabled":false}));
    assert!(query(&w, 0, &q("allied_battle_plans"), None).unwrap().is_empty());
}
#[test]
fn foreign_office_and_unloaded_emblem_are_rejected_with_specific_errors_without_mutation() {
    let w = crate::testkit::intelligence_coordination_world();
    let bytes = crate::testkit::world_bytes(&w);
    let bad: Action = serde_json::from_value(json!({"kind":"spymaster_set","country":w.st.tags[0]})).unwrap();
    assert!(plan(&w, 1, &bad).unwrap_err().contains("faction leader"));
    let bad: Action = serde_json::from_value(json!({"kind":"agency_emblem_set","picture":"not-loaded"})).unwrap();
    assert!(plan(&w, 0, &bad).unwrap_err().contains("logo catalog"));
    assert_eq!(crate::testkit::world_bytes(&w), bytes);
}
