use super::*;
#[test]
fn player_ui_air_reinforcement_keeps_staged_composition_and_live_world_unchanged() {
    let (w, unit, _, _) = crate::testkit::carrier_raid_world();
    let q = AirBatchQueries::new(&crate::query::RULES, &w, 0, unit.id);
    let mut editor = AirBatchesUi::open(&q).unwrap();
    let model = q.view().unwrap().rows.iter().find(|r| r.held > 0).unwrap().model;
    editor.counts.insert(model, 2);
    let draft = editor.counts.clone();
    let before = aoww_core::sim::world_day::checksum(&w);
    for rule in 0..4usize {
        editor.policy_update_pending = false;
        let expected_rule = crate::sim::AIR_REINFORCEMENT_RULES[rule].0;
        assert!(
            matches!(editor.click(&q, &format!("air_batches_reinforce_{rule}")).unwrap(), Some(Action::AirReinforcement { wing_id, rule: r }) if wing_id == unit.id && r == expected_rule)
        );
        assert!(editor.policy_update_pending);
        assert_eq!(editor.counts, draft);
    }
    editor.policy_update_pending = false;
    assert!(editor.click(&q, "air_batches_reinforce_4").is_err());
    assert!(!editor.policy_update_pending);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn player_ui_air_split_previews_exact_held_batches_without_mutating_world() {
    let (w, unit, _, _) = crate::testkit::carrier_raid_world();
    let q = AirBatchQueries::new(&crate::query::RULES, &w, 0, unit.id);
    let v = q.view().unwrap();
    let model = v.rows.iter().find(|r| r.held > 0).unwrap().model;
    let mut state = AirBatchesUi::open(&q).unwrap();
    state.counts.clear();
    state.set_count(&v, model, 2).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        matches!(state.click(&q, "air_batches_split").unwrap(), Some(Action::AirSplit { wing_id, batches, name: None }) if wing_id == unit.id && batches.len() == 1 && batches[0].model == model && batches[0].count == 2)
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    state.counts.insert(model, v.count);
    assert!(state.click(&q, "air_batches_split").is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn player_ui_air_batches_counts_anonymous_named_and_later_pages() {
    let rows = (0..10)
        .map(|i| crate::query::client::AirBatchRow {
            model: if i == 0 { None } else { Some(i) },
            name: format!("Model {i}"),
            available: 100,
            held: if i == 0 { 100 } else { 0 },
        })
        .collect();
    let v = AirBatchView { wing: 1, count: 100, rows, reinforcement_rule: 1 };
    let mut s = AirBatchesUi {
        wing: 1,
        counts: BTreeMap::from([(None, 100)]),
        page: 1,
        editing: None,
        input: String::new(),
        policy_update_pending: false,
    };
    s.set_count(&v, None, 40).unwrap();
    s.set_count(&v, Some(8), 60).unwrap();
    assert_eq!(s.total(), 100);
    assert!(s.set_count(&v, Some(8), 101).is_err());
    assert!(s.set_count(&v, Some(999), 1).is_err());
    s.editing = Some(None);
    s.input.clear();
    s.type_text("4中文2\n");
    assert_eq!(s.input, "42");
    s.backspace();
    assert_eq!(s.input, "4");
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut image = Image::new(1280, 800);
    draw(&mut ui, &mut image, &s, &v);
    assert!(ui.hits.iter().any(|h| h.name == "air_batches_row_edit:8"));
    assert!(ui.hits.iter().any(|h| h.name == "air_batches_prev"));
    assert!(!ui.hits.iter().any(|h| h.name == "air_batches_next"));
    assert!(ui.hits.iter().any(|h| h.name == "air_batches_apply"));
    assert!(ui.hits.iter().all(|h| h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= 1280.0 && h.rect.y + h.rect.h <= 800.0));
    let mut partial = s.clone();
    partial.counts = BTreeMap::from([(None, 40)]);
    draw(&mut ui, &mut image, &partial, &v);
    assert!(ui.hits.iter().any(|h| h.name == "air_batches_split"));
    assert!(!ui.hits.iter().any(|h| h.name == "air_batches_apply"));
    partial.counts.insert(Some(8), 1);
    draw(&mut ui, &mut image, &partial, &v);
    assert!(!ui.hits.iter().any(|h| h.name == "air_batches_split"), "reserve planes cannot be split from a wing that does not hold them");
    s.set_count(&v, Some(8), 59).unwrap();
    draw(&mut ui, &mut image, &s, &v);
    assert!(!ui.hits.iter().any(|h| h.name == "air_batches_apply"));
}
