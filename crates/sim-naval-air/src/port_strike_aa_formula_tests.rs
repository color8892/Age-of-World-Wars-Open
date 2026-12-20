use super::{naval_aa_chance, naval_aa_fraction};
use aoww_data::defines::Defines;
#[test]
fn native_preemptive_probability_keeps_the_agility_floor_and_own_ship_amount() {
    let defaults = Defines::default();
    let d = Defines { ship_anti_air_chance: 0.2, ship_anti_air_targeting: 0.9, ..defaults };
    assert!((naval_aa_chance(0.0, &d) - 0.18).abs() < 1e-6);
    assert!((naval_aa_chance(100.0, &d) - 0.002).abs() < 1e-6);
    // Find one legal successful event, then replay it without another draw.
    let wing = (0..100_000).find(|&wing| naval_aa_fraction(&[(5.0, 1.0)], 0.0, wing, 8, 0, &d) > 0.0).unwrap();
    let first = naval_aa_fraction(&[(5.0, 1.0)], 0.0, wing, 8, 0, &d);
    assert!((first - 0.05).abs() < 1e-6);
    assert_eq!(naval_aa_fraction(&[(5.0, 1.0)], 0.0, wing, 8, 0, &d), first);
    assert_eq!(naval_aa_fraction(&[(0.0, 1.0)], 0.0, wing, 8, 0, &d), 0.0);
}
