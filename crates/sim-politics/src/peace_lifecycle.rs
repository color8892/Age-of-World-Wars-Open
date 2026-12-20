//! Native bilateral white peace, checked truce clocks and conference callbacks.
use super::{BTreeSet, World};
use crate::occupation::return_control;
use crate::peace::limited::end_limited_peace_pairs;
use crate::{CommandError, PoliticsHost};
use aoww_types::CountryId;
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    static TRANSITIONS:RefCell<BTreeSet<(usize,u8,u16,u16)>>=const {RefCell::new(BTreeSet::new())};
    static WORLD_IDENTITIES:RefCell<BTreeMap<usize,usize>>=const {RefCell::new(BTreeMap::new())};
}
fn identity(world: &World) -> usize {
    let address = world as *const World as usize;
    WORLD_IDENTITIES.with(|aliases| aliases.borrow().get(&address).copied().unwrap_or(address))
}
/// A transactional clone retains its source's lifecycle recursion identity.
/// Otherwise A -> B -> A callbacks could evade guards by allocating a clone.
pub(super) struct CloneIdentity {
    address: usize,
    previous: Option<usize>,
}
impl CloneIdentity {
    pub(super) fn new(source: &World, copy: &World) -> Self {
        let address = copy as *const World as usize;
        let root = identity(source);
        let previous = WORLD_IDENTITIES.with(|aliases| aliases.borrow_mut().insert(address, root));
        Self { address, previous }
    }
}
impl Drop for CloneIdentity {
    fn drop(&mut self) {
        WORLD_IDENTITIES.with(|aliases| {
            let mut aliases = aliases.borrow_mut();
            if let Some(previous) = self.previous {
                aliases.insert(self.address, previous);
            } else {
                aliases.remove(&self.address);
            }
        });
    }
}
/// Callbacks can recursively request the same transition. Only its outer
/// invocation owns the lifecycle; unrelated countries/worlds remain independent.
pub struct Transition((usize, u8, u16, u16));
impl Transition {
    pub fn enter(world: &World, kind: u8, a: u16, b: u16) -> Option<Self> {
        let key = (identity(world), kind, a.min(b), a.max(b));
        if TRANSITIONS.with(|active| active.borrow_mut().insert(key)) { Some(Self(key)) } else { None }
    }
}
impl Drop for Transition {
    fn drop(&mut self) {
        TRANSITIONS.with(|active| {
            active.borrow_mut().remove(&self.0);
        });
    }
}

pub fn white_peace_deadline(w: &World) -> Result<u32, CommandError> {
    let days =
        u32::try_from(w.st.defines.truce_period_days).map_err(|_| CommandError::Invalid("negative native base truce duration".into()))?;
    w.day.checked_add(days).ok_or_else(|| CommandError::Invalid("white-peace truce date exhausted".into()))
}
pub fn make_white_peace(w: &mut World, host: &dyn PoliticsHost, a: u16, b: u16) -> Result<bool, String> {
    if a == b || (a as usize) >= w.st.n_countries || (b as usize) >= w.st.n_countries {
        return Err("white peace requires two distinct country identities".into());
    }
    if !w.wars.at_war(a, b) {
        return Ok(false);
    }
    let until = white_peace_deadline(w).map_err(|e| e.to_string())?;
    let Some(_transition) = Transition::enter(w, 0, a, b) else { return Ok(false) };
    fire_peace_conference_action(w, host, "on_before_peace_conference_start", &[a], &[b]);
    // An earlier callback may have resolved the relation itself.
    if !w.wars.at_war(a, b) {
        return Ok(false);
    }
    fire_peace_conference_action(w, host, "on_peaceconference_started", &[a], &[b]);
    end_limited_peace_pairs(w, &[(a.min(b), a.max(b))]);
    add_truce(w, a, b, until);
    return_control(w, host);
    fire_peace_conference_action(w, host, "on_peaceconference_ended", &[a], &[b]);
    Ok(true)
}
/// Keep the established finite scalar coercion (nonnegative whole-day
/// truncation), but reject nonfinite/out-of-range dates before replacement.
/// Native sub-day and negative-input semantics remain unverified.
pub fn set_script_truce(w: &mut World, a: u16, b: u16, days: f64) -> Result<(), String> {
    if (a as usize) >= w.st.n_countries || (b as usize) >= w.st.n_countries || !days.is_finite() {
        return Err("invalid script truce identity or duration".into());
    }
    if a == b {
        return Ok(());
    }
    let days = days.max(0.0);
    if days > u32::MAX as f64 {
        return Err("script truce duration out of range".into());
    }
    let until = w.day.checked_add(aoww_types::cast::f64_to_u32(days)).ok_or("script truce date exhausted")?;
    // An explicit script truce replaces the pair's clock, shorter or longer.
    let pair = (a.min(b), a.max(b));
    w.diplomacy.truces.retain(|&(x, y, _, _)| (x, y) != pair);
    add_truce(w, pair.0, pair.1, until);
    Ok(())
}
/// Engine rule (docs/country.md#truce-nap-clocks): one row per pair. A new
/// truce keeps the later end; the start day follows the kept row.
pub fn add_truce(w: &mut World, a: u16, b: u16, until: u32) {
    if a == b {
        return;
    }
    let pair = (a.min(b), a.max(b));
    match w.diplomacy.truces.binary_search_by_key(&pair, |r| (r.0, r.1)) {
        Ok(i) => {
            if let Some(row) = w.diplomacy.truces.get_mut(i)
                && row.2 < until
            {
                *row = (pair.0, pair.1, until, w.day);
            }
        }
        Err(i) => w.diplomacy.truces.insert(i, (pair.0, pair.1, until, w.day)),
    }
}
/// The active truce between `a` and `b` as (until, start).
pub fn truce_between(w: &World, a: u16, b: u16) -> Option<(u32, u32)> {
    let pair = (a.min(b), a.max(b));
    w.diplomacy
        .truces
        .binary_search_by_key(&pair, |r| (r.0, r.1))
        .ok()
        .and_then(|i| w.diplomacy.truces.get(i).copied())
        .filter(|r| r.2 > w.day)
        .map(|r| (r.2, r.3))
}
pub fn has_truce(w: &World, a: u16, b: u16) -> bool {
    truce_between(w, a, b).is_some()
}
pub fn truce_break_cost(w: &World, joiner: u16, enemy: u16) -> Option<i32> {
    let (until, start) = truce_between(w, joiner, enemy)?;
    let total = until.saturating_sub(start).max(1) as f64;
    let left = until.saturating_sub(w.day) as f64;
    Some(aoww_types::cast::f64_to_i32((w.st.defines.truce_break_cost_pp as f64 * 100.0 * (left / total).min(1.0)).ceil()))
}
/// Engine rule for every call-to-arms join: a truce with `enemy` is broken
/// by paying its cost (refused when `joiner` cannot pay); joining a war on
/// an unbreakable non-aggression partner costs `JOINING_NAP_WAR_PENALTY`
/// of war support and ends the pact. True when `joiner` may join.
pub fn settle_war_join(w: &mut World, host: &dyn PoliticsHost, joiner: u16, enemy: u16) -> bool {
    if let Some(cost) = truce_break_cost(w, joiner, enemy) {
        let Some(pp) = w.politics.political_power.get_mut(joiner as usize) else {
            return false;
        };
        if *pp < cost {
            return false;
        }
        *pp -= cost;
        let pair = (joiner.min(enemy), joiner.max(enemy));
        w.diplomacy.truces.retain(|r| (r.0, r.1) != pair);
    }
    if aoww_world::inspection::non_aggression_until(w, joiner, enemy).is_some() {
        if matches!(
            crate::non_aggression::can_break_non_aggression(w, host, joiner, enemy),
            Err(crate::non_aggression::NapBreakRefusal::Unbreakable { .. })
        ) && let Some(ws) = w.politics.war_support.get_mut(joiner as usize)
        {
            *ws = aoww_types::cast::f64_to_i32((*ws as f64 * (1.0 - w.st.defines.joining_nap_war_penalty as f64)).round());
        }
        crate::non_aggression::dissolve_non_aggression(w, joiner, enemy);
    }
    true
}

/// The native documentation specifies every winner/loser pair. Capture
/// identities before callbacks so their mutations cannot shift iteration.
pub fn fire_peace_conference_action(w: &mut World, host: &dyn PoliticsHost, name: &str, winners: &[u16], losers: &[u16]) {
    let winners: BTreeSet<_> = winners.iter().copied().filter(|&c| (c as usize) < w.st.n_countries).collect();
    let losers: BTreeSet<_> = losers.iter().copied().filter(|&c| (c as usize) < w.st.n_countries).collect();
    for winner in winners {
        for &loser in &losers {
            if winner != loser {
                host.fire_on_action(w, name, CountryId(winner), loser);
            }
        }
    }
}
