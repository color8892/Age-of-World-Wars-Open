//! Technology research eligibility, lock reasons, and bonus preview.
//!
//! Provides a unified eligibility check for scripts (`can_research`), player commands,
//! CLI pre-validation, AI research selection, and the tech tree GUI.

use super::{CountryId, PoliticsHost, ResearchBonus, World, date_of};
use crate::special_projects::basic_research_bonus;
use crate::tech_sharing::tech_sharing_bonus;

pub use aoww_types::outcomes::ResearchEligibility;

/// Rebuild the six serialized derived totals from researched membership.
/// Fixed catalog order keeps startup, script grants, natural research and
/// restored saves independent of the order in which technologies arrived.
pub fn refresh_technology_aggregates(w: &mut World, country: CountryId) {
    let c = country.index();
    let Some(row) = w.research.researched.get(c) else {
        return;
    };
    let bonuses = w.st.tech.researched_bonuses(row);
    if let Some(slot) = w.research.tech_research_speed.get_mut(c) {
        *slot = bonuses.research_speed;
    }
    if let Some(slot) = w.research.tech_factory_output.get_mut(c) {
        *slot = bonuses.factory_output;
    }
    if let Some(slot) = w.research.tech_civ_speed.get_mut(c) {
        *slot = bonuses.civ_speed;
    }
    if let Some(slot) = w.research.tech_soft_attack.get_mut(c) {
        *slot = bonuses.soft_attack;
    }
    if let Some(slot) = w.research.tech_hard_attack.get_mut(c) {
        *slot = bonuses.hard_attack;
    }
    if let Some(slot) = w.research.tech_defense.get_mut(c) {
        *slot = bonuses.defense;
    }
}

/// Publish all modeled consumers of a changed researched row before the
/// next effect, research selection, production step or battle reads them.
pub fn refresh_technology_effects(w: &mut World, host: &dyn PoliticsHost, country: CountryId) {
    if country.index() >= w.research.researched.len() {
        return;
    }
    refresh_technology_aggregates(w, country);
    host.refresh_country_mods_of(w, country.raw());
    host.activate_equipment_designs(w, country);
    host.activate_pending_naval_history(w, country);
    host.refresh_template_combat_of(w, country.raw());
    host.refresh_line_costs_of(w, country);
}

/// Evaluates whether `country` is eligible to research `tech`.
///
/// Root scope for the `allow` script defaults to `country`.
pub fn research_eligibility(w: &World, host: &dyn PoliticsHost, country: CountryId, tech: u16) -> ResearchEligibility {
    research_eligibility_in_scope(w, host, country.raw(), country, tech)
}

/// Evaluates research eligibility preserving caller's `root` scope.
///
/// Used by script trigger `can_research` to preserve the event or decision ROOT scope
/// while testing the country specified in the trigger scope.
pub fn research_eligibility_in_scope(w: &World, host: &dyn PoliticsHost, root: u16, country: CountryId, tech: u16) -> ResearchEligibility {
    let c = country.index();
    let Some(researched) = w.research.researched.get(c) else {
        return ResearchEligibility::Invalid;
    };
    let Some(t) = w.st.tech.get(tech) else {
        return ResearchEligibility::Invalid;
    };

    // 1. Structural check: already researched
    if researched.get(tech as usize).copied().unwrap_or(false) {
        return ResearchEligibility::AlreadyResearched;
    }

    // 2. Structural check: XOR blocked
    if t.xor.iter().any(|&x| researched.get(x as usize).copied().unwrap_or(false)) {
        return ResearchEligibility::XorBlocked;
    }

    // 3. Structural check: prerequisites missing
    if !t.prerequisites.is_empty() && !t.prerequisites.iter().all(|&p| researched.get(p as usize).copied().unwrap_or(false)) {
        return ResearchEligibility::PrerequisiteMissing;
    }

    // 4. Dynamic check: allow script
    match &t.allow {
        None => ResearchEligibility::Allowed,
        Some(allow) if allow.items.is_empty() => ResearchEligibility::Allowed,
        Some(allow) => match host.eval_tech_allow(w, allow, root, country) {
            Some(true) => ResearchEligibility::Allowed,
            Some(false) => ResearchEligibility::AllowDenied,
            None => ResearchEligibility::AllowUnknown,
        },
    }
}

/// Applies a research bonus rate to `days`, returning the reduced days.
/// A 100% research bonus doubles speed, so required days halve.
pub fn apply_research_bonus_days(days: u32, bonus: f64) -> u32 {
    aoww_types::cast::f64_to_u32(((days as f64) / (1.0 + bonus.max(0.0))).ceil().max(1.0))
}

/// Pure preview of the days required for `country` to research `tech`.
/// Returns `None` if the technology is not currently eligible (`Allowed`).
/// Does NOT mutate bonus uses, current research, tech_manual, or checksum.
pub fn preview_research_days(w: &World, host: &dyn PoliticsHost, country: CountryId, tech: u16) -> Option<u32> {
    preview_research_days_with_mio(w, host, country, tech, None)
}

/// Returns a short description of the bonus starting `tech` now would get (e.g. "+100%"): the
/// matching limited-use bonus plus technology sharing; licensed speed is listed separately.
pub fn preview_research_bonus_desc(w: &World, host: &dyn PoliticsHost, country: CountryId, tech: u16) -> Option<String> {
    let c = country.index();
    let limited = matching_research_bonus(w, c, tech).map(|(_, b)| b.bonus);
    let sharing = tech_sharing_bonus(w, host, country.raw(), tech);
    let license = host.license_research_bonus(w, country, tech);
    if limited.is_none() && sharing <= 0.0 && license <= 0.0 {
        return None;
    }
    let reward = (limited.is_some() || sharing > 0.0).then(|| format!("+{:.0}%", (limited.unwrap_or(0.0) + sharing) * 100.0));
    let license = (license > 0.0).then(|| format!("license +{:.0}% speed", license * 100.0));
    Some(reward.into_iter().chain(license).collect::<Vec<_>>().join("; "))
}

/// Finds the index and reference of the first matching research bonus for `tech`.
/// Preserves list order: the first matching ID, category, or generic bonus wins.
pub fn matching_research_bonus(w: &World, c: usize, tech: u16) -> Option<(usize, &ResearchBonus)> {
    let t = w.st.tech.get(tech)?;
    let bonuses = w.research.research_bonuses.get(c)?;
    let i = bonuses.iter().position(|b| {
        b.technologies.iter().any(|id| id == &t.id)
            || b.categories.iter().any(|cat| cat == &t.folder || t.categories.contains(cat))
            || (b.technologies.is_empty() && b.categories.is_empty())
    })?;
    Some((i, bonuses.get(i)?))
}

/// Pure research preview using an explicitly selected domestic design team.
pub fn preview_research_days_with_mio(w: &World, host: &dyn PoliticsHost, country: CountryId, tech: u16, mio: Option<u32>) -> Option<u32> {
    if research_eligibility(w, host, country, tech) != ResearchEligibility::Allowed {
        return None;
    }
    let c = country.index();
    let speed = research_base_speed_bonus(w, host, country, tech)
        + match mio {
            Some(m) if host.mio_can_research(w, country, tech, m) => host.mio_research_bonus(w, m),
            Some(_) => return None,
            None => 0.0,
        };
    let days = w.st.tech.research_days(tech, aoww_types::cast::to_i32(date_of(w.day).0), speed);
    let bonus = matching_research_bonus(w, c, tech).map(|(_, b)| b.bonus).unwrap_or(0.0);
    Some(apply_research_bonus_days(days, bonus + tech_sharing_bonus(w, host, country.raw(), tech)))
}

/// Country research speed and licensed-equipment speed, shared by player and AI starts.
pub fn research_base_speed_bonus(w: &World, host: &dyn PoliticsHost, country: CountryId, tech: u16) -> f32 {
    let c = country.index();
    w.research.tech_research_speed.get(c).copied().unwrap_or(0.0)
        + w.countries.country_mods.get(c).map_or(0.0, |m| m.research_speed)
        + host.license_research_bonus(w, country, tech)
        + basic_research_bonus(w, country.raw(), tech)
}
