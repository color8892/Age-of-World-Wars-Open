//! CANDIDATE v189: explicit naval office and presence-aware legacy provenance.
//! Only an explicitly recorded army removal permits the source-backed PRC transition.
//! Missing defaults, implicit replacement and previous positive-ID overwrite remain unsupported.
//! The numeric 0..10 domain follows this engine's Character loader, not native
//! effect-parser verification. No name, identity, portrait or RNG is generated.
use crate::naval_organization::reconcile_naval_organization;
use crate::navy_role_removals::navy_role_removed;
use crate::world_view::split_leaders;
use aoww_script::{Op, Script};
use aoww_types::CountryId;
pub use aoww_world::state::navy_role_grants::{NavyRoleGrant, NavyRoleGrantTimer};
use aoww_world::{Bin, World};
use std::collections::BTreeSet;
use std::sync::Arc;

const MAX_NAVY_ROLE_DUE: u64 = u32::MAX as u64 * 24 + 23;

fn navy_role_grant_rows_valid(world: &World, rows: &[NavyRoleGrant]) -> bool {
    rows.windows(2).all(|w| matches!(w, [a, b] if a.character < b.character))
        && rows.iter().all(|r| {
            world.st.character_data.characters.get(r.character as usize).is_some_and(|base| {
                base.id == r.id
                    && base.leader.is_some() == r.requires_removed_army
                    && base.navy_leader.is_none()
                    && ((r.legacy_id.is_none() && !r.requires_removed_army) || base.legacy_id.is_none())
            }) && world.st.character_data.by_id.get(&r.id) == Some(&r.character)
                && (r.origin as usize) < world.st.n_countries
                && r.skill <= 10
                && r.stats.iter().all(|&s| s <= 10)
                && r.traits.iter().all(|s| !s.is_empty())
                && r.traits.iter().collect::<BTreeSet<_>>().len() == r.traits.len()
        })
}

pub fn navy_role_grants_valid(w: &World) -> bool {
    navy_role_grant_rows_valid(w, &w.naval.navy_role_grants)
        && w.naval.navy_role_grants.iter().all(|r| {
            w.people.character_data.by_id.get(&r.id) == Some(&r.character)
                && w.people.character_data.characters.get(r.character as usize).is_some_and(|c| {
                    c.id == r.id
                        && c.leader.is_none()
                        && (!r.requires_removed_army || w.people.leader_roles.iter().any(|&(ch, role)| ch == r.character && role == 0))
                        && c.legacy_id
                            == r.legacy_id
                                .unwrap_or_else(|| w.st.character_data.characters.get(r.character as usize).and_then(|b| b.legacy_id))
                        && (c.navy_leader.as_ref().is_some_and(|n| r.matches(n))
                            || (c.navy_leader.is_none() && navy_role_removed(w, r.character)))
                })
        })
}

pub fn has_granted_navy_role(w: &World, character: u32) -> bool {
    w.naval.navy_role_grants.binary_search_by_key(&character, |r| r.character).ok().is_some_and(|i| {
        w.people
            .character_data
            .characters
            .get(character as usize)
            .and_then(|c| c.navy_leader.as_ref())
            .is_some_and(|r| w.naval.navy_role_grants.get(i).is_some_and(|g| g.matches(r)))
    })
}

/// Script wrapper resolves character scope and numeric variables first.
/// Explicit `character` is permitted only when it matches this exact target.
pub fn add_explicit_navy_role(w: &mut World, owner: CountryId, character: u32, block: &Script) -> Result<(), String> {
    if !navy_role_grants_valid(w) || !navy_role_grant_timers_valid(w) {
        return Err("invalid existing naval office state".into());
    }
    let c = w.people.character_data.characters.get(character as usize).ok_or("unknown naval office target")?;
    if navy_role_removed(w, character) {
        return Err("restoring a removed navy office is unresolved".into());
    }
    let base =
        w.st.character_data
            .characters
            .get(character as usize)
            .filter(|b| b.id == c.id)
            .ok_or("only existing static character naval grants are supported")?;
    if w.alive.get(owner.index()) != Some(&true)
        || !w.people.characters.get(owner.index()).is_some_and(|r| r.contains(&c.id))
        || w.people.characters.iter().filter(|r| r.contains(&c.id)).count() != 1
    {
        return Err("naval office requires an unambiguous living recruited owner".into());
    }
    if c.leader.is_some() || c.navy_leader.is_some() || base.navy_leader.is_some() {
        return Err("existing or former military office conversion is unresolved".into());
    }
    let requires_removed_army = base.leader.is_some();
    if requires_removed_army && !w.people.leader_roles.iter().any(|&(ch, role)| ch == character && role == 0) {
        return Err("historical army office requires explicit saved removal before naval grant".into());
    }
    let allowed = ["character", "skill", "attack_skill", "defense_skill", "maneuvering_skill", "coordination_skill", "traits", "legacy_id"];
    let mut keys = BTreeSet::new();
    if block.items.iter().any(|i| i.key.as_deref().is_none_or(|k| !allowed.contains(&k) || !keys.insert(k) || i.op != Op::Eq)) {
        return Err("unsupported or duplicate naval office field".into());
    }
    if block.get("character").is_some() && block.get_str("character") != Some(c.id.as_str()) {
        return Err("conflicting explicit naval office target".into());
    }
    let number = |key| -> Result<u8, String> {
        block
            .get(key)
            .and_then(|v| v.as_f64())
            .filter(|n| n.is_finite() && n.fract() == 0.0 && (0.0..=10.0).contains(n))
            .map(aoww_types::cast::f64_to_u8)
            .ok_or_else(|| format!("explicit naval office {key} missing or invalid"))
    };
    let skill = number("skill")?;
    let legacy_id = match block.get("legacy_id") {
        None => None,
        Some(value) => {
            let n = value.as_f64().filter(|n| n.is_finite() && n.fract() == 0.0).ok_or("invalid explicit naval legacy ID")?;
            if n == -1.0 {
                Some(None)
            } else if (0.0..=u32::MAX as f64).contains(&n) {
                Some(Some(aoww_types::cast::f64_to_u32(n)))
            } else {
                return Err("unsupported explicit naval legacy ID".into());
            }
        }
    };
    if legacy_id.is_some() || requires_removed_army {
        if c.legacy_id.is_some() || base.legacy_id.is_some() {
            return Err("previous positive legacy-ID overwrite or army transfer is unresolved".into());
        }
    } else if c.legacy_id != base.legacy_id {
        return Err("unexplained current legacy-ID change cannot be preserved".into());
    }
    let stats = [number("attack_skill")?, number("defense_skill")?, number("maneuvering_skill")?, number("coordination_skill")?];
    let traits = block.get("traits").and_then(|v| v.as_block()).ok_or("explicit naval traits required")?;
    let mut names = BTreeSet::new();
    let traits = traits
        .items
        .iter()
        .map(|i| {
            let name = i.value.as_str().filter(|s| !s.is_empty()).ok_or("invalid naval role trait")?;
            if i.key.is_some() || !names.insert(name) {
                return Err("invalid or duplicate naval role trait");
            }
            Ok(name.to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let row = NavyRoleGrant { character, id: c.id.clone(), origin: owner.raw(), skill, stats, traits, legacy_id, requires_removed_army };
    let Err(at) = w.naval.navy_role_grants.binary_search_by_key(&character, |r| r.character) else {
        return Err("character already has a granted naval role".to_string());
    };
    // All preflight is complete: no recruited roster, identifier or other office changes.
    let effective_legacy = row.legacy_id.unwrap_or(base.legacy_id);
    let (m, _) = split_leaders(w);
    if let Some(ch) = Arc::make_mut(&mut m.people.character_data).characters.get_mut(character as usize) {
        ch.navy_leader = Some(row.role());
        ch.legacy_id = effective_legacy;
    }
    m.naval.navy_role_grants.insert(at, row);
    Ok(())
}

pub fn granted_navy_timed_trait_active(w: &World, character: u32, name: &str, hour: u64) -> bool {
    has_granted_navy_role(w, character)
        && w.naval.navy_role_grant_timers.iter().any(|r| r.character == character && r.name == name && r.due_hour > hour)
}

pub fn add_granted_navy_timed_trait(w: &mut World, character: u32, name: &str, days: u32, hour: u64) -> bool {
    if name.is_empty() || hour > MAX_NAVY_ROLE_DUE || !has_granted_navy_role(w, character) || !navy_role_grant_timers_valid(w) {
        return false;
    }
    let row = NavyRoleGrantTimer { character, name: name.into(), due_hour: hour.saturating_add(days as u64 * 24).min(MAX_NAVY_ROLE_DUE) };
    match w.naval.navy_role_grant_timers.binary_search_by(|r| (r.character, r.name.as_str()).cmp(&(character, name))) {
        Ok(i) => {
            if let Some(slot) = w.naval.navy_role_grant_timers.get_mut(i) {
                *slot = row;
            }
        }
        Err(i) => w.naval.navy_role_grant_timers.insert(i, row),
    }
    true
}

pub fn remove_granted_navy_timed_trait(w: &mut World, character: u32, name: &str) -> bool {
    let before = w.naval.navy_role_grant_timers.len();
    w.naval.navy_role_grant_timers.retain(|r| r.character != character || r.name != name);
    before != w.naval.navy_role_grant_timers.len()
}

pub fn tick_granted_navy_timed_traits(w: &mut World, hour: u64) {
    w.naval.navy_role_grant_timers.retain(|r| r.due_hour > hour);
}

pub fn next_granted_navy_timed_trait_hour(w: &World, after: u64) -> Option<u64> {
    w.naval.navy_role_grant_timers.iter().filter(|r| r.due_hour > after).map(|r| r.due_hour).min()
}

pub fn navy_role_grant_timers_valid(world: &World) -> bool {
    world.naval.navy_role_grant_timers.windows(2).all(|w| matches!(w, [a, b] if (a.character, &a.name) < (b.character, &b.name)))
        && world
            .naval
            .navy_role_grant_timers
            .iter()
            .all(|r| !r.name.is_empty() && r.due_hour <= MAX_NAVY_ROLE_DUE && has_granted_navy_role(world, r.character))
}

/// Mechanical reset only: caller supplies IDs with no surviving recruitment.
/// Retirement/death role semantics are not inferred by this helper.
pub fn clear_navy_role_grants_for_characters(w: &mut World, removed: &BTreeSet<u32>) {
    let keys = w
        .naval
        .navy_role_grants
        .iter()
        .filter(|r| removed.contains(&r.character))
        .map(|r| format!("{}@navy_leader", r.id))
        .collect::<BTreeSet<_>>();
    let (m, read) = split_leaders(w);
    for row in m.naval.navy_role_grants.iter().filter(|r| removed.contains(&r.character)) {
        if let Some(c) = Arc::make_mut(&mut m.people.character_data).characters.get_mut(row.character as usize)
            && c.id == row.id
        {
            c.navy_leader = None;
            c.legacy_id = read.st.character_data.characters.get(row.character as usize).and_then(|b| b.legacy_id);
        }
    }
    m.naval.navy_role_grants.retain(|r| !removed.contains(&r.character));
    m.naval.navy_role_grant_timers.retain(|r| !removed.contains(&r.character));
    m.naval.navy_leader_progress.retain(|r| !removed.contains(&r.character));
    m.people.traits_added.retain(|k, _| !keys.contains(k));
    m.people.traits_removed.retain(|k, _| !keys.contains(k));
    reconcile_naval_organization(w);
}

/// Wire immediately AFTER global generated-character order rebuild.
pub fn state_navy_role_grants(w: &mut World, b: &mut Bin) {
    let mut rows = if b.writing() { w.naval.navy_role_grants.clone() } else { Vec::new() };
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut rows);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "explicit existing-character naval offices");
    if b.is_err() {
        return;
    }
    if !navy_role_grant_rows_valid(w, &rows) {
        b.fail("invalid explicit naval office descriptors");
        return;
    }
    if b.writing() {
        if !navy_role_grants_valid(w) {
            b.fail("invalid live explicit naval offices");
        }
    } else {
        let mut data = (*w.people.character_data).clone();
        // Restore all static navy bases from immutable catalog first, so
        // load cannot depend on a destination world's previous overlay rows.
        for (at, base) in w.st.character_data.characters.iter().enumerate() {
            let Some(c) = data.characters.get_mut(at).filter(|c| c.id == base.id) else {
                b.fail("naval office static identity mismatch");
                return;
            };
            c.navy_leader = base.navy_leader.clone();
            c.legacy_id = base.legacy_id;
        }
        for r in &rows {
            if let Some(ch) = data.characters.get_mut(r.character as usize) {
                ch.navy_leader = Some(r.role());
                ch.legacy_id =
                    r.legacy_id.unwrap_or_else(|| w.st.character_data.characters.get(r.character as usize).and_then(|b| b.legacy_id));
            }
        }
        let (m, _) = split_leaders(w);
        m.people.character_data = Arc::new(data);
        m.naval.navy_role_grants = rows;
    }
}

pub fn state_navy_role_grant_timers(world: &mut World, b: &mut Bin) {
    let mut rows = if b.writing() { world.naval.navy_role_grant_timers.clone() } else { Vec::new() };
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut rows);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "typed added-navy-office timers");
    if b.is_err() {
        return;
    }
    if !rows.windows(2).all(|w| matches!(w, [a, b] if (a.character, &a.name) < (b.character, &b.name)))
        || rows.iter().any(|r| r.name.is_empty() || r.due_hour > MAX_NAVY_ROLE_DUE || !has_granted_navy_role(world, r.character))
    {
        b.fail("invalid typed naval office timers");
        return;
    }
    if !b.writing() {
        world.naval.navy_role_grant_timers = rows;
    }
}
