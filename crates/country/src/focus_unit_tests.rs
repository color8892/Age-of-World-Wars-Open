use super::*;

#[test]
fn saved_progress_round_trips_and_the_tree_index_is_not_saved() {
    let mut f = FocusState {
        tree: vec![Some(3), None],
        tree_override: vec![None, Some("generic".into())],
        current: vec![Some((4, 20)), None],
        done: vec![vec![true, false], vec![]],
        manual: vec![true, false],
    };
    let mut w = Bin::writer();
    f.state_progress(&mut w, 2);
    f.state_override(&mut w, 2);
    let mut back = FocusState { tree: vec![None, None], ..FocusState::default() };
    let mut r = Bin::reader(w.written().unwrap());
    back.state_progress(&mut r, 2);
    back.state_override(&mut r, 2);
    r.done().unwrap();
    assert_eq!(back.tree, vec![None, None]);
    back.tree = f.tree.clone();
    assert_eq!(back, f);
}
