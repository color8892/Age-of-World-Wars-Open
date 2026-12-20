use super::*;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn land_piercing_native_tables_and_threshold_boundaries_are_loaded() {
    let dir = crate::pdx::test_game_dir().expect("native game data required");
    let d = load(&dir.join("common/defines")).unwrap();
    let rules = d.land_piercing.as_ref().expect("installed land piercing table");
    assert_eq!(rules.thresholds, vec![1.0, 0.75, 0.5, 0.0]);
    assert_eq!(rules.damage, vec![1.0, 0.8, 0.65, 0.5]);
    assert_eq!(
        (d.str_dice, d.org_dice, d.str_armor_dice, d.org_armor_dice),
        (2.0, 4.0, 2.0, 6.0),
        "native base and armour die sizes, not two additive dice"
    );
    for (piercing, expected) in [(100.0, 1.0), (99.999, 0.8), (75.0, 0.8), (74.999, 0.65), (50.0, 0.65), (49.999, 0.5), (0.0, 0.5)] {
        assert_eq!(rules.damage_factor(piercing, 100.0), expected);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn reads_the_installed_games_defines() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let sections = read_sections(&dir.join("common/defines"));
    let mil = sections.get("NMILITARY").expect("NMilitary section");
    // The battle constants are read from the real file, not defaulted.
    assert!(mil.len() > 100, "only {} NMilitary defines", mil.len());
    for (k, v) in [("BASE_CHANCE_TO_AVOID_HIT", "90"), ("LAND_COMBAT_STR_DICE_SIZE", "2"), ("COMBAT_STACKING_START", "5")] {
        assert_eq!(mil.get(k).map(String::as_str), Some(v), "{k}");
    }
    let sup = sections.get("NSUPPLY").expect("NSupply section");
    assert!(sup.len() > 50, "only {} NSupply defines", sup.len());
    for (k, v) in [
        ("RAILWAY_BASE_FLOW", "10.0"),
        ("RAILWAY_FLOW_PER_LEVEL", "5.0"),
        ("RAILWAY_FLOW_PENALTY_PER_DAMAGED", "5.0"),
        ("MAX_RAILWAY_LEVEL", "5"),
        ("RAILWAY_CONVERSION_COOLDOWN", "10"),
        ("RAILWAY_CONVERSION_COOLDOWN_CORE", "5"),
        ("RAILWAY_CONVERSION_COOLDOWN_CIVILWAR", "0"),
        ("CAPITAL_SUPPLY_BASE", "5.0"),
        ("NODE_INITIAL_SUPPLY_FLOW", "2.8"),
        ("NAVAL_BASE_INITIAL_SUPPLY_FLOW", "3.3"),
        ("INFRA_TO_SUPPLY", "0.3"),
        ("SUPPLY_BASE_MULT", "0.2"),
    ] {
        assert_eq!(sup.get(k).map(String::as_str), Some(v), "{k}");
    }
    let air = sections.get("NAIR").expect("NAir section");
    for (k, v) in [
        ("AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_FACTOR", "0.040"),
        ("AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_DISRUPTION_MITIGATION", "6.0"),
        ("AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_DISRUPTION_SMOOTHING", "5.0"),
        ("AIR_WING_ATTACK_LOGISTICS_DISRUPTION_MIN_DAMAGE_FACTOR", "0.1"),
        ("AIR_WING_ATTACK_LOGISTICS_MAX_DISRUPTION_DAMAGE_TO_CONSIDER", "15.0"),
        ("AIR_WING_ATTACK_LOGISTICS_DIRECT_DISRUPTION_DAMAGE_FACTOR", "0.01"),
        ("AIR_WING_ATTACK_LOGISTICS_RAILWAY_DAMAGE_SPILL_FACTOR", "0.006"),
    ] {
        assert_eq!(air.get(k).map(String::as_str), Some(v), "{k}");
    }
    assert_eq!(sup.get("SUPPLY_DISRUPTION_DAILY_RECOVERY").map(String::as_str), Some("1.5"));

    let d = from_sections(&sections).unwrap();
    assert_eq!((d.division_group_cost_xp, d.division_change_cost_xp, d.division_support_cost_xp), (20, 5, 10));
    assert!((d.field_experience_scale - 0.0008).abs() < 1e-8);
    assert!((d.field_experience_max_per_day - 1.2).abs() < 1e-6);
    assert!((d.training_max_daily_country_exp - 0.08).abs() < 1e-6);
    assert!((d.training_min_strength - 0.1).abs() < 1e-6);
    assert!((d.training_org - 0.2).abs() < 1e-6);
    assert_eq!(d.out_of_fuel_training_xp_mult, 0.0);
    assert_eq!((d.initial_state_resistance, d.initial_state_compliance, d.resistance_target_to_reenable), (1.0, 0.0, 10.0));
    assert_eq!(d.railway_base_flow, 10.0);
    assert_eq!(d.railway_flow_per_level, 5.0);
    assert_eq!(d.railway_flow_penalty_per_damaged, 5.0);
    assert_eq!(d.max_railway_level, 5);
    assert_eq!(d.railway_conversion_cooldown, 10);
    assert_eq!(d.railway_conversion_cooldown_core, 5);
    assert_eq!(d.railway_conversion_cooldown_civilwar, 0);
    assert_eq!(d.air_logistics_train_damage_factor, 0.040);
    assert_eq!(d.air_logistics_train_damage_disruption_mitigation, 6.0);
    assert_eq!(d.air_logistics_train_damage_disruption_smoothing, 5.0);
    assert_eq!(d.air_logistics_disruption_min_damage_factor, 0.1);
    assert_eq!(d.air_logistics_max_disruption_damage_to_consider, 15.0);
    assert_eq!(d.air_logistics_direct_disruption_damage_factor, 0.01);
    assert_eq!(d.air_logistics_railway_damage_spill_factor, 0.006);
    assert_eq!(d.supply_disruption_daily_recovery, 1.5);
    assert_eq!(d.capital_supply_base, 5.0);
    assert_eq!(d.node_initial_supply_flow, 2.8);
    assert_eq!(d.naval_base_initial_supply_flow, 3.3);
    assert_eq!(d.combat_supply_lack_attacker_attack, -0.25);
    assert_eq!(d.combat_supply_lack_attacker_defend, -0.65);
    assert_eq!(d.combat_supply_lack_defender_attack, -0.35);
    assert_eq!(d.combat_supply_lack_defender_defend, -0.15);
    assert_eq!((d.out_of_supply_attrition, d.attrition_equipment_loss_chance), (0.20, 0.005));
    assert_eq!((d.supply_threshold_for_army_attrition, d.supply_org_max_cap), (0.35, 0.35));
    assert_eq!(
        (
            d.compliance_growth_base,
            d.compliance_growth_min,
            d.compliance_growth_max,
            d.compliance_growth_at_peace,
            d.compliance_growth_has_claim
        ),
        (0.075, -100.0, 100.0, 10.0, 5.0),
    );
    assert_eq!(
        (
            d.resistance_target_base,
            d.resistance_target_has_claim,
            d.resistance_target_per_stability_loss,
            d.resistance_target_at_peace,
            d.resistance_growth_base,
            d.resistance_growth_min,
            d.resistance_growth_max,
            d.resistance_decay_base,
            d.resistance_decay_min,
            d.resistance_decay_max,
            d.resistance_decay_has_claim
        ),
        (35.0, -5.0, 0.2, -10.0, 0.2, 0.01, 100.0, 0.1, 0.01, 100.0, 25.0),
    );
    assert_eq!((d.resistance_target_per_compliance_raw, d.resistance_target_min_non_compliance_raw), (-50_000, 1_000_000));
    assert_eq!(
        (
            d.resistance_target_capitulated,
            d.resistance_target_pop_low,
            d.resistance_target_pop_very_low,
            d.resistance_pop_low_cutoff,
            d.resistance_pop_very_low_cutoff
        ),
        (10.0, -20.0, -50.0, 10_000, 1_000),
    );
    assert_eq!(d.resistance_target_vp_thresholds, vec![(0.0, 0.0), (5.0, 5.0), (20.0, 10.0), (50.0, 20.0)]);
    assert_eq!(d.resistance_decay_modifier_factors, vec![(10.0, -50.0), (20.0, -25.0)]);
    assert_eq!(d.resistance_ratio_diff_to_spread, 0.5);
    assert_eq!((d.resistance_activity_chance_at_max, d.resistance_activity_min_garrison_penetrate), (0.312, 0.02));
    assert_eq!(
        (d.agency_creation_days, d.agency_upgrade_days, d.agency_creation_factories, d.operative_recruitment_days,),
        (30, 30, 5, 30),
        "the installed NOperatives definitions are loaded"
    );
    assert_eq!(
        (d.garrison_manpower_lost_by_attack, d.garrison_equipment_lost_by_attack, d.maximum_garrison_hardness_when_attacked),
        (0.016, 0.02, 0.90),
    );
}
#[test]
fn carrier_capacity_increments_are_independent_signed_i32_and_clamp_below_one() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NAir.CARRIER_SIZE_STAT_INCREMENT=11\nNDefines.NAir.SUBMARINE_CARRIER_SIZE_STAT_INCREMENT=4\nNDefines.NNavy.CARRIER_SIZE_STAT_INCREMENT=99\nNDefines.NMilitary.SUBMARINE_CARRIER_SIZE_STAT_INCREMENT=99",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.carrier_size_increment, d.submarine_carrier_size_increment), (11, 4));

    for (key, value) in [
        ("CARRIER_SIZE_STAT_INCREMENT", -1),
        ("CARRIER_SIZE_STAT_INCREMENT", 0),
        ("SUBMARINE_CARRIER_SIZE_STAT_INCREMENT", -1),
        ("SUBMARINE_CARRIER_SIZE_STAT_INCREMENT", 0),
    ] {
        let mut below_minimum = Sections::new();
        parse_defines(&format!("NDefines.NAir.{key}={value}"), &mut below_minimum);
        let d = from_sections(&below_minimum).unwrap();
        let actual = if key == "CARRIER_SIZE_STAT_INCREMENT" { d.carrier_size_increment } else { d.submarine_carrier_size_increment };
        assert_eq!(actual, 1, "{key}={value}");
    }
}

#[test]
fn carrier_capacity_increments_parse_complete_i32_and_reject_nonintegers_or_overflow() {
    for (value, expected) in [(i32::MIN.to_string(), 1), ("0".into(), 1), (i32::MAX.to_string(), i32::MAX)] {
        for key in ["CARRIER_SIZE_STAT_INCREMENT", "SUBMARINE_CARRIER_SIZE_STAT_INCREMENT"] {
            let mut sections = Sections::new();
            parse_defines(&format!("NDefines.NAir.{key}={value}"), &mut sections);
            let d = from_sections(&sections).unwrap();
            let actual = if key == "CARRIER_SIZE_STAT_INCREMENT" { d.carrier_size_increment } else { d.submarine_carrier_size_increment };
            assert_eq!(actual, expected, "{key}={value}");
        }
    }
    for bad in ["1.5", "1e2", "bad", "2147483648", "-2147483649", "{3}"] {
        for key in ["CARRIER_SIZE_STAT_INCREMENT", "SUBMARINE_CARRIER_SIZE_STAT_INCREMENT"] {
            let mut sections = Sections::new();
            parse_defines(&format!("NDefines.NAir.{key}={bad}"), &mut sections);
            assert!(from_sections(&sections).is_err(), "{key}={bad}");
        }
    }

    let mut accident = Sections::new();
    parse_defines("NDefines.NAir.ACCIDENT_CHANCE_CARRIER_MULT=1.25", &mut accident);
    assert_eq!(from_sections(&accident).unwrap().carrier_accident_mult, 1.25);
}
#[test]
fn conversion_native_defines_reject_malformed_instead_of_using_defaults() {
    for (key, bad) in [
        ("CONVERSION_SPEED_BONUS", "bad"),
        ("CONVERSION_SPEED_BONUS", "NaN"),
        ("CONVERSION_SPEED_BONUS", "1e100"),
        ("BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR", "bad"),
        ("BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR", "NaN"),
        ("BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR", "-0.1"),
        ("MIN_LAND_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR", "NaN"),
        ("MIN_LAND_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR", "-0.1"),
        ("MIN_LAND_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR", "1.1"),
    ] {
        let mut sections = Sections::new();
        parse_defines(&format!("NDefines.NProduction.{key} = {bad}"), &mut sections);
        assert!(from_sections(&sections).is_err(), "accepted {key}={bad}");
    }
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NProduction.CONVERSION_SPEED_BONUS = -0.2\nNDefines.NProduction.BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR = 0.3\nNDefines.NProduction.MIN_LAND_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR = 0.4",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.conversion_speed_bonus, -0.2);
    assert_eq!(d.land_conversion_ic_factor, 0.3);
    assert_eq!(d.land_conversion_resource_min, 0.4);
}
#[test]
fn land_piercing_arrays_preserve_modded_bands_and_overrides() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NMilitary = { PIERCING_THRESHOLDS = {1,0.75,0.5,0} PIERCING_THRESHOLD_DAMAGE_VALUES = {1,0.8,0.65,0.5} } }",
        &mut sections,
    );
    parse_defines(
        "NDefines.NMilitary.PIERCING_THRESHOLDS = {1.2,1,0.75,0.5,0.25,0}\nNDefines.NMilitary.PIERCING_THRESHOLD_DAMAGE_VALUES = {1.3,1,0.85,0.7,0.6,0.45}",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    let rules = d.land_piercing.as_ref().unwrap();
    assert_eq!(rules.thresholds.len(), 6, "native arrays have no four-band limit");
    for (piercing, expected) in
        [(120.0, 1.3), (100.0, 1.0), (75.0, 0.85), (74.999, 0.7), (50.0, 0.7), (49.999, 0.6), (25.0, 0.6), (24.999, 0.45), (0.0, 0.45)]
    {
        assert_eq!(rules.damage_factor(piercing, 100.0), expected);
    }
    assert_eq!(rules.damage_factor(0.0, 0.0), 1.0);
    assert_eq!(rules.damage_factor(120.0, 0.0), 1.0, "zero armour never grants modded overmatching damage");
    assert!(from_sections(&Sections::new()).unwrap().land_piercing.is_none(), "absent tables retain explicit legacy fallback");
}

#[test]
fn land_piercing_present_malformed_arrays_are_rejected() {
    for (thresholds, damage) in [
        ("{1,0.75,0.5,0}", None),
        ("{}", Some("{}")),
        ("{1,0}", Some("{1,0.8,0.5}")),
        ("{1,1,0}", Some("{1,0.8,0.5}")),
        ("{0,1}", Some("{1,0.5}")),
        ("{1,0.5}", Some("{1,0.5}")),
        ("{1,bad,0}", Some("{1,0.8,0.5}")),
        ("{1,{0.5},0}", Some("{1,0.8,0.5}")),
        ("{1e100,0}", Some("{1,0.5}")),
        ("{1,0}", Some("{1,-0.5}")),
        ("{1,0}", Some("{1,NaN}")),
        ("{1,0}", Some("{1,1e100}")),
        ("{1,0", Some("{1,0.5}")),
    ] {
        let mut sections = Sections::new();
        let mut source = String::new();
        if let Some(damage) = damage {
            source.push_str(&format!("NDefines.NMilitary.PIERCING_THRESHOLD_DAMAGE_VALUES = {damage}\n"));
        }
        source.push_str(&format!("NDefines.NMilitary.PIERCING_THRESHOLDS = {thresholds}"));
        parse_defines(&source, &mut sections);
        assert!(from_sections(&sections).is_err(), "silently accepted {source}");
    }
    let mut sections = Sections::new();
    parse_defines("NDefines.NMilitary.PIERCING_THRESHOLD_DAMAGE_VALUES = {1,0.5}", &mut sections);
    assert!(from_sections(&sections).is_err());
}

#[test]
fn air_and_land_daily_field_experience_caps_are_independent() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NMilitary = { FIELD_EXPERIENCE_MAX_PER_DAY = 1.5 } NAir = { FIELD_EXPERIENCE_MAX_PER_DAY = 3 } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.field_experience_max_per_day, d.air_field_experience_max_per_day), (1.5, 3.0));
    for value in ["-1", "1e100"] {
        let mut invalid = Sections::new();
        parse_defines(&format!("NDefines = {{ NAir = {{ FIELD_EXPERIENCE_MAX_PER_DAY = {value} }} }}"), &mut invalid);
        assert_eq!(from_sections(&invalid).unwrap().air_field_experience_max_per_day, Defines::default().air_field_experience_max_per_day);
    }
}

#[test]
fn defines_load_nondefault_domain_values() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NDiplomacy = { MIN_LICENSE_ACTIVE_DAYS = 45 } NDoctrines = { MILITARY_ATTACHE_MASTERY_TRANSFER_FACTOR = 0.25 BASE_MASTERY_GAIN_TARGET_MANPOWER = 200000 TRAINING_MASTERY_GAIN_FACTOR = 0.2 MAX_MONTHLY_MASTERY_GAIN = 60 } NIndustrialOrganisation = { DESIGN_TEAM_CHANGE_XP_COST = 15 FUNDS_FOR_CREATING_EQUIPMENT_VARIANT = 12 } NMilitary = { LEND_LEASE_FIELD_EXPERIENCE_SCALE = 0.002 PARACHUTE_FAILED_EQUIPMENT_DIV = 25 PARACHUTE_DISRUPTED_AA_PENALTY = 0.5 } NAir = { INTERCEPTION_DISTANCE_SCALE = 70 INTERCEPTION_DAMAGE_SCALE = 0.4 DISRUPTION_FACTOR = 6 LEND_LEASED_EQUIPMENT_EXPERIENCE_GAIN = 0.75 FIELD_EXPERIENCE_SCALE = 0.001 FIELD_EXPERIENCE_FACTOR = 0.9 } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.license_min_active_days, 45);
    assert_eq!(
        (d.attache_mastery_transfer, d.mastery_target_manpower, d.mastery_training_factor, d.mastery_max_monthly),
        (0.25, 200000.0, 0.2, 60.0)
    );
    assert_eq!((d.mio_design_team_change_xp_cost, d.mio_variant_funds), (15.0, 12.0));
    assert_eq!(
        (d.lend_lease_field_experience_scale, d.parachute_failed_equipment_div, d.parachute_disrupted_aa_penalty),
        (0.002, 25.0, 0.5)
    );
    assert_eq!((d.air_interception_distance_scale, d.air_interception_damage_scale, d.air_disruption_factor), (70.0, 0.4, 6.0));
    assert_eq!((d.lend_lease_air_experience_scale, d.air_field_experience_scale, d.air_field_experience_factor), (0.75, 0.001, 0.9));
}

#[test]
fn defines_reject_nonfinite_and_invalid_divisors() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NDoctrines = { BASE_MASTERY_GAIN_TARGET_MANPOWER = 0 TRAINING_MASTERY_GAIN_FACTOR = 1e100 } NMilitary = { PARACHUTE_FAILED_EQUIPMENT_DIV = 0 PARACHUTE_DISRUPTED_MANPOWER_DIV = -2 LEND_LEASE_FIELD_EXPERIENCE_SCALE = 1e100 } NAir = { INTERCEPTION_DISTANCE_SCALE = 0 FIELD_EXPERIENCE_SCALE = 1e100 } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    let base = Defines::default();
    assert_eq!((d.mastery_target_manpower, d.mastery_training_factor), (base.mastery_target_manpower, base.mastery_training_factor));
    assert_eq!(
        (d.parachute_failed_equipment_div, d.parachute_disrupted_manpower_div),
        (base.parachute_failed_equipment_div, base.parachute_disrupted_manpower_div)
    );
    assert_eq!(d.lend_lease_field_experience_scale, base.lend_lease_field_experience_scale);
    assert_eq!(d.air_interception_distance_scale, base.air_interception_distance_scale);
    assert_eq!(d.air_field_experience_scale, base.air_field_experience_scale);
}
#[test]
fn experience_arrays_and_capture_overrides_are_loaded() {
    let mut sections = super::Sections::new();
    super::parse_defines(
        "NDefines.NMilitary.UNIT_EXP_LEVELS = {0.2, 0.4, 0.6, 0.8}\nNDefines.NMilitary.EXPERIENCE_COMBAT_FACTOR = 0.1\nNDefines.NMilitary.BASE_CAPTURE_EQUIPMENT_RATIO = 0.2",
        &mut sections,
    );
    let df = super::from_sections(&sections).unwrap();
    assert_eq!(df.unit_exp_levels, [0.2, 0.4, 0.6, 0.8]);
    assert_eq!(df.experience_combat_factor, 0.1);
    assert_eq!(df.base_capture_equipment_ratio, 0.2);
    super::parse_defines("NDefines.NMilitary.UNIT_EXP_LEVELS = {0.8, 0.6, 0.4, 0.2}", &mut sections);
    assert_eq!(super::from_sections(&sections).unwrap().unit_exp_levels, [0.1, 0.3, 0.75, 0.9]);
}

#[test]
fn reads_the_games_nested_form_and_the_dotted_form() {
    let mut sections = Sections::new();
    parse_defines(
        r#"NDefines = {
AUTONOMY_LEVEL_CHANGE_SANCTUARY = 45,
AUTONOMY_LEVEL_CHANGE_PP_COST_BASE = 72.5,
AUTONOMY_LEVEL_CHANGE_PP_ANNEX = 310,
AUTONOMY_LEVEL_CHANGE_PP_FREE = 280,
MAX_SCORE_DIFF_TO_CHANGE_AUTONOMY = 12,
NGame = {
	START_DATE = "1936.1.1.12",	-- a comment, with = and {
	LIST = { 1, 2, 3 },
},
NCountry = { EVENT_PROCESS_OFFSET = 7, },
NMilitary = {
	MAX_COMMAND_POWER = 200.0,
	--[[ BASE_TRUCE_PERIOD = 1, ]]
	NESTED = { INNER = 5 },
},
NDiplomacy = {
	BASE_TRUCE_PERIOD = 90,
}
}
"#,
        &mut sections,
    );
    parse_defines(
        "NDefines.NDiplomacy.AUTONOMY_LEVEL_CHANGE_SANCTUARY = 45\nNDefines.NDiplomacy.RESOURCE_SENT_AUTONOMY_DAILY_BASE = 0.02\nNDefines.NDiplomacy.RESOURCE_SENT_AUTONOMY_DAILY_FACTOR = 0.007\nNDefines.NDiplomacy.MASTER_BUILD_AUTONOMY_FACTOR = -0.9\nNDefines.NDiplomacy.AUTONOMOUS_TOTAL_SCORE = 4000",
        &mut sections,
    );
    parse_defines("NDefines.NDiplomacy.BASE_SURRENDER_LEVEL = 0.6\nNDefines.NCountry.BASE_MAX_COMMAND_POWER = 150", &mut sections);
    assert_eq!(sections["NGAME"]["START_DATE"], "1936.1.1.12");
    assert!(!sections["NGAME"].contains_key("LIST"), "arrays are skipped");
    assert!(!sections["NMILITARY"].contains_key("INNER"), "deeper tables are skipped");
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.command_power_cap, 150_00, "a later dotted assignment overrides");
    assert_eq!(d.truce_period_days, 90, "commented-out values are ignored");
    assert_eq!(d.surrender_level, 600);
    assert_eq!(d.event_process_offset, 7);
    assert_eq!(
        (
            d.autonomy_level_change_sanctuary,
            d.autonomy_level_change_pp_cost_base,
            d.autonomy_level_change_pp_annex,
            d.autonomy_level_change_pp_free,
            d.max_score_diff_to_change_autonomy
        ),
        (45, 72.5, 310, 280, 12.0),
        "direct NDefines values are parsed"
    );
    assert_eq!(d.autonomy_level_change_sanctuary, 45, "nested NDiplomacy overrides the compatibility key");
    assert_eq!(d.resource_sent_autonomy_daily_base, 0.02);
    assert_eq!(d.resource_sent_autonomy_daily_factor, 0.007);
    assert_eq!(d.master_build_autonomy_factor, -0.9);
    assert_eq!(d.autonomous_total_score, 4000);
}

#[test]
fn reads_resistance_threshold_pair_arrays() {
    let mut sections = Sections::new();
    parse_defines(
        r#"NDefines = { NResistance = {
            RESISTANCE_TARGET_MODIFIER_STATE_VP = { 0, 1.5, 3, 7.5, 12, 11.0, },
            RESISTANCE_DECAY_MODIFIER_FACTORS = { 4, -40, 9, -20, },
            RESISTANCE_RATIO_DIFF_TO_SPREAD = 0.25,
            INITIAL_STATE_RESISTANCE = 2.0,
            INITIAL_STATE_COMPLIANCE = 5.0,
            RESISTANCE_TARGET_TO_REENABLE_RESISTANCE = 12.0,
        } }"#,
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.initial_state_resistance, d.initial_state_compliance, d.resistance_target_to_reenable), (2.0, 5.0, 12.0));
    assert_eq!(d.resistance_target_vp_thresholds, vec![(0.0, 1.5), (3.0, 7.5), (12.0, 11.0)]);
    assert_eq!(d.resistance_decay_modifier_factors, vec![(4.0, -40.0), (9.0, -20.0)]);
    assert_eq!(d.resistance_ratio_diff_to_spread, 0.25);
}

#[test]
fn parses_intelligence_agency_defines() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NOperatives = { AGENCY_CREATION_DAYS = 45 AGENCY_UPGRADE_DAYS = 60 AGENCY_CREATION_FACTORIES = 7 AGENCY_OPERATIVE_RECRUITMENT_TIME = 20 } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(
        (d.agency_creation_days, d.agency_upgrade_days, d.agency_creation_factories, d.operative_recruitment_days,),
        (45, 60, 7, 20)
    );
}
#[test]
fn submarine_detection_uses_nnavy_nondefault_values() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NNavy = { SUBMARINE_BASE_STEALTH_VALUE = 70 SUBMARINE_REVEAL_DETECTION_MULTIPLIER = 0.2 } NResistance = { SUBMARINE_BASE_STEALTH_VALUE = 999 SUBMARINE_REVEAL_DETECTION_MULTIPLIER = 999 } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.submarine_base_stealth, 70.0);
    assert_eq!(d.submarine_reveal_detection_mult, 0.2);
}

#[test]
fn backend_batch_1011_air_accident_defines_use_nondefault_air_section_values() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NAir = { ACCIDENT_CHANCE_BASE = 0.23 ACCIDENT_CHANCE_BALANCE_MULT = 0.15 ACCIDENT_CHANCE_RELIABILITY_MULT = 3.0 ACCIDENT_EFFECT_MULT = 0.013 } NNavy = { ACCIDENT_CHANCE_BASE = 99 } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(
        (d.air_accident_chance_base, d.air_accident_balance, d.air_accident_reliability, d.air_accident_effect),
        (0.23, 0.15, 3.0, 0.013)
    );
    parse_defines("NDefines.NAir.ACCIDENT_CHANCE_BASE = -1\nNDefines.NAir.ACCIDENT_EFFECT_MULT = 1e100", &mut sections);
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.air_accident_chance_base, 0.0);
    assert_eq!(d.air_accident_effect, Defines::default().air_accident_effect);
}

#[test]
fn air_wing_max_stats_speed_uses_valid_air_section_value() {
    let mut sections = Sections::new();
    parse_defines("NDefines = { NAir = { AIR_WING_MAX_STATS_SPEED = 560 } NNavy = { AIR_WING_MAX_STATS_SPEED = 999 } }", &mut sections);
    assert_eq!(from_sections(&sections).unwrap().air_wing_max_stats_speed, 560.0);
    for invalid in ["-1", "1e100"] {
        let mut invalid_sections = Sections::new();
        parse_defines(&format!("NDefines.NAir.AIR_WING_MAX_STATS_SPEED = {invalid}"), &mut invalid_sections);
        assert_eq!(from_sections(&invalid_sections).unwrap().air_wing_max_stats_speed, 800.0);
    }
}

#[test]
fn air_wing_max_stats_bombing_uses_valid_air_section_value() {
    let mut sections = Sections::new();
    parse_defines("NDefines = { NAir = { AIR_WING_MAX_STATS_BOMBING = 35 } NNavy = { AIR_WING_MAX_STATS_BOMBING = 999 } }", &mut sections);
    assert_eq!(from_sections(&sections).unwrap().air_wing_max_stats_bombing, 35.0 * crate::defines::AIR_STRIKE_STAT_FACTOR as f32);
    let mut wrong_section = Sections::new();
    parse_defines("NDefines.NNavy.AIR_WING_MAX_STATS_BOMBING = 999", &mut wrong_section);
    assert_eq!(from_sections(&wrong_section).unwrap().air_wing_max_stats_bombing, 100.0);
    for value in ["-1", "1e100", "NaN", "0"] {
        let mut candidate = Sections::new();
        parse_defines(&format!("NDefines.NAir.AIR_WING_MAX_STATS_BOMBING = {value}"), &mut candidate);
        assert_eq!(from_sections(&candidate).unwrap().air_wing_max_stats_bombing, if value == "0" { 0.0 } else { 100.0 });
    }
}

#[test]
fn supply_define_comes_from_military_section_without_silent_default() {
    let mut sections = Sections::new();
    parse_defines("NDefines.NMilitary.SUPPLY_CONVOY_FACTOR = 0.73\nNDefines.NNavy.SUPPLY_CONVOY_FACTOR = 9.0", &mut sections);
    assert_eq!(from_sections(&sections).unwrap().supply_convoy_factor, 0.73);
}

#[test]
fn v138_defines_preserve_mission_indices_and_override_rules() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines={NDoctrines={MIN_MASTERY_GAIN_PER_DAY=0.1 MASTERY_BANK_CONVERSION_RATE=0.4 MASTERY_BANK_MAX=50 THEATER_COMMANDER_UNITS_MASTERY_GAIN_FACTOR_PER_SKILL=0.02 NAVAL_MISSION_MASTERY_GAIN_FACTORS={0,1,2,3,4,5,6,7,8,9,10}} NAir={THRUST_WEIGHT_AGILITY_FACTOR=0.7 USE_SINGLE_NAVAL_ARMAMENT_CATEGORY=false} NMilitary={NAVAL_EQUIPMENT_BASE_COST=10 NAVAL_EQUIPMENT_RAMP_COST=2.5} NProduction={MIN_NAVAL_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR=0.3 SHIP_REFIT_DAMAGE_TO_PROGRESS_FACTOR=0.8}}",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.mastery_min_daily, d.mastery_bank_rate, d.mastery_bank_max, d.mastery_hq_per_skill), (0.1, 0.4, 50.0, 0.02));
    assert_eq!(d.naval_mission_mastery_factors, (0..=10).map(|n| n as f64).collect::<Vec<_>>());
    assert_eq!((d.aircraft_thrust_weight_agility_factor, d.aircraft_single_naval_armament_category), (0.7, false));
    assert_eq!((d.naval_upgrade_base_xp, d.naval_upgrade_ramp_xp), (1000, 250));
    assert_eq!((d.naval_refit_resource_min, d.naval_refit_damage_progress), (0.3, 0.8));
    parse_defines(
        "NDefines.NDoctrines.NAVAL_MISSION_MASTERY_GAIN_FACTORS={0,1,bad,3,4,5,6,7,8,9}\nNDefines.NAir.THRUST_WEIGHT_AGILITY_FACTOR=1e1000\nNDefines.NMilitary.NAVAL_EQUIPMENT_BASE_COST=-1",
        &mut sections,
    );
    let invalid = from_sections(&sections).unwrap();
    assert_eq!(invalid.naval_mission_mastery_factors, Defines::default().naval_mission_mastery_factors);
    assert_eq!(invalid.aircraft_thrust_weight_agility_factor, Defines::default().aircraft_thrust_weight_agility_factor);
    assert_eq!(invalid.naval_upgrade_base_xp, Defines::default().naval_upgrade_base_xp);
}
