use super::*;
#[test]
fn cas_aa_curve_rises_saturates_and_reaches_the_cap() {
    // Default defines: defense 0.75, steepness 625, factor 2.5, cap 0.75.
    let df = Defines::default();
    let mut previous = 0.0;
    for (aa, expected) in
        [(1.0, 0.0029953), (5.0, 0.032952), (15.0, 0.159462), (30.0, 0.39033), (55.0, 0.740442), (70.0, 0.75), (1e6, 0.75)]
    {
        let actual = df.cas_aa_damage_reduction(aa);
        assert!((actual as f64 - expected).abs() < 1e-6, "AA {aa}: {actual} != {expected}");
        assert!(actual >= previous, "the reduction never falls as AA rises");
        previous = actual;
    }
    for aa in [0.0, -3.0, f32::NAN, f32::INFINITY] {
        assert_eq!(df.cas_aa_damage_reduction(aa), 0.0, "AA {aa} removes nothing");
    }
}
#[test]
fn cas_aa_curve_parameters_are_independent_of_loss_chance() {
    let mut df = Defines::default();
    let normal = df.cas_aa_damage_reduction(30.0);
    df.bombing.cas_aa_target_chance = 0.0;
    df.bombing.cas_aa_attack_amount = 1.0;
    assert_eq!(df.cas_aa_damage_reduction(30.0), normal);
    df.bombing.cas_aa_reduction_factor = 1.25;
    assert!((df.cas_aa_damage_reduction(30.0) - normal / 2.0).abs() < 1e-6, "below the cap the factor scales linearly");
    df.bombing.cas_aa_max_reduction = 0.1;
    assert_eq!(df.cas_aa_damage_reduction(100.0), 0.1);
    df = Defines::default();
    df.air_superiority_defense_steepness *= 2.0;
    assert!(df.cas_aa_damage_reduction(30.0) < normal, "a steeper half-point delays the reduction");
    assert_eq!(df.cas_aa_damage_reduction(0.0), 0.0);
}
