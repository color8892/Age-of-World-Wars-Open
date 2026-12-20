use super::*;

#[test]
fn building_project_and_war_ai_helpers_are_deterministic() {
    let conv = Project { state: 0, province: CONVERT_PROVINCE, kind: BuildingKind::MilitaryFactory, ..Default::default() };
    assert!(conv.is_conversion());
    assert_eq!(conv.cost(), MIL_FACTORY_COST / 2);

    let rail = Project { kind: BuildingKind::Railway, rail_level: 3, ..Default::default() };
    assert_eq!(rail.cost(), 170 + 260);

    assert_eq!(build_queue_allocation(20, 3), vec![15, 5, 0]);
    assert_eq!(justify_duration_days(0.25, 0.25, 0.0), 180);
    assert_eq!(guarantee_join_tension(-0.5), 10);
    assert_eq!(declare_war_tension(40, 0.5), 60);
    assert_eq!(justify_tension(20, -0.5, 0.25), 15);
    assert!(ai_calls_ally(10, 1, 2, 0.0));
    assert!(
        war_candidate_score(WarCandidateInput {
            mine: 5000,
            defender_power: 1000,
            badass: 0.0,
            defender_wars: 0,
            guarded_power: 0,
            same_ideology: false,
            ideology: Ideology::Fascism,
            eager: 0.0,
            world_tension: 500,
        })
        .is_some()
    );
}

#[test]
fn train_spoils_shares_splits_proportionally_and_assigns_remainder_to_winner() {
    let taken = [0, 30, 10, 0];
    assert_eq!(train_spoils_shares(10, &[1, 2], &taken, 2), vec![(1, 7), (2, 3)]);
    // Zero total taken falls back to equal weights with remainder to winner.
    let zero_taken = [0, 0, 0];
    assert_eq!(train_spoils_shares(10, &[0, 1, 2], &zero_taken, 1), vec![(0, 3), (1, 4), (2, 3)]);
    // Zero stock and empty enemies edge cases.
    assert_eq!(train_spoils_shares(0, &[1, 2], &taken, 1), vec![(1, 0), (2, 0)]);
    assert!(train_spoils_shares(10, &[], &taken, 1).is_empty());
    // Winner absent from enemies leaves integer floor shares without panicking.
    assert_eq!(train_spoils_shares(10, &[1, 2], &zero_taken, 9), vec![(1, 5), (2, 5)]);
}

#[test]
fn is_ai_threatened_respects_war_ideology_and_tension_thresholds() {
    assert!(is_ai_threatened(true, 0, Ideology::Democratic));
    assert!(!is_ai_threatened(false, 249, Ideology::Fascism));
    assert!(is_ai_threatened(false, 250, Ideology::Fascism));
    assert!(!is_ai_threatened(false, 249, Ideology::Communism));
    assert!(is_ai_threatened(false, 250, Ideology::Communism));
    assert!(!is_ai_threatened(false, 499, Ideology::Democratic));
    assert!(is_ai_threatened(false, 500, Ideology::Democratic));
    assert!(!is_ai_threatened(false, 499, Ideology::Neutrality));
    assert!(is_ai_threatened(false, 500, Ideology::Neutrality));
}

#[test]
fn pick_factory_slot_and_kind_orders_slots_decrements_and_switches_kind() {
    let mut slots = [
        StateBuildSlot { state: 10, free_slots: 1, has_core: false, infra: 5 },
        StateBuildSlot { state: 8, free_slots: 1, has_core: true, infra: 3 },
        StateBuildSlot { state: 4, free_slots: 1, has_core: true, infra: 3 },
        StateBuildSlot { state: 2, free_slots: 0, has_core: true, infra: 5 },
    ];
    // Best core + infra, tie-broken by lowest state id (4 before 8).
    assert_eq!(pick_factory_slot_and_kind(&mut slots, false, 10, 5, 0, 0), Some((4, BuildingKind::CivilFactory)));
    assert_eq!(slots[2].free_slots, 0);
    // Next pick is state 8; civ + queued_civ >= 2 * (mil + queued_mil).max(1) + 10 triggers MilitaryFactory.
    assert_eq!(pick_factory_slot_and_kind(&mut slots, false, 10, 0, 2, 0), Some((8, BuildingKind::MilitaryFactory)));
    // Threatened always picks MilitaryFactory.
    assert_eq!(pick_factory_slot_and_kind(&mut slots, true, 0, 10, 0, 0), Some((10, BuildingKind::MilitaryFactory)));
    // No free slots left.
    assert_eq!(pick_factory_slot_and_kind(&mut slots, false, 0, 0, 0, 0), None);
}

#[test]
fn capitulation_spoils_distributor_handles_weighted_and_zero_taken_splits() {
    let taken = [0, 2, 1];
    let dist = CapitulationSpoilsDistributor::new(&[1, 2], &taken, 1);
    assert_eq!(dist.split(10, 1), 7);
    assert_eq!(dist.split(10, 2), 3);
    assert_eq!(dist.split(0, 1), 0);

    let zero_taken = [0, 0, 0];
    let eq_dist = CapitulationSpoilsDistributor::new(&[0, 1, 2], &zero_taken, 2);
    assert_eq!(eq_dist.split(10, 0), 3);
    assert_eq!(eq_dist.split(10, 1), 3);
    assert_eq!(eq_dist.split(10, 2), 4);
}

#[test]
fn war_ai_and_queue_boundary_cases() {
    assert_eq!(build_queue_allocation(0, 2), vec![0, 0]);
    assert!(build_queue_allocation(15, 0).is_empty());
    assert_eq!(build_queue_allocation(30, 2), vec![15, 15]);

    // Ratio below ATTACK_RATIO (1800) or Democratic (aggression 0) yields None.
    assert_eq!(
        war_candidate_score(WarCandidateInput {
            mine: 1799,
            defender_power: 1000,
            badass: 0.0,
            defender_wars: 0,
            guarded_power: 0,
            same_ideology: false,
            ideology: Ideology::Fascism,
            eager: 0.0,
            world_tension: 500,
        }),
        None
    );
    assert_eq!(
        war_candidate_score(WarCandidateInput {
            mine: 5000,
            defender_power: 1000,
            badass: 0.0,
            defender_wars: 0,
            guarded_power: 0,
            same_ideology: false,
            ideology: Ideology::Democratic,
            eager: 0.0,
            world_tension: 500,
        }),
        None
    );
    // Same-ideology penalty reduces score below threshold at moderate ratio.
    assert_eq!(
        war_candidate_score(WarCandidateInput {
            mine: 2000,
            defender_power: 1000,
            badass: 0.0,
            defender_wars: 0,
            guarded_power: 0,
            same_ideology: true,
            ideology: Ideology::Fascism,
            eager: 0.0,
            world_tension: 500,
        }),
        None
    );

    assert!(!ai_calls_ally(10, 1, 2, -100.0));
    assert_eq!(guarantee_join_tension(-2.0), 0);
    assert_eq!(declare_war_tension(40, -1.5), 0);
    assert_eq!(justify_tension(20, -1.0, -0.5), 0);
    assert_eq!(justify_duration_days(-1.0, -1.0, 0.0), 1);
}
