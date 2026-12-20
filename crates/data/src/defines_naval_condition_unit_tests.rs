use super::*;

#[test]
fn naval_engagement_define_arrays_load_and_reject_malformed_values() {
    let section = |repair: &str, escape: &str| {
        HashMap::from([(
            "NNAVY".to_owned(),
            HashMap::from([
                ("MIN_REPAIR_FOR_JOINING_COMBATS".to_owned(), repair.to_owned()),
                ("SUBMARINE_ESCAPE_RATIOS".to_owned(), escape.to_owned()),
            ]),
        )])
    };
    let mut rules = NavalConditionRules::default();
    load_sections(&section("0,0.4,0.6,0.8,0", "100,4,2,1,0.2"), &mut rules).unwrap();
    assert_eq!(rules.join_repair, [0.0, 0.4, 0.6, 0.8, 0.0]);
    assert_eq!(rules.sub_escape_ratios, [100.0, 4.0, 2.0, 1.0, 0.2]);
    for (repair, escape) in [("0,1.1,0,0,0", "1,2,3,4,5"), ("0,0,0,0,0", "1,2,3,4"), ("0,0,0,0,0", "1,2,NaN,4,5")] {
        assert!(load_sections(&section(repair, escape), &mut Default::default()).is_err());
    }
}

#[test]
fn strategy_peace_naval_assessment_define_percentages_are_normalized_and_invalid_values_fail() {
    let section = |factor: &str, low: &str, medium: &str| {
        HashMap::from([(
            "NNAVY".into(),
            HashMap::from([
                ("AGGRESSION_CONVOY_STRENGTH_FACTOR".into(), factor.into()),
                ("INTEL_LEVEL_LOW_STRENGTH_ESTIMATE_HALF_RANGE_PERCENTAGE".into(), low.into()),
                ("INTEL_LEVEL_MEDIUM_STRENGTH_ESTIMATE_HALF_RANGE_PERCENTAGE".into(), medium.into()),
            ]),
        )])
    };
    let mut rules = NavalConditionRules::default();
    load_sections(&section("0.3", "20", "10"), &mut rules).unwrap();
    assert_eq!(rules.convoy_strength_factor, 0.3);
    assert_eq!(rules.intel_strength_half_range, [0.2, 0.1]);
    for (factor, low, medium) in [("NaN", "20", "10"), ("-1", "20", "10"), ("0.3", "101", "10"), ("0.3", "5", "10")] {
        assert!(load_sections(&section(factor, low, medium), &mut Default::default()).is_err());
    }
}
