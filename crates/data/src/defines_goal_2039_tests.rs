//! Non-default transport, industrial and diplomatic definitions, including rejected arrays.
use super::*;
#[test]
fn native_air_wing_global_maximum_is_strict_and_not_the_average_size() {
    let mut sections = Sections::new();
    parse_defines("NDefines.NAir.AIR_WING_MAX_SIZE=37", &mut sections);
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.air_wing_max_size, 37);
    assert_eq!(d.wing_size, 100);
    for value in ["0", "-1", "1.5", "bad", "{3}", "4294967296"] {
        let mut s = Sections::new();
        parse_defines(&format!("NDefines.NAir.AIR_WING_MAX_SIZE={value}"), &mut s);
        assert!(from_sections(&s).is_err(), "{value}");
    }
}

#[test]
fn naval_air_recon_normalization_mission_factors_and_drop_clock_are_native_and_strict() {
    let factors = "{0,0,0,0,0,0,0,0,0,0,0,0,0,0,2.5,3.5,0,0}";
    let mut sections = Sections::new();
    parse_defines(
        &format!(
            "NDefines.NMilitary.SPOTTING_QUALITY_NAVAL_RECON_DROP_HOURS=7\nNDefines.NNavy.AIR_SPOTTER_NORMALIZED_AIRWING_SIZE=50\nNDefines.NNavy.AIR_MISSION_SPOTTING_FACTORS={factors}"
        ),
        &mut sections,
    );
    let r = from_sections(&sections).unwrap().air_recon;
    assert_eq!(r.naval_spot_drop_hours, 7);
    assert_eq!(r.naval_normalized_airwing_size, 50.0);
    assert_eq!(r.naval_mission_spotting, [2.5, 3.5]);
    for (section, key, value) in [
        ("NMilitary", "SPOTTING_QUALITY_NAVAL_RECON_DROP_HOURS", "0"),
        ("NMilitary", "SPOTTING_QUALITY_NAVAL_RECON_DROP_HOURS", "1.5"),
        ("NNavy", "AIR_SPOTTER_NORMALIZED_AIRWING_SIZE", "NaN"),
        ("NNavy", "AIR_SPOTTER_NORMALIZED_AIRWING_SIZE", "0"),
        ("NNavy", "AIR_MISSION_SPOTTING_FACTORS", "{0,0,0}"),
        ("NNavy", "AIR_MISSION_SPOTTING_FACTORS", "{0,0,0,0,0,0,0,0,0,0,0,0,0,0,bad,1.5}"),
        ("NNavy", "AIR_MISSION_SPOTTING_FACTORS", "{0,0,0,0,0,0,0,0,0,0,0,0,0,0,{1},1.5}"),
    ] {
        let mut sections = Sections::new();
        parse_defines(&format!("NDefines.{section}.{key}={value}"), &mut sections);
        assert!(from_sections(&sections).is_err(), "{key}={value}");
    }
}

#[test]
fn reconnaissance_arrays_and_scalars_preserve_nondefault_native_inputs() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NIntel.DYNAMIC_INTEL_SOURCE_AIR_RECON_MAXIMUMS={11,12,13,14}\nNDefines.NIntel.DYNAMIC_INTEL_SOURCE_AIR_RECON_ABSOLUTE_MAXIMUMS={21,22,23,24}\nNDefines.NIntel.RECON_PLANE_LAND_DISTRIBUTION={1,2,3,4}\nNDefines.NIntel.RECON_PLANE_SEA_DISTRIBUTION={4,3,2,1}\nNDefines.NIntel.RECON_PLANE_INTEL_BASE=0.12\nNDefines.NIntel.DYNAMIC_INTEL_SOURCE_AIR_RECON_MULT_DECAY=0.8\nNDefines.NAir.RECON_LAND_SPOT_CHANCE=0.3",
        &mut sections,
    );
    let rules = from_sections(&sections).unwrap().air_recon;
    assert_eq!(rules.maximums, [11.0, 12.0, 13.0, 14.0]);
    assert_eq!(rules.absolute_maximums, [21.0, 22.0, 23.0, 24.0]);
    assert_eq!(rules.land_distribution, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(rules.sea_distribution, [4.0, 3.0, 2.0, 1.0]);
    assert_eq!((rules.intel_base, rules.mult_decay, rules.land_spot_chance), (0.12, 0.8, 0.3));
}

#[test]
fn malformed_present_recon_arrays_and_limits_fail_instead_of_using_defaults() {
    for array in ["{1,2,3}", "{1,2,bad,4}", "{1,2,NaN,4}", "{1,2,{3},4}", "{1,2,-3,4}"] {
        let mut sections = Sections::new();
        parse_defines(&format!("NDefines.NIntel.RECON_PLANE_LAND_DISTRIBUTION={array}"), &mut sections);
        assert!(from_sections(&sections).is_err(), "{array}");
    }
    for (key, value) in [
        ("DYNAMIC_INTEL_SOURCE_AIR_RECON_MULT_DECAY", "1.1"),
        ("DYNAMIC_INTEL_SOURCE_AIR_RECON_AGGREGAT_DIVISOR", "0"),
        ("LAND_SPOT_DECAY", "-0.1"),
    ] {
        let mut sections = Sections::new();
        parse_defines(&format!("NDefines.NIntel.{key}={value}"), &mut sections);
        assert!(from_sections(&sections).is_err(), "{key}");
    }
}

#[test]
fn define_cost_tables_keep_order_tail_and_reject_invalid_entries() {
    let mut sections = Sections::new();
    parse_defines("NDefines.NAir.MISSION_COMMAND_POWER_COSTS = {1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22}", &mut sections);
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.air_mission_command_power_costs.len(), 22);
    assert_eq!(d.air_mission_command_power_costs[6], 7.0);
    assert_eq!(d.air_mission_command_power_costs[10], 11.0);
    assert_eq!(d.air_mission_command_power_costs[21], 22.0);
    for array in [
        "{1,2,bad,4,5,6,7,8,9,10,11}",
        "{1,2,3,4,5,6,-7,8,9,10,11}",
        "{1,2,NaN,4,5,6,7,8,9,10,11}",
        "{1,2,{3},4,5,6,7,8,9,10,11}",
        "{1,2,3}",
    ] {
        let mut invalid = Sections::new();
        parse_defines(&format!("NDefines.NAir.MISSION_COMMAND_POWER_COSTS = {array}"), &mut invalid);
        assert_eq!(
            from_sections(&invalid).unwrap().air_mission_command_power_costs,
            Defines::default().air_mission_command_power_costs,
            "{array}"
        );
    }
}

#[test]
fn define_nondefault_costs_lifetime_planning_policies_and_opinion_bounds() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NAir.FUEL_COST_MULT = 0.9\nNDefines.NAir.PARADROP_EXPERIENCE_SCALE = 0.7\nNDefines.NCountry.AIR_SUPPLY_DROP_EXPIRATION_HOURS = 48\nNDefines.NMilitary.NAVAL_INVASION_PLANNING_BONUS_GAIN = 0.04\nNDefines.NMilitary.NAVAL_INVASION_PLANNING_BONUS_MALUS = 0.3\nNDefines.NIndustrialOrganisation.ENABLE_TASK_CAPACITY = true\nNDefines.NIndustrialOrganisation.DEFAULT_INITIAL_TASK_CAPACITY = 4\nNDefines.NIndustrialOrganisation.DEFAULT_INITIAL_POLICY_ATTACH_COST = 31\nNDefines.NIndustrialOrganisation.DEFAULT_INITIAL_ATTACH_POLICY_COOLDOWN = 73\nNDefines.NDiplomacy.MIN_OPINION_VALUE = -40\nNDefines.NDiplomacy.MAX_OPINION_VALUE = 120",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.air_fuel_cost_mult, d.air_paradrop_experience_scale, d.air_supply_expiration_hours), (0.9, 0.7, 48));
    assert_eq!((d.naval_invasion_planning_gain, d.naval_invasion_planning_malus), (0.04, 0.3));
    assert_eq!(
        (d.mio_enable_task_capacity, d.mio_initial_task_capacity, d.mio_policy_attach_cost, d.mio_policy_cooldown),
        (true, 4, 31.0, 73)
    );
    assert_eq!((d.opinion_min, d.opinion_max), (-40, 120));
    parse_defines("NDefines.NDiplomacy.MIN_OPINION_VALUE = 130\nNDefines.NDiplomacy.MAX_OPINION_VALUE = 120", &mut sections);
    assert_eq!((from_sections(&sections).unwrap().opinion_min, from_sections(&sections).unwrap().opinion_max), (-100, 100));
}
