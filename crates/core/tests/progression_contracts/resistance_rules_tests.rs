use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::value_flags::ResistanceRule;
use aoww_core::sim::{KINDS, NONE, WarMode};
use aoww_core::testkit::steps::add_resistance_rule;
use aoww_core::testkit::steps::create_dynamic_country_effect;
use aoww_core::testkit::steps::resistance_eligibility;
use aoww_core::testkit::steps::resistance_eligibility_for;
use aoww_sim_politics::civil_war::original_tag_of;
use std::sync::Arc;

use aoww_core::testkit::script;
fn world() -> (World, usize, u16, u16) {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_owner.iter().position(|&owner| owner == pol).unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    (w, state, ger, pol)
}
fn register(w: &mut World, name: &str, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).register_scripted_trigger(name, script(text));
}

#[test]
fn resistance_eligibility_candidate_uses_explicit_fromfrom_without_changing_selection() {
    let (mut w, state, ger, pol) = world();
    register(&mut w, "should_initiate_resistance", "FROM={tag=GER} FROMFROM={tag=POL}");
    let selected = aoww_core::sim::value_flags::resisting_country(&w, state);
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(resistance_eligibility_for(&w, state, ger, pol), Some(true));
    assert_eq!(resistance_eligibility_for(&w, state, ger, ger), Some(false));
    assert_eq!(resistance_eligibility_for(&w, state, ger, pol), Some(true));
    assert_eq!(resistance_eligibility_for(&w, state, ger, NONE), Some(false));
    assert_eq!(resistance_eligibility_for(&w, usize::MAX, ger, pol), None);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&w, state), selected);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn resistance_eligibility_candidate_force_rules_match_candidate_not_stored_identity() {
    let (mut w, state, ger, pol) = world();
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&w, state), pol);
    w.occupation.resistance_rules = vec![
        ResistanceRule { state: state as u32, enable: false, occupier: NONE, occupied: NONE },
        ResistanceRule { state: state as u32, enable: true, occupier: ger, occupied: ger },
    ];
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
    assert_eq!(resistance_eligibility_for(&w, state, ger, ger), Some(true));
    assert_eq!(resistance_eligibility_for(&w, state, pol, ger), Some(false));
    assert_eq!(resistance_eligibility_for(&w, state, ger, pol), Some(false));
    register(&mut w, "should_initiate_resistance", "unresolved_candidate_gate=yes");
    w.occupation.resistance_rules.clear();
    assert_eq!(resistance_eligibility_for(&w, state, ger, ger), None);
    register(&mut w, "should_initiate_resistance", "always=yes");
    assert_eq!(resistance_eligibility_for(&w, state, ger, ger), Some(true));
    assert_eq!(resistance_eligibility_for(&w, state, ger, pol), Some(true));
}

#[test]
fn resistance_eligibility_default_gate_uses_live_cores_impassable_and_explicit_occupier() {
    let (mut w, state, ger, pol) = world();
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
    assert_eq!(resistance_eligibility(&w, state, pol), Some(false));
    Arc::make_mut(&mut w.st).states[state].impassable = true;
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
    Arc::make_mut(&mut w.st).states[state].impassable = false;
    for core in w.state_grid.state_cores[state].clone() {
        aoww_core::testkit::diplomacy::set_state_core(&mut w, state, CountryId(core), false);
    }
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
    aoww_core::testkit::diplomacy::set_state_core(&mut w, state, CountryId(pol), true);
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
    assert_eq!(resistance_eligibility(&w, usize::MAX, ger), None);
    assert_eq!(resistance_eligibility(&w, state, NONE), Some(false));
}

#[test]
fn resistance_eligibility_state_override_has_state_root_occupier_from_and_resisting_fromfrom() {
    let (mut w, state, ger, pol) = world();
    let state_id = w.st.states[state].id;
    w.event_queue.script_from = pol;
    w.event_queue.script_from_state = 0;
    w.script_vars.state_flags[state].insert("eligible_state".into());
    register(
        &mut w,
        &format!("should_initiate_resistance_{state_id}"),
        "ROOT={has_state_flag=eligible_state} FROM={tag=GER PREV={has_state_flag=eligible_state}} FROMFROM={tag=POL}",
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
    assert_eq!(resistance_eligibility(&w, state, pol), Some(false));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.script_vars.state_flags[state].remove("eligible_state");
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
}

#[test]
fn resistance_eligibility_enable_priority_is_independent_of_rule_order_and_clear_is_typed() {
    let (mut w, state, ger, pol) = world();
    let enable = ResistanceRule { state: state as u32, enable: true, occupier: ger, occupied: pol };
    let disable = ResistanceRule { state: state as u32, enable: false, occupier: NONE, occupied: NONE };
    for rules in [vec![enable.clone(), disable.clone()], vec![disable.clone(), enable.clone()]] {
        w.occupation.resistance_rules = rules;
        assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
        assert_eq!(resistance_eligibility(&w, state, pol), Some(false), "a nonmatching enable cannot override the wildcard disable");
    }
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: pol, occupied: NONE }, true);
    assert_eq!(w.occupation.resistance_rules.iter().filter(|rule| rule.enable).count(), 1);
    assert!(w.occupation.resistance_rules.iter().any(|rule| !rule.enable));
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true), "clearing an absent pair does not remove other enables");
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: ger, occupied: NONE }, true);
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true), "NONE is not a wildcard when clearing");
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: ger, occupied: pol }, true);
    assert!(w.occupation.resistance_rules.iter().all(|rule| !rule.enable));
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
    assert_eq!(resistance_eligibility(&w, state, pol), Some(false), "clear does not insert a new enable");
}

#[test]
fn resistance_eligibility_missing_script_does_not_invent_noncore_allow() {
    let (mut w, state, ger, _) = world();
    Arc::make_mut(&mut w.st).decision_data = Default::default();
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: NONE, occupied: NONE }, false);
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
}

#[test]
fn resistance_eligibility_force_country_identity_does_not_merge_civil_war_ancestry() {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "D01"], 2, 2);
    for state in &mut data.states {
        if state.owner == Some(2) {
            state.owner = Some(0);
            state.cores = vec![0];
            state.undated_core_order = Some(vec![0]);
        }
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let child = create_dynamic_country_effect(&mut w, &script(""), Some(ger), Some(ger)).unwrap();
    assert_ne!(child, ger);
    assert_eq!(original_tag_of(&w, child), ger);
    let state = w.state_owner.iter().position(|&owner| owner == pol).unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(child);
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: ger, occupied: NONE }, false);
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: false, occupier: NONE, occupied: NONE }, false);
    assert_eq!(resistance_eligibility(&w, state, child), Some(false));
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: child, occupied: pol }, false);
    assert_eq!(resistance_eligibility(&w, state, child), Some(true));
    w.occupation.resistance_rules.clear();
    w.occupation.resistance_country = vec![(state as u32, child)];
    w.script_vars.flags[child as usize].insert("selected_resistor".into());
    register(&mut w, "should_initiate_resistance", "FROMFROM={has_country_flag=selected_resistor}");
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true), "FROMFROM preserves the explicitly selected child");
    w.script_vars.flags[child as usize].clear();
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
}

#[test]
fn resistance_eligibility_unknown_blocks_day_before_mutation_and_does_not_leak_guard() {
    let (mut w, state, ger, _) = world();
    register(&mut w, "should_initiate_resistance", "unknown_resistance_gate=yes");
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(resistance_eligibility(&w, state, ger), None);
    assert!(aoww_core::sim::world_day::try_step_day(&mut w).unwrap_err().contains("unresolved resistance eligibility"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    register(&mut w, "should_initiate_resistance", "always=yes");
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
}

#[test]
fn resistance_eligibility_recursive_occupation_query_is_unknown_without_stack_recursion() {
    let (mut w, state, ger, _) = world();
    w.occupation.state_compliance_owner[state] = ger;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).occupation_laws).core_compliance.insert("compliance_40".into(), 40.0);
    register(&mut w, "should_initiate_resistance", "FROM={has_core_occupation_modifier={occupied_country_tag=POL modifier=compliance_40}}");
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(resistance_eligibility(&w, state, ger), None);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    register(&mut w, "should_initiate_resistance", "always=no");
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
}

#[test]
fn resistance_eligibility_full_save_and_parallel_queries_keep_rule_identity_and_state() {
    let (mut w, state, ger, pol) = world();
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: true, occupier: ger, occupied: pol }, false);
    add_resistance_rule(&mut w, ResistanceRule { state: state as u32, enable: false, occupier: NONE, occupied: NONE }, false);
    let path = aoww_core::testkit::TempSave::new("resistance-eligibility");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.occupation.resistance_rules.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.occupation.resistance_rules, w.occupation.resistance_rules);
    let before = aoww_core::testkit::world_bytes(&loaded);
    for threads in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        let copies = (0..16).map(|_| loaded.clone()).collect::<Vec<_>>();
        pool.install(|| {
            use rayon::prelude::*;
            assert!(copies.par_iter().all(|copy| resistance_eligibility(copy, state, ger) == Some(true)));
        });
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual resistance trigger, cores and garrison units")]
fn resistance_eligibility_native_trigger_stops_impassable_garrison_and_preserves_reservations() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_owner.iter().position(|&owner| owner == pol).unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    w.pools.manpower[ger as usize] = 1_000_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000_000; KINDS];
    assert_eq!(resistance_eligibility(&w, state, ger), Some(true));
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.garrison_manpower[ger as usize] > 0);
    let manpower = w.pools.manpower[ger as usize] + w.occupation.garrison_manpower[ger as usize];
    let equipment = (0..KINDS)
        .map(|kind| w.equipment.stockpiles[ger as usize][kind] + w.occupation.garrison_equipment[ger as usize][kind])
        .collect::<Vec<_>>();
    Arc::make_mut(&mut w.st).states[state].impassable = true;
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert_eq!(resistance_eligibility(&w, state, ger), Some(false));
    assert_eq!(w.occupation.garrison_manpower[ger as usize], 0);
    assert_eq!(w.pools.manpower[ger as usize], manpower);
    assert_eq!(w.occupation.garrison_equipment[ger as usize], [0; KINDS]);
    for kind in 0..KINDS {
        assert_eq!(w.equipment.stockpiles[ger as usize][kind], equipment[kind]);
    }
    assert_eq!((w.occupation.state_resistance[state], w.occupation.state_resistance_target[state]), (0, 0));
}
