//! National focus tree changes are runtime country state, not edits to Static.
use super::{Arc, Bin, World};
use std::collections::{BTreeMap, BTreeSet};

/// Static identities accompanying the indexed runtime fields in v114. This
/// is file metadata, not new simulation state and does not alter checksums.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct FocusSaveCatalog {
    tree: Option<String>,
    ids: Vec<String>,
}

crate::save::serde_saveable!(FocusSaveCatalog);

pub(crate) use aoww_sim_politics::national_politics::{focus_selection_inputs_checked, load_focus_tree};
pub use aoww_world::inspection::focus_selection_error;

/// Select once from the complete initial country state, before on_startup.
/// Loading a save restores its explicit tree IDs instead of reselecting them.
pub(super) fn initialize_focus_selection(w: &mut World) {
    let mut trees = Vec::with_capacity(w.st.n_countries);
    let mut errors = Vec::with_capacity(w.st.n_countries);
    for c in 0..w.st.n_countries {
        match w.st.focus.select_tree(|script| crate::script::conditions::trigger(w, script, aoww_types::cast::to_u16(c))) {
            Ok(tree) => {
                trees.push(tree);
                errors.push(None);
            }
            Err(error) => {
                let tag = w.st.tags.get(c).map_or("", String::as_str);
                let error = format!("{tag} national focus selection: {error}");
                diag!("{error}");
                trees.push(None);
                errors.push(Some(error));
            }
        }
    }
    // Static defaults must match the new-game selection for save/load and
    // dynamic-country reset. Runtime load_focus_tree overrides remain explicit.
    let st = Arc::make_mut(&mut w.st);
    st.focus_tree = trees.clone();
    st.focus_selection_errors = errors;
    for (c, tree) in trees.into_iter().enumerate() {
        if w.focus.tree_override.get(c).is_some_and(Option::is_none)
            && let Some(slot) = w.focus.tree.get_mut(c)
        {
            *slot = tree;
        }
    }
}

pub(super) fn state_national_politics(w: &mut World, b: &mut Bin) {
    w.focus.state_override(b, w.st.n_countries);
    b.num(&mut w.event_queue.event_schedule_sequence);
    if !b.writing() && !b.is_err() {
        let mut trees = w.st.focus_tree.clone();
        for (c, id) in w.focus.tree_override.iter().enumerate() {
            if let Some(id) = id {
                let Some(t) = w.st.focus.trees.iter().position(|t| &t.id == id) else {
                    b.fail("unknown saved focus tree");
                    return;
                };
                if let Some(slot) = trees.get_mut(c) {
                    *slot = Some(t);
                }
            }
        }
        w.focus.tree = trees;
    }
    state_focus_id_catalogs(w, b);
}

fn state_focus_id_catalogs(w: &mut World, b: &mut Bin) {
    if b.is_err() {
        return;
    }
    let mut catalogs: Vec<FocusSaveCatalog> = if b.writing() {
        w.focus
            .tree
            .iter()
            .map(|tree| {
                tree.and_then(|t| w.st.focus.trees.get(t)).map_or_else(FocusSaveCatalog::default, |t| FocusSaveCatalog {
                    tree: Some(t.id.clone()),
                    ids: t.focuses.iter().map(|f| f.id.clone()).collect(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    b.vec_len(&mut catalogs, w.st.n_countries);
    if b.writing() || b.is_err() {
        return;
    }
    for (c, saved) in catalogs.iter().enumerate() {
        let Some(tree_id) = &saved.tree else {
            let done_empty = w.focus.done.get(c).is_none_or(Vec::is_empty);
            let cur_none = w.focus.current.get(c).is_none_or(Option::is_none);
            if !saved.ids.is_empty() || !done_empty || !cur_none {
                b.fail("focus progress without a saved focus tree ID");
                return;
            }
            if let Some(slot) = w.focus.tree.get_mut(c) {
                *slot = None;
            }
            if let Some(slot) = w.focus.tree_override.get_mut(c) {
                *slot = None;
            }
            continue;
        };
        let mut candidates = w.st.focus.trees.iter().enumerate().filter(|(_, t)| &t.id == tree_id);
        let Some((next, tree)) = candidates.next() else {
            b.fail("saved focus tree ID no longer exists");
            return;
        };
        if candidates.next().is_some()
            || saved.ids.iter().any(String::is_empty)
            || saved.ids.iter().collect::<BTreeSet<_>>().len() != saved.ids.len()
            || tree.focuses.len() > u16::MAX as usize + 1
        {
            b.fail("ambiguous saved or current focus identities");
            return;
        }
        let index: BTreeMap<&str, usize> = tree.focuses.iter().enumerate().map(|(i, f)| (f.id.as_str(), i)).collect();
        let old_done = w.focus.done.get(c).cloned().unwrap_or_default();
        if index.len() != tree.focuses.len() || index.contains_key("") || (!old_done.is_empty() && old_done.len() != saved.ids.len()) {
            b.fail("invalid focus ID manifest or progress length");
            return;
        }
        let mut done = if old_done.is_empty() { Vec::new() } else { vec![false; tree.focuses.len()] };
        for (i, &completed) in old_done.iter().enumerate() {
            if completed {
                let Some(saved_id) = saved.ids.get(i) else {
                    b.fail("completed focus index out of bounds");
                    return;
                };
                let Some(&target) = index.get(saved_id.as_str()) else {
                    b.fail("completed focus ID was removed; cannot discard its progress");
                    return;
                };
                if let Some(slot) = done.get_mut(target) {
                    *slot = true;
                }
            }
        }
        let current = match w.focus.current.get(c).copied().flatten() {
            Some((i, days)) => {
                let Some(id) = saved.ids.get(i as usize) else {
                    b.fail("current focus index is outside saved ID manifest");
                    return;
                };
                let Some(&target) = index.get(id.as_str()) else {
                    b.fail("in-progress focus ID was removed; cannot discard its progress");
                    return;
                };
                Some((aoww_types::cast::to_u16(target), days))
            }
            None => None,
        };
        for event in &mut w.event_queue.events {
            if let crate::country_ai::Event::Focus { country, focus, id, .. } = event
                && *country as usize == c
                && id.is_none()
            {
                let Some(saved_id) = saved.ids.get(*focus as usize) else {
                    b.fail("historical focus index is outside saved ID manifest");
                    return;
                };
                *id = Some(saved_id.clone());
            }
        }
        if let Some(slot) = w.focus.tree.get_mut(c) {
            *slot = Some(next);
        }
        if let Some(slot) = w.focus.tree_override.get_mut(c) {
            *slot = (w.st.focus_tree.get(c).copied().flatten() != Some(next)).then(|| tree_id.clone());
        }
        if let Some(slot) = w.focus.done.get_mut(c) {
            *slot = done;
        }
        if let Some(slot) = w.focus.current.get_mut(c) {
            *slot = current;
        }
    }
}
