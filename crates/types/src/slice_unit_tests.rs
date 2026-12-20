use super::{IdSlice, Pairs};
use crate::{CountryId, ProvinceId, StateId};

#[test]
fn pairs_match_windows_of_two() {
    let v = [1, 2, 4, 8];
    let got: Vec<_> = v.pairs().map(|p| (p[0], p[1])).collect();
    assert_eq!(got, [(1, 2), (2, 4), (4, 8)]);
    assert_eq!(([] as [i32; 0]).pairs().count(), 0);
    assert_eq!([7].pairs().count(), 0);
}

#[test]
fn id_slice_helpers_work_without_panicking() {
    let mut v = vec![10, 20, 30];
    assert_eq!(v.id_copy(CountryId(1)), Some(20));
    assert_eq!(v.id_copy(CountryId(9)), None);
    assert_eq!(v.id_or(ProvinceId(9), 99), 99);
    assert_eq!(v.id_or_default(StateId(9)), 0);
    assert!(v.id_set(StateId(2), 42));
    assert!(!v.id_set(StateId::NONE, 42));
    assert_eq!(v.id_get(StateId(2)), Some(&42));
    if let Some(slot) = v.id_get_mut(CountryId(0)) {
        *slot = 11;
    }
    assert_eq!(v, [11, 20, 42]);
}
