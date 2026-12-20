//! Influence of the members inside their faction (engine rule). Scripts read it through the
//! `faction_influence_score`, `faction_influence_ratio` and `faction_influence_rank` triggers and change it
//! with `add_faction_influence_score` and `add_faction_influence_ratio`; the country modifiers
//! `faction_influence_contribution_factor`, `faction_influence_war_score_factor` and
//! `faction_influence_industrial_capacity_factor` scale the parts it is made of. See docs/country.md.

use super::{OFFSITE_CIV, OFFSITE_MIL, World};
use crate::world_view::split_country_books;
use aoww_types::CountryId;

/// Influence every member has before anything else counts.
pub const INFLUENCE_BASE: f64 = 10.0;
/// Influence points per airplane a member has (air power projection, scaled by `air_power_projection_factor`).
pub const AIR_PROJECTION_PER_PLANE: f64 = 0.002;
/// Influence points per factory (civilian or military) a member owns.
pub const INFLUENCE_PER_FACTORY: f64 = 0.1;
/// Influence points per point of war score a member earned.
pub const INFLUENCE_PER_WAR_SCORE: f64 = 0.1;

/// Influence of `country` in its faction: `INFLUENCE_BASE`, what scripts added, and the factories and
/// war score it brought, the latter two scaled by its modifiers (never below zero).
pub fn faction_influence_score(w: &World, country: CountryId) -> f64 {
    let c = country.index();
    if w.diplomacy.factions.leader.get(c).copied().flatten().is_none() {
        return 0.0;
    }
    let m = w.countries.country_mods.get(c).copied().unwrap_or_default();
    let factories: i32 = (0..w.st.states.len())
        .filter(|&i| w.state_owner.get(i).copied() == Some(country))
        .map(|i| w.buildings.state_civ.get(i).copied().unwrap_or(0) + w.buildings.state_mil.get(i).copied().unwrap_or(0))
        .sum::<i32>()
        + w.buildings.offsite_buildings.get(c).and_then(|r| r.get(OFFSITE_CIV)).copied().unwrap_or(0)
        + w.buildings.offsite_buildings.get(c).and_then(|r| r.get(OFFSITE_MIL)).copied().unwrap_or(0);
    let war: f64 = w.war.war_contribution.iter().filter(|r| r.actor == country).map(|r| r.score).sum();
    let planes: f64 = w.air.wings.iter().filter(|w| w.owner == country).map(|w| f64::from(w.count)).sum();
    let projection = planes * AIR_PROJECTION_PER_PLANE * (1.0 + f64::from(m.air_power_projection_factor)).max(0.0);
    let earned = (projection
        + factories as f64 * INFLUENCE_PER_FACTORY * (1.0 + f64::from(m.faction_influence_industrial_capacity_factor)).max(0.0)
        + war * INFLUENCE_PER_WAR_SCORE * (1.0 + f64::from(m.faction_influence_war_score_factor)).max(0.0))
        * (1.0 + f64::from(m.faction_influence_contribution_factor)).max(0.0);
    let added = w.countries.faction_influence_added.get(c).copied().unwrap_or(0) as f64 / 1_000_000.0;
    (INFLUENCE_BASE + added + earned).max(0.0)
}

/// Share of the faction's influence `country` has, 0 without a faction.
pub fn faction_influence_ratio(w: &World, country: CountryId) -> f64 {
    let total: f64 = faction_members_of(w, country).iter().map(|&m| faction_influence_score(w, CountryId(m))).sum();
    if total <= 0.0 { 0.0 } else { faction_influence_score(w, country) / total }
}

/// Rank of `country` by influence in its faction (1 is the highest; ties go to the lower country id); 0 without a faction.
pub fn faction_influence_rank(w: &World, country: CountryId) -> u32 {
    let members = faction_members_of(w, country);
    if members.is_empty() {
        return 0;
    }
    let own = faction_influence_score(w, country);
    1 + aoww_types::cast::to_u32(
        members
            .iter()
            .filter(|&&m| {
                m != country && {
                    let s = faction_influence_score(w, CountryId(m));
                    s > own || (s == own && m < country.raw())
                }
            })
            .count(),
    )
}

/// The countries in the faction of `country`, `country` among them (sorted); empty without a faction.
pub fn faction_members_of(w: &World, country: CountryId) -> Vec<u16> {
    let Some(leader) = w.diplomacy.factions.leader.get(country.index()).copied().flatten() else { return Vec::new() };
    (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&c| {
            w.alive.get(c as usize).copied().unwrap_or(false)
                && w.diplomacy.factions.leader.get(c as usize).copied().flatten() == Some(leader)
        })
        .collect()
}

/// `add_faction_influence_score`: adds influence points to `country` (negative takes them away).
pub fn add_faction_influence_score(w: &mut World, country: CountryId, points: f64) {
    if !points.is_finite() || w.diplomacy.factions.leader.get(country.index()).copied().flatten().is_none() {
        return;
    }
    if let Some(a) = split_country_books(w).0.countries.faction_influence_added.get_mut(country.index()) {
        *a = a.saturating_add(aoww_types::cast::f64_to_i64((points * 1_000_000.0).round()));
    }
}

/// `add_faction_influence_ratio`: adds that share of the influence the whole faction has now.
pub fn add_faction_influence_ratio(w: &mut World, country: CountryId, ratio: f64) {
    let total: f64 = faction_members_of(w, country).iter().map(|&m| faction_influence_score(w, CountryId(m))).sum();
    add_faction_influence_score(w, country, total * ratio);
}
