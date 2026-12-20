use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{ResearchBonus, ResearchEligibility};
use aoww_core::tech::{TechData, Technology};
use aoww_core::testkit;
use aoww_core::testkit::steps::cancel_license;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::matching_research_bonus;
use aoww_core::testkit::steps::pick_research;
use std::collections::HashMap;
use std::sync::Arc;

use aoww_core::testkit::script;

fn make_test_tech(id: &str, allow: Option<aoww_core::pdx::Script>) -> Technology {
    Technology {
        tactics: Vec::new(),
        id: id.into(),
        folder: "infantry_folder".into(),
        source_file: String::new(),
        sub_technology_parents: Vec::new(),
        x: 0,
        y: 0,
        start_year: 1936,
        research_cost: 1.0,
        prerequisites: Vec::new(),
        leads_to: Vec::new(),
        xor: Vec::new(),
        ai_weight: 1.0,
        categories: vec!["infantry".into()],
        ai_will_do: None,
        allow,
        research_speed: 0.0,
        factory_output: 0.0,
        civ_speed: 0.0,
        soft_attack: 0.0,
        hard_attack: 0.0,
        defense: 0.0,
        enables: Vec::new(),
        enables_subunits: Vec::new(),
        enables_modules: Vec::new(),
        enables_buildings: Vec::new(),
        refinery_rubber: 0,
        sub_unit_modifiers: Default::default(),
        country_modifiers: Default::default(),
        ideology_acceptance: Default::default(),
        special_project_speed_modifiers: Default::default(),
        special_project_specialization: Vec::new(),
    }
}

fn make_test_world() -> World {
    let (mut w, _) = testkit::world(aoww_core::sim::WarMode::None);
    let mut techs = vec![
        make_test_tech("tech_allowed_no_allow", None),
        make_test_tech("tech_allowed_empty_allow", Some(script(""))),
        make_test_tech("tech_allow_denied", Some(script("always = no"))),
        make_test_tech("tech_allow_unknown", Some(script("completely_unsupported_condition_xyz = yes"))),
        make_test_tech("tech_has_flag", Some(script("has_country_flag = special_research_unlocked"))),
        make_test_tech("tech_prereq_base", None),
        make_test_tech("tech_prereq_child", None),
        make_test_tech("tech_xor_a", None),
        make_test_tech("tech_xor_b", None),
        make_test_tech("tech_root_scope_test", Some(script("ROOT = { tag = GER }"))),
    ];

    // Prerequisites: tech_prereq_child (6) requires tech_prereq_base (5)
    techs[6].prerequisites.push(5);
    // XOR: tech_xor_a (7) and tech_xor_b (8)
    techs[7].xor.push(8);
    techs[8].xor.push(7);

    let mut id_to_index = HashMap::new();
    for (i, t) in techs.iter().enumerate() {
        id_to_index.insert(t.id.clone(), i as u16);
    }

    let num_techs = techs.len();
    let st = Arc::get_mut(&mut w.st).expect("test world owns its static data");
    st.tech = Arc::new(TechData { techs, id_to_index });

    for r in &mut w.research.researched {
        r.clear();
        r.resize(num_techs, false);
    }

    w
}

fn license_world() -> World {
    let mut w = make_test_world();
    let tech = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech);
    tech.techs[0].enables = vec!["licensed_model_1".into()];
    tech.techs[1].enables = vec!["licensed_model_2".into()];
    tech.techs[5].enables_modules = vec!["licensed_model_1".into()];
    w.commerce.equipment_market.licenses.push(aoww_core::sim::ProductionLicense {
        licensor: 1,
        licensee: 0,
        equipment: "licensed_model_1".into(),
        ..Default::default()
    });
    w.research.current_research.iter_mut().for_each(Vec::clear);
    w
}

#[test]
fn backend_batch_789_license_exact_technology_and_nonstacking_bonus() {
    let mut w = license_world();
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 0), 0.2);
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 1), 0.0, "same category, different equipment tier");
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 5), 0.0, "module-only unlocks receive no chassis bonus");
    assert_eq!(
        aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 6),
        0.0,
        "prerequisite relationships do not propagate it"
    );
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(1), 0), 0.0, "belongs only to licensee");
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(999), 0), 0.0);
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 999), 0.0);
    w.commerce.equipment_market.licenses.push(w.commerce.equipment_market.licenses[0].clone());
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 0), 0.2, "multiple licenses do not stack");
    let sections = [("NTECHNOLOGY".into(), [("LICENSE_PRODUCTION_TECH_BONUS".into(), "0.3".into())].into())].into();
    Arc::get_mut(&mut w.st).unwrap().defines = Arc::new(aoww_core::defines::from_sections(&sections).unwrap());
    assert_eq!(
        aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0),
        Some(77),
        "uses loaded define rather than hardcoded 20%"
    );
}

#[test]
fn backend_batch_789_license_preview_actual_cancel_and_active_validity() {
    let mut w = license_world();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0), Some(83));
    assert_eq!(
        aoww_core::sim::research_eligibility::preview_research_bonus_desc(&w, CountryId(0), 0).as_deref(),
        Some("license +20% speed")
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "preview has no side effects");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    assert_eq!(w.research.current_research[0][0], Some((0, 0, 83)));
    assert!(cancel_license(&mut w, 1, 0, "licensed_model_1"));
    assert_eq!(w.research.current_research[0][0], Some((0, 0, 83)), "started project's duration stays fixed");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(0), slot: 0 })],
    );
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0), Some(100));
    assert!(aoww_core::sim::research_eligibility::preview_research_bonus_desc(&w, CountryId(0), 0).is_none());
    w.commerce.equipment_market.licenses.push(aoww_core::sim::ProductionLicense {
        licensor: 1,
        licensee: 0,
        equipment: "licensed_model_1".into(),
        ..Default::default()
    });
    w.alive[1] = false;
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 0), 0.0);
    w.alive[1] = true;
    w.alive[0] = false;
    assert_eq!(aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 0), 0.0);
    w.alive[0] = true;
    declare_war(&mut w, CountryId(1), CountryId(0));
    assert_eq!(
        aoww_core::sim::licenses::license_research_bonus(&w, CountryId(0), 0),
        0.0,
        "war invalidates bonus even before daily license cleanup"
    );
}

#[test]
fn backend_batch_789_license_ai_uses_same_duration_without_changing_selection() {
    let mut w = license_world();
    w.research.researched.iter_mut().for_each(|r| r.fill(true));
    w.research.researched[0][0] = false;
    w.research.tech_manual.fill(false);
    let selected = pick_research(&w, 0, 1936);
    assert_eq!(selected, Some(0));
    let expected = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0).unwrap();
    aoww_core::testkit::steps::research(&mut w);
    assert_eq!(w.research.current_research[0][0], Some((0, 0, expected)));
    assert_eq!(expected, 83);
}

#[test]
fn research_system_eligibility_none_and_empty_allow() {
    let w = make_test_world();
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 0), ResearchEligibility::Allowed);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 1), ResearchEligibility::Allowed);
}

#[test]
fn research_system_eligibility_allow_conditions_true_false_unknown() {
    let mut w = make_test_world();
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 2), ResearchEligibility::AllowDenied);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 3), ResearchEligibility::AllowUnknown);

    // tech_has_flag (4): initially denied
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 4), ResearchEligibility::AllowDenied);
    // Set flag -> immediately Allowed
    w.script_vars.flags[0].insert("special_research_unlocked".into());
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 4), ResearchEligibility::Allowed);
    // Clear flag -> immediately denied again
    w.script_vars.flags[0].remove("special_research_unlocked");
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 4), ResearchEligibility::AllowDenied);
}

#[test]
fn research_system_eligibility_structural_checks_priority() {
    let mut w = make_test_world();

    // Prerequisites: tech_prereq_child (6) requires tech_prereq_base (5)
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 6), ResearchEligibility::PrerequisiteMissing);
    w.research.researched[0][5] = true;
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 6), ResearchEligibility::Allowed);

    // Already researched priority
    w.research.researched[0][6] = true;
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 6), ResearchEligibility::AlreadyResearched);

    // XOR blocked: research tech_xor_b (8) blocks tech_xor_a (7)
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 7), ResearchEligibility::Allowed);
    w.research.researched[0][8] = true;
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 7), ResearchEligibility::XorBlocked);
}

#[test]
fn research_system_eligibility_country_and_root_scoping() {
    let w = make_test_world();

    // GER is tag 0, POL is tag 1
    // tech_root_scope_test (9) has allow = { ROOT = { tag = GER } }
    // When checked for GER directly: ROOT is GER -> Allowed
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 9), ResearchEligibility::Allowed);
    // When checked for POL directly: ROOT is POL -> AllowDenied
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(1), 9), ResearchEligibility::AllowDenied);

    // Using research_eligibility_in_scope: root=GER, country=POL -> ROOT is GER -> Allowed
    assert_eq!(aoww_core::testkit::steps::research_eligibility_in_scope(&w, 0, CountryId(1), 9), ResearchEligibility::Allowed);
    // Using research_eligibility_in_scope: root=POL, country=GER -> ROOT is POL -> AllowDenied
    assert_eq!(aoww_core::testkit::steps::research_eligibility_in_scope(&w, 1, CountryId(0), 9), ResearchEligibility::AllowDenied);
}

#[test]
fn research_system_eligibility_invalid_inputs_no_panic() {
    let w = make_test_world();
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(9999), 0), ResearchEligibility::Invalid);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 9999), ResearchEligibility::Invalid);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(9999), 9999), ResearchEligibility::Invalid);
}

#[test]
fn research_system_command_accepts_allowed() {
    let mut w = make_test_world();
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 0), ResearchEligibility::Allowed);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    assert_eq!(w.research.current_research[0][0].map(|r| r.0), Some(0));
    assert!(w.research.tech_manual[0]);
}

#[test]
fn research_system_command_rejects_denied_and_unknown() {
    let mut w = make_test_world();
    let checksum_before = aoww_core::sim::world_day::checksum(&w);
    // tech 2 has allow = { always = no }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 2 })],
    );
    assert_eq!(w.research.current_research[0].first().copied().flatten(), None);
    assert!(!w.research.tech_manual[0]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum_before);

    // tech 3 has unknown condition
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 3 })],
    );
    assert_eq!(w.research.current_research[0].first().copied().flatten(), None);
    assert!(!w.research.tech_manual[0]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum_before);
}

#[test]
fn research_system_command_rejects_busy_in_other_slot() {
    let mut w = make_test_world();
    // Start tech 0 in slot 0
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    assert_eq!(w.research.current_research[0][0].map(|r| r.0), Some(0));

    // Attempting to research tech 0 in slot 1 is rejected
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 1, tech: 0 })],
    );
    assert_eq!(w.research.current_research[0].get(1).copied().flatten(), None);
}

#[test]
fn research_system_command_slot_replacement_works() {
    let mut w = make_test_world();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    assert_eq!(w.research.current_research[0][0].map(|r| r.0), Some(0));

    // Replace slot 0 with tech 1
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 1 })],
    );
    assert_eq!(w.research.current_research[0][0].map(|r| r.0), Some(1));
}

#[test]
fn research_system_command_preserves_continuation_if_allow_changes_later() {
    let mut w = make_test_world();
    // tech 4 requires flag
    w.script_vars.flags[0].insert("special_research_unlocked".into());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 4 })],
    );
    assert_eq!(w.research.current_research[0][0].map(|r| r.0), Some(4));

    // Flag removed later
    w.script_vars.flags[0].remove("special_research_unlocked");
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 4), ResearchEligibility::AllowDenied);

    // Research in slot 0 continues!
    aoww_core::testkit::steps::research(&mut w);
    assert_eq!(w.research.current_research[0][0].map(|r| (r.0, r.1)), Some((4, 1)));
}

#[test]
fn research_system_ai_pick_research_filters_allowed() {
    let mut w = make_test_world();
    // Give tech 2 (denied) huge ai_weight
    let st = Arc::get_mut(&mut w.st).unwrap();
    let mut techs = (*st.tech.techs).to_vec();
    techs[2].ai_weight = 1000.0; // tech_allow_denied
    techs[0].ai_weight = 100.0; // tech_allowed_no_allow: clearly the best of the allowed
    st.tech = Arc::new(TechData { techs, id_to_index: st.tech.id_to_index.clone() });

    // AI must NOT pick tech 2, must pick allowed tech 0
    let picked = pick_research(&w, 0, 1936);
    assert_eq!(picked, Some(0));
}

/// Leaves only techs 0 (weight 11) and 1 (weight 10) researchable, otherwise alike.
fn two_equal_techs() -> World {
    let mut w = make_test_world();
    for t in [2, 3, 4, 5, 6, 7, 8, 9] {
        w.research.researched[0][t] = true;
    }
    let st = Arc::get_mut(&mut w.st).unwrap();
    let mut techs = (*st.tech.techs).to_vec();
    for (t, weight) in techs[..2].iter_mut().zip([11.0, 10.0]) {
        t.ai_weight = weight;
        t.ai_will_do = None;
        t.start_year = 1936;
    }
    st.tech = Arc::new(TechData { techs, id_to_index: st.tech.id_to_index.clone() });
    let st = Arc::get_mut(&mut w.st).unwrap();
    Arc::make_mut(&mut st.defines).ai_research_truncation = 1.0;
    w
}

fn with_strategy(w: &mut World, text: &str) {
    let rules = aoww_data::game_rules::from_texts(&[], &[text.to_owned()]);
    Arc::get_mut(&mut w.st).unwrap().game_rules = Arc::new(rules);
}

#[test]
fn research_ai_follows_the_strategy_weight_and_the_forced_technology() {
    let mut w = two_equal_techs();
    let (a, b) = (w.st.tech.techs[0].id.clone(), w.st.tech.techs[1].id.clone());
    // Truncation 1.0 keeps only the best score.
    assert_eq!(pick_research(&w, 0, 1936), Some(0));
    with_strategy(&mut w, &format!("S = {{ ai_strategy = {{ type = research_weight_factor id = {b} value = 100 }} }}"));
    assert_eq!(pick_research(&w, 0, 1936), Some(1), "+100% on the second technology");
    with_strategy(
        &mut w,
        &format!(
            "S = {{ ai_strategy = {{ type = research_weight_factor id = {b} value = 100 }} ai_strategy = {{ type = research_tech id = {a} value = 1 }} }}"
        ),
    );
    assert_eq!(pick_research(&w, 0, 1936), Some(0), "research_tech beats any weight");
    with_strategy(&mut w, &format!("S = {{ enable = {{ always = no }} ai_strategy = {{ type = research_tech id = {b} value = 1 }} }}"));
    assert_eq!(pick_research(&w, 0, 1936), Some(0), "a plan whose enable fails says nothing");
}

#[test]
fn research_ai_ai_will_do_modifiers_and_dates_move_the_score() {
    let mut w = two_equal_techs();
    let modifier = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse("factor = 10 modifier = { factor = 3 always = yes } modifier = { factor = 100 always = no }").0,
        &Default::default(),
    );
    let st = Arc::get_mut(&mut w.st).unwrap();
    let mut techs = (*st.tech.techs).to_vec();
    techs[1].ai_will_do = Some(modifier);
    st.tech = Arc::new(TechData { techs, id_to_index: st.tech.id_to_index.clone() });
    assert_eq!(pick_research(&w, 0, 1936), Some(1), "only the modifier that holds applies, tripling the base");
    // A technology dated years ahead is divided down; one long overdue is multiplied up.
    let st = Arc::get_mut(&mut w.st).unwrap();
    let mut techs = (*st.tech.techs).to_vec();
    techs[1].start_year = 1938;
    st.tech = Arc::new(TechData { techs, id_to_index: st.tech.id_to_index.clone() });
    assert_eq!(pick_research(&w, 0, 1936), Some(0), "two years ahead costs more than the triple gains");
    let st = Arc::get_mut(&mut w.st).unwrap();
    let mut techs = (*st.tech.techs).to_vec();
    techs[1].start_year = 1936 + 5;
    st.tech = Arc::new(TechData { techs, id_to_index: st.tech.id_to_index.clone() });
    assert_eq!(pick_research(&w, 0, 1936), Some(0), "beyond MAX_AHEAD_RESEARCH_PENALTY years it is not considered");
}

#[test]
fn research_system_ai_pick_research_empty_when_all_denied() {
    let mut w = make_test_world();
    // Mark all allowed techs as researched
    w.research.researched[0][0] = true;
    w.research.researched[0][1] = true;
    w.research.researched[0][5] = true;
    w.research.researched[0][6] = true;
    w.research.researched[0][7] = true;
    w.research.researched[0][8] = true;
    w.research.researched[0][9] = true;
    // Remaining unresearched: tech 2 (always = no), tech 3 (unknown), tech 4 (flag missing)
    assert_eq!(pick_research(&w, 0, 1936), None);
}

#[test]
fn research_system_preview_does_not_mutate_state_or_bonuses() {
    let mut w = make_test_world();
    w.research.research_bonuses[0].push(ResearchBonus {
        bonus: 1.0,
        uses: 2,
        technologies: vec!["tech_allowed_no_allow".into()],
        categories: vec![],
    });
    let checksum_before = aoww_core::sim::world_day::checksum(&w);
    let days1 = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0);
    let days2 = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0);
    assert_eq!(days1, days2);
    assert!(days1.is_some());
    assert_eq!(w.research.research_bonuses[0][0].uses, 2);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum_before);
}

#[test]
fn research_system_preview_returns_none_for_non_allowed() {
    let w = make_test_world();
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 2), None); // Denied
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 3), None); // Unknown
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 6), None); // PrerequisiteMissing
}

#[test]
fn research_system_preview_matches_actual_research_days_with_bonus() {
    let mut w = make_test_world();
    w.research.research_bonuses[0].push(ResearchBonus { bonus: 1.0, uses: 1, technologies: vec![], categories: vec!["infantry".into()] });
    let preview = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0).expect("eligible");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    let actual_days = w.research.current_research[0][0].expect("research started").2;
    assert_eq!(preview, actual_days);
}

#[test]
fn research_system_bonus_consumption_exact_count() {
    let mut w = make_test_world();
    // Case A: uses = 1 is removed after research starts
    w.research.research_bonuses[0].push(ResearchBonus {
        bonus: 0.5,
        uses: 1,
        technologies: vec!["tech_allowed_no_allow".into()],
        categories: vec![],
    });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    assert!(w.research.research_bonuses[0].is_empty(), "bonus with uses=1 was consumed and removed");

    // Case B: uses = 2 decrements to 1
    w.research.research_bonuses[0].push(ResearchBonus {
        bonus: 0.5,
        uses: 2,
        technologies: vec!["tech_allowed_empty_allow".into()],
        categories: vec![],
    });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 1, tech: 1 })],
    );
    assert_eq!(w.research.research_bonuses[0].len(), 1);
    assert_eq!(w.research.research_bonuses[0][0].uses, 1);

    // Case C: rejected command (allow denied) consumes ZERO bonus
    let bonus_before = w.research.research_bonuses[0].clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 2 })],
    );
    assert_eq!(w.research.research_bonuses[0].len(), bonus_before.len());
    assert_eq!(w.research.research_bonuses[0][0].uses, bonus_before[0].uses);
}

#[test]
fn research_system_invalid_and_repeated_commands_preserve_bonus_and_checksum() {
    let mut w = make_test_world();
    w.research.research_bonuses[0].push(ResearchBonus { bonus: 0.5, uses: 2, technologies: vec![], categories: vec![] });
    let before = aoww_core::sim::world_day::checksum(&w);
    for (owner, slot, tech) in [(u16::MAX, 0, 0), (0, u8::MAX, 0), (0, 0, u16::MAX)] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(owner), slot, tech })],
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert_eq!(w.research.research_bonuses[0][0].uses, 2);
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    let started = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(w.research.research_bonuses[0][0].uses, 1);
    for slot in [0, 1] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot, tech: 0 })],
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), started);
        assert_eq!(w.research.research_bonuses[0][0].uses, 1);
    }
}

#[test]
fn research_system_bonus_matches_first_in_list_not_specificity() {
    let mut w = make_test_world();
    w.research.research_bonuses[0] = vec![
        ResearchBonus { bonus: 0.5, uses: 1, technologies: vec![], categories: vec![] },
        ResearchBonus { bonus: 1.0, uses: 1, technologies: vec!["tech_allowed_no_allow".into()], categories: vec![] },
    ];
    assert_eq!(matching_research_bonus(&w, 0, 0).unwrap().0, 0);
    let days = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 0 })],
    );
    assert_eq!(w.research.current_research[0][0].unwrap().2, days);
    assert_eq!(w.research.research_bonuses[0].len(), 1);
    assert_eq!(w.research.research_bonuses[0][0].bonus, 1.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn research_system_real_vanilla_tech_allow_denied_across_all_entry_points() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();

    // 1. supersonic_small_airframe has allow = { always = no }
    let supersonic = w.st.tech.index("supersonic_small_airframe").expect("real-data fixture contains denied airframe");

    // Unified eligibility
    assert_eq!(
        aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), supersonic),
        ResearchEligibility::AllowDenied
    );

    // Script can_research trigger
    let trigger_script = script("can_research = supersonic_small_airframe");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &trigger_script, ger), Some(false));

    // Player command rejected, slots and manual flag untouched
    let slot_before = w.research.current_research[ger as usize].first().cloned();
    let manual_before = w.research.tech_manual[ger as usize];
    let checksum_before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(ger), slot: 0, tech: supersonic })],
    );
    assert_eq!(w.research.current_research[ger as usize].first().cloned(), slot_before);
    assert_eq!(w.research.tech_manual[ger as usize], manual_before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum_before);

    // AI never picks supersonic_small_airframe
    for _ in 0..5 {
        let picked = pick_research(&w, ger as usize, 1936);
        assert_ne!(picked, Some(supersonic));
    }

    // 2. A real available technology; never silently skip the positive case.
    let inf = (0..w.st.tech.techs.len() as u16)
        .find(|&t| aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), t) == ResearchEligibility::Allowed)
        .expect("GER has an eligible real technology");
    {
        let preview = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(ger), inf).expect("preview days available");
        let id = w.st.tech.techs[inf as usize].id.clone();
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("can_research = {id}")), ger), Some(true));

        // Start research -> total_days matches preview
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(ger), slot: 0, tech: inf })],
        );
        assert_eq!(w.research.current_research[ger as usize][0].unwrap().0, inf);
        assert_eq!(w.research.current_research[ger as usize][0].unwrap().2, preview);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_data_every_technology_allow_block_resolves_without_unknown() {
    let Some((mut w, data)) = testkit::real_world(aoww_core::sim::WarMode::None) else {
        return;
    };
    let allow_count = w.st.tech.techs.iter().filter(|t| t.allow.as_ref().is_some_and(|a| !a.items.is_empty())).count();
    assert!(allow_count >= 130, "expected >= 130 tech allow blocks in real data, got {allow_count}");

    for c in 0..w.st.n_countries as u16 {
        for (idx, t) in w.st.tech.techs.iter().enumerate() {
            let tech_idx = idx as u16;
            assert_ne!(
                aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(c), tech_idx),
                ResearchEligibility::AllowUnknown,
                "country {c} tech {} resolved to AllowUnknown",
                t.id
            );
            if let Some(allow) = &t.allow
                && !allow.items.is_empty()
            {
                assert!(
                    aoww_core::testkit::steps::eval_tech_allow(&w, allow, c, CountryId(c)).is_some(),
                    "country {c} tech {} allow block evaluated to None",
                    t.id
                );
            }
        }
    }

    // Verify a multi-condition special-project-gated tech transitions AllowDenied -> Allowed.
    let ger = data.tag("GER").expect("GER exists");
    let (target_idx, target_prereqs, target_xor) =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .find(|(_, t)| t.id == "sp_artillery_rocket_assisted_projectiles_tech")
            .map(|(i, t)| (i as u16, t.prerequisites.clone(), t.xor.clone()))
            .expect("sp_artillery_rocket_assisted_projectiles_tech exists in real data");
    w.research.researched[ger as usize][target_idx as usize] = false;
    for x in target_xor {
        w.research.researched[ger as usize][x as usize] = false;
    }
    for p in target_prereqs {
        w.research.researched[ger as usize][p as usize] = true;
    }
    let rockets = w.st.tech.index("experimental_rockets").expect("experimental_rockets exists");
    w.research.researched[ger as usize][rockets as usize] = false;
    assert_eq!(
        aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), target_idx),
        ResearchEligibility::AllowDenied
    );
    w.research.researched[ger as usize][rockets as usize] = true;
    assert_eq!(
        aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), target_idx),
        ResearchEligibility::AllowDenied
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("complete_special_project = sp:sp_land_super_heavy_howitzer"), ger);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), target_idx), ResearchEligibility::Allowed);
}

#[test]
fn a_short_resource_puts_the_technology_that_raises_it_first() {
    let mut w = make_test_world();
    let tech = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech);
    tech.techs[5].ai_weight = 100.0;
    for i in [1, 2] {
        tech.techs[i].ai_weight = 0.1;
    }
    tech.techs[1].country_modifiers.add("local_resources_steel_factor", 0.1);
    tech.techs[2].allow = None;
    tech.techs[2].country_modifiers.add("local_resources_factor", 0.1);
    w.research.current_research.iter_mut().for_each(Vec::clear);
    let pick = |w: &World| pick_research(w, 0, 1936).unwrap();
    let steel = aoww_core::sim::res::STEEL;
    let short = |w: &mut World, lack: f32, mined: i32| {
        w.commerce.trade.res_shortage[0][steel] = lack;
        w.commerce.trade.res_production[0][steel] = mined;
    };

    assert_eq!(pick(&w), 5, "without a shortage the weights decide");
    short(&mut w, 0.5, 9);
    assert_eq!(pick(&w), 5, "too little of it is mined for a level to add a unit");
    short(&mut w, 0.5, 10);
    assert_eq!(pick(&w), 1, "the first technology in load order that raises the short resource");
    w.research.current_research[0] = vec![Some((1, 0, 100))];
    assert_eq!(pick(&w), 5, "one such technology at a time");
    w.research.current_research[0].clear();
    w.research.researched[0][1] = true;
    assert_eq!(pick(&w), 2, "the general factor raises it too");
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech).techs[2].start_year = 1937;
    assert_eq!(pick(&w), 5, "not ahead of its year");
}

#[test]
fn research_ai_takes_the_paratrooper_technology_by_plan_weight_or_at_war_from_1940() {
    let mut w = two_equal_techs();
    // Technology 1 is the paratrooper technology; technology 0 would win on weight.
    let st = Arc::get_mut(&mut w.st).unwrap();
    let mut techs = (*st.tech.techs).to_vec();
    techs[1].id = "paratroopers".into();
    st.tech = Arc::new(TechData { techs, id_to_index: st.tech.id_to_index.clone() });
    assert_eq!(pick_research(&w, 0, 1938), Some(0), "peace, no plan: the better score wins");
    with_strategy(&mut w, "S = { ai_strategy = { type = research_weight_factor id = paratroopers value = 5 } }");
    assert_eq!(pick_research(&w, 0, 1938), Some(0), "a weight below 100% is only a weight (here 5%)");
    with_strategy(&mut w, "S = { ai_strategy = { type = research_weight_factor id = paratroopers value = 100 } }");
    assert_eq!(pick_research(&w, 0, 1938), Some(1), "a plan weighting it by 100% takes it before the war");
    with_strategy(&mut w, "S = { }");
    declare_war(&mut w, CountryId(0), CountryId(1));
    assert_eq!(pick_research(&w, 0, 1939), Some(0), "at war but before 1940");
    assert_eq!(pick_research(&w, 0, 1940), Some(1), "at war from 1940");
}
