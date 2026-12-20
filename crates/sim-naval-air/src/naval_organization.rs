//! Explicit parent fleets above existing physical task-force FleetIds (v192).
//! Ordinary named-ship attack/defence consumes explicit parent admirals; no guessed theater scope.
use crate::{Bin, NavalAirHost};
use aoww_navy::naval_ship_runtime::FleetId;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeSet;
use std::fmt;

pub use aoww_navy::naval_organization::{NavalOrganization, NavalParentFleet, valid_parent_fleet_name as valid_name};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavalOrganizationError {
    Invalid(&'static str),
    Forbidden(&'static str),
    NotFound(String),
}

impl fmt::Display for NavalOrganizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) | Self::Forbidden(msg) => f.write_str(msg),
            Self::NotFound(msg) => f.write_str(msg),
        }
    }
}

pub fn naval_parent_fleets(w: &World, owner: CountryId) -> Vec<&NavalParentFleet> {
    w.naval.organization.parent_fleets(owner.raw())
}

pub fn naval_taskforce_parent(w: &World, taskforce: u32) -> Option<u32> {
    w.naval.organization.taskforce_parent(taskforce)
}

pub fn naval_parent_hierarchy_known(w: &World, owner: CountryId) -> bool {
    (owner.index()) < w.st.n_countries
        && w.naval.organization.observed.contains(&owner.raw())
        && w.naval
            .fleet_registry
            .fleets
            .iter()
            .filter(|f| f.owner == owner)
            .all(|f| w.naval.organization.parents.iter().any(|p| p.owner == owner && p.taskforces.binary_search(&f.id).is_ok()))
}

pub fn naval_parent_admiral_candidates(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> Vec<u32> {
    w.people
        .character_data
        .characters
        .iter()
        .enumerate()
        .filter_map(|(i, ch)| {
            let i = u32::try_from(i).ok()?;
            (parent_admiral_owned(w, owner, i)
                && ch.navy_leader.as_ref()?.visible.as_ref().is_none_or(|s| host.script_trigger(w, s, owner) == Some(true)))
            .then_some(i)
        })
        .collect()
}

pub fn check_create_parent_fleet(w: &World, owner: CountryId, name: &str, taskforces: &[u32]) -> Result<(), NavalOrganizationError> {
    parent_children_check(w, owner, taskforces)?;
    if !valid_name(name) {
        return Err(NavalOrganizationError::Invalid("nonempty parent-fleet name required (max 256 bytes, no controls)"));
    }
    w.naval.organization.next_id.checked_add(1).ok_or(NavalOrganizationError::Invalid("parent-fleet IDs exhausted"))?;
    Ok(())
}

pub fn create_parent_fleet(w: &mut World, owner: CountryId, name: &str, taskforces: &[u32]) -> Result<u32, NavalOrganizationError> {
    check_create_parent_fleet(w, owner, name, taskforces)?;
    let ids = parent_children_check(w, owner, taskforces)?;
    let mut state = w.naval.organization.clone();
    let id = state.next_id;
    state.next_id = state.next_id.checked_add(1).ok_or(NavalOrganizationError::Invalid("parent-fleet IDs exhausted"))?;
    state.parents.push(NavalParentFleet { id, owner: owner.raw(), name: name.into(), admiral: None, taskforces: Vec::new() });
    state.move_children(id, &ids);
    parent_observe_complete(w, &mut state, owner);
    parent_commit(w, state)?;
    Ok(id)
}

pub fn check_rename_parent_fleet(w: &World, owner: CountryId, parent: u32, name: &str) -> Result<(), NavalOrganizationError> {
    parent_owned(w, owner, parent)?;
    if !valid_name(name) {
        return Err(NavalOrganizationError::Invalid("nonempty parent-fleet name required (max 256 bytes, no controls)"));
    }
    Ok(())
}

pub fn check_reassign_parent_fleet(w: &World, owner: CountryId, parent: u32, taskforces: &[u32]) -> Result<(), NavalOrganizationError> {
    parent_owned(w, owner, parent)?;
    parent_children_check(w, owner, taskforces)?;
    Ok(())
}

pub fn check_set_parent_fleet_admiral(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    parent: u32,
    admiral: Option<u32>,
) -> Result<(), NavalOrganizationError> {
    parent_owned(w, owner, parent)?;
    if admiral.is_some_and(|ch| !naval_parent_admiral_candidates(w, host, owner).contains(&ch)) {
        return Err(NavalOrganizationError::Forbidden("current recruited visible own admiral required"));
    }
    Ok(())
}

pub fn set_parent_fleet_admiral(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    parent: u32,
    admiral: Option<u32>,
) -> Result<(), NavalOrganizationError> {
    check_set_parent_fleet_admiral(w, host, owner, parent, admiral)?;
    let mut state = w.naval.organization.clone();
    state.set_admiral(parent, admiral).map_err(NavalOrganizationError::NotFound)?;
    // FactionTheater is an independent scope. Native UI does not establish
    // its equivalence to Naval HQ/Supreme Commander; no cross-role cleanup.
    parent_commit(w, state)
}

pub fn check_remove_parent_fleet(w: &World, owner: CountryId, parent: u32) -> Result<(), NavalOrganizationError> {
    if !parent_owned(w, owner, parent)?.taskforces.is_empty() {
        return Err(NavalOrganizationError::Forbidden("reassign child task forces before removing a parent fleet"));
    }
    Ok(())
}

pub fn rename_parent_fleet(w: &mut World, owner: CountryId, parent: u32, name: &str) -> Result<(), NavalOrganizationError> {
    check_rename_parent_fleet(w, owner, parent, name)?;
    w.naval.organization.rename_parent(parent, name).map_err(NavalOrganizationError::NotFound)
}

pub fn reassign_parent_fleet(w: &mut World, owner: CountryId, parent: u32, taskforces: &[u32]) -> Result<(), NavalOrganizationError> {
    check_reassign_parent_fleet(w, owner, parent, taskforces)?;
    let ids = parent_children_check(w, owner, taskforces)?;
    let mut state = w.naval.organization.clone();
    state.move_children(parent, &ids);
    parent_observe_complete(w, &mut state, owner);
    parent_commit(w, state)
}

pub fn remove_parent_fleet(w: &mut World, owner: CountryId, parent: u32) -> Result<(), NavalOrganizationError> {
    check_remove_parent_fleet(w, owner, parent)?;
    w.naval.organization.parents.retain(|p| p.id != parent);
    Ok(())
}

pub fn parent_admiral_owned(w: &World, owner: CountryId, admiral: u32) -> bool {
    let Some(ch) = w.people.character_data.characters.get(admiral as usize) else {
        return false;
    };
    w.alive.get(owner.index()) == Some(&true)
        && ch.navy_leader.is_some()
        && w.people.character_data.by_id.get(&ch.id) == Some(&admiral)
        && w.people.characters.get(owner.index()).is_some_and(|set| set.contains(&ch.id))
        && !w.people.characters.iter().enumerate().any(|(c, set)| c != owner.index() && set.contains(&ch.id))
}

fn parent_rows_valid(world: &World, state: &NavalOrganization) -> bool {
    let mut children = BTreeSet::new();
    let mut admirals = BTreeSet::new();
    state.next_id > 0
        && state.parents.windows(2).all(|w| matches!(w, [a, b] if a.id < b.id))
        && state.observed.iter().all(|&c| (c as usize) < world.st.n_countries)
        && state.parents.iter().all(|p| {
            p.id > 0
                && p.id < state.next_id
                && (p.owner as usize) < world.st.n_countries
                && world.alive.get(p.owner as usize) == Some(&true)
                && valid_name(&p.name)
                && p.taskforces.windows(2).all(|w| matches!(w, [a, b] if a < b))
                && p.taskforces
                    .iter()
                    .all(|&id| children.insert(id) && world.naval.fleet_registry.fleets.iter().any(|f| f.id == id && f.owner == p.owner))
                && p.admiral.is_none_or(|ch| admirals.insert(ch) && parent_admiral_owned(world, CountryId(p.owner), ch))
        })
}

pub fn naval_organization_valid(w: &World) -> bool {
    parent_rows_valid(w, &w.naval.organization)
}

fn parent_owner_check(w: &World, owner: CountryId) -> Result<(), NavalOrganizationError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(NavalOrganizationError::Forbidden("living parent-fleet owner required"));
    }
    if !naval_organization_valid(w) {
        return Err(NavalOrganizationError::Invalid("invalid parent-fleet organization"));
    }
    Ok(())
}

fn parent_children_check(world: &World, owner: CountryId, taskforces: &[u32]) -> Result<Vec<u32>, NavalOrganizationError> {
    parent_owner_check(world, owner)?;
    if taskforces.is_empty() {
        return Err(NavalOrganizationError::Invalid("select at least one existing task force"));
    }
    let mut ids = taskforces.to_vec();
    ids.sort_unstable();
    if ids.windows(2).any(|w| matches!(w, [a, b] if a == b))
        || ids.iter().any(|&id| !world.naval.fleet_registry.fleets.iter().any(|f| f.id == id && f.owner == owner))
    {
        return Err(NavalOrganizationError::Invalid("unique owned physical task-force IDs required"));
    }
    Ok(ids)
}

fn parent_owned(w: &World, owner: CountryId, parent: u32) -> Result<&NavalParentFleet, NavalOrganizationError> {
    parent_owner_check(w, owner)?;
    w.naval
        .organization
        .parents
        .iter()
        .find(|p| p.id == parent && p.owner == owner)
        .ok_or_else(|| NavalOrganizationError::NotFound("owned parent fleet missing".into()))
}

fn parent_commit(w: &mut World, state: NavalOrganization) -> Result<(), NavalOrganizationError> {
    if !parent_rows_valid(w, &state) {
        return Err(NavalOrganizationError::Invalid("invalid resulting parent-fleet organization"));
    }
    w.naval.organization = state;
    Ok(())
}

fn parent_observe_complete(w: &World, state: &mut NavalOrganization, owner: CountryId) {
    if w.naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == owner)
        .all(|f| state.parents.iter().any(|p| p.owner == owner && p.taskforces.binary_search(&f.id).is_ok()))
    {
        state.observed.insert(owner.raw());
    }
}

/// Immediate mutation-boundary cleanup, never called by a writer/query.
pub fn reconcile_naval_organization(w: &mut World) {
    w.naval.fleet_aggression.retain(|id, p| {
        w.alive.get(p.owner as usize) == Some(&true)
            && w.naval.fleets.contains_key(id)
            && w.naval.fleet_registry.fleets.iter().any(|f| f.id == *id && f.owner == p.owner)
    });
    let mut state = w.naval.organization.clone();
    let mut became_empty = BTreeSet::new();
    for p in &mut state.parents {
        let had_children = !p.taskforces.is_empty();
        p.taskforces.retain(|&id| w.naval.fleet_registry.fleets.iter().any(|f| f.id == id && f.owner == p.owner));
        if had_children && p.taskforces.is_empty() {
            became_empty.insert(p.id);
        }
        if p.admiral.is_some_and(|ch| !parent_admiral_owned(w, CountryId(p.owner), ch)) {
            p.admiral = None;
        }
    }
    state.parents.retain(|p| w.alive.get(p.owner as usize) == Some(&true) && !became_empty.contains(&p.id));
    state.observed.retain(|&owner| w.alive.get(owner as usize) == Some(&true));
    w.naval.organization = state;
}

pub fn clear_naval_organization_country(w: &mut World, owner: CountryId) {
    w.naval.fleet_aggression.retain(|_, p| p.owner != owner);
    w.naval.organization.parents.retain(|p| p.owner != owner);
    w.naval.organization.observed.remove(&owner.raw());
    reconcile_naval_organization(w);
}

/// Called exactly once from fresh native initialization, using the actual
/// OOB report's explicit parent->runtime TF links and the new World mirror.
/// It is deliberately NEVER called by old-save reconstruction.
pub fn observe_native_parent_fleets(w: &mut World, owner: CountryId, groups: &[(String, Vec<FleetId>)]) -> Result<(), String> {
    parent_owner_check(w, owner).map_err(|e| e.to_string())?;
    if !naval_parent_fleets(w, owner).is_empty() {
        return Err("native parents already observed".into());
    }
    let mut state = w.naval.organization.clone();
    let mut complete = true;
    for (name, runtime_ids) in groups {
        // Empty-name loose-ship wrappers are parser compatibility state,
        // not observed native organizational identities.
        if !valid_name(name) {
            complete = false;
            continue;
        }
        let mut taskforces = Vec::new();
        for runtime in runtime_ids {
            if let Some((&id, _)) = w.naval.fleets.iter().find(|(_, r)| *r == runtime) {
                taskforces.push(id);
            } else {
                complete = false;
            }
        }
        taskforces.sort_unstable();
        taskforces.dedup();
        if taskforces.is_empty() {
            complete = false;
            continue;
        }
        let id = state.next_id;
        state.next_id = state.next_id.checked_add(1).ok_or("parent-fleet IDs exhausted")?;
        state.parents.push(NavalParentFleet { id, owner: owner.raw(), name: name.clone(), admiral: None, taskforces });
    }
    if complete {
        parent_observe_complete(w, &mut state, owner);
    }
    parent_commit(w, state).map_err(|error| error.to_string())
}

pub fn validate_and_apply_naval_organization(w: &mut World, b: &mut Bin, state: NavalOrganization) {
    if b.is_err() {
        return;
    }
    if !parent_rows_valid(w, &state) {
        b.fail("invalid parent-fleet ownership, links, admiral or IDs");
        return;
    }
    if !b.writing() {
        w.naval.organization = state;
    }
}
