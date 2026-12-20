use aoww_core::ideas_data::IdeaDef;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::tick_ideas;
use std::sync::Arc;

use aoww_core::testkit::script;

fn world_with_probes() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let ideas = &mut Arc::make_mut(&mut st.idea_data).ideas;
    ideas.insert(
        "probe".into(),
        IdeaDef {
            modifiers: std::collections::BTreeMap::from([("stability_factor".into(), 0.1)]),
            on_add: Some(script("set_country_flag = probe_added add_to_variable = { probe_count = 1 }")),
            on_remove: Some(script("set_country_flag = probe_removed clr_country_flag = probe_added")),
            ..Default::default()
        },
    );
    ideas.insert(
        "self_cancelling".into(),
        IdeaDef {
            cancel: Some(script("has_country_flag = stop_probe")),
            on_remove: Some(script("set_country_flag = cancel_ran")),
            ..Default::default()
        },
    );
    w
}

#[test]
fn on_add_and_on_remove_run_for_ideas_added_and_removed_after_the_start_only() {
    let mut w = world_with_probes();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = probe"), 0);
    assert!(w.script_vars.flags[0].contains("probe_added"));
    assert_eq!(w.script_vars.country_vars[0].get("probe_count"), Some(&1.0));
    // Already held: nothing runs again.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = probe"), 0);
    assert_eq!(w.script_vars.country_vars[0].get("probe_count"), Some(&1.0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_ideas = probe"), 0);
    assert!(w.script_vars.flags[0].contains("probe_removed") && !w.script_vars.flags[0].contains("probe_added"));
    // Removing what is not held runs nothing; swap_ideas runs both sides.
    w.script_vars.flags[0].remove("probe_removed");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_ideas = probe"), 0);
    assert!(!w.script_vars.flags[0].contains("probe_removed"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("swap_ideas = { remove_idea = probe add_idea = probe }"), 0);
    assert!(
        w.script_vars.flags[0].contains("probe_added") && !w.script_vars.flags[0].contains("probe_removed"),
        "nothing to remove, then added"
    );
    // An idea put in the list directly (as a history file does) ran no on_add.
    w.script_vars.flags[1].clear();
    w.politics.ideas[1].push("probe".into());
    assert!(!w.script_vars.flags[1].contains("probe_added"));
}

#[test]
fn a_timed_idea_leaves_when_its_time_is_up_and_runs_on_remove() {
    let mut w = world_with_probes();
    let day = w.day;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_timed_idea = { idea = probe days = 10 }"), 0);
    assert!(w.politics.ideas[0].iter().any(|i| i == "probe") && w.script_vars.flags[0].contains("probe_added"));
    assert_eq!(w.politics.timed_ideas, vec![(0, "probe".to_owned(), day + 10)]);
    // Adding it again renews the timer and does not run on_add a second time.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_timed_idea = { idea = probe months = 1 }"), 0);
    assert_eq!(w.politics.timed_ideas, vec![(0, "probe".to_owned(), day + 30)]);
    assert_eq!(w.script_vars.country_vars[0].get("probe_count"), Some(&1.0));
    w.day = day + 29;
    tick_ideas(&mut w);
    assert!(w.politics.ideas[0].iter().any(|i| i == "probe"), "one day early");
    w.day = day + 30;
    tick_ideas(&mut w);
    assert!(!w.politics.ideas[0].iter().any(|i| i == "probe") && w.politics.timed_ideas.is_empty());
    assert!(w.script_vars.flags[0].contains("probe_removed"));
    // A permanent idea is not turned into a timed one; a timed one removed by hand loses its timer.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = probe"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_timed_idea = { idea = probe days = 5 }"), 0);
    assert!(w.politics.timed_ideas.is_empty());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_ideas = probe add_timed_idea = { idea = probe days = 5 }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_ideas = probe"), 0);
    assert!(w.politics.timed_ideas.is_empty());
    // No duration: reported, not added for good.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_timed_idea = probe"), 0);
    assert!(!w.politics.ideas[0].iter().any(|i| i == "probe"));
}

#[test]
fn an_idea_whose_cancel_condition_holds_is_removed() {
    let mut w = world_with_probes();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = self_cancelling"), 0);
    tick_ideas(&mut w);
    assert!(w.politics.ideas[0].iter().any(|i| i == "self_cancelling"), "condition not met");
    w.script_vars.flags[0].insert("stop_probe".into());
    tick_ideas(&mut w);
    assert!(!w.politics.ideas[0].iter().any(|i| i == "self_cancelling"));
    assert!(w.script_vars.flags[0].contains("cancel_ran"), "cancelling runs on_remove");
}
