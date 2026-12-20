//! State updates scheduled by Core. The caller selects the calendar boundary.
use aoww_world::{World, state_holder, state_population};

/// Days between the self-repairs of damaged factories.
pub const FREE_REPAIR_DAYS: u32 = 30;

/// Share of its population a state gains each month before modifiers.
pub const POPULATION_GROWTH_PER_MONTH: f64 = 0.00125;

/// Engine rule: buildings repair themselves slowly. Every `FREE_REPAIR_DAYS / (1 + industry_free_repair_factor)`
/// days a damaged state repairs one level of a civilian factory, or else of a military one, without any
/// construction capacity.
pub fn tick_free_repair(w: &mut World) {
    let (mut econ, read) = crate::world_view::split(w);
    tick_free_repair_in(&mut econ, &read);
}

pub fn tick_free_repair_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>) {
    for s in 0..read.st.states.len() {
        let civ_dmg = econ.buildings.state_civ_damage.get(s).copied().unwrap_or(0);
        let mil_dmg = econ.buildings.state_mil_damage.get(s).copied().unwrap_or(0);
        if civ_dmg == 0 && mil_dmg == 0 {
            continue;
        }
        let holder = aoww_world::helpers::state_holder_in(read.st, read.controller, s) as usize;
        let Some(m) = read.country_mods.get(holder) else { continue };
        let days = aoww_types::cast::f64_to_u32(
            (f64::from(FREE_REPAIR_DAYS) / (1.0 + f64::from(m.industry_free_repair)).max(0.05)).round().clamp(1.0, 3650.0),
        );
        if !read.day.is_multiple_of(days) {
            continue;
        }
        if civ_dmg > 0 {
            if let Some(dmg) = econ.buildings.state_civ_damage.get_mut(s) {
                *dmg -= 1;
            }
            if let Some(civ) = econ.buildings.state_civ.get_mut(s) {
                *civ += 1;
            }
        } else if mil_dmg > 0 {
            if let Some(dmg) = econ.buildings.state_mil_damage.get_mut(s) {
                *dmg -= 1;
            }
            if let Some(mil) = econ.buildings.state_mil.get_mut(s) {
                *mil += 1;
            }
        }
    }
}

/// Engine rule: on the first day of each month every state's population grows by
/// `POPULATION_GROWTH_PER_MONTH` (0.125%) scaled by `1 + monthly_population` of the country that
/// holds it, rounded to whole people. Population never shrinks.
pub fn grow_population(w: &mut World) {
    for s in 0..w.st.states.len() {
        let holder = state_holder(w, s);
        let factor = w.countries.country_mods.get(holder as usize).map_or(0.0, |m| f64::from(m.monthly_population));
        let growth =
            aoww_types::cast::f64_to_i64((state_population(w, s) as f64 * POPULATION_GROWTH_PER_MONTH * (1.0 + factor).max(0.0)).round());
        if let Some(slot) = w.state_grid.state_population_growth.get_mut(s) {
            *slot = slot.saturating_add(growth.max(0));
        }
    }
}

const MANPOWER_MICRO: i128 = aoww_world::FULL as i128 * 1000;

fn manpower_share(weekly: f64, d: i128, tag: &str) -> Result<i128, String> {
    let raw = (weekly * MANPOWER_MICRO as f64).round();

    let invalid = || format!("{tag} weekly_manpower is nonfinite or outside representable daily quota");
    if !raw.is_finite() || raw.abs() >= i128::MAX as f64 {
        return Err(invalid());
    }
    let step = (1i128 << 62) as f64;
    let q2 = (raw / (step * step)).trunc();
    let r2 = raw - q2 * (step * step);
    let q1 = (r2 / step).trunc();
    let q0 = r2 - q1 * step;
    let raw = i128::from(aoww_types::cast::f64_to_i64(q2)) * (1i128 << 124)
        + i128::from(aoww_types::cast::f64_to_i64(q1)) * (1i128 << 62)
        + i128::from(aoww_types::cast::f64_to_i64(q0));
    let end = raw.checked_mul(d + 1).ok_or_else(invalid)?.div_euclid(7);
    let start = raw.checked_mul(d).ok_or_else(invalid)?.div_euclid(7);
    let delta = end.checked_sub(start).ok_or_else(invalid)?;
    Ok(delta)
}

/// Apply the calendar share of weekly manpower only after all live
/// modifiers validate. The caller supplies its script-aware source reader.
pub fn tick_weekly_manpower(
    w: &mut World,
    live_weekly_manpower: fn(&World, aoww_types::CountryId) -> Result<f64, String>,
) -> Result<(), String> {
    let d = i128::from(w.day % 7);
    let mut quotas = Vec::new();
    // Validate every live input before mutating any country's reserve.
    for c in 0..w.st.n_countries {
        if !w.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let weekly = live_weekly_manpower(w, aoww_types::CountryId(aoww_types::cast::to_u16(c)))?;
        if weekly == 0.0 {
            continue;
        }
        let tag = w.st.tags.get(c).map(String::as_str).unwrap_or("");
        let delta = manpower_share(weekly, d, tag)?;
        quotas.push((c, delta));
    }
    let maximum = i128::from(i64::MAX) * MANPOWER_MICRO + MANPOWER_MICRO - 1;
    for (c, delta) in quotas {
        let mp = w.pools.manpower.get(c).copied().unwrap_or(0);
        let carry = w.countries.trickle_carry.get(c).copied().unwrap_or(0);
        let reserve = i128::from(mp) * MANPOWER_MICRO + i128::from(carry);
        let total = reserve.saturating_add(delta).clamp(0, maximum);
        if let Some(slot) = w.pools.manpower.get_mut(c) {
            *slot = aoww_types::cast::to_i64(total / MANPOWER_MICRO);
        }
        if let Some(slot) = w.countries.trickle_carry.get_mut(c) {
            *slot = aoww_types::cast::to_i64(total % MANPOWER_MICRO);
        }
    }
    Ok(())
}

#[cfg(test)]
mod weekly_tests {
    use super::{MANPOWER_MICRO, manpower_share};

    #[test]
    fn signed_shares_preserve_weekly_total_and_reject_overflow() {
        for units in [-17, -1, 0, 1, 17, 1234567] {
            let weekly = units as f64 / MANPOWER_MICRO as f64;
            let sum: i128 = (0..7).map(|d| manpower_share(weekly, d, "AAA").unwrap()).sum();
            assert_eq!(sum, i128::from(units));
        }
        for invalid in [f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(manpower_share(invalid, 6, "AAA").unwrap_err().starts_with("AAA "));
        }
    }
}
