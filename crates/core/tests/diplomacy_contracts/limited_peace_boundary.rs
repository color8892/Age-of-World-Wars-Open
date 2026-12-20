//! Limited peace cannot erase a surviving third-country war or reuse its participants.
use aoww_core::sim::CountryId;
use aoww_core::testkit::diplomacy::finish_peace_conference;
use aoww_core::testkit::diplomacy::free_dynamic_country;
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::diplomacy::tick_civil_wars;
use aoww_core::testkit::transfer_fixture_state as transfer_state;
use std::sync::Arc;

use aoww_core::sim::World;
use aoww_core::sim::{NONE, PeaceBid, WarContribution, WarMode};
use aoww_core::testkit::diplomacy::check_capitulations;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["AAA", "BBB", "CCC", "D01"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader.fill(None);
    w.diplomacy.subjects.overlord.fill(None);
    w.war.peace_conference = true;
    w.wars.declare(0, 1);
    w.war.war_contribution.push(WarContribution { actor: 0, enemy: 1, score: 100.0 });
    w
}

#[test]
fn limited_peace_healthy_loser_keeps_armies_through_actual_capitulation_scan() {
    let mut w = world();
    let before: Vec<_> = w.divisions.iter().filter(|d| d.owner == 1).map(|d| (d.id, d.strength)).collect();
    assert!(!before.is_empty());
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED"), Ok(true));
    check_capitulations(&mut w);
    assert!(!w.war.peace_capitulated[1]);
    assert!(w.alive[1]);
    assert_eq!(before, w.divisions.iter().filter(|d| d.owner == 1).map(|d| (d.id, d.strength)).collect::<Vec<_>>());
    assert!(w.wars.at_war(0, 1));
    assert_eq!(w.war.peace_pending.len(), 1);
}

#[test]
fn limited_peace_settlement_keeps_third_country_occupation_and_other_war_credits() {
    let mut w = world();
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    for (actor, enemy) in [(1, 0), (1, 2), (2, 1)] {
        w.war.war_contribution.push(WarContribution { actor, enemy, score: 50.0 });
    }
    let s = w.state_owner.iter().rposition(|&c| c == 1).unwrap();
    for &p in &w.st.states[s].provinces {
        w.controller[p as usize] = aoww_types::CountryId(2);
    }
    let occupied = w.st.states[s].provinces.clone();
    let other = w.st.states.iter().enumerate().find(|(i, _)| w.state_owner[*i] == 1 && *i != s).unwrap().1.capital;
    w.war.war_capture_credit.extend([(0, 1, occupied[0]), (1, 2, other), (2, 1, other)]);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 1.0, "LIMITED", "LIMITED"), Ok(true));
    w.war.peace_capitulated[1] = true;
    w.war.peace_pending[0].bids.push(PeaceBid { bidder: 0, state: s as u32, recipient: 0, settled: true, ..Default::default() });
    finish_peace_conference(&mut w, 1);
    assert_eq!(w.state_owner[s], 0);
    assert!(occupied.iter().all(|&p| w.controller[p as usize] == 2));
    assert!(!w.wars.at_war(0, 1));
    assert!(w.wars.at_war(0, 2));
    assert!(w.wars.at_war(1, 2));
    assert!(w.war.peace_capitulated[1], "this limited treaty cannot clear a third-war capitulation");
    assert_eq!(w.war.war_contribution.iter().map(|r| (r.actor, r.enemy)).collect::<Vec<_>>(), [(1, 2), (2, 1)]);
    assert_eq!(w.war.war_capture_credit, [(1, 2, other), (2, 1, other)]);
    assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 2), Ok(true));
    assert!(occupied.iter().all(|&p| w.controller[p as usize] == 0), "later actual peace returns that surviving occupation");
}

#[test]
fn limited_peace_pending_secondary_dynamic_identity_is_not_recycled_until_settlement() {
    let mut w = world();
    w.countries.dynamic_original[3] = 0;
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[3] = Some(0);
    w.wars.declare(3, 1);
    w.war.war_contribution.push(WarContribution { actor: 3, enemy: 1, score: 20.0 });
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED_FACTION", "LIMITED"), Ok(true));
    let states: Vec<_> = w.state_owner.iter().enumerate().filter_map(|(s, &c)| (c == 3).then_some(s)).collect();
    for s in states {
        transfer_state(&mut w, s, 0);
    }
    w.divisions.retain(|d| d.owner != 3);
    w.alive[3] = false;
    assert!(aoww_core::testkit::diplomacy::peace_references_country(&w, 3));
    tick_civil_wars(&mut w);
    assert_eq!(w.countries.dynamic_original[3], 0);
    assert_ne!(free_dynamic_country(&w), Some(3));
    finish_peace_conference(&mut w, 1);
    tick_civil_wars(&mut w);
    assert_eq!(w.countries.dynamic_original[3], NONE);
    assert_eq!(free_dynamic_country(&w), Some(3));
}

#[test]
fn limited_peace_unknown_membership_and_date_overflow_reject_before_callbacks_or_mutation() {
    let mut original = world();
    let (tree, warnings) = aoww_core::pdx::parse("set_country_flag = invalid_transition_fired");
    assert!(warnings.is_empty());
    Arc::make_mut(&mut Arc::make_mut(&mut original.st).on_actions).actions.insert(
        "on_before_peace_conference_start".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![aoww_core::pdx::Script::from_block(&tree, &Default::default())],
            ..Default::default()
        },
    );
    {
        let mut w = original.clone();
        let before = aoww_core::testkit::world_bytes(&w);
        assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "UNKNOWN", "LIMITED").is_err());
        assert_eq!(before, aoww_core::testkit::world_bytes(&w));
        assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "UNKNOWN").is_err());
        assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    }
    let mut w = original.clone();
    w.diplomacy.subjects.overlord[2] = Some(0);
    w.diplomacy.subjects.overlord[0] = Some(2);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED").is_err());
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    let mut w = original;
    w.day = u32::MAX - 5;
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED").is_err());
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
}

#[test]
fn limited_peace_faction_mode_includes_the_live_single_level_overlord_family() {
    let mut w = world();
    assert!(set_subject_autonomy(&mut w, CountryId(0), CountryId(2), "autonomy_puppet", 0.4));
    w.wars.declare(2, 1);
    w.war.war_contribution.push(WarContribution { actor: 2, enemy: 1, score: 20.0 });
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "FACTION", "LIMITED"), Ok(true));
    assert_eq!(w.war.peace_pending[0].participants.iter().map(|p| p.country).collect::<Vec<_>>(), [0, 2]);
    assert_eq!(w.war.peace_pending[0].limited_pairs, Some(vec![(0, 1), (1, 2)]));
}

#[test]
fn limited_peace_before_callback_opening_another_main_pair_cannot_duplicate_defeated_key() {
    let mut w = world();
    w.wars.declare(2, 1);
    w.war.war_contribution.push(WarContribution { actor: 2, enemy: 1, score: 20.0 });
    let (tree, warnings) = aoww_core::pdx::parse(
        "CCC = { start_peace_conference = { tag = BBB score_factor = 0.2 winner_scope = LIMITED loser_scope = LIMITED } }",
    );
    assert!(warnings.is_empty());
    let effects = aoww_core::pdx::Script::from_block(&tree, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_before_peace_conference_start".into(),
        aoww_core::on_actions::OnActionDef { effects: vec![effects], ..Default::default() },
    );
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED"), Ok(false));
    assert_eq!(w.war.peace_pending.len(), 1);
    assert_eq!(w.war.peace_pending[0].winner, 2);
    assert_eq!(w.war.peace_pending[0].limited_pairs, Some(vec![(1, 2)]));
    assert!(w.wars.at_war(0, 1));
}

#[test]
fn limited_peace_before_callback_cannot_make_its_winner_another_pending_loser() {
    for factor in [0.0, 0.2] {
        let mut w = world();
        w.wars.declare(2, 0);
        w.war.war_contribution.push(WarContribution { actor: 2, enemy: 0, score: 20.0 });
        let (tree, warnings) = aoww_core::pdx::parse(
            "CCC = { start_peace_conference = { tag = AAA score_factor = 0.2 winner_scope = LIMITED loser_scope = LIMITED } }",
        );
        assert!(warnings.is_empty());
        let effects = aoww_core::pdx::Script::from_block(&tree, &Default::default());
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
            "on_before_peace_conference_start".into(),
            aoww_core::on_actions::OnActionDef { effects: vec![effects], ..Default::default() },
        );
        assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, factor, "LIMITED", "LIMITED"), Ok(false));
        assert_eq!(w.war.peace_pending.len(), 1);
        assert_eq!(w.war.peace_pending[0].winner, 2);
        assert_eq!(w.war.peace_pending[0].defeated, 0);
        assert_eq!(w.war.peace_pending[0].limited_pairs, Some(vec![(0, 2)]));
        assert!(w.wars.at_war(0, 1));
        assert!(w.diplomacy.truces.is_empty());
    }
}
