mod mobilization;
pub use mobilization::{
    apply_initial_reserves, apply_initial_reserves_in, reconcile_mobilization, reconcile_mobilization_in, validate_mobilization,
};

use crate::world_view::{self, PersonnelMut, PersonnelRead};
use aoww_world::World;
pub(crate) const MICRO: i128 = 1_000_000;
/// Identity operations preserve each region's total. NONE is an orphaned
/// mobilized cohort, retained when a dynamic country ID is reused.
pub fn move_recruitment_claims(w: &mut World, from: u16, to: u16) {
    let (mut m, r) = world_view::split(w);
    move_recruitment_claims_in(&mut m, &r, from, to);
}

pub fn move_recruitment_claims_in(m: &mut PersonnelMut, r: &PersonnelRead, from: u16, to: u16) {
    if from == to {
        return;
    }
    for book in m.recruitment.iter_mut() {
        if book.mobilization_holder == from {
            book.mobilization_holder = to;
            book.mobilization_day = Some(r.day);
            book.budget_micro = book.spent_micro;
            book.eligible_target_micro = 0;
            book.pending_target_micro = 0;
            book.rate_micro_per_day = 0.0;
            book.budget_fraction = 0.0;
        }
        if let Some(value) = book.claims.remove(&from) {
            let entry = book.claims.entry(to).or_default();
            *entry = entry.saturating_add(value);
        }
    }
}

/// Annexation transfers the defeated country's surviving anonymous free
/// reserve and regional obligations, never a second population grant.
pub fn inherit_recruitment_country(w: &mut World, from: u16, to: u16) -> Result<(), String> {
    let (mut m, r) = world_view::split(w);
    inherit_recruitment_country_in(&mut m, &r, from, to)
}

pub fn inherit_recruitment_country_in(m: &mut PersonnelMut, r: &PersonnelRead, from: u16, to: u16) -> Result<(), String> {
    if from == to {
        return Ok(());
    }
    let f = from as usize;
    let t = to as usize;
    let pool = m.manpower.micro(t) + m.manpower.micro(f);
    if pool > i128::from(i64::MAX) * MICRO + MICRO - 1 {
        return Err("annexation manpower overflow".into());
    }
    move_recruitment_claims_in(m, r, from, to);
    m.manpower.set_micro(t, pool);
    m.manpower.set_micro(f, 0);
    Ok(())
}

pub fn split_recruitment_claims(w: &mut World, parent: u16, revolter: u16, size: f64) {
    let (mut m, _) = world_view::split(w);
    split_recruitment_claims_in(&mut m, parent, revolter, size);
}

pub fn split_recruitment_claims_in(m: &mut PersonnelMut, parent: u16, revolter: u16, size: f64) {
    let share = u128::from(aoww_types::cast::f64_to_u64((size.clamp(0.0, 1.0) * MICRO as f64).round()));
    for book in m.recruitment.iter_mut() {
        if let Some(&value) = book.claims.get(&parent) {
            let moved = aoww_types::cast::to_u64(u128::from(value) * share / u128::from(aoww_types::cast::to_u64(MICRO)));
            if moved > 0 {
                let remaining = value - moved;
                if remaining == 0 {
                    book.claims.remove(&parent);
                } else {
                    book.claims.insert(parent, remaining);
                }
                let entry = book.claims.entry(revolter).or_default();
                *entry = entry.saturating_add(moved);
            }
        }
    }
}
