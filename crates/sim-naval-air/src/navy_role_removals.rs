//! CANDIDATE v191: generic removal of an unambiguous currently navy-only office.
//! Native WUW Germany / BFTB Turkey explicitly use remove_unit_leader_role=yes
//! on navy-only characters. Dual-role priority and automatic restoration remain unknown.
//! Retaining dormant permanent data is an engine consistency policy, not a native reset formula.
use crate::NavalAirHost;
use crate::naval_organization::reconcile_naval_organization;
use crate::navy_character_traits::navy_character_traits_valid;
use crate::navy_leader_progress::navy_leader_progress_valid;
use crate::navy_leader_recruit::generated_navy_leaders_valid;
use crate::navy_role_grants::{navy_role_grant_timers_valid, navy_role_grants_valid};
use crate::world_view::split_leaders;
use aoww_data::characters::Leader;
pub use aoww_world::state::navy_role_removals::NavyRoleRemoval;
use aoww_world::{Bin, World};
use std::sync::Arc;

fn explicit_role(skill: u8, stats: [u8; 4], traits: &[String]) -> Leader {
    Leader {
        rank: "navy_leader".into(),
        skill,
        attack_skill: stats[0],
        defense_skill: stats[1],
        planning_skill: stats[2],
        logistics_skill: stats[3],
        traits: traits.to_vec(),
        visible: None,
    }
}
/// Immutable / persisted base source, independent of the destination's old
/// removal ledger and of whether its current navy office has been removed.
fn navy_removal_source_role(w: &World, character: u32) -> Option<Leader> {
    let c = w.people.character_data.characters.get(character as usize)?;
    if w.people.character_data.by_id.get(&c.id) != Some(&character) {
        return None;
    }
    if let Some(row) = w.naval.navy_role_grants.iter().find(|r| r.character == character && r.id == c.id) {
        return Some(explicit_role(row.skill, row.stats, &row.traits));
    }
    if let Some(row) = w.naval.generated_navy_leaders.iter().find(|r| r.id == c.id) {
        if (character as usize) < w.st.character_data.characters.len() {
            return None;
        }
        return Some(explicit_role(row.skill, row.stats, &row.traits));
    }
    w.st.character_data.characters.get(character as usize).filter(|base| base.id == c.id)?.navy_leader.clone()
}

pub fn navy_role_removed(w: &World, character: u32) -> bool {
    w.naval
        .navy_role_removals
        .binary_search_by_key(&character, |r| r.character)
        .ok()
        .and_then(|i| w.naval.navy_role_removals.get(i))
        .is_some_and(|row| w.people.character_data.characters.get(character as usize).is_some_and(|c| c.id == row.id))
}

/// For dormant progress/trait validation only. Public navy getters still
/// require a live office; callers must never expose this as active stats.
pub fn removed_navy_source_role(w: &World, character: u32) -> Option<Leader> {
    if !navy_role_removed(w, character) {
        return None;
    }
    navy_removal_source_role(w, character)
}

fn navy_removal_rows_valid(world: &World, rows: &[NavyRoleRemoval]) -> bool {
    rows.windows(2).all(|w| matches!(w, [a, b] if a.character < b.character))
        && rows.iter().all(|r| {
            !r.id.is_empty()
                && world.people.character_data.by_id.get(&r.id) == Some(&r.character)
                && world.people.character_data.characters.get(r.character as usize).is_some_and(|c| c.id == r.id && c.leader.is_none())
                && navy_removal_source_role(world, r.character).is_some()
        })
}

pub fn navy_role_removals_valid(w: &World) -> bool {
    navy_removal_rows_valid(w, &w.naval.navy_role_removals)
        && w.naval.navy_role_removals.iter().all(|r| {
            w.people.character_data.characters.get(r.character as usize).is_some_and(|c| c.navy_leader.is_none())
                && w.people.timed_unit_leader_traits.iter().all(|t| t.character != r.character)
                && w.naval.navy_role_grant_timers.iter().all(|t| t.character != r.character)
                && w.diplomacy.factions.theaters.iter().all(|t| t.commander != r.character)
        })
}

/// Actual generic-effect dispatcher calls this only for NavySome/ArmyNone.
/// No implicit removal of an army office and no character retirement.
pub fn remove_only_navy_role(w: &mut World, host: &dyn NavalAirHost, character: u32) -> bool {
    if !navy_role_removals_valid(w)
        || !generated_navy_leaders_valid(w)
        || !navy_role_grants_valid(w)
        || !navy_leader_progress_valid(w)
        || !navy_character_traits_valid(w)
        || !navy_role_grant_timers_valid(w)
        || !aoww_world::shared_reads::timed_unit_leader_traits_valid(w)
        || !host.faction_theaters_valid(w)
    {
        return false;
    }
    let Some(c) = w.people.character_data.characters.get(character as usize) else {
        return false;
    };
    if c.leader.is_some() || c.navy_leader.is_none() || navy_role_removed(w, character) || navy_removal_source_role(w, character).is_none()
    {
        return false;
    }
    let row = NavyRoleRemoval { character, id: c.id.clone() };
    let at = match w.naval.navy_role_removals.binary_search_by_key(&character, |r| r.character) {
        Ok(_) => return false,
        Err(i) => i,
    };
    let (m, _) = split_leaders(w);
    if let Some(ch) = Arc::make_mut(&mut m.people.character_data).characters.get_mut(character as usize) {
        ch.navy_leader = None;
    }
    m.naval.navy_role_removals.insert(at, row);
    // Office-dependent data reconciles now, never on a later save writer.
    m.people.timed_unit_leader_traits.retain(|t| t.character != character);
    m.naval.navy_role_grant_timers.retain(|t| t.character != character);
    m.factions.theaters.retain(|t| t.commander != character);
    reconcile_naval_organization(w);
    // IDs, recruitment, other offices, legacy IDs, permanent traits and
    // signed navy/army progress intentionally remain as dormant history.
    true
}

/// Reset only: after a grant descriptor is actually erased, drop a marker
/// with no remaining base office source. Static/generated markers remain
/// historical removals, like existing Army role0, so load/recruit cannot
/// resurrect an admiral merely by rebuilding the immutable catalog.
pub fn reconcile_navy_removal_after_source_reset(w: &mut World, character: u32) {
    if navy_removal_source_role(w, character).is_none() {
        w.naval.navy_role_removals.retain(|r| r.character != character);
    }
}

/// Read after generated order + naval role grants + their timers + Army
/// roles, before forces and complete-state validators. Does not read old
/// destination removal state while validating source rows.
pub fn state_navy_role_removals(w: &mut World, b: &mut Bin) {
    let mut rows = if b.writing() { w.naval.navy_role_removals.clone() } else { Vec::new() };
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut rows);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "removed navy-only offices");
    if b.is_err() {
        return;
    }
    if !navy_removal_rows_valid(w, &rows) {
        b.fail("invalid removed naval office identities");
        return;
    }
    if b.writing() {
        if !navy_role_removals_valid(w) {
            b.fail("invalid removed naval office references");
        }
        return;
    }
    // The source typed timers were already read. A broken file must not
    // silently discard one; runtime removal is responsible for cleanup.
    if rows.iter().any(|r| w.naval.navy_role_grant_timers.iter().any(|t| t.character == r.character)) {
        b.fail("removed naval office retains a typed timer");
        return;
    }
    let mut data = (*w.people.character_data).clone();
    for row in &rows {
        if let Some(ch) = data.characters.get_mut(row.character as usize) {
            ch.navy_leader = None;
        }
    }
    let (m, _) = split_leaders(w);
    m.people.character_data = Arc::new(data);
    m.naval.navy_role_removals = rows;
}
