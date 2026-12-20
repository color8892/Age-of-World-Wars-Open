//! An idea entering or leaving a country after the game has started: its `on_add` and `on_remove`
//! effects, timed ideas that run out (`add_timed_idea`), and the `cancel` condition that removes an
//! idea. See docs/scripting.md#script-idea-lifecycle.
//!
//! The ideas a history file gives at the start run no `on_add`, as in the game.
use super::{Bin, PoliticsHost, World};
use aoww_script::Script;
use aoww_types::CountryId;

/// Gives `c` the idea, running its `on_add`. False when it already holds it or the id is unknown.
pub fn grant_idea(w: &mut World, host: &dyn PoliticsHost, c: u16, id: &str) -> bool {
    let Some(held) = w.politics.ideas.get_mut(c as usize) else { return false };
    if held.iter().any(|i| i == id) {
        return false;
    }
    held.push(id.to_owned());
    host.refresh_country_mods_of(w, c);
    if let Some(effects) = w.st.idea_data.ideas.get(id).and_then(|d| d.on_add.clone()) {
        host.run_effects(w, &effects, CountryId(c));
    }
    true
}

/// Takes the idea from `c`, running its `on_remove` and dropping any timer. False when it
/// does not hold it.
pub fn revoke_idea(w: &mut World, host: &dyn PoliticsHost, c: u16, id: &str) -> bool {
    let Some(held) = w.politics.ideas.get_mut(c as usize) else { return false };
    let before = held.len();
    held.retain(|i| i != id);
    if held.len() == before {
        return false;
    }
    w.politics.timed_ideas.retain(|(tc, ti, _)| !(*tc == c && ti == id));
    host.refresh_country_mods_of(w, c);
    if let Some(effects) = w.st.idea_data.ideas.get(id).and_then(|d| d.on_remove.clone()) {
        host.run_effects(w, &effects, CountryId(c));
    }
    true
}

/// `add_timed_idea`: the idea for `days`. A timed idea the country already holds has its timer
/// renewed; one it holds for good is left alone.
pub fn add_timed_idea_for(w: &mut World, host: &dyn PoliticsHost, c: u16, id: &str, days: u32) {
    let until = w.day.saturating_add(days);
    if let Some(timer) = w.politics.timed_ideas.iter_mut().find(|(tc, ti, _)| *tc == c && ti == id) {
        timer.2 = until;
    } else if grant_idea(w, host, c, id) {
        w.politics.timed_ideas.push((c, id.to_owned(), until));
    }
}

/// Daily: timed ideas whose time is up leave, and ideas whose `cancel` condition holds are
/// cancelled (which also runs their `on_remove`).
pub fn tick_ideas(w: &mut World, host: &dyn PoliticsHost) {
    let day = w.day;
    if w.politics.timed_ideas.iter().any(|t| t.2 <= day) {
        let expired: Vec<(u16, String)> = w.politics.timed_ideas.iter().filter(|t| t.2 <= day).map(|t| (t.0, t.1.clone())).collect();
        for (c, id) in expired {
            revoke_idea(w, host, c, &id);
        }
        w.politics.timed_ideas.retain(|t| t.2 > day);
    }
    let st = w.st.clone();
    let mut cancelled: Vec<String> = Vec::new();
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if !w.alive.get(c as usize).copied().unwrap_or(false) {
            continue;
        }
        cancelled.clear();
        cancelled.extend(
            w.politics
                .ideas
                .get(c as usize)
                .into_iter()
                .flatten()
                .filter(|id| {
                    st.idea_data
                        .ideas
                        .get(id.as_str())
                        .and_then(|d| d.cancel.as_ref())
                        .is_some_and(|cancel: &Script| host.script_trigger(w, cancel, CountryId(c)) == Some(true))
                })
                .cloned(),
        );
        for id in &cancelled {
            revoke_idea(w, host, c, id);
        }
    }
}

/// The timed ideas.
pub fn state_timed_ideas(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.politics.timed_ideas);
    let n = w.st.n_countries;
    if w.politics.timed_ideas.iter().any(|(c, id, _)| {
        *c as usize >= n || id.is_empty() || w.politics.ideas.get(*c as usize).is_none_or(|ideas| !ideas.iter().any(|i| i == id))
    }) {
        b.fail("invalid timed ideas");
    }
}
