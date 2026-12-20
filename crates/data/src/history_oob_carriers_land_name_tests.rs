use super::{parse, parse_land};
#[test]
fn initial_land_oob_names_attach_to_preceding_batch_without_becoming_airframe_ids() {
    let (b, _) = crate::pdx::parse(
        r#"763={small_plane_airframe_0={owner=GER amount=40} name="Jagdgeschwader 232" medium_plane_airframe_0={owner=GER amount=80} medium_plane_airframe_0={owner=GER amount=40} name="Kampfgeschwader 153"}"#,
    );
    let rows = parse_land(&b, "GER", "source").unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].aircraft.wing_name.as_deref(), Some("Jagdgeschwader 232"));
    assert!(rows[1].aircraft.wing_name.is_none());
    assert_eq!(rows[2].aircraft.wing_name.as_deref(), Some("Kampfgeschwader 153"));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native air OOB sources")]
fn native_initial_land_air_oob_source_records_parse_in_all_start_files() {
    let dir = crate::pdx::test_game_dir().expect("native source required").join("history/units");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name().and_then(|s| s.to_str()).is_some_and(|s| s.ends_with("_1936_air_bba.txt") || s.ends_with("_1936_air_legacy.txt"))
        })
        .collect();
    files.sort();
    assert!(files.len() > 50);
    let mut records = 0;
    for path in files {
        let text = crate::pdx::read_text(&path).unwrap();
        let (b, _) = crate::pdx::parse(&text);
        if let Some(wings) = b.get_block("air_wings") {
            let stem = path.file_stem().unwrap().to_str().unwrap();
            records += parse_land(wings, &stem[..3], stem).unwrap_or_else(|e| panic!("{stem}: {e}")).len();
            parse(wings, &stem[..3], stem).unwrap_or_else(|e| panic!("{stem}: {e}"));
        }
    }
    assert!(records > 100);
}
