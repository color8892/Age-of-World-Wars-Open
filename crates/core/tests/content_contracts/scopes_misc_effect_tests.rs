//! `scopes_misc` effects no other test names: `for_loop_effect` and the `every_*` / `random_*` state and
//! country loops. A flag set inside the loop shows which scopes it ran in.
use aoww_core::sim::World;
use aoww_core::sim::{CountryId, WarMode};
use aoww_core::testkit::script;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods.fill(Default::default());
    w
}

fn run(w: &mut World, text: &str, country: u16) {
    aoww_core::script::effect_dispatch::run_effects(w, &script(text), country);
}

fn flagged_states(w: &World) -> Vec<usize> {
    (0..w.st.states.len()).filter(|&i| w.script_vars.state_flags[i].contains("visited")).collect()
}

fn flagged_countries(w: &World) -> Vec<usize> {
    (0..w.st.n_countries).filter(|&c| w.script_vars.flags[c].contains("visited")).collect()
}

#[test]
fn for_loop_runs_once_per_value_and_honours_the_step_and_comparison() {
    let mut w = world();
    w.research.research_slots[0] = 0;
    run(&mut w, "for_loop_effect = { start = 0 end = 4 add_research_slot = 1 }", 0);
    assert_eq!(w.research.research_slots[0], 4, "0, 1, 2, 3 with the default less_than");
    w.research.research_slots[0] = 0;
    run(&mut w, "for_loop_effect = { start = 0 end = 4 compare = less_than_or_equals add_research_slot = 1 }", 0);
    assert_eq!(w.research.research_slots[0], 5, "0..=4");
    w.research.research_slots[0] = 0;
    run(&mut w, "for_loop_effect = { start = 0 end = 5 add = 2 add_research_slot = 1 }", 0);
    assert_eq!(w.research.research_slots[0], 3, "0, 2, 4");
    w.research.research_slots[0] = 0;
    run(&mut w, "for_loop_effect = { start = 5 end = 5 add_research_slot = 1 }", 0);
    assert_eq!(w.research.research_slots[0], 0, "an empty range runs nothing");
    run(&mut w, "for_loop_effect = { start = 0 end = 3 compare = no_such_comparison add_research_slot = 1 }", 0);
    assert_eq!(w.research.research_slots[0], 0, "an unknown comparison runs nothing");
}

#[test]
fn every_state_loops_visit_exactly_the_states_their_name_selects() {
    let mut w = world();
    let n = w.st.states.len();
    let by_owner: Vec<usize> = (0..n).filter(|&i| w.state_owner[i] == 0).collect();
    let by_core: Vec<usize> = (0..n).filter(|&i| aoww_core::sim::world_map_state::state_has_core(&w, CountryId(0), i)).collect();
    let by_control: Vec<usize> = (0..n).filter(|&i| w.controller[w.st.states[i].capital as usize] == 0).collect();
    assert!(!by_owner.is_empty() && by_owner.len() < n, "the fixture has states of both countries");
    for (name, expected) in [
        ("every_state", (0..n).collect::<Vec<_>>()),
        ("every_owned_state", by_owner),
        ("every_core_state", by_core),
        ("every_controlled_state", by_control),
    ] {
        for flags in w.script_vars.state_flags.iter_mut() {
            flags.clear();
        }
        run(&mut w, &format!("{name} = {{ set_state_flag = visited }}"), 0);
        assert_eq!(flagged_states(&w), expected, "{name}");
    }
}

#[test]
fn random_state_loops_pick_exactly_one_state_from_their_set() {
    let mut w = world();
    let n = w.st.states.len();
    for (name, set) in [
        ("random_state", (0..n).collect::<Vec<_>>()),
        ("random_owned_state", (0..n).filter(|&i| w.state_owner[i] == 0).collect()),
        ("random_core_state", (0..n).filter(|&i| aoww_core::sim::world_map_state::state_has_core(&w, CountryId(0), i)).collect()),
    ] {
        for flags in w.script_vars.state_flags.iter_mut() {
            flags.clear();
        }
        run(&mut w, &format!("{name} = {{ set_state_flag = visited }}"), 0);
        let picked = flagged_states(&w);
        assert_eq!(picked.len(), 1, "{name} picks one state");
        assert!(set.contains(&picked[0]), "{name} picks from its own set");
    }
}

#[test]
fn country_loops_visit_the_alive_countries_their_name_selects() {
    let mut w = world();
    let reset = |w: &mut World| w.script_vars.flags.iter_mut().for_each(|f| f.clear());
    for (name, expected) in [("every_possible_country", vec![0, 1]), ("every_country", vec![0, 1]), ("every_other_country", vec![1])] {
        reset(&mut w);
        run(&mut w, &format!("{name} = {{ set_country_flag = visited }}"), 0);
        assert_eq!(flagged_countries(&w), expected, "{name}");
    }
    reset(&mut w);
    run(&mut w, "random_other_country = { set_country_flag = visited }", 0);
    assert_eq!(flagged_countries(&w), vec![1], "the only other country");
    reset(&mut w);
    run(&mut w, "random_country = { set_country_flag = visited }", 0);
    assert_eq!(flagged_countries(&w).len(), 1, "random_country picks one");
    // A destroyed country is not visited.
    w.alive[1] = false;
    reset(&mut w);
    run(&mut w, "every_other_country = { set_country_flag = visited }", 0);
    assert!(flagged_countries(&w).is_empty(), "a dead country is skipped");
}
