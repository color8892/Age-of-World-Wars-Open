//! Scripted naval/air XP pools, doctrine payment state and v84 migration.
use crate::world_view::{BranchExperienceMut, BranchExperienceRead, split_branch_experience};
use crate::{Bin, World};
use aoww_types::CountryId;

/// Physical daily gains share the existing millionth-point carry instead
/// of rounding away a small wing's sub-hundredth national XP each day.
pub fn accrue_branch_experience(w: &mut World, owner: CountryId, air: bool, gain: f64) {
    let (mut xp, r) = split_branch_experience(w);
    accrue_branch_experience_in(&mut xp, &r, owner, air, gain);
}

pub fn accrue_branch_experience_in(xp: &mut BranchExperienceMut, r: &BranchExperienceRead, owner: CountryId, air: bool, gain: f64) {
    if !gain.is_finite() || gain <= 0.0 || owner.index() >= r.st.n_countries {
        return;
    }
    let branch = usize::from(air);
    let Some(&cap) = r.st.defines.branch_experience_caps.get(branch) else {
        return;
    };
    let pool = if air { &mut *xp.air } else { &mut xp.experience.navy_experience };
    let c = owner.index();
    let (Some(pool_slot), Some(carry)) =
        (pool.get_mut(c), xp.experience.branch_experience_carry.get_mut(c).and_then(|arr| arr.get_mut(branch)))
    else {
        return;
    };
    if *pool_slot >= cap {
        *carry = 0;
        return;
    }
    let micro = aoww_types::cast::f64_to_u64((gain * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
    let accrued = micro.saturating_add(u64::from(*carry));
    *pool_slot = pool_slot.saturating_add(aoww_types::cast::to_i32((accrued / 10_000).min(i32::MAX as u64))).min(cap);
    *carry = if *pool_slot == cap { 0 } else { aoww_types::cast::to_u32(accrued % 10_000) };
}

pub fn add_branch_experience(w: &mut World, owner: CountryId, air: bool, amount: f64) {
    let (mut xp, r) = split_branch_experience(w);
    add_branch_experience_in(&mut xp, &r, owner, air, amount);
}

pub fn add_branch_experience_in(xp: &mut BranchExperienceMut, r: &BranchExperienceRead, owner: CountryId, air: bool, amount: f64) {
    if !amount.is_finite() {
        return;
    }
    let branch = usize::from(air);
    let Some(&cap) = r.st.defines.branch_experience_caps.get(branch) else {
        return;
    };
    let pool = if air { &mut *xp.air } else { &mut xp.experience.navy_experience };
    let Some(slot) = pool.get_mut(owner.index()) else {
        return;
    };
    let delta = aoww_types::cast::f64_to_i32((amount * 100.0).round().clamp(i32::MIN as f64, i32::MAX as f64));
    *slot = slot.saturating_add(delta).clamp(0, cap);
    if *slot == cap
        && let Some(carry) = xp.experience.branch_experience_carry.get_mut(owner.index()).and_then(|arr| arr.get_mut(branch))
    {
        *carry = 0;
    }
}

/// Daily idea/advisor XP. Store millionths of a whole point, accumulating
/// the remainder below the pool's hundredth-point storage unit.
pub fn tick_daily_branch_experience(w: &mut World) {
    let (mut xp, r) = split_branch_experience(w);
    tick_daily_branch_experience_in(&mut xp, &r);
}

pub fn tick_daily_branch_experience_in(xp: &mut BranchExperienceMut, r: &BranchExperienceRead) {
    for c in 0..r.st.n_countries {
        if r.alive.get(c) != Some(&true) {
            continue;
        }
        let Some(&mods) = r.country_mods.get(c) else {
            continue;
        };
        for (branch, daily, factor) in
            [(0, mods.navy_experience_daily, mods.navy_experience_factor), (1, mods.air_experience_daily, mods.air_experience_factor)]
        {
            let pool = if branch == 0 { &mut xp.experience.navy_experience } else { &mut *xp.air };
            let Some(&cap) = r.st.defines.branch_experience_caps.get(branch) else {
                continue;
            };
            let (Some(pool_slot), Some(carry)) =
                (pool.get_mut(c), xp.experience.branch_experience_carry.get_mut(c).and_then(|arr| arr.get_mut(branch)))
            else {
                continue;
            };
            if *pool_slot >= cap {
                *carry = 0;
                continue;
            }
            if !daily.is_finite() || !factor.is_finite() {
                continue;
            }
            let gain = f64::from(daily.max(0.0)) * (1.0 + f64::from(factor)).max(0.0);
            let micro = aoww_types::cast::f64_to_u64((gain * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
            let accrued = micro.saturating_add(u64::from(*carry));
            let hundredths = aoww_types::cast::to_i32((accrued / 10_000).min(i32::MAX as u64));
            *pool_slot = pool_slot.saturating_add(hundredths).min(cap);
            *carry = if *pool_slot == cap { 0 } else { aoww_types::cast::to_u32(accrued % 10_000) };
        }
    }
}

pub fn state_branch_experience(w: &mut World, b: &mut Bin) {
    let (xp, r) = split_branch_experience(w);
    b.vec(&mut xp.experience.navy_experience);
    b.vec(&mut *xp.air);
    let invalid = [&xp.experience.navy_experience, &*xp.air].iter().enumerate().any(|(i, pool)| {
        let cap = r.st.defines.branch_experience_caps.get(i).copied().unwrap_or(0);
        pool.len() != r.st.n_countries || pool.iter().any(|&xp| xp < 0 || xp > cap)
    });
    if invalid {
        b.fail("invalid naval/air experience pools");
    }
    b.vec(&mut xp.experience.branch_experience_carry);
    if xp.experience.branch_experience_carry.len() != r.st.n_countries
        || xp.experience.branch_experience_carry.iter().flatten().any(|&v| v >= 10_000)
    {
        b.fail("invalid fractional naval/air experience");
    }
}
