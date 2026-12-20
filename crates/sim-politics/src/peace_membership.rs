//! Deterministic conference families; ancestors are validated before expansion.
use super::{PeaceAction, PeacePending, World};
use crate::PoliticsHost;
use crate::peace::peace_clear_faction;
use aoww_types::CountryId;
use aoww_world::master;
use std::collections::BTreeSet;

pub(super) fn peace_family_root(w: &World, country: CountryId) -> Result<u16, String> {
    let mut current = country;
    let mut seen = BTreeSet::new();
    loop {
        if current.index() >= w.st.n_countries {
            return Err("invalid conference overlord identity".into());
        }
        if !seen.insert(current) {
            return Err("cyclic conference overlordship".into());
        }
        match master(w, current.raw()) {
            Some(parent) => current = CountryId(parent),
            None => return Ok(current.raw()),
        }
    }
}

pub(super) fn peace_family_members(w: &World, seeds: &[u16], whole_family: bool) -> Result<Vec<u16>, String> {
    let mut selected = BTreeSet::new();
    for &seed in seeds {
        let root = peace_family_root(w, CountryId(seed))?;
        selected.insert(if whole_family { root } else { seed });
    }
    loop {
        let mut added = false;
        for country in 0..aoww_types::cast::to_u16(w.st.n_countries) {
            if !selected.contains(&country) && master(w, country).is_some_and(|m| selected.contains(&m)) {
                peace_family_root(w, CountryId(country))?;
                selected.insert(country);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    Ok(selected.into_iter().filter(|&c| w.alive.get(c as usize) == Some(&true)).collect())
}

pub(super) fn peace_is_descendant(w: &World, country: CountryId, ancestor: u16) -> bool {
    let mut current = country;
    let mut seen = BTreeSet::new();
    while current.index() < w.st.n_countries && seen.insert(current) {
        let Some(parent) = master(w, current.raw()) else {
            return false;
        };
        if parent == ancestor {
            return true;
        }
        current = CountryId(parent);
    }
    false
}

/// Check the complete set of settled national dispositions before any
/// territory is transferred. Diplomacy may have changed since bidding.
pub(super) fn peace_treaty_dispositions_valid(w: &World, host: &dyn PoliticsHost, pending: &PeacePending) -> Result<(), String> {
    let mut masters = w.diplomacy.subjects.overlord.clone();
    for bid in pending.bids.iter().filter(|bid| bid.settled && bid.action != PeaceAction::Take) {
        let (subject, master) = (bid.recipient as usize, bid.bidder as usize);
        if subject >= masters.len() || master >= masters.len() || subject == master {
            return Err("invalid treaty subject identity".into());
        }
        let tier = if bid.action == PeaceAction::Puppet { "autonomy_puppet" } else { "autonomy_free" };
        if host.autonomy_rank(w, tier).is_none() {
            return Err("treaty autonomy tier is unavailable".into());
        }
        if let Some(slot) = masters.get_mut(subject) {
            *slot = if bid.action == PeaceAction::Puppet { Some(bid.bidder) } else { None };
        }
    }
    for bid in pending.bids.iter().filter(|bid| bid.settled) {
        for country in [bid.recipient, bid.bidder] {
            let mut seen = BTreeSet::new();
            let mut current = country;
            loop {
                if current as usize >= masters.len() {
                    return Err("invalid treaty overlord identity".into());
                }
                if !seen.insert(current) {
                    return Err("treaty would create cyclic overlordship".into());
                }
                match masters.get(current as usize).copied().flatten() {
                    Some(parent) => current = parent,
                    None => break,
                }
            }
        }
    }
    Ok(())
}

/// Annexing a master does not give its untouched subjects to the annexer.
/// Keep their nearest surviving ancestor, otherwise grant independence.
pub(super) fn peace_reconcile_annexed_families(w: &mut World, host: &dyn PoliticsHost, losers: &[u16]) {
    let dead: BTreeSet<_> = losers.iter().copied().filter(|&c| w.alive.get(c as usize) == Some(&false)).collect();
    if dead.is_empty() {
        return;
    }
    let original = w.diplomacy.subjects.overlord.clone();
    for country in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if w.alive.get(country as usize) != Some(&true)
            || !original.get(country as usize).copied().flatten().is_some_and(|m| dead.contains(&m))
        {
            continue;
        }
        let mut current = original.get(country as usize).copied().flatten();
        let mut seen = BTreeSet::from([country]);
        let mut retained = None;
        while let Some(master) = current {
            if master as usize >= w.st.n_countries || !seen.insert(master) {
                break;
            }
            if w.alive.get(master as usize) == Some(&true) {
                retained = Some(master);
                break;
            }
            current = original.get(master as usize).copied().flatten();
        }
        if let Some(slot) = w.diplomacy.subjects.overlord.get_mut(country as usize) {
            *slot = retained;
        }
        if retained.is_none() {
            if let Some(slot) = w.diplomacy.subjects.autonomy_state.get_mut(country as usize) {
                *slot = "autonomy_free".into();
            }
            if let Some(slot) = w.diplomacy.subjects.autonomy_freedom.get_mut(country as usize) {
                *slot = 10_000;
            }
            if let Some(slot) = w.diplomacy.subjects.autonomy_freedom_remainder.get_mut(country as usize) {
                *slot = 0;
            }
        }
    }
    for country in dead {
        peace_clear_faction(w, host, CountryId(country));
    }
}
