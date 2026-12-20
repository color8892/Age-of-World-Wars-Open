use crate::query::lend_lease_ui::panel;
use aoww_core::sim::EquipmentType;
#[test]
fn lend_lease_projection_never_reads_foreign_stock_or_catalog_choices() {
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    w.equipment.stockpiles[0][0] = 17;
    w.equipment.stockpiles[1][0] = 999_999;
    let mut d = aoww_core::sim::equipment_designs::EquipmentDesign {
        id: 77,
        name: "foreign secret".into(),
        kind: Some(EquipmentType::InfantryWeapons),
        ..Default::default()
    };
    d.plan.complete = true;
    w.equipment.equipment_designs[1].push(d);
    let p = panel(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(p.choices.iter().find(|c| c.equipment == EquipmentType::InfantryWeapons.id() && c.model == 0).unwrap().stock, 17);
    assert!(!p.choices.iter().any(|c| c.model == 77));
    w.equipment.named_inventory.stock[0].0.insert(77, 3);
    let p = panel(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(p.choices.iter().find(|c| c.model == 77).unwrap().stock, 3);
    assert!(panel(&aoww::query::RULES, &w, u16::MAX, 1).choices.is_empty());
}
