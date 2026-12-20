use super::*;

fn run(w: &mut World, rt: &mut Runtime, id: &str, action: Action) -> (ActionRequest, Value) {
    let req = ActionRequest { command_id: id.into(), player_revision: rt.revision, action };
    let value = rt.execute(w, 0, &req).unwrap();
    (req, value)
}

#[test]
fn gameplay_four_player_aircraft_conversion_options_action_and_checkpoint_replay() {
    let (mut w, source, target, _) = crate::testkit::aircraft_conversion_world();
    let mut rt = Runtime::default();
    let line = w.production.next_line_id;
    run(&mut w, &mut rt, "add-air", Action::ProductionDesignAdd { design: target, factories: 0 });
    let options = crate::query::economy_ui::production_conversion_options(&crate::query::RULES, &w, 0, line);
    assert!(options.iter().any(|o| o.source == source && o.stock == 10 && o.ic_cost > 0));
    let (req, receipt) = run(&mut w, &mut rt, "bind-air", Action::ProductionConversion { line_id: line, source: Some(source) });
    let q = Query { topic: "production_conversions".into(), ..Default::default() };
    let selected = query(&w, 0, rt.revision, &q, None).unwrap();
    assert!(selected["items"].as_array().unwrap().iter().any(|r| r["line_id"] == line && r["source"] == source && r["selected"] == true));
    let path = crate::testkit::TempSave::new("player-air-conversion");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    aoww_core::assert_world_unchanged!(restored, {
        assert_eq!(restarted.execute(&mut restored, 0, &req).unwrap(), receipt);
    });
    assert_eq!(query(&restored, 0, restarted.revision, &q, None).unwrap(), selected);
    run(&mut restored, &mut restarted, "unbind-air", Action::ProductionConversion { line_id: line, source: None });
    assert_eq!(restored.pools.fighters[0], 10);
}

#[test]
fn gameplay_four_player_aircraft_conversion_invalid_owner_or_chassis_never_records_success() {
    let (mut w, source, target, _) = crate::testkit::aircraft_conversion_world();
    let mut rt = Runtime::default();
    let line = w.production.next_line_id;
    run(&mut w, &mut rt, "add-air", Action::ProductionDesignAdd { design: target, factories: 0 });
    for (i, line_id) in [line + 1000, u32::MAX].into_iter().enumerate() {
        let before = crate::testkit::world_bytes(&w);
        let rev = rt.revision;
        let req = ActionRequest {
            command_id: format!("bad-air-{i}"),
            player_revision: rev,
            action: Action::ProductionConversion { line_id, source: Some(source) },
        };
        assert!(rt.execute(&mut w, 0, &req).is_err());
        assert_eq!(rt.revision, rev);
        assert_eq!(crate::testkit::world_bytes(&w), before);
    }
}
