use super::*;
use crate::equipment_rewards::EquipmentRewardSnapshot;

fn round_trip<T: Saveable + Default>(value: &mut T) -> (T, bool) {
    let mut w = Bin::writer();
    value.state(&mut w);
    let Ok(bytes) = w.written() else {
        return (T::default(), true);
    };
    let mut back = T::default();
    let mut r = Bin::reader(bytes);
    back.state(&mut r);
    let err = r.is_err();
    (back, err)
}

#[test]
fn work_order_round_trips_snapshot_fields() {
    let mut order = NavalWorkOrder {
        id: 7,
        owner: 2,
        ship: Some(40),
        hull: "ship_hull_light_1".into(),
        name: "Test".into(),
        port: 11,
        dockyards: 5,
        progress: 0.25,
        cost: 1200.0,
        design_org: Some(3),
        equipment_bonus: BTreeMap::from([("naval_speed".into(), 0.1)]),
        equipment_rewards: EquipmentRewardSnapshot { grants: BTreeMap::from([(9, BTreeMap::from([("armor".into(), 0.2)]))]) },
        manufacturer: Some(1),
        ..Default::default()
    };
    let (back, err) = round_trip(&mut order);
    assert!(!err);
    assert_eq!((back.id, back.ship, back.port, back.design_org, back.manufacturer), (7, Some(40), 11, Some(3), Some(1)));
    assert_eq!(back.equipment_bonus, order.equipment_bonus);
    assert_eq!(back.equipment_rewards, order.equipment_rewards);
}

#[test]
fn design_round_trips_and_rejects_empty_module() {
    let mut design = NavalDesign {
        id: 3,
        hull: "ship_hull_cruiser_1".into(),
        name: "Alpha".into(),
        modules: BTreeMap::from([("fixed_ship_battery_slot".into(), "ship_light_battery_1".into())]),
        upgrades: BTreeMap::from([("ship_reliability_upgrade".into(), 2)]),
        ..Default::default()
    };
    let (back, err) = round_trip(&mut design);
    assert!(!err);
    assert_eq!((back.modules, back.upgrades), (design.modules.clone(), design.upgrades.clone()));
    design.modules.insert("rear_1_custom_slot".into(), String::new());
    let (_, err) = round_trip(&mut design);
    assert!(err);
}
