//! Timed unit-leader traits: `add_timed_unit_leader_trait = { trait = X days = N }`
//! grants a unit-leader trait until an absolute hour, so `has_trait` stays true
//! across days and a reload keeps the same deadline. The shipped
//! `on_deployed_leader_defeated` uses it to wound an uncapturable (country-leader)
//! commander for 90 days. See docs/scripting.md#script-character-traits.
use super::{Bin, World};
use crate::sim::navy_role_grants::add_granted_navy_timed_trait;
use crate::sim::navy_role_grants::has_granted_navy_role;
use crate::sim::navy_role_grants::next_granted_navy_timed_trait_hour;
use crate::sim::navy_role_grants::remove_granted_navy_timed_trait;
use crate::sim::navy_role_grants::tick_granted_navy_timed_traits;
use crate::sim::world_army::refresh_army_status_skill_bonuses;
use aoww_world::shared_reads::MAX_TIMED_TRAIT_DUE_HOUR as MAX_DUE_HOUR;
use aoww_world::shared_reads::timed_trait_carrier;
pub(crate) use aoww_world::shared_reads::{timed_unit_leader_trait_active, timed_unit_leader_traits_valid};
pub use aoww_world::state::timed_leader_traits::TimedUnitLeaderTrait;

/// Native `add_timed_unit_leader_trait`. Repeating the same trait refreshes the
/// deadline instead of stacking a second row.
pub(crate) fn add_timed_unit_leader_trait(w: &mut World, character: u32, name: &str, days: u32, hour: u64) -> bool {
    if has_granted_navy_role(w, character) {
        return add_granted_navy_timed_trait(w, character, name, days, hour);
    }
    if name.is_empty() || !timed_trait_carrier(w, character) {
        return false;
    }
    let due_hour = hour.saturating_add(days as u64 * 24).min(MAX_DUE_HOUR);
    w.people.timed_unit_leader_traits.retain(|r| !(r.character == character && r.name == name));
    w.people.timed_unit_leader_traits.push(TimedUnitLeaderTrait { character, name: name.to_owned(), due_hour });
    sort_timed_unit_leader_traits(w);
    if w.st.border_war_traits.traits.get(name).is_some_and(|t| t.personal_modifiers.contains_key("skill_bonus_factor")) {
        refresh_army_status_skill_bonuses(w);
    }
    true
}

pub(crate) fn remove_timed_unit_leader_trait(w: &mut World, character: u32, name: &str) -> bool {
    if has_granted_navy_role(w, character) {
        return remove_granted_navy_timed_trait(w, character, name);
    }
    let before = w.people.timed_unit_leader_traits.len();
    w.people.timed_unit_leader_traits.retain(|r| !(r.character == character && r.name == name));
    let removed = w.people.timed_unit_leader_traits.len() != before;
    if removed && w.st.border_war_traits.traits.get(name).is_some_and(|t| t.personal_modifiers.contains_key("skill_bonus_factor")) {
        refresh_army_status_skill_bonuses(w);
    }
    removed
}

fn sort_timed_unit_leader_traits(w: &mut World) {
    w.people.timed_unit_leader_traits.sort_by(|a, b| (a.character, &a.name).cmp(&(b.character, &b.name)));
}

/// Sorted, one row per (character, trait), and only live unit-leader roles.
pub(crate) fn normalize_timed_unit_leader_traits(w: &mut World) {
    sort_timed_unit_leader_traits(w);
    w.people.timed_unit_leader_traits.dedup_by(|a, b| a.character == b.character && a.name == b.name);
    reconcile_timed_unit_leader_traits(w);
}

/// A retired, killed or removed character keeps no timed trait.
pub(crate) fn reconcile_timed_unit_leader_traits(w: &mut World) {
    let live: Vec<bool> = w.people.timed_unit_leader_traits.iter().map(|r| timed_trait_carrier(w, r.character)).collect();
    let mut rows = std::mem::take(&mut w.people.timed_unit_leader_traits);
    let mut keep = live.into_iter();
    rows.retain(|_| keep.next() == Some(true));
    w.people.timed_unit_leader_traits = rows;
}

pub(crate) fn next_timed_unit_leader_trait_expiry(w: &World, after: u64) -> Option<u64> {
    w.people
        .timed_unit_leader_traits
        .iter()
        .filter(|r| r.due_hour > after)
        .map(|r| r.due_hour)
        .chain(next_granted_navy_timed_trait_hour(w, after))
        .min()
}

pub(crate) fn has_due_timed_unit_leader_trait(w: &World, hour: u64) -> bool {
    w.people.timed_unit_leader_traits.iter().any(|r| r.due_hour <= hour)
        || w.naval.navy_role_grant_timers.iter().any(|r| r.due_hour <= hour)
}

pub(crate) fn tick_timed_unit_leader_traits(w: &mut World, hour: u64) {
    let status_changed = w.people.timed_unit_leader_traits.iter().any(|r| {
        r.due_hour <= hour
            && w.st.border_war_traits.traits.get(&r.name).is_some_and(|t| t.personal_modifiers.contains_key("skill_bonus_factor"))
    });
    tick_granted_navy_timed_traits(w, hour);
    w.people.timed_unit_leader_traits.retain(|r| r.due_hour > hour);
    reconcile_timed_unit_leader_traits(w);
    if status_changed {
        refresh_army_status_skill_bonuses(w);
    }
}

/// Timed unit-leader traits, after the rest of the leader state.
pub(crate) fn state_timed_unit_leader_traits(w: &mut World, b: &mut Bin) {
    #[cfg(any(test, feature = "test-support"))]
    let start = b.schema_position();
    b.vec(&mut w.people.timed_unit_leader_traits);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(start, "timed unit leader traits");
    if !b.is_err() && !timed_unit_leader_traits_valid(w) {
        b.fail("invalid timed unit leader traits");
    }
}
