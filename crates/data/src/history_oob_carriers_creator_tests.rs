use super::parse;
#[test]
fn initial_carrier_oob_distinguishes_explicit_creator_from_physical_owner() {
    let (b, _) = crate::pdx::parse(r#"Deck={cv_small_plane_airframe_0={owner=BRA creator=USA version_name=F4B amount=10}}"#);
    let row = parse(&b, "BRA", "source").unwrap().remove(0);
    assert_eq!(row.owner, "BRA");
    assert_eq!(row.creator, "USA");
    assert_eq!(row.legacy_counts, [10, 0, 0, 0, 0]);
    assert!(row.unresolved.is_empty());
}
