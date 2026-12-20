//! Autonomy and diplomatic relationship queries.
use super::{AutonomyChangeError, World};
use crate::script::trigger_with_country_from;
use crate::sim::CountryId;

pub fn is_puppet(w: &World, c: u16) -> bool {
    w.diplomacy.subjects.overlord.get(c as usize).copied().flatten().is_some()
}

/// Check the vanilla conditions and costs for moving a subject one
/// autonomy tier. The script's root scope is the subject; `FROM` is its
/// overlord, and `OVERLORD = { ... }` changes scope in the trigger engine.
pub fn check_subject_autonomy_change(
    w: &World,
    overlord: CountryId,
    subject: CountryId,
    increase: bool,
) -> Result<(String, i32), AutonomyChangeError> {
    let Some(Some(actual_overlord)) = w.diplomacy.subjects.overlord.get(subject.index()) else {
        return Err(AutonomyChangeError::NotSubject);
    };
    if *actual_overlord != overlord.raw()
        || overlord == subject
        || overlord.index() >= w.st.n_countries
        || !w.alive.get(subject.index()).copied().unwrap_or(false)
        || !w.alive.get(overlord.index()).copied().unwrap_or(false)
    {
        return Err(AutonomyChangeError::NotSubject);
    }

    let current_id = w.diplomacy.subjects.autonomy_state.get(subject.index()).ok_or(AutonomyChangeError::NotSubject)?;
    let current = w.st.autonomy_states.iter().find(|level| &level.id == current_id).cloned().ok_or(AutonomyChangeError::NoAdjacentTier)?;
    let current_rank = current.min_freedom_level;
    let next =
        w.st.autonomy_states
            .iter()
            .filter(|level| {
                if increase {
                    level.min_freedom_level > current_rank + f64::EPSILON
                } else {
                    level.min_freedom_level < current_rank - f64::EPSILON
                }
            })
            .min_by(|a, b| {
                if increase {
                    a.min_freedom_level.total_cmp(&b.min_freedom_level).then_with(|| a.id.cmp(&b.id))
                } else {
                    b.min_freedom_level.total_cmp(&a.min_freedom_level).then_with(|| a.id.cmp(&b.id))
                }
            })
            .cloned()
            .ok_or(AutonomyChangeError::NoAdjacentTier)?;

    let condition_ok = |script: Option<&crate::pdx::Script>| {
        let Some(script) = script else { return true };
        trigger_with_country_from(w, script, subject.raw(), overlord.raw()) == Some(true)
    };
    if !condition_ok(next.allowed.as_ref())
        || (increase && !condition_ok(next.can_take_level.as_ref()))
        || (!increase && !condition_ok(current.can_lose_level.as_ref()))
    {
        return Err(AutonomyChangeError::ScriptCondition);
    }

    let tolerance = aoww_types::cast::f64_to_i32(
        (w.st.defines.max_score_diff_to_change_autonomy as f64 * 10_000.0 / w.st.defines.autonomous_total_score.max(1) as f64).round(),
    );
    let freedom = w.diplomacy.subjects.autonomy_freedom.get(subject.index()).copied().unwrap_or(0) as i32;
    let threshold = aoww_types::cast::f64_to_i32((next.min_freedom_level * 10_000.0).round());
    let gap = if increase { threshold.saturating_sub(freedom) } else { freedom.saturating_sub(threshold) };
    if gap > tolerance {
        return Err(AutonomyChangeError::FreedomScore);
    }

    let last_changed = w.diplomacy.subjects.autonomy_level_changed_day.get(subject.index()).copied().unwrap_or(u32::MAX);
    if last_changed != u32::MAX {
        let elapsed = w.day.saturating_sub(last_changed);
        let remaining = w.st.defines.autonomy_level_change_sanctuary.saturating_sub(aoww_types::cast::to_u16(elapsed.min(u16::MAX as u32)));
        if remaining > 0 {
            return Err(AutonomyChangeError::Cooldown(remaining));
        }
    }

    let pp = if next.id == "autonomy_free" {
        w.st.defines.autonomy_level_change_pp_free
    } else {
        aoww_types::cast::f32_to_i32(w.st.defines.autonomy_level_change_pp_cost_base.round())
    }
    .saturating_mul(100);
    let available = w.politics.political_power.get(overlord.index()).copied().unwrap_or(0);
    if available < pp {
        return Err(AutonomyChangeError::PoliticalPower { required: pp, available });
    }
    Ok((next.id.clone(), pp))
}

pub use aoww_world::{is_ally, is_in_faction, is_puppet_of, master, same_faction};

pub(crate) fn autonomy_rank(w: &World, id: &str) -> Option<f64> {
    let id = id.trim().to_ascii_lowercase();
    let id = if id.starts_with("autonomy_") { id } else { format!("autonomy_{id}") };
    w.st.autonomy_states.iter().find(|level| level.id == id).map(|level| level.min_freedom_level)
}

pub(crate) fn is_faction_leader(w: &World, c: u16) -> bool {
    w.diplomacy.factions.leader.get(c as usize).copied().flatten() == Some(c)
}

/// Every day a subject gains `autonomy_gain` points of its own and its overlord's
/// `subjects_autonomy_gain`, scaled like other autonomy gains by its tier's and its own
/// `autonomy_gain_global_factor`. The points go through `add_autonomy_score`, so partial
/// progress is kept in the saved remainder.
pub(crate) fn tick_daily_autonomy(w: &mut World) {
    for c in 0..w.st.n_countries.min(w.countries.country_mods.len()) {
        let Some(master) = w.diplomacy.subjects.overlord.get(c).copied().flatten() else { continue };
        if !w.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let Some(&own) = w.countries.country_mods.get(c) else { continue };
        // At war a subject also gains `autonomy_gain_warscore`, scaled by `1 + autonomy_gain_warscore_factor`.
        let war = if w.wars.any(aoww_types::cast::to_u16(c)) {
            f64::from(own.autonomy_gain_warscore) * (1.0 + f64::from(own.autonomy_gain_warscore_factor)).max(0.0)
        } else {
            0.0
        };
        let points = f64::from(own.autonomy_gain)
            + war
            + w.countries.country_mods.get(master as usize).map_or(0.0, |m| f64::from(m.subjects_autonomy_gain));
        if points == 0.0 {
            continue;
        }
        let state_id = w.diplomacy.subjects.autonomy_state.get(c).map(String::as_str).unwrap_or("");
        let tier = w.st.autonomy_states.iter().find(|t| t.id == state_id).map_or(0.0, |t| t.autonomy_gain_global_factor);
        let global = (aoww_types::cast::f64_to_f32(tier) + own.autonomy_gain_global_factor).max(-1.0);
        add_autonomy_score(w, CountryId(aoww_types::cast::to_u16(c)), points * (1.0 + f64::from(global)));
    }
}

/// Apply vanilla autonomy-score points using the game's configured full
/// scale, while retaining sub-storage progress so small daily gains add up.
pub(crate) fn add_autonomy_score(w: &mut World, country: CountryId, score: f64) {
    w.diplomacy.subjects.add_score(country.raw(), score, w.st.defines.autonomous_total_score);
}

pub(crate) fn set_subject_autonomy(w: &mut World, subject: CountryId, overlord: CountryId, id: &str, freedom: f64) -> bool {
    if subject.index() >= w.st.n_countries || overlord.index() >= w.st.n_countries || subject == overlord {
        return false;
    }
    let id = id.trim().to_ascii_lowercase();
    let id = if id.starts_with("autonomy_") { id } else { format!("autonomy_{id}") };
    if autonomy_rank(w, &id).is_none() {
        return false;
    }
    if let Some(slot) = w.diplomacy.subjects.overlord.get_mut(subject.index()) {
        *slot = if id == "autonomy_free" { None } else { Some(overlord.raw()) };
    }
    if let Some(slot) = w.diplomacy.subjects.autonomy_state.get_mut(subject.index()) {
        *slot = id;
    }
    if let Some(slot) = w.diplomacy.subjects.autonomy_freedom.get_mut(subject.index()) {
        *slot = aoww_types::cast::f64_to_u16((freedom.clamp(0.0, 1.0) * 10_000.0).round());
    }
    if let Some(slot) = w.diplomacy.subjects.autonomy_freedom_remainder.get_mut(subject.index()) {
        *slot = 0;
    }
    true
}
