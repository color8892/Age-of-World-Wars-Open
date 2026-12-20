use super::*;

#[test]
fn country_id_is_a_transparent_slot_number() {
    assert_eq!(std::mem::size_of::<CountryId>(), std::mem::size_of::<u16>());
    assert_eq!(CountryId(7).index(), 7);
    assert_eq!(u16::from(CountryId(7)), 7);
    assert!(CountryId::NONE.is_none());
    assert_eq!(format!("{} {:?}", CountryId(3), CountryId(3)), "3 3");
}

#[test]
fn province_id_is_a_transparent_index() {
    assert_eq!(std::mem::size_of::<ProvinceId>(), std::mem::size_of::<u32>());
    assert_eq!(ProvinceId(9).index(), 9);
    assert_eq!(u32::from(ProvinceId(9)), 9);
    assert!(ProvinceId(4) == 4u32 && 4u32 == ProvinceId(4));
    assert_eq!(format!("{} {:?}", ProvinceId(3), ProvinceId(3)), "3 3");
}

#[test]
fn state_id_is_a_transparent_index() {
    assert_eq!(std::mem::size_of::<StateId>(), std::mem::size_of::<u32>());
    assert_eq!(StateId(5).index(), 5);
    assert_eq!(u32::from(StateId(5)), 5);
    assert_eq!(usize::from(StateId(5)), 5);
    assert!(StateId::NONE.is_none());
    assert!(StateId(4) == 4u32 && 4u32 == StateId(4));
    assert_eq!(format!("{} {:?}", StateId(3), StateId(3)), "3 3");
}
