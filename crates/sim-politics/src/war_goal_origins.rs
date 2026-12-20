//! Direct declaration provenance, separate from the symmetric war relation.
//! Older saves and coalition entry do not establish a native war-goal type.
use super::{Bin, World};
use crate::wargoals::wargoal_generator_states_valid;
use aoww_types::CountryId;

pub use aoww_world::state::war_goal_origins::{WarGoalOrigin, WarGoalSelection};

pub fn has_war_with_wargoal_origin(w: &World, owner: CountryId, target: u16, kind: Option<&str>) -> Option<bool> {
    if owner.index() >= w.st.n_countries || target as usize >= w.st.n_countries || !w.wars.fits(w.st.n_countries) {
        return None;
    }
    if owner == target {
        return Some(false);
    }
    if !w.wars.at_war(owner.raw(), target) {
        return Some(false);
    }
    let i = match w.war.war_goal_origins.binary_search_by_key(&(owner, target), |row| (CountryId(row.owner), row.target)) {
        Ok(i) => i,
        Err(_) => {
            return if w.wars.knows_isolated_defender(owner, CountryId(target))
                && w.war.war_goal_origins.iter().any(|r| r.owner == target && r.target == owner && !r.untyped && !r.kinds.is_empty())
            {
                Some(false)
            } else {
                None
            };
        }
    };
    let row = w.war.war_goal_origins.get(i)?;
    match kind {
        None => Some(true),
        Some(kind) if row.kinds.binary_search_by(|saved| saved.as_str().cmp(kind)).is_ok() => Some(true),
        Some(_) if row.untyped => None,
        Some(_) => Some(false),
    }
}

pub fn record_war_goal_origin_with_selections(
    w: &mut World,
    owner: CountryId,
    target: u16,
    mut kinds: Vec<String>,
    untyped: bool,
    selections: Vec<WarGoalSelection>,
) -> Result<(), String> {
    if !war_goal_origins_valid(w)
        || owner == target
        || owner.index() >= w.st.n_countries
        || target as usize >= w.st.n_countries
        || !w.wars.at_war(owner.raw(), target)
        || kinds.iter().any(String::is_empty)
        || (kinds.is_empty() && !untyped)
        || selections.windows(2).any(|pair| matches!(pair, [a, b] if a.kind >= b.kind))
        || selections.iter().any(|s| !s.shape_valid() || !kinds.contains(&s.kind) || !wargoal_generator_states_valid(w, &s.states))
    {
        return Err("invalid direct war-goal origin".into());
    }
    kinds.sort();
    kinds.dedup();
    // Newly supplied evidence changes what is known about this war. A
    // former isolated-direction observation cannot survive a merged cause.
    w.wars.clear_isolated_defender_pair(owner.raw(), target);
    match w.war.war_goal_origins.binary_search_by_key(&(owner, target), |row| (CountryId(row.owner), row.target)) {
        Ok(i) => {
            if let Some(row) = w.war.war_goal_origins.get_mut(i) {
                row.kinds.extend(kinds);
                row.kinds.sort();
                row.kinds.dedup();
                row.untyped |= untyped;
                for selection in selections {
                    if let Err(i) = row.selections.binary_search_by(|s| s.kind.cmp(&selection.kind)) {
                        row.selections.insert(i, selection);
                    }
                }
            }
        }
        Err(i) => w.war.war_goal_origins.insert(i, WarGoalOrigin { owner: owner.raw(), target, kinds, untyped, selections }),
    }
    Ok(())
}

pub fn prune_war_goal_origins(w: &mut World) {
    if !w.wars.fits(w.st.n_countries) {
        return;
    }
    w.war.war_goal_origins.retain(|row| {
        (row.owner as usize) < w.st.n_countries && (row.target as usize) < w.st.n_countries && w.wars.at_war(row.owner, row.target)
    });
}

pub fn clear_war_goal_origins_of(w: &mut World, country: CountryId) {
    w.war.war_goal_origins.retain(|row| row.owner != country && row.target != country);
    let observed: Vec<_> = w.wars.isolated_defenders().iter().copied().filter(|&(a, b)| a == country || b == country).collect();
    for (a, b) in observed {
        w.wars.clear_isolated_defender_pair(a, b);
    }
}

fn war_goal_origin_rows_valid(w: &World, rows: &[WarGoalOrigin]) -> bool {
    w.wars.fits(w.st.n_countries)
        && rows.windows(2).all(|pair| matches!(pair, [a, b] if (a.owner, a.target) < (b.owner, b.target)))
        && rows.iter().all(|row| {
            row.shape_valid()
                && (row.owner as usize) < w.st.n_countries
                && (row.target as usize) < w.st.n_countries
                && w.wars.at_war(row.owner, row.target)
                && row.selections.iter().all(|s| wargoal_generator_states_valid(w, &s.states))
        })
        && w.wars.isolated_defenders().iter().all(|&(defender, attacker)| {
            w.wars.knows_isolated_defender(CountryId(defender), CountryId(attacker))
                && rows.iter().any(|r| r.owner == attacker && r.target == defender && !r.untyped && !r.kinds.is_empty())
                && !rows.iter().any(|r| r.owner == defender && r.target == attacker)
        })
}

pub fn war_goal_origins_valid(w: &World) -> bool {
    war_goal_origin_rows_valid(w, &w.war.war_goal_origins)
}

/// Called only after a real direct declaration established this relation.
/// Repeated declarations merge explicit evidence; they never erase an
/// earlier unknown source. Modular native type IDs need no catalog entry.
#[cfg(any(test, feature = "test-support"))]
pub fn record_war_goal_origin(w: &mut World, owner: CountryId, target: u16, kinds: Vec<String>, untyped: bool) -> Result<(), String> {
    record_war_goal_origin_with_selections(w, owner, target, kinds, untyped, Vec::new())
}

/// Supplied states of this directed war cause, not a peace permission list.
#[cfg(any(test, feature = "test-support"))]
pub fn war_goal_origin_generator<'a>(w: &'a World, owner: CountryId, target: u16, kind: &str) -> Option<&'a [u32]> {
    if owner.index() >= w.st.n_countries
        || target as usize >= w.st.n_countries
        || !w.wars.fits(w.st.n_countries)
        || !w.wars.at_war(owner.raw(), target)
    {
        return None;
    }
    let i = w.war.war_goal_origins.binary_search_by_key(&(owner, target), |r| (CountryId(r.owner), r.target)).ok()?;
    let row = &w.war.war_goal_origins[i];
    let i = row.selections.binary_search_by(|s| s.kind.as_str().cmp(kind)).ok()?;
    Some(&row.selections[i].states)
}

pub fn state_war_goal_origins(w: &mut World, b: &mut Bin) {
    if b.is_err() {
        return;
    }
    let mut staged = w.war.war_goal_origins.clone();
    b.vec(&mut staged);
    if !b.is_err() && !war_goal_origin_rows_valid(w, &staged) {
        b.fail("invalid active war-goal origins");
    }
    if !b.writing() && !b.is_err() {
        w.war.war_goal_origins = staged;
    }
}
