use super::*;

#[test]
fn unit_and_division_supply_modifiers_are_distinct_and_both_accumulate() {
    let (block, _) = pdx::parse("supply_consumption = -0.2 supply_consumption_factor = -0.1");
    let m = parse_sub_unit_modifier(&block).unwrap();
    assert_eq!(m.supply_consumption, -0.2);
    assert_eq!(m.supply_factor, -0.1);
    let mut total = SubUnitModifier::default();
    total.add(&m);
    total.add(&m);
    assert_eq!(total.supply_consumption, -0.4);
    assert_eq!(total.supply_factor, -0.2);
}
