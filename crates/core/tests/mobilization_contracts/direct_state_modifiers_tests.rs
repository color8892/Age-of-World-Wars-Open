//! Formal script -> actual consumer regressions. SOURCE_ONLY prepared; Root runs centrally.
use aoww_core::country_ai::BuildingKind;
use aoww_core::country_ai::Project;
use aoww_core::sim::Agency;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::FULL;
use aoww_core::sim::NONE;
use aoww_core::sim::Operative;
use aoww_core::sim::ResourceSabotage;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::operative_events::ensure_operative_actor;
use aoww_core::sim::operative_events::operative_actor;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::controlled_factory_cap;
use aoww_core::testkit::scenarios::controlled_resource_bonus;
use aoww_core::testkit::scenarios::controller_occupation_penalties;
use aoww_core::testkit::scenarios::direct_enemy_supply_grant;
use aoww_core::testkit::scenarios::direct_state_capture_share;
use aoww_core::testkit::scenarios::direct_state_fort_effectiveness;
use aoww_core::testkit::scenarios::direct_state_modifier;
use aoww_core::testkit::scenarios::division_supply_need;
use aoww_core::testkit::scenarios::operative_mission_spotted_in_state;
use aoww_core::testkit::scenarios::reactor_state_modifier;
use aoww_core::testkit::scenarios::refresh_nuclear_supply;
use aoww_core::testkit::scenarios::run_build_queue;
use aoww_core::testkit::scenarios::state_energy_consumption_modifier;
use aoww_core::testkit::scenarios::trade;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::state_building_slots;
use aoww_core::testkit::steps::tick_intel_networks;
use aoww_sim_economy::trade::industrial_infrastructure_resource_bonus;
use aoww_sim_land::combat;
use std::sync::Arc;
fn apply(w: &mut World, state: usize, body: &str) {
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!("{id}={{add_state_modifier={{modifier={{{body}}}}}}}")),
        aoww_core::sim::world_map_state::state_holder(w, state),
    );
}
fn fixture() -> (World, usize, usize) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    let own = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    let other = (0..w.st.states.len())
        .find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) != aoww_core::sim::world_map_state::state_holder(&w, own))
        .unwrap();
    for s in 0..w.st.states.len() {
        let holder = aoww_core::sim::world_map_state::state_holder(&w, s);
        if holder != NONE {
            aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(holder), true);
        }
    }
    w.state_grid.state_eff.fill(FULL);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.commerce.trade.res_production = aoww_core::sim::trade::resource_production(&w);
    refresh_nuclear_supply(&mut w);
    (w, own, other)
}
fn full(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("direct-state");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    aoww_core::save::read(&path).unwrap()
}
#[test]
fn direct_state_mixed_block_duplicates_cancel_unknown_and_failure_are_atomic() {
    let (mut w, s, other) = fixture();
    let bytes = full(&w);
    for invalid in [
        "local_resources_factor=0.2 unknown_state_key=1 local_non_core_manpower=0.25",
        "local_resources_factor=0.2 state_resources_unobtainium_factor=0.5",
        "local_building_slots=2 state_production_speed_invented_building_factor=1",
        "local_building_slots=2 nonexistent_special_project_speed_factor=1",
        "local_resources_factor=0.2 local_manpower=NaN",
        "local_resources_factor=0.2 local_manpower=inf",
        "local_resources_factor > 0.2",
        "local_resources_factor={ value=0.2 }",
        "local_building_slots=2 local_resources_factor={ value=0.2 } local_non_core_manpower=0.25",
        "local_resources_factor=1000000 local_resources_factor=1000000",
    ] {
        apply(&mut w, s, invalid);
        assert!(full(&w) == bytes, "{invalid}: no persistent partial commit");
    }
    assert!(w.event_queue.script_reward_failures.iter().any(|(_, reason)| reason.contains("unknown_state_key")));
    apply(&mut w, s, "local_resources_factor=0.2 local_resources_factor=0.3");
    assert_eq!(direct_state_modifier(&w, s, "local_resources_factor"), 0.5);
    assert_eq!(direct_state_modifier(&w, other, "local_resources_factor"), 0.0);
    apply(&mut w, s, "local_resources_factor=-0.5");
    assert!(!w.state_grid.direct_state_modifiers[s].0.contains_key("local_resources_factor"));
    assert!(full(&w) == bytes, "exact cancellation preserves complete initial payload");
    let unknown = script("local_non_core_manpower=unknown_expression");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("direct_recruitment_atomic_failure".into(), unknown);
    w.state_grid.state_dynamic_mods[s].insert("direct_recruitment_atomic_failure".into());
    let __holder = CountryId(aoww_core::sim::world_map_state::state_holder(&w, s));
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, __holder, false);
    let before = full(&w);
    apply(&mut w, s, "local_building_slots=3 local_non_core_manpower=0.25");
    assert!(full(&w) == before, "failed recruit reconcile restores generic and specialized ledgers/claims/pools");
}
#[test]
fn direct_state_actual_economy_resources_energy_slots_and_repair_differ_from_zero() {
    let (base, s, other) = fixture();
    let owner = aoww_core::sim::world_map_state::state_holder(&base, s);
    let mut w = base.clone();
    let slots = state_building_slots(&base, s);
    apply(&mut w, s, "local_building_slots=4 local_building_slots_factor=0.5");
    assert_eq!(state_building_slots(&w, s), ((slots + 4) as f64 * 1.5).floor() as i32);
    assert_eq!(state_building_slots(&w, other), state_building_slots(&base, other));
    let mut w = base.clone();
    let cap = controlled_factory_cap(&base, s);
    apply(&mut w, s, "local_factories=-0.25");
    assert_eq!(controlled_factory_cap(&w, s), cap * 3 / 4, "core early-return must still consume direct local_factories");
    let mut w = base.clone();
    let before = state_energy_consumption_modifier(&base, CountryId(owner), s).unwrap();
    let infra = base.st.states[s]
        .provinces
        .iter()
        .map(|&p| {
            let p = p as usize;
            (base.st.infra[p] + base.buildings.infra_bonus[p] as i32 - base.buildings.infra_damage[p] as i32).max(0)
        })
        .max()
        .unwrap() as f64;
    apply(&mut w, s, "local_factory_energy_consumption=0.25 local_factory_energy_consumption_per_infrastructure=0.1");
    assert!((state_energy_consumption_modifier(&w, CountryId(owner), s).unwrap() - before - 0.25 - 0.1 * infra).abs() < 1e-9);
    let mut w = base.clone();
    w.resources.state_resources.fill([0; res::N]);
    w.resources.state_resources[s][res::OIL] = 100;
    let own = owner as usize;
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[own][res::OIL], 100);
    apply(
        &mut w,
        s,
        "state_resource_oil=20 temporary_state_resource_oil=-10 state_resources_oil_factor=0.5 local_resources_factor=0.1 state_resources_factor=0.2",
    );
    assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&w, s)[res::OIL], 110);
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[own][res::OIL], 198);
    assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&w, other), [0; res::N]);
    apply(
        &mut w,
        s,
        "state_resource_oil=-20 temporary_state_resource_oil=10 state_resources_oil_factor=-0.5 local_resources_factor=-0.1 state_resources_factor=-0.2",
    );
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[own][res::OIL], 100);
    let mut w = base.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.entry("industrial_complex".into()).or_default();
    let project = Project {
        state: s as u32,
        province: 0,
        target_province: 0,
        kind: BuildingKind::CivilFactory,
        progress: 0,
        repair: false,
        ..Default::default()
    };
    w.production.build_queue[own] = vec![project];
    let mut zero = w.clone();
    apply(&mut w, s, "state_production_speed_industrial_complex_factor=1");
    run_build_queue(&mut zero, owner, 100);
    run_build_queue(&mut w, owner, 100);
    assert!(zero.production.build_queue[own][0].progress > 0);
    assert_eq!(
        w.production.build_queue[own][0].progress,
        zero.production.build_queue[own][0].progress * 2,
        "actual construction CP, not a mirrored helper oracle"
    );
    let mut repair = base.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut repair.st).buildings).defs.entry("industrial_complex".into()).or_default();
    repair.buildings.state_civ_damage[s] = 1;
    repair.production.build_queue[own] = vec![Project { repair: true, ..project }];
    let mut zero = repair.clone();
    apply(&mut repair, s, "state_repair_speed_industrial_complex_factor=1");
    run_build_queue(&mut zero, owner, 100);
    run_build_queue(&mut repair, owner, 100);
    assert!(zero.production.build_queue[own][0].progress > 0);
    assert_eq!(repair.production.build_queue[own][0].progress, zero.production.build_queue[own][0].progress * 2);
}
#[test]
fn direct_state_resource_costs_include_imports_and_share_real_shortage() {
    let (mut w, s, other) = fixture();
    let owner = aoww_core::sim::world_map_state::state_holder(&w, s);
    let seller = aoww_core::sim::world_map_state::state_holder(&w, other);
    assert_ne!(owner, seller);
    w.resources.state_resources.fill([0; res::N]);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.naval.work.clear();
    w.resources.state_resources[other][res::OIL] = 100;
    w.state_grid.state_eff.fill(FULL);
    w.countries.country_mods[seller as usize].add("min_export", 0.5);
    w.commerce.trade.trade_manual.fill(true);
    trade(&mut w);
    aoww_core::sim::trade::add_trade(&mut w, aoww_types::CountryId(owner), aoww_types::CountryId(seller), res::OIL as u8);
    trade(&mut w);
    assert_eq!(w.commerce.trade.res_imported[owner as usize][res::OIL], 8);
    assert_eq!(w.commerce.trade.res_production[owner as usize][res::OIL], 0);
    apply(&mut w, s, "state_resource_cost_oil=16");
    trade(&mut w);
    assert_eq!(w.commerce.trade.res_need[owner as usize][res::OIL], 16);
    assert_eq!(w.commerce.trade.res_imported[owner as usize][res::OIL], 8);
    assert_eq!(w.commerce.trade.res_shortage[owner as usize][res::OIL], 0.5, "imported flow funds half of actual local cost");
    apply(&mut w, s, "state_resource_cost_oil=-16");
    trade(&mut w);
    assert_eq!(w.commerce.trade.res_need[owner as usize][res::OIL], 0);
}
#[test]
fn direct_state_recruitment_target_is_bounded_and_geography_changes_holder_without_regrant() {
    let (mut w, s, _) = fixture();
    let owner = aoww_core::sim::world_map_state::state_holder(&w, s);
    let population = w.st.states[s].manpower.max(0) as u64;
    let before = aoww_core::sim::state_recruitment::state_recruitment_report(&w, owner, s).unwrap().unwrap();
    apply(&mut w, s, "local_manpower=0.5 recruitable_population=0.01 recruitable_population_factor=0.2");
    let after = aoww_core::sim::state_recruitment::state_recruitment_report(&w, owner, s).unwrap().unwrap();
    assert!(after.target_micro > before.target_micro);
    assert!(after.target_micro <= population * 1_000_000);
    let claims = w.state_grid.state_recruitment[s].claims.values().sum::<u64>();
    assert!(claims <= population * 1_000_000);
    assert!(
        aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, owner, s)
            .unwrap()
            .iter()
            .any(|(key, _)| key == "local_manpower")
    );
    let other = if owner == 0 { 1 } else { 0 };
    assert!(aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, other, s).is_none());
    for &p in &w.st.states[s].provinces {
        w.controller[p as usize] = aoww_types::CountryId(other);
    }
    assert!(aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, owner, s).is_none());
    assert!(aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, other, s).is_some());
    assert_eq!(direct_state_modifier(&w, s, "local_manpower"), 0.5);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert!(w.state_grid.state_recruitment[s].claims.values().sum::<u64>() <= population * 1_000_000);
}
#[test]
fn direct_state_supply_movement_intel_and_capture_respect_actual_actor_and_state() {
    let (mut w, s, other) = fixture();
    let holder = aoww_core::sim::world_map_state::state_holder(&w, s);
    let enemy = if holder == 0 { 1 } else { 0 };
    declare_war(&mut w, CountryId(holder), CountryId(enemy));
    let p = w.st.states[s].capital;
    let q = w.st.states[other].capital;
    w.divisions = vec![
        Division { id: 20, owner: aoww_types::CountryId(enemy), loc: p, strength: FULL, ..Default::default() },
        Division { id: 10, owner: aoww_types::CountryId(enemy), loc: p, strength: FULL, ..Default::default() },
        Division { id: 30, owner: aoww_types::CountryId(holder), loc: p, strength: FULL, ..Default::default() },
    ];
    let original = division_supply_need(&w, &w.divisions[0], &[], 0);
    let intel_before = aoww_core::sim::intel_visibility::state_intel(&w, enemy, s).unwrap();
    let other_before = aoww_core::sim::intel_visibility::state_intel(&w, enemy, other).unwrap();
    assert!(intel_before.modifier_valid[0]);
    let intel_limit = w.st.intel_data.visibility.country_maximums[0];
    assert!(intel_before.levels[0] + 25.0 <= intel_limit, "fixture must allow the full local 25-point disclosure witness");
    apply(
        &mut w,
        s,
        "enemy_local_supplies=0.03 enemy_army_speed_factor=-0.5 enemy_attrition=0.2 disable_strategic_redeployment_for_controller=yes local_intel_to_enemies=0.25 equipment_capture_for_controller=0.2 equipment_capture_factor_for_controller=0.5",
    );
    assert_eq!(direct_enemy_supply_grant(&w, &w.divisions[0]), 1);
    assert_eq!(direct_enemy_supply_grant(&w, &w.divisions[1]), 2, "stable lowest ID receives the one-unit remainder");
    assert_eq!(direct_enemy_supply_grant(&w, &w.divisions[2]), 0);
    assert_eq!(division_supply_need(&w, &w.divisions[0], &[], 0), original - 1);
    let penalties = controller_occupation_penalties(&w);
    let own = combat::controller_penalty(&penalties, p, holder).unwrap();
    let hostile = combat::controller_penalty(&penalties, p, enemy).unwrap();
    assert!(own.no_rail);
    assert!(!hostile.no_rail);
    assert_eq!(hostile.speed, -0.5);
    assert_eq!(hostile.attrition, 0.2);
    assert!(combat::controller_penalty(&penalties, q, holder).is_none());
    let shown = aoww_core::sim::intel_visibility::state_intel(&w, enemy, s).unwrap();
    let control = aoww_core::sim::intel_visibility::state_intel(&w, enemy, other).unwrap();
    assert_eq!(shown.levels[0], intel_before.levels[0] + 25.0, "same actual hostile state gains the documented 25 percentage points");
    assert_eq!(shown.modifier_valid, intel_before.modifier_valid);
    assert_eq!(control.levels, other_before.levels, "another state's disclosure remains isolated");
    assert_eq!(control.modifier_valid, other_before.modifier_valid);
    assert!((direct_state_capture_share(&w, p, holder, 0.1) - 0.45).abs() < 1e-9);
    assert_eq!(direct_state_capture_share(&w, q, holder, 0.1), 0.1);
    assert_eq!(direct_state_capture_share(&w, p, enemy, 0.1), 0.1);
    apply(&mut w, s, "land_bunker_effectiveness_factor=0.5 coastal_bunker_effectiveness_factor=-0.5");
    let rows = direct_state_fort_effectiveness(&w);
    let extras = combat::CombatExtras { fort_effectiveness: &rows, ..Default::default() };
    assert_eq!(extras.state_fort_factor(p, false), 1.5);
    assert_eq!(extras.state_fort_factor(p, true), 0.5);
    assert_eq!(extras.state_fort_factor(u32::MAX, false), 1.0);
}
#[test]
fn direct_state_native_network_gain_and_occupation_daily_rates_change_real_consumers() {
    let mut data = aoww_core::testkit::grid_data(36, 3, &["AAA", "BBB", "CCC"], 0, 10);
    for state in &mut data.states {
        state.victory_points[0].1 = 15;
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(36, 3, 0)), &data, WarMode::None, 1.0);
    let s = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.people.agency[0] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target: 1,
            state: s as u16,
            operatives: vec![0],
        })],
    );
    assert!(aoww_core::sim::intel_networks::network_operative_posted(&w, CountryId(0), 1, 0));
    let mut zero = w.clone();
    apply(&mut w, s, "intel_network_gain=0.2 intel_network_gain_factor=1");
    tick_intel_networks(&mut zero);
    tick_intel_networks(&mut w);
    assert!((aoww_core::sim::intel_networks::intel_network_strength_in(&zero, CountryId(0), 1, s as u16) - 0.4).abs() < 1e-6);
    assert!((aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, s as u16) - 1.2).abs() < 1e-6);
    let (mut w, s, _) = fixture();
    let owner = aoww_core::sim::world_map_state::state_holder(&w, s);
    let occupied = if owner == 0 { 1 } else { 0 };
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(owner), false);
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(occupied), true);
    w.state_owner[s] = aoww_types::CountryId(occupied);
    declare_war(&mut w, CountryId(owner), CountryId(occupied));
    w.pools.manpower[owner as usize] = 1_000_000_000;
    w.equipment.stockpiles[owner as usize].fill(1_000_000_000);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    let mut zero = w.clone();
    apply(&mut w, s, "compliance_gain=0.1 compliance_growth=0.2 resistance_target=0.1 resistance_growth=1 required_garrison_factor=-0.25");
    aoww_core::sim::occupation::tick_occupation(&mut zero);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.state_compliance[s] > zero.occupation.state_compliance[s]);
    assert!(w.occupation.state_resistance_target[s] > zero.occupation.state_resistance_target[s]);
    apply(&mut w, s, "no_compliance_gain=yes");
    let before = w.occupation.state_compliance[s];
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_compliance[s], before);
}
#[test]
fn direct_state_complete_header_roundtrip_saved_and_unsaved_one_eight_continue_identically() {
    let (mut w, s, _) = fixture();
    apply(
        &mut w,
        s,
        "local_building_slots=2 local_resources_factor=0.2 local_factory_energy_consumption=0.1 local_manpower=0.1 local_supplies=0.1",
    );
    let bytes = full(&w);
    let mut resumed = w.clone();
    aoww_core::testkit::load_complete(&mut resumed, bytes.clone()).unwrap();
    assert!(full(&resumed) == bytes);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut resumed));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    assert!(full(&w) == full(&resumed));
    let before =
        aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, aoww_core::sim::world_map_state::state_holder(&w, s), s)
            .unwrap();
    let owner = aoww_core::sim::world_map_state::state_holder(&w, s);
    let other = if owner == 0 { 1 } else { 0 };
    let tag = w.st.tags[other as usize].clone();
    let id = w.st.states[s].id;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{tag}={{transfer_state={id}}}")), owner);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, s), other);
    assert!(aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, owner, s).is_none());
    assert_eq!(aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(&w, other, s).unwrap(), before);
}
#[test]
fn direct_state_spotted_agent_outcome_uses_native_branch_weights_after_detection_only() {
    let (base, _, s) = fixture();
    let target = aoww_core::sim::world_map_state::state_holder(&base, s);
    let owner = if target == 0 { 1 } else { 0 };
    // Explicit synthetic on_action source reproduces the local native hook's
    // base 40 capture / 5 death / 55 hiding weights, not an injected result.
    let effects = script(
        "set_temp_variable={var=capture_chance value=40} set_temp_variable={var=kill_chance value=5} set_temp_variable={var=hiding_chance value=55} random_list={ temp_var:capture_chance={capture_operative={captured_by=ROOT}} temp_var:kill_chance={kill_operative={killed_by=ROOT}} temp_var:hiding_chance={force_operative_leader_into_hiding=28} }",
    );
    let mut baseline_negative = 0;
    for day in 0..64 {
        let mut zero = base.clone();
        zero.day = day;
        zero.people.agency[owner as usize] = Some(Agency {
            created: true,
            operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }],
            ..Default::default()
        });
        Arc::make_mut(&mut Arc::make_mut(&mut zero.st).on_actions).actions.insert(
            "on_operative_on_mission_spotted".into(),
            aoww_core::on_actions::OnActionDef { effects: vec![effects.clone()], ..Default::default() },
        );
        let actor = ensure_operative_actor(&mut zero, CountryId(owner), 0).unwrap();
        let mut protected = zero.clone();
        apply(&mut protected, s, "enemy_spy_negative_status_factor=-1");
        operative_mission_spotted_in_state(&mut zero, CountryId(owner), 0, target, s, "build_intel_network");
        operative_mission_spotted_in_state(&mut protected, CountryId(owner), 0, target, s, "build_intel_network");
        assert!(
            protected.people.agency[owner as usize].as_ref().unwrap().operatives.iter().any(|op| op.slot == 0 && op.captured.is_none())
        );
        assert!(operative_actor(&protected, actor).unwrap().hiding_until_hour.is_some());
        if !zero.people.agency[owner as usize].as_ref().unwrap().operatives.iter().any(|op| op.slot == 0 && op.captured.is_none()) {
            baseline_negative += 1;
        }
    }
    assert!(baseline_negative > 0, "actual unscaled native-weight outcome control must have negative results");
}
#[cfg(feature = "real-data-tests")]
#[test]
fn native_hol_actual_state_modifier_ast_preserves_specialized_path_and_full_header() {
    fn find(s: &aoww_core::pdx::Script) -> Option<aoww_core::pdx::ScriptItem> {
        for item in &s.items {
            if item.key.as_deref() == Some("add_state_modifier") {
                return Some(item.clone());
            }
            if let Some(block) = item.value.as_block()
                && let Some(found) = find(block)
            {
                return Some(found);
            }
        }
        None
    }
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native HOL source mandatory");
    let hol = data.tag("HOL").unwrap();
    let focus = data
        .focus
        .trees
        .iter()
        .flat_map(|t| &t.focuses)
        .find(|f| f.id == "HOL_expand_the_colonial_army" || f.id == "HOL_expand_the_colonial_army_taog")
        .expect("actual native HOL focus");
    let original = find(focus.reward.as_ref().expect("native reward")).expect("native add_state_modifier AST");
    let body = original.value.as_block().unwrap().get("modifier").unwrap().as_block().unwrap();
    assert_eq!(body.get("local_non_core_manpower").and_then(|v| v.as_f64()), Some(0.25));
    let s = (0..w.st.states.len())
        .find(|&s| {
            aoww_core::sim::world_map_state::state_holder(&w, s) == hol
                && !aoww_core::sim::world_map_state::state_has_core(&w, CountryId(hol), s)
        })
        .unwrap_or_else(|| (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == hol).unwrap());
    let previous = w.state_grid.state_recruitment[s].direct_non_core;
    let outer = script(&format!("{}={{}}", w.st.states[s].id));
    let mut outer = outer;
    outer.items[0].value = aoww_core::pdx::ScriptValue::Block(aoww_core::pdx::Script { items: vec![original] });
    aoww_core::script::effect_dispatch::run_effects(&mut w, &outer, hol);
    assert_eq!(w.state_grid.state_recruitment[s].direct_non_core - previous, 250_000);
    assert!(!w.state_grid.direct_state_modifiers[s].0.contains_key("local_non_core_manpower"));
    let bytes = full(&w);
    let mut restored = w.clone();
    aoww_core::testkit::load_complete(&mut restored, bytes.clone()).unwrap();
    assert!(full(&restored) == bytes);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut restored));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    assert!(full(&w) == full(&restored));
}

#[test]
fn catalog_damage_preserves_typed_dock_and_air_fractional_sabotage_ledgers() {
    let (mut w, state, _) = fixture();
    let holder = aoww_core::sim::world_map_state::state_holder(&w, state);
    let source = w.st.states[state].id;
    w.buildings.state_dock[state] = 2;
    w.buildings.state_air_base[state] = 2;
    for id in ["dockyard", "air_base"] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("{source}={{damage_building={{type={id} damage=0.75}}}}")),
            holder,
        );
        assert_eq!(
            (w.buildings.state_dock[state], w.buildings.state_air_base[state]),
            (2, 2),
            "typed fractions cannot manufacture a whole damaged level"
        );
    }
    for id in ["dockyard", "air_base"] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("{source}={{damage_building={{type={id} damage=0.25}}}}")),
            holder,
        );
    }
    assert_eq!((w.buildings.state_dock[state], w.buildings.state_air_base[state]), (1, 1));
    for kind in [BuildingKind::Dockyard, BuildingKind::AirBase] {
        assert_eq!(
            w.strategic
                .nuclear_building_damage
                .iter()
                .filter(|r| r.state as usize == state && r.kind == kind)
                .map(|r| r.levels as u32)
                .sum::<u32>(),
            1
        );
    }
}

// Independent copy of the pre-hoist traversal and arithmetic order.
fn legacy_resource_production(w: &World) -> Vec<[i32; aoww_core::sim::res::N]> {
    let mut out = vec![[0i32; aoww_core::sim::res::N]; w.st.n_countries];
    for (i, s) in w.st.states.iter().enumerate() {
        let now = w.controller[s.capital as usize];
        if now != NONE {
            let frac = w.state_grid.state_eff[i].min(controlled_factory_cap(w, i));
            let resource_frac = (frac as f32 / FULL as f32 + controlled_resource_bonus(w, i)).clamp(0.0, 1.0);
            let mut resources = aoww_core::sim::resource_effects::state_resource_deposits(w, i);
            for cut in w.resources.resource_sabotage.iter().filter(|c| c.state as usize == i && c.until > w.day) {
                resources[cut.res as usize] = (resources[cut.res as usize] - cut.amount as i32).max(0);
            }
            for (resource, value) in resources.into_iter().enumerate() {
                let receiver = w
                    .resources
                    .resource_rights
                    .iter()
                    .find(|r| {
                        r.state as usize == i && r.grantor == now && r.resources & (1 << resource) != 0 && w.alive[r.receiver as usize]
                    })
                    .map_or(now, |r| aoww_types::CountryId(r.receiver));
                let output = &mut out[receiver.index()][resource];
                let infra = w.st.states[i]
                    .provinces
                    .iter()
                    .map(|&p| {
                        let p = p as usize;
                        (w.st.infra[p] + w.buildings.infra_bonus[p] as i32 - w.buildings.infra_damage[p] as i32).max(0)
                    })
                    .max()
                    .unwrap_or(0) as f64;
                let bonus = reactor_state_modifier(w, i, "state_resources_factor")
                    + industrial_infrastructure_resource_bonus(w, i)
                    + aoww_core::testkit::scenarios::geographic_state_modifier(w, i, "state_resources_factor")
                    + aoww_core::testkit::scenarios::geographic_state_modifier(w, i, "local_resources_factor")
                    + aoww_core::testkit::scenarios::geographic_state_modifier(
                        w,
                        i,
                        &format!("state_resources_{}_factor", res::NAMES[resource]),
                    )
                    + infra
                        * aoww_core::testkit::scenarios::geographic_state_modifier(
                            w,
                            i,
                            "local_resource_gain_efficiency_per_infrastructure",
                        );
                let produced = if bonus == 0.0 {
                    (value as f32 * resource_frac) as i32
                } else {
                    (value as f64 * resource_frac as f64 * (1.0 + bonus).max(0.0)).min(i32::MAX as f64) as i32
                };
                *output = output.saturating_add(produced);
            }
            out[now.index()][res::RUBBER] = out[now.index()][res::RUBBER].saturating_add(s.synthetic_refinery);
        }
    }
    out
}

#[test]
fn captured_catalog_fuel_storage_follows_the_actual_controller_without_a_reload() {
    use aoww_core::sim::catalog_buildings::CatalogBuilding;
    use aoww_core::testkit::scenarios::{fuel_capacity, refresh_country_mods};
    for statewide in [false, true] {
        let (mut w, state, other) = fixture();
        let capital = w.st.states[state].capital;
        let owner = w.controller[capital as usize];
        let receiver = w.controller[w.st.states[other].capital as usize];
        let site = if statewide {
            capital
        } else {
            *w.st.states[state].provinces.iter().find(|&&p| p != capital && w.controller[p as usize] == owner).unwrap()
        };
        let before = [fuel_capacity(&w, owner.index()), fuel_capacity(&w, receiver.index())];
        let def = Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.entry("storage_test".into()).or_default();
        def.country_modifiers.insert("max_fuel_building".into(), 100.0);
        w.buildings.catalog_buildings.push(CatalogBuilding {
            state: state as u32,
            province: if statewide { 0 } else { site },
            id: "storage_test".into(),
            levels: 1,
            ..Default::default()
        });
        refresh_country_mods(&mut w);
        assert_eq!(fuel_capacity(&w, owner.index()), before[0] + 100_000);
        assert_eq!(fuel_capacity(&w, receiver.index()), before[1]);
        // Keep the occupied site while the two countries are at war. The
        // ordinary peace phase will return it without another scripted flip.
        w.divisions.clear();
        w.wars.declare(owner.raw(), receiver.raw());
        w.controller[site as usize] = receiver;
        for controller in [receiver, owner] {
            if controller == owner {
                w.wars.end_all(receiver.raw());
            }
            aoww_core::sim::world_day::step_day(&mut w);
            assert_eq!(w.controller[site as usize], controller);
            if !statewide {
                assert_eq!(w.controller[capital as usize], owner);
            }
            for (c, base) in [(owner, before[0]), (receiver, before[1])] {
                assert_eq!(fuel_capacity(&w, c.index()), base + if c == controller { 100_000 } else { 0 });
            }
            let mut cold = w.clone();
            refresh_country_mods(&mut cold);
            assert_eq!(w.countries.country_mods, cold.countries.country_mods);
        }
    }
}

#[test]
fn resource_production_hoist_matches_legacy_through_live_state_changes() {
    let (mut w, state, other) = fixture();
    let owner = aoww_core::sim::world_map_state::state_holder(&w, state);
    let receiver = aoww_core::sim::world_map_state::state_holder(&w, other);
    assert_ne!(owner, receiver);
    assert!(w.alive[receiver as usize]);
    let province = *w.st.states[state].provinces.iter().find(|&&p| p != w.st.states[state].capital).unwrap();
    w.resources.state_resources.fill([0; res::N]);
    w.resources.state_resources[state] = [16_777_217, 101, 203, 307, 401, 509, 613];
    w.resources.resource_rights.clear();
    w.resources.resource_sabotage.clear();
    w.resources.timed_resource_changes.clear();

    // The exact-zero modifier path deliberately converts through f32.
    let zero = aoww_core::sim::trade::resource_production(&w);
    assert_eq!(zero, legacy_resource_production(&w));
    assert_eq!(zero[owner as usize][res::OIL], (16_777_217_i32 as f32) as i32);

    let def = Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.entry("test_resource_catalog".into()).or_default();
    def.state_modifiers.insert("state_resources_oil_factor".into(), 0.75);
    def.state_modifiers.insert("local_resource_gain_efficiency_per_infrastructure".into(), 0.015);
    w.buildings.catalog_buildings.push(aoww_core::sim::catalog_buildings::CatalogBuilding {
        state: state as u32,
        province,
        id: "test_resource_catalog".into(),
        levels: 2,
        damage_milli: 500,
        repair_speed_millionths: 0,
    });
    w.buildings.catalog_buildings.sort_by(|a, b| (a.state, a.province, &a.id).cmp(&(b.state, b.province, &b.id)));
    w.state_grid.direct_state_modifiers[state].0.insert("state_resources_factor".into(), 0.17);
    w.state_grid.direct_state_modifiers[state].0.insert("local_resources_factor".into(), -0.09);
    w.state_grid.direct_state_modifiers[state].0.insert("state_resources_oil_factor".into(), 0.35);
    w.state_grid.direct_state_modifiers[state].0.insert("local_resource_gain_efficiency_per_infrastructure".into(), 0.013);
    w.buildings.infra_bonus[province as usize] += 2;
    w.resources.resource_rights.push(aoww_core::sim::resource_effects::ResourceRight {
        grantor: owner,
        receiver,
        state: state as u32,
        resources: (1 << res::OIL) | (1 << res::STEEL),
    });
    w.resources.resource_sabotage.push(ResourceSabotage { state: state as u32, res: res::OIL as u8, amount: 27, until: 2 });
    w.resources.timed_resource_changes.push(aoww_core::sim::resource_effects::TimedResourceChange {
        state: state as u32,
        resource: res::OIL as u8,
        amount: 31,
        until: 2,
    });
    let active = aoww_core::sim::trade::resource_production(&w);
    assert_eq!(active, legacy_resource_production(&w));
    assert_eq!(active[owner as usize][res::OIL], 0, "active rights route oil to the recipient");
    assert!(active[receiver as usize][res::OIL] > 0);

    // Controller and damage changes must be read again on the next call.
    w.controller[province as usize] = aoww_types::CountryId(receiver);
    w.buildings.catalog_buildings.iter_mut().find(|r| r.id == "test_resource_catalog").unwrap().damage_milli = 1500;
    w.buildings.infra_bonus[province as usize] -= 1;
    let changed = aoww_core::sim::trade::resource_production(&w);
    assert_eq!(changed, legacy_resource_production(&w));
    assert_ne!(changed, active);

    // The exclusive day boundary drops the timed addition and sabotage.
    w.day = 2;
    let expired = aoww_core::sim::trade::resource_production(&w);
    assert_eq!(expired, legacy_resource_production(&w));
    assert_ne!(expired, changed);

    // Revoke the right and alter direct modifiers between calls.
    w.resources.resource_rights.clear();
    w.state_grid.direct_state_modifiers[state].0.clear();
    w.controller[province as usize] = aoww_types::CountryId(owner);
    let restored = aoww_core::sim::trade::resource_production(&w);
    assert_eq!(restored, legacy_resource_production(&w));
    assert_eq!(restored[receiver as usize][res::OIL], 0);
    assert!(restored[owner as usize][res::OIL] > 0);
}

#[test]
fn country_industry_repair_factor_speeds_up_repairs_and_not_construction() {
    let (base, s, _) = fixture();
    let owner = aoww_core::sim::world_map_state::state_holder(&base, s);
    let own = owner as usize;
    let mut w = base.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.entry("industrial_complex".into()).or_default();
    w.buildings.state_civ_damage[s] = 1;
    let project =
        Project { state: s as u32, province: 0, target_province: 0, kind: BuildingKind::CivilFactory, progress: 0, ..Default::default() };
    let run = |mut w: World, repair: bool, factor: f32| {
        w.production.build_queue[own] = vec![Project { repair, ..project }];
        w.countries.country_mods[own].industry_repair = factor;
        run_build_queue(&mut w, owner, 100);
        w.production.build_queue[own][0].progress
    };
    let (plain, faster) = (run(w.clone(), true, 0.0), run(w.clone(), true, 1.0));
    assert!(plain > 0);
    assert_eq!(faster, plain * 2, "repairs go twice as fast");
    assert_eq!(run(w.clone(), false, 1.0), run(w.clone(), false, 0.0), "construction is not a repair");
}

#[test]
fn global_building_slots_factor_scales_the_slots_of_the_states_a_country_holds() {
    let (mut w, s, other) = fixture();
    let base = state_building_slots(&w, s);
    assert!(base >= 4);
    let own = aoww_core::sim::world_map_state::state_holder(&w, s) as usize;
    w.countries.country_mods[own].global_building_slots = 0.5;
    assert_eq!(state_building_slots(&w, s), (base as f64 * 1.5).floor() as i32);
    assert_eq!(state_building_slots(&w, other), base, "other countries' states are unchanged");
    w.countries.country_mods[own].global_building_slots = -3.0;
    assert_eq!(state_building_slots(&w, s), 0, "never negative");
}

#[test]
fn live_refinery_and_trade_oil_reach_resource_and_fuel_totals() {
    let (mut w, state, _) = fixture();
    let country = aoww_core::sim::world_map_state::state_holder(&w, state) as usize;
    w.buildings.state_refinery[state] = 0;
    let before = aoww_core::sim::trade::resource_production(&w);
    w.buildings.state_refinery[state] = 2;
    let after = aoww_core::sim::trade::resource_production(&w);
    assert_eq!(after[country][res::RUBBER], before[country][res::RUBBER] + 2);
    w.commerce.trade.res_production.clear();
    w.pools.fuel[country] = 0;
    w.commerce.trade.res_exported.clear();
    w.commerce.trade.res_imported.clear();
    w.resources.state_resources[state][res::OIL] = 0;
    w.state_grid.state_eff[state] = FULL - 20;
    let mut with_oil = w.clone();
    with_oil.resources.state_resources[state][res::OIL] = 100;
    aoww_core::testkit::scenarios::production(&mut w);
    aoww_core::testkit::scenarios::production(&mut with_oil);
    assert_eq!(with_oil.state_grid.state_eff[state], FULL - 10);
    assert_eq!(with_oil.commerce.trade.res_production, aoww_core::sim::trade::resource_production(&with_oil));
    assert!(with_oil.pools.fuel[country] > w.pools.fuel[country]);
}

#[test]
fn building_trigger_checks_kind_and_actual_controller() {
    let (mut w, s, other) = fixture();
    let test = |w: &World, building: &str| {
        aoww_core::script::conditions::test_state_conditions(
            w,
            &script(&format!("free_building_slots = {{ building = {building} size > 0 }}")),
            s,
        )
    };
    w.buildings.state_air_base[s] = 10;
    w.buildings.state_civ[s] = 0;
    w.buildings.state_mil[s] = 0;
    w.state_owner[s] = w.state_owner[other];
    assert_ne!(w.state_owner[s].raw(), aoww_core::sim::world_map_state::state_holder(&w, s));
    assert_eq!(test(&w, "air_base"), Some(false));
    assert_eq!(test(&w, "industrial_complex"), Some(true));
    assert_eq!(test(&w, "unregistered_building"), Some(false));
    let holder = aoww_core::sim::world_map_state::state_holder(&w, s);
    w.countries.country_mods[holder as usize].global_building_slots = -1.0;
    assert_eq!(test(&w, "industrial_complex"), Some(false));
    assert_eq!(
        aoww_core::script::conditions::test_state_conditions(
            &w,
            &script("free_building_slots = { building = industrial_complex size > 0 include_locked = yes }"),
            s
        ),
        Some(true)
    );
}

#[test]
fn original_tag_loop_resolves_root_and_rejects_missing_targets() {
    let (mut w, _, _) = fixture();
    for (target, delta) in [("invalid_tag", 0), ("ROOT", 100), ("THIS", 100)] {
        let before = w.politics.political_power.clone();
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("every_country_with_original_tag = {{ original_tag_to_check = {target} add_political_power = 1 }}")),
            0,
        );
        assert_eq!(w.politics.political_power[0], before[0] + delta);
        assert_eq!(&w.politics.political_power[1..], &before[1..]);
    }
}
