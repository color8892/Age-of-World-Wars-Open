//! Energy, an engine rule (docs/economy-supply.md#energy-rule): what a country's coal gives
//! against what its factories draw, and the coal the market buys to cover the gap. Parameters
//! are the `NProduction` energy defines.
//!
//! Military IC and civilian CP interpolate the base/powered defines using the same coverage.
//! Every state's factories count with the share its controller can use
//! (`controlled_factory_cap`); a state's consumption factor adds the country and local
//! modifiers to 1 and is floored at 0.
use crate::trade::{economy_raw, resource_production};
use crate::{CommandError, EconomyHost};
use aoww_types::CountryId;
use aoww_world::{Bin, FULL, World, res, state_holder};
use std::borrow::Cow;

/// One country's energy figures. Energy is in the game's units; `coverage` is production over
/// demand, capped at 1 (a country with no factories is fully covered).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnergyReport {
    /// Coal mined (non-core states at their current efficiency, as for oil).
    pub coal: f32,
    /// Coal left to burn: mined, less what was exported, plus what was imported (yesterday's books).
    pub coal_available: f32,
    pub production: f32,
    pub factories: i32,
    pub cost_per_factory: f32,
    pub demand: f32,
    pub coverage: f32,
    /// Civilian, military, dockyard coverage; equal to coverage in default mode.
    pub class_coverage: [f32; 3],
    /// Explicit project choice changes replay/evaluation identity.
    pub rule_id: &'static str,
}

impl Default for EnergyReport {
    fn default() -> Self {
        Self {
            coal: 0.0,
            coal_available: 0.0,
            production: 0.0,
            factories: 0,
            cost_per_factory: 0.0,
            demand: 0.0,
            coverage: 1.0,
            class_coverage: [1.0; 3],
            rule_id: "common_energy_coverage",
        }
    }
}

/// No demand means fully powered; negative supply cannot create negative output.
pub fn energy_coverage(production: f32, demand: f32) -> f32 {
    if demand > 0.0 { (production.max(0.0) / demand).min(1.0) } else { 1.0 }
}

pub fn energy_report_checked(w: &World, host: &dyn EconomyHost, c: usize) -> Result<EnergyReport, String> {
    if c >= w.st.n_countries {
        return Err("invalid energy report owner".into());
    }
    let mut weights = w.buildings.offsite_buildings.get(c).map_or([0.0; 3], |row| row.map(|n| n.max(0) as f64));
    for s in 0..w.st.states.len() {
        let counts = [
            w.buildings.state_civ.get(s).copied().unwrap_or(0),
            w.buildings.state_mil.get(s).copied().unwrap_or(0),
            w.buildings.state_dock.get(s).copied().unwrap_or(0),
        ];
        if state_holder(w, s) != aoww_types::cast::to_u16(c) || counts[0] + counts[1] + counts[2] <= 0 {
            continue;
        }
        let factor = state_energy_factor_checked(w, host, CountryId(aoww_types::cast::to_u16(c)), s)? * usable_share(w, host, s);
        for (slot, n) in weights.iter_mut().zip(counts) {
            *slot += n.max(0) as f64 * factor;
        }
    }
    let factories = energy_factories(w, host).get(c).copied().unwrap_or(0);
    let coal = resource_production(w, host).get(c).and_then(|row| row.get(res::COAL)).copied().unwrap_or(0) as f32;
    Ok(energy_report_from(w, c, factories, coal, energy_demand_checked(w, host, c, factories)?, weights))
}

pub fn energy_report(w: &World, host: &dyn EconomyHost, c: usize) -> EnergyReport {
    energy_report_checked(w, host, c).unwrap_or_default()
}

/// Civilian factories each country receives from its subjects, with the
/// giving subject: the same handover the economy count makes.
pub fn civilian_handovers_received(w: &World, host: &dyn EconomyHost) -> Vec<Vec<(u16, i64)>> {
    let raw = economy_raw(w, host);
    let mut out = vec![Vec::new(); w.st.n_countries];
    for (s, m, civ_share, _) in host.factory_handovers(w) {
        let civ = aoww_types::cast::f64_to_i64(raw.get(s as usize).map_or(0, |e| e.1) as f64 * civ_share);
        if civ > 0
            && let Some(slot) = out.get_mut(m as usize)
        {
            slot.push((s, civ));
        }
    }
    out
}

/// Engine rule (docs/economy-supply.md#civilian-mixed-energy): the energy
/// coverage of a country's civilian construction, weighted by factories.
/// Factories handed over by subjects keep their subject's coverage; the
/// country's own and trade-earned factories use its own.
pub fn civilian_construction_coverage(
    _w: &World,
    own: f32,
    total_civ: i64,
    received: &[(u16, i64)],
    coverage: impl Fn(usize) -> f32,
) -> f32 {
    let total = total_civ.max(0) as f64;
    let foreign: f64 = received.iter().map(|&(_, n)| n.max(0) as f64).sum::<f64>().min(total);
    if total <= 0.0 || foreign <= 0.0 {
        return own;
    }
    let weighted: f64 = received.iter().map(|&(s, n)| n.max(0) as f64 * coverage(s as usize).clamp(0.0, 1.0) as f64).sum::<f64>();
    let scale = foreign / received.iter().map(|&(_, n)| n.max(0) as f64).sum::<f64>().max(1.0);
    aoww_types::cast::f64_to_f32((((total - foreign) * f64::from(own.clamp(0.0, 1.0)) + weighted * scale) / total).clamp(0.0, 1.0))
}

fn state_energy_consumption_checked(w: &World, host: &dyn EconomyHost, owner: CountryId, state: usize) -> Result<f64, String> {
    state_energy_consumption_modifier(w, host, owner, state).ok_or_else(|| {
        let tag = w.st.tags.get(owner.index()).map(String::as_str).unwrap_or("?");
        let state_id = w.st.states.get(state).map_or(0, |s| s.id);
        format!(
            "unresolved live energy modifiers: country={tag}, state={state_id}, active_modifiers={:?}",
            w.state_grid.state_dynamic_mods.get(state)
        )
    })
}

/// The share (0..=1) of a state's factories its controller can use, and so the share that
/// draws energy: cores use all of them, scaled by `local_factories`; occupied states follow the
/// occupation law and thresholds.
fn usable_share(w: &World, host: &dyn crate::EconomyProductionHost, state: usize) -> f64 {
    host.controlled_factory_cap(w, state) as f64 / FULL as f64
}

fn state_energy_factor_checked(w: &World, host: &dyn EconomyHost, owner: CountryId, state: usize) -> Result<f64, String> {
    // Engine rule: 1 + country + local (infrastructure included), floored once at 0. A local
    // value below -1 can be offset by a positive country modifier.
    let country_mod = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.factory_energy_consumption as f64);
    Ok((1.0 + country_mod + state_energy_consumption_checked(w, host, owner, state)?).max(0.0))
}

pub fn energy_inputs_checked(w: &World, host: &dyn EconomyHost) -> Result<(), String> {
    for state in 0..w.st.states.len() {
        let total = w.buildings.state_civ.get(state).copied().unwrap_or(0)
            + w.buildings.state_mil.get(state).copied().unwrap_or(0)
            + w.buildings.state_dock.get(state).copied().unwrap_or(0);
        if total <= 0 {
            continue;
        }
        let owner = state_holder(w, state);
        if owner as usize >= w.st.n_countries {
            continue;
        }
        state_energy_consumption_checked(w, host, CountryId(owner), state)?;
    }
    Ok(())
}

pub fn set_energy_priorities(w: &mut World, owner: CountryId, priorities: Option<[u8; 3]>) -> Result<(), CommandError> {
    let slot =
        w.countries.energy_priorities.get_mut(owner.index()).ok_or(CommandError::Invalid(Cow::Borrowed("invalid energy policy owner")))?;
    if priorities.is_some_and(|p| p.iter().any(|&rank| rank > 2)) {
        return Err(CommandError::Invalid(Cow::Borrowed("energy ranks must use 0..2; equal ranks share proportionally")));
    }
    *slot = priorities;
    Ok(())
}

pub fn state_energy_priorities(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let at = b.schema_position();
    b.vec_len(&mut w.countries.energy_priorities, w.st.n_countries);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(at, "explicit project energy priorities");
    if w.countries.energy_priorities.iter().flatten().any(|p| p.iter().any(|&r| r > 2)) {
        b.fail("invalid energy priority ranks");
    }
}

pub fn energy_class_weights_checked(w: &World, host: &dyn EconomyHost) -> Result<Vec<[f64; 3]>, String> {
    let mut weights = w.buildings.offsite_buildings.iter().map(|row| row.map(|n| n.max(0) as f64)).collect::<Vec<_>>();
    for s in 0..w.st.states.len() {
        let counts = [
            w.buildings.state_civ.get(s).copied().unwrap_or(0),
            w.buildings.state_mil.get(s).copied().unwrap_or(0),
            w.buildings.state_dock.get(s).copied().unwrap_or(0),
        ];
        if counts.iter().all(|&n| n <= 0) {
            continue;
        }
        let owner = state_holder(w, s);
        let Some(row) = weights.get_mut(owner as usize) else {
            continue;
        };
        if w.countries.energy_priorities.get(owner as usize).copied().flatten().is_none() {
            continue;
        }
        let factor = state_energy_factor_checked(w, host, CountryId(owner), s)? * usable_share(w, host, s);
        for (slot, n) in row.iter_mut().zip(counts) {
            *slot += n.max(0) as f64 * factor;
        }
    }
    Ok(weights)
}

fn energy_class_coverage(world: &World, c: usize, production: f32, demand: f32, coverage: f32, weights: [f64; 3]) -> [f32; 3] {
    let Some(priorities) = world.countries.energy_priorities.get(c).copied().flatten() else {
        return [coverage; 3];
    };
    let total = weights.iter().sum::<f64>();
    if total <= 0.0 || demand <= 0.0 {
        return [1.0; 3];
    }
    let needs = weights.map(|w| w / total * demand as f64);
    let mut remaining = production.max(0.0) as f64;
    let mut out = [1.0; 3];
    for rank in 0..=2 {
        let requested = priorities.iter().zip(needs).filter(|&(&p, _)| p == rank).map(|(_, need)| need).sum::<f64>();
        let supplied = remaining.min(requested);
        let share = if requested > 0.0 { supplied / requested } else { 1.0 };
        for ((slot, &p), need) in out.iter_mut().zip(&priorities).zip(needs) {
            if p == rank && need > 0.0 {
                *slot = aoww_types::cast::f64_to_f32(share);
            }
        }
        remaining = (remaining - supplied).max(0.0);
    }
    out
}

/// Factories per country that draw energy: civilian, military, dockyards, off-map ones included.
pub fn energy_factories(w: &World, host: &dyn crate::EconomyProductionHost) -> Vec<i32> {
    let mut out: Vec<i32> =
        (0..w.st.n_countries).map(|c| w.buildings.offsite_buildings.get(c).map_or(0, |o| o.iter().sum::<i32>())).collect();
    // Engine rule (docs/economy-supply.md#occupied-energy-factories): a state's
    // factories draw energy only for the share its controller can use (cores
    // included, through `local_factories`); fractions add up per country, rounded once.
    let mut usable = vec![0i64; out.len()];
    for (i, s) in w.st.states.iter().enumerate() {
        let Some(&c) = w.controller.get(s.capital as usize) else { continue };
        if let Some(slot) = usable.get_mut(c.index()) {
            let count = w.buildings.state_civ.get(i).copied().unwrap_or(0)
                + w.buildings.state_mil.get(i).copied().unwrap_or(0)
                + w.buildings.state_dock.get(i).copied().unwrap_or(0);
            *slot += count as i64 * host.controlled_factory_cap(w, i) as i64;
        }
    }
    for (total, share) in out.iter_mut().zip(usable) {
        *total += aoww_types::cast::to_i32((share + i64::from(FULL) / 2) / i64::from(FULL));
    }
    out
}

/// Export trade factories increase the scaling count by `energy_trade_export_scale`;
/// they are not additional physical factories drawing energy a second time.
pub fn energy_demand(w: &World, host: &dyn EconomyHost, c: usize, factories: i32) -> (f32, f32) {
    energy_demand_checked(w, host, c, factories).unwrap_or((0.0, 0.0))
}

fn energy_demand_checked(w: &World, host: &dyn EconomyHost, c: usize, factories: i32) -> Result<(f32, f32), String> {
    if c >= w.st.n_countries {
        return Err("invalid energy demand owner".into());
    }
    let export_factories: i64 =
        w.commerce.trade.trades.iter().flatten().filter(|t| t.seller as usize == c).map(|t| t.factories.max(0) as i64).sum();
    let mut reduction = 0.0;
    for state in 0..w.st.states.len() {
        let count = w.buildings.state_civ.get(state).copied().unwrap_or(0)
            + w.buildings.state_mil.get(state).copied().unwrap_or(0)
            + w.buildings.state_dock.get(state).copied().unwrap_or(0);
        if state_holder(w, state) != aoww_types::cast::to_u16(c) || count <= 0 {
            continue;
        }
        reduction += count as f64
            * usable_share(w, host, state)
            * (state_energy_factor_checked(w, host, CountryId(aoww_types::cast::to_u16(c)), state)? - 1.0);
    }
    Ok(energy_demand_from(w, c, factories, export_factories, reduction))
}

fn energy_demand_from(w: &World, c: usize, factories: i32, exports: i64, reduction: f64) -> (f32, f32) {
    let d = &w.st.defines;
    let export_factor = w.countries.country_mods.get(c).map_or(0.0, |m| m.energy_trade_export_factor);
    let export_scale = d.energy_trade_export_scale * (1.0 + export_factor).max(0.0);
    let scaling_count = factories.max(0) as f32 + exports as f32 * export_scale;
    let per = (d.base_energy_cost + d.energy_scaling_cost * scaling_count).min(d.energy_cost_cap);
    // Off-map factories (add_offsite_building) draw energy with factor 1; only
    // physical states add their country/local consumption terms.
    let units = factories as f64 + reduction;
    (per, per * aoww_types::cast::f64_to_f32(units.max(0.0)))
}

/// Stable state-order sums; one pass over physical states and trade records.
pub fn energy_demands(w: &World, host: &dyn EconomyHost, factories: &[i32]) -> Vec<(f32, f32)> {
    energy_demands_checked(w, host, factories).unwrap_or_default()
}

pub fn energy_demands_checked(w: &World, host: &dyn EconomyHost, factories: &[i32]) -> Result<Vec<(f32, f32)>, String> {
    if factories.len() != w.st.n_countries {
        return Err("invalid energy factory snapshot length".into());
    }
    let mut exports = vec![0i64; w.st.n_countries];
    for trade in w.commerce.trade.trades.iter().flatten() {
        if let Some(n) = exports.get_mut(trade.seller as usize) {
            *n += trade.factories.max(0) as i64;
        }
    }
    let mut reductions = vec![0.0f64; w.st.n_countries];
    for state in 0..w.st.states.len() {
        let count = w.buildings.state_civ.get(state).copied().unwrap_or(0)
            + w.buildings.state_mil.get(state).copied().unwrap_or(0)
            + w.buildings.state_dock.get(state).copied().unwrap_or(0);
        if count <= 0 {
            continue;
        }
        let owner = state_holder(w, state);
        let Some(reduction) = reductions.get_mut(owner as usize) else {
            continue;
        };
        *reduction += count as f64 * usable_share(w, host, state) * (state_energy_factor_checked(w, host, CountryId(owner), state)? - 1.0);
    }
    Ok(factories
        .iter()
        .enumerate()
        .map(|(c, &n)| energy_demand_from(w, c, n, exports.get(c).copied().unwrap_or(0), reductions.get(c).copied().unwrap_or(0.0)))
        .collect())
}

/// Real state buildings and dynamic STATE-scoped values. Unknown conditions
/// remain unknown; production must not silently substitute a zero modifier.
pub fn state_energy_consumption_modifier(w: &World, host: &dyn EconomyHost, owner: CountryId, state: usize) -> Option<f64> {
    let physical = w.st.states.get(state)?;
    let infra = physical
        .provinces
        .iter()
        .map(|&p| {
            let p = p as usize;
            (w.st.infra.get(p).copied().unwrap_or(0) + w.buildings.infra_bonus.get(p).copied().unwrap_or(0) as i32
                - w.buildings.infra_damage.get(p).copied().unwrap_or(0) as i32)
                .max(0)
        })
        .max()
        .unwrap_or(0) as f64;
    let _validated_historical_dam_source = w.st.state_dam_energy_modifiers.get(state).copied().flatten()?;
    let mut local = host.reactor_state_modifier(w, state, "local_factory_energy_consumption")
        + host.state_scope_modifier_value(w, owner, state, "local_factory_energy_consumption")?;
    let mut per_infra = host.state_scope_modifier_value(w, owner, state, "local_factory_energy_consumption_per_infrastructure")?;
    let level = *w.buildings.state_energy_infrastructure.get(state)?;
    if level > 0 {
        let building = w.st.buildings.defs.get("energy_infrastructure")?;
        local += level as f64 * building.state_modifiers.get("local_factory_energy_consumption").copied().unwrap_or(0.0);
        per_infra +=
            level as f64 * building.state_modifiers.get("local_factory_energy_consumption_per_infrastructure").copied().unwrap_or(0.0);
    }
    local += per_infra * infra;
    local.is_finite().then_some(local)
}

/// Energy one unit of coal gives the country (`energy_gain_factor` scales it).
pub fn energy_per_coal(w: &World, c: usize) -> f32 {
    let gain = w.countries.country_mods.get(c).map_or(0.0, |m| m.energy_gain);
    w.st.defines.energy_per_coal * (1.0 + gain).max(0.0)
}

/// Coal a day that covers the energy the country's factories draw beyond its base energy.
pub fn coal_need(w: &World, host: &dyn EconomyHost, c: usize, factories: i32) -> i32 {
    let (_, demand) = energy_demand(w, host, c, factories);
    let per_coal = energy_per_coal(w, c);
    if per_coal <= 0.0 {
        return 0;
    }
    aoww_types::cast::f32_to_i32(((demand - w.st.defines.base_country_energy).max(0.0) / per_coal).ceil())
}

/// A batch snapshot avoids rescanning every state once per country's production.
pub fn energy_reports(w: &World, host: &dyn EconomyHost) -> Vec<EnergyReport> {
    energy_reports_checked(w, host).unwrap_or_default()
}

/// Resolve every consumer before callers change production, construction or trade books.
pub fn energy_reports_checked(world: &World, host: &dyn EconomyHost) -> Result<Vec<EnergyReport>, String> {
    let factories = energy_factories(world, host);
    let resources = resource_production(world, host);
    let demands = energy_demands_checked(world, host, &factories)?;
    let weights =
        if world.countries.energy_priorities.iter().any(Option::is_some) { Some(energy_class_weights_checked(world, host)?) } else { None };
    Ok((0..world.st.n_countries)
        .map(|c| {
            energy_report_from(
                world,
                c,
                factories.get(c).copied().unwrap_or(0),
                resources.get(c).and_then(|row| row.get(res::COAL)).copied().unwrap_or(0) as f32,
                demands.get(c).copied().unwrap_or((0.0, 0.0)),
                weights.as_ref().and_then(|w| w.get(c).copied()).unwrap_or([0.0; 3]),
            )
        })
        .collect())
}

fn energy_report_from(w: &World, c: usize, factories: i32, coal: f32, demand_pair: (f32, f32), weights: [f64; 3]) -> EnergyReport {
    let exported = w.commerce.trade.res_exported.get(c).and_then(|row| row.get(res::COAL)).copied().unwrap_or(0) as f32;
    let imported = w.commerce.trade.res_imported.get(c).and_then(|row| row.get(res::COAL)).copied().unwrap_or(0) as f32;
    let coal_available = (coal - exported + imported).max(0.0);
    let production = w.st.defines.base_country_energy + coal_available * energy_per_coal(w, c);
    let (cost_per_factory, demand) = demand_pair;
    let coverage = energy_coverage(production, demand);
    // `out_of_power_impact_factor` makes up that share of whatever the energy supply falls short.
    let relief = w.countries.country_mods.get(c).map_or(0.0, |m| m.out_of_power_impact_factor).clamp(0.0, 1.0);
    let relieve = |x: f32| x + (1.0 - x) * relief;
    EnergyReport {
        coal,
        coal_available,
        production,
        factories,
        cost_per_factory,
        demand,
        coverage: relieve(coverage),
        class_coverage: energy_class_coverage(w, c, production, demand, coverage, weights).map(relieve),
        rule_id: if w.countries.energy_priorities.get(c).copied().flatten().is_some() {
            "project_energy_priority_v1"
        } else {
            "common_energy_coverage"
        },
    }
}
