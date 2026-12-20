//! Explicit native `slot = navy_leader` deltas. Army/advisor keys remain separate.
use crate::navy_role_grants::granted_navy_timed_trait_active;
use crate::navy_role_removals::removed_navy_source_role;
use crate::nuclear_strikes::military_hour;
use crate::world_view::{NavyLeaderMut, split_leaders};
use aoww_world::World;
/// Untyped historical deltas/timers can be attributed only when the
/// original definition had no army office. Removing an army role today
/// does not turn its old character-key ledger into an admiral's history.
pub use aoww_world::shared_reads::navy_legacy_trait_identity;
use aoww_world::shared_reads::timed_unit_leader_trait_active;
use std::collections::BTreeSet;

pub fn navy_leader_has_trait(w: &World, ch: u32, name: &str) -> bool {
    let Some(c) = w.people.character_data.characters.get(ch as usize) else {
        return false;
    };
    let Some(role) = c.navy_leader.as_ref() else {
        return false;
    };
    if granted_navy_timed_trait_active(w, ch, name, military_hour(w)) {
        return true;
    }
    let legacy = navy_legacy_trait_identity(w, ch);
    if legacy && timed_unit_leader_trait_active(w, ch, name, military_hour(w)) {
        return true;
    }
    let key = format!("{}@navy_leader", c.id);
    if w.people.traits_removed.get(&key).is_some_and(|v| v.iter().any(|s| s == name)) {
        return false;
    }
    if w.people.traits_added.get(&key).is_some_and(|v| v.iter().any(|s| s == name)) {
        return true;
    }
    // Old navy-only generic additions used an unqualified character key.
    // Do not reinterpret an army role's old deltas for a dual-role person.
    if legacy {
        if w.people.traits_removed.get(&c.id).is_some_and(|v| v.iter().any(|s| s == name)) {
            return false;
        }
        if w.people.traits_added.get(&c.id).is_some_and(|v| v.iter().any(|s| s == name)) {
            return true;
        }
    }
    role.traits.iter().any(|s| s == name)
}

pub fn change_navy_leader_trait(w: &mut World, ch: u32, name: &str, add: bool) -> bool {
    let Some(c) = w.people.character_data.characters.get(ch as usize) else {
        return false;
    };
    let Some(role) = c.navy_leader.as_ref() else {
        return false;
    };
    if name.is_empty() {
        return false;
    }
    let legacy = navy_legacy_trait_identity(w, ch);
    let underlying = if legacy && w.people.traits_removed.get(&c.id).is_some_and(|v| v.iter().any(|s| s == name)) {
        false
    } else {
        role.traits.iter().any(|s| s == name) || (legacy && w.people.traits_added.get(&c.id).is_some_and(|v| v.iter().any(|s| s == name)))
    };
    let key = format!("{}@navy_leader", c.id);
    set_navy_trait_change_in(&mut split_leaders(w).0, key, name, add, underlying);
    true
}

/// Record that the admiral's role under `key` gains (`add`) or loses the trait `name`, against the
/// trait it has without any change (`underlying`): a change back to that trait leaves no record.
fn set_navy_trait_change_in(m: &mut NavyLeaderMut, key: String, name: &str, add: bool, underlying: bool) {
    let people = &mut *m.people;
    people.traits_added.entry(key.clone()).or_default().retain(|s| s != name);
    people.traits_removed.entry(key.clone()).or_default().retain(|s| s != name);
    if add && !underlying {
        people.traits_added.entry(key).or_default().push(name.into());
    } else if !add && underlying {
        people.traits_removed.entry(key).or_default().push(name.into());
    }
    people.traits_added.retain(|_, v| !v.is_empty());
    people.traits_removed.retain(|_, v| !v.is_empty());
}

pub fn navy_character_traits_valid(w: &World) -> bool {
    w.people.traits_added.iter().chain(w.people.traits_removed.iter()).all(|(key, traits)| {
        let Some(id) = key.strip_suffix("@navy_leader") else {
            return true;
        };
        w.people.character_data.by_id.get(id).is_some_and(|&ch| {
            w.people.character_data.characters.get(ch as usize).is_some_and(|c| c.navy_leader.is_some())
                || removed_navy_source_role(w, ch).is_some()
        }) && !traits.is_empty()
            && traits.iter().all(|s| !s.is_empty())
            && traits.iter().collect::<BTreeSet<_>>().len() == traits.len()
    })
}
