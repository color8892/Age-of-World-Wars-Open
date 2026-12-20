//! Country production planning. Observe force and resource needs before
//! assigning unreserved factories in stable country and line order.
use crate::equipment_designs::{line_profile, line_resource_cost, production_line_technology_ready};
use crate::equipment_families::family_production_shares;
use crate::production_allocation::{allocate_factories, apply_min_factories, factory_work_per_item, strategy_role_kind};
use crate::{CountryId, EconomyHost, EquipmentType, KINDS, ProductionLine, Reserves, World, res};
use aoww_economy::production::production_shares_for;
use aoww_types::ai_rules;

#[derive(Default, Clone)]
struct ForceDemand {
    divisions: i64,
    used: [i64; KINDS],
    /// The equipment of the division the country will raise next, which its stock must cover.
    planned: [i64; KINDS],
    planes: i64,
}

/// Each fielded or training division contributes one template's requirement.
/// Count first so each distinct template is priced once even in very large armies.
fn force_demand(w: &World) -> Vec<ForceDemand> {
    let mut forces = vec![ForceDemand::default(); w.st.n_countries];
    let templates = &w.training_state.templates;
    let mut counts: Vec<_> = templates.iter().map(|ts| vec![0i64; ts.len()]).collect();
    for d in &w.divisions {
        if let Some(force) = forces.get_mut(d.owner.index()) {
            force.divisions = force.divisions.saturating_add(1);
        }
        if let Some(n) = counts.get_mut(d.owner.index()).and_then(|ts| ts.get_mut(d.template_id as usize)) {
            *n = n.saturating_add(1);
        }
    }
    for (c, ((force, counts), templates)) in forces.iter_mut().zip(counts.iter_mut()).zip(templates).enumerate() {
        for order in w.training_state.training.get(c).into_iter().flatten() {
            if let Some(n) = counts.get_mut(order.template_id as usize) {
                *n = n.saturating_add(1);
            }
        }
        for (&n, t) in counts.iter().zip(templates).filter(|(n, _)| **n > 0) {
            for (slot, amount) in force.used.iter_mut().zip(t.equipment_costs_from(&w.st.unit_data)) {
                *slot = slot.saturating_add(amount.saturating_mul(n));
            }
        }
    }
    for wing in &w.air.wings {
        if let Some(force) = forces.get_mut(wing.owner as usize) {
            force.planes = force.planes.saturating_add(i64::from(wing.count));
        }
    }
    forces
}

/// Only open-ended category lines are discretionary: anonymous ones, and a tank line on a design
/// the AI made itself (`ai`: those design IDs). Scripted and player designs and finite script
/// orders retain their assigned work and progress.
fn discretionary(line: &ProductionLine, ai: &[u32]) -> bool {
    line.remaining.is_none() && (line.design_id == 0 || (line.equipment_type == EquipmentType::Tanks && ai.contains(&line.design_id)))
}

/// The tank designs `country` made through `ensure_tank_design`.
fn ai_tank_ids(w: &World, c: usize) -> Vec<u32> {
    w.equipment
        .equipment_designs
        .get(c)
        .into_iter()
        .flatten()
        .filter(|d| d.kind == Some(EquipmentType::Tanks) && d.name.starts_with(crate::ai_tank_design::AI_DESIGN_PREFIX))
        .map(|d| d.id)
        .collect()
}

/// The design that stands behind a tank line when no anonymous tank model can be built.
fn tank_design(w: &World, host: &dyn EconomyHost, owner: CountryId) -> Option<(u32, i64)> {
    let anonymous = ProductionLine {
        id: 0,
        equipment_type: EquipmentType::Tanks,
        factories: 1,
        efficiency: 0,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    };
    if production_line_technology_ready(w, host, owner, &anonymous) {
        return None;
    }
    crate::ai_tank_design::best_tank_design(w, host, owner).map(|d| (d.id, d.effective_ic_cost()))
}

/// Whether the AI can put factories on a category line of this kind.
fn kind_ready(w: &World, host: &dyn EconomyHost, owner: CountryId, kind: EquipmentType) -> bool {
    let probe =
        ProductionLine { id: 0, equipment_type: kind, factories: 1, efficiency: 0, progress: 0, penalty: 0, design_id: 0, remaining: None };
    production_line_technology_ready(w, host, owner, &probe) || (kind == EquipmentType::Tanks && tank_design(w, host, owner).is_some())
}

/// Keep line efficiency when reusing a category. New lines use the country-adjusted starting efficiency.
pub fn rebalance(w: &mut World, host: &dyn EconomyHost) {
    rebalance_for(w, host, &[]);
}

/// `recruits[c]` is the equipment of the division country `c` will raise next (empty: none).
pub fn rebalance_for(w: &mut World, host: &dyn EconomyHost, recruits: &[[i64; KINDS]]) {
    let st = w.st.clone();
    let mil = crate::factory_capacity::industry(w, host, None);
    let mut forces = force_demand(w);
    for (force, kit) in forces.iter_mut().zip(recruits) {
        force.planned = *kit;
    }
    let reserves = aoww_world::shared_reads::reserves(w);
    let manufacturers = crate::mio::mio_line_index(w);
    for (c, force) in forces.iter().enumerate() {
        if !w.alive.get(c).copied().unwrap_or(false) || w.production.production_manual.get(c).copied().unwrap_or(true) {
            continue;
        }
        if st.ai_legacy.get(c).copied().unwrap_or(0) & ai_rules::PRODUCTION == 0 {
            crate::ai_tank_design::ensure_tank_design(w, host, CountryId(aoww_types::cast::to_u16(c)));
        }
        let ai = ai_tank_ids(w, c);
        let res_row = w.research.researched.get(c);
        let full_range = st.major.get(c).copied().unwrap_or(false)
            || st.armor_techs.iter().any(|&t| res_row.and_then(|r| r.get(t as usize)).copied().unwrap_or(false));
        // Scripted and finite lines retain their requested factories. The AI
        // distributes the remainder across its aggregate category lines.
        let reserved = w
            .production
            .production_lines
            .get(c)
            .map_or(0u32, |lines| lines.iter().filter(|l| !discretionary(l, &ai)).fold(0u32, |sum, l| sum.saturating_add(l.factories)));
        let pool = mil.get(c).copied().unwrap_or_default();
        let budget = pool.count.saturating_sub(reserved);
        let scale = if pool.count == 0 { 0.0 } else { (pool.effective / f64::from(pool.count)).clamp(0.0, 1.0) };
        let preferences = strategy_production_preferences(w, host, CountryId(aoww_types::cast::to_u16(c)));
        let shares = if st.ai_legacy.get(c).copied().unwrap_or(0) & ai_rules::PRODUCTION != 0 {
            family_production_shares(w, c, production_shares_for(full_range, budget, [false; 3]))
        } else {
            planned_production_shares(
                w,
                host,
                force,
                CountryId(aoww_types::cast::to_u16(c)),
                budget,
                &preferences.factors,
                &manufacturers,
                scale,
                reserves.get(c).copied().unwrap_or_default(),
            )
        };
        let shares = producible_shares(w, host, CountryId(aoww_types::cast::to_u16(c)), shares);
        let shares = if st.ai_legacy.get(c).copied().unwrap_or(0) & ai_rules::PRODUCTION != 0 {
            shares
        } else {
            let mut shares = shares;
            moderate_steel_expansion(w, host, c, &mut shares, &manufacturers, scale);
            apply_min_factories(
                |line| kind_ready(w, host, CountryId(aoww_types::cast::to_u16(c)), line.equipment_type),
                shares,
                &preferences.min_factories,
            )
        };
        let start = crate::factory_capacity::production_start_efficiency(w, c);
        let tank_design_of = tank_design(w, host, CountryId(aoww_types::cast::to_u16(c)));
        let Some(lines) = w.production.production_lines.get_mut(c) else { continue };
        for line in lines.iter_mut().filter(|l| discretionary(l, &ai)) {
            line.factories = 0;
        }
        for (equipment_type, factories) in shares {
            let design = if equipment_type == EquipmentType::Tanks { tank_design_of } else { None };
            match lines.iter_mut().find(|l| discretionary(l, &ai) && l.equipment_type == equipment_type) {
                Some(line) => {
                    line.factories = factories;
                    if let Some((id, _)) = design.filter(|&(id, _)| id != line.design_id) {
                        // A new model starts at the country's starting efficiency with no progress.
                        line.design_id = id;
                        line.efficiency = start;
                        line.progress = 0;
                    }
                }
                None => {
                    lines.push(ProductionLine {
                        id: w.production.next_line_id,
                        equipment_type,
                        factories,
                        efficiency: start,
                        progress: 0,
                        penalty: 0,
                        design_id: design.map_or(0, |(id, _)| id),
                        remaining: None,
                    });
                    w.production.next_line_id += 1;
                }
            }
        }
    }
}

/// The production preferences the data's AI strategy plans give a country now.
#[derive(Default)]
struct ProductionPreferences {
    factors: Vec<(EquipmentType, i32)>,
    min_factories: Vec<(EquipmentType, u32)>,
}

/// Engine rule: the `equipment_production_factor` and `equipment_production_min_factories`
/// entries of every AI strategy plan whose `allowed` and `enable` hold for the country (`abort`
/// is not modelled). Factors of one kind add up; of several minimums the largest stands.
fn strategy_production_preferences(w: &World, host: &dyn EconomyHost, owner: CountryId) -> ProductionPreferences {
    let mut out = ProductionPreferences::default();
    let holds = |s: &Option<aoww_script::Script>| s.as_ref().is_none_or(|s| host.script_trigger(w, s, owner) == Some(true));
    let kind = |p: &aoww_data::game_rules::ProductionPreference| {
        if p.archetype { w.st.equipment.kind_of(&p.id) } else { strategy_role_kind(&p.id) }
    };
    for plan in &w.st.game_rules.production_strategies {
        if !holds(&plan.allowed) || !holds(&plan.enable) {
            continue;
        }
        for p in &plan.factors {
            if let Some(k) = kind(p) {
                out.factors.push((k, p.value));
            }
        }
        for p in &plan.min_factories {
            if let Some(k) = kind(p) {
                let n = aoww_types::cast::to_u32(p.value.max(0));
                match out.min_factories.iter_mut().find(|(have, _)| *have == k) {
                    Some(slot) => slot.1 = slot.1.max(n),
                    None => out.min_factories.push((k, n)),
                }
            }
        }
    }
    out
}

/// With no gap, a kind is stored up to this many times its wanted stock.
const FULL_STORE: f64 = 2.0;

/// The aircraft kinds the land-based plane want is shared among.
const LAND_PLANES: [EquipmentType; 3] = [EquipmentType::Fighter, EquipmentType::Cas, EquipmentType::Bomber];

/// Engine rule: the AI's military factories follow what its army lacks, with every weight from
/// the data. Land equipment: the stock it wants is `NAI.PRODUCTION_EQUIPMENT_SURPLUS_FACTOR` of
/// the kit its fielded and training divisions use, plus the kit of the division it will raise next, whose missing pieces get as many factories as all the other gaps together. Trains: the railways' need plus that surplus.
/// Aircraft: `NAI.WANTED_LAND_PLANES_PER_DIVISION` for each division, less the planes in its
/// wings and reserve, shared among fighters, CAS and bombers by their strategy weights. Each gap
/// is priced at its line's cost and scaled by the strategy plans' `equipment_production_factor`
/// (`+20` is a fifth more); the factories go out in proportion (largest remainder, ties to the
/// earlier kind). With no gap at all, the kit in use sets the proportions among kinds whose store
/// is not yet full. Only lines that can
/// produce count; with none, infantry weapons take the factories.
fn planned_production_shares(
    w: &World,
    host: &dyn EconomyHost,
    force: &ForceDemand,
    owner: CountryId,
    budget: u32,
    factors: &[(EquipmentType, i32)],
    manufacturers: &std::collections::BTreeMap<(u16, u32), u32>,
    scale: f64,
    reserve: Reserves,
) -> Vec<(EquipmentType, u32)> {
    let c = owner.index();
    let ai = ai_tank_ids(w, c);
    if budget == 0 {
        return Vec::new();
    }
    let ForceDemand { used, planned, divisions, .. } = *force;
    let d = &w.st.defines;
    let surplus = f64::from(d.ai_production_surplus_factor);
    let weight =
        |kind: EquipmentType| -> i64 { (100 + factors.iter().filter(|(k, _)| *k == kind).map(|&(_, f)| i64::from(f)).sum::<i64>()).max(0) };
    let ready = |kind: EquipmentType| -> Option<i64> {
        let probe = ProductionLine {
            id: 0,
            equipment_type: kind,
            factories: 1,
            efficiency: 0,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        };
        if !production_line_technology_ready(w, host, owner, &probe) {
            // A modular tank chassis is built from the AI's own design.
            let (_, ic) = tank_design(w, host, owner).filter(|_| kind == EquipmentType::Tanks)?;
            return factory_work_per_item(ic, Default::default());
        }
        let (ic, _) = line_profile(w, host, c, &probe);
        let bonus = w
            .production
            .production_lines
            .get(c)
            .into_iter()
            .flatten()
            .find(|l| discretionary(l, &ai) && l.equipment_type == kind)
            .and_then(|l| manufacturers.get(&(owner.raw(), l.id)))
            .map(|&m| crate::mio::mio_production_for_design(w, m, kind, 0))
            .unwrap_or_default();
        factory_work_per_item(ic, bonus)
    };
    // (kind, gap in pieces, piece cost); the gap already carries the strategy weight as a percentage.
    let mut gaps: Vec<(EquipmentType, i64, i64)> = Vec::new();
    let stock = w.equipment.stockpiles.get(c).copied().unwrap_or([0; KINDS]);
    for (slot, kind) in EquipmentType::LAND.into_iter().enumerate() {
        let Some(ic) = ready(kind) else { continue };
        let reserve = aoww_types::cast::f64_to_i64((used.get(slot).copied().unwrap_or(0) as f64 * surplus).ceil());
        let target = reserve.saturating_add(planned.get(slot).copied().unwrap_or(0));
        let gap = target.saturating_sub(stock.get(slot).copied().unwrap_or(0)).max(0);
        gaps.push((kind, gap.saturating_mul(weight(kind)), ic));
    }
    if let Some(ic) = ready(EquipmentType::Train) {
        let need = f64::from(w.logistics.train_need.get(c).copied().unwrap_or(0.0).max(0.0));
        let target = aoww_types::cast::f64_to_i64((need * (1.0 + surplus)).ceil());
        let gap = target.saturating_sub(w.equipment.train_stockpiles.get(c).copied().unwrap_or(0)).max(0);
        gaps.push((EquipmentType::Train, gap.saturating_mul(weight(EquipmentType::Train)), ic));
    }
    let have_planes: i64 =
        force.planes + i64::from(reserve.fighters.max(0)) + i64::from(reserve.cas.max(0)) + i64::from(reserve.bombers.max(0));
    let plane_gap = aoww_types::cast::f64_to_i64((divisions as f64 * f64::from(d.ai_wanted_planes_per_division)).ceil())
        .saturating_sub(have_planes)
        .max(0);
    let air: Vec<(EquipmentType, i64, i64)> = LAND_PLANES.into_iter().filter_map(|k| ready(k).map(|ic| (k, weight(k), ic))).collect();
    let air_weight: i64 = air.iter().map(|&(_, wt, _)| wt).sum();
    if air_weight > 0 {
        for (kind, wt, ic) in air {
            // The want splits by weight; the gap then carries the full percentage scale.
            gaps.push((kind, plane_gap.saturating_mul(wt).saturating_mul(100) / air_weight, ic));
        }
    }
    // Engine rule: a country with the paratrooper technology wants transports for one airborne
    // operation and its losses (one and a half times `paradrop_min_planes`), less those it has.
    let mut transports_short = false;
    if aoww_world::helpers::paratroopers_researched(w, c)
        && let Some(ic) = ready(EquipmentType::Transport)
    {
        let held: i64 = w
            .air
            .wings
            .iter()
            .filter(|a| usize::from(a.owner) == c && a.wing_type == aoww_world::types::AirWingType::Transport)
            .map(|a| i64::from(a.count))
            .sum::<i64>()
            + i64::from(reserve.transports.max(0));
        let wanted = i64::from(d.paradrop_min_planes.max(1)).saturating_mul(3) / 2;
        let gap = wanted.saturating_sub(held).max(0);
        transports_short = gap > 0;
        gaps.push((EquipmentType::Transport, gap.saturating_mul(weight(EquipmentType::Transport)), ic));
    }
    let mut scores: Vec<(EquipmentType, u128)> =
        gaps.iter().map(|&(k, gap, ic)| (k, u128::try_from(gap).unwrap_or(0) * u128::try_from(ic).unwrap_or(0))).collect();
    if scores.iter().all(|&(_, s)| s == 0) {
        // Engine rule: with no gap, keep building only what is still short of `FULL_STORE` times
        // the wanted stock. A country with no kit in use stores rifles for one new division.
        let infantry = |costs: [i64; KINDS]| costs.first().copied().unwrap_or(0);
        let new_division = w
            .training_state
            .templates
            .get(c)
            .into_iter()
            .flatten()
            .map(|t| infantry(t.equipment_costs_from(&w.st.unit_data)))
            .max()
            .unwrap_or(0);
        if used.iter().all(|&u| u <= 0) && new_division > 0 && infantry(stock) >= new_division {
            return Vec::new();
        }
        let full = |slot: usize| {
            let used = used.get(slot).copied().unwrap_or(0);
            let planned = planned.get(slot).copied().unwrap_or(0);
            used > 0 && stock.get(slot).copied().unwrap_or(0) as f64 >= (used as f64 * surplus + planned as f64) * FULL_STORE
        };
        scores = EquipmentType::LAND
            .into_iter()
            .enumerate()
            .filter(|&(slot, _)| !full(slot))
            .filter_map(|(slot, k)| {
                let ic = gaps.iter().find(|g| g.0 == k)?.2;
                let n = used.get(slot).copied().unwrap_or(0).max(0).saturating_mul(weight(k));
                Some((k, u128::try_from(n).unwrap_or(0) * u128::try_from(ic).unwrap_or(0)))
            })
            .collect();
        // Every store in use is full: leave the factories idle.
        if scores.iter().all(|&(_, s)| s == 0) && (0..KINDS).any(full) {
            return Vec::new();
        }
    }
    // The division it will raise next must find its equipment in store, and a reserve of 80% of
    // the whole army's kit would otherwise swallow every factory (rifles for the infantry
    // already fielded). The pieces still missing for that division, priced like any gap, are
    // scaled to hold as much of the factories as everything else together.
    let missing: Vec<(EquipmentType, u128)> = EquipmentType::LAND
        .into_iter()
        .enumerate()
        .filter_map(|(slot, kind)| {
            let short = planned.get(slot).copied().unwrap_or(0).saturating_sub(stock.get(slot).copied().unwrap_or(0)).max(0);
            let ic = gaps.iter().find(|g| g.0 == kind)?.2;
            let score = u128::try_from(short.saturating_mul(weight(kind))).unwrap_or(0) * u128::try_from(ic).unwrap_or(0);
            (score > 0).then_some((kind, score))
        })
        .collect();
    let missing_total: u128 = missing.iter().map(|&(_, s)| s).sum();
    if missing_total > 0 {
        let base_total: u128 = scores.iter().map(|&(_, s)| s).sum::<u128>().max(missing_total);
        for (kind, score) in missing {
            let boost = score * base_total / missing_total;
            match scores.iter_mut().find(|(k, _)| *k == kind) {
                Some(entry) => entry.1 += boost,
                None => scores.push((kind, boost)),
            }
        }
    }
    if w.day >= 30 && w.session.human_country != Some(owner.raw()) {
        price_idle_steel_lines(w, host, owner, &mut scores, manufacturers, scale);
    }
    consider_material_supply(w, host, owner, &mut scores, manufacturers);
    let mut shares = allocate_factories(&scores, budget);
    // A handful of transports is a gap against thousands of rifles and would round to no
    // factory at all: one factory goes to them from the largest share.
    if transports_short
        && !shares.iter().any(|&(k, n)| k == EquipmentType::Transport && n > 0)
        && let Some(donor) = shares.iter_mut().filter(|(k, n)| *k != EquipmentType::Transport && *n > 1).max_by_key(|(_, n)| *n)
    {
        donor.1 -= 1;
        match shares.iter_mut().find(|(k, _)| *k == EquipmentType::Transport) {
            Some(share) => share.1 += 1,
            None => shares.push((EquipmentType::Transport, 1)),
        }
    }
    shares
}

/// Engine rule: split each demand weight equally between long-term need and
/// feasible output at the last settlement. A new disruption leaves at least
/// half the weight. A running line at maximum loss with a continuing shortage
/// keeps at least 3/8. Prefer an unaffected alternative. When all lines need
/// the same scarce input, compare its cost per unit of factory work.
/// Strategy floors, named lines and the total budget are applied separately.
fn consider_material_supply(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    scores: &mut [(EquipmentType, u128)],
    manufacturers: &std::collections::BTreeMap<(u16, u32), u32>,
) {
    let c = owner.index();
    let ai = ai_tank_ids(w, c);
    if w.session.human_country == Some(owner.raw())
        || w.production.production_manual.get(c) != Some(&false)
        || scores.iter().filter(|(_, score)| *score > 0).take(2).count() < 2
    {
        return;
    }
    let trade = &w.commerce.trade;
    let (Some(need), Some(local), Some(imports), Some(exports)) =
        (trade.res_need.get(c), trade.res_production.get(c), trade.res_imported.get(c), trade.res_exported.get(c))
    else {
        return;
    };
    // Manufacturing demand excludes special projects. A recovering penalty,
    // unfilled trade request or surplus promised for export is not a delivery.
    let mut shortage = [0u128; res::N];
    for ((short, &required), ((&produced, &imported), &exported)) in
        shortage.iter_mut().zip(need).zip(local.iter().zip(imports).zip(exports))
    {
        let required = i64::from(required);
        if required > 0 {
            let supplied = i64::from(produced) + i64::from(imported) - i64::from(exported);
            *short = u128::try_from((required - supplied.clamp(0, required)) * 1000 / required).unwrap_or(0);
        }
    }
    // The settlement also covers special projects. Use the same shortage
    // production sees, without counting a project's demand twice.
    if let Some(settled) = trade.res_shortage.get(c) {
        for (short, &ratio) in shortage.iter_mut().zip(settled) {
            let permille = aoww_types::cast::f32_to_i32((ratio.clamp(0.0, 1.0) * 1000.0).round());
            *short = (*short).max(u128::try_from(permille).unwrap_or(0));
        }
    }
    if shortage.iter().all(|&s| s == 0) {
        return;
    }
    let lines = w.production.production_lines.get(c).map_or(&[][..], Vec::as_slice);
    let mut constrained = Vec::new();
    let mut cheapest = [f64::INFINITY; res::N];
    let mut viable = false;
    for (index, (kind, score)) in scores.iter_mut().enumerate() {
        if *score == 0 {
            continue;
        }
        let design_id = tank_design(w, host, owner).filter(|_| *kind == EquipmentType::Tanks).map_or(0, |(id, _)| id);
        let probe = ProductionLine {
            id: w.production.next_line_id,
            equipment_type: *kind,
            factories: 1,
            efficiency: crate::factory_capacity::production_start_efficiency(w, c),
            progress: 0,
            penalty: 0,
            design_id,
            remaining: None,
        };
        let line = lines.iter().find(|l| discretionary(l, &ai) && l.equipment_type == *kind).unwrap_or(&probe);
        let bonus = manufacturers
            .get(&(owner.raw(), line.id))
            .map(|&m| crate::mio::mio_production_for_design(w, m, *kind, line.design_id))
            .unwrap_or_default();
        let cost = line_resource_cost(w, host, c, line, bonus.resource_need);
        let blocked = cost.into_iter().zip(shortage).filter_map(|(used, short)| (used > 0.0).then_some(short)).max().unwrap_or(0);
        // A recovering line is not evidence of an ongoing shortage. Never
        // penalise a new line or one with no assigned factories a second time.
        viable |= blocked == 0 && line.penalty == 0;
        let mut rates = [0.0; res::N];
        if blocked >= 500 {
            let bottlenecks = cost.iter().zip(shortage).filter(|(used, short)| **used > 0.0 && *short > 0).count();
            for (((rate, best), used), short) in rates.iter_mut().zip(&mut cheapest).zip(cost).zip(shortage) {
                if short < 500 || used <= 0.0 {
                    continue;
                }
                *rate = used;
                // Never move capacity to a line facing an additional shortage.
                if bottlenecks == 1 {
                    *best = best.min(*rate);
                }
            }
            if line.penalty >= 500 && line.factories > 0 {
                constrained.push((index, rates));
            }
        }
        // Divide first to keep even large IC-weighted demand in u128.
        *score -= (*score / 2000) * blocked + (*score % 2000) * blocked / 2000;
    }
    for (index, rates) in constrained {
        // A saving of at least half on one scarce input is enough. Only
        // apply the adjustment once even if several resources qualify.
        let saving = rates.into_iter().zip(cheapest).any(|(rate, best)| rate > 0.0 && rate >= 2.0 * best);
        if (viable || saving)
            && let Some((_, score)) = scores.get_mut(index)
        {
            *score -= *score / 4;
        }
    }
}

#[cfg(feature = "test-support")]
pub fn adjust_material_scores(w: &World, host: &dyn EconomyHost, owner: CountryId, scores: &mut [(EquipmentType, u128)]) {
    consider_material_supply(w, host, owner, scores, &crate::mio::mio_line_index(w));
}

/// Engine rule: the AI gives no factories to a category line that cannot produce (a tank or other
/// equipment that needs a named model, or one whose technology the country lacks); those factories
/// go to the first share that can, infantry weapons first, and are idle only when none can.
fn producible_shares(w: &World, host: &dyn EconomyHost, owner: CountryId, shares: Vec<(EquipmentType, u32)>) -> Vec<(EquipmentType, u32)> {
    redirect_unavailable(shares, |kind| kind_ready(w, host, owner, kind))
}

fn redirect_unavailable(shares: Vec<(EquipmentType, u32)>, ready: impl Fn(EquipmentType) -> bool) -> Vec<(EquipmentType, u32)> {
    let (mut kept, mut idle) = (Vec::with_capacity(shares.len()), 0u32);
    for (kind, factories) in shares {
        // Preserve empty slots and their stable IDs, but never send
        // factories to an empty slot without checking technology.
        if factories == 0 || ready(kind) {
            kept.push((kind, factories));
        } else {
            idle = idle.saturating_add(factories);
        }
    }
    if idle > 0 {
        let receiver = kept
            .iter()
            .position(|&(kind, n)| kind == EquipmentType::InfantryWeapons && (n > 0 || ready(kind)))
            .or_else(|| kept.iter().position(|&(kind, n)| n > 0 || ready(kind)));
        match receiver.and_then(|i| kept.get_mut(i)) {
            Some(share) => share.1 = share.1.saturating_add(idle),
            None if ready(EquipmentType::InfantryWeapons) => kept.push((EquipmentType::InfantryWeapons, idle)),
            None => {}
        }
    }
    kept
}

#[test]
fn redistribution_only_uses_producible_categories() {
    use EquipmentType::{Artillery, InfantryWeapons, Tanks};
    let shares = vec![(Tanks, 0), (Artillery, 5)];
    assert_eq!(redirect_unavailable(shares.clone(), |_| false), vec![(Tanks, 0)]);
    assert_eq!(redirect_unavailable(shares, |k| k == InfantryWeapons), vec![(Tanks, 0), (InfantryWeapons, 5)]);
}

// Stage a discretionary switch only when the existing budget can still
// run and the proposed net increase exceeds the last settled steel surplus.
// Leave at least one factory of movement and apply strategy floors afterwards.
fn moderate_steel_expansion(
    w: &World,
    host: &dyn EconomyHost,
    c: usize,
    shares: &mut Vec<(EquipmentType, u32)>,
    manufacturers: &std::collections::BTreeMap<(u16, u32), u32>,
    scale: f64,
) {
    let ai = ai_tank_ids(w, c);
    if w.day == 0 || w.session.human_country.is_some_and(|p| usize::from(p) == c) {
        return;
    }
    let t = &w.commerce.trade;
    let (Some(need), Some(local), Some(imports), Some(exports), Some(lines)) =
        (t.res_need.get(c), t.res_production.get(c), t.res_imported.get(c), t.res_exported.get(c), w.production.production_lines.get(c))
    else {
        return;
    };
    let spare =
        i64::from(local[res::STEEL]) + i64::from(imports[res::STEEL]) - i64::from(exports[res::STEEL]) - i64::from(need[res::STEEL]);
    let owner = CountryId(aoww_types::cast::to_u16(c));
    let previous = lines.iter().filter(|l| discretionary(l, &ai) && l.factories > 0).map(|l| l.equipment_type);
    let mut proposed = complete_plan(shares, previous);
    let mut prior = Vec::with_capacity(proposed.len());
    let mut delta = 0.0;
    for &(kind, n) in &proposed {
        let fresh = ProductionLine {
            id: 0,
            equipment_type: kind,
            factories: 0,
            efficiency: crate::factory_capacity::production_start_efficiency(w, c),
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        };
        let existing = lines.iter().find(|l| discretionary(l, &ai) && l.equipment_type == kind);
        let line = existing.unwrap_or(&fresh);
        prior.push(line.factories);
        if n == line.factories {
            continue;
        }
        if n < line.factories && !production_line_technology_ready(w, host, owner, line) {
            return;
        }
        let bonus = existing
            .and_then(|l| manufacturers.get(&(owner.raw(), l.id)))
            .map(|&m| crate::mio::mio_production_for_design(w, m, kind, line.design_id))
            .unwrap_or_default();
        let steel = line_resource_cost(w, host, c, line, bonus.resource_need)[res::STEEL];
        delta += (f64::from(n) - f64::from(line.factories)) * steel * scale;
    }
    if delta > spare.max(0) as f64 {
        stage_switch(&mut proposed, &prior);
        proposed.retain(|&(kind, count)| count != 0 || shares.iter().any(|&(k, _)| k == kind));
        *shares = proposed;
    }
}

fn complete_plan(shares: &[(EquipmentType, u32)], previous: impl Iterator<Item = EquipmentType>) -> Vec<(EquipmentType, u32)> {
    let mut proposed = shares.to_vec();
    // Include fully retired lines as zero targets. Otherwise a category
    // disappearing from the plan loses its contribution to the budget.
    for retired in previous {
        if !proposed.iter().any(|&(kind, _)| kind == retired) {
            proposed.push((retired, 0));
        }
    }
    proposed
}

fn stage_switch(shares: &mut [(EquipmentType, u32)], prior: &[u32]) {
    let mut add = 0u64;
    let mut remove = 0u64;
    for ((_, n), old) in shares.iter().zip(prior) {
        add += u64::from(n.saturating_sub(*old));
        remove += u64::from(old.saturating_sub(*n));
    }
    if add != remove || add < 2 {
        return;
    }
    // Largest remainders are all one half. Break ties in plan order.
    let mut gains = add.div_ceil(2);
    let mut losses = gains;
    for ((_, n), old) in shares.iter_mut().zip(prior) {
        let half = n.abs_diff(*old) / 2;
        if *n > *old {
            gains -= u64::from(half);
        } else {
            losses -= u64::from(half);
        }
    }
    for ((_, n), old) in shares.iter_mut().zip(prior) {
        let difference = n.abs_diff(*old);
        let extras = if *n > *old { &mut gains } else { &mut losses };
        let extra = u32::from(difference % 2 != 0 && *extras > 0);
        *extras -= u64::from(extra);
        let change = difference / 2 + extra;
        *n = if *n > *old { *old + change } else { *old - change };
    }
}

#[test]
fn staged_switch_preserves_slots_and_budget() {
    use EquipmentType::{Artillery, InfantryWeapons, Tanks};
    let mut shares = [(InfantryWeapons, 1), (Artillery, 4), (Tanks, 2)];
    let mut switched = complete_plan(&[(InfantryWeapons, 6)], [InfantryWeapons, Artillery].into_iter());
    assert_eq!(switched, [(InfantryWeapons, 6), (Artillery, 0)]);
    stage_switch(&mut switched, &[4, 2]);
    assert_eq!((switched[0].1, switched[1].1), (5, 1));
    stage_switch(&mut shares, &[6, 1, 0]);
    assert_eq!(shares, [(InfantryWeapons, 3), (Artillery, 3), (Tanks, 1)]);
    let mut growing = shares;
    stage_switch(&mut growing, &[1, 1, 1]);
    assert_eq!(growing, shares);
}

/// With one factory the next allocation is all or nothing. Zero demand
/// after a shutdown does not mean imports have recovered. Carry the last
/// realized loss into the restart bid only while one factory exceeds slack.
/// No category is forbidden and an uncontested bid can still win.
fn price_idle_steel_lines(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    scores: &mut [(EquipmentType, u128)],
    manufacturers: &std::collections::BTreeMap<(u16, u32), u32>,
    scale: f64,
) {
    let c = owner.index();
    let ai = ai_tank_ids(w, c);
    let trade = &w.commerce.trade;
    let (Some(lines), Some(need), Some(local), Some(imports), Some(exports)) = (
        w.production.production_lines.get(c),
        trade.res_need.get(c),
        trade.res_production.get(c),
        trade.res_imported.get(c),
        trade.res_exported.get(c),
    ) else {
        return;
    };
    let free =
        (i64::from(local[res::STEEL]) + i64::from(imports[res::STEEL]) - i64::from(exports[res::STEEL]) - i64::from(need[res::STEEL]))
            .max(0);
    for (kind, score) in scores {
        if *score == 0 {
            continue;
        }
        let Some(line) = lines.iter().find(|l| discretionary(l, &ai) && l.equipment_type == *kind) else {
            continue;
        };
        if line.factories != 0 || line.penalty < 500 {
            continue;
        }
        let bonus = manufacturers
            .get(&(owner.raw(), line.id))
            .map(|&m| crate::mio::mio_production_for_design(w, m, *kind, line.design_id))
            .unwrap_or_default();
        let steel = line_resource_cost(w, host, c, line, bonus.resource_need)[res::STEEL];
        if steel <= 0.0 {
            continue;
        }
        let one = steel * scale;
        if one.floor() > free as f64 {
            *score -= *score / 2;
        }
    }
}
