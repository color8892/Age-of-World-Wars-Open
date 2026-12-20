//! Engine rule: bounded regional mobilization, with funded demobilization.
//! Claims include deployed people. Spending the free reserve never releases
//! a claim; decreasing a law cannot create a second grant when it rises again.
use super::{BTreeMap, BTreeSet, Bin, MANPOWER_PER_DIVISION, NONE, World, catalog_buildings};
use crate::script::variables::world::state_recruitment_modifier;
use crate::script::variables::world::state_scope_modifier_value;
use crate::sim::CountryId;
use crate::sim::direct_state_modifiers::direct_state_modifier;
use crate::sim::intel_visibility::country_intel_modifier;
use crate::sim::occupation_threshold_schedule::occupation_threshold_modifier;
use crate::sim::world_country::state_population;
pub use aoww_world::state::state_recruitment::StateRecruitment;

const MICRO: i128 = 1_000_000;

pub use aoww_world::state::state_recruitment::StateRecruitmentReport;

fn millionths(value: f64) -> Result<i64, String> {
    let scaled = (value * MICRO as f64).round();
    if !scaled.is_finite() || scaled.abs() > (i64::MAX / 4) as f64 {
        return Err("state recruitment modifier is not a finite bounded number".into());
    }
    Ok(aoww_types::cast::f64_to_i64(scaled))
}

#[derive(PartialEq)]
pub(crate) struct RecruitmentSourceSignature {
    sources: Result<Vec<(u16, Option<u64>, f64)>, String>,
    reserves: Vec<(i64, i64)>,
    claims: Vec<BTreeMap<u16, u64>>,
}

#[derive(Default)]
struct ComplianceCoeffs {
    cached: Option<(f64, f64)>,
}

/// Only the current holder can inspect regional mobilization. In particular
/// a legal owner or an observer with intelligence cannot read this ledger.
pub fn state_recruitment_report(w: &World, observer: u16, state: usize) -> Result<Option<StateRecruitmentReport>, String> {
    w.st.states.get(state).ok_or("invalid recruitment state")?;
    if observer == NONE || crate::sim::world_map_state::state_holder(w, state) != observer {
        return Ok(None);
    }
    recruitment_target(w, state)
}

/// Every event updates future targets/rates, but only elapsed time earns
/// budget. Historical initialization is a separate once-at-construction mode.
pub(crate) fn reconcile_state_recruitment(w: &mut World) -> Result<(), String> {
    reconcile_mobilization(w, false)
}

fn catalog_slice_state_modifier(w: &World, slice: &[catalog_buildings::CatalogBuilding], holder: CountryId, key: &str) -> f64 {
    if slice.is_empty() {
        return 0.0;
    }
    slice
        .iter()
        .filter(|row| row.province == 0 || w.controller.get(row.province as usize).copied() == Some(holder))
        .map(|row| {
            w.st.buildings.defs.get(&row.id).and_then(|def| def.state_modifiers.get(key)).copied().unwrap_or(0.0)
                * (row.levels as f64 - row.damage_milli as f64 / 1000.0).max(0.0)
        })
        .sum()
}

fn catalog_state_slice<'a>(w: &'a World, cursor: &mut usize, state: usize) -> &'a [catalog_buildings::CatalogBuilding] {
    while w.buildings.catalog_buildings.get(*cursor).is_some_and(|b| (b.state as usize) < state) {
        *cursor += 1;
    }
    let start = *cursor;
    while w.buildings.catalog_buildings.get(*cursor).is_some_and(|b| b.state as usize == state) {
        *cursor += 1;
    }
    w.buildings.catalog_buildings.get(start..*cursor).unwrap_or(&[])
}

fn recruitment_static_coefficient(w: &World, id: &str) -> Result<f64, String> {
    const KEY: &str = "local_non_core_manpower";
    let fail = || format!("unresolved recruitment coefficient: {id}.{KEY}");
    let mut total = 0.0;
    if let Some(script) = w.st.intel_data.static_modifier_scripts.get(id) {
        let constants = w.st.intel_data.static_modifier_constants.get(id);
        for item in script.items.iter().filter(|i| i.key.as_deref() == Some(KEY)) {
            if !matches!(item.op, crate::pdx::Op::Eq | crate::pdx::Op::None) {
                return Err(fail());
            }
            let mut token = item.value.as_str().ok_or_else(fail)?;
            let mut visited = BTreeSet::new();
            while token.starts_with('@') {
                if !visited.insert(token) {
                    return Err(fail());
                }
                token = constants.and_then(|m| m.get(token)).map(String::as_str).ok_or_else(fail)?;
            }
            let value = token.parse::<f64>().map_err(|_| fail())?;
            if !value.is_finite() || value.abs() > f32::MAX as f64 {
                return Err(fail());
            }
            // Preserve the already represented native scalar projection.
            total += f64::from(aoww_types::cast::f64_to_f32(value));
            if !total.is_finite() {
                return Err(fail());
            }
        }
    } else {
        // Synthetic catalogs can have numeric metadata without raw source.
        for (key, value) in w.st.intel_data.static_modifiers.get(id).into_iter().flatten() {
            if key == KEY {
                total += f64::from(*value);
                if !total.is_finite() {
                    return Err(fail());
                }
            }
        }
    }
    Ok(total)
}

/// Read all targets and raw rates against one immutable world. The
/// interpreter and audit must see every scripted lookup in state order,
/// including a second rate query when the result cannot be reused.
fn state_targets_and_rates(w: &World) -> impl Iterator<Item = Result<(Option<StateRecruitmentReport>, f64), String>> + '_ {
    let reuse = crate::script::independent_modifier_reads();
    let national = crate::sim::intel_visibility::national_mobilization_rates(w, reuse);
    let mut coeffs = ComplianceCoeffs::default();
    let mut catalog_cursor = 0usize;
    (0..w.st.states.len()).map(move |s| {
        let state_buildings = catalog_state_slice(w, &mut catalog_cursor, s);
        let target = recruitment_target_with_rate_using_cached(w, s, &national, &mut coeffs, Some(state_buildings))?;
        let rate = match &target {
            Some((_, rate)) if reuse => *rate,
            _ => mobilization_rate_using(w, s, &national)?,
        };
        Ok((target.map(|(report, _)| report), rate))
    })
}

/// Only a successful source mutation should update the persistent daily
/// snapshot. A refused unrelated command is not a passage of time.
pub(crate) fn recruitment_source_signature(w: &World) -> RecruitmentSourceSignature {
    let sources = state_targets_and_rates(w)
        .enumerate()
        .map(|(s, source)| {
            let (target, rate) = source?;
            let holder = crate::sim::world_map_state::state_holder(w, s);
            Ok((holder, target.map(|report| report.target_micro), rate))
        })
        .collect();
    RecruitmentSourceSignature {
        sources,
        reserves: w.pools.manpower.iter().copied().zip(w.countries.trickle_carry.iter().copied()).collect(),
        claims: w.state_grid.state_recruitment.iter().map(|b| b.claims.clone()).collect(),
    }
}

pub(crate) fn state_recruitment_inputs_checked(w: &World) -> Result<(), String> {
    state_targets_and_rates(w).try_for_each(|source| source.map(|_| ()))
}

fn recruitment_target(w: &World, state: usize) -> Result<Option<StateRecruitmentReport>, String> {
    recruitment_target_with_rate(w, state).map(|target| target.map(|(report, _)| report))
}

// Keep the raw rate: the public report's rounded fields cannot reconstruct it.
fn recruitment_target_with_rate(w: &World, state: usize) -> Result<Option<(StateRecruitmentReport, f64)>, String> {
    recruitment_target_with_rate_using(w, state, &|holder| country_intel_modifier(w, CountryId(holder), "mobilization_speed"))
}

/// `national` answers the holder's `mobilization_speed` modifier; callers that walk many states may cache it.
fn recruitment_target_with_rate_using(
    w: &World,
    state: usize,
    national: &dyn Fn(u16) -> Option<f64>,
) -> Result<Option<(StateRecruitmentReport, f64)>, String> {
    recruitment_target_with_rate_using_cached(w, state, national, &mut ComplianceCoeffs::default(), None)
}

fn recruitment_target_with_rate_using_cached(
    w: &World,
    state: usize,
    national: &dyn Fn(u16) -> Option<f64>,
    coeffs: &mut ComplianceCoeffs,
    state_buildings: Option<&[catalog_buildings::CatalogBuilding]>,
) -> Result<Option<(StateRecruitmentReport, f64)>, String> {
    let physical = w.st.states.get(state).ok_or("invalid recruitment state")?;
    let holder = crate::sim::world_map_state::state_holder(w, state);
    if w.alive.get(holder as usize) != Some(&true) {
        return Ok(None);
    }
    let book = w.state_grid.state_recruitment.get(state).ok_or("missing state recruitment ledger")?;
    let core = crate::sim::world_map_state::state_has_core(w, CountryId(holder), state);
    let mut local = book.direct_non_core as f64 / MICRO as f64;
    let mut access = 1.0;
    if !core {
        local += state_recruitment_modifier(w, CountryId(holder), state)
            .ok_or_else(|| format!("unresolved local_non_core_manpower: state={}", physical.id))?;
        // Native compliance data supplies the coefficient; this application
        // to the holder's 0..1 compliance is an explicit engine rule.
        let (base_coeff, effect_coeff) = match coeffs.cached {
            Some(pair) => pair,
            None => {
                let pair =
                    (recruitment_static_coefficient(w, "compliance_effect_base")?, recruitment_static_coefficient(w, "compliance_effect")?);
                coeffs.cached = Some(pair);
                pair
            }
        };
        local += base_coeff * 1.0;
        local += effect_coeff * (w.occupation.state_compliance.get(state).copied().unwrap_or(0) as f64 / 10_000.0);
        let base = w.st.defines.local_manpower_accessible_non_core_factor.ok_or("missing LOCAL_MANPOWER_ACCESSIBLE_NON_CORE_FACTOR")?;
        let maximum = w.st.defines.max_non_core_manpower_factor.ok_or("missing MAX_NON_CORE_MANPOWER_FACTOR")?;
        if !base.is_finite() || !maximum.is_finite() || base < 0.0 || !(0.0..=1.0).contains(&maximum) {
            return Err("invalid non-core recruitment defines".into());
        }
        access = (base + local).clamp(0.0, maximum);
    }
    let flat = f64::from(occupation_threshold_modifier(w, state, "recruitable_population"));
    let factor = f64::from(occupation_threshold_modifier(w, state, "recruitable_population_factor"));
    let state_mod = |key: &str| match state_buildings {
        Some(slice) => direct_state_modifier(w, state, key) + catalog_slice_state_modifier(w, slice, CountryId(holder), key),
        None => crate::sim::catalog_buildings::geographic_state_modifier(w, state, key),
    };
    let non_core = if core { 1.0 } else { (1.0 + state_mod("non_core_manpower")).max(0.0) };
    let local_population = (1.0 + state_mod("local_manpower")).max(0.0);
    // Engine rule: the country's `conscription_factor` scales the law's recruitable share, and its
    // `conscription` adds to the whole ratio (ideas, technologies, decisions).
    let mods = w.countries.country_mods.get(holder as usize).copied().unwrap_or_default();
    let law_ratio = w.pools.conscription_law.get(holder as usize).map_or(0.0, |l| l.recruitable_ratio())
        * (1.0 + f64::from(mods.conscription_factor)).max(0.0);
    let ratio = (law_ratio * access * (1.0 + factor) * non_core + flat + f64::from(mods.conscription)) * local_population;
    if !ratio.is_finite() {
        return Err("unresolved state recruitment target".into());
    }
    let rate = millionths(ratio.clamp(0.0, 1.0))?;
    let target = i128::from(state_population(w, state)) * i128::from(rate);
    let capacity = i128::from(state_population(w, state)) * MICRO;
    let mobilized = book.claims.values().try_fold(0u64, |a, &v| a.checked_add(v)).ok_or("regional recruitment overflow")?;
    if i128::from(mobilized) > capacity {
        return Err("regional recruitment exceeds population".into());
    }
    let daily_rate = mobilization_rate_using(w, state, national)?;
    Ok(Some((
        StateRecruitmentReport {
            daily_rate_micro: aoww_types::cast::f64_to_u64(daily_rate.floor()),
            daily_rate_submicro_billionths: aoww_types::cast::f64_to_u32((daily_rate.fract() * 1_000_000_000.0).floor()),
            daily_budget_micro: book.budget_micro,
            daily_spent_micro: book.spent_micro,
            target_micro: u64::try_from(target).map_err(|_| "state recruitment target overflow")?,
            mobilized_micro: mobilized,
            own_mobilized_micro: book.claims.get(&holder).copied().unwrap_or(0),
            local_non_core_millionths: millionths(local)?,
            non_core_access_millionths: aoww_types::cast::to_u64(millionths(access)?),
        },
        daily_rate,
    )))
}

fn mobilization_base(w: &World) -> Result<f64, String> {
    w.st.defines
        .base_mobilization_speed
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or_else(|| "missing or invalid NCountry.BASE_MOBILIZATION_SPEED".into())
}

#[cfg(feature = "test-support")]
fn mobilization_rate(w: &World, state: usize) -> Result<f64, String> {
    mobilization_rate_using(w, state, &|holder| country_intel_modifier(w, CountryId(holder), "mobilization_speed"))
}

fn mobilization_rate_using(w: &World, state: usize, national: &dyn Fn(u16) -> Option<f64>) -> Result<f64, String> {
    let population = state_population(w, state) as f64;
    if population == 0.0 {
        return Ok(0.0);
    }
    let holder = crate::sim::world_map_state::state_holder(w, state);
    if holder == NONE || w.alive.get(holder as usize) != Some(&true) {
        return Ok(0.0);
    }
    let base = mobilization_base(w)?;
    let tag = || w.st.tags.get(holder as usize).map_or("?", String::as_str);
    let national = national(holder).ok_or_else(|| format!("unresolved national mobilization_speed of {}", tag()))?;
    let local = state_scope_modifier_value(w, CountryId(holder), state, "mobilization_speed")
        .ok_or_else(|| format!("unresolved local mobilization_speed of {} in state {state}", tag()))?;
    // Explicit engine rule chosen for this batch: native raw means daily
    // population percent. .01/100 of one million is 100 people/day.
    let rate = population * (base / 100.0 * (1.0 + national + local).max(0.0)).clamp(0.0, 1.0) * MICRO as f64;
    if !rate.is_finite() || rate > (1u64 << 53) as f64 {
        return Err("regional daily mobilization rate overflow".into());
    }
    Ok(rate)
}

fn reconcile_mobilization(w: &mut World, historical: bool) -> Result<(), String> {
    aoww_sim_personnel::regional::reconcile_mobilization(w, historical, |world| state_targets_and_rates(world).collect())
}

pub(crate) fn add_direct_state_recruitment(w: &mut World, state: usize, value: f64) -> Result<(), String> {
    let delta = millionths(value)?;
    let book = w.state_grid.state_recruitment.get_mut(state).ok_or("invalid direct modifier state")?;
    let before = book.direct_non_core;
    book.direct_non_core = before.checked_add(delta).ok_or("direct state modifier overflow")?;
    if let Err(error) = crate::sim::state_recruitment::reconcile_state_recruitment(w) {
        if let Some(book) = w.state_grid.state_recruitment.get_mut(state) {
            book.direct_non_core = before;
        }
        return Err(error);
    }
    Ok(())
}

pub(super) fn initialize_state_recruitment(w: &mut World) {
    w.pools.manpower.fill(0);
    w.countries.trickle_carry.fill(0);
    let _ = reconcile_mobilization(w, true);
    aoww_sim_personnel::regional::apply_initial_reserves(w, MANPOWER_PER_DIVISION);
}

pub(crate) use aoww_sim_personnel::regional::{inherit_recruitment_country, move_recruitment_claims, split_recruitment_claims};

pub(crate) fn state_regional_recruitment(w: &mut World, b: &mut Bin) {
    b.serde(&mut w.state_grid.state_recruitment);
    if let Err(error) = aoww_sim_personnel::regional::validate_mobilization(w) {
        b.fail(error);
    }
}

#[cfg(feature = "test-support")]
pub fn recruitment_sources(w: &World) -> Result<Vec<(u16, Option<u64>, f64)>, String> {
    recruitment_source_signature(w).sources
}

#[cfg(feature = "test-support")]
pub mod test_support {
    use super::{BTreeMap, StateRecruitmentReport, World};
    pub struct RecruitmentSourceSignature {
        pub sources: Result<Vec<(u16, Option<u64>, f64)>, String>,
        pub reserves: Vec<(i64, i64)>,
        pub claims: Vec<BTreeMap<u16, u64>>,
    }
    pub fn recruitment_source_signature(w: &World) -> RecruitmentSourceSignature {
        let super::RecruitmentSourceSignature { sources, reserves, claims } = super::recruitment_source_signature(w);
        RecruitmentSourceSignature { sources, reserves, claims }
    }
    pub fn recruitment_target(w: &World, state: usize) -> Result<Option<StateRecruitmentReport>, String> {
        super::recruitment_target(w, state)
    }
    pub fn recruitment_target_with_rate(w: &World, state: usize) -> Result<Option<(StateRecruitmentReport, f64)>, String> {
        super::recruitment_target_with_rate(w, state)
    }
    pub fn mobilization_rate(w: &World, state: usize) -> Result<f64, String> {
        super::mobilization_rate(w, state)
    }
}
