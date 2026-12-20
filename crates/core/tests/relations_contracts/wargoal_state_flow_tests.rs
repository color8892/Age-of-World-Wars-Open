//! Native typed rights and supplied states survive acquisition/declaration/save.
use aoww_core::sim::CountryId;
use aoww_core::testkit::steps::expire_wargoals;
use aoww_core::testkit::steps::grant_wargoal;
use aoww_core::testkit::steps::grant_wargoal_with_generator_duration;
use aoww_sim_politics::civil_war::civil_war_between;
#[cfg(test)]
use aoww_sim_politics::war_goal_origins::war_goal_origin_generator;
use std::sync::Arc;

use aoww_core::sim::World;
use aoww_core::sim::{NONE, WarMode};

use aoww_core::testkit::steps::player_declare;
use aoww_core::testkit::strict_script as script;
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.alive.fill(true);
    w.focus.manual.fill(true);
    w.session.human_country = Some(0);
    w
}
#[test]
fn held_wargoal_type_checks_exact_live_right_and_preserves_old_unknown() {
    let mut w = fixture();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 2).unwrap();
    let query = |kind| script(&format!("has_wargoal_against={{target=BBB type={kind}}}"));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &query("take_state"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &query("take_state_focus"), 0), Some(false));
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state_focus"), 5).unwrap();
    w.day = 2; // pure query checks deadlines before the expiry sweep
    assert_eq!(aoww_core::script::conditions::trigger(&w, &query("take_state"), 0), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &query("take_state_focus"), 0), Some(true));
    grant_wargoal(&mut w, CountryId(0), 1, None).unwrap();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &query("missing"), 0), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &query("take_state_focus"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_wargoal_against=BBB"), 0), Some(true));
    assert_eq!(aoww_core::testkit::steps::usable_wargoal_kind_answer(&w, CountryId(0), 2, Some("missing")), Some(false));
    assert_eq!(aoww_core::testkit::steps::usable_wargoal_kind_answer(&w, CountryId(0), 0, Some("missing")), Some(false));
    assert_eq!(aoww_core::testkit::steps::usable_wargoal_kind_answer(&w, CountryId(0), NONE, Some("missing")), None);
    for bad in ["target=BBB type=take_state type=missing", "target=BBB type={}", "target=BBB state=1", "target=BBB target=CCC"] {
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("has_wargoal_against={{{bad}}}")), 0), None);
    }
}

#[test]
fn supplied_states_freeze_before_declaration_callback_and_retry_cannot_rewrite() {
    let mut w = fixture();
    let id = w.st.states[0].id;
    grant_wargoal_with_generator_duration(&mut w, CountryId(0), 1, Some("take_state_focus"), 2, Some(vec![id])).unwrap();
    let mut action = aoww_core::on_actions::OnActionDef::default();
    action.effects.push(script("create_wargoal={target=BBB type=take_state_focus generator={}}"));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert("on_war_relation_added".into(), action);
    player_declare(&mut w, CountryId(0), 1);
    assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "take_state_focus"), Some(&[id][..]));
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].generator, Some(vec![]), "callback grant is independent");
    player_declare(&mut w, CountryId(0), 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("declare_war_on={target=BBB type=take_state_focus generator={}}"), 0);
    assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "take_state_focus"), Some(&[id][..]));
    w.day = 10;
    expire_wargoals(&mut w);
    assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "take_state_focus"), Some(&[id][..]));
    assert_eq!(war_goal_origin_generator(&w, CountryId(1), 0, "take_state_focus"), None);
}

#[test]
fn mixed_or_legacy_rights_do_not_choose_or_union_a_state_selection() {
    for legacy in [false, true] {
        let mut w = fixture();
        let id = w.st.states[0].id;
        grant_wargoal_with_generator_duration(&mut w, CountryId(0), 1, Some("take_state"), 0, Some(vec![id])).unwrap();
        grant_wargoal(&mut w, CountryId(0), 1, if legacy { None } else { Some("annex_everything") }).unwrap();
        player_declare(&mut w, CountryId(0), 1);
        assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(0), 1, None), Some(true));
        assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("take_state")), None);
        assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "take_state"), None);
    }
}

#[test]
fn forced_declaration_resolves_generator_arrays_once_and_keeps_empty_distinct() {
    for selection in [None, Some(vec![]), Some(vec![1])] {
        let mut w = fixture();
        let id = w.st.states[0].id;
        let selection = selection.map(|values| values.into_iter().map(|_| id).collect::<Vec<_>>());
        let value = selection
            .as_ref()
            .map(|states| format!("generator={{{}}}", states.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")))
            .unwrap_or_default();
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("declare_war_on={{target=BBB type=take_state_focus {value}}}")),
            0,
        );
        assert!(w.wars.at_war(0, 1));
        assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "take_state_focus"), selection.as_deref());
    }
    let mut w = fixture();
    let a = w.st.states[0].id;
    let b = w.st.states[1].id;
    w.script_vars.country_arrays[0].insert("selected".into(), vec![b.to_string(), a.to_string(), b.to_string()]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("declare_war_on={target=BBB type=take_state_focus generator=ROOT.selected}"),
        0,
    );
    w.script_vars.country_arrays[0].clear();
    let mut wanted = vec![a, b];
    wanted.sort_unstable();
    wanted.dedup();
    assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "take_state_focus"), Some(wanted.as_slice()));
}

#[test]
fn civil_war_declaration_carries_supplied_states_and_cleans_up_on_peace() {
    let mut w = fixture();
    let id = w.st.states[0].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("declare_war_on={{target=BBB type=civil_war generator={{{id}}}}}")),
        0,
    );
    assert!(civil_war_between(&w, 0, 1).is_some());
    assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "civil_war"), Some(&[id][..]));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace=BBB"), 0);
    assert_eq!(war_goal_origin_generator(&w, CountryId(0), 1, "civil_war"), None);
    assert!(w.war.war_goal_origins.is_empty());
}

#[test]
fn generator_reads_target_state_arrays_scope_states_and_temp_arrays() {
    let goal = |w: &World| {
        let mut s = w.statecraft.war_goals.wargoal_book.rows[0].last().and_then(|r| r.generator.clone()).expect("generator");
        s.sort_unstable();
        s
    };
    let owned = |w: &World| {
        let mut s: Vec<u32> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == 1).map(|i| w.st.states[i].id).collect();
        s.sort_unstable();
        s
    };
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_wargoal={target=BBB type=take_state generator=owned_states}"),
        0,
    );
    assert!(!owned(&w).is_empty());
    assert_eq!(goal(&w), owned(&w), "owned_states reads the war goal's target country");
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "every_state={limit={is_owned_by=BBB} add_to_temp_array={temp_states=THIS}} create_wargoal={target=BBB type=take_state generator=temp_states}",
        ),
        0,
    );
    assert_eq!(goal(&w), owned(&w), "a temp array of states collected in the same effect");
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("BBB={random_owned_state={ROOT={create_wargoal={target=BBB type=take_state generator=PREV}}}}"),
        0,
    );
    let picked = goal(&w);
    assert_eq!(picked.len(), 1);
    assert!(owned(&w).contains(&picked[0]), "PREV names the scoped state");
    let mut w = fixture();
    let before = w.statecraft.war_goals.wargoal_book.rows[0].len();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_wargoal={target=BBB type=take_state generator=unknown_states}"),
        0,
    );
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0].len(), before, "an unresolved form is refused, never an unrestricted goal");
}
