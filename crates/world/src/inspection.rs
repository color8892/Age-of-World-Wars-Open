//! Pure status queries shared by command validation, scripting and presentation.
use crate::{NONE, World};
use aoww_types::CountryId;
use std::collections::HashMap;

pub fn non_aggression_until(w: &World, a: u16, b: u16) -> Option<u32> {
    w.diplomacy
        .non_aggression
        .iter()
        .find(|&&(x, y, until, _)| x == a.min(b) && y == a.max(b) && until > w.day)
        .map(|&(_, _, until, _)| until)
}

pub fn state_by_id(w: &World, id: u32) -> Option<usize> {
    // State ids run 1.. in file order, so the id names its own slot; the
    // scan covers files where they do not.
    let guess = (id as usize).wrapping_sub(1);
    if w.st.states.get(guess).is_some_and(|s| s.id == id) {
        return Some(guess);
    }
    w.st.states.iter().position(|s| s.id == id)
}

/// Whether `receiver` hosts a military attaché from `sender` (`has_attache_from`).
pub fn has_attache_from(w: &World, receiver: CountryId, sender: CountryId) -> bool {
    w.people.attaches.binary_search(&(sender.raw(), receiver.raw())).is_ok()
}

pub fn cosmetic_tag(w: &World, country: CountryId) -> Option<&str> {
    w.politics.cosmetic_tags.get(country.index()).and_then(|tag| tag.as_deref())
}

/// Cosmetic appearance colours are derived from installed data, not country identity.
pub fn country_color(w: &World, country: CountryId) -> [u8; 3] {
    cosmetic_tag(w, country)
        .and_then(|tag| w.st.cosmetic_colors.get(tag))
        .copied()
        .or_else(|| w.st.country_color.get(country.index()).copied())
        .unwrap_or([128; 3])
}

pub fn country_ui_color(w: &World, country: CountryId) -> [u8; 3] {
    cosmetic_tag(w, country)
        .and_then(|tag| w.st.cosmetic_ui_colors.get(tag).or_else(|| w.st.cosmetic_colors.get(tag)))
        .copied()
        .or_else(|| w.st.country_ui_color.get(country.index()).copied())
        .unwrap_or([128; 3])
}

/// The current division capacity of a commander's army. No commander means
/// no general limit; a configured value of zero is unlimited.
pub fn army_division_capacity(w: &World, general: Option<u32>) -> Option<usize> {
    let leader =
        general.and_then(|index| w.people.character_data.characters.get(index as usize)).and_then(|character| character.leader.as_ref())?;
    let cap = if leader.is_field_marshal() { w.st.defines.field_marshal_divisions_cap } else { w.st.defines.corps_commander_divisions_cap };
    (cap != 0).then_some(aoww_types::cast::to_usize(cap.max(0)))
}

/// How many armies one army group may hold (`FIELD_MARSHAL_ARMIES_CAP`).
/// Zero means unlimited; a negative value blocks all membership.
pub fn army_group_capacity(w: &World) -> Option<usize> {
    let cap = w.st.defines.field_marshal_armies_cap;
    (cap != 0).then_some(aoww_types::cast::to_usize(cap.max(0)))
}

/// A state `target` holds that is in resistance: what the sabotage and
/// boost-resistance operations need.
pub fn resisting_state(w: &World, target: u16) -> Option<usize> {
    w.st.states.iter().enumerate().find_map(|(i, s)| {
        (w.controller.get(s.capital as usize).is_some_and(|&c| c == target)
            && w.occupation.state_resistance.get(i).copied().unwrap_or(0) > 0)
            .then_some(i)
    })
}

pub fn focus_selection_error(w: &World, owner: CountryId) -> Option<&str> {
    let c = owner.index();
    if w.focus.tree.get(c)?.is_some() {
        return None;
    }
    w.st.focus_selection_errors.get(c)?.as_deref()
}

/// `has_access(a, b)` for every pair, at `a * n + b`. Built from the few
/// relations that grant it (self, overlord and subject, subjects of one
/// overlord, one faction, military access) rather than by asking about
/// each of the n² pairs.
pub fn passage_table(w: &World) -> Vec<bool> {
    let n = w.st.n_countries;
    let mut table = vec![false; n * n];
    let mut allow = |a: usize, b: usize| {
        if let Some(slot) = table.get_mut(a * n + b) {
            *slot = true;
        }
    };
    for a in 0..n {
        allow(a, a);
    }
    let mut subjects: HashMap<u16, Vec<u16>> = HashMap::new();
    for a in 0..n.min(w.diplomacy.subjects.overlord.len()) {
        if let Some(Some(m)) = w.diplomacy.subjects.overlord.get(a).copied() {
            allow(a, m as usize);
            allow(m as usize, a);
            subjects.entry(m).or_default().push(aoww_types::cast::to_u16(a));
        }
    }
    let mut factions: HashMap<u16, Vec<u16>> = HashMap::new();
    for a in 0..n.min(w.diplomacy.factions.leader.len()) {
        if let Some(Some(l)) = w.diplomacy.factions.leader.get(a).copied() {
            factions.entry(l).or_default().push(aoww_types::cast::to_u16(a));
        }
    }
    for group in subjects.values().chain(factions.values()) {
        for &a in group {
            for &b in group {
                allow(a as usize, b as usize);
            }
        }
    }
    for &(granter, beneficiary) in &w.diplomacy.military_access {
        if (granter as usize) < n && (beneficiary as usize) < n {
            allow(beneficiary as usize, granter as usize);
        }
    }
    table
}

/// The states `owner` could give back to `target`: its own, and `target`'s cores.
pub fn releasable_states(w: &World, owner: CountryId, target: u16) -> Vec<usize> {
    let nc = w.st.n_countries;
    if owner.raw() == target
        || owner.index() >= nc
        || target as usize >= nc
        || !w.alive.get(owner.index()).copied().unwrap_or(false)
        || w.wars.at_war(owner.raw(), target)
    {
        return Vec::new();
    }
    (0..w.st.states.len())
        .filter(|&i| w.state_owner.get(i).is_some_and(|&o| o == owner) && crate::state_has_core(w, CountryId(target), i))
        .collect()
}

/// Countries `owner` could release, whether or not they still exist.
pub fn releasable_countries(w: &World, owner: CountryId) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    for i in 0..w.st.states.len() {
        if w.state_owner.get(i).is_none_or(|&o| o != owner) {
            continue;
        }
        for &c in w.state_grid.state_cores.get(i).map(Vec::as_slice).unwrap_or(&[]) {
            if c != owner.raw() && !out.contains(&c) && !releasable_states(w, owner, c).is_empty() {
                out.push(c);
            }
        }
    }
    out.sort_unstable();
    out
}
/// The installed resisting country. Native save restoration reads the
/// supplied identity directly: do not reselect or normalize it on a query.
/// Some(NONE) is a known absence, distinct from unrepresented old history.
pub fn resisting_country(w: &World, state: usize) -> u16 {
    if let Some(selected) = w.occupation.occupation_runtime.states.get(state).and_then(|row| row.selected) {
        return selected;
    }
    legacy_resisting_country(w, state)
}

/// Explicit compatibility projection for unrepresented identity history.
/// This is not a native selector or a checked current-identity source.
pub fn legacy_resisting_country(w: &World, state: usize) -> u16 {
    if !w.occupation.resistance_country.is_empty()
        && let Ok(k) = w.occupation.resistance_country.binary_search_by_key(&aoww_types::cast::to_u32(state), |&(s, _)| s)
        && let Some(&(_, c)) = w.occupation.resistance_country.get(k)
    {
        return c;
    }
    w.st.states.get(state).and_then(|s| w.st.orig_owner.get(s.capital as usize)).map_or(NONE, |c| c.raw())
}

pub fn captured_army_leader(w: &World, character: u32) -> Option<&crate::state::captured_army_leaders::CapturedArmyLeader> {
    w.people
        .captured_army_leaders
        .binary_search_by_key(&character, |c| c.character)
        .ok()
        .and_then(|i| w.people.captured_army_leaders.get(i))
}
pub fn army_leader_available(w: &World, owner: CountryId, character: u32) -> bool {
    w.alive.get(owner.index()) == Some(&true)
        && w.people
            .character_data
            .characters
            .get(character as usize)
            .is_some_and(|c| c.leader.is_some() && w.people.characters.get(owner.index()).is_some_and(|r| r.contains(&c.id)))
        && captured_army_leader(w, character).is_none()
}
