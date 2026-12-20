//! Deferred v160 geographic-network, bilateral-token and migration regressions.
use aoww_core::intel_visibility::IntelCategory;
use aoww_core::intelligence::{OperationDef, OperationTokenDef};
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::World;
use aoww_core::sim::intel_networks::add_operation_token;
use aoww_core::sim::intel_networks::intel_network_state_modifier_value;
use aoww_core::sim::intel_networks::operation_token_intel_levels;
use aoww_core::sim::intel_networks::remove_operation_token;
use aoww_core::sim::intel_networks::state_intel_networks;
use aoww_core::sim::intel_networks::{GeographicNetwork, NetworkNode, completed_network_fixture};
use aoww_core::sim::{Agency, Command, CountryId, Operative, WarMode};
#[cfg(test)]
use aoww_core::testkit::steps::active_targeted_combat_modifiers;
use aoww_core::testkit::steps::network_intel_levels;
use aoww_core::testkit::steps::remove_operative;
use aoww_core::testkit::steps::set_intel_network_quiet;
use aoww_core::testkit::steps::tick_intel_networks;
use aoww_core::testkit::steps::tick_operative_mission_experience;
use std::sync::Arc;

fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(36, 3, &["AAA", "BBB", "CCC"], 0, 10);
    for state in &mut data.states {
        state.victory_points[0].1 = 15;
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(36, 3, 0)), &data, WarMode::None, 1.0);
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..3).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    for (id, category, gain) in [
        ("token_army", IntelCategory::Army, 10.0),
        ("token_contacts", IntelCategory::Army, 5.0),
        ("token_navy", IntelCategory::Navy, 10.0),
        ("token_air", IntelCategory::Air, 10.0),
        ("token_civilian", IntelCategory::Civilian, 10.0),
    ] {
        intel
            .token_defs
            .insert(id.into(), OperationTokenDef { name: id.into(), category: Some(category), intel_gain: gain, ..Default::default() });
    }
    w
}

#[test]
fn targeted_token_modifiers_follow_the_real_pair_and_consumption() {
    let mut w = fixture();
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    data.static_modifiers.insert(
        "token_combat".into(),
        vec![("attack_bonus_against".into(), 0.2), ("defense_bonus_against".into(), -0.1), ("breakthrough_bonus_against".into(), 0.3)],
    );
    data.token_defs.get_mut("token_army").unwrap().targeted_modifiers = vec!["token_combat".into()];
    assert!(add_operation_token(&mut w, CountryId(0), 1, "token_army"));
    assert!(!add_operation_token(&mut w, CountryId(0), 1, "token_army"));
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 1), (0.2, -0.1, 0.3));
    assert_eq!(active_targeted_combat_modifiers(&w, 1, 0), (0.0, 0.0, 0.0));
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 2), (0.0, 0.0, 0.0));
    assert!(add_operation_token(&mut w, CountryId(0), 2, "token_army"));
    assert!(remove_operation_token(&mut w, CountryId(0), 1, "token_army"));
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 1), (0.0, 0.0, 0.0));
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 2), (0.2, -0.1, 0.3));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).static_modifier_scripts.insert(
        "token_combat".into(),
        aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("attack_bonus_against=unresolved").0, &Default::default()),
    );
    assert!(aoww_core::sim::intel_networks::operation_token_targeted_bonus(&w, "token_army").is_err());
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 2), (0.0, 0.0, 0.0));
}
fn states(w: &World, target: u16) -> Vec<u16> {
    (0..w.st.states.len()).filter(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == target).map(|s| s as u16).collect()
}
fn control(w: &mut World, state: u16, target: u16) {
    for &p in &w.st.states[state as usize].provinces {
        w.controller[p as usize] = aoww_types::CountryId(target);
    }
}
fn assign(w: &mut World, target: u16, state: u16, slots: &[u8]) {
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target,
            state,
            operatives: slots.to_vec(),
        })],
    );
}
fn advance(w: &mut World) {
    tick_intel_networks(w);
    w.day += 1;
}
fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 0.000_001, "{actual} != {expected}");
}
fn header(w: &World) -> Header {
    aoww_core::testkit::steps::save_header(w)
}
fn section(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut header(w));
    state_intel_networks(w, &mut b);
    b.written().map_err(String::from)
}
fn restore_section(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_intel_networks(w, &mut b);
    b.done().map_err(String::from)
}
use aoww_core::testkit::script;

#[test]
fn network_anchor_requires_actual_control_native_vp_and_atomic_unique_ready_slots() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    let p = w.st.states[anchor as usize].capital as usize;
    Arc::make_mut(&mut w.st).vp[p] = 14;
    let before = aoww_core::sim::world_day::checksum(&w);
    assign(&mut w, 1, anchor, &[0]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "14 VP is below native eligibility");
    Arc::make_mut(&mut w.st).vp[p] = 15;
    let before = aoww_core::sim::world_day::checksum(&w);
    assign(&mut w, 1, anchor, &[0, 0]);
    assign(&mut w, 1, anchor, &[0, 255]);
    assign(&mut w, 0, anchor, &[0]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "batch legality is checked before any slot or anchor changes");
    assign(&mut w, 1, anchor, &[0]);
    assert!(aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    let foreign = states(&w, 2)[0];
    let before = aoww_core::sim::world_day::checksum(&w);
    assign(&mut w, 2, foreign, &[0]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "busy operative cannot be moved to another target without recall");
}

#[test]
fn network_growth_uses_land_state_distance_and_does_not_cross_wrong_control_to_an_island() {
    let mut w = fixture();
    let s = states(&w, 1);
    control(&mut w, s[2], 2);
    assign(&mut w, 1, s[0], &[0]);
    advance(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[0]), 0.4);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[1]), 0.2);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[2]), 0.0);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[3]), 0.0);
    assert!(
        aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1) > 0.0
            && aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1) < 1.0
    );
    advance(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[1]), 0.5);
}

#[test]
fn network_native_same_anchor_stacking_and_loaded_agency_modifiers_affect_actual_gain() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef {
        level_modifiers: vec![([("intel_network_gain".into(), 0.2), ("intel_network_gain_factor".into(), 1.0)]).into()],
        ..Default::default()
    });
    w.people.agency[0].as_mut().unwrap().upgrades.push((0, 1));
    assign(&mut w, 1, anchor, &[1, 0]);
    advance(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, anchor), 1.8);
    let agents = &w.intel.network_state.networks[0].agents;
    assert_eq!(agents.iter().map(|a| a.slot).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn network_lost_anchor_control_releases_agents_and_wrong_controller_nodes_decay_without_visibility() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes = vec![NetworkNode { state: anchor, strength_micro: 50_000_000 }];
    control(&mut w, anchor, 2);
    assert!(!aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    close(aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1), 0.0);
    assert_eq!(network_intel_levels(&w, CountryId(0), 1), [0.0; 4]);
    advance(&mut w);
    assert!(w.intel.network_state.networks[0].agents.is_empty());
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert_eq!(w.intel.network_state.networks[0].nodes[0].strength_micro, 40_000_000);
    control(&mut w, anchor, 1);
    advance(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, anchor), 38.25);
    assert!(w.intel.network_state.networks[0].agents.is_empty(), "retaking the anchor cannot revive the recalled operative");
}

#[test]
fn network_recall_stops_growth_preserves_residual_state_and_uses_native_out_of_range_decay() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes = vec![NetworkNode { state: anchor, strength_micro: 20_000_000 }];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecallOperatives { owner: CountryId(0), target: 1 })],
    );
    assert!(w.intel.network_state.networks[0].agents.is_empty());
    advance(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, anchor), 18.25);
    assert!(network_intel_levels(&w, CountryId(0), 1).iter().any(|n| *n > 0.0), "actual residual network persists while decaying");
}

#[test]
fn quiet_network_preserves_static_intel_blocks_passive_modifiers_roundtrips_and_resumes() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes = vec![NetworkNode { state: anchor, strength_micro: 60_000_000 }];
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    data.static_modifiers.insert(
        "intel_network_state_level_bonus".into(),
        vec![("planning_speed".into(), 0.25), ("amphibious_invasion_defence".into(), 0.3)],
    );
    data.static_modifiers.insert("intel_network_state_level_penalty".into(), vec![("max_dig_in".into(), -0.5)]);
    close(intel_network_state_modifier_value(&w, 0, anchor as usize, "planning_speed").unwrap(), 0.25);
    close(intel_network_state_modifier_value(&w, 0, anchor as usize, "amphibious_invasion_defence").unwrap(), 0.3);
    close(intel_network_state_modifier_value(&w, 1, anchor as usize, "max_dig_in").unwrap(), -0.5);
    let nodes = w.intel.network_state.networks[0].nodes.clone();
    let coverage = aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1);
    let intel = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).network;
    assert!(coverage > 0.0 && intel.iter().any(|n| *n > 0.0));
    set_intel_network_quiet(&mut w, CountryId(0), 1, true).unwrap();
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, anchor), 60.0);
    close(aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1), coverage);
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 1), 60);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).network, intel);
    for (actor, key) in [(0, "planning_speed"), (0, "amphibious_invasion_defence"), (1, "max_dig_in")] {
        close(intel_network_state_modifier_value(&w, actor, anchor as usize, key).unwrap(), 0.0);
    }
    let progress = w.intel.operative_lifecycle.progress.clone();
    tick_operative_mission_experience(&mut w, CountryId(0));
    assert_eq!(w.intel.operative_lifecycle.progress, progress, "native quiet mission grants no XP");
    tick_intel_networks(&mut w);
    let after = w.intel.network_state.clone();
    tick_intel_networks(&mut w);
    assert_eq!(w.intel.network_state, after, "same-day quiet maintenance is idempotent");
    w.day += 1;
    advance(&mut w);
    assert_eq!(w.intel.network_state.networks[0].nodes, nodes);
    let bytes = section(&mut w).unwrap();
    let mut copy = w.clone();
    copy.intel.network_state = Default::default();
    restore_section(&mut copy, bytes).unwrap();
    assert!(aoww_core::sim::intel_networks::intel_network_quiet(&copy, CountryId(0), 1));
    assert_eq!(copy.intel.network_state.networks[0].nodes, nodes);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&copy, 0, 1).network, intel);
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&copy, CountryId(0), 1), 60);
    set_intel_network_quiet(&mut copy, CountryId(0), 1, false).unwrap();
    advance(&mut copy);
    assert_ne!(copy.intel.network_state.networks[0].nodes, nodes, "resuming rebuilds/decays the maintained network normally");
    close(intel_network_state_modifier_value(&copy, 0, anchor as usize, "planning_speed").unwrap(), 0.25);
}

#[test]
fn quiet_network_retained_strength_cannot_bypass_control_pair_or_ready_slot_gates() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes = vec![NetworkNode { state: anchor, strength_micro: 60_000_000 }];
    set_intel_network_quiet(&mut w, CountryId(0), 1, true).unwrap();
    let capital = w.st.states[anchor as usize].capital as usize;
    Arc::make_mut(&mut w.st).vp[capital] = 0;
    assert!(
        !aoww_core::sim::intel_networks::network_anchor_eligible(&w, CountryId(0), 1, anchor),
        "native threshold 101 does not admit a 60-strength low-VP anchor"
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .network_rules
        .values
        .insert("INTEL_NETWORK_MIN_STRENGTH_TO_TARGET".into(), 60.0);
    assert!(
        aoww_core::sim::intel_networks::network_anchor_eligible(&w, CountryId(0), 1, anchor),
        "retained quiet strength satisfies an explicitly lower synthetic threshold"
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations.push(OperationDef {
        id: "operation_infiltrate_armed_forces_army".into(),
        network_strength: 40,
        operatives: 1,
        days: 2,
        ..Default::default()
    });
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[1]).is_ok());
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[0]).is_err(),
        "maintaining operative remains busy"
    );
    w.people.agency[0].as_mut().unwrap().operatives[1].captured = Some(1);
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[1]).is_err());
    w.people.agency[0].as_mut().unwrap().operatives[1].captured = None;
    control(&mut w, anchor, 2);
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 1), 0);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).network, [0.0; 4]);
    assert!(!aoww_core::sim::intel_networks::network_anchor_eligible(&w, CountryId(0), 1, anchor));
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[1]).is_err());
    control(&mut w, anchor, 1);
    w.alive[1] = false;
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 1), 0);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).network, [0.0; 4]);
    assert_eq!(aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1), 0.0);
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[1]).is_err());
    assert_eq!(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, u16::MAX), 0.0);
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 0), 0);
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 2), 0);
    w.alive[1] = true;
    w.alive[0] = false;
    assert_eq!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 1), 0);
    assert_eq!(network_intel_levels(&w, CountryId(0), 1), [0.0; 4]);
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[1]).is_err());
}

#[test]
fn quiet_network_operation_prepare_cancel_and_full_save_retry_preserve_maintenance() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes = vec![NetworkNode { state: anchor, strength_micro: 60_000_000 }];
    set_intel_network_quiet(&mut w, CountryId(0), 1, true).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations.push(OperationDef {
        id: "operation_infiltrate_armed_forces_army".into(),
        network_strength: 40,
        operatives: 1,
        days: 2,
        ..Default::default()
    });
    let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
        owner: CountryId(0),
        target: 1,
        operation: 0,
        operatives: vec![1],
    });
    let network = w.intel.network_state.clone();
    let intel = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).network;
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[1]).is_ok());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    assert!(w.people.agency[0].as_ref().unwrap().operations.iter().any(|o| o.def == 0 && o.operatives == [1]));
    assert_eq!(w.intel.network_state, network);
    assert!(aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    let bytes = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "duplicate preparation is atomic");
    let path = aoww_core::testkit::TempSave::new("quiet-network-operation");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut loaded, std::slice::from_ref(&command));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &loaded,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), target: 1, operation: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), target: 1, operation: 0 })],
    );
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&loaded, CountryId(0), 0, 1, &[1]).is_ok());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut loaded, &[command]);
    assert_eq!(loaded.intel.network_state, network);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&loaded, 0, 1).network, intel);
    assert_eq!(
        aoww_core::testkit::world_bytes(&loaded),
        bytes,
        "cancel and retry restores the same operation without releasing maintenance"
    );
}

#[test]
fn quiet_network_detection_uses_retained_coverage_and_only_quiet_factor_once() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes = vec![NetworkNode { state: anchor, strength_micro: 1_000_000 }];
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules;
    rules.values.insert("INTEL_NETWORK_MIN_SUB_NETWORK_SIZE_FOR_DETECTION".into(), 1000.0);
    rules.values.insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 0.01);
    rules.detection_factors[1] = 0.0;
    rules.detection_factors[2] = 1.0;
    assert_eq!(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 0.0);
    set_intel_network_quiet(&mut w, CountryId(0), 1, true).unwrap();
    let with_coverage = aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None);
    assert!(with_coverage > 0.0);
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules;
    rules.values.insert("INTEL_NETWORK_NATIONAL_COVERAGE_TO_DETECTION_CHANCE_FACTOR".into(), 0.0);
    let without_coverage = aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None);
    assert!(with_coverage > without_coverage, "quiet retains the existing national coverage score term");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules.detection_factors[2] = 2.0;
    close(
        aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None),
        without_coverage * 2.0,
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules.detection_factors[2] = 0.0;
    assert_eq!(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 0.0);
}

#[test]
fn network_capture_retirement_and_slot_reuse_cannot_restore_old_geographic_identity() {
    let mut w = fixture();
    let anchor = states(&w, 1)[0];
    assign(&mut w, 1, anchor, &[0]);
    advance(&mut w);
    w.people.agency[0].as_mut().unwrap().operatives[0].captured = Some(1);
    assert!(!aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    advance(&mut w);
    assert!(!w.people.agency[0].as_ref().unwrap().operations.iter().any(|o| o.operatives.contains(&0)));
    w.people.agency[0].as_mut().unwrap().operatives[0].captured = None;
    assign(&mut w, 1, anchor, &[0]);
    assert!(aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    assert!(remove_operative(&mut w, CountryId(0), 0));
    w.people.agency[0].as_mut().unwrap().operatives.push(Operative { slot: 0, ready: true, ..Default::default() });
    assert!(!aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    assert!(w.intel.network_state.networks.iter().all(|n| n.agents.iter().all(|a| a.slot != 0)));
}

#[test]
fn network_native_above_target_decay_does_not_count_a_disconnected_operative() {
    let mut w = fixture();
    let s = states(&w, 1);
    control(&mut w, s[2], 2);
    // The common NOperatives rating now feeds live counter-intelligence missions
    // and network ceilings from the same authoritative rule table.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules.values.insert("BASE_COUNTER_INTELLIGENCE_RATING".into(), 9.0);
    assign(&mut w, 1, s[0], &[0]);
    assign(&mut w, 1, s[3], &[1]);
    advance(&mut w);
    w.intel.network_state.networks[0].nodes =
        vec![NetworkNode { state: s[0], strength_micro: 20_000_000 }, NetworkNode { state: s[3], strength_micro: 20_000_000 }];
    advance(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[0]), 17.5);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s[3]), 17.5);
}

#[test]
fn network_coverage_consumes_actual_control_cores_vp_and_naval_base_presence() {
    let mut w = fixture();
    let s = states(&w, 1);
    control(&mut w, s[3], 2);
    w.intel.network_state.networks.push(GeographicNetwork {
        owner: 0,
        target: 1,
        last_day: Some(0),
        nodes: vec![NetworkNode { state: s[0], strength_micro: 20_000_000 }, NetworkNode { state: s[1], strength_micro: 60_000_000 }],
        ..Default::default()
    });
    close(aoww_core::sim::intel_networks::intel_network_coverage(&w, CountryId(0), 1), 0.2 * 2.0 / 3.0 + 0.6 * 2.0 / 4.0 + 0.2 * 2.0 / 3.0);
    let without = network_intel_levels(&w, CountryId(0), 1)[2];
    let p = w.st.states[s[0] as usize].capital;
    Arc::make_mut(&mut w.st).naval_bases[p as usize] = 1;
    let with = network_intel_levels(&w, CountryId(0), 1)[2];
    assert!(with > without);
    close(with / without, 25.0 / 15.0);
}

#[test]
fn target_tokens_are_nonstackable_per_pair_and_native_categories_respect_source_caps() {
    let mut w = fixture();
    assert!(add_operation_token(&mut w, CountryId(0), 1, "token_army"));
    assert!(!add_operation_token(&mut w, CountryId(0), 1, "token_army"));
    assert!(add_operation_token(&mut w, CountryId(0), 2, "token_army"));
    assert!(add_operation_token(&mut w, CountryId(0), 1, "token_contacts"));
    assert!(add_operation_token(&mut w, CountryId(0), 1, "token_navy"));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.sources.token_maximums[1] = 12.0;
    assert_eq!(operation_token_intel_levels(&w, CountryId(0), 1), [0.0, 12.0, 10.0, 0.0]);
    assert!(remove_operation_token(&mut w, CountryId(0), 1, "token_army"));
    assert!(aoww_core::sim::intel_networks::has_operation_token(&w, CountryId(0), 2, "token_army"));
    assert_eq!(operation_token_intel_levels(&w, CountryId(0), 1), [0.0, 5.0, 10.0, 0.0]);
    assert!(!add_operation_token(&mut w, CountryId(0), 0, "token_army"));
    assert!(!add_operation_token(&mut w, CountryId(0), 1, "unknown"));
}

#[test]
fn operation_preparation_and_success_consume_only_the_actual_target_token() {
    let mut w = fixture();
    completed_network_fixture(&mut w, CountryId(0), 1, &[]);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations.push(OperationDef {
        id: "operation_infiltrate_armed_forces_army".into(),
        network_strength: 40,
        operatives: 1,
        days: 1,
        required_tokens: vec!["token_army".into()],
        consumed_tokens: vec!["token_army".into()],
        awarded_tokens: vec!["token_contacts".into()],
        ..Default::default()
    });
    assert!(add_operation_token(&mut w, CountryId(0), 2, "token_army"));
    let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
        owner: CountryId(0),
        target: 1,
        operation: 0,
        operatives: vec![0],
    });
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(add_operation_token(&mut w, CountryId(0), 1, "token_army"));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operations.len(), 1);
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert!(!aoww_core::sim::intel_networks::has_operation_token(&w, CountryId(0), 1, "token_army"));
    assert!(aoww_core::sim::intel_networks::has_operation_token(&w, CountryId(0), 2, "token_army"));
    assert!(aoww_core::sim::intel_networks::has_operation_token(&w, CountryId(0), 1, "token_contacts"));
}

#[test]
fn native_forbidden_token_gate_rejects_only_repeat_infiltration_of_the_same_target() {
    let mut w = fixture();
    completed_network_fixture(&mut w, CountryId(0), 1, &["token_army"]);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations.push(OperationDef {
        id: "operation_infiltrate_armed_forces_army".into(),
        network_strength: 40,
        operatives: 1,
        days: 1,
        forbidden_tokens: vec!["token_army".into()],
        ..Default::default()
    });
    let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
        owner: CountryId(0),
        target: 1,
        operation: 0,
        operatives: vec![0],
    });
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    remove_operation_token(&mut w, CountryId(0), 1, "token_army");
    assert!(add_operation_token(&mut w, CountryId(0), 2, "token_army"));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(
        w.people.agency[0].as_ref().unwrap().operations.len(),
        1,
        "same token against a different country does not suppress this infiltration"
    );
}

#[test]
fn native_token_script_country_scope_keeps_target_identity_and_invalid_calls_atomic() {
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_operation_token = { tag = BBB token = token_army }"), 0);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_operation_token = { tag = BBB token = token_army }"), 0),
        Some(true)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_operation_token = { tag = CCC token = token_army }"), 0),
        Some(false)
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_operation_token = { tag = missing token = token_army } add_operation_token = { tag = BBB token = Unknown } add_operation_token = { tag = BBB token = token_army extra = yes }",
        ),
        0,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_operation_token = { tag = BBB token = Unknown }"), 0), None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_operation_token = { tag = BBB token = token_army }"), 0);
    assert!(!aoww_core::sim::intel_networks::has_operation_token(&w, CountryId(0), 1, "token_army"));
}

#[test]
fn network_daily_tick_is_idempotent_and_same_on_one_and_eight_worker_pools() {
    let mut initial = fixture();
    let anchor = states(&initial, 1)[0];
    assign(&mut initial, 1, anchor, &[0, 1]);
    tick_intel_networks(&mut initial);
    let before = initial.intel.network_state.clone();
    tick_intel_networks(&mut initial);
    assert_eq!(initial.intel.network_state, before);
    let run = |workers| {
        rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap().install(|| {
            let mut w = initial.clone();
            for _ in 0..3 {
                aoww_core::sim::world_day::step_day(&mut w);
            }
            let checksum = aoww_core::sim::world_day::checksum(&w);
            (w.intel.network_state, checksum)
        })
    };
    assert_eq!(run(1), run(8));
}
