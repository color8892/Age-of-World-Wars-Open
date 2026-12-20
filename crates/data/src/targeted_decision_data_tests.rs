use super::*;

#[test]
fn targeted_decision_data_rejects_existing_directory_without_game_data() {
    assert!(matches!(TargetedDecisionData::load(Path::new("scripts")), Err(LoadError::InvalidPath(_))));
}

#[test]
fn targeted_decision_data_fixture_country_targets() {
    let src = r#"
        category_a = {
            decision_invite = {
                icon = generic_tank
                cost = 50
                fire_only_once = yes
                targets = { GER FRA ENG }
                complete_effect = { add_political_power = 10 }
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/test.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert_eq!(r.category_id, "category_a");
    assert_eq!(r.decision_id, "decision_invite");
    assert_eq!(r.target_kind, TargetKind::Country);
    assert_eq!(r.cost, DecisionCost::Points(50));
    assert!(r.fire_only_once);

    let desc = r.describe_targets();
    assert_eq!(
        desc.candidate,
        TargetCandidate::LiteralCountryTags { tags: vec!["GER".into(), "FRA".into(), "ENG".into()], unresolved: vec![] }
    );
    assert_eq!(desc.target_kind, TargetKind::Country);
    assert!(!desc.has_conflict);
}

#[test]
fn targeted_decision_data_fixture_state_target_yes() {
    let src = r#"
        category_b = {
            decision_state = {
                icon = generic_state
                state_target = yes
                target_trigger = {
                    FROM = { is_capital = yes }
                }
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/state_test.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert_eq!(r.state_target, StateTargetKind::Yes);
    assert_eq!(r.target_kind, TargetKind::State);
    assert!(r.target_trigger.is_some());

    let desc = r.describe_targets();
    assert_eq!(desc.candidate, TargetCandidate::StateScope { filter: None });
    assert_eq!(desc.target_kind, TargetKind::State);
    assert!(desc.dynamic_trigger_requires_runtime_scope);
}

#[test]
fn targeted_decision_data_fixture_array() {
    let src = r#"
        category_c = {
            decision_core = {
                target_array = ROOT.core_states
                state_target = yes
            }
            decision_allies = {
                target_array = allies
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/array_test.txt", src);
    assert_eq!(data.records.len(), 2);

    let r_allies = data.find_record("category_c", "decision_allies").unwrap();
    assert_eq!(r_allies.target_kind, TargetKind::Unknown);
    assert_eq!(
        r_allies.describe_targets().candidate,
        TargetCandidate::NamedArray { name: "allies".into(), target_kind: TargetKind::Unknown }
    );

    let r_core = data.find_record("category_c", "decision_core").unwrap();
    assert_eq!(r_core.target_kind, TargetKind::State);
    assert_eq!(
        r_core.describe_targets().candidate,
        TargetCandidate::NamedArray { name: "ROOT.core_states".into(), target_kind: TargetKind::State }
    );
}

#[test]
fn targeted_decision_data_fixture_unknown_dynamic_target() {
    let src = r#"
        category_dyn = {
            decision_dynamic = {
                targets = { ROOT FROM event_target:enemy_leader }
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/dyn_test.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert_eq!(r.target_kind, TargetKind::Unknown);

    let desc = r.describe_targets();
    assert_eq!(desc.target_kind, TargetKind::Unknown);
    assert_eq!(desc.unresolved, vec!["ROOT".to_string(), "FROM".to_string(), "event_target:enemy_leader".to_string()]);
    match desc.candidate {
        TargetCandidate::DynamicOrUnknown { reason: _, unresolved } => {
            assert_eq!(unresolved.len(), 3);
        }
        other => panic!("Expected DynamicOrUnknown, got {other:?}"),
    }
}

#[test]
fn targeted_decision_data_fixture_nested_fake_target_exclusion() {
    let src = r#"
        cat_plain = {
            regular_decision = {
                cost = 25
                complete_effect = {
                    # Nested targets inside complete_effect must NOT trigger targeted recognition
                    targets = { GER }
                    target_trigger = { always = yes }
                }
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/fake_nested.txt", src);
    assert_eq!(data.records.len(), 0);
    assert_eq!(data.scanned_untargeted_count, 1);
}

#[test]
fn targeted_decision_data_fixture_variable_cost_and_days() {
    let src = r#"
        cat_vars = {
            variable_decision = {
                targets = { GER }
                cost = my_custom_cost_var
                days_remove = my_remove_duration_var
                days_re_enable = my_reenable_cd_var
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/vars_test.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert_eq!(r.cost, DecisionCost::Variable("my_custom_cost_var".into()));
    assert_eq!(r.cost.points(), None);
    assert_eq!(r.cost.variable(), Some("my_custom_cost_var"));

    assert_eq!(r.days_remove, DecisionDays::Variable("my_remove_duration_var".into()));
    assert_eq!(r.days_remove.days(), None);

    assert_eq!(r.days_re_enable, DecisionDays::Variable("my_reenable_cd_var".into()));
}

#[test]
fn targeted_decision_data_preserves_dynamic_days_and_does_not_guess_array_type() {
    let data = TargetedDecisionData::from_str(
        "fixture/dynamic.txt",
        r#"
        cat = {
            timed = { targets = { GER } days_remove = { base = 10 modifier = { factor = 2 } } }
            ambiguous = { target_array = countries_or_states }
            state = { state_target = yes target_array = countries_or_states }
        }
    "#,
    );
    let timed = data.find_record("cat", "timed").unwrap();
    assert!(matches!(timed.days_remove, DecisionDays::Script(_)));
    assert_eq!(timed.days_remove.days(), None);
    assert_eq!(data.find_record("cat", "ambiguous").unwrap().target_kind, TargetKind::Unknown);
    let state = data.find_record("cat", "state").unwrap();
    assert_eq!(state.target_kind, TargetKind::State);
    assert!(!state.describe_targets().has_conflict);
}

#[test]
fn targeted_decision_data_fixture_mission_vs_decision_distinction() {
    let src = r#"
        cat_mix = {
            my_regular_decision = {
                targets = { ITA }
                cost = 10
            }
            my_targeted_mission = {
                targets = { ITA }
                days_mission_timeout = 180
                selectable_mission = yes
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/mix_test.txt", src);
    assert_eq!(data.records.len(), 2);

    let dec = data.find_record("cat_mix", "my_regular_decision").unwrap();
    assert_eq!(dec.item_type, DecisionItemType::Decision);
    assert!(!dec.is_mission());

    let mission = data.find_record("cat_mix", "my_targeted_mission").unwrap();
    assert_eq!(mission.item_type, DecisionItemType::Mission);
    assert!(mission.is_mission());
    assert!(mission.selectable_mission);
    assert_eq!(mission.days_mission_timeout, DecisionDays::Days(180));
}

#[test]
fn targeted_decision_data_fixture_duplicate_sources() {
    let src1 = r#"
        shared_cat = {
            dup_decision = {
                targets = { GER }
                allowed = { tag = FRA }
            }
        }
    "#;
    let src2 = r#"
        shared_cat = {
            dup_decision = {
                targets = { SOV }
                allowed = { tag = ENG }
            }
        }
    "#;

    let mut data = TargetedDecisionData::default();
    let mut duplicate_tracker = std::collections::BTreeMap::new();
    data.parse_decision_file_into("file_a.txt", src1, &mut duplicate_tracker);
    data.parse_decision_file_into("file_b.txt", src2, &mut duplicate_tracker);

    for ((cat_id, dec_id), entries) in duplicate_tracker {
        if entries.len() > 1 {
            data.duplicates.push(DuplicateDefinitionInfo { category_id: cat_id, decision_id: dec_id, sources: entries });
        }
    }

    assert_eq!(data.records.len(), 2);
    assert_eq!(data.duplicates.len(), 1);
    let dup = &data.duplicates[0];
    assert_eq!(dup.category_id, "shared_cat");
    assert_eq!(dup.decision_id, "dup_decision");
    assert_eq!(dup.sources.len(), 2);
    assert_eq!(dup.sources[0].source_file, "file_a.txt");
    assert_eq!(dup.sources[1].source_file, "file_b.txt");
    assert!(dup.sources[0].gate.is_some());
    assert!(dup.sources[1].gate.is_some());
}

#[test]
fn targeted_decision_data_fixture_constants() {
    let src = r#"
        @cost_val = 75
        @days_val = 30
        cat_const = {
            const_decision = {
                targets = { GER }
                cost = @cost_val
                days_remove = @days_val
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/consts.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert_eq!(r.cost, DecisionCost::Points(75));
    assert_eq!(r.days_remove, DecisionDays::Days(30));
}

#[test]
fn targeted_decision_data_fixture_missing_and_empty_conditions() {
    let src = r#"
        cat_empty = {
            empty_cond_decision = {
                targets = { JAP }
                allowed = { }
                # visible and available omitted completely
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/empty.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert!(r.allowed.is_some());
    assert!(r.visible.is_none());
    assert!(r.available.is_none());
}

#[test]
fn targeted_decision_data_fixture_effects_retention() {
    let src = r#"
        cat_effects = {
            complex_decision = {
                targets = { GER }
                complete_effect = {
                    set_country_flag = test_flag
                    hidden_effect = {
                        random_list = {
                            50 = { add_political_power = 20 }
                            50 = { add_command_power = 10 }
                        }
                    }
                }
                cancel_effect = {
                    clr_country_flag = test_flag
                }
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/effects.txt", src);
    assert_eq!(data.records.len(), 1);
    let r = &data.records[0];
    assert!(r.complete_effect.is_some());
    assert!(r.cancel_effect.is_some());
    let ce = r.complete_effect.as_ref().unwrap();
    assert_eq!(ce.get_str("set_country_flag"), Some("test_flag"));
    assert!(ce.get("hidden_effect").is_some());
}

#[test]
fn targeted_decision_data_fixture_illegal_target_diagnostic() {
    let src = r#"
        cat_illegal = {
            bad_state_target = {
                state_target = { invalid block }
            }
            conflict_targets = {
                state_target = yes
                targets = { GER ENG }
            }
        }
    "#;
    let data = TargetedDecisionData::from_str("fixture/illegal.txt", src);
    assert_eq!(data.records.len(), 2);

    let bad = data.find_record("cat_illegal", "bad_state_target").unwrap();
    assert!(matches!(bad.state_target, StateTargetKind::Invalid(_)));

    let conflict = data.find_record("cat_illegal", "conflict_targets").unwrap();
    let desc = conflict.describe_targets();
    assert!(desc.has_conflict);
    assert!(matches!(desc.candidate, TargetCandidate::Conflict { .. }));

    assert!(data.diagnostics.iter().any(|d| d.kind == DiagnosticKind::IllegalStateTarget));
    assert!(data.diagnostics.iter().any(|d| d.kind == DiagnosticKind::TargetConflict));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn targeted_decision_data_real_aat_mio_germany() {
    let Some(game_dir) = crate::pdx::test_game_dir() else { return };
    let game_dir = game_dir.as_path();
    let data = TargetedDecisionData::load(game_dir).expect("Failed to load game-data");

    // Locate invite_GER_henschel_organization in aat_mio_decisions.txt
    let rec = data
        .records
        .iter()
        .find(|r| r.decision_id == "invite_GER_henschel_organization")
        .expect("invite_GER_henschel_organization should be loaded from aat_mio_decisions.txt");

    assert_eq!(rec.category_id, "foreign_mio_decisions_category");
    assert!(rec.source_file.ends_with("aat_mio_decisions.txt"));
    assert_eq!(rec.target_kind, TargetKind::Country);
    assert_eq!(rec.cost, DecisionCost::Points(50));
    assert!(rec.fire_only_once);

    match &rec.targets {
        TargetsValue::List(list) => {
            assert_eq!(list, &["GER"]);
        }
        other => panic!("Expected TargetsValue::List([GER]), got {other:?}"),
    }

    assert!(rec.complete_effect.is_some());
    assert!(!rec.raw_body.items.is_empty());

    let desc = rec.describe_targets();
    assert_eq!(desc.candidate, TargetCandidate::LiteralCountryTags { tags: vec!["GER".into()], unresolved: vec![] });
    assert_eq!(desc.target_kind, TargetKind::Country);
    assert!(!desc.has_conflict);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn targeted_decision_data_real_state_target() {
    let Some(game_dir) = crate::pdx::test_game_dir() else { return };
    let game_dir = game_dir.as_path();
    let data = TargetedDecisionData::load(game_dir).expect("Failed to load game-data");

    // Locate invite_to_org in African_Union_decisions.txt
    let rec = data
        .records
        .iter()
        .find(|r| r.decision_id == "invite_to_org" && r.category_id == "african_union_category")
        .expect("invite_to_org should be loaded from African_Union_decisions.txt");

    assert_eq!(rec.state_target, StateTargetKind::Yes);
    assert_eq!(rec.target_kind, TargetKind::State);
    assert!(rec.target_trigger.is_some());
    assert!(rec.target_root_trigger.is_some());
    assert!(!rec.raw_body.items.is_empty());

    let desc = rec.describe_targets();
    assert_eq!(desc.candidate, TargetCandidate::StateScope { filter: None });
    assert_eq!(desc.target_kind, TargetKind::State);
    assert!(desc.dynamic_trigger_requires_runtime_scope);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn targeted_decision_data_real_summary_report() {
    let Some(game_dir) = crate::pdx::test_game_dir() else { return };
    let game_dir = game_dir.as_path();
    let data = TargetedDecisionData::load(game_dir).expect("Failed to load game-data");
    let stats = data.summary_statistics();

    println!("=== Real Data Targeted Decisions Summary ===");
    println!("Total targeted records:       {}", stats.total_targeted);
    println!("  Country targeted:           {}", stats.country_targeted);
    println!("  State targeted:             {}", stats.state_targeted);
    println!("  Unknown/dynamic targeted:   {}", stats.unknown_targeted);
    println!("Missions count:               {}", stats.missions_count);
    println!("Decisions count:              {}", stats.decisions_count);
    println!("Scanned untargeted count:     {}", stats.scanned_untargeted);
    println!("Unresolved targets count:     {}", stats.unresolved_targets_count);
    println!("Duplicate definitions count:  {}", stats.duplicates_count);
    println!("Diagnostics count:            {}", stats.diagnostics_count);
    for d in &data.diagnostics {
        println!("  Diagnostic: [{:?}] in {} (cat: {:?}, dec: {:?}): {}", d.kind, d.source_file, d.category_id, d.decision_id, d.message);
    }
    println!("============================================");

    assert!(stats.total_targeted > 0, "Expected at least 1 targeted decision in vanilla data");
    assert!(stats.country_targeted > 0, "Expected country targeted decisions");
    assert!(stats.state_targeted > 0, "Expected state targeted decisions");
    assert!(stats.scanned_untargeted > 0, "Expected untargeted decisions");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn targeted_decision_data_real_writes_summary_file() {
    let Some(game_dir) = crate::pdx::test_game_dir() else { return };
    let game_dir = game_dir.as_path();
    let data = TargetedDecisionData::load(game_dir).expect("Failed to load game-data");
    let stats = data.summary_statistics();

    let out_dir = Path::new("target/verification/targeted-decision-data");
    std::fs::create_dir_all(out_dir).expect("Failed to create verification output directory");

    let mut out = String::new();
    out.push_str("schema_version: 1\n");
    out.push_str(&format!("total_targeted_decisions: {}\n", stats.total_targeted));
    out.push_str(&format!("country_targeted: {}\n", stats.country_targeted));
    out.push_str(&format!("state_targeted: {}\n", stats.state_targeted));
    out.push_str(&format!("unknown_dynamic_targeted: {}\n", stats.unknown_targeted));
    out.push_str(&format!("missions_count: {}\n", stats.missions_count));
    out.push_str(&format!("decisions_count: {}\n", stats.decisions_count));
    out.push_str(&format!("scanned_untargeted_count: {}\n", stats.scanned_untargeted));
    out.push_str(&format!("unresolved_targets_count: {}\n", stats.unresolved_targets_count));
    out.push_str(&format!("duplicate_definitions_count: {}\n", stats.duplicates_count));
    out.push_str(&format!("diagnostics_count: {}\n", stats.diagnostics_count));

    out.push_str("\n--- Key Verified Samples ---\n");
    if let Some(r) = data.find_record("foreign_mio_decisions_category", "invite_GER_henschel_organization") {
        out.push_str(&format!(
            "sample_country: {}/{} source={} target_kind={:?} targets={:?} cost={:?}\n",
            r.category_id, r.decision_id, r.source_file, r.target_kind, r.targets, r.cost
        ));
    }
    if let Some(r) = data.find_record("african_union_category", "invite_to_org") {
        out.push_str(&format!(
            "sample_state: {}/{} source={} target_kind={:?} state_target={:?} has_target_trigger={}\n",
            r.category_id,
            r.decision_id,
            r.source_file,
            r.target_kind,
            r.state_target,
            r.target_trigger.is_some()
        ));
    }

    let summary_path = out_dir.join("summary.txt");
    std::fs::write(&summary_path, out).expect("Failed to write summary.txt");
}
