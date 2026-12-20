//! Complete isolated-declaration observations; absent provenance remains Unknown.
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::testkit::steps::record_war_goal_origin;

use aoww_core::testkit::strict_script as script;
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader.fill(None);
    w.diplomacy.guarantees.iter_mut().for_each(|v| v.clear());
    w.session.human_country = Some(0);
    Arc::make_mut(&mut w.st).wargoal_types =
        Arc::new(vec![aoww_core::game_data::WargoalType { id: "take_state".into(), expire_days: None }]);
    w
}
fn assert_negative(w: &World) {
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(1), 0, None), Some(false));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(1), 0, Some("independence_wargoal")), Some(false));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(1), 0, Some("arbitrary_native_type")), Some(false));
}
fn assert_unknown(w: &World) {
    assert!(w.wars.at_war(0, 1));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(1), 0, None), None);
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(1), 0, Some("independence_wargoal")), None);
}
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::PeaceAction;
use aoww_core::sim::PeaceParticipant;
use aoww_core::sim::PeacePending;
use aoww_core::sim::WarMode;
use aoww_core::testkit::diplomacy::declare_war_with_type;
use aoww_core::testkit::encode_world_with_header as encode;
use aoww_core::testkit::steps::declare_war;
use aoww_sim_politics::peace::PEACE_DAYS;
use std::sync::Arc;
fn decode(w: &World, bytes: Vec<u8>) -> World {
    let mut loaded = w.clone();
    aoww_core::testkit::decode_world(&mut loaded, bytes).unwrap();
    loaded
}

#[test]
fn isolated_defender_typed_and_script_declarations_publish_false_before_on_war_callbacks() {
    for scripted in [false, true] {
        let mut w = fixture();
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
            "on_war_relation_added".into(),
            aoww_core::on_actions::OnActionDef {
                effects: vec![script(
                    r#"
                FROM = { if = { limit = {
                    NOT = { has_war_with_wargoal_against = ROOT }
                    NOT = { has_war_with_wargoal_against = { target = ROOT type = independence_wargoal } }
                } add_to_variable = { observed_no_goal = 1 } } }
            "#,
                )],
                ..Default::default()
            },
        );
        assert!(!w.wars.any(0) && !w.wars.any(1));
        if scripted {
            aoww_core::script::effect_dispatch::run_effects(&mut w, &script("declare_war_on = { target = BBB type = take_state }"), 0);
        } else {
            declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
        }
        assert_negative(&w);
        assert_eq!(w.script_vars.country_vars[1].get("observed_no_goal"), Some(&1.0));
        assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("take_state")), Some(true));
    }
}

#[test]
fn isolated_defender_actual_player_typed_goal_is_consumed_without_fabricating_reverse_type() {
    let mut w = fixture();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 10).unwrap();
    assert_ne!(aoww_core::country_ai::diplomacy_war::diplo_status(&w, CountryId(0), 1) & aoww_core::sim::diplo::CAN_DECLARE, 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 })],
    );
    assert_negative(&w);
    assert!(!w.statecraft.war_goals.wargoals[0].contains(&1));
    assert_eq!(w.war.war_goal_origins.len(), 1, "negative observation is not a fabricated reverse origin");
}

#[test]
fn isolated_defender_raw_untyped_and_already_fighting_declarations_remain_unknown() {
    for mode in 0..3 {
        let mut w = fixture();
        match mode {
            0 => w.wars.declare(0, 1),
            1 => declare_war(&mut w, CountryId(0), CountryId(1)),
            _ => {
                w.wars.declare(0, 2);
                declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
            }
        }
        assert_unknown(&w);
    }
}

#[test]
fn isolated_defender_raw_changes_invalidate_permanently_but_redundant_declaration_preserves_context() {
    for mode in 0..4 {
        let mut w = fixture();
        declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
        assert_negative(&w);
        match mode {
            0 => {
                w.wars.declare(1, 0);
                assert_negative(&w);
                continue;
            }
            1 => {
                w.wars.declare(0, 2);
                w.wars.end(0, 2);
            }
            2 => {
                w.wars.declare(1, 2);
                w.wars.end_all(2);
            }
            _ => {
                w.wars.end_all(0);
                w.wars.declare(0, 1);
            }
        }
        assert_unknown(&w);
        let loaded = decode(&w, encode(&w).unwrap());
        assert_unknown(&loaded);
    }
}

#[test]
fn isolated_defender_positive_reverse_evidence_supersedes_and_retires_negative_observation() {
    let mut w = fixture();
    declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
    assert_negative(&w);
    record_war_goal_origin(&mut w, CountryId(1), 0, vec!["independence_wargoal".into()], false).unwrap();
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(1), 0, None), Some(true));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(1), 0, Some("independence_wargoal")), Some(true));
    // Remove only the synthetic positive witness to observe that merging it
    // retired the earlier negative record, rather than merely masking it.
    w.war.war_goal_origins.retain(|r| !(r.owner == 1 && r.target == 0));
    assert_unknown(&w);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires full installed native country identities and peace modifier catalog")]
fn native_isolated_defender_full_catalog_quotes_demands_and_settles_without_reverse_annex_fiction() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native full World REQUIRED");
    let (a, b, c) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("FRA").unwrap());
    w.diplomacy.factions.leader.fill(None);
    w.diplomacy.guarantees.iter_mut().for_each(|v| v.clear());
    w.diplomacy.subjects.overlord[a as usize] = None;
    w.diplomacy.subjects.overlord[b as usize] = None;
    assert!(!w.wars.any(a) && !w.wars.any(b));
    declare_war_with_type(&mut w, CountryId(a), CountryId(b), Some("take_state"));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(b), a, Some("independence_wargoal")), Some(false));
    assert!(!w.war.war_goal_origins.iter().any(|r| r.owner == b && r.target == a));
    assert!(w.st.peace_rules.cost_modifiers.contains_key("war_of_independence_crushed"));
    let state = w
        .state_owner
        .iter()
        .enumerate()
        .filter(|&(_, owner)| *owner == b)
        .max_by_key(|&(s, _)| w.buildings.state_civ[s] + w.buildings.state_mil[s])
        .unwrap()
        .0 as u32;
    for &p in &w.st.states[state as usize].provinces {
        w.controller[p as usize] = aoww_types::CountryId(a);
    }
    // An explicit test conference budget isolates the native quote/consumer;
    // it is not a claim that a native war grants this score amount.
    w.war.peace_pending.push(PeacePending {
        defeated: b,
        defeated_countries: vec![b],
        winner: a,
        deadline: w.day.checked_add(PEACE_DAYS).unwrap(),
        states: vec![state],
        limited_pairs: Some(vec![(a.min(b), a.max(b))]),
        limited_contexts: vec![(
            a.min(b),
            a.max(b),
            aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, a, b).unwrap().unwrap_or(0),
        )],
        participants: vec![PeaceParticipant { country: a, allocation: 1_000_000.0, granted: 1_000_000.0, ..Default::default() }],
        ..Default::default()
    });
    let cost = aoww_core::sim::peace::peace_cost(&w, b, a, state, a, PeaceAction::Take)
        .expect("full native catalog must resolve the ordinary isolated declaration");
    assert!(cost.is_finite() && cost > 0.0 && cost < 1_000_000.0);
    let mut ambiguous = w.clone();
    ambiguous.wars.declare(a, c);
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&ambiguous, CountryId(b), a, Some("independence_wargoal")), None);
    assert_eq!(aoww_core::sim::peace::peace_cost(&ambiguous, b, a, state, a, PeaceAction::Take), None);
    let before = aoww_core::testkit::world_bytes(&ambiguous);
    let checksum = aoww_core::sim::world_day::checksum(&ambiguous);
    assert!(aoww_core::sim::peace::peace_demand(&mut ambiguous, b, a, state, a, PeaceAction::Take).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&ambiguous), checksum);
    assert_eq!(aoww_core::testkit::world_bytes(&ambiguous), before);
    drop(ambiguous);
    aoww_core::sim::peace::peace_demand(&mut w, b, a, state, a, PeaceAction::Take).unwrap();
    assert!((w.war.peace_pending[0].participants[0].spent - cost).abs() < 1e-6);
    assert_eq!(w.state_owner[state as usize], b);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(a), defeated: b }),
            Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(a), defeated: b }),
        ],
    );
    assert!(w.war.peace_pending.is_empty());
    assert_eq!(w.state_owner[state as usize], a);
    assert!(!w.wars.at_war(a, b));
}
