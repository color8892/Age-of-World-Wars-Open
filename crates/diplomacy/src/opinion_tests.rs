use super::*;

const TRUST: (i32, i32) = (-100, 100);

fn t(value: i32, min: Option<i32>, max: Option<i32>) -> Option<Template> {
    template(value, min, max, TRUST.0, TRUST.1)
}

#[test]
fn template_clamps_the_start_into_its_own_or_the_trust_bounds() {
    assert_eq!(t(25, None, None), Some(Template { base: 2_500_000, lo: -10_000_000, hi: 10_000_000 }));
    assert_eq!(t(-50, Some(-20), None).unwrap().base, -2_000_000);
    assert_eq!(t(50, None, Some(10)).unwrap().base, 1_000_000);
}

#[test]
fn template_rejects_crossed_bounds_and_values_outside_signed_16_bits() {
    assert_eq!(t(0, Some(5), Some(-5)), None);
    assert_eq!(t(40_000, None, None), None);
    assert_eq!(template(0, None, None, -40_000, 0), None);
}

#[test]
fn decay_moves_toward_zero_without_crossing_it() {
    let tpl = t(0, None, None).unwrap();
    assert_eq!(decayed(150_000, 100_000, tpl), Some(50_000));
    assert_eq!(decayed(50_000, 100_000, tpl), Some(0));
    assert_eq!(decayed(-150_000, 100_000, tpl), Some(-50_000));
    assert_eq!(decayed(-50_000, 100_000, tpl), Some(0));
    assert_eq!(decayed(0, 100_000, tpl), Some(0));
}

#[test]
fn negative_decay_grows_the_amount_but_stays_in_bounds() {
    let tpl = t(0, Some(-2), Some(2)).unwrap();
    assert_eq!(decayed(150_000, -100_000, tpl), Some(200_000));
    assert_eq!(decayed(-150_000, -100_000, tpl), Some(-200_000));
}

#[test]
fn decay_outside_signed_64_bits_is_refused() {
    let tpl = t(0, None, None).unwrap();
    assert_eq!(decayed(-1, i64::MIN, tpl), None);
    assert_eq!(decayed(1, i64::MIN, tpl), None);
    assert_eq!(decayed(-1, i64::MAX, tpl), Some(0));
}

#[test]
fn whole_milli_truncates_toward_zero() {
    assert_eq!(whole_milli(299_999), 2000);
    assert_eq!(whole_milli(-299_999), -2000);
    assert_eq!(whole_milli(99_999), 0);
}
