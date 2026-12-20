//! Explicit admiral script deltas, independent of the land XP/level ledger.
//! Overall level retains the native 0..9 table; Navy subskills use their explicit 0..10 rows.
//! No XP, automatic promotion or untyped historical-ledger migration is inferred.
use crate::navy_role_removals::removed_navy_source_role;
use aoww_data::characters::{NAVY_STAT_MAX, SKILL_MAX};
pub use aoww_world::state::navy_leader_progress::NavyLeaderProgress;
use aoww_world::{Bin, World};

/// Native admiral base plus explicit naval deltas; never land progression.
pub fn navy_leader_level(w: &World, character: u32) -> Option<u8> {
    w.people.character_data.characters.get(character as usize)?.navy_leader.as_ref()?;
    let (base, _) = navy_progress_base(w, character)?;
    let delta = w
        .naval
        .navy_leader_progress
        .binary_search_by_key(&character, |p| p.character)
        .ok()
        .map_or(0, |i| w.naval.navy_leader_progress.get(i).map_or(0, |p| p.skill_delta));
    Some(aoww_types::cast::to_u8((base as i32 + delta as i32).clamp(0, SKILL_MAX as i32)))
}

pub fn navy_leader_stats(w: &World, character: u32) -> Option<[u8; 4]> {
    w.people.character_data.characters.get(character as usize)?.navy_leader.as_ref()?;
    let (_, base) = navy_progress_base(w, character)?;
    let delta = w
        .naval
        .navy_leader_progress
        .binary_search_by_key(&character, |p| p.character)
        .ok()
        .map_or([0; 4], |i| w.naval.navy_leader_progress.get(i).map_or([0; 4], |p| p.stat_delta));
    Some(std::array::from_fn(|i| {
        aoww_types::cast::to_u8(
            (base.get(i).copied().unwrap_or(0) as i32 + delta.get(i).copied().unwrap_or(0) as i32).clamp(0, NAVY_STAT_MAX as i32),
        )
    }))
}

fn navy_progress_base(w: &World, character: u32) -> Option<(u8, [u8; 4])> {
    navy_progress_base_for(w, character, NAVY_STAT_MAX)
}

fn navy_progress_base_for(w: &World, character: u32, stat_cap: u8) -> Option<(u8, [u8; 4])> {
    let role = w
        .people
        .character_data
        .characters
        .get(character as usize)?
        .navy_leader
        .clone()
        .or_else(|| removed_navy_source_role(w, character))?;
    Some((
        role.skill.min(SKILL_MAX),
        [role.attack_skill, role.defense_skill, role.planning_skill, role.logistics_skill].map(|v| v.min(stat_cap)),
    ))
}

fn store_navy_progress(w: &mut World, row: NavyLeaderProgress) {
    match w.naval.navy_leader_progress.binary_search_by_key(&row.character, |p| p.character) {
        Ok(i) => {
            if row.empty() {
                w.naval.navy_leader_progress.remove(i);
            } else if let Some(slot) = w.naval.navy_leader_progress.get_mut(i) {
                *slot = row;
            }
        }
        Err(i) => {
            if !row.empty() {
                w.naval.navy_leader_progress.insert(i, row);
            }
        }
    }
}

/// True only when an actual in-domain value changed. Signed decreases
/// may go below the file's base, but never below zero.
pub fn add_navy_leader_level(w: &mut World, character: u32, delta: i32) -> bool {
    if !navy_leader_progress_valid(w) {
        return false;
    }
    let Some((base, _)) = navy_progress_base(w, character) else {
        return false;
    };
    let Some(current) = navy_leader_level(w, character) else {
        return false;
    };
    let next = aoww_types::cast::to_u8((current as i64 + delta as i64).clamp(0, SKILL_MAX as i64));
    if current == next {
        return false;
    }
    let mut row = w.naval.navy_leader_progress.binary_search_by_key(&character, |p| p.character).ok().map_or_else(
        || NavyLeaderProgress { character, ..Default::default() },
        |i| w.naval.navy_leader_progress.get(i).cloned().unwrap_or_default(),
    );
    row.skill_delta = next as i16 - base as i16;
    store_navy_progress(w, row);
    true
}

pub fn add_navy_leader_skill(w: &mut World, character: u32, stat: usize, delta: i32) -> bool {
    if stat >= 4 || !navy_leader_progress_valid(w) {
        return false;
    }
    let Some((_, base)) = navy_progress_base(w, character) else {
        return false;
    };
    let Some(stats) = navy_leader_stats(w, character) else {
        return false;
    };
    let Some(&current) = stats.get(stat) else {
        return false;
    };
    let next = aoww_types::cast::to_u8((current as i64 + delta as i64).clamp(0, NAVY_STAT_MAX as i64));
    if current == next {
        return false;
    }
    let mut row = w.naval.navy_leader_progress.binary_search_by_key(&character, |p| p.character).ok().map_or_else(
        || NavyLeaderProgress { character, ..Default::default() },
        |i| w.naval.navy_leader_progress.get(i).cloned().unwrap_or_default(),
    );
    if let (Some(sd), Some(&b)) = (row.stat_delta.get_mut(stat), base.get(stat)) {
        *sd = next as i16 - b as i16;
    }
    store_navy_progress(w, row);
    true
}

fn navy_progress_rows_valid(w: &World, rows: &[NavyLeaderProgress]) -> bool {
    navy_progress_rows_valid_for(w, rows, NAVY_STAT_MAX)
}

fn navy_progress_rows_valid_for(w: &World, rows: &[NavyLeaderProgress], stat_cap: u8) -> bool {
    rows.windows(2).all(|p| matches!(p, [a, b] if a.character < b.character))
        && rows.iter().all(|p| {
            let Some((base, stats)) = navy_progress_base_for(w, p.character, stat_cap) else {
                return false;
            };
            !p.empty()
                && (0..=SKILL_MAX as i32).contains(&(base as i32 + p.skill_delta as i32))
                && (0..4).all(|i| {
                    (0..=stat_cap as i32)
                        .contains(&(stats.get(i).copied().unwrap_or(0) as i32 + p.stat_delta.get(i).copied().unwrap_or(0) as i32))
                })
        })
}

pub fn navy_leader_progress_valid(w: &World) -> bool {
    navy_progress_rows_valid(w, &w.naval.navy_leader_progress)
}

pub fn state_navy_leader_progress(w: &mut World, b: &mut Bin) {
    let mut rows = if b.writing() {
        if !navy_leader_progress_valid(w) {
            b.fail("invalid admiral role-specific progress");
            return;
        }
        w.naval.navy_leader_progress.clone()
    } else {
        Vec::new()
    };
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut rows);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "admiral role-specific skill deltas");
    if b.is_err() {
        return;
    }
    if !b.writing() {
        if !navy_progress_rows_valid(w, &rows) {
            b.fail("invalid admiral role-specific progress");
            return;
        }
        w.naval.navy_leader_progress = rows;
    }
}
