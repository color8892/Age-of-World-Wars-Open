//! Production: fuel and equipment upkeep, the factory lines and their output.

use crate::EconomyHost;
use crate::equipment_bonuses::{effective_equipment_rewards, production_batch_reliability_delta};
use crate::equipment_conversion::{
    air_index, conversion_inputs, conversion_line_ready, conversion_source_pools, conversion_speed, equipment_conversion,
    settle_equipment_conversions,
};
use crate::equipment_designs::{line_profile, line_resource_cost, production_line_technology_ready};
use crate::equipment_inventory::{BatchModel, EquipmentBatchKey, EquipmentLots, equipment_design_any};
use crate::lend_lease::{lend_lease_tracks_production, note_lend_lease_model_production};
use crate::lend_lease_experience::reconcile_lend_lease_origins;
use aoww_data::modifiers::energy_scaled_positive_modifier;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::types::ProductionLine;
use aoww_world::{KINDS, NONE, OFFSITE_DOCK, World, res};
use rayon::iter::IntoParallelIterator;
use rayon::iter::ParallelIterator;
use std::collections::{BTreeMap, BTreeSet, HashSet};

mod upkeep_and_stock;
use upkeep_and_stock::is_missile_kind;
pub use upkeep_and_stock::{
    burn_fuel, division_upkeep, division_upkeep_with_border_skip, draw_equipment, fuel_capacity, production, scaled_fuel_gain,
    send_named_model_stock, send_planes, send_stock_equipment, try_production,
};

/// Trade forecasts and production must apply the same price rounding and speed factors.
pub(crate) fn adjusted_ic_cost(base: i64, factor: f32) -> i64 {
    aoww_types::cast::f64_to_i64(((base as f64) * (1.0 + factor as f64).max(0.05)).round().max(1.0))
}

pub(crate) fn design_speed(
    w: &World,
    host: &dyn crate::EconomyProductionHost,
    owner: CountryId,
    line: &ProductionLine,
    conversion: f32,
) -> f64 {
    conversion_speed(w, owner, line.id, conversion) * host.licensed_equipment_production_speed(w, owner, line.design_id)
}

pub(crate) fn category_speed(line: &ProductionLine, licenses: &[f64; KINDS], train: f64) -> f64 {
    if line.design_id != 0 {
        return 1.0;
    }
    if let Some(slot) = line.equipment_type.stock_slot() {
        licenses.get(slot).copied().unwrap_or(1.0)
    } else if line.equipment_type == EquipmentType::Train {
        train
    } else {
        1.0
    }
}

/// Advance once before both today's resource extraction and factory output.
fn advance_efficiency(w: &mut World, host: &dyn crate::EconomyProductionHost) {
    for (i, state) in w.st.states.iter().enumerate() {
        let now = w.controller.get(state.capital as usize).copied().unwrap_or(CountryId::NONE);
        let cap = host.controlled_factory_cap(w, i);
        let Some(eff) = w.state_grid.state_eff.get_mut(i) else { continue };
        if now != w.occupation.state_compliance_owner.get(i).copied().unwrap_or(NONE) {
            *eff = w.st.defines.captured_factory_reset as i32;
        }
        if now != NONE {
            *eff = eff.saturating_add(10).min(cap);
        }
    }
}

pub fn try_daily_production(w: &mut World, host: &dyn EconomyHost) -> Result<(), String> {
    try_daily_production_observed(w, host, &mut |_, _| {})
}

pub fn try_daily_production_observed(
    w: &mut World,
    host: &dyn EconomyHost,
    on_market: &mut dyn FnMut(&World, &[crate::trade::MarketAccount]),
) -> Result<(), String> {
    advance_efficiency(w, host);
    let accounts = crate::trade::settle(w, host);
    on_market(w, &accounts);
    drop(accounts);
    upkeep_and_stock::produce(w, host, true)
}

pub(crate) fn resolved_production_air_models(w: &World, host: &dyn crate::EconomyEquipmentHost) -> HashSet<u32> {
    let service_source = host.aircraft_inventory(w);
    w.production
        .production_lines
        .iter()
        .flatten()
        .filter(|line| {
            line.factories > 0
                && line.design_id != 0
                && matches!(
                    line.equipment_type,
                    EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Scout | EquipmentType::Transport
                )
        })
        .filter(|line| service_source.resolve_model(line.design_id).is_ok_and(|m| m.is_some()))
        .map(|line| line.design_id)
        .collect()
}

pub(crate) fn model_ready(line: &ProductionLine, resolved_air_models: &HashSet<u32>) -> bool {
    line.design_id == 0
        || !matches!(
            line.equipment_type,
            EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Scout | EquipmentType::Transport
        )
        || resolved_air_models.contains(&line.design_id)
}

fn production_with_energy(w: &mut World, host: &dyn EconomyHost, energy: &[[f32; 3]], train_models: &[Vec<Option<u32>>]) {
    reconcile_lend_lease_origins(w);
    let st = &*w.st;
    let powered_ic = st.defines.mil_ic_per_factory_day() as f64;
    let nc = st.n_countries;
    let industry = crate::factory_capacity::industry(w, host, Some(energy));
    let mut dockyards = vec![0i32; nc];
    let hosted_dockyards = host.gie_host_dockyards(w);
    for (c, (slot, off)) in dockyards.iter_mut().zip(&w.buildings.offsite_buildings).enumerate() {
        *slot = off[OFFSITE_DOCK].saturating_add(hosted_dockyards.get(c).copied().unwrap_or(0));
    }
    let mut synthetic_refineries = vec![0i32; nc];
    for i in 0..st.states.len() {
        let c = aoww_world::state_holder(w, i) as usize;
        if let Some(slot) = dockyards.get_mut(c) {
            *slot = slot.saturating_add(w.buildings.state_dock.get(i).copied().unwrap_or(0));
        }
        if let Some(slot) = synthetic_refineries.get_mut(c) {
            *slot = slot.saturating_add(w.buildings.state_refinery.get(i).copied().unwrap_or(0));
        }
    }
    let resolved_air_models = resolved_production_air_models(w, host);
    let mut service_deliveries = Vec::new();
    let mut missile_deliveries = Vec::new();
    let mio_index = crate::mio::mio_line_index(w);
    let mut mio_ic: Vec<(u32, i64)> = Vec::new();
    let mut mio_made: Vec<(u32, usize, i64)> = Vec::new();
    let mut all_made = vec![[0i64; KINDS]; nc];
    let track_lend_lease = lend_lease_tracks_production(w);
    let mut lend_lease_made: Vec<(u16, u8, u32, i64)> = Vec::new();
    let mut conversion_made: Vec<(u16, u32, i64)> = Vec::new();
    let mut aircraft_delta = vec![[0i64; 5]; nc];
    let aircraft_totals: Vec<_> = (0..nc)
        .map(|c| {
            [
                w.pools.fighters.get(c).copied().unwrap_or(0),
                w.pools.cas.get(c).copied().unwrap_or(0),
                w.pools.bombers.get(c).copied().unwrap_or(0),
                w.pools.scouts.get(c).copied().unwrap_or(0),
                w.pools.transports.get(c).copied().unwrap_or(0),
            ]
        })
        .collect();
    let mut conversion_outputs: Vec<(usize, usize, u32, u32, i64, i32)> = Vec::new();

    struct CountryProductionOut {
        c: usize,
        lines: Vec<ProductionLine>,
        stockpile: [i64; KINDS],
        named_stock: EquipmentLots,
        train_stockpile: i64,
        train_inv: EquipmentLots,
        cas_pool: i32,
        aircraft_delta: [i64; 5],
        all_made: [i64; KINDS],
        mio_ic: Vec<(u32, i64)>,
        mio_made: Vec<(u32, usize, i64)>,
        service_deliveries: Vec<(u16, EquipmentType, u32, u32, i32)>,
        missile_deliveries: Vec<(u16, u32, u32)>,
        lend_lease_made: Vec<(u16, u8, u32, i64)>,
        conversion_made: Vec<(u16, u32, i64)>,
        conversion_outputs: Vec<(usize, usize, u32, u32, i64, i32)>,
    }

    let run_country = |c: usize| -> CountryProductionOut {
        let mut lines = w.production.production_lines.get(c).cloned().unwrap_or_default();
        let mut stockpile = w.equipment.stockpiles.get(c).copied().unwrap_or([0; KINDS]);
        let mut named_stock = w.equipment.named_inventory.stock.get(c).cloned().unwrap_or_default();
        let mut train_stockpile = w.equipment.train_stockpiles.get(c).copied().unwrap_or(0);
        let mut train_inv = w.logistics.train_inventory.get(c).cloned().unwrap_or_default();
        let mut cas_pool = w.pools.cas.get(c).copied().unwrap_or(0);
        let mut c_aircraft_delta = [0i64; 5];
        let mut c_all_made = [0i64; KINDS];
        let mut c_mio_ic = Vec::new();
        let mut c_mio_made = Vec::new();
        let mut c_service_deliveries = Vec::new();
        let mut c_missile_deliveries = Vec::new();
        let mut c_lend_lease_made = Vec::new();
        let mut c_conversion_made = Vec::new();
        let mut c_conversion_outputs = Vec::new();
        let mut c_missile_reserved = BTreeMap::<u32, u32>::new();

        let pool = industry.get(c).copied().unwrap_or_default();
        let (cap_c, loss_c, wic_c) = (pool.effective, pool.lost_ic, pool.weighted_ic);
        let ic_per_factory = if cap_c > 0.0 { powered_ic - loss_c / cap_c } else { 0.0 };
        let total_base_ic = cap_c * ic_per_factory;
        let coverage = if total_base_ic > 0.0 { aoww_types::cast::f64_to_f32((wic_c / total_base_ic).clamp(0.0, 1.0)) } else { 1.0 };
        let tech_out = w.research.tech_factory_output.get(c).copied().unwrap_or(0.0);
        let c_mods = w.countries.country_mods.get(c).copied().unwrap_or_default();
        let bonus = (tech_out + c_mods.factory_output + c_mods.factory_powered_output) as f64;
        let tech_mult = (1.0 + energy_scaled_positive_modifier(bonus, coverage)).max(0.0);
        let eff_cap = (800 + aoww_types::cast::f32_to_u16(tech_out * 500.0)).min(1000);
        let output = |factories: f64, efficiency: u16, ic_cost: i64, progress: &mut i64| {
            *progress += aoww_types::cast::f64_to_i64(factories * ic_per_factory * tech_mult * (efficiency as f64 / 1000.0));
            let items = *progress / ic_cost;
            *progress -= items * ic_cost;
            items
        };
        let scale = pool.assignment_scale(&lines);
        let shortage = w.commerce.trade.res_shortage.get(c).copied().unwrap_or([0.0; res::N]);
        let license_speed = crate::licenses::license_line_speed(w, host, c);
        let train_license_speed = crate::licenses::license_train_line_speed(w, host, c);
        let mut conversion_inputs = conversion_inputs(w, CountryId(aoww_types::cast::to_u16(c)));
        let mut conversion_own: BTreeMap<u32, i64> =
            conversion_inputs.keys().map(|&id| (id, conversion_source_pools(w, CountryId(aoww_types::cast::to_u16(c)), id).0)).collect();
        let mut conversion_reserved = [0i64; KINDS];
        let bound_designs: BTreeSet<_> =
            w.equipment.equipment_designs.get(c).into_iter().flatten().filter(|d| d.design_team.is_some()).map(|d| d.id).collect();
        let profiles: Vec<_> = lines
            .iter()
            .zip(train_models.get(c).map_or(&[][..], Vec::as_slice))
            .map(|(line, &train_model)| {
                let mio = mio_index.get(&(aoww_types::cast::to_u16(c), line.id)).copied();
                let bonus = mio.map(|m| (m, crate::mio::mio_production_for_design(w, m, line.equipment_type, line.design_id)));
                let resources = line_resource_cost(w, host, c, line, bonus.map_or(0.0, |(_, b)| b.resource_need));
                let conversion = equipment_conversion(w, CountryId(aoww_types::cast::to_u16(c)), line.id).cloned();
                let conversion_air_source =
                    conversion.as_ref().and_then(|x| equipment_design_any(w, x.source)).and_then(|d| d.kind).and_then(air_index);
                let speed =
                    design_speed(w, host, CountryId(aoww_types::cast::to_u16(c)), line, bonus.map_or(0.0, |(_, b)| b.conversion_speed));
                let model_efficiency_cap = equipment_design_any(w, line.design_id).map_or(0.0, |design| {
                    design.mio_equipment_bonus.get("production_efficiency_cap_factor").copied().unwrap_or(0.0)
                        + effective_equipment_rewards(w, host, CountryId(aoww_types::cast::to_u16(c)), design)
                            .bonus("production_efficiency_cap_factor")
                });
                let production = bonus.map_or(Default::default(), |(_, b)| b);
                let reliability_delta = if let Some(id) = train_model {
                    let base = equipment_design_any(w, id).and_then(|d| d.equipment_stat("reliability")).unwrap_or(0.0);
                    aoww_types::cast::f64_to_i32(
                        (base * production.reliability as f64 * 1_000_000.0).round().clamp(-1_000_000.0, i32::MAX as f64),
                    )
                } else {
                    production_batch_reliability_delta(
                        w,
                        host,
                        CountryId(aoww_types::cast::to_u16(c)),
                        line.equipment_type,
                        line.design_id,
                        mio,
                        production,
                    )
                };
                (
                    (line_profile(w, host, c, line).0, resources),
                    production_line_technology_ready(w, host, CountryId(aoww_types::cast::to_u16(c)), line)
                        && conversion_line_ready(w, CountryId(aoww_types::cast::to_u16(c)), line.id),
                    bonus,
                    conversion,
                    speed,
                    model_efficiency_cap,
                    reliability_delta,
                    train_model,
                    conversion_air_source,
                )
            })
            .collect();
        for (
            line,
            (
                (ic_cost, cost),
                technology_ready,
                mio,
                conversion,
                speed,
                model_efficiency_cap,
                reliability_delta,
                train_model,
                conversion_air_source,
            ),
        ) in lines.iter_mut().zip(profiles)
        {
            let bonus = mio.map(|(_, b)| b).unwrap_or_default();
            let ic_cost = adjusted_ic_cost(ic_cost, bonus.cost);
            let eff_cap = aoww_types::cast::f64_to_u16(
                ((eff_cap as f64) * (1.0 + bonus.efficiency_cap as f64 + model_efficiency_cap)).round().clamp(0.0, 1000.0),
            );
            let country = c_mods;
            let eff_step = aoww_types::cast::f64_to_u16(
                (10.0 * (1.0 + bonus.efficiency_gain as f64 + country.production_efficiency_gain as f64)).round().max(0.0),
            );
            let penalty_step = aoww_types::cast::f64_to_u16(
                (50.0 * (1.0 + bonus.resource_penalty as f64 + country.production_lack_of_resource_penalty as f64))
                    .round()
                    .clamp(0.0, 500.0),
            );
            if line.factories > 0 && technology_ready && model_ready(line, &resolved_air_models) {
                line.efficiency = (line.efficiency + eff_step).min(eff_cap.max(line.efficiency.min(eff_cap)));
                // Engine rule: the penalty the line works towards is the worst shortage among the resources it
                // uses (in per mille, at most 500), reached at `penalty_step` a day and left at 50 a day.
                let worst = cost.iter().zip(&shortage).filter(|&(&c_val, _)| c_val > 0.0).map(|(_, &s_val)| s_val).fold(0.0f32, f32::max);
                let target = aoww_types::cast::f64_to_u16((f64::from(worst) * 1000.0).round().clamp(0.0, 500.0));
                line.penalty = if line.penalty < target {
                    (line.penalty + penalty_step).min(target)
                } else {
                    line.penalty.saturating_sub(50).max(target)
                };
                let mut working =
                    line.factories as f64 * scale * (1.0 - line.penalty as f64 / 1000.0) * (1.0 + bonus.capacity as f64).max(0.0) * speed;
                let mut conversion_funded_ic = None;
                if let Some(conversion) = &conversion {
                    let available = conversion_inputs
                        .get(&conversion.source)
                        .copied()
                        .unwrap_or(0)
                        .max(0)
                        .min(aoww_types::cast::to_i64((u64::MAX - conversion.converted).min(i64::MAX as u64)));
                    let mut limit = line.remaining.map_or(available, |n| available.min(n as i64));
                    if let Some(slot) = line.equipment_type.stock_slot() {
                        let stock_c = stockpile.get(slot).copied().unwrap_or(0);
                        let res_slot = conversion_reserved.get(slot).copied().unwrap_or(0);
                        let space = i64::MAX.saturating_sub(stock_c).saturating_sub(res_slot);
                        limit = limit.min(space.saturating_add(conversion_own.get(&conversion.source).copied().unwrap_or(0)));
                    } else if let Some(index) = air_index(line.equipment_type) {
                        let air_tot = aircraft_totals.get(c).and_then(|r| r.get(index).copied()).unwrap_or(0);
                        let air_del = c_aircraft_delta.get(index).copied().unwrap_or(0);
                        let space = i32::MAX as i64 - air_tot as i64 - air_del;
                        limit = limit.min(space + if conversion_air_source == Some(index) { available } else { 0 });
                    }
                    if limit <= 0 {
                        continue;
                    }
                    let daily_ic = working * ic_per_factory * tech_mult * (line.efficiency as f64 / 1000.0);
                    let completed_ic = limit as i128 * ic_cost as i128;
                    let needed_exact = (completed_ic - line.progress as i128).max(0);
                    let needed_ic = needed_exact as f64;
                    if completed_ic <= i64::MAX as i128 && aoww_types::cast::f64_to_i64(daily_ic) as i128 >= needed_exact {
                        conversion_funded_ic = Some(aoww_types::cast::to_i64(needed_exact));
                    }
                    if daily_ic > 0.0 {
                        working *= (needed_ic / daily_ic).min(1.0);
                    }
                }
                working *= category_speed(line, &license_speed, train_license_speed);
                if let Some((m, _)) = mio {
                    c_mio_ic
                        .push((m, aoww_types::cast::f64_to_i64(working * ic_per_factory * tech_mult * (line.efficiency as f64 / 1000.0))));
                }
                let mut made = if let Some(funded) = conversion_funded_ic {
                    line.progress += funded;
                    let made = line.progress / ic_cost;
                    line.progress -= made * ic_cost;
                    made
                } else {
                    output(working, line.efficiency, ic_cost, &mut line.progress)
                };
                if let Some(conversion) = &conversion {
                    if let Some(remaining) = line.remaining {
                        made = made.min(remaining as i64);
                    }
                    if let Some(slot) = line.equipment_type.stock_slot() {
                        let stock_c = stockpile.get(slot).copied().unwrap_or(0);
                        let res_slot = conversion_reserved.get(slot).copied().unwrap_or(0);
                        let space = i64::MAX.saturating_sub(stock_c).saturating_sub(res_slot);
                        made = made.min(space.saturating_add(conversion_own.get(&conversion.source).copied().unwrap_or(0)));
                    } else if let Some(index) = air_index(line.equipment_type) {
                        let available = conversion_inputs.get(&conversion.source).copied().unwrap_or(0).max(0);
                        let air_tot = aircraft_totals.get(c).and_then(|r| r.get(index).copied()).unwrap_or(0);
                        let air_del = c_aircraft_delta.get(index).copied().unwrap_or(0);
                        let space = i32::MAX as i64 - air_tot as i64 - air_del;
                        made = made.min((space + if conversion_air_source == Some(index) { available } else { 0 }).max(0));
                    }
                    made = conversion.cap_items(made, &mut conversion_inputs);
                }
                let space = if let Some(slot) = line.equipment_type.stock_slot() {
                    if conversion.is_some() {
                        made
                    } else {
                        let stock_c = stockpile.get(slot).copied().unwrap_or(0);
                        let res_slot = conversion_reserved.get(slot).copied().unwrap_or(0);
                        i64::MAX.saturating_sub(stock_c).saturating_sub(res_slot)
                    }
                } else if let Some(index) = air_index(line.equipment_type) {
                    let air_tot = aircraft_totals.get(c).and_then(|r| r.get(index).copied()).unwrap_or(0);
                    let air_del = c_aircraft_delta.get(index).copied().unwrap_or(0);
                    i32::MAX as i64 - air_tot as i64 - air_del + if conversion_air_source == Some(index) { made } else { 0 }
                } else {
                    match line.equipment_type {
                        kind if is_missile_kind(kind) => {
                            u32::MAX as i64
                                - w.strategic.missile_stock.get(c).and_then(|m| m.get(&line.design_id).copied()).unwrap_or(0) as i64
                                - c_missile_reserved.get(&line.design_id).copied().unwrap_or(0) as i64
                        }
                        EquipmentType::Fighter => i32::MAX as i64 - w.pools.fighters.get(c).copied().unwrap_or(0).max(0) as i64,
                        EquipmentType::Cas => i32::MAX as i64 - w.pools.cas.get(c).copied().unwrap_or(0).max(0) as i64,
                        EquipmentType::Bomber => i32::MAX as i64 - w.pools.bombers.get(c).copied().unwrap_or(0).max(0) as i64,
                        EquipmentType::Scout => i32::MAX as i64 - w.pools.scouts.get(c).copied().unwrap_or(0).max(0) as i64,
                        EquipmentType::Transport => i32::MAX as i64 - w.pools.transports.get(c).copied().unwrap_or(0).max(0) as i64,
                        _ => i64::MAX.saturating_sub(train_stockpile),
                    }
                };
                made = made.min(space.max(0));
                if let Some(remaining) = &mut line.remaining {
                    made = made.min(*remaining as i64);
                    *remaining -= aoww_types::cast::to_u32(made);
                    if *remaining == 0 {
                        line.factories = 0;
                        line.progress = 0;
                    }
                }
                if let Some(conversion) = &conversion
                    && made > 0
                {
                    c_conversion_made.push((aoww_types::cast::to_u16(c), line.id, made));
                    let own = conversion_own.entry(conversion.source).or_default();
                    let removed = made.min(*own);
                    *own -= removed;
                    if let Some(slot) = line.equipment_type.stock_slot() {
                        if let Some(res_slot) = conversion_reserved.get_mut(slot) {
                            *res_slot += made - removed;
                        }
                        c_conversion_outputs.push((c, slot, line.design_id, line.id, made, reliability_delta));
                    }
                }
                if made > 0
                    && let Some(index) = air_index(line.equipment_type)
                {
                    if let Some(slot) = c_aircraft_delta.get_mut(index) {
                        *slot += made;
                    }
                    if let Some(source_index) = conversion_air_source
                        && let Some(slot) = c_aircraft_delta.get_mut(source_index)
                    {
                        *slot -= made;
                    }
                    if conversion.is_none() {
                        c_service_deliveries.push((
                            aoww_types::cast::to_u16(c),
                            line.equipment_type,
                            line.design_id,
                            aoww_types::cast::to_u32(made),
                            reliability_delta,
                        ));
                    }
                }
                if made > 0 && is_missile_kind(line.equipment_type) {
                    *c_missile_reserved.entry(line.design_id).or_default() += aoww_types::cast::to_u32(made);
                    c_missile_deliveries.push((aoww_types::cast::to_u16(c), line.design_id, aoww_types::cast::to_u32(made)));
                }
                if track_lend_lease && made > 0 {
                    c_lend_lease_made.push((aoww_types::cast::to_u16(c), line.equipment_type as u8, line.design_id, made));
                }
                match line.equipment_type.stock_slot() {
                    Some(slot) => {
                        let accepted = if conversion.is_some() {
                            made
                        } else {
                            let stock_c = stockpile.get(slot).copied().unwrap_or(0);
                            made.min(i64::MAX.saturating_sub(stock_c))
                        };
                        if let Some(slot_made) = c_all_made.get_mut(slot) {
                            *slot_made += accepted;
                        }
                        if let Some((m, _)) = mio
                            && accepted > 0
                            && !bound_designs.contains(&line.design_id)
                        {
                            c_mio_made.push((m, slot, accepted));
                        }
                        if conversion.is_none() {
                            if let Some(stock_c) = stockpile.get_mut(slot) {
                                *stock_c += accepted;
                            }
                            if line.design_id != 0 && accepted > 0 {
                                *named_stock.0.entry(line.design_id).or_default() += accepted;
                            }
                            if accepted > 0 && reliability_delta != 0 {
                                let model = if line.design_id == 0 {
                                    BatchModel::Anonymous(aoww_types::cast::to_u8(slot))
                                } else {
                                    BatchModel::Named(line.design_id)
                                };
                                *named_stock
                                    .2
                                    .entry(EquipmentBatchKey { model, origin: None, reliability_delta_ppm: reliability_delta })
                                    .or_default() += accepted;
                            }
                        }
                    }
                    None if line.equipment_type == EquipmentType::Train => {
                        train_stockpile += made;
                        if let Some(id) = train_model
                            && made > 0
                        {
                            *train_inv.0.entry(id).or_default() += made;
                            if reliability_delta != 0 {
                                *train_inv
                                    .2
                                    .entry(EquipmentBatchKey {
                                        model: BatchModel::Named(id),
                                        origin: None,
                                        reliability_delta_ppm: reliability_delta,
                                    })
                                    .or_default() += made;
                            }
                        }
                    }
                    None if is_missile_kind(line.equipment_type) => {}
                    None if air_index(line.equipment_type).is_some() => {}
                    None => {
                        cas_pool += aoww_types::cast::to_i32(made);
                    }
                }
            }
        }
        CountryProductionOut {
            c,
            lines,
            stockpile,
            named_stock,
            train_stockpile,
            train_inv,
            cas_pool,
            aircraft_delta: c_aircraft_delta,
            all_made: c_all_made,
            mio_ic: c_mio_ic,
            mio_made: c_mio_made,
            service_deliveries: c_service_deliveries,
            missile_deliveries: c_missile_deliveries,
            lend_lease_made: c_lend_lease_made,
            conversion_made: c_conversion_made,
            conversion_outputs: c_conversion_outputs,
        }
    };

    let alive_countries: Vec<usize> = (0..nc).filter(|&c| w.alive.get(c).copied().unwrap_or(false)).collect();
    let country_outs: Vec<CountryProductionOut> =
        if rayon::current_num_threads() > 1 && aoww_types::parallel::PRODUCTION_COUNTRIES.open(alive_countries.len()) {
            alive_countries.into_par_iter().map(run_country).collect()
        } else {
            alive_countries.into_iter().map(run_country).collect()
        };
    for out in country_outs {
        let c = out.c;
        if let Some(slot) = w.production.production_lines.get_mut(c) {
            *slot = out.lines;
        }
        if let Some(slot) = w.equipment.stockpiles.get_mut(c) {
            *slot = out.stockpile;
        }
        if let Some(slot) = w.equipment.named_inventory.stock.get_mut(c) {
            *slot = out.named_stock;
        }
        if let Some(slot) = w.equipment.train_stockpiles.get_mut(c) {
            *slot = out.train_stockpile;
        }
        if let Some(slot) = w.logistics.train_inventory.get_mut(c) {
            *slot = out.train_inv;
        }
        if let Some(slot) = w.pools.cas.get_mut(c) {
            *slot = out.cas_pool;
        }
        if let Some(slot) = aircraft_delta.get_mut(c) {
            *slot = out.aircraft_delta;
        }
        if let Some(slot) = all_made.get_mut(c) {
            *slot = out.all_made;
        }
        mio_ic.extend(out.mio_ic);
        mio_made.extend(out.mio_made);
        service_deliveries.extend(out.service_deliveries);
        missile_deliveries.extend(out.missile_deliveries);
        lend_lease_made.extend(out.lend_lease_made);
        conversion_made.extend(out.conversion_made);
        conversion_outputs.extend(out.conversion_outputs);
    }
    let conversion_origins = settle_equipment_conversions(w, host, &conversion_made).unwrap_or_default();
    for (values, index) in [
        (&mut w.pools.fighters, 0),
        (&mut w.pools.cas, 1),
        (&mut w.pools.bombers, 2),
        (&mut w.pools.scouts, 3),
        (&mut w.pools.transports, 4),
    ] {
        for (v, delta_row) in values.iter_mut().zip(&aircraft_delta) {
            let d = delta_row.get(index).copied().unwrap_or(0);
            *v = i32::try_from(*v as i64 + d).unwrap_or(i32::MAX);
        }
    }
    for (c, slot, target, line, made, delta) in conversion_outputs {
        if let Some(stock_c) = w.equipment.stockpiles.get_mut(c).and_then(|r| r.get_mut(slot)) {
            *stock_c = stock_c.checked_add(made).unwrap_or(i64::MAX);
        }
        if let Some(inv_c) = w.equipment.named_inventory.stock.get_mut(c) {
            let count = inv_c.0.entry(target).or_default();
            *count = count.checked_add(made).unwrap_or(i64::MAX);
            let mut baseline = made;
            for (&(_, _, _, sender), &pieces) in conversion_origins
                .range((aoww_types::cast::to_u16(c), line, target, 0)..=(aoww_types::cast::to_u16(c), line, target, u16::MAX))
            {
                *inv_c.1.entry((target, sender)).or_default() += pieces;
                baseline -= pieces;
                if delta != 0 {
                    *inv_c
                        .2
                        .entry(EquipmentBatchKey { model: BatchModel::Named(target), origin: Some(sender), reliability_delta_ppm: delta })
                        .or_default() += pieces;
                }
            }
            if delta != 0 && baseline > 0 {
                *inv_c
                    .2
                    .entry(EquipmentBatchKey { model: BatchModel::Named(target), origin: None, reliability_delta_ppm: delta })
                    .or_default() += baseline;
            }
        }
    }
    for (owner, design, made) in missile_deliveries {
        host.add_produced_missiles(w, CountryId(owner), design, made);
    }
    if track_lend_lease {
        note_lend_lease_model_production(w, &lend_lease_made);
    }
    crate::mio::mix_mio_shares(w, host, &mio_made, &all_made);
    reconcile_lend_lease_origins(w);
    let coverages: Vec<f32> = energy.iter().map(|r| r[2]).collect();
    mio_ic.extend(host.naval_work_day_with_energy_coverages(w, &dockyards, &coverages));
    crate::mio::earn_mio_funds(w, &mio_ic);
    for c in 0..nc {
        let mil = industry.get(c).map_or(0, |p| p.count);
        let docks = dockyards
            .get(c)
            .copied()
            .unwrap_or(0)
            .saturating_sub(aoww_types::cast::to_i32(w.naval.dockyards_used.get(c).copied().unwrap_or(0)))
            .max(0);
        let alive = w.alive.get(c).copied().unwrap_or(false);
        if docks > 0 && alive {
            let abstract_fixture = w.st.naval_catalog.hulls.is_empty();
            let d_ship = if abstract_fixture { docks / 2 } else { 0 };
            let d_sub = if abstract_fixture { docks * 3 / 10 } else { 0 };
            let d_convoy = (docks - d_ship - d_sub).max(1);
            if let Some(progress) = w.naval.progress.get_mut(c) {
                progress[0] += d_ship;
                progress[1] += d_sub;
                progress[2] += d_convoy;
                if abstract_fixture {
                    if let Some(ships_c) = w.pools.ships.get_mut(c) {
                        *ships_c += progress[0] / 20;
                    }
                    progress[0] %= 20;
                    if let Some(subs_c) = w.pools.submarines.get_mut(c) {
                        *subs_c += progress[1] / 10;
                    }
                    progress[1] %= 10;
                }
                if let Some(convoys_c) = w.pools.convoys.get_mut(c) {
                    *convoys_c += progress[2] / 4;
                }
                progress[2] %= 4;
            }
        }
        if alive {
            let exported = w.commerce.trade.res_exported.get(c).map_or(0, |r| r[res::OIL] as i64);
            let imported = w.commerce.trade.res_imported.get(c).map_or(0, |r| r[res::OIL] as i64);
            let net_oil =
                (i64::from(w.commerce.trade.res_production.get(c).and_then(|r| r.get(res::OIL)).copied().unwrap_or(0)) - exported).max(0)
                    + imported;
            let syn_ref = synthetic_refineries.get(c).copied().unwrap_or(0) as f64;
            let synthetic = aoww_types::cast::f64_to_i64(
                (syn_ref * 48.0 * (1.0 + w.countries.country_mods.get(c).map_or(0.0, |m| f64::from(m.production_oil_factor))).max(0.0))
                    .round(),
            );
            let daily_fuel = net_oil * crate::trade::FUEL_PER_OIL + synthetic + mil as i64 * 2;
            let daily_fuel = scaled_fuel_gain(w, c, daily_fuel);
            let cap = fuel_capacity(w, c);
            if let Some(fuel_c) = w.pools.fuel.get_mut(c) {
                *fuel_c = (*fuel_c + daily_fuel).min(cap);
            }
        }
    }
    if let Err(e) = host.receive_service_production_batch_with_properties(w, &service_deliveries) {
        host.diag(&format!("aircraft production intake refused: {e}"));
    }
}

#[test]
fn trade_and_production_require_a_resolved_named_air_model() {
    let mut line = ProductionLine { equipment_type: EquipmentType::Fighter, design_id: 7, ..Default::default() };
    assert!(!model_ready(&line, &HashSet::new()));
    assert!(model_ready(&line, &HashSet::from([7])));
    line.design_id = 0;
    assert!(model_ready(&line, &HashSet::new()));
}
