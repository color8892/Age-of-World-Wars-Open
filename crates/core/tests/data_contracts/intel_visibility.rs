//! Intelligence thresholds, fuzzy guards and installed data provenance.
use aoww_core::intel_visibility::{IntelCategory, IntelCount, IntelCountKind, IntelCountRule, IntelPoolRule, IntelVisibilityRules, load};
use std::collections::HashMap;

#[test]
fn intel_visibility_pool_formula_decays_before_gain_and_handles_zero_divisor() {
    let rule =
        IntelPoolRule { flat_decay: 2.0, mult_decay: 0.5, log_factor: 1.0, divisor: 0.0, maximums: [100.0; 4], absolute_maximums: None };
    assert_eq!(rule.decay(10.0, 1), 4.0);
    assert_eq!(rule.decay(10.0, 2), 1.0);
    assert_eq!(rule.decay(10.0, 3), 0.0);
    assert!((rule.aggregate(3.0) - 4.0_f64.ln()).abs() < 1e-12);
}

#[test]
fn intel_visibility_source_rule_arrays_and_inherited_caps_are_strict() {
    for (key, raw) in [
        ("STATIC_INTEL_SOURCE_RADAR_MAXIMUMS", "1,2,bad,4"),
        ("CAPTURED_OPERATIVE_INTEL_YIELD", "0.3,0.3,0.3"),
        ("DYNAMIC_INTEL_SOURCE_AIR_COMBAT_MULT_DECAY", "1.001"),
        ("DYNAMIC_INTEL_SOURCE_AIR_COMBAT_MAXIMUMS", "0,0,0,31"),
        ("DYNAMIC_INTEL_SOURCE_LAND_COMBAT_AGGREGAT_DIVISOR", "-1"),
        ("CAPTURED_OPERATIVE_MIN_FACTOR", "36"),
    ] {
        let sections = HashMap::from([("NINTEL".into(), HashMap::from([(key.into(), raw.into())]))]);
        assert!(IntelVisibilityRules::from_sections(&sections).is_err(), "{key}");
    }
    let sections = HashMap::from([(
        "NINTEL".into(),
        HashMap::from([
            ("STATIC_INTEL_SOURCE_RADAR_MAXIMUMS".into(), String::new()),
            ("DYNAMIC_INTEL_SOURCE_AIR_COMBAT_ABSOLUTE_MAXIMUMS".into(), String::new()),
        ]),
    )]);
    let rules = IntelVisibilityRules::from_sections(&sections).unwrap();
    assert_eq!(rules.sources.radar_maximums, [100.0; 4]);
    assert!(rules.sources.pools[2].absolute_maximums.is_none());
}

#[test]
fn intel_visibility_native_air_mission_threshold_has_its_own_exact_endpoint() {
    let rules = IntelVisibilityRules::default();
    assert_eq!(rules.air_mission_count(14, 29.9, 100), IntelCount::Unknown);
    assert_eq!(rules.air_mission_count(14, 30.0, 100), IntelCount::Range { lower: 50, upper: 150 });
    assert_eq!(rules.air_mission_count(14, 60.0, 100), IntelCount::Exact(100));
    assert_eq!(rules.air_mission_count(18, 100.0, 100), IntelCount::Unknown);
    assert_eq!(rules.air_mission_count(0, f64::NAN, 100), IntelCount::Unknown);
    let invalid =
        HashMap::from([("NINTEL".into(), HashMap::from([("AIR_MAPICON_MISSION_COUNT_INTEL_MIN".into(), vec!["0.7"; 18].join(","))]))]);
    assert!(IntelVisibilityRules::from_sections(&invalid).is_err());
}

#[test]
fn intel_visibility_aggregate_counts_preserve_uncertainty_and_unknown() {
    assert_eq!(
        IntelCount::sum([IntelCount::Exact(5), IntelCount::Range { lower: 2, upper: 9 }]),
        IntelCount::Range { lower: 7, upper: 14 }
    );
    assert_eq!(IntelCount::sum([IntelCount::Exact(5), IntelCount::Unknown]), IntelCount::Unknown);
    assert_eq!(IntelCount::sum([]), IntelCount::Exact(0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed NIntel source and mission rules")]
fn intel_visibility_installed_combat_captive_radar_and_mission_defines_are_loaded() {
    let dir = aoww_core::testkit::game_dir().expect("installed NIntel data");
    let rules = load(&dir).unwrap();
    for (key, value) in [
        ("CIVILIAN_TRADE_SHOW_TRADE_AMOUNTS", 0.0),
        ("CIVILIAN_INTEL_NEEDED_TO_SHOW_ANTI_AIR_REDUCTION", 0.3),
        ("NAVY_MIN_INTEL_TO_SHOW_EXISTING_CATEGORY_TYPES", 0.1),
        ("RAID_MIN_INTEL_FOR_WARNING_ON_LAUNCH", 0.1),
    ] {
        assert_eq!(rules.thresholds[key], value);
    }
    assert_eq!(rules.sources.pools[0].maximums, [0.0, 30.0, 5.0, 10.0]);
    assert_eq!(rules.sources.pools[1].absolute_maximums, Some([15.0, 0.0, 45.0, 25.0]));
    assert_eq!(rules.sources.pools[2].mult_decay, 0.985);
    assert_eq!(rules.sources.pools[3].mult_decay, 0.95);
    assert_eq!(rules.sources.captured_yield, [0.3; 4]);
    assert_eq!(rules.sources.radar_country_coverage, [9.0, 9.0, 0.0, 18.0]);
    assert_eq!(rules.sources.network_values, [20.0, 20.0, 25.0, 15.0]);
    assert_eq!(rules.array_thresholds["AIR_MAPICON_MISSION_COUNT_INTEL_MIN"], [0.3; 18]);
    assert_eq!(rules.array_thresholds["AIR_MAPICON_MISSION_COUNT_INTEL_MAX"], [0.6; 18]);
    assert_eq!(rules.air_mission_count(15, 60.0, 70), IntelCount::Exact(70));
    assert_eq!(rules.thresholds["NAVY_MAPICON_MISSION_COUNT_INTEL_MAX"], 0.8);
}

#[test]
fn intel_visibility_unknown_fuzzy_and_exact_use_native_category_endpoints() {
    let rules = IntelVisibilityRules::default();
    let kind = IntelCountKind::Divisions;
    assert_eq!(rules.count(kind, [100.0, 4.999, 100.0, 100.0], 100), IntelCount::Unknown);
    assert_eq!(rules.count(kind, [0.0, 5.0, 0.0, 0.0], 100), IntelCount::Range { lower: 20, upper: 180 });
    assert_eq!(rules.count(kind, [0.0, 37.5, 0.0, 0.0], 100), IntelCount::Range { lower: 60, upper: 140 });
    assert_eq!(rules.count(kind, [0.0, 70.0, 0.0, 0.0], 100), IntelCount::Exact(100));
    assert_eq!(rules.count(kind, [0.0, f64::NAN, 0.0, 0.0], 100), IntelCount::Unknown);
}

#[test]
fn intel_visibility_no_convoy_exact_limit_is_invented_and_fuzzy_zero_stays_a_range() {
    let rules = IntelVisibilityRules::default();
    assert_eq!(rules.counts[&IntelCountKind::Convoys].exact, None);
    assert_eq!(rules.count(IntelCountKind::Convoys, [100.0; 4], 100), IntelCount::Range { lower: 50, upper: 150 });
    assert_eq!(rules.count(IntelCountKind::Airwings, [0.0; 4], 0), IntelCount::Range { lower: 0, upper: 1 });
    assert_eq!(IntelCount::Unknown.to_string(), "???");
    assert_eq!(IntelCount::Range { lower: 2, upper: 9 }.to_string(), "2–9");
}

#[test]
fn intel_visibility_research_doctrines_templates_and_ports_have_independent_categories() {
    let rules = IntelVisibilityRules::default();
    let caps = rules.capabilities([50.0, 30.0, 70.0, 80.0]);
    assert!(caps.focus_tree && !caps.current_focus && !caps.focus_progress);
    assert_eq!(caps.tech_counts, [true; 4]);
    assert_eq!(caps.previous_research, [false, false, true, true]);
    assert_eq!(caps.current_research, [false, false, false, true]);
    assert_eq!(caps.grand_doctrines, [true; 3]);
    assert_eq!(caps.subdoctrines, [false, true, true]);
    assert_eq!(caps.mastery, [false, true, true]);
    assert!(caps.basic_templates && !caps.exact_templates && !caps.equipment_ratio);
    assert!(caps.navy_classes && !caps.navy_designs && caps.air_designs);
    assert_eq!((caps.naval_port_detail, caps.air_port_detail), (3, 3));
    assert!(caps.trade_partners && !caps.trade_routes && caps.resource_routes && !caps.resource_tooltips);
    assert!(!caps.supply_routes && !caps.supply_tooltips);
    assert!(!rules.visible("not_a_threshold", IntelCategory::Air, [100.0; 4]));
}

#[test]
fn intel_visibility_trade_aa_categories_and_raid_warning_use_independent_native_thresholds() {
    let rules = IntelVisibilityRules::default();
    let below = rules.capabilities([29.999, 9.999, 9.999, f64::NAN]);
    assert!(below.trade_amounts);
    assert!(!below.anti_air_reduction && !below.navy_categories);
    assert_eq!(below.raid_launch_warning, [true, false, false, false]);
    let at = rules.capabilities([30.0, 10.0, 10.0, 10.0]);
    assert!(at.anti_air_reduction && at.navy_categories);
    assert_eq!(at.raid_launch_warning, [true; 4]);
    let invalid = rules.capabilities([f64::NAN; 4]);
    assert!(!invalid.trade_amounts && !invalid.anti_air_reduction && !invalid.navy_categories);
    assert_eq!(invalid.raid_launch_warning, [false; 4]);
    let sections = HashMap::from([(
        "NINTEL".into(),
        HashMap::from([
            ("CIVILIAN_TRADE_SHOW_TRADE_AMOUNTS".into(), "0.4".into()),
            ("CIVILIAN_INTEL_NEEDED_TO_SHOW_ANTI_AIR_REDUCTION".into(), "0.5".into()),
            ("NAVY_MIN_INTEL_TO_SHOW_EXISTING_CATEGORY_TYPES".into(), "0.6".into()),
            ("RAID_MIN_INTEL_FOR_WARNING_ON_LAUNCH".into(), "0.7".into()),
        ]),
    )]);
    let overridden = IntelVisibilityRules::from_sections(&sections).unwrap().capabilities([40.0, 70.0, 60.0, 69.999]);
    assert!(overridden.trade_amounts && overridden.navy_categories && !overridden.anti_air_reduction);
    assert_eq!(overridden.raid_launch_warning, [false, true, false, false]);
}

#[test]
fn intel_visibility_source_overrides_replace_defaults_with_strict_finite_values() {
    let sections = HashMap::from([
        ("NCOUNTRY".into(), HashMap::from([("INTEL_FROM_ALLIANCE_FACTOR".into(), "0.7".into())])),
        (
            "NINTEL".into(),
            HashMap::from([
                ("ARMY_ARMY_COUNT_RANGE_INTEL_MAX".into(), "0.9".into()),
                ("CIVILIAN_CONVOYS_RANGE_INTEL_MAX".into(), "0.8".into()),
                ("COUNTRY_LEVEL_INTEL_MAXIMUMS".into(), "90,80,70,60".into()),
                ("STATIC_INTEL_SOURCE_BROKEN_CYPHER_MAXIMUMS".into(), "".into()),
                ("INTEL_TO_SHOW_GRAND_DOCTRINE".into(), "0.2,0.4,0.6".into()),
            ]),
        ),
    ]);
    let rules = IntelVisibilityRules::from_sections(&sections).unwrap();
    assert_eq!(rules.alliance_factor, 0.7);
    assert_eq!(rules.country_maximums, [90.0, 80.0, 70.0, 60.0]);
    assert_eq!(rules.cipher_maximums, rules.country_maximums);
    assert_eq!(rules.counts[&IntelCountKind::Divisions].exact, Some(0.9));
    assert_eq!(rules.counts[&IntelCountKind::Convoys].exact, Some(0.8));
    assert_eq!(rules.capabilities([0.0, 30.0, 30.0, 30.0]).grand_doctrines, [true, false, false]);
    for (key, raw) in [
        ("INTEL_TO_SHOW_TECH_COUNT", "0.5,bad,0.3,0.3"),
        ("COUNTRY_LEVEL_INTEL_MAXIMUMS", "100,100,100"),
        ("ARMY_ARMY_COUNT_RANGE_INTEL_MAX", "0.01"),
        ("CIVILIAN_FUEL_RANGE_INTEL_MIN", "NaN"),
    ] {
        let malformed = HashMap::from([("NINTEL".into(), HashMap::from([(key.into(), raw.into())]))]);
        assert!(IntelVisibilityRules::from_sections(&malformed).is_err(), "{key} must not silently become its default");
    }
}

#[test]
fn intel_visibility_map_cutoffs_are_a_numeric_bonus_and_do_not_expose_contacts() {
    let rules = IntelVisibilityRules::default();
    assert_eq!(rules.map_bonus(0.0), -50.0);
    assert_eq!(rules.map_bonus(40.0), 0.0);
    assert!((rules.map_bonus(50.0) - 25.0).abs() < 1e-8);
    assert_eq!(rules.map_bonus(100.0), 100.0);
}

#[test]
fn intel_visibility_define_array_overrides_and_present_malformed_sources_do_not_silently_default() {
    let dir = std::env::temp_dir().join(format!("aoww-intel-source-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("common/defines")).unwrap();
    let defines = dir.join("common/defines/intel.lua");
    std::fs::write(
        &defines,
        "NDefines.NIntel = {\n COUNTRY_LEVEL_INTEL_MAXIMUMS = { 90, 80, 70, 60 },\n INTEL_TO_SHOW_GRAND_DOCTRINE = { 0.2, 0.4, 0.6 },\n}\n",
    )
    .unwrap();
    let rules = load(&dir).unwrap();
    assert_eq!(rules.country_maximums, [90.0, 80.0, 70.0, 60.0]);
    assert_eq!(rules.array_thresholds["INTEL_TO_SHOW_GRAND_DOCTRINE"], [0.2, 0.4, 0.6]);
    std::fs::write(&defines, "NDefines.NIntel = {\n COUNTRY_LEVEL_INTEL_MAXIMUMS = { 100, bad, 100, 100 },\n}\n").unwrap();
    assert!(
        matches!(std::panic::catch_unwind(|| load(&dir)), Err(_) | Ok(Err(_))),
        "invalid array token must survive the Lua reader until validation"
    );
    std::fs::write(&defines, "NDefines.NIntel = {\n}\n").unwrap();
    std::fs::create_dir_all(dir.join("common/ideologies")).unwrap();
    std::fs::write(
        dir.join("common/ideologies/invalid.txt"),
        "ideologies = { democratic = { modifiers = { army_intel_to_others = missing_value } } }",
    )
    .unwrap();
    assert!(load(&dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed intelligence sources")]
fn intel_visibility_installed_thresholds_ideology_cipher_and_legacy_technology_are_loaded() {
    let dir = aoww_core::testkit::game_dir().expect("installed intelligence data");
    let rules = load(&dir).unwrap();
    assert_eq!(rules.country_maximums, [100.0; 4]);
    assert_eq!(rules.cipher_maximums, [60.0; 4]);
    assert_eq!(rules.alliance_factor, 0.3);
    assert_eq!(rules.passive_cipher, [10.0; 4]);
    assert_eq!(rules.active_cipher, [50.0; 4]);
    assert_eq!(rules.ideology_to_others, IntelVisibilityRules::default().ideology_to_others);
    assert_eq!(rules.counts.len(), 19);
    assert_eq!(rules.counts[&IntelCountKind::Divisions], IntelCountRule { minimum: 0.05, exact: Some(0.7), range_at_lowest: 0.8 });
    assert_eq!(rules.counts[&IntelCountKind::Ships].exact, Some(0.8));
    assert_eq!(rules.counts[&IntelCountKind::Convoys].exact, None);
    assert_eq!(rules.technology_modifiers["basic_encryption"]["encryption"], 1.0);
    assert_eq!(rules.technology_modifiers["basic_decryption"]["decryption"], 1.0);
    let loaded = aoww_core::intelligence::load(&dir).unwrap();
    assert_eq!(loaded.visibility.array_thresholds["INTEL_TO_SHOW_CURRENTLY_RESEARCHED"], [0.8; 4]);
}
