use super::*;

fn round_trip<T: Saveable + Default>(value: &mut T) -> T {
    let mut w = Bin::writer();
    value.state(&mut w);
    let mut back = T::default();
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r);
    assert!(!r.is_err());
    back
}

#[test]
fn design_round_trips_and_applies_bonuses() {
    let mut design = EquipmentDesign {
        id: 4,
        version: 4,
        name: "Model 4".into(),
        kind: Some(EquipmentType::Tanks),
        ready: true,
        design_team: Some(2),
        mio_equipment_bonus: BTreeMap::from([("soft_attack".into(), 0.5), ("build_cost_ic".into(), -0.5)]),
        equipment_rewards: EquipmentRewardSnapshot { grants: BTreeMap::from([(1, BTreeMap::from([("hardness".into(), 1.0)]))]) },
        ..Default::default()
    };
    design.plan.equipment = "medium_tank_chassis_1".into();
    design.plan.modules = BTreeMap::from([("main_armament_slot".into(), "tank_medium_cannon".into())]);
    design.plan.upgrades = BTreeMap::from([("tank_nsb_engine_upgrade".into(), 3)]);
    design.plan.stats = BTreeMap::from([("soft_attack".into(), 10.0), ("hardness".into(), 0.8)]);
    design.plan.ic_cost = 1000;
    design.plan.resources[res::STEEL] = 2;
    let back = round_trip(&mut design);
    assert_eq!((back.id, back.kind, back.design_team), (4, Some(EquipmentType::Tanks), Some(2)));
    assert_eq!(back.plan, design.plan);
    assert_eq!(back.equipment_rewards, design.equipment_rewards);
    let stats = back.combat_stats();
    assert_eq!(stats.soft_attack, 15.0);
    assert_eq!(stats.hardness, 1.0);
    assert_eq!(back.effective_ic_cost(), 500);
    assert_eq!(back.equipment_stat("soft_attack"), Some(15.0));
}

#[test]
fn aircraft_profile_round_trips_and_stats_keys_resolve() {
    let mut profile = AircraftDesignProfile {
        design: 9,
        parent: 3,
        xp_paid: 25,
        thrust_factor: 1.5,
        single_naval: true,
        allowed_missions: vec!["naval_bomber".into()],
        types: vec!["naval_bomber".into()],
        missions: BTreeMap::from([("naval_bomber".into(), BTreeMap::from([("naval_strike_attack".into(), 12.0)]))]),
    };
    assert_eq!(round_trip(&mut profile), profile);
    let mut stats = Stats::default();
    for key in KEYS {
        *stats.field(key).unwrap() += 1.0;
    }
    assert_eq!(stats.armor, 1.0);
    assert!(stats.field("reliability").is_none());
}

#[test]
fn design_xp_bonus_and_refit_xp_helpers_work() {
    assert_eq!(country_design_xp_cost(10_000.0, -0.2, -0.2), Ok(6_000));
    assert!(country_design_xp_cost(100.0, f32::NAN, 0.0).is_err());

    let mut plan = DesignPlan {
        ic_cost: 1000,
        stats: BTreeMap::from([("soft_attack".into(), 10.0)]),
        resources: [0, 0, 2, 0, 0, 0, 0],
        ..Default::default()
    };
    apply_equipment_bonus_to_plan(&mut plan, &BTreeMap::from([("soft_attack".into(), 0.5), ("build_cost_ic".into(), -0.25)]));
    assert_eq!(plan.ic_cost, 750);
    assert_eq!(plan.stats["soft_attack"], 15.0);

    assert_eq!(refit_xp_retention_from_manpower([(1000, 2, 1), (1000, 0, 1)], 0.0, 0.5), 0.75);
    assert_eq!(dilute_xp_for_added_men(8000, 1000, 1000), 4000);
}

#[test]
fn division_refit_personnel_handles_growth_shrink_equal_and_invalid_inputs() {
    // Refitting to a larger template reduces strength and returns rounding remainder.
    assert_eq!(division_refit_personnel(1000, 5000, 10000, 1000), Some((500, 5000, 0)));
    // Refitting to a smaller template caps strength at full_scale and returns excess men.
    assert_eq!(division_refit_personnel(1000, 10000, 4000, 1000), Some((1000, 4000, 6000)));
    // Equal manpower keeps strength and returns 0 men.
    assert_eq!(division_refit_personnel(750, 8000, 8000, 1000), Some((750, 6000, 0)));
    // Invalid/zero inputs or strength rounding down to 0 return None.
    assert_eq!(division_refit_personnel(0, 5000, 5000, 1000), None);
    assert_eq!(division_refit_personnel(500, 0, 5000, 1000), None);
    assert_eq!(division_refit_personnel(500, 5000, 0, 1000), None);
    assert_eq!(division_refit_personnel(1, 100, 1_000_000, 1000), None);
}

#[test]
fn design_xp_bonus_and_refit_edge_cases() {
    assert_eq!(country_design_xp_cost(0.0, 0.5, 0.5), Ok(0));
    assert_eq!(country_design_xp_cost(100.0, -0.8, -0.5), Ok(0));
    assert!(country_design_xp_cost(-1.0, 0.0, 0.0).is_err());
    assert!(country_design_xp_cost(1e12, 0.0, 0.0).is_err());

    let mut plan = DesignPlan {
        ic_cost: 10,
        stats: BTreeMap::from([("soft_attack".into(), 10.0)]),
        resources: [0, 0, 3, 0, 0, 0, 0],
        ..Default::default()
    };
    apply_equipment_bonus_to_plan(&mut plan, &BTreeMap::from([("build_cost_ic".into(), -2.0), ("resources".into(), 0.5)]));
    assert_eq!(plan.ic_cost, 1);
    assert_eq!(plan.resources[2], 5);

    assert_eq!(refit_xp_retention_from_manpower([], 0.2, 0.5), 1.0);
    assert_eq!(dilute_xp_for_added_men(500, 1000, 0), 500);
    assert_eq!(dilute_xp_for_added_men(500, 0, 1000), 0);
}
