use super::*;
fn panel() -> ParentFleetPanel {
    ParentFleetPanel {
        hierarchy_known: true,
        parents: vec![ParentFleetRow {
            damage_bonus: None,
            defense_bonus: None,
            trait_status: None,
            trait_bonuses: Vec::new(),
            id: 7,
            name: "Kriegsmarine".into(),
            admiral: None,
            taskforces: vec![7, 9],
        }],
        taskforces: vec![(7, "Hochseeflotte".into()), (9, "Ostseeflotte".into())],
        admirals: vec![(12, "Raeder".into())],
    }
}
#[test]
fn parent_fleet_trait_summary_keeps_values_and_unknown_status_visible() {
    let mut row = panel().parents.remove(0);
    let loc = crate::assets::loc::Loc { language: "english".into(), entries: Default::default() };
    assert!(trait_summary(&row, &loc).is_none());
    row.trait_status = Some((1, 2));
    row.trait_bonuses = vec![("naval_damage_factor".into(), "+5.0%".into()), ("naval_speed_factor".into(), "+10.0%".into())];
    let text = trait_summary(&row, &loc).unwrap();
    assert!(text.contains("applied 1"));
    assert!(text.contains("Unresolved items 2"));
    assert!(text.contains("Naval damage +5.0%"));
    assert!(text.contains("Naval speed +10.0%"));
    row.trait_bonuses.extend([("naval_detection".into(), "+3.0%".into()), ("naval_defense_factor".into(), "+4.0%".into())]);
    let text = trait_summary(&row, &loc).unwrap();
    assert!(text.contains("+1"));
    assert!(!text.contains("+4.0%"));
}
#[test]
fn parent_fleet_ui_name_input_is_utf8_bounded_pending_safe_and_pages_all_rows() {
    let mut s = ParentFleetEditorUi::default();
    s.type_text("艦隊\n");
    assert_eq!(s.name, "艦隊");
    s.type_text(&"海".repeat(100));
    assert!(s.name.len() <= 256);
    assert!(s.name.is_char_boundary(s.name.len()));
    let before = s.name.clone();
    s.pending = true;
    s.type_text("x");
    s.backspace();
    assert_eq!(s.name, before);
    s.pending = false;
    s.backspace();
    assert!(s.name.len() < before.len());
    let mut p = panel();
    p.taskforces = (0..16).map(|n| (n, format!("TF {n}"))).collect();
    for _ in 0..20 {
        click(&mut s, &p, "parent_fleet_next").unwrap();
    }
    assert_eq!(s.page, 3);
    click(&mut s, &p, "parent_fleet_prev").unwrap();
    assert_eq!(s.page, 2);
}

#[test]
fn parent_fleet_ui_uses_separate_parent_and_taskforce_namespaces_and_exact_actions() {
    let p = panel();
    let mut s = ParentFleetEditorUi::default();
    click(&mut s, &p, "parent_fleet_parent_7").unwrap();
    assert_eq!(s.selected_parent, Some(7));
    click(&mut s, &p, "parent_fleet_taskforce_7").unwrap();
    assert_eq!(s.selected_taskforces, BTreeSet::from([7]));
    s.name = "New parent".into();
    assert!(
        matches!(click(&mut s, &p, "parent_fleet_create").unwrap(), Some(Action::ParentFleetCreate {name, taskforces}) if name == "New parent" && taskforces == vec![7])
    );
    assert!(
        matches!(click(&mut s, &p, "parent_fleet_reassign").unwrap(), Some(Action::ParentFleetReassign {parent:7, taskforces}) if taskforces == vec![7])
    );
}
#[test]
fn parent_fleet_ui_rejects_empty_create_and_pending_ignores_stale_hits() {
    let p = panel();
    let mut s = ParentFleetEditorUi { name: "New parent".into(), ..Default::default() };
    assert!(click(&mut s, &p, "parent_fleet_create").is_err());
    s.pending = true;
    assert!(click(&mut s, &p, "parent_fleet_parent_7").unwrap().is_none());
    assert_eq!(s.selected_parent, None);
}
#[test]
fn parent_fleet_ui_binding_and_clear_actions_are_parent_scoped() {
    let p = panel();
    let mut s = ParentFleetEditorUi { selected_parent: Some(7), ..Default::default() };
    click(&mut s, &p, "parent_fleet_admiral_12").unwrap();
    assert!(matches!(
        click(&mut s, &p, "parent_fleet_bind_admiral").unwrap(),
        Some(Action::ParentFleetAdmiral { parent: 7, admiral: Some(12) })
    ));
    assert!(matches!(
        click(&mut s, &p, "parent_fleet_clear_admiral").unwrap(),
        Some(Action::ParentFleetAdmiral { parent: 7, admiral: None })
    ));
    assert!(matches!(click(&mut s, &p, "parent_fleet_remove").unwrap(), Some(Action::ParentFleetRemove { parent: 7 })));
}
