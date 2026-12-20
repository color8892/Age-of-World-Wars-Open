use super::*;

fn one(freedom: u16, remainder: i32) -> SubjectState {
    SubjectState {
        overlord: vec![Some(1)],
        autonomy_state: vec!["autonomy_puppet".into()],
        autonomy_freedom: vec![freedom],
        autonomy_freedom_remainder: vec![remainder],
        autonomy_level_changed_day: vec![u32::MAX],
    }
}

#[test]
fn small_gains_accumulate_in_the_remainder() {
    let mut s = one(100, 0);
    // 0.3 points out of 10000 total = 0.3 freedom points each call.
    s.add_score(0, 0.3, 10_000);
    assert_eq!((s.autonomy_freedom[0], s.autonomy_freedom_remainder[0]), (100, 300_000));
    s.add_score(0, 0.3, 10_000);
    assert_eq!((s.autonomy_freedom[0], s.autonomy_freedom_remainder[0]), (101, -400_000));
}

#[test]
fn clamps_drop_the_remainder_and_bad_input_is_ignored() {
    let mut s = one(9_999, 400_000);
    s.add_score(0, 5.0, 10_000);
    assert_eq!((s.autonomy_freedom[0], s.autonomy_freedom_remainder[0]), (FREEDOM_MAX, 0));
    s.add_score(0, -20_000.0, 10_000);
    assert_eq!((s.autonomy_freedom[0], s.autonomy_freedom_remainder[0]), (0, 0));
    s.add_score(0, f64::NAN, 10_000);
    s.add_score(7, 1.0, 10_000);
    assert_eq!((s.autonomy_freedom[0], s.autonomy_freedom_remainder[0]), (0, 0));
}

#[test]
fn save_round_trip_and_consistency() {
    let mut s = one(42, -7);
    s.autonomy_level_changed_day[0] = 3;
    let mut w = Bin::writer();
    s.state(&mut w, 1);
    let bytes = w.written().unwrap();
    let mut back = one(0, 0);
    let mut r = Bin::reader(bytes);
    back.state(&mut r, 1);
    r.done().unwrap();
    assert_eq!(back, s);
    assert!(s.is_consistent(1, 3));
    assert!(!s.is_consistent(1, 2));
    assert!(!s.is_consistent(2, 3));
}
