use super::*;

#[test]
fn dominant_side_country_breaks_ties_by_lowest_id() {
    assert_eq!(dominant_side_country([(2, 50), (1, 100), (2, 50)]), Some(1));
    assert_eq!(dominant_side_country(std::iter::empty::<(u16, i64)>()), None);
}
