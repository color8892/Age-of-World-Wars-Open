//! The support companies a division template can hold beyond the artillery, engineer and recon
//! ones: anti-tank, anti-air, field hospital, logistics, maintenance, signal, military police and
//! rocket artillery (`DivisionTemplate::support_extra`).

use aoww_data::units_data::SupportStats;
use aoww_world::types::Division;
use aoww_world::{FULL, World};

pub fn support_with_ability(
    support: SupportStats,
    id: u32,
    abilities: &[(u32, crate::army_abilities::AbilityCombatModifiers)],
) -> SupportStats {
    let trickleback =
        abilities.binary_search_by_key(&id, |row| row.0).ok().and_then(|i| abilities.get(i)).map(|row| row.1.casualty_trickleback);
    support_with_trickleback(support, trickleback)
}

pub fn support_with_trickleback(mut support: SupportStats, trickleback: Option<f32>) -> SupportStats {
    if let Some(extra) = trickleback {
        support.casualty_trickleback += extra;
    }
    support
}

pub fn settle_casualties(
    d: &mut Division,
    lost: i32,
    support: &SupportStats,
    experience_loss_factor: f32,
    manpower: i64,
    roll: f64,
) -> i64 {
    if lost <= 0 {
        return 0;
    }
    if d.exp > 0 {
        let factor = experience_loss_factor as f64 * (1.0 + support.experience_loss as f64).max(0.0);
        let expected = d.exp as f64 * lost as f64 / FULL as f64 * factor;
        d.exp = d.exp.saturating_sub(aoww_types::cast::f64_to_u16(expected.floor() + if roll < expected.fract() { 1.0 } else { 0.0 }));
    }
    let returned = aoww_types::cast::f64_to_i64((f64::from(support.casualty_trickleback) * 1000.0).round().clamp(0.0, 1000.0));
    lost as i64 * manpower * returned
}

/// Whether the returned-casualty carry a save restored has one entry per country, each below one
/// whole returned soldier. Core reads and writes `countries.trickle_carry` in its save sections.
pub fn trickleback_valid(w: &World) -> bool {
    w.countries.trickle_carry.len() == w.st.n_countries && w.countries.trickle_carry.iter().all(|&v| (0..FULL as i64 * 1000).contains(&v))
}

pub fn support_of(w: &World, d: &Division) -> SupportStats {
    w.countries
        .template_combat
        .get(d.owner.index())
        .and_then(|t| t.get(d.template_id as usize))
        .copied()
        .flatten()
        .map_or_else(Default::default, |c| c.support)
}
