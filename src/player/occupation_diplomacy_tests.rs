//! Player-facing occupation/diplomacy admission, readback and checkpoint flows.
use super::*;
use crate::sim::CountryId;
use crate::sim::{WarMode, diplo};
use std::sync::Arc;

fn fixture() -> World {
    let data = crate::testkit::grid_data(18, 6, &["GER", "POL", "FRA"], 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    w.alive.fill(true);
    w.session.human_country = Some(0);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.training_state.recruit_manual.fill(true);
    w
}

fn request(rt: &Runtime, id: &str, action: Action) -> ActionRequest {
    ActionRequest { command_id: id.into(), player_revision: rt.revision, action }
}

fn rows(w: &World, topic: &str) -> Vec<Value> {
    query(w, 0, w.session.player_command_journal.revision, &Query { topic: topic.into(), ..Default::default() }, None).unwrap()["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn refuse(w: &mut World, rt: &mut Runtime, id: &str, action: Action, reason: &str) {
    let before = crate::testkit::world_bytes(w);
    let revision = rt.revision;
    let req = request(rt, id, action);
    assert!(rt.execute(w, 0, &req).unwrap_err().contains(reason));
    assert_eq!(rt.revision, revision);
    assert_eq!(crate::testkit::world_bytes(w), before);
}

#[test]
fn occupation_diplomacy_player_treaty_reasons_and_exact_expiry_match_core() {
    let mut w = fixture();
    let mut rt = Runtime::default();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, None, 0).unwrap();
    crate::sim::peace::lifecycle::add_truce(&mut w, 0, 1, 5);
    let pol = rows(&w, "diplomacy").into_iter().find(|r| r["country"] == "POL").unwrap();
    assert_eq!(pol["can_declare_war"], false);
    assert_eq!(pol["truce_until_day"], 5);
    assert!(pol["declare_reason"].as_str().unwrap().contains("truce"));
    refuse(&mut w, &mut rt, "truce", Action::DiplomacyDeclareWar { target: "POL".into() }, "truce");
    w.day = 5;
    assert!(aoww_core::sim::non_aggression::sign_non_aggression(&mut w, 0, 1));
    refuse(&mut w, &mut rt, "pact", Action::DiplomacyDeclareWar { target: "POL".into() }, "non-aggression");
    let until = aoww_core::diplomacy::non_aggression_until(&w, 0, 1).unwrap();
    w.day = until;
    assert!(aoww_core::country_ai::diplomacy_war::war_declaration_check(&w, CountryId(0), 1).is_ok());
    let req = request(&rt, "declare", Action::DiplomacyDeclareWar { target: "POL".into() });
    let receipt = rt.execute(&mut w, 0, &req).unwrap();
    assert!(w.wars.at_war(0, 1));
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(rt.execute(&mut w, 0, &req).unwrap(), receipt);
    });
}

#[test]
fn occupation_diplomacy_player_call_ally_checks_the_paying_country_and_replays_once() {
    let mut w = fixture();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, None, 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 })],
    );
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    crate::sim::peace::lifecycle::add_truce(&mut w, 2, 1, 100);
    let cost = (w.st.defines.truce_break_cost_pp as f64 * 100.0).ceil() as i32;
    w.politics.political_power[0] = cost;
    w.politics.political_power[2] = cost - 1;
    let mut rt = Runtime::default();
    refuse(
        &mut w,
        &mut rt,
        "cannot-pay",
        Action::DiplomacyCallAlly { ally: "FRA".into(), enemy: "POL".into() },
        "ally has insufficient political power",
    );
    assert!(crate::query::government::call_ally_command(&crate::query::RULES, &w, 0, 2).is_none());
    let ally = rows(&w, "diplomacy").into_iter().find(|r| r["country"] == "FRA").unwrap();
    assert_eq!(ally["call_to_arms"][0]["available"], false);
    w.politics.political_power[2] = cost;
    assert!(aoww_core::sim::non_aggression::sign_non_aggression(&mut w, 2, 1));
    w.politics.war_support[2] = 500;
    let expected = (500.0 * (1.0 - w.st.defines.joining_nap_war_penalty as f64)).round() as i32;
    assert!(crate::query::government::call_ally_command(&crate::query::RULES, &w, 0, 2).is_some());
    let req = request(&rt, "call", Action::DiplomacyCallAlly { ally: "FRA".into(), enemy: "POL".into() });
    let receipt = rt.execute(&mut w, 0, &req).unwrap();
    assert!(w.wars.at_war(2, 1));
    assert_eq!(w.politics.political_power[2], 0);
    assert_eq!(w.politics.political_power[0], cost);
    assert_eq!(w.politics.war_support[2], expected);
    assert!(aoww_core::diplomacy::non_aggression_until(&w, 2, 1).is_none());
    crate::testkit::assert_world_unchanged!(w, assert_eq!(rt.execute(&mut w, 0, &req).unwrap(), receipt));
}

#[test]
fn occupation_diplomacy_player_date_exhaustion_is_a_refusal_not_a_success() {
    let mut w = fixture();
    w.politics.political_power[0] = i32::MAX;
    w.day = u32::MAX - 1;
    let mut rt = Runtime::default();
    assert_eq!(aoww_core::country_ai::diplomacy_war::diplo_status(&w, CountryId(0), 1) & diplo::CAN_JUSTIFY, 0);
    refuse(&mut w, &mut rt, "overflow", Action::DiplomacyJustify { target: "POL".into() }, "date exhausted");
    assert!(!aoww_core::diplomacy::can_request(&w, 0, 1, crate::diplomacy::RequestKind::WhitePeace));
    assert!(!aoww_core::diplomacy::can_request(&w, 0, 1, crate::diplomacy::RequestKind::NonAggression));
    assert_eq!(aoww_core::country_ai::diplomacy_war::diplo_status(&w, CountryId(0), u16::MAX), 0);
    assert!(aoww_core::country_ai::diplomacy_war::war_declaration_check(&w, CountryId(u16::MAX), 1).is_err());
}

#[test]
fn occupation_diplomacy_player_occupation_query_law_selection_and_checkpoint_readback() {
    let mut w = fixture();
    let dir = std::env::temp_dir().join(format!("occupation-flow-laws-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("laws.txt"),
        r#"
        baseline = { default_law = yes gui_order = 1 }
        scoped = { gui_order = 2 available = { FROM = { tag = POL } has_country_flag = occupation_permission } }
    "#,
    )
    .unwrap();
    let laws = crate::occupation_laws::load(&dir);
    std::fs::remove_file(dir.join("laws.txt")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    w.occupation.default_occupation_law.fill(laws.default);
    Arc::make_mut(&mut w.st).occupation_laws = Arc::new(laws);
    let state = (0..crate::testkit::state_count(&w)).find(|&s| crate::testkit::state_owner(&w, s) == 1).unwrap();
    let state_id = crate::testkit::state_id(&w, state);
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, None, 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 })],
    );
    for p in crate::testkit::state_provinces(&w, state).to_vec() {
        w.controller[p as usize] = aoww_types::CountryId(0);
    }
    let mut rt = Runtime::default();
    let first = rows(&w, "occupation");
    let pol = first.iter().find(|r| r["country"] == "POL").unwrap();
    assert_eq!(pol["states"][0]["state"], state_id);
    let law = pol["options"]["laws"].as_array().unwrap().iter().find(|r| r["id"] == "scoped").unwrap();
    assert_eq!(law["available"], false);
    let law_id = law["law"].as_u64().unwrap() as u16;
    refuse(&mut w, &mut rt, "law-refused", Action::OccupationLaw { target: Some("POL".into()), law: law_id }, "not currently available");
    w.script_vars.flags[0].insert("occupation_permission".into());
    let req = request(&rt, "law", Action::OccupationLaw { target: Some("POL".into()), law: law_id });
    let receipt = rt.execute(&mut w, 0, &req).unwrap();
    let after = rows(&w, "occupation");
    assert_eq!(after.iter().find(|r| r["country"] == "POL").unwrap()["law"], "scoped");
    let template = &after[0]["options"]["templates"][0];
    assert!(template["expected_template_id"].is_number());
    let path = crate::testkit::TempSave::new("occupation-player-flow");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(rows(&loaded, "occupation"), after);
    let mut restarted = Runtime::from_world(&loaded);
    crate::testkit::assert_world_unchanged!(loaded, assert_eq!(restarted.execute(&mut loaded, 0, &req).unwrap(), receipt));
    let view = crate::query::government::occupation_panel(&loaded, &crate::query::take_snapshot(&crate::query::RULES, &loaded), 0);
    assert_eq!(view.entries[0].law_key, "scoped");
}
