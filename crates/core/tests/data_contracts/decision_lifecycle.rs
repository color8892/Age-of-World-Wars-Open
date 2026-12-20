use aoww_core::pdx;
use aoww_core::targeted_decision_data::TargetedDecisionData;

fn data(body: &str) -> TargetedDecisionData {
    TargetedDecisionData::from_str("common/decisions/lifecycle_fixture.txt", body)
}

#[test]
fn targeted_lifecycle_source_defaults_and_timeout_presence_are_independent() {
    let data = data(
        r#"category = {
        plain = { targets = { BBB } }
        timed_decision = { targets = { BBB } days_decision_timeout = -2 }
        mission = { targets = { BBB } days_mission_timeout = 0 selectable_mission = yes }
    }"#,
    );
    let plain = data.find_record("category", "plain").unwrap();
    assert!(plain.is_good);
    assert!(!plain.native_timerful && !plain.native_mission && !plain.is_mission());
    assert!(!plain.fire_only_once && !plain.selectable_mission);
    assert!(plain.native_lifecycle_error.is_none());
    assert!(plain.native_timeout_source().is_none());
    let timed = data.find_record("category", "timed_decision").unwrap();
    assert!(timed.native_timerful && !timed.native_mission);
    assert!(!timed.is_mission(), "legacy/UI item type is separate from native B00");
    assert_eq!(timed.native_timeout_source().unwrap().value.original_scalar(), Some("-2"));
    assert!(!timed.unclassified_keys.iter().any(|key| key == "days_decision_timeout"));
    let mission = data.find_record("category", "mission").unwrap();
    assert!(mission.native_timerful && mission.native_mission && mission.is_mission());
    assert!(mission.selectable_mission);
}

#[test]
fn targeted_lifecycle_source_timeout_aliases_last_write_the_shared_expression() {
    let data = data(
        r#"category = {
        mixed = {
            targets = { BBB }
            days_mission_timeout = 10
            days_decision_timeout = 20
            days_mission_timeout = -3.99999999999999999
            days_decision_timeout = -9223372036854775809
        }
        reverse = { targets = { BBB } days_decision_timeout = 8 days_mission_timeout = -1 }
    }"#,
    );
    let mixed = data.find_record("category", "mixed").unwrap();
    assert!(mixed.native_timerful && mixed.native_mission);
    let source = mixed.native_timeout_source().unwrap();
    assert_eq!(source.field, "days_decision_timeout");
    assert_eq!(source.ordinal, 4);
    assert_eq!(source.value.original_scalar(), Some("-9223372036854775809"));
    assert!(source.error.is_none(), "domain validation belongs to the checked runtime evaluator");
    assert_eq!(mixed.native_timer_source("days_mission_timeout").unwrap().value.original_scalar(), Some("-3.99999999999999999"));
    assert_eq!(mixed.native_timer_sources.len(), 4);
    let reverse = data.find_record("category", "reverse").unwrap();
    assert_eq!(reverse.native_timeout_source().unwrap().field, "days_mission_timeout");
    assert_eq!(reverse.native_timeout_source().unwrap().value.original_scalar(), Some("-1"));
}

#[test]
fn targeted_lifecycle_source_booleans_last_write_without_silent_invalid_defaults() {
    let data = data(
        r#"category = {
        ordered = {
            targets = { BBB }
            is_good = no is_good = yes is_good = no
            fire_only_once = yes fire_only_once = no
            selectable_mission = yes selectable_mission = no
            cancel_if_not_visible = no cancel_if_not_visible = yes
        }
        invalid = { targets = { BBB } is_good = invalid is_good = yes }
        invalid_op = { targets = { BBB } fire_only_once > yes }
        invalid_block = { targets = { BBB } selectable_mission = { always = yes } }
    }"#,
    );
    let ordered = data.find_record("category", "ordered").unwrap();
    assert!(!ordered.is_good && !ordered.fire_only_once && !ordered.selectable_mission);
    assert!(ordered.cancel_if_not_visible);
    assert!(ordered.native_lifecycle_error.is_none());
    for name in ["invalid", "invalid_op", "invalid_block"] {
        assert!(data.find_record("category", name).unwrap().native_lifecycle_error.is_some(), "{name}");
    }
}

#[test]
fn targeted_lifecycle_source_keeps_original_constants_nested_scripts_and_invalid_last_assignment() {
    let data = data(
        r#"
        @precise = -0.999999999999999999
        @precise = 99
        category = { decision = {
            targets = { BBB }
            days_remove = @precise
            days_re_enable = { base = -2.000019 modifier = { factor = @precise always = yes } }
            days_decision_timeout = 5
            days_decision_timeout > -6
        } }
    "#,
    );
    let record = data.find_record("category", "decision").unwrap();
    let remove = record.native_timer_source("days_remove").unwrap();
    assert_eq!(remove.value.original_scalar(), Some("@precise"));
    assert_eq!(remove.constants["@precise"], "-0.999999999999999999");
    let cooldown = record.native_timer_source("days_re_enable").unwrap();
    let expression = cooldown.value.as_block().unwrap();
    assert_eq!(expression.get("base").unwrap().original_scalar(), Some("-2.000019"));
    assert_eq!(expression.get("modifier").unwrap().as_block().unwrap().get("factor").unwrap().original_scalar(), Some("@precise"));
    let timeout = record.native_timeout_source().unwrap();
    assert_eq!(timeout.op, pdx::Op::Gt);
    assert_eq!(timeout.value.original_scalar(), Some("-6"));
    assert!(timeout.error.is_some(), "bad last assignment cannot fall back to earlier valid5");
}

#[test]
fn targeted_lifecycle_source_tagged_values_cannot_masquerade_as_plain_numeric_blocks() {
    let data = data(
        r#"category = {
        direct = { targets = { BBB } days_mission_timeout = rgb { 1 2 3 } }
        nested = { targets = { BBB } days_decision_timeout = { base = 5 extra = hsv { 1 2 3 } } }
    }"#,
    );
    for name in ["direct", "nested"] {
        let record = data.find_record("category", name).unwrap();
        assert!(record.native_timerful);
        assert!(record.native_timeout_source().unwrap().error.as_deref().unwrap().contains("tagged timer"));
    }
}

#[test]
fn targeted_lifecycle_source_native_body_preserves_constants_without_changing_legacy_projection() {
    let data = data(
        r#"
        @precise = 0.1234567890123456789
        category = { decision = {
            targets = { BBB }
            modifier = { license_production_speed = @precise }
            days_remove = @precise
        } }
    "#,
    );
    let record = data.find_record("category", "decision").unwrap();
    let raw = record.native_body.get("modifier").unwrap().as_block().unwrap().get("license_production_speed").unwrap();
    assert_eq!(raw.original_scalar(), Some("@precise"));
    assert_eq!(record.native_constants["@precise"], "0.1234567890123456789");
    assert_eq!(record.native_body.get("days_remove").unwrap().original_scalar(), Some("@precise"));
    let legacy = record.raw_body.get("modifier").unwrap().as_block().unwrap().get("license_production_speed").unwrap();
    assert_eq!(legacy.original_scalar(), None);
    assert_eq!(legacy.as_f64(), Some("0.1234567890123456789".parse::<f64>().unwrap()));
}
