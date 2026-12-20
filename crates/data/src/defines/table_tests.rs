//! Boundary and precedence examples independent of the loading-table macros.
use super::*;

fn input(rows: &[(&str, &str, &str)]) -> Sections {
    let mut sections = Sections::new();
    for &(section, key, value) in rows {
        sections.entry(section.into()).or_default().insert(key.into(), value.into());
    }
    sections
}

#[test]
fn define_tables_preserve_missing_defaults_and_section_precedence() {
    let empty = from_sections(&Sections::new()).unwrap();
    assert_eq!((empty.event_process_offset, empty.autonomy_level_change_sanctuary), (20, 30));
    assert_eq!((empty.ai_market_every, empty.command_power_cap), (11, 8_000));
    assert_eq!(empty.air_mission_command_power_costs.len(), 20);
    assert_eq!(empty.air_mission_command_power_costs[10], 0.05);

    let d = from_sections(&input(&[
        ("NDEFINES", "AUTONOMY_LEVEL_CHANGE_SANCTUARY", "3"),
        ("NDIPLOMACY", "AUTONOMY_LEVEL_CHANGE_SANCTUARY", "12.9"),
        ("NDEFINES", "AUTONOMY_LEVEL_CHANGE_PP_COST_BASE", "123.5"),
        ("NCOUNTRY", "EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS", "99"),
    ]))
    .unwrap();
    assert_eq!(d.autonomy_level_change_sanctuary, 12);
    assert_eq!(d.autonomy_level_change_pp_cost_base, 123.5);
    assert_eq!(d.ai_market_every, 11, "a matching key in another section cannot override");

    let mut sections = Sections::new();
    parse_defines("NDefines.NAI.EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS=7", &mut sections);
    parse_defines("NDefines.NAI.EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS=2.9", &mut sections);
    assert_eq!(from_sections(&sections).unwrap().ai_market_every, 2, "later data wins before integer conversion");
}

#[test]
fn define_tables_preserve_rounding_clamps_signed_values_and_integer_fallback() {
    let d = from_sections(&input(&[
        ("NCOUNTRY", "BASE_MAX_COMMAND_POWER", "2.375"),
        ("NCOUNTRY", "REINFORCEMENT_DELIVERY_SPEED_MIN", "1.25"),
        ("NAI", "DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD", "-2.9"),
        ("NAI", "EQUIPMENT_MARKET_MAX_CIVS_FOR_PURCHASES_RATIO", "-0.25"),
        ("NDIPLOMACY", "MIN_LICENSE_ACTIVE_DAYS", "4294967296"),
        ("NDIPLOMACY", "AUTONOMY_LEVEL_CHANGE_PP_FREE", "-1"),
        ("NINDUSTRIALORGANISATION", "ENABLE_TASK_CAPACITY", "true"),
        ("NMILITARY", "PREFERRED_PRISON_VP", "17"),
    ]))
    .unwrap();
    assert_eq!(d.command_power_cap, 238);
    assert_eq!(d.reinforce_delivery_min, 1.0);
    assert_eq!(d.diplomatic_good_bad_threshold, -2);
    assert_eq!(d.ai_market_civ_ratio, 0.0);
    assert_eq!(d.license_min_active_days, u32::MAX);
    assert_eq!(d.autonomy_level_change_pp_free, 0);
    assert!(d.mio_enable_task_capacity);
    assert_eq!(d.prison_preferred_vp, 17);
}

#[test]
fn define_tables_preserve_each_readers_nonfinite_and_cast_filter_order() {
    let defaults = Defines::default();
    let d = from_sections(&input(&[
        ("NCOUNTRY", "REINFORCEMENT_DELIVERY_SPEED_MIN", "NaN"),
        ("NAI", "DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD", "inf"),
        ("NAI", "EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS", "bad"),
        ("NAI", "MINIMUM_MONTHLY_LEND_LEASE_EQUIPMENT", "NaN"),
        ("NCOUNTRY", "GIE_MAX_LEGITIMACY", "1e40"),
        ("NINDUSTRIALORGANISATION", "DEFAULT_INITIAL_POLICY_ATTACH_COST", "1e40"),
        ("NINDUSTRIALORGANISATION", "ENABLE_TASK_CAPACITY", "1"),
    ]))
    .unwrap();
    assert_eq!(d.reinforce_delivery_min, defaults.reinforce_delivery_min);
    assert_eq!(d.diplomatic_good_bad_threshold, defaults.diplomatic_good_bad_threshold);
    assert_eq!(d.ai_market_every, defaults.ai_market_every);
    assert_eq!(d.ai_lend_lease_min_monthly, 0, "f64::max keeps its original NaN behavior");
    assert_eq!(d.gie_max_legitimacy, f32::INFINITY, "this reader filters before its f32 cast");
    assert_eq!(d.mio_policy_attach_cost, defaults.mio_policy_attach_cost, "this reader filters after its f32 cast");
    assert_eq!(d.mio_enable_task_capacity, defaults.mio_enable_task_capacity);
}

#[test]
fn define_tables_retain_strict_raw_value_rejection() {
    for value in ["-1", "1.5", "bad", "4294967296"] {
        let sections = input(&[("NMILITARY", "PREFERRED_PRISON_VP", value)]);
        assert!(from_sections(&sections).is_err(), "{value}");
    }
}
