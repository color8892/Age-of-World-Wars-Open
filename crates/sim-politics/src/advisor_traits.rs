//! Current advisor role sources. Trait order is state, not base/set deltas:
//! native remove is stable, duplicate add is a no-op, and re-add appends.
use aoww_types::CountryId;
use aoww_world::World;
pub use aoww_world::state::advisor_traits::AdvisorRoleTraits;
use std::collections::BTreeSet;

use aoww_world::shared_reads::advisor_trait_definition_known;

/// Fresh role construction only. Existing rows, including known-empty rows,
/// are never reseeded from definitions after mutation or load.
pub fn construct_advisor_trait_roles(w: &mut World, character: u32) {
    let Some(ch) = w.people.character_data.characters.get(character as usize) else { return };
    for (index, role) in ch.advisors.iter().enumerate() {
        let key = (ch.id.as_str(), aoww_types::cast::to_u32(index));
        if let Err(at) = w.people.advisor_role_traits.binary_search_by(|row| row.key().cmp(&key)) {
            let mut traits = Vec::new();
            for name in &role.traits {
                if !traits.contains(name) {
                    traits.push(name.clone());
                }
            }
            // Missing catalog names remain explicit unresolved sources.
            // They are not silently dropped or treated as numeric zero.
            w.people.advisor_role_traits.insert(
                at,
                AdvisorRoleTraits {
                    character: ch.id.clone(),
                    role: aoww_types::cast::to_u32(index),
                    token: role.token.clone(),
                    slot: role.slot.clone(),
                    traits,
                    appointed_owner: None,
                },
            );
        }
    }
}

pub fn initialize_advisor_trait_roles(w: &mut World) {
    for ch in 0..aoww_types::cast::to_u32(w.people.character_data.characters.len()) {
        construct_advisor_trait_roles(w, ch);
    }
}

pub use aoww_world::shared_reads::held_advisor_role;

pub fn appoint_advisor_trait_role(w: &mut World, owner: CountryId, character: u32, role: u32) -> bool {
    let Some(ch) = w.people.character_data.characters.get(character as usize) else { return false };
    let key = (ch.id.as_str(), role);
    let Ok(at) = w.people.advisor_role_traits.binary_search_by(|row| row.key().cmp(&key)) else { return false };
    let Some(token) = w.people.advisor_role_traits.get(at).map(|r| r.token.clone()) else { return false };
    for row in &mut w.people.advisor_role_traits {
        if row.appointed_owner == Some(owner.raw()) && row.token == token {
            row.appointed_owner = None;
        }
    }
    if let Some(row) = w.people.advisor_role_traits.get_mut(at) {
        row.appointed_owner = Some(owner.raw());
    }
    true
}

pub fn reconcile_advisor_appointments(w: &mut World, owner: CountryId) {
    let Some(ideas) = w.politics.ideas.get(owner.index()) else { return };
    for row in &mut w.people.advisor_role_traits {
        if row.appointed_owner == Some(owner.raw()) && !ideas.contains(&row.token) {
            row.appointed_owner = None;
        }
    }
}

pub use aoww_world::shared_reads::ordered_advisor_traits;

pub use aoww_world::shared_reads::advisor_trait_changes;

pub fn update_role_traits(w: &mut World, character: u32, slot: &str, name: &str, add: bool) -> bool {
    if !advisor_trait_definition_known(w, name) {
        return false;
    }
    let Some(ch) = w.people.character_data.characters.get(character as usize) else { return false };
    let mut roles = ch.advisors.iter().enumerate().filter(|(_, role)| role.slot == slot);
    let Some((role, _)) = roles.next() else { return false };
    if roles.next().is_some() {
        return false;
    }
    let key = (ch.id.as_str(), aoww_types::cast::to_u32(role));
    let Ok(at) = w.people.advisor_role_traits.binary_search_by(|row| row.key().cmp(&key)) else { return false };
    let legacy_key = format!("{}@{}", ch.id, slot);
    let Some(row) = w.people.advisor_role_traits.get_mut(at) else { return false };
    let names = &mut row.traits;
    if add {
        if !names.iter().any(|s| s == name) {
            names.push(name.to_owned());
        }
    } else {
        names.retain(|s| s != name);
    }
    // Advisor state no longer uses the lossy base/set representation.
    w.people.traits_added.remove(&legacy_key);
    w.people.traits_removed.remove(&legacy_key);
    true
}

pub fn advisor_trait_book_valid(w: &World) -> bool {
    if w.people.advisor_role_traits.windows(2).any(|rows| matches!(rows, [a, b] if a.key() >= b.key())) {
        return false;
    }
    let mut appointments = BTreeSet::new();
    for row in &w.people.advisor_role_traits {
        let Some(&ch) = w.people.character_data.by_id.get(&row.character) else { return false };
        let Some(ch) = w.people.character_data.characters.get(ch as usize).filter(|ch| ch.id == row.character) else { return false };
        if ch.advisors.get(row.role as usize).is_none_or(|role| role.token != row.token || role.slot != row.slot)
            || row.character.is_empty()
            || row.token.is_empty()
            || row.slot.is_empty()
            || row.traits.iter().any(String::is_empty)
            || row.traits.iter().collect::<BTreeSet<_>>().len() != row.traits.len()
        {
            return false;
        }
        let legacy = format!("{}@{}", row.character, row.slot);
        if w.people.traits_added.contains_key(&legacy) || w.people.traits_removed.contains_key(&legacy) {
            return false;
        }
        if row.appointed_owner.is_some_and(|owner| {
            owner as usize >= w.st.n_countries
                || !w.politics.ideas.get(owner as usize).is_some_and(|ideas| ideas.contains(&row.token))
                || !appointments.insert((owner, &row.token))
        }) {
            return false;
        }
    }
    for (owner, ideas) in w.politics.ideas.iter().enumerate() {
        for token in ideas {
            if let Ok(Some((ch, role))) = held_advisor_role(w, CountryId(aoww_types::cast::to_u16(owner)), token) {
                let Some(ch_def) = w.people.character_data.characters.get(ch as usize) else {
                    return false;
                };
                let key = (ch_def.id.as_str(), role);
                if w.people.advisor_role_traits.binary_search_by(|row| row.key().cmp(&key)).is_err() {
                    return false;
                }
            }
        }
    }
    true
}
