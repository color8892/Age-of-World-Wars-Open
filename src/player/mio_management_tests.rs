//! Player MIO JSON: privacy, pagination, revision, refusal and persisted exact retries.
use super::*;

#[test]
fn mio_management_json_query_is_owned_paginated_and_readonly() {
    let w = crate::testkit::mio_management_world();
    let before = crate::testkit::world_bytes(&w);
    let q = Query { topic: "mio_traits".into(), organization: Some("player_mio".into()), limit: Some(1), ..Default::default() };
    let row = query(&w, 0, 7, &q, None).unwrap();
    assert_eq!(row["player_revision"], 7);
    assert_eq!(row["items"][0]["token"], "root");
    let row = query(&w, 0, 7, &Query { offset: 1, ..q }, None).unwrap();
    assert_eq!(row["items"][0]["token"], "child");
    for topic in ["mio_traits", "mio_policies"] {
        assert!(query(&w, 0, 7, &Query { topic: topic.into(), ..Default::default() }, None).is_err());
        assert!(
            query(&w, 0, 7, &Query { topic: topic.into(), organization: Some("foreign_mio".into()), ..Default::default() }, None).is_err()
        );
    }
    let row = query(
        &w,
        0,
        7,
        &Query { topic: "mio_policies".into(), organization: Some("player_mio".into()), available_only: true, ..Default::default() },
        None,
    )
    .unwrap();
    assert_eq!(row["items"].as_array().unwrap().len(), 2);
    let loc = Loc { language: "l_english".into(), entries: Default::default() };
    let row =
        query(&w, 0, 7, &Query { topic: "mio_policies".into(), organization: Some("player_mio".into()), ..Default::default() }, Some(&loc))
            .unwrap();
    assert_eq!(row["items"][0]["name"], "Remove policy");
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn mio_management_json_policy_and_trait_reject_atomically_and_replay_after_save() {
    let mut w = crate::testkit::mio_management_world();
    let mut runtime = Runtime::from_world(&w);
    let before = crate::testkit::world_bytes(&w);
    for (n, action) in [
        Action::MioPolicy { organization: "foreign_mio".into(), policy: Some("first".into()) },
        Action::MioPolicy { organization: "player_mio".into(), policy: Some("hidden".into()) },
        Action::MioUnlockTrait { organization: "player_mio".into(), trait_token: "child".into() },
    ]
    .into_iter()
    .enumerate()
    {
        assert!(runtime.execute(&mut w, 0, &ActionRequest { command_id: format!("bad-mio-{n}"), player_revision: 0, action }).is_err());
        assert_eq!(crate::testkit::world_bytes(&w), before);
        assert_eq!(runtime.revision, 0);
    }
    let request = ActionRequest {
        command_id: "policy-first".into(),
        player_revision: 0,
        action: serde_json::from_value(json!({"kind":"mio_policy","organization":"player_mio","policy":"first"})).unwrap(),
    };
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    assert_eq!(w.politics.political_power[0], 4000);
    let before = crate::testkit::world_bytes(&w);
    let stale = ActionRequest {
        command_id: "stale-mio".into(),
        player_revision: 0,
        action: Action::MioUnlockTrait { organization: "player_mio".into(), trait_token: "root".into() },
    };
    assert!(runtime.execute(&mut w, 0, &stale).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let path = crate::testkit::TempSave::new("player-mio");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = crate::testkit::mio_management_world();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let before = crate::testkit::world_bytes(&loaded);
    let mut restarted = Runtime::from_world(&loaded);
    assert_eq!(restarted.execute(&mut loaded, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    assert!(
        restarted
            .execute(
                &mut loaded,
                0,
                &ActionRequest {
                    command_id: "cooldown".into(),
                    player_revision: 1,
                    action: Action::MioPolicy { organization: "player_mio".into(), policy: None }
                }
            )
            .is_err()
    );
    let trait_request = ActionRequest {
        command_id: "root".into(),
        player_revision: 1,
        action: Action::MioUnlockTrait { organization: "player_mio".into(), trait_token: "root".into() },
    };
    let receipt = restarted.execute(&mut loaded, 0, &trait_request).unwrap();
    assert_eq!(
        loaded.production.mio.mios[aoww_core::sim::mio::mio_of(&loaded, aoww_types::CountryId(0), "player_mio").unwrap() as usize].points,
        2
    );
    crate::testkit::assert_world_unchanged!(loaded, assert_eq!(restarted.execute(&mut loaded, 0, &trait_request).unwrap(), receipt));
}
