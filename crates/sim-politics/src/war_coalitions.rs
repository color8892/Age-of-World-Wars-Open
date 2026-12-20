//! Observed war-side membership, separate from the undirected relation graph.
//! Independent declarations never merge merely because they share a country.
use super::{Bin, World};
use aoww_types::CountryId;

pub use aoww_world::state::peace::WarCoalitions;

/// Must run before publishing a relation or paying call-to-arms costs.
pub fn check_war_coalition_relation(w: &World, attacker: CountryId, defender: CountryId, parent: Option<(u16, u16)>) -> Result<(), String> {
    check_coalition_relation(w, attacker, defender, parent, false)
}

/// Called for a newly created relation before on_actions, or to explicitly
/// observe a selected raw pair as its own independent conflict (parent None).
pub fn record_war_coalition_relation(
    w: &mut World,
    attacker: CountryId,
    defender: CountryId,
    parent: Option<(u16, u16)>,
) -> Result<(), String> {
    if (attacker.index()) >= w.st.n_countries || (defender.index()) >= w.st.n_countries || !w.wars.at_war(attacker.raw(), defender.raw()) {
        return Err("war coalition relation has not been published".into());
    }
    check_coalition_relation(w, attacker, defender, parent, true)?;
    let mut rows = prepared_war_coalitions(w)?;
    if let Some((caller, enemy)) = parent {
        let i = match rows.index(caller, enemy) {
            Some(i) => i,
            None => rows.seed(caller, enemy)?,
        };
        let row = rows.rows.get_mut(i).ok_or("missing war coalition row")?;
        let [side0, side1] = &mut row.sides;
        let target_side = if side0.contains(&caller) { side0 } else { side1 };
        if let Err(pos) = target_side.binary_search(&attacker.raw()) {
            target_side.insert(pos, attacker.raw());
        }
        let pair = (attacker.raw().min(defender.raw()), attacker.raw().max(defender.raw()));
        if let Err(i) = row.pairs.binary_search(&pair) {
            row.pairs.insert(i, pair);
        }
    } else if rows.index(attacker.raw(), defender.raw()).is_none() {
        rows.seed(attacker.raw(), defender.raw())?;
    }
    debug_assert!(rows.shape_valid(w.st.n_countries));
    w.war.war_coalitions = rows;
    Ok(())
}

pub fn prune_war_coalitions(w: &mut World) {
    w.war.war_coalitions.prune(&w.wars);
}

pub fn war_coalition_pair_identity(w: &World, a: u16, b: u16) -> Result<Option<u64>, String> {
    let rows = prepared_war_coalitions(w)?;
    Ok(rows.index(a, b).and_then(|i| rows.rows.get(i)).map(|r| r.id))
}

pub fn state_war_coalitions(w: &mut World, b: &mut Bin) {
    let mut rows = if b.writing() {
        match prepared_war_coalitions(w) {
            Ok(rows) => rows,
            Err(e) => {
                b.fail(&e);
                return;
            }
        }
    } else {
        WarCoalitions::default()
    };
    b.num(&mut rows.next_id);
    b.vec(&mut rows.rows);
    if !b.is_err() && (!rows.shape_valid(w.st.n_countries) || rows.rows.iter().flat_map(|r| &r.pairs).any(|&(a, c)| !w.wars.at_war(a, c))) {
        b.fail("invalid observed war coalition state");
    }
    if !b.writing() && !b.is_err() {
        w.war.war_coalitions = rows;
    }
}

pub fn peace_coalition_contexts_valid(w: &World) -> bool {
    w.war.peace_pending.iter().all(|p| p.limited_contexts.iter().all(|&(_, _, id)| id <= w.war.war_coalitions.next_id))
}

fn prepared_war_coalitions(w: &World) -> Result<WarCoalitions, String> {
    if !w.wars.fits(w.st.n_countries) || !w.war.war_coalitions.shape_valid(w.st.n_countries) {
        return Err("invalid observed war coalitions".into());
    }
    let mut result = w.war.war_coalitions.clone();
    result.prune(&w.wars);
    Ok(result)
}

fn check_coalition_relation(
    w: &World,
    attacker: CountryId,
    defender: CountryId,
    parent: Option<(u16, u16)>,
    new_relation: bool,
) -> Result<(), String> {
    let n = w.st.n_countries;
    if attacker == defender || (attacker.index()) >= n || (defender.index()) >= n {
        return Err("invalid war coalition countries".into());
    }
    let rows = prepared_war_coalitions(w)?;
    let Some((caller, enemy)) = parent else {
        if rows.index(attacker.raw(), defender.raw()).is_none() && rows.next_id == u64::MAX {
            return Err("war coalition identity exhausted".into());
        }
        return Ok(());
    };
    if caller == enemy || (caller as usize) >= n || enemy != defender || !w.wars.at_war(caller, enemy) {
        return Err("war coalition join needs an active caller/enemy relation".into());
    }
    let parent_index = rows.index(caller, enemy);
    let existing_index = rows.index(attacker.raw(), defender.raw());
    if existing_index.is_some() && existing_index != parent_index {
        return Err("war pair already belongs to a different conflict".into());
    }
    if !new_relation && existing_index.is_none() && w.wars.at_war(attacker.raw(), defender.raw()) && attacker != caller {
        return Err("an existing unobserved war is an independent conflict".into());
    }
    if let Some(i) = parent_index {
        let row = rows.rows.get(i).ok_or("missing war coalition row")?;
        let [side0, side1] = &row.sides;
        let other_side = if side0.contains(&caller) { side1 } else { side0 };
        if !other_side.contains(&enemy) || other_side.contains(&attacker.raw()) {
            return Err("war coalition joiner belongs to the opposing side".into());
        }
    } else if rows.next_id == u64::MAX {
        return Err("war coalition identity exhausted".into());
    }
    Ok(())
}

/// Missing observations are a single independent bilateral conflict. They
/// never establish a guessed coalition from factions or graph connectivity.
pub fn observed_war_coalition(w: &World, main: u16, opponent: u16) -> Result<([Vec<u16>; 2], Vec<(u16, u16)>), String> {
    if main == opponent || (main as usize) >= w.st.n_countries || (opponent as usize) >= w.st.n_countries || !w.wars.at_war(main, opponent)
    {
        return Err("conference main war is inactive".into());
    }
    let rows = prepared_war_coalitions(w)?;
    let Some(i) = rows.index(main, opponent) else {
        return Ok(([vec![main], vec![opponent]], vec![(main.min(opponent), main.max(opponent))]));
    };
    let row = rows.rows.get(i).ok_or("missing war coalition row")?;
    let [side0, side1] = &row.sides;
    let (caller_side, other_side) = if side0.contains(&main) { (side0, side1) } else { (side1, side0) };
    Ok(([caller_side.clone(), other_side.clone()], row.pairs.clone()))
}
