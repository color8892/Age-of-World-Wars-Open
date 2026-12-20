use super::*;

#[test]
fn ids_codes_and_kit_slots_round_trip() {
    for (i, kind) in EquipmentType::ALL.into_iter().enumerate() {
        assert_eq!(kind as usize, i);
        assert_eq!(EquipmentType::from_u8(i as u8), Some(kind));
        assert!(EquipmentType::from_id(kind.id()).is_none_or(|parsed| parsed == kind));
        let mut w = Bin::writer();
        let mut copy = kind;
        copy.state(&mut w);
        let mut back = EquipmentType::default();
        let mut r = Bin::reader(w.written().unwrap());
        back.state(&mut r);
        assert!(!r.is_err());
        assert_eq!(back, kind);
    }
    assert_eq!(EquipmentType::from_u8(EquipmentType::ALL.len() as u8), None);
    for (slot, kind) in EquipmentType::LAND.into_iter().enumerate() {
        assert_eq!(kind.kit_slot(), Some(slot));
    }
    for class in TankClass::ALL {
        assert_eq!(TankClass::parse(class.label()), Some(class));
        assert_eq!(TankClass::from_unit(class.unit()), Some(class));
        assert_eq!(TankClass::ALL[class.code() as usize], class);
    }
}
