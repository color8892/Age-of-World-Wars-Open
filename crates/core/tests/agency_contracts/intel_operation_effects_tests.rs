//! Integration tests; source-specific execution evidence is recorded in current status.
use aoww_core::intelligence::IntelData;
use aoww_core::intelligence::OperationDef;
use aoww_core::save::Bin;
use aoww_core::sim::Agency;
use aoww_core::sim::AirMission;
use aoww_core::sim::CipherAction;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::Operative;
use aoww_core::sim::RunningOperation;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::intel_networks::operation_token_intel_levels;
use aoww_core::sim::intel_operation_effects::CipherCompletion;
use aoww_core::sim::intel_operation_effects::CovertAttack;
use aoww_core::sim::intel_operation_effects::CovertSourcePhase;
use aoww_core::sim::intel_operation_effects::CovertStrike;
use aoww_core::sim::intel_operation_effects::DirectIntelReward;
use aoww_core::sim::intel_operation_effects::clear_intel_operation_effects_country;
use aoww_core::sim::intel_operation_effects::grant_cipher_intel;
use aoww_core::sim::intel_operation_effects::operation_reward_intel;
use aoww_core::sim::intel_operation_effects::state_intel_operation_effects;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::intel_preparation::plan_intel_preparation;
use aoww_core::testkit::scenarios::ai_coordinated_strike_command;
use aoww_core::testkit::scenarios::cipher_extra;
use aoww_core::testkit::scenarios::coordinated_strikes_hour;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::country_intel_modifier;
use aoww_core::testkit::scenarios::covert_source_error;
use aoww_core::testkit::scenarios::covert_target_provinces;
use aoww_core::testkit::scenarios::ships_at_sea_in;
use aoww_core::testkit::script;
use aoww_sim_naval_air::naval_navigation::naval_fleet_province;
use std::collections::HashMap;
use std::sync::Arc;
fn cipher_fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 20);
    let mut intel = IntelData::default();
    intel.operations.push(OperationDef {
        id:"operation_capture_cipher".into(),operatives:1,days:2,extra_chance:1.0,
        extra_outcome:Some(script("random_list = { 33 = { ROOT = { add_decryption = { target = FROM ratio = 0.5 } random_list = { 25 = { add_intel = { target = FROM civilian_intel = 10 } } 25 = { add_intel = { target = FROM army_intel = 10 } } 25 = { add_intel = { target = FROM navy_intel = 10 } } 25 = { add_intel = { target = FROM airforce_intel = 10 } } } } } 67 = { ROOT = { add_decryption = { target = FROM ratio = 0.5 } } } }")),..Default::default()});
    data.intel_data = Arc::new(intel);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.session.human_country = Some(0);
    w.people.agency[0] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    w
}
fn full_restore(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("intel-effects-r3");
    aoww_core::sim::save_state::save_to(w, &path).expect("fixture must pass the complete save writer");
    let before = std::fs::read(&path).unwrap();
    let mut loaded = w.clone();
    loaded.intel.effects = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path)
        .expect("fixture must pass complete Header reader and loaded-state validation");
    aoww_core::sim::save_state::save_to(&loaded, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before, "complete file bytes differ after load_from/save_to");
    assert_eq!(aoww_core::sim::world_day::checksum(w), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(aoww_core::testkit::world_bytes(w), aoww_core::testkit::world_bytes(&loaded));
    loaded
}

#[test]
fn native_weighted_cipher_producer_reaches_visibility_and_deduplicates_expiry() {
    let mut seen = [false; 4];
    let mut empty = false;
    let seed = cipher_fixture();
    for day in 0..1000 {
        let (_, levels) = cipher_extra(&seed.st.intel_data.operations[0], day, CountryId(0), 1).unwrap();
        if levels == [0.0; 4] {
            empty = true;
        } else {
            for i in 0..4 {
                seen[i] |= levels[i] == 10.0;
            }
        }
    }
    assert!(empty && seen.iter().all(|v| *v), "both native outer branches and all repeated-weight categories are reachable");
    let mut w = seed;
    w.day = (0..1000).find(|&day| cipher_extra(&w.st.intel_data.operations[0], day, CountryId(0), 1).unwrap().1.contains(&10.0)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: 0,
            target: 1,
            operatives: vec![0],
        })],
    );
    let before_levels = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).levels;
    w.people.agency[0].as_mut().unwrap().operations[0].days_left = 1;
    aoww_core::testkit::steps::tick_intel(&mut w);
    for i in 0..4 {
        assert!(
            (aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).levels[i] - before_levels[i] - w.intel.effects.rewards[0].levels[i])
                .abs()
                < 1e-9
        );
    }
    assert_eq!(w.intel.effects.rewards.len(), 1);
    assert_eq!(w.intel.effects.rewards[0].levels.iter().sum::<f64>(), 10.0);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).operation_rewards, w.intel.effects.rewards[0].levels);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 2).operation_rewards, [0.0; 4]);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 1, 0).operation_rewards, [0.0; 4]);
    assert!(operation_token_intel_levels(&w, CountryId(0), 1).iter().all(|v| *v == 0.0));
    assert!(w.intel.source_pools.is_empty());
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert_eq!(w.intel.effects.rewards.len(), 1);
    let mut loaded = full_restore(&w);
    let expires = w.intel.effects.rewards[0].expires_day;
    for world in [&mut w, &mut loaded] {
        world.day = expires;
        assert_eq!(aoww_core::sim::intel_visibility::country_intel(world, 0, 1).operation_rewards, [0.0; 4]);
        aoww_core::testkit::steps::tick_intel(world);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    assert!(!before.is_empty());
}
#[test]
fn direct_grant_bad_identity_amount_stacking_and_exact_duplicate_receipts() {
    let mut w = cipher_fixture();
    let op = RunningOperation { def: 0, target: 1, days_left: 0, operatives: vec![0] };
    grant_cipher_intel(&mut w, CountryId(0), &op, 0, [10.0, 0.0, 0.0, 0.0]);
    let bytes = aoww_core::testkit::world_bytes(&w);
    grant_cipher_intel(&mut w, CountryId(0), &op, 0, [10.0, 0.0, 0.0, 0.0]);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    for levels in [[f64::NAN, 0.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [101.0, 0.0, 0.0, 0.0]] {
        grant_cipher_intel(&mut w, CountryId(0), &op, 0, levels);
    }
    grant_cipher_intel(&mut w, CountryId(1), &op, 0, [10.0; 4]);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    w.intel.preparation.completions.push(aoww_core::sim::intel_preparation::OperationCompletionCount {
        owner: 0,
        def: 0,
        target: 1,
        count: 1,
    });
    grant_cipher_intel(&mut w, CountryId(0), &op, 1, [10.0, 0.0, 0.0, 0.0]);
    assert_eq!(operation_reward_intel(&w, CountryId(0), 1), [20.0, 0.0, 0.0, 0.0]);
    full_restore(&w);
    clear_intel_operation_effects_country(&mut w, CountryId(1));
    assert!(w.intel.effects.rewards.is_empty());
}
#[test]
fn cipher_selected_unsupported_tree_fails_closed() {
    let mut def =
        OperationDef { extra_outcome: Some(script("ROOT = { add_intel = { target = ROOT civilian_intel = 10 } }")), ..Default::default() };
    assert!(cipher_extra(&def, 0, CountryId(0), 1).is_none());
    def.extra_outcome = Some(script("ROOT = { add_intel = { target = FROM civilian_intel = nan } }"));
    assert!(cipher_extra(&def, 0, CountryId(0), 1).is_none());
    def.extra_outcome = Some(script("random_list = { 0 = {} }"));
    assert!(cipher_extra(&def, 0, CountryId(0), 1).is_none());
}
fn physical_strike_fixture() -> (World, usize, u32, u64, u16) {
    let tuple = aoww_core::testkit::intel_operation_physical_fixture();
    full_restore(&tuple.0);
    tuple
}

#[test]
fn explicit_coordinated_command_paid_physical_damage_replay_and_saved_continuation() {
    let (mut w, operation, wing, ship, region) = physical_strike_fixture();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(1),
            operation,
            target: 0,
            operatives: vec![0],
        })],
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(
        aoww_core::sim::intel_operation_effects::can_prepare_coordinated_strike(
            &w,
            CountryId(1),
            operation,
            0,
            &[0],
            region,
            wing,
            AirMission::PortStrike
        )
        .is_ok()
    );
    let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareCoordinatedStrike {
        owner: CountryId(1),
        operation,
        target: 0,
        operatives: vec![0],
        strategic_region: region,
        wing,
        mission: AirMission::PortStrike,
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    full_restore(&w);
    // Real daily ordering: hours spend the ordinary flight before tick_intel
    // declares war. Launch must survive the empty current-day airport store.
    let hp = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(ship)).unwrap().hp;
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    assert!(w.wars.at_war(1, 0));
    assert!(w.intel.effects.strikes[0].launched);
    assert!(!w.intel.effects.strikes[0].finished);
    assert!(w.intel.effects.strikes[0].attacks.is_empty());
    let mut loaded = full_restore(&w);
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    for world in [&mut w, &mut loaded] {
        assert!(!world.intel.effects.strikes[0].attacks.is_empty());
        assert!(world.intel.effects.strikes[0].attacks.iter().all(|a| a.fuel_micro > 0));
    }
    assert!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(ship)).unwrap().hp < hp);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    let last = w.intel.effects.strikes[0].attacks.last().unwrap().hour;
    aoww_core::testkit::assert_world_unchanged!(w, coordinated_strikes_hour(&mut w, last));
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    full_restore(&w);
}
#[test]
fn explicit_strike_rejects_wrong_region_owner_source_and_insufficient_fuel() {
    let (mut w, operation, wing, _, region) = physical_strike_fixture();
    for (owner, target, z, id) in [(1, 0, u16::MAX, wing), (1, 0, region, u32::MAX), (0, 1, region, wing), (1, 1, region, wing)] {
        assert!(
            aoww_core::sim::intel_operation_effects::can_prepare_coordinated_strike(
                &w,
                CountryId(owner),
                operation,
                target,
                &[0],
                z,
                id,
                AirMission::PortStrike
            )
            .is_err()
        );
    }
    let w2 = w.clone();
    w.pools.fuel.fill(0);
    for row in &mut w.logistics.airport_fuel_buffers {
        row.stored_micro = 0;
    }
    assert!(
        aoww_core::sim::intel_operation_effects::can_prepare_coordinated_strike(
            &w,
            CountryId(1),
            operation,
            0,
            &[0],
            region,
            wing,
            AirMission::PortStrike
        )
        .is_err()
    );
    w = w2;
    assert!(
        aoww_core::sim::intel_operation_effects::can_prepare_coordinated_strike(
            &w,
            CountryId(1),
            operation,
            0,
            &[0],
            region,
            wing,
            AirMission::StrategicBombing
        )
        .is_err()
    );
    let before = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::intel_operation_effects::coordinated_strike_choices(&w, CountryId(1));
    let _ = aoww_core::sim::intel_operation_effects::coordinated_strike_results(&w, CountryId(1));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native operation source required")]
fn installed_native_cipher_tree_and_coordinated_attack_count_are_retained() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let intel = aoww_core::intelligence::load(&root).unwrap();
    let def = &intel.operations[intel.operation_index["operation_capture_cipher"]];
    let mut seen = [false; 4];
    let mut no_grant = false;
    for day in 0..1000 {
        let (ratio, levels) = cipher_extra(def, day, CountryId(0), 1).unwrap();
        assert_eq!(ratio, 0.5);
        no_grant |= levels == [0.0; 4];
        for i in 0..4 {
            seen[i] |= levels[i] == 10.0;
        }
    }
    assert!(no_grant && seen.into_iter().all(|v| v));
    assert_eq!(intel.operations[intel.operation_index["operation_coordinated_strike"]].covert_attacks, 12);
}

#[test]
fn invalid_reward_and_attack_sections_are_rejected_without_publishing_partial_state() {
    let mut w = cipher_fixture();
    let mut rewards = vec![DirectIntelReward {
        owner: 0,
        target: 0,
        operation: 0,
        completion: 0,
        granted_day: w.day,
        expires_day: w.day + 2,
        levels: [10.0; 4],
    }];
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.vec(&mut Vec::<CipherCompletion>::new());
    writer.vec(&mut rewards);
    writer.vec(&mut Vec::<CovertStrike>::new());
    let bytes = writer.written().unwrap();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut aoww_core::save::Header::default());
    state_intel_operation_effects(&mut w, &mut reader);
    assert!(reader.done().is_err());
    assert!(w.intel.effects.rewards.is_empty());
    let (mut world, operation, wing, _, region) = physical_strike_fixture();
    let mut strikes = vec![CovertStrike {
        owner: 1,
        target: 0,
        operation: operation as u16,
        wing,
        strategic_region: region,
        launched: true,
        remaining: 11,
        prepared_day: world.day,
        next_hour: world.day as u64 * 24,
        attacks: vec![CovertAttack { hour: world.day as u64 * 24, fuel_micro: 1, sorties: 1, hull_damage: 0.0 }],
        ..Default::default()
    }];
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.vec(&mut Vec::<CipherCompletion>::new());
    writer.vec(&mut Vec::<DirectIntelReward>::new());
    writer.vec(&mut strikes);
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    state_intel_operation_effects(&mut world, &mut reader);
    assert!(reader.done().is_err());
    assert!(world.intel.effects.strikes.is_empty());
}
#[test]
fn ai_physical_selection_and_cancelled_source_receipts_do_not_reserve_a_wing_forever() {
    let (mut w, operation, wing, _, region) = physical_strike_fixture();
    let command = ai_coordinated_strike_command(&w, CountryId(1)).expect("actual existing paid mission can supply AI selection");
    assert!(
        matches!(&command,Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareCoordinatedStrike{strategic_region,wing:selected,..})if *strategic_region==region&&*selected==wing)
    );
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(1), operation, target: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(1), operation, target: 0 })],
    );
    assert!(w.intel.effects.strikes[0].finished);
    let command = ai_coordinated_strike_command(&w, CountryId(1)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.intel.effects.strikes.len(), 2);
    assert_ne!(w.intel.effects.strikes[0].completion, w.intel.effects.strikes[1].completion);
    full_restore(&w);
}
#[test]
fn country_cap_applies_to_direct_reward_stack_and_expired_receipts_do_not_refresh() {
    let mut w = cipher_fixture();
    let op = RunningOperation { def: 0, target: 1, days_left: 0, operatives: vec![0] };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.country_maximums = [25.0; 4];
    grant_cipher_intel(&mut w, CountryId(0), &op, 0, [20.0; 4]);
    grant_cipher_intel(&mut w, CountryId(0), &op, 1, [20.0; 4]);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).levels, [25.0; 4]);
    w.day += 2;
    let rows = w.intel.effects.rewards.clone();
    grant_cipher_intel(&mut w, CountryId(0), &op, 0, [20.0; 4]);
    assert_eq!(w.intel.effects.rewards, rows);
    assert_eq!(operation_reward_intel(&w, CountryId(0), 1), [0.0; 4]);
}

#[test]
fn ordinary_and_native_67_cipher_outcomes_record_completion_without_fake_direct_source() {
    for extra in [false, true] {
        let mut w = cipher_fixture();
        if extra {
            w.day =
                (0..1000).find(|&day| cipher_extra(&w.st.intel_data.operations[0], day, CountryId(0), 1).unwrap().1 == [0.0; 4]).unwrap();
        } else {
            Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[0].extra_chance = 0.0;
        }
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(0),
                operation: 0,
                target: 1,
                operatives: vec![0],
            })],
        );
        w.people.agency[0].as_mut().unwrap().operations[0].days_left = 1;
        aoww_core::testkit::steps::tick_intel(&mut w);
        assert!(aoww_core::sim::intel_operation_effects::direct_intel_rewards(&w, CountryId(0)).is_empty());
        assert!(w.intel.effects.rewards.is_empty());
        assert_eq!(w.intel.effects.cipher_completions.len(), 1);
        let op = RunningOperation { def: 0, target: 1, days_left: 0, operatives: vec![0] };
        grant_cipher_intel(&mut w, CountryId(0), &op, 0, [10.0; 4]);
        assert!(aoww_core::sim::intel_operation_effects::direct_intel_rewards(&w, CountryId(0)).is_empty());
        full_restore(&w);
    }
}
#[test]
fn naval_planning_and_consumer_share_sea_mapping_and_physical_fleet_location() {
    let (mut w, wing, ship, region) = aoww_core::testkit::scenarios::intel_operation_naval_fixture();
    let fleet = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(ship)).unwrap().fleet.unwrap();
    let province = naval_fleet_province(&w, fleet).unwrap() as usize;
    let base = w.air.wings.iter().find(|r| r.id == wing).unwrap().base_state as usize;
    let base_province = w.st.states[base].capital as usize;
    let zone = w.st.prov_sea_zone[province];
    {
        let st = Arc::make_mut(&mut w.st);
        st.prov_air_zone[province] = NONE;
        st.prov_air_zone[base_province] = region;
    }
    assert_eq!(w.st.sea_zone_air_zone[zone as usize], region);
    assert!(covert_target_provinces(&w, 0, region, AirMission::NavalStrike).contains(&province));
    assert!(covert_source_error(&w, CountryId(1), 0, region, wing, AirMission::NavalStrike, CovertSourcePhase::Launch).is_ok());
    assert!(ships_at_sea_in(&w, CountryId(1), region as usize).0.iter().any(|r| r.0 == ship));
    {
        let st = Arc::make_mut(&mut w.st);
        st.prov_air_zone[province] = region;
        st.sea_zone_air_zone[zone as usize] = NONE;
    }
    assert!(covert_target_provinces(&w, 0, region, AirMission::NavalStrike).is_empty());
    assert!(ships_at_sea_in(&w, CountryId(1), region as usize).0.is_empty());
    assert!(covert_source_error(&w, CountryId(1), 0, region, wing, AirMission::NavalStrike, CovertSourcePhase::Launch).is_err());
}

/// Native catalog + formal Core commands + shared player admission, NOT a
/// natural1936 campaign or an App Runtime/UI receipt test. Explicit midcampaign
/// fixtures are: near-complete creation/upgrade/recruit timers; researched
/// mechanical_computing; the established completed-network fixture (no tokens);
/// and counter-selected preparation/completion calendar dates. Native operation
/// definitions, outcome trees, costs, cipher keys and reward state are untouched.
#[cfg(feature = "real-data-tests")]
#[test]
fn native_ger_eng_agency_command_cipher_bonus_header_and_one_eight_journey() {
    fn file(w: &World) -> Vec<u8> {
        let path = aoww_core::testkit::TempSave::new("native-cipher-journey");
        aoww_core::sim::save_state::save_to(w, &path).expect("native journey must pass complete current Header writer");

        aoww_core::save::read(&path).unwrap()
    }
    fn restore(w: &World) -> World {
        let before = file(w);
        let mut loaded = w.clone();
        // No clearing or replacing intel_effects/cipher state to make the test pass.
        aoww_core::testkit::load_complete(&mut loaded, before.clone()).expect("complete Header reader must accept real command journey");
        let after = file(&loaded);
        assert!(before == after, "Header bytes differ: {} vs {}", before.len(), after.len());
        loaded
    }
    fn same(a: &World, b: &World) {
        assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
        let left = file(a);
        let right = file(b);
        assert!(left == right, "complete native Header/state continuation differs1/8: {} vs {}", left.len(), right.len());
    }
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native GER/ENG GameData is mandatory, never skip");
    let owner = data.tag("GER").unwrap();
    let target = data.tag("ENG").unwrap();
    let c = owner as usize;
    let unrelated = data.tag("FRA").unwrap();
    let operation = w.st.intel_data.operations.iter().position(|d| d.id == "operation_capture_cipher").expect("native cipher operation");
    let def = w.st.intel_data.operations[operation].clone();
    assert_eq!((def.operatives, def.days, def.network_strength), (2, 75, 40));
    assert_eq!((def.risk_chance, def.extra_chance), (0.2, 0.25));
    assert!(def.visible.is_some() && def.extra_outcome.is_some());
    let native_definition = format!("{def:?}");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }),
        ],
    );
    // Protect this explicit player-owned scenario from unrelated auto-management.
    w.training_state.recruit_manual[c] = true;
    w.production.build_manual[c] = true;
    w.production.production_manual[c] = true;
    w.research.tech_manual[c] = true;
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    aoww_core::sim::cmd_intelligence::can_create_agency(&w, CountryId(owner)).expect("native GER must fund actual agency creation");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CreateAgency { owner: CountryId(owner) })],
    );
    assert!(!w.people.agency[c].as_ref().unwrap().created);
    let creation = w.st.defines.agency_creation_days;
    assert!(creation > 0);
    w.people.agency[c].as_mut().unwrap().creation_days = creation - 1;
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    assert!(w.people.agency[c].as_ref().unwrap().created);
    assert!(w.st.intel_data.agencies.get(w.people.agency[c].as_ref().unwrap().def as usize).is_some(), "actual native agency identity");
    for id in ["upgrade_training_centers", "upgrade_form_department"] {
        let upgrade = w.st.intel_data.upgrades.iter().position(|u| u.id == id).expect("native prerequisite upgrade");
        aoww_core::sim::cmd_intelligence::can_upgrade_agency(&w, CountryId(owner), upgrade)
            .expect("real native civilian factory budget must admit upgrade");
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(owner), upgrade })],
        );
        assert_eq!(w.people.agency[c].as_ref().unwrap().building, Some((upgrade as u16, 0)));
        let duration = w.st.defines.agency_upgrade_days;
        assert!(duration > 0);
        w.people.agency[c].as_mut().unwrap().building.as_mut().unwrap().1 = duration - 1;
        one.install(|| aoww_core::sim::world_day::step_day(&mut w));
        assert!(w.people.agency[c].as_ref().unwrap().upgrades.iter().any(|&(u, level)| u as usize == upgrade && level == 1));
    }
    assert!(
        aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, owner) >= 2,
        "native training-center level must unlock the second slot"
    );
    for slot in [0, 1] {
        let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(owner), slot });
        let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
        let operative = w.people.agency[c]
            .as_mut()
            .unwrap()
            .operatives
            .iter_mut()
            .find(|o| o.slot == slot)
            .expect("actual recruit command created slot");
        assert!(!operative.ready);
        operative.days_left = 1; // Named/native identity is NOT fabricated.
    }
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    assert!(
        [0, 1].iter().all(|slot| w.people.agency[c]
            .as_ref()
            .unwrap()
            .operatives
            .iter()
            .any(|o| o.slot == *slot && o.ready && o.captured.is_none()))
    );
    // Explicit already-researched prerequisite, using the native catalog index
    // and the established total refresh, not a guessed technology definition.
    let technology = *w.st.tech.id_to_index.get("mechanical_computing").expect("native mechanical_computing");
    w.research.researched[c][technology as usize] = true;
    aoww_core::testkit::refresh_fixture_technology_totals(&mut w, owner);
    aoww_core::sim::intel_networks::completed_network_fixture(&mut w, CountryId(owner), target, &[]);
    assert!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(owner), target) >= def.network_strength);
    assert!(!aoww_core::sim::cryptology::cipher_fully_decrypted(&w, CountryId(owner), target));
    let slots = vec![0, 1];
    // Pick an ACTUAL native zero-material/zero-factory phase path, not a free
    // replacement definition or a forged paid bill. Other native bills remain
    // untouched; this case does not claim to test every paid phase alternative.
    let original_day = w.day;
    let mut preparation_day = None;
    for offset in 0..4096u32 {
        w.day = original_day.checked_add(offset).unwrap();
        let bill = plan_intel_preparation(&w, CountryId(owner), operation as u16, target, &slots)
            .expect("native eligible phase planner must resolve");
        if bill.equipment.is_empty() && bill.factories.is_empty() {
            preparation_day = Some(w.day);
            break;
        }
    }
    w.day = preparation_day.expect("bounded deterministic fixture needs a native free phase path, never rewrite a cost");
    aoww_core::sim::intel_networks::completed_network_fixture(&mut w, CountryId(owner), target, &[]);
    let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
        owner: CountryId(owner),
        operation,
        target,
        operatives: slots.clone(),
    });
    assert_eq!(operation_reward_intel(&w, CountryId(owner), target), [0.0; 4]);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let actual = w.people.agency[c]
        .as_ref()
        .unwrap()
        .operations
        .iter()
        .find(|op| op.def as usize == operation && op.target == target)
        .expect("World.apply must route and create the native operation")
        .clone();
    assert_eq!(actual.days_left, def.days);
    assert_eq!(actual.operatives, slots);
    let paid =
        aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(owner), operation as u16, target, &slots).unwrap();
    assert!(!paid.legacy_paid && paid.started && paid.phases.len() == def.costs.phases.len());
    assert!(
        paid.equipment.is_empty() && paid.factory_work.is_empty(),
        "selected native bill is genuinely free, not artificially marked paid"
    );
    let (risk, bonus) = aoww_core::sim::operative_recruitment::operative_operation_chances(&w, CountryId(owner), &actual, &def);
    let start = w.day;
    let (completion_day, expected_levels) = (0..512u32)
        .find_map(|offset| {
            let day = start.checked_add(offset)?;
            let roll = |kind| aoww_core::sim::world_intelligence::operation_roll(day, kind, operation as u16, target, CountryId(owner));
            if roll(aoww_core::sim::world_intelligence::OperationRoll::Risk) < f64::from(risk) {
                return None;
            }
            if roll(aoww_core::sim::world_intelligence::OperationRoll::Extra) >= f64::from(bonus) {
                return None;
            }
            let (ratio, levels) = cipher_extra(&def, day, CountryId(owner), target)?;
            (ratio == 0.5 && levels.iter().sum::<f64>() == 10.0).then_some((day, levels))
        })
        .expect("bounded deterministic completion fixture must reach the native extra-intel branch");
    // Explicit midcampaign date/near-completion fixtures. No RNG override,
    // native tree replacement, direct reward grant, decryption or CipherKey write.
    w.day = completion_day;
    w.people.agency[c]
        .as_mut()
        .unwrap()
        .operations
        .iter_mut()
        .find(|op| op.def as usize == operation && op.target == target)
        .unwrap()
        .days_left = 1;
    assert!(w.intel.effects.rewards.is_empty() && w.intel.effects.cipher_completions.is_empty());
    let mut loaded = restore(&w);
    same(&w, &loaded);
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    same(&w, &loaded);
    assert!(w.people.agency[c].as_ref().unwrap().operations.iter().all(|op| op.def as usize != operation || op.target != target));
    let rows = w
        .intel
        .effects
        .rewards
        .iter()
        .filter(|r| r.owner == owner && r.target == target && r.operation as usize == operation)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1, "real completion must create exactly one direct reward");
    let reward = rows[0];
    assert_eq!(reward.levels, expected_levels);
    assert_eq!((reward.granted_day, reward.expires_day), (completion_day, completion_day + def.days));
    assert_eq!(
        w.intel
            .effects
            .cipher_completions
            .iter()
            .filter(|r| r.owner == owner && r.target == target && r.operation as usize == operation)
            .count(),
        1
    );
    assert!(
        w.people.agency[c].as_ref().unwrap().decryption.iter().any(|&(t, value)| t == target && value == 500),
        "native extra branch itself must add the .5 cipher ratio"
    );
    assert_eq!(
        aoww_core::sim::intel_visibility::country_intel(&w, owner, target).operation_rewards,
        expected_levels,
        "actual visibility consumer must publish this operation's source"
    );
    // Same-time counterfactual from all other raw sources, with the real native
    // country factor/cap. No reward/World mutation or fake replay is a control.
    // This fixture must prove a visible direct-level increase: cap saturation,
    // unknown input or zero factor is a failed premise, never raw-only success.
    let category = aoww_core::intel_visibility::IntelCategory::ALL
        .into_iter()
        .find(|category| expected_levels[category.index()] > 0.0)
        .expect("selected native extra branch must have a positive category");
    let i = category.index();
    let observed = aoww_core::sim::intel_visibility::country_intel(&w, owner, target);
    assert!(observed.modifier_valid[i], "selected direct-intel category must have known modifiers: {category:?}");
    let country_factor = country_intel_modifier(&w, CountryId(owner), &format!("{}_intel_factor", category.modifier_prefix()))
        .expect("selected native country factor must be known");
    assert!(country_factor.is_finite());
    let factor = (1.0 + country_factor).max(0.0);
    let cap = w.st.intel_data.visibility.country_maximums[i];
    assert!(
        cap.is_finite() && cap > 0.0 && factor > 0.0,
        "native direct-intel fixture needs a positive factor/cap: category={category:?} factor={factor} cap={cap}"
    );
    // Keep the exact source-summation order used by the real direct consumer.
    let base = observed.diplomatic[i]
        + observed.cipher[i]
        + observed.legacy_crypto[i]
        + observed.air_recon[i]
        + observed.radar[i]
        + observed.combat[i]
        + observed.captured_operative[i]
        + observed.network[i]
        + observed.operation_tokens[i];
    let base_scaled = base * factor;
    let with_scaled = (base + expected_levels[i]) * factor;
    assert!(base_scaled.is_finite() && with_scaled.is_finite());
    let without_reward = base_scaled.clamp(0.0, cap);
    let expected_direct = with_scaled.clamp(0.0, cap);
    assert!(
        base_scaled < cap && expected_direct > without_reward,
        "native reward must have real headroom, not only a raw-source receipt: category={category:?} base={base} factor={factor} cap={cap} without={without_reward} expected={expected_direct}"
    );
    assert!(
        observed.direct[i] > without_reward,
        "actual country direct level must increase from the same-time no-reward counterfactual: category={category:?} actual={} without={without_reward}",
        observed.direct[i]
    );
    assert_eq!(observed.direct[i], expected_direct, "actual direct consumer must add the native reward before the country factor and cap");
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, owner, unrelated).operation_rewards, [0.0; 4]);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, target, owner).operation_rewards, [0.0; 4]);
    assert_eq!(operation_token_intel_levels(&w, CountryId(owner), target), [0.0; 4], "direct reward is not fabricated as a token");
    assert!(native_definition == format!("{:?}", w.st.intel_data.operations[operation]), "native definition/tree must remain untouched");
    let mut resumed = restore(&loaded);
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut resumed));
    same(&w, &resumed);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, owner, target).operation_rewards, expected_levels);
    assert_eq!(
        w.intel.effects.rewards.iter().filter(|r| r.owner == owner && r.target == target && r.operation as usize == operation).count(),
        1,
        "continued execution cannot grant the same completion twice"
    );
}

#[test]
fn cipher_and_agency_try_apply_matches_the_preview() {
    use aoww_core::testkit::assert_administration_matches_preview as accepted;
    let mut w = cipher_fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).upgrades.push(aoww_core::intelligence::UpgradeDef {
        id: "department".into(),
        new_operative_slots: vec![0],
        level_modifiers: vec![HashMap::from([("crypto_department_enabled".into(), 1.0)])],
        ..Default::default()
    });
    w.people.agency[0].as_mut().unwrap().upgrades = vec![(0, 1)];
    let cipher =
        |target, action| Command::Intelligence(aoww_core::sim::IntelligenceCommand::Cipher { owner: CountryId(0), target, action });
    assert!(!accepted(&w, &cipher(0, CipherAction::Start)), "own country");
    assert!(!accepted(&w, &cipher(1, CipherAction::Stop)), "no progress to stop");
    assert!(!accepted(&w, &cipher(1, CipherAction::Activate)), "no progress to activate");
    assert!(accepted(&w, &cipher(1, CipherAction::Start)));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cipher(1, CipherAction::Start)]);
    assert!(!accepted(&w, &cipher(1, CipherAction::Start)), "already being worked on");
    assert!(!accepted(&w, &cipher(1, CipherAction::Activate)), "not broken yet");
    assert!(accepted(&w, &cipher(1, CipherAction::Stop)));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cipher(1, CipherAction::Stop)]);
    assert!(!accepted(&w, &cipher(1, CipherAction::Stop)), "already stopped");
    let threshold = aoww_core::sim::cryptology::cipher_strength(&w, 1).saturating_mul(2);
    w.people.agency[0].as_mut().unwrap().ciphers[0].points = threshold;
    assert!(accepted(&w, &cipher(1, CipherAction::Activate)));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cipher(1, CipherAction::Activate)]);
    assert!(!accepted(&w, &cipher(1, CipherAction::Activate)), "already active");

    assert!(
        !accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CreateAgency { owner: CountryId(0) })),
        "agency exists"
    );
    accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CreateAgency { owner: CountryId(1) }));
    w.politics.political_power.fill(1_000_000);
    accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CreateAgency { owner: CountryId(1) }));
    assert!(
        !accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 5 })),
        "no such upgrade"
    );
    assert!(
        !accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 0 })),
        "department already at its maximum level"
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).upgrades.push(aoww_core::intelligence::UpgradeDef {
        id: "upgrade".into(),
        new_operative_slots: vec![1],
        ..Default::default()
    });
    assert!(accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 1 })));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 1 })],
    );
    assert!(
        !accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 1 })),
        "already building"
    );
    assert!(
        !accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(1), upgrade: 1 })),
        "no completed agency"
    );
}
