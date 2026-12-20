//! National focus invalidation, paused progress and bypass effects on a synthetic world.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::focuses;
use std::sync::Arc;

use aoww_core::testkit::script;

fn fixture() -> Option<(World, u16, usize)> {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let c = data.tag("GER").unwrap();
    // A second, unrelated focus keeps the tree from being trivially complete.
    let st = Arc::make_mut(&mut w.st);
    let ti = st.focus.trees.len();
    let tree = aoww_core::focus::FocusTree::synthetic(
        "test_tree",
        &st.tags[c as usize],
        &["id = test_focus cost = 1", "id = test_other cost = 1"],
    );
    Arc::make_mut(&mut st.focus).trees.push(tree);
    st.focus_tree[c as usize] = Some(ti);
    w.focus.tree[c as usize] = Some(ti);
    let def = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().focus).trees[ti].focuses[0];
    def.days = 2;
    def.prerequisites.clear();
    def.exclusive.clear();
    def.available = Some(script("has_country_flag = test_focus_available"));
    def.cancel = Some(script("has_country_flag = test_focus_cancel"));
    def.cancel_if_invalid = true;
    def.continue_if_invalid = false;
    def.automatic_bypass = true;
    def.bypass_if_unavailable = false;
    def.bypass = Some(script("has_country_flag = test_focus_bypass"));
    def.bypass_effect = Some(script("set_country_flag = test_bypassed add_to_variable = { test_bypass_count = 1 }"));
    def.reward = Some(script("set_country_flag = test_focus_reward"));
    w.focus.manual.fill(true);
    for (country, list) in w.focus.done.iter_mut().enumerate() {
        *list = vec![true; w.st.focus_tree[country].map_or(0, |tree| w.st.focus.trees[tree].focuses.len())];
    }
    w.focus.done[c as usize][0] = false;
    w.focus.current[c as usize] = Some((0, 1));
    w.script_vars.flags[c as usize].insert("test_focus_available".into());
    Some((w, c, ti))
}

fn def(w: &mut World, ti: usize) -> &mut aoww_core::focus::Focus {
    &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().focus).trees[ti].focuses[0]
}

#[test]
fn invalid_focus_cancels_pauses_or_continues_according_to_its_flags() {
    for mode in ["cancel", "pause", "continue"] {
        let Some((mut w, c, ti)) = fixture() else { return };
        if mode == "pause" {
            def(&mut w, ti).cancel_if_invalid = false;
        }
        if mode == "continue" {
            def(&mut w, ti).continue_if_invalid = true;
        }
        w.script_vars.flags[c as usize].remove("test_focus_available");
        focuses(&mut w);
        match mode {
            "cancel" => {
                assert_eq!(w.focus.current[c as usize], None);
                assert!(!w.focus.done[c as usize][0]);
            }
            "pause" => {
                assert_eq!(w.focus.current[c as usize], Some((0, 1)));
                w.script_vars.flags[c as usize].insert("test_focus_available".into());
                focuses(&mut w);
                assert!(w.script_vars.flags[c as usize].contains("test_focus_reward"));
            }
            _ => assert!(w.script_vars.flags[c as usize].contains("test_focus_reward")),
        }
    }
}

#[test]
fn an_unknown_available_pauses_unless_the_focus_continues_when_invalid() {
    for continues in [false, true] {
        let Some((mut w, c, ti)) = fixture() else { return };
        let unknown = script("unsupported_focus_gate = yes");
        assert_eq!(aoww_core::script::conditions::trigger(&w, &unknown, c), None, "the gate must be unknown to the interpreter");
        def(&mut w, ti).available = Some(unknown);
        def(&mut w, ti).continue_if_invalid = continues;
        focuses(&mut w);
        if continues {
            assert!(w.script_vars.flags[c as usize].contains("test_focus_reward"), "continue_if_invalid ignores an unknown gate");
        } else {
            assert_eq!(w.focus.current[c as usize], Some((0, 1)), "an unknown gate preserves progress");
            assert!(!w.script_vars.flags[c as usize].contains("test_focus_reward"));
        }
    }
}

#[test]
fn explicit_cancel_overrides_continue_without_granting_rewards() {
    let Some((mut w, c, ti)) = fixture() else { return };
    def(&mut w, ti).continue_if_invalid = true;
    w.script_vars.flags[c as usize].insert("test_focus_cancel".into());
    focuses(&mut w);
    assert_eq!(w.focus.current[c as usize], None);
    assert!(!w.focus.done[c as usize][0]);
    assert!(!w.script_vars.flags[c as usize].contains("test_focus_reward"));
}

#[test]
fn player_bypass_executes_its_own_effect_once_without_completion_reward() {
    let Some((mut w, c, ti)) = fixture() else { return };
    w.focus.current[c as usize] = None;
    w.script_vars.flags[c as usize].insert("test_focus_bypass".into());
    def(&mut w, ti).automatic_bypass = false;
    focuses(&mut w);
    assert!(!w.focus.done[c as usize][0]);
    def(&mut w, ti).automatic_bypass = true;
    focuses(&mut w);
    assert!(w.focus.done[c as usize][0]);
    assert!(w.script_vars.flags[c as usize].contains("test_bypassed"));
    assert!(!w.script_vars.flags[c as usize].contains("test_focus_reward"));
    assert_eq!(w.script_vars.country_vars[c as usize].get("test_bypass_count"), Some(&1.0));
    focuses(&mut w);
    assert_eq!(w.script_vars.country_vars[c as usize].get("test_bypass_count"), Some(&1.0));
}

#[test]
fn unknown_focus_condition_blocks_selection_and_preserves_active_progress() {
    let Some((mut w, c, ti)) = fixture() else { return };
    def(&mut w, ti).available = Some(script("not_an_engine_focus_trigger = yes"));
    assert!(!aoww_core::script::focus_allowed(&w, c, &w.st.focus.trees[ti].focuses[0]));
    focuses(&mut w);
    assert_eq!(w.focus.current[c as usize], Some((0, 1)));
    assert!(!w.script_vars.flags[c as usize].contains("test_focus_reward"));
}
