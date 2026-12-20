#[test]
fn earlier_minimum_survives_a_later_shortfall() {
    use EquipmentType::{Artillery, InfantryWeapons, SupportEquipment};
    let shares = apply_min_factories(|_| true, vec![(InfantryWeapons, 4)], &[(Artillery, 2), (SupportEquipment, 2)]);
    assert_eq!(shares, vec![(InfantryWeapons, 1), (Artillery, 2), (SupportEquipment, 1)]);
}
