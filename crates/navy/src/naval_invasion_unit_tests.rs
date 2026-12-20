use super::*;

#[test]
fn landing_progress_and_modifiers_advance_cleanly() {
    let d = Defines::default();
    let m = CountryMods::default();
    let mut l = Landing::new(7, 100, false);
    assert_eq!(l.progress(100, &d), 0.0);
    l.advance_to(110, &d, &m);
    assert!(l.progress(110, &d) > 0.0);
    let (atk, def) = l.modifiers(110, &d);
    assert!(atk > 0.0 && atk <= 1.0);
    assert!(def > 0.0 && def <= 1.0);
}

#[test]
fn landing_methods_handle_marines_backwards_hours_and_completion() {
    let d = Defines::default();
    let m = CountryMods::default();
    let marines = Landing::new(1, 50, true);
    assert_eq!(marines.penalty_with_country(&d, &m), 1.0);
    assert!(Landing::required_work(&d) >= 1);

    let mut l = Landing::new(2, 50, false);
    // Advancing backwards is a no-op.
    l.advance_to(40, &d, &m);
    assert_eq!(l.clock.last_hour, 50);
    assert_eq!(l.clock.work, 0);

    // Advancing far into the future saturates progress at 1.0 and modifiers at (1.0, 1.0).
    l.advance_to(100_000, &d, &m);
    assert_eq!(l.clock.work, Landing::required_work(&d));
    assert_eq!(l.progress_with_country(100_000, &d, &m), 1.0);
    assert_eq!(l.modifiers_with_country(100_000, &d, &m), (1.0, 1.0));
    assert_eq!(l.modifiers_with_unit(100_000, &d, &m, 0.2, 0.3), (1.0, 1.0));

    // At hour 50 (progress 0.0), unit bonuses increase attack/defence penalties and clamp >= 0.0.
    let fresh = Landing::new(3, 50, false);
    assert!(fresh.attack_penalty_with_unit(&d, &m, 0.25) >= fresh.attack_penalty_with_unit(&d, &m, 0.0));
    assert!(fresh.defence_penalty_with_unit(&d, &m, 0.25) >= fresh.defence_penalty_with_unit(&d, &m, 0.0));
    let (u_atk, u_def) = fresh.modifiers_with_unit(50, &d, &m, 0.2, 0.2);
    assert!(u_atk >= 0.0 && u_def >= 0.0);
}

#[test]
fn naval_invasion_caps_and_capacity_clamp_properly() {
    assert_eq!(naval_invasion_plan_cap(3, 2.9), 5);
    assert_eq!(naval_invasion_plan_cap(3, -5.0), 0);
    assert_eq!(naval_invasion_division_cap(10, 4.5), 14);
    assert_eq!(naval_invasion_division_cap(2, -10.0), 0);
    assert_eq!(naval_invasion_capacity(3, 10, 5.7), 35);
    assert_eq!(naval_invasion_capacity(1, 2, -10.0), 0);
}

#[test]
fn naval_preparation_work_and_rate_and_remaining_days() {
    let mut m = CountryMods::default();
    assert_eq!(naval_preparation_work_and_rate(7, &m), (7000, 1000));

    m.naval_invasion_prep_days = -10.0;
    assert_eq!(naval_preparation_work_and_rate(7, &m), (0, 1000));

    m.naval_invasion_prep_days = 3.0;
    m.invasion_preparation = -0.5;
    m.naval_invasion_prep_speed = 0.25;
    assert_eq!(naval_preparation_work_and_rate(7, &m), (5000, 1250));

    m.naval_invasion_prep_speed = -2.0;
    assert_eq!(naval_preparation_work_and_rate(7, &m).1, 0);

    assert_eq!(invasion_remaining_days(1000, 1000, 100), 0);
    assert_eq!(invasion_remaining_days(1000, 1500, 100), 0);
    assert_eq!(invasion_remaining_days(1000, 0, 0), u16::MAX);
    assert_eq!(invasion_remaining_days(1001, 0, 500), 3);
    assert_eq!(invasion_remaining_days(1000, 0, 500), 2);
    assert_eq!(invasion_remaining_days(1_000_000_000, 0, 1), u16::MAX);
}
