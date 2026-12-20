use super::super::{ActionRequest, Runtime};
use super::*;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native operative player events")]
fn operative_event_player_json_query_command_and_receipt_replay() {
    let (mut w, _) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native JSON operative events require data");
    let owner = w.st.tag_lookup["ENG"];
    let captor = w.st.tag_lookup["GER"];
    for country in [owner, captor] {
        w.people.agency[country as usize] = Some(crate::sim::Agency { created: true, ..Default::default() });
    }
    w.session.human_country = Some(captor);
    let (root, _) = crate::pdx::parse(
        "create_operative_leader = { name = Alice gender = female traits = { operative_tough } bypass_recruitment = yes }",
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&root, &Default::default()), owner);
    assert!(aoww_core::sim::operative_events::operative_event_test_capture(&mut w, CountryId(owner), 0, captor));
    aoww_core::sim::operative_events::operative_event_test_settle(&mut w, 24);
    let before = aoww_core::sim::world_day::checksum(&w);
    let rows = query(&w, captor, &Query { topic: "operative_events".into(), ..Default::default() }, None).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(rows[0]["event_id"], "lar_operative_event.6");
    assert_eq!(rows[0]["actor_name"], "Alice");
    let dispatch_id = rows[0]["dispatch_id"].as_u64().unwrap();
    let action: Action = serde_json::from_value(json!({"kind":"operative_event_choice","dispatch_id":dispatch_id,"option":0})).unwrap();
    let mut runtime = Runtime::default();
    let request = ActionRequest { command_id: "operative-choice".into(), player_revision: runtime.revision, action };
    let receipt = runtime.execute(&mut w, captor, &request).unwrap();
    assert!(!crate::query::operative_events::has_pending(&w, captor));
    let done = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(runtime.execute(&mut w, captor, &request).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), done);
}
