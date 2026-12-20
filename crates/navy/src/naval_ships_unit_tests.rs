use super::*;

#[test]
fn sea_balance_points_keep_their_integer_steps() {
    use NavalMissionKind::*;
    assert_eq!(
        [Patrol, StrikeForce, NavalInvasionSupport, ConvoyEscort, ConvoyRaiding, Inactive].map(mission_presence_weight),
        [100, 100, 80, 60, 40, 0]
    );
    // 2 capitals + 3 screens + 1 submarine = 100 + 45 + 5 = 150 raw points.
    assert_eq!(sea_balance_points(2, 3, 1, true, true, Patrol, false), 150);
    assert_eq!(sea_balance_points(2, 3, 1, true, true, Patrol, true), 187, "air dominance floors 150 * 1.25");
    assert_eq!(sea_balance_points(2, 3, 1, false, true, Patrol, false), 37, "no fuel: 25% efficiency");
    assert_eq!(sea_balance_points(2, 3, 1, false, false, Patrol, false), 18, "no fuel and hostile base: 12%, above the 10% floor");
    assert_eq!(sea_balance_points(2, 3, 1, true, true, ConvoyRaiding, false), 60);
    assert_eq!(sea_balance_points(2, 3, 1, true, true, Inactive, true), 0);
}

#[test]
fn zone_presence_into_reuses_buffers_and_matches_the_allocating_form() {
    let fleets = [
        FleetPresenceInput {
            zone: 1,
            owner: 0,
            mission_efficiency: 100,
            capitals: 2,
            screens: 0,
            submarines: 0,
            mission: NavalMissionKind::Patrol,
        },
        FleetPresenceInput {
            zone: 1,
            owner: 1,
            mission_efficiency: 50,
            capitals: 0,
            screens: 4,
            submarines: 2,
            mission: NavalMissionKind::ConvoyRaiding,
        },
        FleetPresenceInput {
            zone: 9,
            owner: 0,
            mission_efficiency: 100,
            capitals: 9,
            screens: 9,
            submarines: 9,
            mission: NavalMissionKind::Patrol,
        },
    ];
    let air = [Some((0u16, 100u16))];
    let fresh = compute_zone_naval_presence(2, 2, &fleets, &air, &[0, 0], u16::MAX);
    let mut reused = ZoneNavalPresence {
        presence: vec![vec![7; 5]; 4],
        raiders: vec![vec![7; 2]],
        escorts: Vec::new(),
        supremacy: vec![Some((3, 3)); 6],
    };
    compute_zone_naval_presence_into(&mut reused, 2, 2, &fleets, &air, &[0, 0], u16::MAX);
    assert_eq!(reused, fresh, "stale contents and shapes are fully reset");
    assert_eq!(fresh.presence[1], vec![125, 14], "zone 1: 100 * 1.25 for the air-dominant owner; (30 + 5) * 40%");
    assert_eq!(fresh.raiders[1], vec![0, 4]);
    assert_eq!(fresh.supremacy[1], Some((0, 89)));
}

#[test]
fn experience_supply_fuel_weather_and_validation_helpers() {
    assert_eq!(naval_ship_experience_level(0.5, &[0.1, 0.3, 0.7, 0.9]), 2);
    assert_eq!(naval_ship_experience_modifier(Some(1), [-0.2, 0.4]), -0.1);
    assert_eq!(naval_ship_experience_modifier(Some(3), [-0.2, 0.4]), 0.2);
    assert_eq!(naval_training_experience_cap(2, &[0.1, 0.3, 0.7, 0.9]), 0.3);

    assert!((naval_supply_ratio(0.0, [1u8, 3u8], 44, 0.0) - 0.5).abs() < 1e-12);
    assert_eq!(naval_supply_ratio(0.0, [], 0, 0.0), 1.0);
    assert!(!naval_accident_triggered(1, 10, 0.0));
}

#[test]
fn movement_modifiers_keep_f32_order_and_mitigate_only_negative_weather() {
    let country = CountryMods { naval_speed_factor: 0.183, naval_weather_penalty_factor: -0.3, ..Default::default() };
    let traits = BTreeMap::from([("naval_speed_factor".into(), 0.077f32), ("naval_weather_penalty_factor".into(), 0.08)]);
    let mut stats = ShipStats { naval_speed: 32.72, naval_weather_penalty_factor: 0.139, ..Default::default() };
    NavalSpeedTraits::read(&traits).apply(&mut stats, &country);
    for fuel in [None, Some(0), Some(379), Some(1000)] {
        for speed in [0.17f32, 0.0, -0.12, -1.5] {
            let mut expected = 32.72f32;
            expected *= (1.0f32 + (0.183f32 + 0.077)).max(0.0);
            if let Some(ratio) = fuel {
                expected *= (1.0f32 - 0.473 * (1.0 - f32::from(ratio) / 1000.0)).max(0.0);
            }
            let modifier = 0.139f32 + (-0.3f32 + 0.08);
            let effect = if speed < 0.0 { speed * (1.0 + modifier).max(0.0) } else { speed };
            expected *= (1.0 + effect).max(0.0);
            let weather = NavalWeatherModifiers { speed, ..Default::default() };
            assert_eq!(movement_speed(&stats, fuel, -0.473, weather).to_bits(), expected.to_bits(), "{fuel:?}, {speed}");
        }
    }
}
