use super::*;

#[test]
fn policy_order_skips_an_empty_first_design() {
    let p = EquipmentPolicy { design: 0, more: vec![5, 6], ..Default::default() };
    assert_eq!(p.order(), vec![5, 6]);
    let p = EquipmentPolicy { design: 3, more: vec![5], ..Default::default() };
    assert_eq!(p.order(), vec![3, 5]);
}

#[test]
fn conversion_caps_items_by_the_source_budget() {
    let c = EquipmentConversion { source: 7, converted: 0, ..Default::default() };
    let mut inputs = BTreeMap::from([(7, 4)]);
    assert_eq!(c.cap_items(10, &mut inputs), 4);
    assert_eq!(inputs[&7], 0);
    assert_eq!(c.cap_items(-3, &mut inputs), 0);
}

#[test]
fn production_shares_for_distributes_exact_factory_counts() {
    use aoww_logistics::equipment_types::EquipmentType::*;

    assert_eq!(production_shares_for(false, 0, [false; 3]), vec![(InfantryWeapons, 0)]);
    assert_eq!(production_shares_for(true, 0, [false; 3]), vec![(InfantryWeapons, 0)]);

    // Partial range unlocks lines at mil >= 2, >= 4, >= 5.
    let s1 = production_shares_for(false, 1, [false; 3]);
    assert_eq!(s1, vec![(InfantryWeapons, 1)]);

    let s4 = production_shares_for(false, 4, [false; 3]);
    assert_eq!(s4.iter().map(|&(_, n)| n).sum::<u32>(), 4);
    assert!(s4.iter().any(|&(k, _)| k == Artillery));
    assert!(!s4.iter().any(|&(k, _)| k == Fighter));

    let s10 = production_shares_for(false, 10, [false; 3]);
    assert_eq!(s10.iter().map(|&(_, n)| n).sum::<u32>(), 10);
    assert!(s10.iter().any(|&(k, _)| k == Fighter));

    // Full range with fewer factories than lines assigns 1 to the first `mil` lines.
    let full_small = production_shares_for(true, 3, [false; 3]);
    assert_eq!(full_small, vec![(InfantryWeapons, 1), (SupportEquipment, 1), (Artillery, 1)]);

    // Full range with shortage shifts weight toward Infantry/Support/Artillery.
    let base_full = production_shares_for(true, 20, [false; 3]);
    let short_full = production_shares_for(true, 20, [true, false, false]);
    assert_eq!(base_full.iter().map(|&(_, n)| n).sum::<u32>(), 20);
    assert_eq!(short_full.iter().map(|&(_, n)| n).sum::<u32>(), 20);
    let inf_base = base_full.iter().find(|&&(k, _)| k == InfantryWeapons).unwrap().1;
    let inf_short = short_full.iter().find(|&&(k, _)| k == InfantryWeapons).unwrap().1;
    assert!(inf_short > inf_base);
}

#[test]
fn scaled_fuel_gain_and_capacity_handle_modifiers_and_clamping() {
    assert_eq!(scaled_fuel_gain(100, 0.5, 25.0, 0.2), 210);
    assert_eq!(scaled_fuel_gain(0, 0.5, 40.0, 0.0), 40);
    assert_eq!(scaled_fuel_gain(100, -1.5, 10.0, 0.5), 15);
    assert_eq!(scaled_fuel_gain(100, 0.0, 0.0, -2.0), 0);

    assert_eq!(fuel_capacity(5000, 2500.0, 3.0, 0.2), 12_600);
    assert_eq!(fuel_capacity(0, 0.0, 0.0, 0.5), 0);
    assert_eq!(fuel_capacity(5000, 1000.0, 1.0, -1.5), 0);
}
