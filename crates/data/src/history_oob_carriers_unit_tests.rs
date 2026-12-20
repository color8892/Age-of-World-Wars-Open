use super::parse;
#[test]
fn initial_carrier_oob_preserves_exact_names_duplicate_batches_creators_and_legacy_counts() {
    let (b, _) = crate::pdx::parse(
        r#"12={small_plane_airframe_0={owner=USA amount=90}} "USS Ranger"={cv_small_plane_airframe_0={owner=USA amount=8 version_name=F4B} cv_small_plane_cas_airframe_0={owner=USA amount=10 version_name="SBU Corsair"} cv_small_plane_cas_airframe_0={owner=USA amount=4 version_name="SBU Corsair"} cv_small_plane_naval_bomber_airframe_0={owner=USA amount=8 version_name="BM-2"}} "foreign"={cv_fighter_equipment_0={owner=ENG amount=3}}"#,
    );
    let rows = parse(&b, "USA", "USA_1936_air_bba").unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows.iter().map(|r| r.count).sum::<u32>(), 33);
    assert_eq!(rows[0].ship, "USS Ranger");
    assert_eq!(rows[0].version_name.as_deref(), Some("F4B"));
    assert_eq!(rows[0].legacy_counts, [8, 0, 0, 0, 0]);
    assert_eq!(rows[1].count + rows[2].count, 14);
    assert_eq!(rows[1].legacy_counts, [0, 10, 0, 0, 0]);
    assert_eq!(rows[2].legacy_counts, [0, 4, 0, 0, 0]);
    // Naval bombers use the CAS bucket too, matching physical wing roles.
    assert_eq!(rows[3].legacy_counts, [0, 8, 0, 0, 0]);
    assert_eq!(rows[4].creator, "ENG");
    assert_eq!(rows[4].legacy_counts, [0; 5]);
    let projected: [u32; 5] = std::array::from_fn(|slot| rows.iter().map(|row| row.legacy_counts[slot]).sum());
    assert_eq!(
        projected,
        [8, 22, 0, 0, 0],
        "only USA-owned planes enter its legacy projection, including duplicate CAS batches and naval bombers"
    );
}
#[test]
fn initial_carrier_oob_rejects_malformed_quantity_and_missing_identity_instead_of_guessing() {
    for text in [
        "Deck={cv={owner=USA owner=ENG amount=1}}",
        "Deck={cv={owner=USA amount=-1}}",
        "Deck={cv={owner=USA amount=1.5}}",
        "Deck={cv={owner=USA amount=2147483648}}",
        "Deck={cv={amount=1}}",
        "Deck={cv={owner=USA amount=1 version_name={}}}",
    ] {
        let (b, _) = crate::pdx::parse(text);
        assert!(parse(&b, "USA", "test").is_err(), "{text}");
    }
}
