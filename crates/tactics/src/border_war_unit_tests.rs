use super::*;

#[test]
fn balance_shift_is_symmetric_and_zero_on_tie() {
    assert_eq!(border_war_balance_shift(0.0, 0.0), 0);
    assert_eq!(border_war_balance_shift(100.0, 100.0), 0);
    assert!(border_war_balance_shift(200.0, 100.0) > 0);
    assert_eq!(border_war_balance_shift(200.0, 100.0), -border_war_balance_shift(100.0, 200.0));
    assert_eq!(border_war_balance_shift(-10.0, -5.0), 0);
    assert_eq!(border_war_balance_shift(200.0, 100.0), 33_333);
}

#[test]
fn border_war_unit_factor_applies_category_subunit_artillery_and_clamping() {
    use std::collections::BTreeMap;

    let empty = BTreeMap::new();
    assert_eq!(border_war_unit_factor(BorderUnitCategory::Infantry, &[], 0, 0, &empty, true), 1.0);
    assert_eq!(border_war_unit_factor(BorderUnitCategory::Armor, &[], 0, 10, &empty, false), 1.0);

    let mut mods = BTreeMap::new();
    mods.insert("army_armor_attack_factor".into(), 0.2);
    mods.insert("motorized_defence_factor".into(), 0.15);
    mods.insert("army_infantry_attack_factor".into(), 0.1);
    mods.insert("modifier_army_sub_unit_cavalry_attack_factor".into(), 0.2);
    mods.insert("cavalry_attack_factor".into(), 0.1);
    mods.insert("modifier_army_sub_unit_mechanized_defence_factor".into(), 0.3);
    mods.insert("mechanized_defence_factor".into(), 0.1);
    mods.insert("army_artillery_attack_factor".into(), 0.4);

    // Armor with no sub-units: 1.0 + 0.2 = 1.2 (artillery ignored when sub_units is empty).
    assert!((border_war_unit_factor(BorderUnitCategory::Armor, &[], 2, 10, &mods, true) - 1.2).abs() < 1e-12);

    // Infantry with 5 cavalry (zero-count infantry skipped) and 5 artillery out of 10 total:
    // 1.0 + 0.1 (infantry) + (0.2 + 0.1) * 0.5 (cavalry) + 0.4 * 0.5 (artillery) = 1.45.
    let atk = border_war_unit_factor(BorderUnitCategory::Infantry, &[("cavalry", 5), ("infantry", 0)], 5, 10, &mods, true);
    assert!((atk - 1.45).abs() < 1e-12);

    // Motorized defence with mechanized sub-unit and total_battalions == 0 (clamped to 1):
    // 1.0 + 0.15 + (0.3 + 0.1) * 1.0 = 1.55.
    let def = border_war_unit_factor(BorderUnitCategory::Motorized, &[("mechanized", 1)], 0, 0, &mods, false);
    assert!((def - 1.55).abs() < 1e-12);

    // Large negative modifier clamps at 0.0.
    mods.insert("army_infantry_defence_factor".into(), -2.5);
    assert_eq!(border_war_unit_factor(BorderUnitCategory::Infantry, &[], 0, 1, &mods, false), 0.0);
}
