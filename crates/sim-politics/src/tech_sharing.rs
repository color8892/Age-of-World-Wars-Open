//! Technology sharing groups at runtime: which countries belong to which group, the bonus changes
//! scripts make, and the research bonus a country gets when it starts a technology. See
//! docs/country.md#technology-sharing.
//!
//! The game files give the groups (`common/technology_sharing`), the start memberships (history
//! `add_to_tech_sharing_group`), the cap (`NTechnology.MAX_TECH_SHARING_BONUS`) and the subject
//! penalty (`research_sharing_per_country_bonus_factor` of the autonomy tiers). How the parts combine
//! is not documented by the game; the rules below are the wiki's description ("a research speed
//! bonus for each other country in the group that has already unlocked that technology, up to
//! 50%", fixed when research starts) with the remaining choices marked as engine approximations in
//! the domain document.
use super::{Bin, PoliticsHost, World};
use aoww_types::CountryId;
use std::collections::BTreeSet;

pub use aoww_data::technology_sharing_groups::{TechSharingData, TechSharingGroup};

/// `add_to_tech_sharing_group`. False for a group the data does not define (the caller reports
/// it); joining a group twice changes nothing.
pub fn join_tech_sharing_group(w: &mut World, c: u16, id: &str) -> bool {
    if w.st.tech_sharing.get(id).is_none() {
        return false;
    }
    let Some(groups) = w.statecraft.tech_sharing.tech_sharing_groups.get_mut(c as usize) else { return false };
    groups.insert(id.to_owned());
    true
}

/// `remove_from_tech_sharing_group`. False for an undefined group; leaving a group the
/// country is not in changes nothing. Bonus changes made by `modify_tech_sharing_bonus` stay
/// with the country and apply again if it rejoins.
pub fn leave_tech_sharing_group(w: &mut World, c: u16, id: &str) -> bool {
    if w.st.tech_sharing.get(id).is_none() {
        return false;
    }
    let Some(groups) = w.statecraft.tech_sharing.tech_sharing_groups.get_mut(c as usize) else { return false };
    groups.remove(id);
    true
}

/// `modify_tech_sharing_bonus = { id = G bonus = X }`: adds X to this country's per-country
/// share in G (shown in game as a signed bonus attributed to group G). Membership is not required.
pub fn modify_tech_sharing_bonus(w: &mut World, c: u16, id: &str, bonus: f64) -> bool {
    if !bonus.is_finite() || w.st.tech_sharing.get(id).is_none() {
        return false;
    }
    let Some(changes) = w.statecraft.tech_sharing.tech_sharing_changes.get_mut(c as usize) else { return false };
    let value = changes.entry(id.to_owned()).or_insert(0.0);
    *value += bonus;
    if *value == 0.0 {
        changes.remove(id);
    }
    true
}

/// `is_in_tech_sharing_group`.
pub fn in_tech_sharing_group(w: &World, c: u16, id: &str) -> bool {
    w.statecraft.tech_sharing.tech_sharing_groups.get(c as usize).is_some_and(|groups| groups.contains(id))
}

/// The groups `c` belongs to, ordered by id.
#[cfg(any(test, feature = "test-support"))]
pub fn tech_sharing_groups_of(w: &World, c: u16) -> Vec<&str> {
    w.statecraft.tech_sharing.tech_sharing_groups.get(c as usize).map_or_else(Vec::new, |g| g.iter().map(String::as_str).collect())
}

/// The research bonus (0.2 = +20%) technology sharing gives `c` on `tech` right now.
pub fn tech_sharing_bonus(w: &World, host: &dyn PoliticsHost, c: u16, tech: u16) -> f64 {
    let ci = c as usize;
    let Some(groups) = w.statecraft.tech_sharing.tech_sharing_groups.get(ci) else { return 0.0 };
    let Some(t) = w.st.tech.get(tech) else { return 0.0 };
    let mods = w.countries.country_mods.get(ci).copied().unwrap_or_default();
    let tier = w
        .diplomacy
        .subjects
        .overlord
        .get(ci)
        .copied()
        .flatten()
        .and_then(|_| {
            let id = w.diplomacy.subjects.autonomy_state.get(ci)?;
            w.st.autonomy_states.iter().find(|tier| &tier.id == id).map(|tier| tier.research_sharing_factor)
        })
        .unwrap_or(0.0);
    let factor = (1.0 + mods.research_sharing_factor as f64 + tier).max(0.0);
    let changes = w.statecraft.tech_sharing.tech_sharing_changes.get(ci);
    let mut total = host.supportive_tech_sharing(w, CountryId(c), tech) * factor;
    for id in groups {
        let Some(group) = w.st.tech_sharing.get(id) else { continue };
        let Some(base) = group.bonus else { continue };
        if !group.categories.is_empty() && !group.categories.iter().any(|cat| cat == &t.folder || t.categories.contains(cat)) {
            continue;
        }
        let sharers = (0..w.st.n_countries)
            .filter(|&o| {
                o != ci
                    && w.alive.get(o).copied().unwrap_or(false)
                    && w.research.researched.get(o).and_then(|r| r.get(tech as usize)).copied().unwrap_or(false)
                    && w.statecraft.tech_sharing.tech_sharing_groups.get(o).is_some_and(|g| g.contains(id))
            })
            .count();
        if sharers == 0 {
            continue;
        }
        if let Some(available) = &group.available
            && !available.items.is_empty()
            && host.script_trigger(w, available, CountryId(c)) != Some(true)
        {
            continue;
        }
        let change = changes.and_then(|m| m.get(id)).copied().unwrap_or(0.0);
        let share = ((base + change + mods.research_sharing_bonus as f64) * factor).max(0.0);
        total += share * sharers as f64;
    }
    total.clamp(0.0, w.st.defines.max_tech_sharing_bonus as f64)
}

/// The memberships and bonus changes.
pub fn state_tech_sharing(w: &mut World, b: &mut Bin) {
    let tech_sharing = &w.st.tech_sharing;
    w.statecraft.tech_sharing.state(b, w.st.n_countries, |id| tech_sharing.get(id).is_some());
}

/// The start-date memberships, keeping only groups the data defines.
pub fn tech_sharing_start(w: &World) -> Vec<BTreeSet<String>> {
    let mut start = vec![BTreeSet::new(); w.st.n_countries];
    for (groups, history) in start.iter_mut().zip(w.st.history_tech_sharing.iter()) {
        groups.extend(history.iter().filter(|id| w.st.tech_sharing.get(id).is_some()).cloned());
    }
    start
}
