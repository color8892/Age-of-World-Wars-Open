//! Actual focus catalogs and full World save/load, not a mock interpreter.
use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::NONE;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::testkit::scenarios::completed_focus;
use aoww_core::testkit::steps::focuses;
use aoww_sim_politics::national_politics::load_focus_tree;
use std::sync::Arc;

use crate::testkit::script;
fn fixture() -> (World, u16, usize, usize) {
    let (w, data) = crate::testkit::real_world(WarMode::None).expect("real data required");
    let bra = data.tag("BRA").unwrap();
    let old = w.focus.tree[bra as usize].unwrap();
    let new = w.st.focus.trees.iter().position(|t| t.id == "argentine_focus_tree").unwrap();
    assert!(w.st.focus.trees[old].focuses.iter().any(|f| f.shared && f.id == "SMB_army"));
    assert!(w.st.focus.trees[new].focuses.iter().any(|f| f.shared && f.id == "SMB_army"));
    (w, bra, old, new)
}
fn mark(w: &mut World, c: u16, id: &str) {
    let t = w.focus.tree[c as usize].unwrap();
    w.focus.done[c as usize].resize(w.st.focus.trees[t].focuses.len(), false);
    let i = w.st.focus.trees[t].focuses.iter().position(|f| f.id == id).unwrap();
    w.focus.done[c as usize][i] = true;
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn actual_shared_branches_survive_tree_switch_without_rewards_or_static_mutation() {
    let (mut w, c, old, new) = fixture();
    let other = w.clone();
    mark(&mut w, c, "SMB_army");
    w.focus.current[c as usize] = Some((0, 12));
    let before =
        (w.politics.political_power.clone(), w.event_queue.pending_events.clone(), w.script_vars.flags.clone(), w.politics.ideas.clone());
    crate::script::effect_dispatch::run_effects(&mut w, &script("load_focus_tree = { tree = argentine_focus_tree }"), c);
    assert_eq!(w.focus.tree[c as usize], Some(new));
    assert_eq!(w.st.focus_tree[c as usize], Some(old));
    assert_eq!(other.focus.tree[c as usize], Some(old));
    assert!(completed_focus(&w, c, "SMB_army"));
    assert_eq!(w.focus.current[c as usize], None);
    assert_eq!(
        before,
        (w.politics.political_power.clone(), w.event_queue.pending_events.clone(), w.script_vars.flags.clone(), w.politics.ideas.clone())
    );
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_focus_tree = argentine_focus_tree"), c), Some(true));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn keep_completed_maps_ordinary_ids_after_reordered_tree_and_copy_uses_source_tree() {
    let (mut w, c, old, _) = fixture();
    let id = w.st.focus.trees[old].focuses.iter().find(|f| !f.shared).unwrap().id.clone();
    mark(&mut w, c, &id);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.focus);
    let mut next = data.trees[old].clone();
    next.id = "test_reordered_political_tree".into();
    next.focuses.reverse();
    data.trees.push(next);
    let original = w.clone();
    load_focus_tree(&mut w, CountryId(c), "test_reordered_political_tree", false, None).unwrap();
    assert!(!completed_focus(&w, c, &id));
    let mut w = original;
    let source = w.st.tags.iter().position(|t| t == "ARG").unwrap() as u16;
    load_focus_tree(&mut w, CountryId(source), "test_reordered_political_tree", false, Some(c)).unwrap();
    assert!(completed_focus(&w, source, &id));
    load_focus_tree(&mut w, CountryId(c), "test_reordered_political_tree", true, None).unwrap();
    assert!(completed_focus(&w, c, &id));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn invalid_switch_and_unresolved_copy_have_no_effect() {
    let (mut w, c, _, _) = fixture();
    mark(&mut w, c, "SMB_army");
    w.focus.current[c as usize] = Some((0, 9));
    let before = w.clone();
    for text in [
        "load_focus_tree = { tree = no_tree }",
        "load_focus_tree = { tree = argentine_focus_tree copy_completed_from = BAD }",
        "load_focus_tree = { tree = argentine_focus_tree keep_completed = maybe }",
        "load_focus_tree = { tree = argentine_focus_tree unsupported = yes }",
        "load_focus_tree = { tree = argentine_focus_tree keep_completed = { yes } }",
        "load_focus_tree = { tree = argentine_focus_tree copy_completed_from = { ARG } }",
    ] {
        crate::script::effect_dispatch::run_effects(&mut w, &script(text), c);
        assert_eq!(w.focus.tree, before.focus.tree);
        assert_eq!(w.focus.done, before.focus.done);
        assert_eq!(w.focus.current, before.focus.current);
        assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&before));
    }
    assert!(load_focus_tree(&mut w, CountryId(NONE), "argentine_focus_tree", true, None).is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn completing_focus_can_switch_tree_without_stale_indices_or_wrong_history() {
    let (mut w, c, old, new) = fixture();
    let st = Arc::get_mut(&mut w.st).unwrap();
    let f = &mut Arc::make_mut(&mut st.focus).trees[old].focuses[0];
    let id = f.id.clone();
    f.days = 1;
    f.available = None;
    f.cancel = None;
    f.automatic_bypass = false;
    f.reward = Some(script("load_focus_tree = { tree = argentine_focus_tree }"));
    w.focus.manual.fill(true);
    w.focus.done[c as usize] = vec![false; w.st.focus.trees[old].focuses.len()];
    w.focus.current[c as usize] = Some((0, 0));
    focuses(&mut w);
    assert_eq!(w.focus.tree[c as usize], Some(new));
    assert_eq!(w.focus.done[c as usize].len(), w.st.focus.trees[new].focuses.len());
    assert!(
        w.event_queue
            .events
            .iter()
            .any(|e| matches!(e, crate::country_ai::Event::Focus { country, id: Some(name), .. } if *country == c && name == &id))
    );
    let before = w.event_queue.events.len();
    focuses(&mut w);
    assert_eq!(w.event_queue.events.len(), before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn switching_materialises_old_notification_ids_and_preserves_save_identity() {
    let (mut w, c, old, new) = fixture();
    let id = w.st.focus.trees[old].focuses[0].id.clone();
    w.event_queue.events.push(crate::country_ai::Event::Focus { country: c, focus: 0, day: 0, id: None });
    load_focus_tree(&mut w, CountryId(c), "argentine_focus_tree", false, None).unwrap();
    mark(&mut w, c, "SMB_army");
    let path = crate::testkit::TempSave::new("national-politics");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    load_focus_tree(&mut loaded, CountryId(c), "brazil_tree", false, None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.focus.tree[c as usize], Some(new));
    assert_eq!(loaded.focus.done, w.focus.done);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    assert!(matches!(loaded.event_queue.events.last(), Some(crate::country_ai::Event::Focus { id: Some(name), .. }) if name == &id));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn damaged_tree_or_progress_is_never_reinterpreted() {
    let (w, c, _, _) = fixture();
    // A foreign tree override or an out-of-range current focus cannot be
    // repaired, so the load is refused outright.
    for case in 0..2 {
        let mut source = w.clone();
        match case {
            0 => source.focus.tree_override[c as usize] = Some("missing_tree".into()),
            _ => source.focus.current[c as usize] = Some((u16::MAX, 4)),
        }
        let path = crate::testkit::TempSave::new("national-politics-bad");
        crate::sim::save_state::save_to(&source, &path).unwrap();
        let mut loaded = w.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::sim::save_state::load_from(&mut loaded, &path)));
        assert!(result.expect("malformed save must not panic").is_err());
    }
    // v114's manifest must agree with its indexed progress. A damaged
    // length is refused instead of silently clearing achievements.
    let mut source = w.clone();
    source.focus.done[c as usize] = vec![true];
    source.focus.current[c as usize] = Some((0, 4));
    let path = crate::testkit::TempSave::new("national-politics-reset");
    crate::sim::save_state::save_to(&source, &path).unwrap();
    let mut loaded = w.clone();
    let before = crate::sim::world_day::checksum(&loaded);
    assert!(crate::sim::save_state::load_from(&mut loaded, &path).is_err());
    assert_eq!(crate::sim::world_day::checksum(&loaded), before, "failed load is transactional");
}

#[test]
#[ignore = "exports a dedicated real-catalog desktop fixture"]
fn national_politics_export_fixtures() {
    let directory = std::path::PathBuf::from(std::env::var("AOWW_POLITICS_ACCEPT_DIR").expect("fixture output directory"));
    std::fs::create_dir_all(&directory).unwrap();
    let (mut w, c, _, _) = fixture();
    aoww_core::testkit::scenarios::apply(&mut w, &Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(c) }));
    w.focus.manual.fill(true);
    mark(&mut w, c, "SMB_army");
    load_focus_tree(&mut w, CountryId(c), "argentine_focus_tree", false, None).unwrap();
    let tree = w.focus.tree[c as usize].unwrap();
    let available: Vec<_> = w.st.focus.trees[tree]
        .focuses
        .iter()
        .enumerate()
        .filter(|(i, _)| crate::sim::world_technology::focus_available(&w, CountryId(c), *i as u16))
        .map(|(i, f)| serde_json::json!({"index":i,"id":f.id}))
        .collect();
    assert!(!available.is_empty());
    crate::sim::save_state::save_to(&w, &directory.join("politics-fixture.aoww")).unwrap();
    std::fs::write(
        directory.join("politics-fixture.json"),
        serde_json::to_vec_pretty(&serde_json::json!({"country":"BRA","tree":"argentine_focus_tree","available":available})).unwrap(),
    )
    .unwrap();
}

#[path = "focus_save_ids_tests.rs"]
mod save_ids;
