use aoww_core::country_ai::Ideology;
use aoww_core::intelligence::OperationDef;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::lend_lease::set_game_rule;
use aoww_core::testkit::intel_host;
use aoww_intel::preparation::OperationPreparation;
use aoww_sim_intel::intelligence_coup::execute_intelligence_coup;
use aoww_sim_intel::intelligence_coup::intelligence_coup_parameters;
use aoww_types::CountryId;
use aoww_world::types::RunningOperation;
use std::sync::Arc;

fn coup_world() -> (World, u16) {
    let mut data = aoww_core::testkit::grid_data(27, 3, &["AAA", "BBB", "D01"], 0, 10);
    for state in &mut data.states {
        if state.owner == Some(2) {
            state.owner = Some(1);
            state.cores = vec![1];
            state.undated_core_order = Some(vec![1]);
        }
    }
    data.game_rules = Arc::new(aoww_core::game_rules::from_texts(
        &["allow_coups = { default = { name = FREE } option = { name = BLOCKED } option = { name = AI_ONLY } }".into()],
        &[],
    ));
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(27, 3, 0)), &data, WarMode::None, 1.0);
    w.alive[2] = false;
    w.divisions.retain(|d| d.owner != 2);
    let def = {
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
        let idx = intel.operations.len();
        intel.operations.push(OperationDef { id: "operation_coup_government".into(), ..Default::default() });
        idx as u16
    };
    w.politics.ideology[0] = Ideology::Fascism;
    w.politics.ideology[1] = Ideology::Neutrality;
    w.politics.popularity[1] = [0.1, 0.3, 0.1, 0.5];
    w.politics.stability[1] = 400;
    set_game_rule(&mut w, "allow_coups", "FREE");
    (w, def)
}

#[test]
fn coup_parameters_rejects_self_dead_and_game_rule_blocks() {
    let (mut w, _) = coup_world();
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 0).is_err());

    w.alive[1] = false;
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
    w.alive[1] = true;

    set_game_rule(&mut w, "allow_coups", "BLOCKED");
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());

    set_game_rule(&mut w, "allow_coups", "AI_ONLY");
    w.focus.manual[1] = true;
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());

    w.focus.manual[1] = false;
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_ok());
}

#[test]
fn coup_parameters_rejects_same_ideology_low_popularity_and_civil_war() {
    let (mut w, _) = coup_world();
    w.politics.ideology[0] = Ideology::Neutrality;
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
    w.politics.ideology[0] = Ideology::Fascism;

    // Boundary: <= 0.2 is rejected, > 0.2 is allowed.
    w.politics.popularity[1] = [0.1, 0.2, 0.1, 0.6];
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
    w.politics.popularity[1] = [0.1, 0.21, 0.1, 0.59];
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_ok());

    w.countries.dynamic_original[2] = 1;
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
}

#[test]
fn coup_parameters_enforces_war_major_and_minor_stability_thresholds() {
    let (mut w, _) = coup_world();
    let set_eff = |w: &mut World, target: i32| {
        w.politics.stability[1] = target;
        let diff = aoww_world::shared_reads::stability_eff(w, 1) - target;
        w.politics.stability[1] = target - diff;
        if aoww_world::shared_reads::stability_eff(w, 1) != target {
            w.politics.stability[1] += target - aoww_world::shared_reads::stability_eff(w, 1);
        }
        assert_eq!(aoww_world::shared_reads::stability_eff(w, 1), target);
    };
    // Minor at peace: < 0.7 allowed, >= 0.7 rejected.
    Arc::make_mut(&mut w.st).major[1] = false;
    set_eff(&mut w, 699);
    intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).unwrap();
    set_eff(&mut w, 700);
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());

    // Major at peace: < 0.5 allowed, >= 0.5 rejected.
    Arc::make_mut(&mut w.st).major[1] = true;
    set_eff(&mut w, 499);
    intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).unwrap();
    set_eff(&mut w, 500);
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());

    // At war (major or minor): < 0.35 allowed, >= 0.35 rejected.
    aoww_core::testkit::declare_fixture_war(&mut w, 0, 1);
    set_eff(&mut w, 349);
    intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).unwrap();
    set_eff(&mut w, 350);
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
}

#[test]
fn coup_parameters_requires_free_dynamic_country_two_states_and_picks_lowest_noncapital_state_id() {
    let (mut w, _) = coup_world();
    let cap = aoww_core::sim::world_map_state::state_of_province(&w, w.capital[1].raw()).unwrap();
    let mut noncap_states: Vec<(usize, u32)> =
        w.st.states.iter().enumerate().filter(|&(s, _)| s != cap && w.state_owner[s] == 1).map(|(s, st)| (s, st.id)).collect();
    noncap_states.sort_by_key(|&(_, id)| id);
    assert!(noncap_states.len() >= 2);

    let (ideo, picked) = intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).unwrap();
    assert_eq!(ideo, "fascism");
    assert_eq!(picked as usize, noncap_states[0].0);

    // If the lowest-id noncapital state is occupied by another country, pick the next lowest controlled one.
    for &p in &w.st.states[noncap_states[0].0].provinces {
        w.controller[p as usize] = CountryId(0);
    }
    let (_, fallback) = intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).unwrap();
    assert_eq!(fallback as usize, noncap_states[1].0);

    // No free dynamic country -> error.
    w.alive[2] = true;
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
    w.alive[2] = false;

    // Fewer than two owned states -> error.
    for &(s, _) in &noncap_states {
        w.state_owner[s] = CountryId(0);
    }
    assert!(intelligence_coup_parameters(intel_host(), &w, CountryId(0), 1).is_err());
}

#[test]
fn execute_intelligence_coup_ignores_non_coup_operation_and_same_ideology() {
    let (mut w, def) = coup_world();
    let other_def = {
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
        let idx = intel.operations.len();
        intel.operations.push(OperationDef { id: "operation_infiltrate_army".into(), ..Default::default() });
        idx as u16
    };
    let other_op = RunningOperation { def: other_def, target: 1, days_left: 0, operatives: vec![0] };
    assert_eq!(execute_intelligence_coup(intel_host(), &mut w, CountryId(0), &other_op), None);

    w.politics.ideology[0] = Ideology::Neutrality;
    let coup_op = RunningOperation { def, target: 1, days_left: 0, operatives: vec![0] };
    assert_eq!(execute_intelligence_coup(intel_host(), &mut w, CountryId(0), &coup_op), None);
}

#[test]
fn execute_intelligence_coup_substitutes_owner_ideology_when_target_adopted_saved_ideology() {
    let (mut w, def) = coup_world();
    w.politics.ideology[0] = Ideology::Communism;
    w.politics.ideology[1] = Ideology::Fascism;
    w.politics.popularity[1] = [0.1, 0.4, 0.4, 0.1];
    w.intel.preparation.bills.push(OperationPreparation {
        owner: 0,
        def,
        target: 1,
        coup_ideology: Some("fascism".into()),
        ..Default::default()
    });
    let op = RunningOperation { def, target: 1, days_left: 0, operatives: vec![0] };
    let revolter =
        execute_intelligence_coup(intel_host(), &mut w, CountryId(0), &op).expect("exploit prevention should substitute owner ideology");
    assert_eq!(w.politics.ideology[revolter as usize], Ideology::Communism);
    assert_eq!(w.script_vars.country_vars[0].get("total_coups").copied(), Some(1.0));
}

#[test]
fn execute_intelligence_coup_starts_civil_war_anchors_saved_state_and_increments_total_coups() {
    let (mut w, def) = coup_world();
    let cap = aoww_core::sim::world_map_state::state_of_province(&w, w.capital[1].raw()).unwrap();
    let mut noncap: Vec<(usize, u32)> =
        w.st.states.iter().enumerate().filter(|&(s, _)| s != cap && w.state_owner[s] == 1).map(|(s, st)| (s, st.id)).collect();
    noncap.sort_by_key(|&(_, id)| id);
    let anchor = noncap.last().unwrap().0 as u16;

    w.intel.preparation.bills.push(OperationPreparation {
        owner: 0,
        def,
        target: 1,
        coup_ideology: Some("fascism".into()),
        coup_state: Some(anchor),
        ..Default::default()
    });
    w.intel.network_state.insert_token(0, 1, "token_army");

    let op = RunningOperation { def, target: 1, days_left: 0, operatives: vec![0] };
    let revolter = execute_intelligence_coup(intel_host(), &mut w, CountryId(0), &op).expect("coup should start civil war");
    assert!(w.alive[revolter as usize]);
    assert!(w.wars.at_war(revolter, 1));
    assert_eq!(w.state_owner[anchor as usize], revolter);
    assert_eq!(w.politics.ideology[revolter as usize], Ideology::Fascism);
    assert_eq!(w.script_vars.country_vars[0].get("total_coups").copied(), Some(1.0));
}
