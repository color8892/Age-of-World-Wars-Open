//! National focus selection checks and tree transitions.
use crate::world_view::split_event_queue;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeSet;

pub fn focus_selection_inputs_checked(w: &World) -> Result<(), String> {
    for c in 0..w.st.n_countries {
        if w.alive.get(c).copied().unwrap_or(false)
            && let Some(error) = aoww_world::inspection::focus_selection_error(w, CountryId(aoww_types::cast::to_u16(c)))
        {
            return Err(error.to_owned());
        }
    }
    Ok(())
}

/// Switch trees using focus IDs. Finished shared focuses survive by default;
/// keep/copy flags retain additional common IDs, without granting rewards.
/// In-progress work is cancelled, since its numeric ID belongs to the old tree.
pub fn load_focus_tree(w: &mut World, owner: CountryId, id: &str, keep: bool, copy: Option<u16>) -> Result<(), &'static str> {
    let c = owner.index();
    if c >= w.st.n_countries || copy.is_some_and(|s| s as usize >= w.st.n_countries) {
        return Err("invalid country");
    }
    let next = w.st.focus.trees.iter().position(|t| t.id == id).ok_or("unknown focus tree")?;
    let old = w.focus.tree.get(c).copied().flatten();
    let completed = |country: usize, all: bool| -> BTreeSet<String> {
        let Some(t) = w.focus.tree.get(country).copied().flatten() else {
            return BTreeSet::new();
        };
        let Some(tree) = w.st.focus.trees.get(t) else {
            return BTreeSet::new();
        };
        let done_row = w.focus.done.get(country);
        tree.focuses
            .iter()
            .enumerate()
            .filter(|(i, f)| done_row.and_then(|r| r.get(*i)).copied().unwrap_or(false) && (all || f.shared))
            .map(|(_, f)| f.id.clone())
            .collect()
    };
    let retained = completed(c, keep);
    let copied = copy.map(|s| completed(s as usize, true)).unwrap_or_default();
    let Some(next_tree) = w.st.focus.trees.get(next) else {
        return Err("unknown focus tree");
    };
    let done = next_tree.focuses.iter().map(|f| retained.contains(f.id.as_str()) || copied.contains(f.id.as_str())).collect();
    // Historical notifications carry their original ID, even if that focus
    // doesn't exist in the new tree. No reward/select/bypass effect runs here.
    let (queue, st) = split_event_queue(w);
    for event in &mut queue.event_queue.events {
        if let aoww_country::ai::Event::Focus { country, focus, id, .. } = event
            && *country == owner
            && id.is_none()
        {
            *id = old.and_then(|t| st.focus.trees.get(t)).and_then(|t| t.focuses.get(*focus as usize)).map(|f| f.id.clone());
        }
    }
    if let Some(slot) = w.focus.current.get_mut(c) {
        *slot = None;
    }
    if let Some(slot) = w.focus.done.get_mut(c) {
        *slot = done;
    }
    if let Some(slot) = w.focus.tree.get_mut(c) {
        *slot = Some(next);
    }
    if let Some(slot) = w.focus.tree_override.get_mut(c) {
        *slot = (w.st.focus_tree.get(c).copied().flatten() != Some(next)).then(|| id.to_owned());
    }
    Ok(())
}
