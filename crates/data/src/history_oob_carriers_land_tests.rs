use super::{parse, parse_land};
#[test]
fn initial_land_oob_retains_state_duplicates_owner_creator_and_legacy_role_without_carrier_alias() {
    let (b, _) = crate::pdx::parse(
        r#"378={medium_plane_airframe_0={owner=USA amount=60 version_name=B6} small_plane_airframe_0={owner=USA creator=ENG amount=12 version_name=F}} 362={small_plane_airframe_0={owner=USA amount=72} small_plane_airframe_0={owner=USA amount=72}} Deck={cv_small_plane_airframe_0={owner=USA amount=8}}"#,
    );
    let rows = parse_land(&b, "USA", "source").unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].state, 378);
    assert_eq!(rows[0].aircraft.legacy_counts, [0, 60, 0, 0, 0]);
    assert_eq!(rows[1].aircraft.creator, "ENG");
    assert!(rows.iter().all(|r| r.aircraft.ship.is_empty()));
    assert_eq!(rows[2].aircraft.count + rows[3].aircraft.count, 144);
    assert_eq!(parse(&b, "USA", "source").unwrap().len(), 1);
}
