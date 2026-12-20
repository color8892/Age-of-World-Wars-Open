//! Deferred player JSON network-action validation and private projection fixtures.
use super::*;
use crate::sim::CountryId;
use std::sync::Arc;
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 10);
    for state in &mut data.states {
        state.victory_points[0].1 = 15;
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 3, 0)), &data, crate::sim::WarMode::None, 1.0);
    w.people.agency[0] = Some(crate::sim::Agency {
        created: true,
        operatives: vec![crate::sim::Operative { slot: 0, ready: true, ..Default::default() }],
        ..Default::default()
    });
    w
}
#[test]
fn json_network_action_uses_original_state_ids_and_rejects_missing_or_invalid_anchors_atomically() {
    let mut w = fixture();
    let anchor = crate::query::government::intelligence_network_view(&w, 0, 1).unwrap().anchors.into_iter().find(|a| a.eligible).unwrap();
    let action: Action =
        serde_json::from_value(json!({"kind":"intel_network_assign","target":"BBB","state":anchor.id,"operatives":[0]})).unwrap();
    let cmd = plan(&w, 0, &action).unwrap();
    assert!(
        matches!(&cmd,Command::Intelligence(crate::sim::IntelligenceCommand::AssignOperativesAt {owner: CountryId(0),target:1,state,..}) if *state==anchor.state)
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    let bad = Action::IntelNetworkAssign { target: "BBB".into(), state: u32::MAX, operatives: vec![0] };
    assert!(plan(&w, 0, &bad).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(serde_json::from_value::<Action>(json!({"kind":"intel_network_assign","target":"BBB","operatives":[0]})).is_err());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    let row = query(&w, 0, "intel_networks").into_iter().find(|r| r["target"] == "BBB").unwrap();
    assert!(row["anchors"].as_array().unwrap().iter().any(|a| a["state"] == anchor.id && a["operative_slots"] == json!([0])));
    let cmd = plan(&w, 0, &Action::IntelNetworkRecall { target: "BBB".into() }).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    assert!(crate::query::government::intelligence_network_view(&w, 0, 1).unwrap().anchors.iter().all(|a| a.slots.is_empty()));
}
#[test]
fn player_network_json_never_exposes_or_recalls_another_countrys_agents() {
    let mut w = fixture();
    let anchor = crate::query::government::intelligence_network_view(&w, 0, 1).unwrap().anchors.into_iter().find(|a| a.eligible).unwrap();
    w.people.agency[2] = Some(crate::sim::Agency {
        created: true,
        operatives: vec![crate::sim::Operative { slot: 7, ready: true, ..Default::default() }],
        ..Default::default()
    });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(2),
            target: 1,
            state: anchor.state,
            operatives: vec![7],
        })],
    );
    let rows = query(&w, 0, "intel_networks");
    for row in rows {
        for a in row["anchors"].as_array().unwrap() {
            assert!(a["operative_slots"].as_array().unwrap().is_empty());
        }
    }
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(plan(&w, 0, &Action::IntelNetworkRecall { target: "BBB".into() }).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(query(&w, 0, "intel_tokens").is_empty());
    assert!(w.people.agency[2].as_ref().unwrap().operations.iter().any(|op| op.operatives.contains(&7)));
}
