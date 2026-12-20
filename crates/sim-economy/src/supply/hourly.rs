//! Hourly supply refresh: air-drop capacity, the clean-hour skip test and hourly demand.

use super::{CachedHourlySupply, GroundRefreshData, World};
use crate::EconomyHost;
use crate::supply::distribution::SupplyProfiler;
use crate::supply::domestic_plan::fill_supply_demand;
use crate::supply::ground_refresh::{SupplyView, matching_ground_refresh, refresh_ground_supply_at};
use std::collections::BTreeMap;

pub fn active_air_drop_capacities(w: &World, hour: u32) -> Vec<(u32, i32)> {
    let mut capacity = BTreeMap::<u32, i32>::new();
    for drop in &w.air.supply_drops {
        if drop.active(hour)
            && w.controller.get(drop.province as usize).is_some_and(|&holder| aoww_world::is_ally(w, drop.owner, holder.raw()))
        {
            let value = capacity.entry(drop.province).or_default();
            *value = value.saturating_add(drop.supply);
        }
    }
    capacity.into_iter().collect()
}

/// A ground projection already contains both full output buffers. Only
/// an actual air drop can change the hourly view, so keep an extra copy
/// solely for hours with active air cargo.
pub(super) fn matches_hourly_output(w: &World, hour: u64, ground: &GroundRefreshData) -> bool {
    let drops = active_air_drop_capacities(w, aoww_types::cast::to_u32(hour.min(u32::MAX as u64)));
    if drops.is_empty() {
        return w.supply == ground.post_supply && w.logistics.supply_ratio == ground.post_supply_ratio;
    }
    let guard = w.logistics.supply_network_cache.hourly_clean.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().is_some_and(|h| drops == h.active_air_drops && w.supply == h.supply && w.logistics.supply_ratio == h.supply_ratio)
}

/// Validate the same inputs with or without shipments. In particular the
/// last cancelled route must remove its delivery, and a stationary division
/// loses expired air drops even if its demand has not changed.
pub fn can_skip_hourly_supply_with_sea(w: &mut World, host: &dyn EconomyHost, hour: u64) -> bool {
    let Some(c) = matching_ground_refresh(w, host, hour, SupplyView::Hourly) else {
        return false;
    };
    w.logistics.supply_fairness_runtime.0.replay_settlement(hour, &c.settlement);
    true
}

/// Recompute on changed demand, delivery inputs or a new fairness settlement.
/// Existing drops are reapplied; this never launches another air sortie.
pub fn refresh_hourly_supply_demand<P: SupplyProfiler>(w: &mut World, host: &dyn EconomyHost, hour: u64) {
    let worn = crate::truck_wear::settle_truck_natural_wear_at(w, hour);
    let reroute = match crate::truck_wear::refresh_truck_wear_rate_snapshot_at(w, host, hour) {
        Ok(v) => v,
        Err(error) => {
            crate::truck_wear::note_truck_wear_source_error(w, host, error);
            return;
        }
    };
    thread_local! {
        static DEMAND_SCRATCH: std::cell::RefCell<Vec<i32>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let mut demand = DEMAND_SCRATCH.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
    // The existing projection is keyed by the *previous* demand. It can be
    // checked concurrently, but must never spend credits before the new
    // division requests have been compared with that same demand.
    let can_reuse = !worn && !reroute;
    let candidate = if can_reuse
        && aoww_types::parallel::SUPPLY_HOURLY_DIVISIONS.open(w.divisions.len())
        && (2..=8).contains(&rayon::current_num_threads())
        && host.independent_modifier_reads()
    {
        let (_, snapshot) =
            rayon::join(|| fill_supply_demand(w, host, &mut demand), || matching_ground_refresh(w, host, hour, SupplyView::Hourly));
        snapshot.filter(|_| demand == w.logistics.supply_demand)
    } else {
        fill_supply_demand(w, host, &mut demand);
        if can_reuse && demand == w.logistics.supply_demand { matching_ground_refresh(w, host, hour, SupplyView::Hourly) } else { None }
    };
    if let Some(c) = candidate {
        w.logistics.supply_fairness_runtime.0.replay_settlement(hour, &c.settlement);
        DEMAND_SCRATCH.with(|cell| *cell.borrow_mut() = demand);
        return;
    }
    std::mem::swap(&mut w.logistics.supply_demand, &mut demand);
    DEMAND_SCRATCH.with(|cell| *cell.borrow_mut() = demand);
    refresh_ground_supply_at::<P>(w, host, hour);
    let hour_u32 = aoww_types::cast::to_u32(hour.min(u32::MAX as u64));
    host.reapply_air_supply_drops(w, hour_u32);
    super::ground_refresh::refresh_projected_ratios(w);
    let active_air_drops = active_air_drop_capacities(w, hour_u32);
    if !active_air_drops.is_empty() && w.logistics.truck_wear.source_error.is_none() {
        let entry = CachedHourlySupply { supply: w.supply.clone(), supply_ratio: w.logistics.supply_ratio.clone(), active_air_drops };
        *w.logistics.supply_network_cache.hourly_clean.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry);
    }
}
