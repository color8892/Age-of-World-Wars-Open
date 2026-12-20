//! Synthetic ID migration tests run without proprietary game data.
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::testkit::scenarios::completed_focus;
use aoww_save::Bin;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("aoww-focus-ids-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}
fn world(ids: &[&str]) -> World {
    let root = path("catalog");
    let dir = root.join("common/national_focus");
    std::fs::create_dir_all(&dir).unwrap();
    let focuses: String = ids.iter().map(|id| format!("focus = {{ id = {id} cost = 10 }} ")).collect();
    std::fs::write(dir.join("test.txt"), format!("focus_tree = {{ id = stable_tree default = yes {focuses} }}")).unwrap();
    let focus = crate::focus::load(&root);
    std::fs::remove_dir_all(root).unwrap();
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    st.focus = Arc::new(focus);
    st.focus_tree.fill(Some(0));
    w.focus.tree.fill(Some(0));
    w.focus.done = vec![vec![false; ids.len()]; w.st.n_countries];
    w.focus.manual.fill(true);
    w
}
fn bytes(w: &mut World) -> Vec<u8> {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    b.written().unwrap()
}
fn load_bytes(w: &mut World, data: &[u8]) -> Result<(), String> {
    let file = path("save");
    crate::save::write(&file, data.to_vec()).unwrap();
    let result = crate::sim::save_state::load_from(w, &file);
    std::fs::remove_file(file).unwrap();
    result.map_err(String::from)
}
#[test]
fn additions_removals_and_same_length_reordering_preserve_ids_and_elapsed_days() {
    for ids in [&["C", "B", "A"][..], &["X", "A", "B", "C"][..], &["B", "A"][..]] {
        let mut source = world(&["A", "B", "C"]);
        source.focus.done[0][0] = true;
        source.focus.current[0] = Some((1, 17));
        source.event_queue.events.push(crate::country_ai::Event::Focus { country: 0, focus: 0, day: 0, id: None });
        let data = bytes(&mut source);
        let mut target = world(ids);
        let before_pp = target.politics.political_power.clone();
        load_bytes(&mut target, &data).unwrap();
        assert!(completed_focus(&target, 0, "A"));
        let current = target.focus.current[0].unwrap();
        assert_eq!(target.st.focus.trees[target.focus.tree[0].unwrap()].focuses[current.0 as usize].id, "B");
        assert_eq!(current.1, 17);
        assert_eq!(target.politics.political_power, before_pp, "migration never reapplies rewards");
        assert!(matches!(target.event_queue.events.last(), Some(crate::country_ai::Event::Focus { id: Some(id), .. }) if id == "A"));
    }
}
#[test]
fn selected_tree_id_survives_catalog_reorder_and_default_tree_change() {
    let mut source = world(&["A", "B"]);
    source.focus.done[0][0] = true;
    let data = bytes(&mut source);
    let mut target = world(&["B", "A"]);
    let st = Arc::get_mut(&mut target.st).unwrap();
    let focus = Arc::make_mut(&mut st.focus);
    let mut other = focus.trees[0].clone();
    other.id = "new_default_tree".into();
    focus.trees.insert(0, other);
    st.focus_tree.fill(Some(0));
    target.focus.tree.fill(Some(0));
    load_bytes(&mut target, &data).unwrap();
    assert_eq!(target.focus.tree[0], Some(1));
    assert_eq!(target.focus.tree_override[0].as_deref(), Some("stable_tree"));
    assert!(completed_focus(&target, 0, "A"));
}
#[test]
fn duplicate_ids_truncated_and_trailing_payloads_are_transactional() {
    let mut source = world(&["A", "A"]);
    let duplicate = bytes(&mut source);
    let mut source = world(&["A", "B"]);
    let valid = bytes(&mut source);
    let mut trailing = valid.clone();
    trailing.push(1);
    let mut target = world(&["A", "B"]);
    let before = bytes(&mut target);
    for data in [duplicate, trailing, valid[..valid.len() - 1].to_vec(), valid[..10].to_vec()] {
        assert!(load_bytes(&mut target, &data).is_err());
        assert_eq!(bytes(&mut target), before);
    }
}

#[test]
fn empty_completion_lists_roundtrip_without_changing_representation() {
    let mut source = world(&["A", "B"]);
    source.focus.done.iter_mut().for_each(Vec::clear);
    let data = bytes(&mut source);
    let mut target = world(&["B", "A", "C"]);
    load_bytes(&mut target, &data).unwrap();
    assert!(target.focus.done.iter().all(Vec::is_empty));
    let mut restored = world(&["B", "A", "C"]);
    load_bytes(&mut restored, &bytes(&mut target)).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&target), crate::sim::world_day::checksum(&restored));
    assert_eq!(target.focus.done, restored.focus.done);
}
