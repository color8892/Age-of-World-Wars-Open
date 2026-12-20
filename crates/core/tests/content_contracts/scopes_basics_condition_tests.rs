//! Iteration scopes (`all_*` / `any_*`), army size, `is_ai`, `country_exists` and `custom_trigger_tooltip`:
//! `condition_iteration_scopes` and `condition_country_basics` keywords no other test names.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::script;
use aoww_types::CountryId;
use std::sync::Arc;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods.fill(Default::default());
    w
}

fn holds(w: &World, text: &str, root: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), root)
}

fn in_state(w: &World, text: &str, state: usize) -> Option<bool> {
    aoww_core::script::conditions::test_state_conditions(w, &script(text), state)
}

#[test]
fn enemy_and_neighbour_country_iteration_follow_the_war_and_the_border() {
    let mut w = world();
    w.pools.manpower[1] = 50;
    // No war: nobody is an enemy, so "all enemies" holds vacuously and "any" does not.
    assert_eq!(holds(&w, "any_enemy_country = { always = yes }", 0), Some(false));
    assert_eq!(holds(&w, "all_enemy_country = { always = no }", 0), Some(true));
    w.wars.declare(0, 1);
    assert_eq!(holds(&w, "all_enemy_country = { has_manpower > 10 }", 0), Some(true));
    w.pools.manpower[1] = 5;
    assert_eq!(holds(&w, "all_enemy_country = { has_manpower > 10 }", 0), Some(false));
    assert_eq!(holds(&w, "any_enemy_country = { has_manpower > 10 }", 0), Some(false));
    // The two halves of the fixture share a border.
    w.pools.manpower[1] = 50;
    assert_eq!(holds(&w, "all_neighbor_country = { has_manpower > 10 }", 0), Some(true));
    w.pools.manpower[1] = 5;
    assert_eq!(holds(&w, "all_neighbor_country = { has_manpower > 10 }", 0), Some(false));
    assert_eq!(holds(&w, "any_neighbor_country = { has_manpower > 10 }", 0), Some(false));
}

#[test]
fn allied_country_iteration_is_empty_without_a_faction_or_puppet() {
    let w = world();
    assert_eq!(holds(&w, "any_allied_country = { always = yes }", 0), Some(false));
    assert_eq!(holds(&w, "all_allied_country = { always = no }", 0), Some(true), "no allies: vacuously true");
}

/// Mixed ownership and control, so the selector of each iteration keyword picks a different set of states.
#[test]
fn state_iteration_selects_by_owner_controller_or_core_and_applies_the_inner_condition() {
    let mut w = world();
    let n = w.st.states.len();
    // Country 1 takes the capital of the first state country 0 owns, so ownership and control differ there.
    let taken = (0..n).find(|&i| w.state_owner[i] == 0).expect("a state owned by country 0");
    let capital = w.st.states[taken].capital as usize;
    w.controller[capital] = CountryId(1);
    type Selector = fn(&World, usize) -> bool;
    let selectors: [(&str, Selector); 3] = [
        ("owned", |w, i| w.state_owner[i] == 0),
        ("controlled", |w, i| w.controller[w.st.states[i].capital as usize] == 0),
        ("core", |w, i| aoww_core::sim::world_map_state::state_has_core(w, CountryId(0), i)),
    ];
    for inner in ["is_fully_controlled_by = GER", "is_owned_by = GER"] {
        for (name, selected) in &selectors {
            let chosen: Vec<usize> = (0..n).filter(|&i| selected(&w, i)).collect();
            let holding = |i: usize| in_state(&w, inner, i) == Some(true);
            let any = chosen.iter().any(|&i| holding(i));
            let all = chosen.iter().all(|&i| holding(i));
            assert_eq!(holds(&w, &format!("any_{name}_state = {{ {inner} }}"), 0), Some(any), "any_{name}_state {{ {inner} }}");
            assert_eq!(holds(&w, &format!("all_{name}_state = {{ {inner} }}"), 0), Some(all), "all_{name}_state {{ {inner} }}");
        }
    }
    // The fixture really distinguishes the selectors: the taken state is owned but no longer controlled.
    assert_eq!(holds(&w, "all_owned_state = { is_fully_controlled_by = GER }", 0), Some(false));
    assert_eq!(
        holds(&w, "all_controlled_state = { is_owned_by = GER }", 0),
        Some(true),
        "taken from control, not from the list of controlled states"
    );
}

#[test]
fn neighbour_state_iteration_matches_province_adjacency() {
    let w = world();
    let n = w.st.states.len();
    let touching_pol: Vec<bool> = (0..n)
        .map(|i| {
            w.st.states[i].provinces.iter().filter(|&&p| w.st.is_land(p as usize)).any(|&p| {
                w.st.map.neighbors(p as usize).iter().any(|&q| {
                    w.st.is_land(q as usize)
                        && aoww_core::sim::world_map_state::state_of_province(&w, q).is_some_and(|j| j != i && w.state_owner[j] == 1)
                })
            })
        })
        .collect();
    assert!(touching_pol.iter().any(|&t| t) && touching_pol.iter().any(|&t| !t), "the fixture has border and interior states");
    for (i, &expected) in touching_pol.iter().enumerate() {
        assert_eq!(in_state(&w, "any_neighbor_state = { is_owned_by = POL }", i), Some(expected), "state {i}");
    }
}

#[test]
fn a_state_is_not_its_own_neighbour() {
    let mut w = world();
    let n = w.st.states.len();
    let adjacent = |w: &World, i: usize, j: usize| {
        w.st.states[i].provinces.iter().filter(|&&p| w.st.is_land(p as usize)).any(|&p| {
            w.st.map
                .neighbors(p as usize)
                .iter()
                .any(|&q| w.st.is_land(q as usize) && aoww_core::sim::world_map_state::state_of_province(w, q) == Some(j))
        })
    };
    let marked = (0..n).find(|&i| (0..n).any(|j| j != i && adjacent(&w, i, j))).expect("a state with a neighbouring state");
    Arc::make_mut(&mut w.st).states[marked].category = "only_the_marked_state".into();
    assert_eq!(in_state(&w, "any_neighbor_state = { has_state_category = only_the_marked_state }", marked), Some(false));
    let next_to = (0..n).find(|&j| j != marked && adjacent(&w, j, marked)).expect("a state next to the marked one");
    assert_eq!(in_state(&w, "any_neighbor_state = { has_state_category = only_the_marked_state }", next_to), Some(true));
}

#[test]
fn army_size_and_manpower_count_the_countrys_divisions_at_ten_thousand_men_each() {
    let mut w = world();
    // Different army sizes, so counting the wrong owner cannot give the same answer.
    w.divisions.retain(|d| d.owner != 1);
    let n = w.divisions.iter().filter(|d| d.owner == 0).count();
    assert!(n > 0, "the fixture has divisions");
    assert_eq!(holds(&w, "has_army_size = { size > 0 }", 1), Some(false), "country 1 has no divisions left");
    assert_eq!(holds(&w, &format!("has_army_size = {{ size > {} }}", n - 1), 0), Some(true));
    assert_eq!(holds(&w, &format!("has_army_size = {{ size > {n} }}"), 0), Some(false));
    assert_eq!(holds(&w, &format!("has_army_manpower = {{ size > {} }}", n * 10_000 - 1), 0), Some(true));
    assert_eq!(holds(&w, &format!("has_army_manpower = {{ size > {} }}", n * 10_000), 0), Some(false));
    assert_eq!(holds(&w, "has_army_size = yes", 0), None, "no size block is unknown, not false");
}

#[test]
fn ai_and_existence_conditions_read_the_live_flags() {
    let mut w = world();
    assert_eq!(holds(&w, "is_ai = yes", 0), Some(true), "no manual focus means AI");
    w.focus.manual[0] = true;
    assert_eq!(holds(&w, "is_ai = yes", 0), Some(false));
    assert_eq!(holds(&w, "is_ai = no", 0), Some(true));
    assert_eq!(holds(&w, "country_exists = POL", 0), Some(true));
    w.alive[1] = false;
    assert_eq!(holds(&w, "country_exists = POL", 0), Some(false));
    assert_eq!(holds(&w, "country_exists = GER", 0), Some(true));
}

#[test]
fn a_tooltip_wrapper_evaluates_its_conditions_and_ignores_the_tooltip() {
    let mut w = world();
    w.pools.manpower[0] = 100;
    assert_eq!(holds(&w, "custom_trigger_tooltip = { tooltip = SOME_TEXT has_manpower > 50 }", 0), Some(true));
    assert_eq!(holds(&w, "custom_trigger_tooltip = { tooltip = SOME_TEXT has_manpower > 150 }", 0), Some(false));
    assert_eq!(
        holds(&w, "custom_trigger_tooltip = { tooltip = SOME_TEXT has_manpower > 50 has_manpower < 80 }", 0),
        Some(false),
        "all conditions must hold"
    );
}

#[test]
fn special_project_completed_and_resource_rights_read_live_state() {
    let mut w = world();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    sp.projects.push(aoww_core::special_projects::ProjectDef { id: "sp_test_proj".into(), ..Default::default() });
    sp.project_index.insert("sp_test_proj".into(), 0);
    w.strategic.special_projects.sp_projects.clear();
    assert_eq!(holds(&w, "is_special_project_completed = sp:sp_test_proj", 0), Some(false));
    assert_eq!(holds(&w, "is_special_project_completed = sp:unknown_proj", 0), Some(false));
    w.strategic.special_projects.sp_projects.push(aoww_core::sim::special_projects::ProjectState {
        country: 0,
        project: 0,
        completed: true,
        ..Default::default()
    });
    assert_eq!(holds(&w, "is_special_project_completed = sp:sp_test_proj", 0), Some(true));
    assert_eq!(holds(&w, "is_special_project_completed = sp_test_proj", 0), Some(true));
    assert_eq!(holds(&w, "is_special_project_completed = sp:sp_test_proj", 1), Some(false));

    let state_id = w.st.states[0].id;
    assert_eq!(in_state(&w, "has_resources_rights = { receiver = POL }", 0), Some(false));
    assert_eq!(holds(&w, &format!("has_resources_rights = {{ state = {state_id} }}"), 1), Some(false));
    w.resources.resource_rights.push(aoww_core::sim::ResourceRight { grantor: 0, receiver: 1, state: 0, resources: 1 });
    assert_eq!(in_state(&w, "has_resources_rights = { receiver = POL }", 0), Some(true));
    assert_eq!(in_state(&w, "has_resources_rights = { receiver = GER }", 0), Some(false));
    assert_eq!(holds(&w, &format!("has_resources_rights = {{ state = {state_id} }}"), 1), Some(true));
    assert_eq!(holds(&w, &format!("has_resources_rights = {{ state = {state_id} }}"), 0), Some(false));
}
