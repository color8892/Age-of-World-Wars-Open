//! Engine rule: physical motorized last-mile work, sampled between serial supply
//! refreshes. Native NSUPPLY rates specify the baseline; composition is our rule.
use crate::EconomyHost;
use crate::equipment_bonuses::equipment_batch_reliability;
use crate::equipment_inventory::{BatchModel, equipment_design_any};
use crate::hub_trucks::{hub_motorization_truck_cost, resize_hub_trucks};
use aoww_data::defines::Defines;
use aoww_logistics::equipment_types::EquipmentType;
pub use aoww_logistics::trucks::{TruckWearCarry, TruckWearWork};
use aoww_rules::supply::Node;
use aoww_types::{CountryId, NONE};
use aoww_world::{Bin, HUB_MOTORIZATION_LEVELS, LogisticsState, World, state_holder, state_of_province};
use std::collections::BTreeMap;

fn truck_wear_rules(defines: &Defines) -> Result<(f64, f64), String> {
    let rate = defines.truck_natural_attrition.filter(|v| v.is_finite() && *v >= 0.0).ok_or("missing/invalid NSUPPLY.TRUCK_ATTRITION")?;
    let factor = defines
        .truck_natural_attrition_factor
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or("missing/invalid NSUPPLY.TRUCK_ATTRITION_FACTOR")?;
    Ok((rate, factor))
}

// truck_wear_source_ready and truck_wear_active moved to aoww_world::LogisticsState

fn settle_truck_wear_interval(
    logistics: &mut LogisticsState,
    controller: &[aoww_types::CountryId],
    hour: u64,
    newly_captured: &[u32],
) -> bool {
    let Some(previous) = logistics.truck_wear.last_hour else {
        return false;
    };
    if hour <= previous {
        return false;
    }
    logistics.truck_wear.last_hour = Some(hour);
    if logistics.truck_wear.work.is_empty() {
        return false;
    }
    let work = &logistics.truck_wear.work;
    let carry = &mut logistics.truck_wear.carry;
    let allocations = &mut logistics.hub_truck_allocations;
    let mut changed = false;
    for batch in work {
        let Ok(i) = allocations.binary_search_by_key(&batch.hub, |r| r.province) else {
            changed = true;
            continue;
        };
        let Some(record) = allocations.get(i) else {
            changed = true;
            continue;
        };
        if record.owner != batch.owner
            || (controller.get(batch.hub as usize) != Some(&aoww_types::CountryId(batch.owner))
                && newly_captured.binary_search(&batch.hub).is_err())
        {
            changed = true;
            continue;
        }
        let total =
            if batch.model == 0 { (record.held - record.lots.0.values().sum::<i64>()).max(0) } else { record.lots.count(batch.model) };
        let model = if batch.model == 0 { BatchModel::Anonymous(EquipmentType::Motorized as u8) } else { BatchModel::Named(batch.model) };
        let current =
            record.lots.reliability_batches(model, total).into_iter().find(|r| r.0 == batch.delta).map_or(0, |r| r.1).min(batch.count);
        if current <= 0 {
            changed = true;
            continue;
        }
        let key = (batch.hub, batch.owner, batch.model, batch.delta);
        let at = match carry.binary_search_by_key(&key, |c| c.key()) {
            Ok(i) => i,
            Err(i) => {
                carry.insert(
                    i,
                    TruckWearCarry { hub: batch.hub, owner: batch.owner, model: batch.model, delta: batch.delta, fraction: 0.0 },
                );
                i
            }
        };
        let interval = batch.rate_per_truck_hour * (hour - previous) as f64;
        let carry_fraction = carry.get(at).map_or(0.0, |c| c.fraction);
        let expected = if interval >= 1.0 { current as f64 + carry_fraction } else { current as f64 * interval + carry_fraction };
        assert!(expected.is_finite() && expected >= 0.0, "validated truck natural wear arithmetic");
        let want = if interval >= 1.0 { current } else { aoww_types::cast::f64_to_i64(expected.floor().min(current as f64)) };
        if let Some(c) = carry.get_mut(at) {
            c.fraction = expected.fract();
        }
        if want == 0 {
            continue;
        }
        let Some(record) = allocations.get_mut(i) else {
            continue;
        };
        let lost = record.lots.discard_reliability_batch(model, batch.delta, want, total);
        record.held -= lost;
        changed |= lost > 0;
    }
    changed
}

/// Read-only prospective direct-modifier validation. Called while the
/// generic parser's temporary candidate map is visible, before its commit.
pub fn truck_wear_state_sources_checked(w: &World, host: &dyn EconomyHost, state: usize, ncc_delta: f64) -> Result<(), String> {
    w.st.states.get(state).ok_or("invalid truck-wear state")?;
    if !w.logistics.hub_truck_allocations.iter().any(|r| r.held > 0) {
        return Ok(());
    }
    let mut probe = w.clone();
    host.add_direct_state_recruitment(&mut probe, state, ncc_delta)?;
    host.try_refresh_ground_supply_at(&mut probe, aoww_world::helpers::military_hour(w).max(w.logistics.truck_wear.last_hour.unwrap_or(0)))
}

pub fn prospective_hub_truck_sources_checked(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    hub: u32,
    level: u8,
) -> Result<(), String> {
    let mut probe = w.clone();
    if !resize_hub_trucks(&mut probe, owner, hub, level) {
        return Err("prospective truck allocation is not funded".into());
    }
    if let Some(slot) = probe.logistics.hub_motorization.get_mut(hub as usize) {
        *slot = level;
    }
    if let Some(slot) = probe.logistics.hub_motorization_owner.get_mut(hub as usize) {
        *slot = if level > 0 { owner.raw() } else { NONE };
    }
    host.try_refresh_ground_supply_at(&mut probe, aoww_world::helpers::military_hour(w).max(w.logistics.truck_wear.last_hour.unwrap_or(0)))
}

pub fn truck_wear_live_inputs_checked(w: &World, host: &dyn EconomyHost) -> Result<(), String> {
    if !w.logistics.hub_truck_allocations.iter().any(|r| r.held > 0) {
        return Ok(());
    }
    let mut probe = w.clone();
    host.try_refresh_ground_supply_at(&mut probe, aoww_world::helpers::military_hour(w).max(w.logistics.truck_wear.last_hour.unwrap_or(0)))
}

pub fn note_truck_wear_source_error(w: &mut World, host: &dyn EconomyHost, error: String) {
    host.note_reward_failure(w, CountryId(NONE), &format!("truck natural wear paused: {error}"));
    w.logistics.truck_wear.source_error = Some(error);
}

/// Geographic source applies to the holder's own work, or to a real enemy's
/// trucks in still-controlled provinces of a divided state. Neutral/allied
/// foreign vehicles do not inherit either actor's local factor.
pub fn truck_geographic_rate(w: &World, host: &dyn EconomyHost, owner: CountryId, state: usize) -> Result<f64, String> {
    let (base, scale) = truck_wear_rules(&w.st.defines)?;
    let national_flat = host.country_intel_modifier(w, owner, "truck_attrition").ok_or("unresolved national truck_attrition")?;
    let national_factor =
        host.country_intel_modifier(w, owner, "truck_attrition_factor").ok_or("unresolved national truck_attrition_factor")?;
    let holder = state_holder(w, state);
    let (flat, local) = if holder == owner {
        (
            host.state_scope_modifier_value(w, owner, state, "truck_attrition").ok_or("unresolved local truck_attrition")?,
            host.state_scope_modifier_value(w, owner, state, "truck_attrition_factor").ok_or("unresolved local truck_attrition_factor")?,
        )
    } else {
        (0.0, 0.0)
    };
    let enemy = if holder != NONE && w.wars.at_war(owner.raw(), holder) {
        host.state_scope_modifier_value(w, CountryId(holder), state, "enemy_truck_attrition_factor")
            .ok_or("unresolved enemy_truck_attrition_factor")?
    } else {
        0.0
    };
    let rate = (base + national_flat + flat).max(0.0) * scale * (1.0 + national_factor + local + enemy).max(0.0);
    if !rate.is_finite() {
        return Err("truck wear rate overflow".into());
    }
    Ok(rate)
}

pub fn truck_batch_reliability(w: &World, host: &dyn EconomyHost, owner: CountryId, model: u32, delta: i32) -> Result<f64, String> {
    if delta < -1_000_000 {
        return Err("invalid physical truck reliability delta".into());
    }
    let reliability = if model == 0 {
        let enabled = crate::licenses::enabled_equipment(w, owner.index());
        w.st.equipment.best_enabled_reliability("motorized_equipment", &enabled) as f64 + delta as f64 / 1_000_000.0
    } else {
        let design = equipment_design_any(w, model)
            .filter(|d| d.kind == Some(EquipmentType::Motorized))
            .ok_or("unknown or non-truck dispatched model")?;
        equipment_batch_reliability(w, host, owner, design, delta)
    };
    if !reliability.is_finite() {
        return Err("nonfinite dispatched truck reliability".into());
    }
    Ok(reliability.clamp(0.0, 1.0))
}

/// Per-call memo of `truck_geographic_rate`; never kept across calls (modifiers are live).
fn memo_truck_geographic_rate(
    w: &World,
    host: &dyn EconomyHost,
    memo: &mut BTreeMap<(u16, u16), f64>,
    owner: CountryId,
    state: u16,
) -> Result<f64, String> {
    if let Some(&rate) = memo.get(&(owner.raw(), state)) {
        return Ok(rate);
    }
    let rate = truck_geographic_rate(w, host, owner, state as usize)?;
    memo.insert((owner.raw(), state), rate);
    Ok(rate)
}

/// Per-call memo of `truck_batch_reliability`; never kept across calls.
fn memo_truck_batch_reliability(
    w: &World,
    host: &dyn EconomyHost,
    memo: &mut BTreeMap<(u16, u32, i32), f64>,
    owner: CountryId,
    model: u32,
    delta: i32,
) -> Result<f64, String> {
    if let Some(&reliability) = memo.get(&(owner.raw(), model, delta)) {
        return Ok(reliability);
    }
    let reliability = truck_batch_reliability(w, host, owner, model, delta)?;
    memo.insert((owner.raw(), model, delta), reliability);
    Ok(reliability)
}

/// Re-evaluate only the sampled live rate when geometry/demand are stable;
/// a physical loss or changed road controller requests the full supply plan.
pub fn refresh_truck_wear_rate_snapshot_at(w: &mut World, host: &dyn EconomyHost, hour: u64) -> Result<bool, String> {
    if w.logistics.truck_wear.last_hour.is_some_and(|last| hour < last) {
        return Ok(false);
    }
    if w.logistics.truck_wear.work.is_empty() {
        w.logistics.truck_wear.source_error = None;
        return Ok(false);
    }
    #[derive(Default)]
    struct RateSnapshotScratch {
        geographic_rates: BTreeMap<(u16, u16), f64>,
        reliabilities: BTreeMap<(u16, u32, i32), f64>,
        rates: Vec<Option<f64>>,
    }
    thread_local! {
        static SCRATCH: std::cell::RefCell<RateSnapshotScratch> = const { std::cell::RefCell::new(RateSnapshotScratch {
            geographic_rates: BTreeMap::new(),
            reliabilities: BTreeMap::new(),
            rates: Vec::new(),
        }) };
    }
    // This serial read phase observes one unchanged World. Memoize only
    // within this call; later refreshes must see live modifiers and models.
    SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        scratch.geographic_rates.clear();
        scratch.reliabilities.clear();
        scratch.rates.clear();
        scratch.rates.reserve(w.logistics.truck_wear.work.len());
        let mut invalidated = false;
        for batch in &w.logistics.truck_wear.work {
            if batch.road_provinces.iter().any(|&p| w.controller.get(p as usize) != Some(&aoww_types::CountryId(batch.owner))) {
                invalidated = true;
                scratch.rates.push(None);
                continue;
            }
            let daily = batch.geography.iter().try_fold(0.0, |sum, &(state, weight)| -> Result<f64, String> {
                let rate = memo_truck_geographic_rate(w, host, &mut scratch.geographic_rates, CountryId(batch.owner), state)?;
                // Keep each batch's original weighted addition order and expression.
                Ok(sum + rate * weight)
            })?;
            let reliability =
                memo_truck_batch_reliability(w, host, &mut scratch.reliabilities, CountryId(batch.owner), batch.model, batch.delta)?;
            let rate = daily * batch.utilization * (1.0 - reliability) / 24.0;
            if !rate.is_finite() {
                return Err("truck batch live rate overflow".into());
            }
            scratch.rates.push(Some(rate.clamp(0.0, 1.0)));
        }
        // Stage only the changed scalar, preserving all-or-nothing failure
        // behavior without cloning every batch's geography and road vectors.
        for (batch, &rate) in w.logistics.truck_wear.work.iter_mut().zip(&scratch.rates) {
            if let Some(rate) = rate {
                batch.rate_per_truck_hour = rate;
            }
        }
        w.logistics.truck_wear.source_error = None;
        Ok(invalidated)
    })
}

/// Prepare work only from positive remote deliveries. Geography comes from
/// the exact winning last-mile spread predecessors, never the hub's state
/// repeated once for every destination or potential unused reach capacity.
pub fn sample_truck_wear_work(
    world: &mut World,
    host: &dyn EconomyHost,
    hour: u64,
    nodes: &[Node],
    node_used: &[u32],
    links: &[Vec<u32>],
) -> Result<(), String> {
    // An obsolete redraw cannot rewind a physical work clock and charge
    // the same interval twice (including explicit test-only hour reentry).
    if world.logistics.truck_wear.last_hour.is_some_and(|last| hour < last) {
        return Ok(());
    }
    if !world.logistics.hub_truck_allocations.iter().any(|r| r.held > 0) {
        if world.logistics.truck_wear.last_hour.is_some() || !world.logistics.truck_wear.carry.is_empty() {
            world.logistics.truck_wear.last_hour = Some(hour);
        }
        world.logistics.truck_wear.work.clear();
        world.logistics.truck_wear.source_error = None;
        return Ok(());
    }
    struct SampleScratch {
        work: Vec<TruckWearWork>,
        geography: BTreeMap<usize, f64>,
        route_distance: BTreeMap<usize, u64>,
        roads: Vec<u32>,
        geographic_rates: BTreeMap<(u16, u16), f64>,
        reliabilities: BTreeMap<(u16, u32, i32), f64>,
    }
    thread_local! {
        static SCRATCH: std::cell::RefCell<SampleScratch> = const { std::cell::RefCell::new(SampleScratch {
            work: Vec::new(),
            geography: BTreeMap::new(),
            route_distance: BTreeMap::new(),
            roads: Vec::new(),
            geographic_rates: BTreeMap::new(),
            reliabilities: BTreeMap::new(),
        }) };
    }
    SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let scratch = &mut *scratch;
        scratch.work.clear();
        scratch.geographic_rates.clear();
        scratch.reliabilities.clear();
        for (i, node) in nodes.iter().enumerate() {
            if node_used.get(i).copied().unwrap_or(0) == 0 {
                continue;
            }
            let Some(paths) = &node.truck_paths else {
                continue;
            };
            let Ok(alloc_idx) = world.logistics.hub_truck_allocations.binary_search_by_key(&node.province, |r| r.province) else {
                continue;
            };
            let Some(record) = world.logistics.hub_truck_allocations.get(alloc_idx) else {
                continue;
            };
            if record.owner != node.owner
                || record.held <= 0
                || world.controller.get(node.province as usize) != Some(&aoww_types::CountryId(record.owner))
            {
                continue;
            }
            let mut total_flow = 0u64;
            scratch.geography.clear();
            scratch.roads.clear();
            for (j, &(target, _)) in node.reach.iter().enumerate() {
                let flow = links.get(i).and_then(|v| v.get(j)).copied().unwrap_or(0);
                if flow == 0 || target == node.province {
                    continue;
                }
                let path = paths.get(j).ok_or("missing physical truck path")?;
                if path.first() != Some(&node.province) || path.last() != Some(&target) {
                    return Err("invalid physical truck path".into());
                }
                let mut distance = 0u64;
                scratch.route_distance.clear();
                scratch.roads.extend(path.iter().copied());
                for pair in path.windows(2) {
                    let [a, b] = *pair else { continue };
                    let metres = aoww_types::cast::to_u64(aoww_world::shared_reads::edge_length(&world.st, a, b).max(1));
                    let state = state_of_province(world, b).ok_or("truck path has no true state")?;
                    *scratch.route_distance.entry(state).or_default() += metres;
                    distance = distance.saturating_add(metres);
                }
                if distance == 0 {
                    continue;
                }
                for (&state, &metres) in &scratch.route_distance {
                    *scratch.geography.entry(state).or_default() += flow as f64 * metres as f64 / distance as f64;
                }
                total_flow += flow as u64;
            }
            if total_flow == 0 {
                continue;
            }
            scratch.roads.sort_unstable();
            scratch.roads.dedup();
            let utilization = (total_flow as f64 / node.capacity.max(1) as f64).clamp(0.0, 1.0);
            let total_weight: f64 = scratch.geography.values().sum();
            let geography = scratch
                .geography
                .iter()
                .map(|(&state, &weight)| Ok((u16::try_from(state).map_err(|_| "too many truck geography states")?, weight / total_weight)))
                .collect::<Result<Vec<_>, String>>()?;
            let daily = geography.iter().try_fold(0.0, |sum, &(state, weight)| -> Result<f64, String> {
                let rate = memo_truck_geographic_rate(world, host, &mut scratch.geographic_rates, CountryId(record.owner), state)?;
                Ok(sum + rate * weight)
            })? * utilization;
            let named: i64 = record.lots.0.values().sum();
            let batches = std::iter::once((0, (record.held - named).max(0))).chain(record.lots.0.iter().map(|(&m, &n)| (m, n)));
            for (model, total) in batches {
                if total == 0 {
                    continue;
                }
                let identity = if model == 0 { BatchModel::Anonymous(EquipmentType::Motorized as u8) } else { BatchModel::Named(model) };
                for (delta, count) in record.lots.reliability_batches(identity, total) {
                    let reliability =
                        memo_truck_batch_reliability(world, host, &mut scratch.reliabilities, CountryId(record.owner), model, delta)?;
                    let rate = daily * (1.0 - reliability.clamp(0.0, 1.0)) / 24.0;
                    if !rate.is_finite() {
                        return Err("truck batch wear overflow".into());
                    }
                    let roads = scratch.roads.clone();
                    scratch.work.push(TruckWearWork {
                        hub: record.province,
                        owner: record.owner,
                        model,
                        delta,
                        count,
                        rate_per_truck_hour: rate.clamp(0.0, 1.0),
                        utilization,
                        geography: geography.clone(),
                        road_provinces: roads,
                    });
                }
            }
        }
        scratch.work.sort_by_key(|w| (w.hub, w.owner, w.model, w.delta));
        if !scratch.work.is_empty() || world.logistics.truck_wear.last_hour.is_some() || !world.logistics.truck_wear.carry.is_empty() {
            world.logistics.truck_wear.last_hour = Some(hour);
        }
        std::mem::swap(&mut world.logistics.truck_wear.work, &mut scratch.work);
        scratch.work.clear();
        world.logistics.truck_wear.source_error = None;
        Ok(())
    })
}

/// Serial writer; snapshot rates settle only elapsed work. CAS/returns call
/// this before changing physical lots, and repeated same-hour refresh is free.
pub fn settle_truck_natural_wear_at(w: &mut World, hour: u64) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    settle_truck_natural_wear_at_in(&mut econ, &read, hour)
}

pub fn settle_truck_natural_wear_at_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    hour: u64,
) -> bool {
    settle_truck_wear_interval(econ.logistics, read.controller, hour, &[])
}

pub fn settle_truck_natural_wear_before_capture_at(w: &mut World, hour: u64, captured: &[u32]) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    settle_truck_natural_wear_before_capture_at_in(&mut econ, &read, hour, captured)
}

pub fn settle_truck_natural_wear_before_capture_at_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    hour: u64,
    captured: &[u32],
) -> bool {
    settle_truck_wear_interval(econ.logistics, read.controller, hour, captured)
}

pub fn state_truck_natural_wear(world: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(world);
    state_truck_natural_wear_in(&mut econ, &read, b)
}

pub fn state_truck_natural_wear_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.item(&mut econ.logistics.truck_wear);
    if econ.logistics.truck_wear.source_error.is_some()
        || econ.logistics.truck_wear.last_hour.is_some_and(|h| h > read.day as u64 * 24 + 24)
        || (econ.logistics.truck_wear.last_hour.is_none()
            && (!econ.logistics.truck_wear.work.is_empty() || !econ.logistics.truck_wear.carry.is_empty()))
        || econ
            .logistics
            .truck_wear
            .work
            .windows(2)
            .any(|p| matches!(p, [a, b] if (a.hub, a.owner, a.model, a.delta) >= (b.hub, b.owner, b.model, b.delta)))
        || econ.logistics.truck_wear.carry.windows(2).any(|p| matches!(p, [a, b] if a.key() >= b.key()))
        || econ.logistics.truck_wear.work.iter().any(|w| {
            w.hub as usize >= read.controller.len()
                || w.owner as usize >= read.st.n_countries
                || w.count <= 0
                || w.count > hub_motorization_truck_cost(HUB_MOTORIZATION_LEVELS, &read.st.defines)
                || w.delta < -1_000_000
                || !w.rate_per_truck_hour.is_finite()
                || !(0.0..=1.0).contains(&w.rate_per_truck_hour)
                || !w.utilization.is_finite()
                || !(0.0..=1.0).contains(&w.utilization)
                || w.utilization == 0.0
                || w.geography.is_empty()
                || w.geography.windows(2).any(|p| matches!(p, [a, b] if a.0 >= b.0))
                || w.geography.iter().any(|&(s, v)| s as usize >= read.st.states.len() || !v.is_finite() || v <= 0.0 || v > 1.0)
                || (w.geography.iter().map(|r| r.1).sum::<f64>() - 1.0).abs() > 1e-8
                || w.road_provinces.is_empty()
                || w.road_provinces.binary_search(&w.hub).is_err()
                || w.road_provinces.windows(2).any(|p| matches!(p, [a, b] if a >= b))
                || w.road_provinces.iter().any(|&p| read.st.land.get(p as usize) != Some(&true))
        })
        || econ.logistics.truck_wear.carry.iter().any(|c| {
            c.hub as usize >= read.controller.len()
                || c.owner as usize >= read.st.n_countries
                || c.delta < -1_000_000
                || !c.fraction.is_finite()
                || !(0.0..1.0).contains(&c.fraction)
        })
    {
        b.fail("invalid physical truck natural-wear clock or remainder");
    }
}

pub fn truck_wear_identities_valid(world: &World) -> bool {
    let valid = |model: u32| model == 0 || equipment_design_any(world, model).is_some_and(|d| d.kind == Some(EquipmentType::Motorized));
    world.logistics.truck_wear.work.iter().all(|w| valid(w.model)) && world.logistics.truck_wear.carry.iter().all(|c| valid(c.model))
}

#[derive(Clone, Copy, Debug)]
pub struct HubTruckWearReport {
    pub held: i64,
    pub expected_loss_per_hour: f64,
    pub fractional_loss: f64,
    pub settled_hour: Option<u64>,
}
pub fn hub_truck_wear_report(world: &World, observer: u16, hub: u32) -> Option<HubTruckWearReport> {
    if observer == NONE || world.controller.get(hub as usize) != Some(&CountryId(observer)) {
        return None;
    }
    let record = world.logistics.hub_truck_allocations.iter().find(|r| r.province == hub && r.owner == observer)?;
    Some(HubTruckWearReport {
        held: record.held,
        expected_loss_per_hour: world
            .logistics
            .truck_wear
            .work
            .iter()
            .filter(|w| w.hub == hub && w.owner == observer)
            .map(|w| {
                let total =
                    if w.model == 0 { (record.held - record.lots.0.values().sum::<i64>()).max(0) } else { record.lots.count(w.model) };
                let model = if w.model == 0 { BatchModel::Anonymous(EquipmentType::Motorized as u8) } else { BatchModel::Named(w.model) };
                let live =
                    record.lots.reliability_batches(model, total).into_iter().find(|r| r.0 == w.delta).map_or(0, |r| r.1).min(w.count);
                live as f64 * w.rate_per_truck_hour
            })
            .sum(),
        fractional_loss: world.logistics.truck_wear.carry.iter().filter(|c| c.hub == hub && c.owner == observer).map(|c| c.fraction).sum(),
        settled_hour: world.logistics.truck_wear.last_hour,
    })
}
