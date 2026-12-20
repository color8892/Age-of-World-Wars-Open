//! Live ordinary-admiral trait rows on exact named task-force members.
use crate::NavalAirHost;
use crate::naval_admiral_skills::naval_ship_parent;
pub use aoww_navy::naval_admiral::NavalAdmiralTraitModifiers;
use aoww_navy::naval_admiral::aggregate_naval_admiral_traits;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::{BTreeMap, BTreeSet};

pub fn naval_parent_trait_modifiers(w: &World, owner: CountryId, parent: u32) -> Option<NavalAdmiralTraitModifiers> {
    let ch = w
        .naval
        .organization
        .parents
        .iter()
        .find(|p| p.owner == owner && p.id == parent)
        .and_then(|p| p.admiral)
        .filter(|&ch| crate::naval_organization::parent_admiral_owned(w, owner, ch))?;
    let active = navy_active_trait_names(w, ch);
    Some(aggregate_naval_admiral_traits(active, |name| {
        w.people.character_data.navy_traits.traits.get(name).map(|row| (&row.modifiers, row.unresolved.as_slice()))
    }))
}

fn navy_active_trait_names(w: &World, ch: u32) -> Vec<String> {
    let Some(c) = w.people.character_data.characters.get(ch as usize) else {
        return Vec::new();
    };
    let Some(role) = c.navy_leader.as_ref() else {
        return Vec::new();
    };
    let mut names: BTreeSet<String> = role.traits.iter().cloned().collect();
    let key = format!("{}@navy_leader", c.id);
    names.extend(w.people.traits_added.get(&key).into_iter().flatten().cloned());
    if crate::navy_character_traits::navy_legacy_trait_identity(w, ch) {
        names.extend(w.people.traits_added.get(&c.id).into_iter().flatten().cloned());
        names.extend(w.people.timed_unit_leader_traits.iter().filter(|r| r.character == ch).map(|r| r.name.clone()));
    }
    names.extend(w.naval.navy_role_grant_timers.iter().filter(|r| r.character == ch).map(|r| r.name.clone()));
    names.into_iter().filter(|name| crate::navy_character_traits::navy_leader_has_trait(w, ch, name)).collect()
}

pub fn naval_ship_trait_modifiers(w: &World, host: &dyn NavalAirHost, ship: u64) -> BTreeMap<String, f32> {
    let Some((owner, parent)) = naval_ship_parent(w, host, ship) else {
        return Default::default();
    };
    naval_parent_trait_modifiers(w, CountryId(owner), parent).map(|r| r.modifiers).unwrap_or_default()
}
