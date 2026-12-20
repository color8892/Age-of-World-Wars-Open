use super::*;
#[test]
fn clock_fixture_anchor_and_region_projection_are_pure() {
    assert_eq!(clock_text(3661), "UTC 01:01");
    assert_eq!(clock_text(86400 + 60), "UTC 00:01");
    assert_eq!(tooltip_anchor(true, (1280, 720), [2.0, 3.0]), (1280.0, 720.0));
    assert_eq!(tooltip_anchor(false, (1280, 720), [2.0, 3.0]), (18.0, 19.0));
    let defaults = crate::strategic_regions::RegionData::default();
    let data = crate::strategic_regions::RegionData {
        regions: vec![
            crate::strategic_regions::Region { provinces: vec![1, 2], ..Default::default() },
            crate::strategic_regions::Region { provinces: vec![3], ..Default::default() },
        ],
        ..defaults
    };
    assert_eq!(regions(&data, 1, false).len(), 1);
    assert_eq!(regions(&data, 1, true).len(), 2);
    assert!(regions(&data, 0, false).is_empty());
}
#[test]
fn nato_overlay_preserves_counter_number_and_bar_pixels() {
    let mut image = Image::new(66, 27);
    image.rgba.fill(91);
    let before = image.clone();
    nato_generic(&mut image, 9, 8);
    assert_ne!(image.rgba, before.rgba);
    for y in 0..27 {
        for x in 32..66 {
            assert_eq!(image.pixel(x, y), before.pixel(x, y));
        }
    }
}
#[test]
fn offscreen_clock_is_explicit_and_never_uses_a_renderer_as_native_evidence() {
    assert_eq!(session_clock(true, false, None), None);
    assert_eq!(session_clock(true, false, Some(3661)), Some(3661));
    assert_eq!(session_clock(false, false, Some(3661)), None);
}

#[test]
fn clock_selector_validation_is_strict_and_never_loads_user_settings() {
    let (world, data) = crate::testkit::world(crate::sim::WarMode::None);
    let windows = std::collections::HashMap::new();
    assert_eq!(super::super::validate_batch_panel(&world, &data, 0, "qol_clock:3661", &windows).unwrap(), "qol_clock:3661");
    for panel in ["qol_clock:", "qol_clock:-1", "qol_clock:NaN", "qol_clock:1:2", "qol_clock", "unknown_qol"] {
        assert!(super::super::validate_batch_panel(&world, &data, 0, panel, &windows).is_err(), "{panel}");
    }
}
