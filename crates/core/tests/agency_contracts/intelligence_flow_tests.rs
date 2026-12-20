//! Shared intelligence preflight, trait reward and captive extraction integration.
use aoww_core::intelligence::IntelData;
use aoww_core::intelligence::OperationDef;
use aoww_core::intelligence::OperativeTraitDef;
use aoww_core::sim::Agency;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::RunningOperation;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::operative_recruitment::operative_operation_reward_factor;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::country_collaboration_raw;
use aoww_core::testkit::steps::tick_intel_source_pools;
use aoww_sim_intel::intel_sources::source_intel_levels;
use std::sync::Arc;
fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB", "CCC"], 0, 20);
    data.intel_data = Arc::new(IntelData::default());
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    w.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    w
}
fn operation(w: &mut World, id: &str) -> usize {
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let index = intel.operations.len();
    intel.operations.push(OperationDef { id: id.into(), operatives: 1, days: 1, ..Default::default() });
    index
}
fn trait_live(w: &mut World, keys: &[(&str, f32)]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operative_traits.insert(
        "flow_trait".into(),
        OperativeTraitDef { modifiers: keys.iter().map(|(k, v)| ((*k).into(), *v)).collect(), ..Default::default() },
    );
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script("create_operative_leader = { name = Skilled traits = { flow_trait flow_trait } bypass_recruitment = yes }"),
        0,
    );
}
#[test]
fn intelligence_flow_preflight_and_gui_gates_match_rescue_collaboration_cipher_and_strike() {
    let mut w = fixture();
    trait_live(&mut w, &[]);
    let rescue = operation(&mut w, "operation_rescue_operative");
    let collaboration = operation(&mut w, "operation_collaboration_government");
    let cipher = operation(&mut w, "operation_capture_cipher");
    let strike = operation(&mut w, "operation_coordinated_strike");
    w.people.agency[0].as_mut().unwrap().collaboration.push((1, 1000));
    w.people.agency[0].as_mut().unwrap().decryption.push((1, 1000));
    for index in [rescue, collaboration, cipher, strike] {
        assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), index, 1, &[0]).is_err());
        let before = aoww_core::testkit::world_bytes(&w);
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(0),
                operation: index,
                target: 1,
                operatives: vec![0],
            })],
        );
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), rescue, 1, &[0, 0]).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn intelligence_flow_collaboration_preflight_prefers_explicit_raw_zero_and_full_over_legacy() {
    let mut w = fixture();
    trait_live(&mut w, &[]);
    let collaboration = operation(&mut w, "operation_collaboration_government");
    Arc::make_mut(&mut w.st).installed_dlcs.insert("La Resistance".into());

    w.people.agency[0].as_mut().unwrap().collaboration = vec![(1, 900)];
    assert!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 100_000).unwrap());
    assert_eq!(country_collaboration_raw(&w, 0, 1).unwrap(), 100_000);
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), collaboration, 1, &[0])
            .unwrap_err()
            .to_string()
            .contains("collaboration is already complete"),
        "an explicit raw full value overrides a non-full legacy agency value"
    );

    w.people.agency[0].as_mut().unwrap().collaboration = vec![(1, 1000)];
    assert!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 0).unwrap());
    assert_eq!(country_collaboration_raw(&w, 0, 1).unwrap(), 0);
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), collaboration, 1, &[0]).is_ok(),
        "an explicit raw zero overrides a full legacy agency value"
    );
}

#[test]
fn intelligence_flow_traits_change_real_sabotage_risk_reward_and_resistance_reward() {
    let mut w = fixture();
    let sabotage = operation(&mut w, "operation_targeted_sabotage_industry");
    let boost = operation(&mut w, "operation_boost_resistance");
    let target_state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.occupation.state_resistance[target_state] = 1000;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[sabotage].risk_chance = 1.0;
    trait_live(&mut w, &[("target_sabotage_risk", -1.0), ("target_sabotage_factor", 0.5), ("boost_resistance_factor", 0.25)]);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: sabotage,
            target: 1,
            operatives: vec![0],
        })],
    );
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert_eq!(w.script_vars.country_vars[1]["targeted_sabotage_industry"], 7.5);
    assert!(w.people.agency[0].as_ref().unwrap().operatives[0].captured.is_none());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: boost,
            target: 1,
            operatives: vec![0],
        })],
    );
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert_eq!(w.occupation.state_resistance_boost[target_state], 1250);
    let op = RunningOperation { operatives: vec![0, 1], ..Default::default() };
    assert_eq!(
        operative_operation_reward_factor(&w, CountryId(0), &op, "target_sabotage_factor"),
        1.25,
        "anonymous participants count as zero and repeated traits contribute once"
    );
    assert_eq!(operative_operation_reward_factor(&w, CountryId(0), &op, "unknown_effect"), 1.0);
}
#[test]
fn intelligence_flow_tough_trait_reduces_actual_captor_extraction_once_per_day() {
    let mut w = fixture();
    trait_live(&mut w, &[("enemy_operative_intel_extraction_rate", -0.5)]);
    let visibility = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility;
    visibility.sources.pools[3].log_factor = 0.0;
    visibility.sources.pools[3].divisor = 1.0;
    let o = &mut w.people.agency[0].as_mut().unwrap().operatives[0];
    o.captured = Some(1);
    o.ready = false;
    o.days_left = 10;
    let mut unskilled = w.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut unskilled.st).intel_data).operative_traits.get_mut("flow_trait").unwrap().modifiers.clear();
    tick_intel_source_pools(&mut w);
    tick_intel_source_pools(&mut unskilled);
    for (skilled, base) in source_intel_levels(&w, 1, 0, 3).into_iter().zip(source_intel_levels(&unskilled, 1, 0, 3)) {
        assert!((skilled - base * 0.5).abs() < 0.000002);
    }
    aoww_core::testkit::assert_world_unchanged!(w, tick_intel_source_pools(&mut w));
}
#[test]
fn intelligence_flow_retirement_clears_geographic_posts_and_preparations() {
    let mut w = fixture();
    trait_live(&mut w, &[]);
    let def = operation(&mut w, "operation_infiltrate_civilian");
    let target_state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    let capital = w.st.states[target_state as usize].capital as usize;
    Arc::make_mut(&mut w.st).vp[capital] = 15;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target: 1,
            state: target_state,
            operatives: vec![0],
        })],
    );
    assert!(w.people.agency[0].as_ref().unwrap().operations.iter().any(|op| op.def == u16::MAX));
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 })],
    );
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert!(w.intel.network_state.networks.iter().all(|n| n.agents.is_empty()));
    trait_live(&mut w, &[]);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: def,
            target: 1,
            operatives: vec![0],
        })],
    );
    assert!(aoww_core::sim::cmd_intelligence::can_cancel_operation(&w, CountryId(0), def, 1).is_ok());
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 })],
    );
    assert!(aoww_core::sim::cmd_intelligence::can_cancel_operation(&w, CountryId(0), def, 1).is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary operative trait data")]
fn intelligence_flow_real_trait_catalog_effects_have_explicit_consumers() {
    let dir = aoww_core::testkit::game_dir().expect("installed game data");
    let intel = aoww_core::intelligence::load(&dir).unwrap();
    for (id, key, value) in [
        ("operative_commando", "target_sabotage_risk", -0.25),
        ("operative_commando", "target_sabotage_factor", 0.25),
        ("operative_demolition_expert", "boost_resistance_factor", 0.25),
        ("operative_tough", "enemy_operative_intel_extraction_rate", -0.5),
    ] {
        let trait_def = &intel.operative_traits[id];
        assert_eq!(trait_def.modifiers[key], value);
        assert!(!trait_def.unsupported.iter().any(|k| k == key));
    }
    assert!(!intel.operative_traits["operative_seducer"].unsupported.contains(&"own_operative_detection_chance_factor".into()));
    let mut w = fixture();
    Arc::make_mut(&mut w.st).intel_data = Arc::new(intel);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Commando traits = { operative_commando } bypass_recruitment = yes }"),
        0,
    );
    let op = RunningOperation { operatives: vec![0], ..Default::default() };
    assert_eq!(operative_operation_reward_factor(&w, CountryId(0), &op, "target_sabotage_factor"), 1.25);
}
