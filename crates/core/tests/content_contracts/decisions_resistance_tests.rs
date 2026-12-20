use aoww_core::decisions::{DecisionData, load};

use aoww_core::testkit::script;

#[test]
fn resistance_trigger_catalog_state_suffixes_override_default_in_registration_order() {
    let mut data = DecisionData::default();
    data.register_scripted_trigger("should_initiate_resistance", script("always=yes"));
    data.register_scripted_trigger("should_initiate_resistance_5_6", script("always=no"));
    assert_eq!(data.resistance_trigger_for_state(4).unwrap().get_str("always"), Some("yes"));
    assert_eq!(data.resistance_trigger_for_state(5).unwrap().get_str("always"), Some("no"));
    assert_eq!(data.resistance_trigger_for_state(6).unwrap().get_str("always"), Some("no"));
    data.register_scripted_trigger("should_initiate_resistance_5", script("always=yes"));
    assert_eq!(data.resistance_trigger_for_state(5).unwrap().get_str("always"), Some("yes"));
    assert_eq!(data.resistance_trigger_for_state(6).unwrap().get_str("always"), Some("no"));
    data.register_scripted_trigger("should_initiate_resistance_5_6", script("always=yes"));
    assert_eq!(data.resistance_trigger_for_state(5).unwrap().get_str("always"), Some("yes"));
    assert_eq!(data.resistance_trigger_for_state(6).unwrap().get_str("always"), Some("yes"));
}

#[test]
fn resistance_trigger_catalog_source_file_order_and_missing_override_do_not_follow_hash_order() {
    let dir = std::env::temp_dir().join(format!("aoww-resistance-catalog-{}", std::process::id()));
    let triggers = dir.join("common/scripted_triggers");
    std::fs::create_dir_all(&triggers).unwrap();
    std::fs::write(triggers.join("20-later.txt"), "should_initiate_resistance_5={always=yes}").unwrap();
    std::fs::write(triggers.join("10-earlier.txt"), "should_initiate_resistance={always=yes} should_initiate_resistance_5_6={always=no}")
        .unwrap();
    let mut data = load(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(data.resistance_trigger_for_state(5).unwrap().get_str("always"), Some("yes"));
    assert_eq!(data.resistance_trigger_for_state(6).unwrap().get_str("always"), Some("no"));
    assert_eq!(data.resistance_trigger_for_state(7).unwrap().get_str("always"), Some("yes"));
    data.scripted_triggers.remove("should_initiate_resistance_5");
    assert!(data.resistance_trigger_for_state(5).is_none(), "an indexed but absent body must not become the default allow");
}
