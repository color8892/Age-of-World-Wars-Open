//! Regional mobilization budgets, reserve settlement and persisted ledger invariants.
use super::MICRO;
use crate::world_view::{self, PersonnelMut, PersonnelRead};
use aoww_types::CountryId;
use aoww_world::helpers::{state_holder_in, state_population_in};
use aoww_world::state::state_recruitment::{StateRecruitment, StateRecruitmentReport};
use aoww_world::{NONE, World, state_population};

fn advance_budget(
    book: &mut StateRecruitment,
    day: u32,
    holder: CountryId,
    historical: bool,
    report: Option<&StateRecruitmentReport>,
    rate: f64,
    population: i64,
) -> Result<(), String> {
    if !rate.is_finite() || rate < 0.0 {
        return Err("invalid mobilization rate".into());
    }
    if book.mobilization_day.is_some_and(|last_day| last_day > day) {
        return Err("mobilization clock is ahead of world".into());
    }
    if historical || book.mobilization_day.is_none() {
        book.mobilization_day = Some(day);
        book.mobilization_holder = holder.raw();
        book.budget_micro = 0;
        book.spent_micro = 0;
        book.budget_fraction = 0.0;
        book.eligible_target_micro = 0;
    } else if book.mobilization_holder != holder.raw() {
        // Neither capture nor same-day recapture can transfer or refill
        // another actor's earned budget. Claims themselves stay funded.
        book.mobilization_day = Some(day);
        book.mobilization_holder = holder.raw();
        book.budget_micro = book.spent_micro;
        book.budget_fraction = 0.0;
        book.eligible_target_micro = 0;
    } else if let Some(prev_day) = book.mobilization_day
        && prev_day != day
    {
        let elapsed = day - prev_day;
        let earned = book.rate_micro_per_day * elapsed as f64 + book.budget_fraction;
        if !earned.is_finite() || earned < 0.0 {
            return Err("regional mobilization budget overflow".into());
        }
        let previous_headroom = report.map_or(0, |r| book.pending_target_micro.saturating_sub(r.mobilized_micro));
        book.budget_micro = aoww_types::cast::f64_to_u64(earned.floor().min(previous_headroom as f64));
        book.spent_micro = 0;
        book.budget_fraction = if book.budget_micro < previous_headroom { earned.fract() } else { 0.0 };
        book.eligible_target_micro = book.pending_target_micro;
        book.mobilization_day = Some(day);
    }
    book.rate_micro_per_day = rate;
    book.pending_target_micro = report.map_or(0, |r| r.target_micro);
    let physical_capacity = u64::try_from(i128::from(population) * MICRO).map_err(|_| "regional mobilization capacity overflow")?;
    book.eligible_target_micro = book.eligible_target_micro.min(physical_capacity);
    book.budget_micro = book.budget_micro.min(physical_capacity);
    book.spent_micro = book.spent_micro.min(book.budget_micro);
    Ok(())
}

type ResolvedTargets = Vec<(Option<StateRecruitmentReport>, f64)>;

/// Target resolution can fail or read scripts. Resolve all rows before staging
/// grants, then refunds, and commit only after every state has succeeded.
pub fn reconcile_mobilization(
    w: &mut World,
    historical: bool,
    resolve: fn(&World) -> Result<ResolvedTargets, String>,
) -> Result<(), String> {
    if w.state_grid.state_recruitment.len() != w.st.states.len() {
        return Err("state recruitment dimensions differ".into());
    }
    let targets = resolve(w)?;
    let (mut m, r) = world_view::split(w);
    reconcile_mobilization_in(&mut m, &r, historical, targets)
}

/// [`reconcile_mobilization`] once the targets are resolved; checks the dimensions again.
pub fn reconcile_mobilization_in(
    m: &mut PersonnelMut,
    r: &PersonnelRead,
    historical: bool,
    targets: ResolvedTargets,
) -> Result<(), String> {
    if m.recruitment.len() != r.st.states.len() || targets.len() != r.st.states.len() {
        return Err("state recruitment dimensions differ".into());
    }
    let mut books = m.recruitment.clone();
    let mut pools = m
        .manpower
        .manpower
        .iter()
        .zip(&*m.manpower.trickle_carry)
        .map(|(&men, &carry)| i128::from(men.max(0)) * MICRO + i128::from(carry))
        .collect::<Vec<_>>();
    let cap = i128::from(i64::MAX) * MICRO + MICRO - 1;
    for (state, (report, rate)) in targets.iter().enumerate() {
        let holder = CountryId(state_holder_in(r.st, r.controller, state));
        let Some(book) = books.get_mut(state) else {
            return Err("state recruitment dimensions differ".into());
        };
        advance_budget(
            book,
            r.day,
            holder,
            historical,
            report.as_ref(),
            *rate,
            state_population_in(r.st, r.state_population_growth, state),
        )?;
        let Some(report) = report else {
            continue;
        };
        let headroom = report.target_micro.saturating_sub(report.mobilized_micro);
        let grant = if historical {
            headroom
        } else {
            headroom
                .min(book.eligible_target_micro.saturating_sub(report.mobilized_micro))
                .min(book.budget_micro.saturating_sub(book.spent_micro))
        };
        if grant == 0 {
            continue;
        }
        let Some(pool) = pools.get_mut(holder.index()) else {
            return Err("invalid recruitment holder".into());
        };
        if *pool + i128::from(grant) > cap {
            return Err("national recruitment reserve overflow".into());
        }
        *pool += i128::from(grant);
        book.claims.insert(holder.raw(), report.own_mobilized_micro.checked_add(grant).ok_or("recruitment claim overflow")?);
        if !historical {
            book.spent_micro = book.spent_micro.checked_add(grant).ok_or("mobilization spend overflow")?;
        }
    }
    // Refunds require actual surviving national reserve. Spending/fielding/
    // casualties never erase claims, and refunds never replenish today's budget.
    for (state, (report, _)) in targets.into_iter().enumerate() {
        let Some(report) = report else {
            continue;
        };
        if report.mobilized_micro <= report.target_micro {
            continue;
        }
        let holder = CountryId(state_holder_in(r.st, r.controller, state));
        let Some(pool) = pools.get_mut(holder.index()) else {
            continue;
        };
        let refund = aoww_types::cast::to_u64(
            i128::from(report.mobilized_micro - report.target_micro).min(i128::from(report.own_mobilized_micro)).min(*pool).max(0),
        );
        if refund == 0 {
            continue;
        }
        *pool -= i128::from(refund);
        let Some(book) = books.get_mut(state) else {
            continue;
        };
        let own = &mut book.claims;
        let remaining = report.own_mobilized_micro - refund;
        if remaining == 0 {
            own.remove(&holder.raw());
        } else {
            own.insert(holder.raw(), remaining);
        }
    }
    *m.recruitment = books;
    for (c, pool) in pools.into_iter().enumerate() {
        m.manpower.set_micro(c, pool);
    }
    Ok(())
}

fn fielded_counts(countries: usize, owners: impl Iterator<Item = CountryId>) -> Vec<usize> {
    let mut counts = vec![0; countries];
    for owner in owners {
        if let Some(count) = counts.get_mut(owner.index()) {
            *count += 1;
        }
    }
    counts
}

/// Subtract deployed manpower once per country, only at campaign creation.
pub fn apply_initial_reserves(w: &mut World, manpower_per_division: i64) {
    let (mut m, r) = world_view::split(w);
    apply_initial_reserves_in(&mut m, &r, manpower_per_division);
}

pub fn apply_initial_reserves_in(m: &mut PersonnelMut, r: &PersonnelRead, manpower_per_division: i64) {
    let counts = fielded_counts(r.st.n_countries, r.divisions.iter().map(|d| d.owner));
    for (c, count) in counts.into_iter().enumerate() {
        let fielded = aoww_types::cast::to_i64(count) * manpower_per_division;
        // The historical 50k floor is an exogenous new-game reserve only. Unlike
        // `ManpowerLedger::micro`, a negative reserve is not raised to zero first.
        let mp = m.manpower.manpower.get(c).copied().unwrap_or(0);
        let carry = m.manpower.trickle_carry.get(c).copied().unwrap_or(0);
        let reserve = (i128::from(mp) * MICRO + i128::from(carry) - i128::from(fielded) * MICRO).max(50_000 * MICRO);
        m.manpower.set_micro(c, reserve);
    }
}

/// Check persisted ledgers without mutating world state.
pub fn validate_mobilization(w: &World) -> Result<(), &'static str> {
    if w.state_grid.state_recruitment.len() != w.st.states.len() {
        return Err("invalid state recruitment dimensions");
    }
    for (state, book) in w.state_grid.state_recruitment.iter().enumerate() {
        let capacity = i128::from(state_population(w, state)) * MICRO;
        let total = book.claims.values().map(|&v| i128::from(v)).sum::<i128>();
        if book.mobilization_day.is_some_and(|d| d > w.day)
            || !book.rate_micro_per_day.is_finite()
            || book.rate_micro_per_day < 0.0
            || book.rate_micro_per_day > capacity as f64
            || i128::from(book.pending_target_micro) > capacity
            || i128::from(book.eligible_target_micro) > capacity
            || i128::from(book.budget_micro) > capacity
            || i128::from(book.spent_micro) > capacity
            || !book.budget_fraction.is_finite()
            || !(0.0..1.0).contains(&book.budget_fraction)
            || book.spent_micro > book.budget_micro
            || (book.mobilization_day.is_none()
                && (book.budget_micro != 0
                    || book.spent_micro != 0
                    || book.pending_target_micro != 0
                    || book.eligible_target_micro != 0
                    || book.budget_fraction != 0.0
                    || book.rate_micro_per_day != 0.0
                    || !book.claims.is_empty()
                    || book.direct_non_core != 0
                    || book.mobilization_holder != 0))
            || (book.mobilization_day.is_some()
                && book.mobilization_holder != NONE
                && book.mobilization_holder as usize >= w.st.n_countries)
            || total > capacity
            || total > i128::from(u64::MAX)
            || book.direct_non_core.unsigned_abs() > aoww_types::cast::to_u64(i64::MAX / 4)
            || book.claims.iter().any(|(&c, &v)| v == 0 || (c != NONE && c as usize >= w.st.n_countries))
        {
            return Err("invalid regional recruitment claim");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "mobilization_tests.rs"]
mod tests;
