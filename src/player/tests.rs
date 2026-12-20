use super::*;
use crate::sim::WarMode;

fn fixture() -> Option<(World, u16)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
            Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }),
        ],
    );
    Some((w, owner))
}
fn request(runtime: &Runtime, id: &str, action: Action) -> ActionRequest {
    ActionRequest { command_id: id.into(), player_revision: runtime.revision, action }
}
#[test]
fn occupation_rules_player_protocol_rejects_unavailable_and_records_allowed_selection() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let dir = std::env::temp_dir().join(format!("aoww-player-occupation-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(
        dir.join("laws.txt"),
        r#"
        baseline = { default_law = yes }
        scoped = { visible = { tag = GER } available = { FROM = { tag = POL } has_country_flag = allow_occupation } }
    "#,
    )
    .unwrap();
    let catalog = crate::occupation_laws::load(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let selected = catalog.laws.iter().position(|law| law.id == "scoped").unwrap() as u16;
    w.occupation.default_occupation_law.fill(catalog.default);
    std::sync::Arc::make_mut(&mut w.st).occupation_laws = std::sync::Arc::new(catalog);
    w.session.human_country = Some(ger);
    let mut runtime = Runtime::from_world(&w);
    let action = || Action::OccupationLaw { target: Some("POL".into()), law: selected };
    let before = aoww_core::sim::world_day::checksum(&w);
    let refused = request(&runtime, "occupation-refused", action());
    assert_eq!(runtime.execute(&mut w, ger, &refused).unwrap_err(), "occupation law is not currently available");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.session.player_command_journal.receipts.is_empty());
    w.script_vars.flags[ger as usize].insert("allow_occupation".into());
    let allowed = request(&runtime, "occupation-accepted", action());
    let receipt = runtime.execute(&mut w, ger, &allowed).unwrap();
    assert_eq!(receipt["accepted"], true);
    assert_eq!(aoww_core::sim::occupation::occupation_law_for(&w, ger, pol), selected);
    let after = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(runtime.execute(&mut w, ger, &allowed).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), after, "receipt retry must not repeat the command");
    assert_eq!(w.session.player_command_journal.receipts.len(), 1);
}

fn reject_unchanged(w: &mut World, owner: u16, runtime: &mut Runtime, action: Action) {
    let before = (
        aoww_core::sim::world_day::checksum(w),
        observe(w, owner, runtime.revision, None).unwrap(),
        w.production.production_lines[owner as usize].clone(),
    );
    let revision = runtime.revision;
    assert!(runtime.execute(w, owner, &request(runtime, &format!("reject-{}", runtime.cache.len()), action)).is_err());
    assert_eq!(runtime.revision, revision);
    assert_eq!(aoww_core::sim::world_day::checksum(w), before.0);
    assert_eq!(observe(w, owner, runtime.revision, None).unwrap(), before.1);
    assert_eq!(w.production.production_lines[owner as usize], before.2);
}

#[test]
fn strict_action_schema_rejects_extra_fields_unknown_kinds_and_integer_overflow() {
    for value in [
        json!({"kind":"advance","days":1,"country":"ENG"}),
        json!({"kind":"script","script":"add_political_power=100"}),
        json!({"kind":"research_start","slot":256,"technology":"x"}),
        json!({"kind":"advance","days":-1}),
    ] {
        assert!(serde_json::from_value::<Action>(value).is_err());
    }
    assert!(serde_json::from_value::<Query>(json!({"topic":"research","flags":true})).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn player_queries_are_read_only_bounded_and_do_not_expose_hidden_world() {
    let Some((w, owner)) = fixture() else { return };
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let view = observe(&w, owner, 17, None).unwrap();
    assert_eq!(view["country"], "GER");
    assert_eq!(view["scope"], "player");
    for field in ["state", "flags", "countries", "pending_events", "checksum", "divisions"] {
        assert!(view.get(field).is_none());
    }
    let q = Query { topic: "research".into(), limit: Some(2), ..Default::default() };
    let one = query(&w, owner, 17, &q, None).unwrap();
    let two = query(&w, owner, 17, &Query { offset: 2, ..q }, None).unwrap();
    assert_eq!(one["items"].as_array().unwrap().len(), 2);
    assert_ne!(one["items"][0]["id"], two["items"][0]["id"]);
    assert_eq!(one["next_offset"], 2);
    for topic in ["focus", "production", "events"] {
        query(&w, owner, 17, &Query { topic: topic.into(), ..Default::default() }, None).unwrap();
    }
    for q in [
        Query { topic: "flags".into(), ..Default::default() },
        Query { topic: "research".into(), limit: Some(101), ..Default::default() },
        Query { topic: "research".into(), search: "字".repeat(129), ..Default::default() },
    ] {
        assert!(query(&w, owner, 17, &q, None).is_err());
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn research_validates_empty_slot_and_known_eligibility_before_mutation() {
    let Some((mut w, owner)) = fixture() else { return };
    let mut rt = Runtime::default();
    let tech = query(&w, owner, 0, &Query { topic: "research".into(), available_only: true, ..Default::default() }, None).unwrap()["items"]
        [0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    reject_unchanged(&mut w, owner, &mut rt, Action::ResearchStart { slot: 255, technology: tech.clone() });
    reject_unchanged(&mut w, owner, &mut rt, Action::ResearchStart { slot: 0, technology: "no_such_tech".into() });
    let req = request(&rt, "research", Action::ResearchStart { slot: 0, technology: tech.clone() });
    assert_eq!(rt.execute(&mut w, owner, &req).unwrap()["accepted"], true);
    assert_eq!(observe(&w, owner, rt.revision, None).unwrap()["research"][0]["technology"], tech);
    reject_unchanged(&mut w, owner, &mut rt, Action::ResearchStart { slot: 0, technology: tech.clone() });
    reject_unchanged(&mut w, owner, &mut rt, Action::ResearchStart { slot: 1, technology: tech });
    let req = request(&rt, "cancel", Action::ResearchCancel { slot: 0 });
    rt.execute(&mut w, owner, &req).unwrap();
    reject_unchanged(&mut w, owner, &mut rt, Action::ResearchCancel { slot: 0 });
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn focus_requires_own_eligible_focus_and_explicit_cancel() {
    let Some((mut w, owner)) = fixture() else { return };
    let mut rt = Runtime::default();
    reject_unchanged(&mut w, owner, &mut rt, Action::FocusStart { focus: "foreign_or_missing_focus".into() });
    reject_unchanged(&mut w, owner, &mut rt, Action::FocusCancel);
    let rows = query(&w, owner, 0, &Query { topic: "focus".into(), available_only: true, ..Default::default() }, None).unwrap();
    let focus = rows["items"][0]["id"].as_str().expect("GER has an eligible opening focus").to_owned();
    let req = request(&rt, "focus", Action::FocusStart { focus: focus.clone() });
    rt.execute(&mut w, owner, &req).unwrap();
    reject_unchanged(&mut w, owner, &mut rt, Action::FocusStart { focus });
    assert_eq!(
        query(&w, owner, rt.revision, &Query { topic: "focus".into(), available_only: true, ..Default::default() }, None).unwrap()["total"],
        0
    );
    let req = request(&rt, "focus-cancel", Action::FocusCancel);
    rt.execute(&mut w, owner, &req).unwrap();
    assert!(w.focus.current[owner as usize].is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn production_rejects_overallocation_and_foreign_lines_without_partial_changes() {
    let Some((mut w, owner)) = fixture() else { return };
    let mut rt = Runtime::default();
    let id = w.production.production_lines[owner as usize][0].id;
    reject_unchanged(&mut w, owner, &mut rt, Action::ProductionSet { line_id: id, factories: u32::MAX });
    reject_unchanged(&mut w, owner, &mut rt, Action::ProductionAdd { equipment: "infantry_equipment".into(), factories: u32::MAX });
    reject_unchanged(&mut w, owner, &mut rt, Action::ProductionSet { line_id: u32::MAX, factories: 1 });
    reject_unchanged(&mut w, owner, &mut rt, Action::ProductionRemove { line_id: u32::MAX });
    reject_unchanged(&mut w, owner, &mut rt, Action::ProductionAdd { equipment: "imaginary_equipment".into(), factories: 0 });
    let req = request(&rt, "zero", Action::ProductionSet { line_id: id, factories: 0 });
    rt.execute(&mut w, owner, &req).unwrap();
    assert_eq!(w.production.production_lines[owner as usize][0].factories, 0);
    let req = request(&rt, "remove", Action::ProductionRemove { line_id: id });
    rt.execute(&mut w, owner, &req).unwrap();
    assert!(!w.production.production_lines[owner as usize].iter().any(|l| l.id == id));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn native_exact_retry_returns_original_receipt_and_changed_arguments_are_rejected() {
    let Some((mut w, owner)) = fixture() else { return };
    let mut rt = Runtime::default();
    let req = request(&rt, "advance", Action::Advance { days: 1 });
    let first = rt.execute(&mut w, owner, &req).unwrap();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(rt.execute(&mut w, owner, &req).unwrap(), first);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(w.day, 1);
    assert_eq!(rt.revision, 1);
    let changed = ActionRequest { action: Action::Advance { days: 2 }, ..req.clone() };
    assert!(rt.execute(&mut w, owner, &changed).unwrap_err().contains("reused"));
    let stale = ActionRequest { command_id: "stale".into(), ..req };
    assert!(rt.execute(&mut w, owner, &stale).unwrap_err().contains("stale"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(rt.revision, 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn game_over_is_observable_but_actor_switch_and_actions_are_rejected() {
    let Some((mut w, owner)) = fixture() else { return };
    let mut rt = Runtime::default();
    w.session.human_country = None;
    reject_unchanged(&mut w, owner, &mut rt, Action::Advance { days: 1 });
    w.session.human_country = Some(owner);
    w.alive[owner as usize] = false;
    assert_eq!(observe(&w, owner, 0, None).unwrap()["alive"], false);
    reject_unchanged(&mut w, owner, &mut rt, Action::Advance { days: 1 });
    assert!(observe(&w, u16::MAX, 0, None).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn delivered_events_block_time_and_validate_event_identity_and_options() {
    let Some((mut w, owner)) = fixture() else { return };
    let event_index = w.st.events.events.iter().position(|e| e.id == "britain.1").expect("vanilla event");
    w.event_queue.player_events[owner as usize].push_back((event_index as u32, owner));
    let mut rt = Runtime::default();
    let before = aoww_core::sim::world_day::checksum(&w);
    let delivered = query(&w, owner, 0, &Query { topic: "events".into(), ..Default::default() }, None).unwrap();
    assert_eq!(delivered["total"], 1);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    reject_unchanged(&mut w, owner, &mut rt, Action::EventChoose { event: "not_active".into(), option: 0 });
    reject_unchanged(&mut w, owner, &mut rt, Action::EventChoose { event: "britain.1".into(), option: u16::MAX });
    let req = request(&rt, "blocked", Action::Advance { days: 7 });
    let result = rt.execute(&mut w, owner, &req).unwrap();
    assert_eq!(result["advanced"], 0);
    assert_eq!(result["blocked_on_event"], true);
    assert_eq!(w.day, 0);
    let option = delivered["items"][0]["options"][0]["option"].as_u64().unwrap() as u16;
    let req = request(&rt, "event", Action::EventChoose { event: "britain.1".into(), option });
    rt.execute(&mut w, owner, &req).unwrap();
    assert!(w.event_queue.player_events[owner as usize].is_empty());
}

#[cfg(test)]
mod intelligence_coordination_receipt_tests {
    use super::super::{ActionRequest, Runtime};
    use crate::sim::CountryId;
    use crate::sim::{Command, World};

    fn fixture() -> World {
        crate::testkit::intelligence_coordination_world()
    }
    fn roundtrip(w: &World) -> World {
        let path = crate::testkit::TempSave::new("player-intel-coordination");
        aoww_core::sim::save_state::save_to(w, &path).expect("complete current-format Header/save");
        let bytes = std::fs::read(&path).unwrap();
        // Fresh public test-support fixture: App must not mutate Core-private
        // intelligence_coordination fields or recompile Core source locally.
        let mut loaded = fixture();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).expect("full Header/load validation");
        aoww_core::sim::save_state::save_to(&loaded, &path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
        assert_eq!(crate::testkit::world_bytes(&loaded), crate::testkit::world_bytes(w));
        loaded
    }
    #[test]
    fn completed_player_receipts_cannot_regrant_consumed_consent_or_office_after_script_and_full_load() {
        let mut w = fixture();
        let mut runtime = Runtime::default();
        let mut receipts = Vec::new();
        for (owner, id, value) in [
            (0, "appoint", serde_json::json!({"kind":"spymaster_set","country":w.st.tags[1]})),
            (1, "share", serde_json::json!({"kind":"plan_sharing_set","enabled":true})),
        ] {
            // Runtime accepts new requests only for the active human actor.
            // Switch via the real World command route before each actual request.
            let _ = aoww_core::sim::world_commands::apply_commands(
                &mut w,
                &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: crate::sim::CountryId(owner) })],
            );
            let request =
                ActionRequest { command_id: id.into(), player_revision: runtime.revision, action: serde_json::from_value(value).unwrap() };
            let receipt = runtime.execute(&mut w, owner, &request).unwrap();
            receipts.push((owner, request, receipt));
        }
        crate::testkit::intelligence_coordination_same_script_rejoin(&mut w, 1);
        w = roundtrip(&w);
        let before = crate::testkit::world_bytes(&w);
        let mut restarted = Runtime::from_world(&w);
        for (owner, request, receipt) in receipts {
            assert_eq!(restarted.execute(&mut w, owner, &request).unwrap(), receipt);
        }
        assert_eq!(crate::testkit::world_bytes(&w), before);
        assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
        assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
        assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    }
}
