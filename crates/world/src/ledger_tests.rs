use super::*;
use aoww_logistics::lots::NamedInventory;

fn equipment(n: usize) -> EquipmentState {
    EquipmentState {
        stockpiles: vec![[0; KINDS]; n],
        train_stockpiles: vec![0; n],
        captured: vec![[0; KINDS]; n],
        equipment_designs: vec![Vec::new(); n],
        named_inventory: NamedInventory::new(n),
        equipment_policies: Vec::new(),
        equipment_conversions: Vec::new(),
        next_design_id: 1,
        template_locks: Vec::new(),
        country_template_locks: Vec::new(),
        equipment_deficits: Default::default(),
    }
}

#[test]
fn stock_slots_are_the_fields_they_name() {
    let mut e = equipment(2);
    *e.stock_mut(1, 2).unwrap_or(&mut 0) += 3;
    *e.captured_mut(0, 1).unwrap_or(&mut 0) += 4;
    *e.train_stock_mut(1).unwrap_or(&mut 0) += 5;
    assert_eq!(e.stockpiles.get(1).and_then(|r| r.get(2)), Some(&3));
    assert_eq!(e.captured.first().and_then(|r| r.get(1)), Some(&4));
    assert_eq!(e.train_stockpiles, vec![0, 5]);
    assert!(e.stock_mut(2, 0).is_none() && e.stock_mut(0, KINDS).is_none() && e.captured_row_mut(2).is_none());
    assert_eq!(e.stock_row_mut(1).map(|r| r.iter().sum::<i64>()), Some(3));
}

#[test]
fn deficits_and_train_lots_are_the_fields_they_name() {
    let mut e = equipment(1);
    let deficit = EquipmentDeficit { division: 3, strength: 8, missing: [1; KINDS] };
    assert!(e.set_division_deficit(3, deficit.clone()).is_none());
    assert_eq!(e.equipment_deficits.get(&3), Some(&deficit));
    assert_eq!(e.set_division_deficit(3, EquipmentDeficit::default()), Some(deficit));
    assert_eq!(e.clear_division_deficit(3), Some(EquipmentDeficit::default()));
    assert!(e.clear_division_deficit(3).is_none() && e.equipment_deficits.is_empty());

    let mut l = LogisticsState::default();
    assert!(l.train_lots_mut(0).is_none());
    l.replace_train_lots(vec![EquipmentLots::default(); 2]);
    assert_eq!(l.train_inventory.len(), 2);
    assert!(l.train_lots_mut(1).is_some() && l.train_lots_mut(2).is_none());
}

#[test]
fn division_equipment_moves_in_and_out_of_the_named_inventory() {
    let mut e = equipment(1);
    let held = AssignedEquipment { division: 7, strength: 10, lots: EquipmentLots::default() };
    assert!(e.assign_division_equipment(7, held.clone()).is_none());
    if let Some(a) = e.division_equipment_mut(7) {
        a.strength = 4;
    }
    let back = e.take_division_equipment(7);
    assert_eq!(back.map(|a| a.strength), Some(4));
    assert!(e.take_division_equipment(7).is_none());
    assert!(e.named_stock_mut(0).is_some() && e.named_captured_mut(0).is_some() && e.named_garrison_mut(0).is_some());
    assert!(e.named_stock_mut(1).is_none());
}

#[test]
fn every_wing_type_has_its_own_counter() {
    let kinds = [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber, AirWingType::Transport, AirWingType::Scout];
    let assets: Vec<Asset> = kinds.into_iter().map(Asset::from).collect();
    assert_eq!(assets, vec![Asset::Fighters, Asset::Cas, Asset::Bombers, Asset::Transports, Asset::Scouts]);
}

#[test]
fn only_divisions_with_named_equipment_stay_in_the_inventory() {
    let mut e = equipment(1);
    let mut lots = EquipmentLots::default();
    lots.0.insert(5, 2);
    e.assign_division_equipment(1, AssignedEquipment { division: 1, strength: 10, lots });
    e.assign_division_equipment(2, AssignedEquipment { division: 2, strength: 10, lots: EquipmentLots::default() });
    e.drop_empty_division_equipment();
    assert_eq!(e.named_inventory.divisions.keys().copied().collect::<Vec<_>>(), vec![1]);
}
