use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path =
            std::env::temp_dir().join(format!("aoww-opinion-loader-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, definitions: &str) {
        std::fs::write(self.0.join(name), format!("opinion_modifiers = {{ {definitions} }}")).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn opinion_templates_use_runtime_trust_bounds_and_default_zero_before_clamping() {
    let f = Fixture::new();
    f.write("a.txt", "good={value=200} bad={value=-200} empty={} positive={min_trust=5 max_trust=9} explicit={value=32000 min_trust=-7 max_trust=12} wrapped_bounds={value=200 min_trust=-65559 max_trust=65577} wrapped_value={value=32768} min_i32={value=-2147483648} max_i32={value=2147483647}");
    let (values, timers, extras) = load_with_trust_bounds(&f.0, -23, 41);
    for (id, expected) in [
        ("good", 41),
        ("bad", -23),
        ("empty", 0),
        ("positive", 5),
        ("explicit", 12),
        ("wrapped_bounds", 41),
        ("wrapped_value", -23),
        ("min_i32", 0),
        ("max_i32", -1),
    ] {
        assert_eq!(values.get(id), Some(&Some(expected)), "{id}");
    }
    assert!(timers.is_empty());
    assert_eq!(extras["good"].min_trust, Some(-23));
    assert_eq!(extras["good"].max_trust, Some(41));
    assert_eq!(extras["explicit"].min_trust, Some(-7));
    assert_eq!(extras["explicit"].max_trust, Some(12));
    // These are template trust bounds, independent of final opinion caps.
    let (defaults, _, _) = load(&f.0);
    assert_eq!(defaults["good"], Some(100));
    assert_eq!(defaults["bad"], Some(-100));
    assert_eq!(defaults["wrapped_value"], Some(-100), "32768 stores -32768 before the template clamp");
    let (wrapped_defaults, _, wrapped_extras) = load_with_trust_bounds(&f.0, -65559, 65577);
    assert_eq!(wrapped_defaults["good"], Some(41));
    assert_eq!(wrapped_defaults["bad"], Some(-23));
    assert_eq!((wrapped_extras["good"].min_trust, wrapped_extras["good"].max_trust), (Some(-23), Some(41)));
}

#[test]
fn opinion_template_duration_is_signed16_source_order_overwrite_and_nonpositive_permanent() {
    let f = Fixture::new();
    f.write("a.txt", "a={days=7 months=2 years=1} b={years=1 months=2 days=7} repeat={days=4 months=3 days=11} negative={days=8 years=-1} zero={months=0} missing={} edge={days=32767} month={months=1092} year={years=89} wrapped_month={months=1093} wrapped_year={years=-90} wrapped_days={days=32768} wrapped_operand={months=65537}");
    let (values, timers, _) = load_with_trust_bounds(&f.0, -100, 100);
    for (id, expected) in [
        ("a", 365),
        ("b", 7),
        ("repeat", 11),
        ("edge", 32767),
        ("month", 32760),
        ("year", 32485),
        ("wrapped_year", 32686),
        ("wrapped_operand", 30),
    ] {
        assert_eq!(timers.get(id), Some(&expected), "{id}");
        assert_eq!(values[id], Some(0));
    }
    for id in ["negative", "zero", "missing", "wrapped_month", "wrapped_days"] {
        assert_eq!(values[id], Some(0));
        assert!(!timers.contains_key(id), "{id} is permanent");
    }
}

#[test]
fn opinion_template_unsupported_numeric_domains_do_not_publish_partial_metadata() {
    let f = Fixture::new();
    f.write("a.txt", "plain={value=1} low={value=-32768 min_trust=-32768 max_trust=32767} high={value=32767 min_trust=-32768 max_trust=32767} overflow={value=2147483648 days=2} underflow={value=-2147483649} fraction={value=1.5} leading_zero={value=001} prefix={value=12tail} exponent={value=1e0} month_overflow={months=2147483648} year_overflow={years=-2147483649} inverted={min_trust=2 max_trust=1} bad={value=no days=2 decay=1 trade=yes} unknown={value=3 invented=yes}");
    let (values, timers, extras) = load_with_trust_bounds(&f.0, -100, 100);
    assert_eq!(values["low"], Some(-32768));
    assert_eq!(values["high"], Some(32767));
    for id in [
        "overflow",
        "underflow",
        "fraction",
        "leading_zero",
        "prefix",
        "exponent",
        "month_overflow",
        "year_overflow",
        "inverted",
        "bad",
        "unknown",
    ] {
        assert_eq!(values[id], None, "{id}");
        assert!(!timers.contains_key(id));
        assert!(!extras.contains_key(id));
    }
    for (lo, hi) in [(-32769, 100), (-100, 32768), (5, 4)] {
        let (values, _, _) = load_with_trust_bounds(&f.0, lo, hi);
        assert_eq!(values["plain"], None, "unsupported runtime trust bounds {lo}..{hi}");
        assert_eq!(values["overflow"], None);
    }
}

#[test]
fn opinion_template_duplicate_fields_and_sorted_ids_keep_last_definition_metadata() {
    let f = Fixture::new();
    // Write in reverse filesystem insertion order; filename order is authoritative.
    f.write("z.txt", "replace={value=8 value=-9 min_trust=-1 min_trust=-12 max_trust=2 max_trust=10} broken={value=no} flags={trade=yes trade=no target=no target=yes decay=0.125}");
    f.write("a.txt", "replace={value=3 months=2 decay=1 trade=yes} broken={value=4 days=3 target=yes}");
    let (values, timers, extras) = load_with_trust_bounds(&f.0, -100, 100);
    assert_eq!(values["replace"], Some(-9));
    assert!(!timers.contains_key("replace"));
    assert_eq!(extras["replace"].decay_milli, 0);
    assert_eq!(extras["replace"].decay_raw, Some(0));
    assert!(!extras["replace"].trade);
    assert_eq!((extras["replace"].min_trust, extras["replace"].max_trust), (Some(-12), Some(10)));
    assert_eq!(values["broken"], None);
    assert!(!timers.contains_key("broken"));
    assert!(!extras.contains_key("broken"));
    assert!(!extras["flags"].trade);
    assert!(extras["flags"].target);
    assert_eq!(extras["flags"].decay_raw, Some(12_500));
    assert_eq!(extras["flags"].decay_milli, 125, "nonnegative raw-to-milli display adapter");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_opinion_templates_apply_default_trust_caps_to_cheats_and_keep_participation_permanent() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let (values, timers, extras) = load_with_trust_bounds(&dir.join("common/opinion_modifiers"), -100, 100);
    assert_eq!(values["cheat_opinion_modifier_good"], Some(100));
    assert_eq!(values["cheat_opinion_modifier_bad"], Some(-100));
    for id in ["fascists_in_government", "communists_in_government"] {
        assert_eq!(values[id], Some(15));
        assert!(!timers.contains_key(id));
        assert_eq!((extras[id].min_trust, extras[id].max_trust), (Some(-100), Some(100)));
    }
}

#[test]
fn opinion_template_decay_keeps_signed_five_digit_raw_source_and_last_field() {
    let f = Fixture::new();
    f.write("a.txt", "absent={} precise={decay=0.123456789} negative={decay=-2.3456789} tiny_negative={decay=-0.000019} long={decay=4.9999999999999999} repeated={decay=1 decay=-0.123459} display_overflow={decay=4294967.296}");
    let (values, _, extras) = load_with_trust_bounds(&f.0, -100, 100);
    for (id, raw, display) in [
        ("absent", 0, 0),
        ("precise", 12_345, 123),
        ("negative", -234_567, 0),
        ("tiny_negative", -1, 0),
        ("long", 499_999, 4_999),
        ("repeated", -12_345, 0),
        ("display_overflow", 429_496_729_600, 0),
    ] {
        assert_eq!(values[id], Some(0), "{id}");
        assert_eq!(extras[id].decay_raw, Some(raw), "{id} retains source fixed precision");
        assert_eq!(extras[id].decay_milli, display, "{id} display is non-authoritative");
    }
    assert_eq!(OpinionExtra::default().decay_raw, None, "synthetic legacy fields remain distinguishable from loaded zero");
}

#[test]
fn opinion_template_invalid_raw_decay_does_not_publish_supported_definition() {
    let f = Fixture::new();
    f.write("a.txt", "malformed={value=2 decay=no} overflow={decay=922337203685477.5808} computed={decay=1e-3}");
    let (values, timers, extras) = load_with_trust_bounds(&f.0, -100, 100);
    for id in ["malformed", "overflow", "computed"] {
        assert_eq!(values[id], None, "{id}");
        assert!(!timers.contains_key(id));
        assert!(!extras.contains_key(id));
    }
}
