use super::*;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed GUI fonts")]
fn real_daily_sick_trait_is_visible_in_army_group_and_commander_picker() {
    let root = crate::testkit::game_dir().expect("native GUI data REQUIRED");
    let (mut w, ch) = crate::testkit::leader_sickness_world();
    aoww_core::sim::world_day::step_day(&mut w);
    let view = crate::query::army_panel(&crate::query::RULES, &w, 0);
    let bytes = crate::testkit::world_bytes(&w);
    for lang in ["english", "simp_chinese"] {
        let (ui, _) = super::super::new_ui(&root, lang);
        let army = build_armies(&ui, &view);
        let token = if lang == "english" { "Sick" } else { "生病" };
        assert!(army.generals.iter().find(|r| r.0 == ch).unwrap().2.contains(token));
        assert!(army.rows.iter().any(|r| r.general.contains(token)));
        assert!(army.groups.iter().any(|r| r.marshal.contains(token)));
        assert_eq!(crate::testkit::world_bytes(&w), bytes);
    }
}
