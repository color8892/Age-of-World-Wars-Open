use super::*;
#[test]
fn naval_search_chosen_crypto_is_continuous_signed_and_visibility_multiplies_every_source() {
    let r = NavalSearchRules::default();
    for (diff, want) in [(0.0, 0.0), (4.99, 0.0), (5.0, 0.0), (22.5, 0.5), (40.0, 1.0), (80.0, 1.0), (-22.5, -0.5), (-40.0, -1.0)] {
        assert_eq!(r.crypto_fraction(diff), want);
    }
    assert_eq!(r.progress(20.0, 0.2, false, false, Some(30.0), Some(30.0)), 4.0);
    assert_eq!(r.progress(20.0, 0.2, false, false, Some(40.0), Some(30.0)), 6.0);
    assert_eq!(
        r.progress(20.0, 1.0, true, false, Some(30.0), Some(30.0)),
        16.0,
        "enemy spotting reduction is independent of repair visibility"
    );
    assert!(
        (r.progress(20.0, 0.9, true, false, Some(20.0), Some(30.0)) - 9.4).abs() < 1e-12,
        "repair visibility and fleeing speed each apply once"
    );
    assert_eq!(r.progress(20.0, 0.2, true, false, Some(20.0), Some(30.0)), 0.01);
    assert_eq!(r.progress(-10.0, 1.0, false, false, None, None), 0.01);
    assert_eq!(r.progress(20.0, 1.0, false, false, None, None), 20.0, "anonymous target has no guessed speed");
}
#[test]
fn naval_search_native_constants_load_and_malformed_present_values_refuse() {
    let mut r = NavalSearchRules::default();
    load_sections(
        &HashMap::from([
            ("NNAVY".into(), HashMap::from([("BASE_SPOTTING".into(), "2".into())])),
            ("NINTEL".into(), HashMap::from([("NAVY_INTEL_BASE_SPOTTING_BONUS_MAX_INTEL_FOR_BONUS".into(), "50".into())])),
        ]),
        &mut r,
    )
    .unwrap();
    assert_eq!((r.base, r.crypto_max), (2.0, 50.0));
    for (key, value) in [("BASE_SPOTTING", "NaN"), ("MIN_SPOTTING_PROGRESS", "0"), ("SPOTTING_MISSION_DETECTION_THRESHOLD_MEDIUM", "100")] {
        assert!(
            load_sections(
                &HashMap::from([("NNAVY".into(), HashMap::from([(key.into(), value.into())]))]),
                &mut NavalSearchRules::default()
            )
            .is_err()
        );
    }
}
