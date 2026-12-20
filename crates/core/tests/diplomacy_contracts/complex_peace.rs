//! Engine war-side identity, recursive families and actual treaty continuation.
use aoww_core::sim::World;
use aoww_core::sim::peace::war_coalitions::observed_war_coalition;
use aoww_core::testkit::diplomacy::finish_peace_conference;
use aoww_core::testkit::diplomacy::set_subject_autonomy;

#[test]
fn complex_peace_direct_redeclaration_cleans_old_generation_before_publish() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    let old = aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, 0, 1).unwrap().unwrap();
    // No command barrier intervenes: an effect can end and redeclare in one block.
    w.wars.end(0, 1);
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    assert!(aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, 0, 1).unwrap().unwrap() > old);
}

fn world() -> World {
    let data = aoww_core::testkit::grid_data(48, 3, &["AAA", "BBB", "CCC", "DDD", "EEE", "FFF", "GGG", "HHH"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(48, 3, 0)), &data, WarMode::None, 1.0);
    w.alive.fill(true);
    w.diplomacy.factions.leader.fill(None);
    w.diplomacy.subjects.overlord.fill(None);
    w.session.human_country = Some(0);
    w.war.peace_conference = false;
    let rules = &mut Arc::make_mut(&mut w.st).peace_rules;
    rules.values.insert("STATE_VALUE_BASE".into(), 1000.0);
    rules.values.insert("STATE_VALUE_BUILDING_SLOTS_MULT".into(), 0.0);
    rules.values.insert("STATE_VALUE_MANPOWER_FACTOR".into(), 0.0);
    rules.values.insert("PEACE_SCORE_SCALE_FACTOR".into(), 10.0);
    rules.distribution = vec![1.0, 0.0];
    w
}
use aoww_core::sim::{Command, CountryId, PeaceAction, PeaceBid, WarContribution, WarMode};
use aoww_core::testkit::diplomacy::call_ally;
use aoww_core::testkit::diplomacy::declare_war_relation;
use aoww_core::testkit::diplomacy::declare_war_with_type;
use aoww_core::testkit::strict_script as script;
use std::sync::Arc;
fn hook(w: &mut World, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_before_peace_conference_start".into(),
        aoww_core::on_actions::OnActionDef { effects: vec![script(text)], ..Default::default() },
    );
}
fn credit(w: &mut World, actor: u16, enemy: u16) {
    w.war.war_contribution.push(WarContribution { actor, enemy, score: 100.0 });
}
fn coalition() -> World {
    let mut w = world();
    for c in [0, 2, 4] {
        w.diplomacy.factions.leader[c] = Some(0);
    }
    for c in [1, 3] {
        w.diplomacy.factions.leader[c] = Some(1);
    }
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    for (caller, joiner, enemy) in [(0, 2, 1), (1, 3, 0), (0, 2, 3), (0, 4, 1), (0, 4, 3)] {
        aoww_core::country_ai::diplomacy_war::call_ally_check(&w, CountryId(caller), joiner, enemy).unwrap();
        call_ally(&mut w, CountryId(caller), joiner, enemy);
        assert!(w.wars.at_war(joiner, enemy));
    }
    for actor in [0, 2, 4] {
        for enemy in [1, 3] {
            credit(&mut w, actor, enemy);
        }
    }
    w
}
fn restore(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("complex-peace");
    let before = aoww_core::testkit::world_bytes(w);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(w), before);
    let mut restored = w.clone();
    restored.war.peace_pending.clear();
    restored.war.war_coalitions = Default::default();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&restored), before);
    restored
}
fn command(w: &mut World, command: Command) {
    aoww_core::sim::peace::peace_validate_command(w, &command).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(w, &[command]);
}

#[test]
fn complex_peace_all_keeps_independent_shared_country_and_triangle_wars() {
    let mut w = world();
    for (a, b) in [(0, 1), (2, 1), (0, 3), (1, 3)] {
        declare_war_relation(&mut w, CountryId(a), CountryId(b));
        credit(&mut w, a, b);
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("start_peace_conference = { tag = BBB score_factor = 0 winner_scope = ALL loser_scope = ALL }"),
        0,
    );
    assert!(!w.wars.at_war(0, 1));
    assert!(w.war.peace_pending.is_empty());
    for (a, b) in [(2, 1), (0, 3), (1, 3)] {
        assert!(w.wars.at_war(a, b));
        assert!(w.war.war_contribution.iter().any(|r| r.actor == a && r.enemy == b));
    }
    assert!(aoww_core::testkit::diplomacy::has_truce(&w, 0, 1));
    assert!(!aoww_core::testkit::diplomacy::has_truce(&w, 0, 3));
}

#[test]
fn complex_peace_all_raw_relations_do_not_invent_co_belligerents() {
    let mut w = world();
    for (a, b) in [(0, 1), (2, 1), (0, 3)] {
        w.wars.declare(a, b);
    }
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.0, "ALL", "ALL"), Ok(true));
    assert!(!w.wars.at_war(0, 1));
    assert!(w.wars.at_war(2, 1) && w.wars.at_war(0, 3));
}

#[test]
fn complex_peace_all_real_calls_and_player_treaty_survive_full_checkpoint() {
    let mut w = coalition();
    declare_war_relation(&mut w, CountryId(0), CountryId(5));
    credit(&mut w, 0, 5);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "ALL", "ALL"), Ok(true));
    assert_eq!(w.war.peace_pending[0].participants.iter().map(|p| p.country).collect::<Vec<_>>(), [0, 2, 4]);
    assert_eq!(w.war.peace_pending[0].defeated_countries, [1, 3]);
    assert_eq!(w.war.peace_pending[0].limited_pairs, Some(vec![(0, 1), (0, 3), (1, 2), (1, 4), (2, 3), (3, 4)]));
    let state = w.war.peace_pending[0].states.iter().copied().find(|&s| w.state_owner[s as usize] == 3).unwrap();
    command(
        &mut w,
        Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
            owner: CountryId(0),
            defeated: 1,
            state,
            recipient: 0,
            action: PeaceAction::Take,
        }),
    );
    for owner in [0, 2, 4] {
        command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(owner), defeated: 1 }));
    }
    assert!(w.war.peace_pending[0].bids.iter().any(|b| b.state == state && b.settled));
    let mut loaded = restore(&w);
    aoww_core::testkit::assert_world_unchanged!(
        loaded,
        assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut loaded, 0, 1, 0.5, "ALL", "ALL"), Ok(false))
    );
    for current in [&mut w, &mut loaded] {
        for owner in [0, 2, 4] {
            command(current, Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(owner), defeated: 1 }));
        }
        assert!(current.war.peace_pending.is_empty());
        assert_eq!(current.state_owner[state as usize], 0);
        for a in [0, 2, 4] {
            for b in [1, 3] {
                assert!(!current.wars.at_war(a, b));
                assert!(aoww_core::testkit::diplomacy::has_truce(current, a, b));
            }
        }
        assert!(current.wars.at_war(0, 5));
        assert!(current.war.war_contribution.iter().any(|r| r.actor == 0 && r.enemy == 5));
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn complex_peace_mixed_all_scope_leaves_unselected_context_opponents_fighting() {
    let mut w = coalition();
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.0, "ALL", "LIMITED"), Ok(true));
    for a in [0, 2, 4] {
        assert!(!w.wars.at_war(a, 1));
        assert!(w.wars.at_war(a, 3));
    }
    let (sides, pairs) = observed_war_coalition(&w, 0, 3).unwrap();
    assert_eq!(sides, [vec![0, 2, 4], vec![3]]);
    assert_eq!(pairs, [(0, 3), (2, 3), (3, 4)]);
}

#[test]
fn complex_peace_multilevel_scopes_expand_only_their_actual_fighting_families() {
    let mut original = world();
    original.diplomacy.subjects.overlord[2] = Some(0);
    original.diplomacy.subjects.overlord[3] = Some(2);
    original.diplomacy.subjects.overlord[4] = Some(3);
    for actor in [0, 2, 3, 4] {
        original.wars.declare(actor, 1);
        credit(&mut original, actor, 1);
    }
    let mut limited = original.clone();
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut limited, 2, 1, 0.2, "LIMITED", "LIMITED"), Ok(true));
    assert_eq!(limited.war.peace_pending[0].participants.iter().map(|p| p.country).collect::<Vec<_>>(), [2, 3, 4]);
    assert_eq!(limited.war.peace_pending[0].limited_pairs, Some(vec![(1, 2), (1, 3), (1, 4)]));
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut original, 3, 1, 0.2, "FACTION", "LIMITED"), Ok(true));
    assert_eq!(original.war.peace_pending[0].participants.iter().map(|p| p.country).collect::<Vec<_>>(), [0, 2, 3, 4]);
    assert!(!original.war.peace_pending[0].participants.iter().any(|p| p.country == 5));
}

#[test]
fn complex_peace_cycles_and_opposing_family_overlap_are_atomic() {
    for cyclic in [false, true] {
        let mut w = world();
        w.wars.declare(0, 1);
        if cyclic {
            w.diplomacy.subjects.overlord[0] = Some(2);
            w.diplomacy.subjects.overlord[2] = Some(0);
        } else {
            w.diplomacy.subjects.overlord[1] = Some(0);
        }
        hook(&mut w, "set_country_flag = membership_was_invalid");
        aoww_core::assert_world_unchanged!(w, {
            assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED").is_err());
        });
    }
}

#[test]
fn complex_peace_callback_invalidating_membership_rolls_back_its_writes() {
    let mut w = world();
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    credit(&mut w, 0, 1);
    hook(&mut w, "set_country_flag = callback_must_rollback puppet = { target = BBB end_wars = no end_civil_wars = no }");
    let before = aoww_core::testkit::world_bytes(&w);
    let events = w.event_queue.events.len();
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED").is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(w.event_queue.events.len(), events);
}

#[test]
fn complex_peace_callback_new_generation_is_not_ended_as_the_old_war() {
    let mut w = world();
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    let identity = aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, 0, 1).unwrap();
    hook(
        &mut w,
        r#"if = { limit = { tag = AAA NOT = { has_country_flag = renewed_war } }
        set_country_flag = renewed_war white_peace = BBB set_truce = { target = BBB days = 0 }
        declare_war_on = { target = BBB type = take_state } }"#,
    );
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "ALL", "ALL"), Ok(false));
    assert!(w.wars.at_war(0, 1));
    assert!(w.war.peace_pending.is_empty());
    assert_ne!(aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, 0, 1).unwrap(), identity);
}

#[test]
fn complex_peace_nested_callback_guard_covers_transactional_clones() {
    let mut w = world();
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    declare_war_relation(&mut w, CountryId(2), CountryId(3));
    credit(&mut w, 0, 1);
    credit(&mut w, 2, 3);
    hook(
        &mut w,
        r#"add_to_variable = { callback_count = 1 }
        if = { limit = { tag = AAA } CCC = { start_peace_conference = { tag = DDD score_factor = 0.2 } } }
        if = { limit = { tag = CCC } AAA = { start_peace_conference = { tag = BBB score_factor = 0.2 } } }"#,
    );
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.2, "LIMITED", "LIMITED"), Ok(true));
    assert_eq!(w.war.peace_pending.len(), 2);
    assert_eq!(w.script_vars.country_vars[0].get("callback_count"), Some(&1.0));
    assert_eq!(w.script_vars.country_vars[2].get("callback_count"), Some(&1.0));
}

#[test]
fn complex_peace_annexed_master_does_not_gift_untouched_subjects_to_annexer() {
    for has_ancestor in [false, true] {
        let mut w = world();
        w.wars.declare(0, 1);
        credit(&mut w, 0, 1);
        w.diplomacy.subjects.overlord[2] = Some(1);
        w.diplomacy.subjects.overlord[3] = Some(2);
        if has_ancestor {
            w.diplomacy.subjects.overlord[1] = Some(4);
        }
        w.wars.declare(2, 5);
        assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 1.0, "LIMITED", "LIMITED"), Ok(true));
        let states = w.war.peace_pending[0].states.iter().copied().filter(|&s| w.state_owner[s as usize] == 1).collect::<Vec<_>>();
        for state in states {
            w.war.peace_pending[0].bids.push(PeaceBid { bidder: 0, state, recipient: 0, settled: true, ..Default::default() });
        }
        finish_peace_conference(&mut w, 1);
        assert!(!w.alive[1]);
        assert_eq!(w.diplomacy.subjects.overlord[2], if has_ancestor { Some(4) } else { None });
        assert_eq!(w.diplomacy.subjects.overlord[3], Some(2));
        assert!(w.wars.at_war(2, 5));
        assert_ne!(w.diplomacy.subjects.overlord[2], Some(0));
        if !has_ancestor {
            assert_eq!(w.diplomacy.subjects.autonomy_state[2], "autonomy_free");
            assert_eq!(w.diplomacy.subjects.autonomy_freedom[2], 10_000);
        }
    }
}

#[test]
fn complex_peace_treaty_revalidates_subject_cycles_before_territory_moves() {
    let mut w = world();
    w.wars.declare(0, 1);
    credit(&mut w, 0, 1);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 1.0, "LIMITED", "LIMITED"), Ok(true));
    let state = w.war.peace_pending[0].states[0];
    aoww_core::testkit::diplomacy::set_state_core(&mut w, state as usize, CountryId(2), true);
    command(
        &mut w,
        Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
            owner: CountryId(0),
            defeated: 1,
            state,
            recipient: 2,
            action: PeaceAction::Puppet,
        }),
    );
    command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(0), defeated: 1 }));
    w.diplomacy.subjects.overlord[0] = Some(2);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 2, PeaceAction::Puppet).is_none());
    finish_peace_conference(&mut w, 1);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(w.state_owner[state as usize], 1);
}

#[test]
fn complex_peace_can_award_territory_to_a_grandchild_subject() {
    let mut w = world();
    w.wars.declare(0, 1);
    credit(&mut w, 0, 1);
    w.diplomacy.subjects.overlord[2] = Some(0);
    w.diplomacy.subjects.overlord[3] = Some(2);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 1.0, "LIMITED", "LIMITED"), Ok(true));
    let state = w.war.peace_pending[0].states[0];
    command(
        &mut w,
        Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
            owner: CountryId(0),
            defeated: 1,
            state,
            recipient: 3,
            action: PeaceAction::Take,
        }),
    );
    command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(0), defeated: 1 }));
    command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 }));
    assert_eq!(w.state_owner[state as usize], 3);
    assert_eq!(w.diplomacy.subjects.overlord[3], Some(2));
}

#[test]
fn complex_peace_coalition_preflight_cannot_move_pairs_or_join_the_opposite_side() {
    let mut w = coalition();
    declare_war_relation(&mut w, CountryId(6), CountryId(1));
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::peace::war_coalitions::check_war_coalition_relation(&w, CountryId(3), CountryId(1), Some((0, 1)))
            .unwrap_err()
            .contains("opposing side")
    );
    assert!(
        aoww_core::sim::peace::war_coalitions::check_war_coalition_relation(&w, CountryId(6), CountryId(1), Some((0, 1)))
            .unwrap_err()
            .contains("different conflict")
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn complex_peace_forced_declaration_records_both_factions_master_and_guarantor() {
    let mut w = world();
    for c in [0, 2] {
        w.diplomacy.factions.leader[c] = Some(0);
    }
    for c in [1, 3] {
        w.diplomacy.factions.leader[c] = Some(1);
    }
    assert!(set_subject_autonomy(&mut w, CountryId(1), CountryId(4), "autonomy_puppet", 0.4));
    w.diplomacy.guarantees[5].push(1);
    declare_war_relation(&mut w, CountryId(6), CountryId(7));
    declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
    let (sides, pairs) = observed_war_coalition(&w, 0, 1).unwrap();
    assert_eq!(sides, [vec![0, 2], vec![1, 3, 4, 5]]);
    assert_eq!(pairs, [(0, 1), (0, 3), (0, 4), (0, 5), (1, 2), (2, 3), (2, 4)]);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.0, "ALL", "ALL"), Ok(true));
    for (a, b) in pairs {
        assert!(!w.wars.at_war(a, b));
        assert!(aoww_core::testkit::diplomacy::has_truce(&w, a, b));
    }
    assert!(w.wars.at_war(6, 7));
}

#[test]
fn complex_peace_pending_generation_cannot_settle_a_redeclared_main_war() {
    let mut w = world();
    declare_war_relation(&mut w, CountryId(0), CountryId(1));
    credit(&mut w, 0, 1);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "ALL", "ALL"), Ok(true));
    let state = w.war.peace_pending[0].states[0];
    command(
        &mut w,
        Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
            owner: CountryId(0),
            defeated: 1,
            state,
            recipient: 0,
            action: PeaceAction::Take,
        }),
    );
    command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(0), defeated: 1 }));
    assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1), Ok(true));
    aoww_core::testkit::diplomacy::set_script_truce(&mut w, 0, 1, 0.0).unwrap();
    declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "ALL", "ALL").is_err())
    );
    let mut loaded = restore(&w);
    for current in [&mut w, &mut loaded] {
        finish_peace_conference(current, 1);
        assert!(current.war.peace_pending.is_empty());
        assert!(current.wars.at_war(0, 1));
        assert!(!aoww_core::testkit::diplomacy::has_truce(current, 0, 1));
        assert_eq!(current.state_owner[state as usize], 1);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn complex_peace_pending_skips_redeclared_secondary_wars_and_their_state_awards() {
    let mut w = coalition();
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "ALL", "ALL"), Ok(true));
    let state1 = w.war.peace_pending[0].states.iter().copied().find(|&s| w.state_owner[s as usize] == 1).unwrap();
    let state3 = w.war.peace_pending[0].states.iter().copied().find(|&s| w.state_owner[s as usize] == 3).unwrap();
    for state in [state1, state3] {
        command(
            &mut w,
            Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
                owner: CountryId(0),
                defeated: 1,
                state,
                recipient: 0,
                action: PeaceAction::Take,
            }),
        );
    }
    for owner in [0, 2, 4] {
        command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(owner), defeated: 1 }));
    }
    for actor in [0, 2, 4] {
        assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, actor, 3), Ok(true));
        aoww_core::testkit::diplomacy::set_script_truce(&mut w, actor, 3, 0.0).unwrap();
        declare_war_relation(&mut w, CountryId(actor), CountryId(3));
    }
    let mut loaded = restore(&w);
    for current in [&mut w, &mut loaded] {
        for owner in [0, 2, 4] {
            command(current, Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(owner), defeated: 1 }));
        }
        assert_eq!(current.state_owner[state1 as usize], 0);
        assert_eq!(current.state_owner[state3 as usize], 3);
        for actor in [0, 2, 4] {
            assert!(!current.wars.at_war(actor, 1));
            assert!(current.wars.at_war(actor, 3));
            assert!(!aoww_core::testkit::diplomacy::has_truce(current, actor, 3));
        }
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn complex_peace_pending_raw_identity_survives_a_later_genuine_ally_join() {
    let mut w = world();
    w.wars.declare(0, 1);
    credit(&mut w, 0, 1);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "ALL", "ALL"), Ok(true));
    let identity = aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, 0, 1).unwrap();
    assert!(identity.is_some());
    aoww_core::country_ai::diplomacy_war::call_ally_check(&w, CountryId(0), 2, 1).unwrap();
    call_ally(&mut w, CountryId(0), 2, 1);
    assert_eq!(aoww_core::sim::peace::war_coalitions::war_coalition_pair_identity(&w, 0, 1).unwrap(), identity);
    finish_peace_conference(&mut w, 1);
    assert!(w.war.peace_pending.is_empty());
    assert!(!w.wars.at_war(0, 1));
    assert!(w.wars.at_war(2, 1));
    assert!(aoww_core::testkit::diplomacy::has_truce(&w, 0, 1));
}
