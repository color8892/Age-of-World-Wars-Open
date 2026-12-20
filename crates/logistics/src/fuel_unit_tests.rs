use super::*;

#[test]
fn national_debit_keeps_the_fractional_carry() {
    let (mut fuel, mut carry) = (3i64, 0u32);
    assert_eq!(national_available(fuel, carry), 3_000_000);
    assert_eq!(debit_national(&mut fuel, &mut carry, 1_500_000), 1_500_000);
    assert_eq!((fuel, carry), (2, 500_000));
    assert_eq!(national_available(fuel, carry), 1_500_000);
    assert_eq!(debit_national(&mut fuel, &mut carry, 9_000_000), 1_500_000);
    assert_eq!((fuel, carry), (0, 0));
    assert_eq!(national_available(-4, 0), 0);
}

#[test]
fn micro_handles_normal_negative_non_finite_and_saturation() {
    assert_eq!(micro(0.0), 0);
    assert_eq!(micro(-5.0), 0);
    assert_eq!(micro(f64::NAN), 0);
    assert_eq!(micro(f64::INFINITY), 0);
    assert_eq!(micro(f64::NEG_INFINITY), 0);
    assert_eq!(micro(1.5), 1_500_000);
    assert_eq!(micro(0.000_000_6), 1);
    assert_eq!(micro(1e30), u64::MAX);
}

#[test]
fn apportion_distributes_by_largest_remainder_and_handles_edge_cases() {
    assert_eq!(apportion(100, &[]), Vec::<u64>::new());
    assert_eq!(apportion(100, &[0, 0, 0]), vec![0, 0, 0]);
    assert_eq!(apportion(0, &[10, 20]), vec![0, 0]);
    // Excess total clamps to sum of requests.
    assert_eq!(apportion(100, &[10, 20]), vec![10, 20]);
    // Equal remainders break ties by lowest index.
    assert_eq!(apportion(7, &[10, 10, 10]), vec![3, 2, 2]);
    // Larger remainder wins.
    assert_eq!(apportion(1, &[1, 3]), vec![0, 1]);
}

#[test]
fn division_fuel_activity_rate_respects_state_precedence() {
    let mults = DivisionFuelActivityMultipliers {
        naval_transfer: 0.2,
        strategic_deployment: 0.3,
        combat: 1.0,
        movement: 0.5,
        training: 0.4,
        idle: 0.05,
    };
    let base = DivisionFuelActivityInput {
        in_airborne_transit: false,
        at_sea: false,
        moving: false,
        fighting: false,
        training: false,
        strategic: false,
    };

    assert_eq!(division_fuel_activity_rate(base, mults), mults.idle as f64);
    assert_eq!(division_fuel_activity_rate(DivisionFuelActivityInput { training: true, ..base }, mults), mults.training as f64);
    assert_eq!(
        division_fuel_activity_rate(DivisionFuelActivityInput { moving: true, training: true, ..base }, mults),
        mults.movement as f64
    );
    assert_eq!(division_fuel_activity_rate(DivisionFuelActivityInput { fighting: true, ..base }, mults), mults.combat as f64);
    assert_eq!(
        division_fuel_activity_rate(DivisionFuelActivityInput { fighting: true, moving: true, ..base }, mults),
        mults.combat as f64 + mults.movement as f64
    );
    assert_eq!(
        division_fuel_activity_rate(DivisionFuelActivityInput { strategic: true, fighting: true, ..base }, mults),
        mults.strategic_deployment as f64
    );
    assert_eq!(
        division_fuel_activity_rate(DivisionFuelActivityInput { at_sea: true, strategic: true, ..base }, mults),
        mults.naval_transfer as f64
    );
    assert_eq!(division_fuel_activity_rate(DivisionFuelActivityInput { in_airborne_transit: true, at_sea: true, ..base }, mults), 0.0);
}

#[test]
fn naval_fuel_activity_rate_covers_all_missions_and_states() {
    let rates = NavalFuelActivityRates {
        combat_cost: 2.0,
        hold_movement_cost: 0.8,
        on_base_cost: 0.1,
        strike_force_on_base_mult: 0.5,
        mission_costs: [0.1, 0.4, 1.2, 0.5, 0.6, 0.3, 0.35, 0.7, 0.0, 0.9],
    };
    let base = NavalFuelActivityInput {
        mission: NavalFuelMissionKind::Patrol,
        moved: false,
        fighting: false,
        refit_transit: false,
        on_friendly_port_idle: false,
        has_target_zone: true,
    };

    assert_eq!(naval_fuel_activity_rate(NavalFuelActivityInput { fighting: true, ..base }, &rates), 2.0);
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::Hold, moved: true, ..base }, &rates),
        rates.hold_movement_cost as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { refit_transit: true, moved: true, ..base }, &rates),
        rates.hold_movement_cost as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::StrikeForce, moved: true, ..base }, &rates),
        rates.mission_costs[2] as f64
    );
    assert!(
        (naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::StrikeForce, moved: false, ..base }, &rates)
            - 0.1_f32 as f64 * 0.5_f32 as f64)
            .abs()
            < 1e-12
    );
    assert_eq!(
        naval_fuel_activity_rate(
            NavalFuelActivityInput { mission: NavalFuelMissionKind::Training, has_target_zone: false, ..base },
            &rates
        ),
        rates.mission_costs[7] as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(
            NavalFuelActivityInput { mission: NavalFuelMissionKind::NavalInvasionSupport, on_friendly_port_idle: true, ..base },
            &rates
        ),
        rates.on_base_cost as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::NavalInvasionSupport, ..base }, &rates),
        rates.mission_costs[9] as f64
    );
    assert_eq!(naval_fuel_activity_rate(NavalFuelActivityInput { has_target_zone: false, ..base }, &rates), rates.on_base_cost as f64);
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::Hold, ..base }, &rates),
        rates.on_base_cost as f64
    );
    assert_eq!(naval_fuel_activity_rate(base, &rates), rates.mission_costs[1] as f64);
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::ConvoyRaiding, ..base }, &rates),
        rates.mission_costs[3] as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::ConvoyEscort, ..base }, &rates),
        rates.mission_costs[4] as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::MineLaying, ..base }, &rates),
        rates.mission_costs[5] as f64
    );
    assert_eq!(
        naval_fuel_activity_rate(NavalFuelActivityInput { mission: NavalFuelMissionKind::MineSweeping, ..base }, &rates),
        rates.mission_costs[6] as f64
    );
}
