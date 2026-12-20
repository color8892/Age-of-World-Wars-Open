//! The special forces limit (C1).
//!
//! `NMilitary.SPECIAL_FORCES_CAP_BASE` (0.05) and `SPECIAL_FORCES_CAP_MIN` (24): a
//! country may field at most max(24, 5% of its non-special-forces battalions)
//! special forces battalions (units with `special_forces = yes`). The game's wiki
//! adds that divisions cannot be trained, changed or given another template if
//! that would exceed the cap. Counted here: every battalion and support company
//! of the country's living divisions and of its training queue, each sub-unit
//! once. Native capacity, minimum and flat modifiers are separate channels.
//! Their max/flat composition is documented in docs/land.md as an estimate.

use super::{DivisionTemplate, World};
use aoww_types::CountryId;

/// The special forces battalions of `owner` and its other battalions,
/// divisions and training queue together.
pub fn special_forces_use(w: &World, owner: CountryId) -> (u32, u32) {
    let c = owner.index();
    let mut total = (0u32, 0u32);
    let mut add = |index: u8, times: u32| {
        if let Some(t) = w.training_state.templates.get(c).and_then(|ts| ts.get(index as usize)) {
            let (sf, other) = special_forces_weighted_split(w, owner, t);
            total.0 = total.0.saturating_add(sf.saturating_mul(times));
            total.1 = total.1.saturating_add(other.saturating_mul(times));
        }
    };
    for d in w.divisions.iter().filter(|d| d.owner == owner && d.strength > 0) {
        add(d.template_id, 1);
    }
    for t in w.training_state.training.get(c).into_iter().flatten() {
        add(t.template_id, 1);
    }
    total
}

/// The most special forces battalions a country with `other` ordinary battalions may field.
pub fn special_forces_cap(w: &World, other: u32) -> u32 {
    let d = &w.st.defines;
    let share = aoww_types::cast::f64_to_u32((other as f64 * d.special_forces_cap_base as f64).floor());
    share.max(aoww_types::cast::f32_to_u32(d.special_forces_cap_min.max(0.0)))
}

/// Country capacity multiplier, minimum and final flat battalion allowance.
/// Defines describe the first two channels; max then flat is an engine
/// composition estimate rather than a recovered closed-source formula.
pub fn special_forces_cap_for(w: &World, owner: CountryId, other: u32) -> u32 {
    let d = &w.st.defines;
    let m = w.countries.country_mods.get(owner.index()).copied().unwrap_or_default();
    let share = other as f64 * d.special_forces_cap_base.max(0.0) as f64 * (1.0 + m.special_forces_cap as f64).max(0.0);
    let minimum = (d.special_forces_cap_min as f64 + m.special_forces_min as f64).max(0.0);
    aoww_types::cast::f64_to_u32((share.max(minimum) + m.special_forces_cap_flat as f64).floor().clamp(0.0, u32::MAX as f64))
}

/// Whether changing the country's battalions by (`sf`, `other`) keeps it within the cap, or at
/// least does not add special forces to a country already over it.
pub fn special_forces_change_allowed(w: &World, owner: CountryId, sf: i64, other: i64) -> bool {
    if sf <= 0 {
        return true;
    }
    let (now_sf, now_other) = special_forces_use(w, owner);
    let after_sf = aoww_types::cast::to_u32((now_sf as i64 + sf).max(0));
    let after_other = aoww_types::cast::to_u32((now_other as i64 + other).max(0));
    after_sf <= special_forces_cap_for(w, owner, after_other)
}

/// Like `DivisionTemplate::special_forces_split`, but a marine, paratrooper, mountaineer or ranger
/// battalion counts `1 + ..._special_forces_contribution_factor` of the country (never below zero).
pub fn special_forces_weighted_split(w: &World, owner: CountryId, template: &DivisionTemplate) -> (u32, u32) {
    let m = w.countries.country_mods.get(owner.index()).copied().unwrap_or_default();
    let units = &w.st.unit_data;
    let (mut sf, mut other) = (0.0f64, 0u32);
    for (name, n) in template.sub_units() {
        match units.get(name) {
            Some(u) if u.special_forces => {
                let factor = if name.contains("marine") {
                    m.marines_sf_contribution
                } else if name.contains("paratrooper") {
                    m.paratroopers_sf_contribution
                } else if name.contains("mountain") {
                    m.mountaineers_sf_contribution
                } else if name.contains("ranger") {
                    m.rangers_sf_contribution
                } else {
                    0.0
                };
                sf += n as f64 * (1.0 + f64::from(factor)).max(0.0);
            }
            _ => other += n,
        }
    }
    (aoww_types::cast::f64_to_u32(sf.round()), other)
}
