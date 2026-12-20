use super::*;

#[test]
fn unit_mastery_round_trips() {
    let mut daily = vec![UnitMasteryDaily { day: 9, country: 2, track: "infantry".into(), contribution_micro: 7_500_000, credited: 120 }];
    let mut w = Bin::writer();
    w.vec(&mut daily);
    let mut back: Vec<UnitMasteryDaily> = Vec::new();
    let mut r = Bin::reader(w.written().unwrap());
    r.vec(&mut back);
    r.done().unwrap();
    assert_eq!(back, daily);
}

#[test]
fn command_power_is_spent_and_refunded_for_known_countries_only() {
    let mut e = ExperienceState { command_power: vec![500, i32::MAX - 10], ..Default::default() };
    e.spend_command_power(0, 120);
    e.refund_command_power(1, 50);
    e.spend_command_power(2, 1);
    e.refund_command_power(2, 1);
    assert_eq!(e.command_power, vec![380, i32::MAX]);
}
