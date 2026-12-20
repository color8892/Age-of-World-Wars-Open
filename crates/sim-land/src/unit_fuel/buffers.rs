//! Unit fuel buffer reconciliation, transfers and fleet fuel distribution.
use super::base_fuel::{fleet_anonymous_base_fuel_hour, fleet_base_fuel_hour, naval_ship_base_fuel_hour};
use super::{MICRO, UnitFuelBuffer, micro};
use crate::LandHost;
use crate::world_view::{LandFuelMut, split_fuel};
use aoww_navy::naval_ship_runtime::ShipStatus;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::Fleet;
use std::collections::{BTreeMap, BTreeSet};

pub fn reconcile_unit_fuel_buffers(w: &mut World, host: &dyn LandHost) {
    host.reconcile_repair_ship_fuel(w);
    let (divisions_owner, fleets_owner) = live_unit_owners(w, host);
    let changed: Vec<_> = w
        .logistics
        .unit_fuel_buffers
        .iter()
        .filter_map(|r| {
            let owner = if r.branch == 0 { divisions_owner.get(&r.id) } else { fleets_owner.get(&r.id) }?;
            (*owner != r.owner && r.stored_micro > 0).then_some(((r.branch, r.owner, r.id), (r.branch, *owner, r.id)))
        })
        .collect();
    let (mut fuel, _) = split_fuel(w);
    for (from, to) in changed {
        transfer_unit_fuel_in(&mut fuel, from, to, 1, 1);
    }
    for r in fuel.unit_fuel_buffers.iter_mut() {
        // The ownership tables already exclude dead countries. A transfer
        // changes balances, never which division or fleet is alive.
        let owners = if r.branch == 0 { &divisions_owner } else { &fleets_owner };
        let valid = owners.get(&r.id) == Some(&r.owner);
        if !valid {
            r.lost_micro += r.stored_micro;
            r.stored_micro = 0;
        }
    }
}

pub fn fleet_fuel_distribution_snapshot(w: &World, host: &dyn LandHost, owner: CountryId) -> Vec<(u32, u64)> {
    let mut out: Vec<_> = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == owner)
        .map(|f| (f.id, micro(fleet_base_fuel_hour(w, host, f))))
        .collect();
    out.sort_unstable();
    out
}

/// Detachment weights must use the same per-hull integer quantization as
/// the selected ships. Rounding the aggregate first can strand a few
/// micro-units in an empty source even when every physical hull leaves.
pub fn fleet_detach_base_micro(w: &World, host: &dyn LandHost, f: &Fleet) -> u64 {
    let named = w.naval.fleets.get(&f.id).map_or(0, |&runtime| {
        w.naval
            .runtime
            .active_ships()
            .filter(|s| s.owner == f.owner && s.fleet == Some(runtime) && s.status == ShipStatus::Available)
            .map(|s| micro(naval_ship_base_fuel_hour(w, host, s)))
            .fold(0u64, u64::saturating_add)
    });
    named.saturating_add(micro(fleet_anonymous_base_fuel_hour(w, f)))
}

pub fn redistribute_fleet_fuel(w: &mut World, host: &dyn LandHost, owner: CountryId, before: &[(u32, u64)], to: Option<u32>) {
    for &(from, base) in before {
        let after = w
            .naval
            .fleet_registry
            .fleets
            .iter()
            .find(|f| f.id == from && f.owner == owner)
            .map_or(0, |f| micro(fleet_base_fuel_hour(w, host, f)));
        transfer_fleet_fuel_share(w, host, owner, from, to, base, after);
    }
    reconcile_unit_fuel_buffers(w, host);
    let capacities: BTreeMap<_, _> = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == owner)
        .map(|f| (f.id, micro(fleet_base_fuel_hour(w, host, f) * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64)))
        .collect();
    let (fuel, _) = split_fuel(w);
    for b in fuel.unit_fuel_buffers.iter_mut().filter(|b| b.branch == 1 && b.owner == owner) {
        if let Some(&capacity) = capacities.get(&b.id) {
            b.capacity_micro = capacity.max(b.stored_micro);
        }
    }
}

pub fn return_unit_fuel_share(w: &mut World, host: &dyn LandHost, key: (u8, u16, u32), numerator: u64, denominator: u64) {
    if denominator == 0 {
        return;
    }
    let Ok(i) = w.logistics.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, b.owner, b.id)) else {
        return;
    };
    let Some(buf) = w.logistics.unit_fuel_buffers.get(i) else {
        return;
    };
    let wanted = aoww_types::cast::to_u64(u128::from(buf.stored_micro) * u128::from(numerator.min(denominator)) / u128::from(denominator));
    let returned_micro = buf.returned_micro;
    let c = key.1 as usize;
    let fuel_c = w.pools.fuel.get(c).copied().unwrap_or(0);
    let carry_c = w.air.fuel_carry.get(c).copied().unwrap_or(0);
    let max_fuel_c = w.pools.max_fuel.get(c).copied().unwrap_or(0);
    let available = host.airport_fuel_national_available(fuel_c, carry_c);
    let capacity = aoww_types::cast::to_u64(max_fuel_c.max(0)).saturating_mul(MICRO);
    let returned = wanted.min(capacity.saturating_sub(available)).min(u64::MAX - returned_micro);
    if returned > 0 {
        let total = available + returned;
        let fuel = total.div_ceil(MICRO);
        if let Some(slot) = w.pools.fuel_mut(c) {
            *slot = aoww_types::cast::to_i64(fuel);
        }
        if let Some(slot) = split_fuel(w).0.fuel_carry.get_mut(c) {
            *slot = aoww_types::cast::to_u32(u128::from(fuel) * u128::from(MICRO) - u128::from(total));
        }
    }
    if let Some(b) = split_fuel(w).0.unit_fuel_buffers.get_mut(i) {
        b.stored_micro -= wanted;
        b.returned_micro += returned;
        b.lost_micro += wanted - returned;
    }
}

pub fn supply_fuel_ratio(w: &World, p: usize) -> f64 {
    let d = &w.st.defines.supply_routing;
    let need = w.logistics.supply_demand.get(p).copied().unwrap_or(0).max(0) as f64;
    let available = w.supply.get(p).copied().unwrap_or(0).max(0) as f64;
    if need > available * (1.0 + d.surplus_supply_ratio_for_zero_fuel_flow as f64) {
        0.0
    } else {
        w.logistics.supply_ratio.get(p).copied().unwrap_or(0).min(1000) as f64 / 1000.0
    }
}

pub fn fleet_physical_fuel_port(w: &World, host: &dyn LandHost, f: &Fleet) -> Option<u32> {
    if let Some(&runtime) = w.naval.fleets.get(&f.id) {
        w.naval
            .runtime
            .active_ships()
            .find(|s| s.owner == f.owner && s.fleet == Some(runtime))
            .and_then(|s| host.named_ship_physical_port(w, s.id.0))
    } else {
        Some(f.base_prov)
    }
}

pub fn live_unit_owners(w: &World, host: &dyn LandHost) -> (BTreeMap<u32, u16>, BTreeMap<u32, u16>) {
    let repairing: BTreeSet<_> = w
        .naval
        .repair_returns
        .values()
        .filter_map(|r| r.origin)
        .chain(w.naval.refit_voyages.values().filter_map(|v| v.origin))
        .chain(w.naval.transfer_voyages.values().filter_map(|v| v.target))
        .collect();
    let divisions = host
        .equipment_live_division_ids_and_owners(w)
        .into_iter()
        .filter(|&(_, owner)| w.alive.get(owner as usize) == Some(&true))
        .collect();
    let fleets = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| {
            w.alive.get(f.owner as usize) == Some(&true) && (f.capitals + f.screens + f.submarines > 0 || repairing.contains(&f.id))
        })
        .map(|f| (f.id, f.owner))
        .collect();
    (divisions, fleets)
}

/// Split/merge moves the physical store with the transferred ship share.
/// National transfers, internal transfers, consumption and loss are separate.
pub fn transfer_unit_fuel(w: &mut World, from: (u8, u16, u32), to: (u8, u16, u32), numerator: u64, denominator: u64) {
    transfer_unit_fuel_in(&mut split_fuel(w).0, from, to, numerator, denominator);
}

/// [`transfer_unit_fuel`] on the fuel view.
pub fn transfer_unit_fuel_in(fuel: &mut LandFuelMut, from: (u8, u16, u32), to: (u8, u16, u32), numerator: u64, denominator: u64) {
    if from == to || denominator == 0 {
        return;
    }
    let Ok(source) = fuel.unit_fuel_buffers.binary_search_by_key(&from, |b| (b.branch, b.owner, b.id)) else {
        return;
    };
    let Some(old) = fuel.unit_fuel_buffers.get(source).cloned() else {
        return;
    };
    let requested =
        aoww_types::cast::to_u64(u128::from(old.stored_micro) * u128::from(numerator.min(denominator)) / u128::from(denominator));
    if requested == 0 {
        return;
    }
    let target = match fuel.unit_fuel_buffers.binary_search_by_key(&to, |b| (b.branch, b.owner, b.id)) {
        Ok(i) => i,
        Err(i) => {
            fuel.unit_fuel_buffers.insert(i, UnitFuelBuffer { branch: to.0, owner: to.1, id: to.2, ..Default::default() });
            i
        }
    };
    let Ok(source) = fuel.unit_fuel_buffers.binary_search_by_key(&from, |b| (b.branch, b.owner, b.id)) else {
        return;
    };
    let (Some(src_buf), Some(tgt_buf)) = (fuel.unit_fuel_buffers.get(source), fuel.unit_fuel_buffers.get(target)) else {
        return;
    };
    let actual = requested
        .min(u64::MAX - src_buf.transferred_out_micro)
        .min(u64::MAX - tgt_buf.transferred_in_micro)
        .min(u64::MAX - tgt_buf.stored_micro);
    if let Some(origin) = fuel.unit_fuel_buffers.get_mut(source) {
        origin.stored_micro -= actual;
        origin.transferred_out_micro += actual;
    }
    if let Some(target) = fuel.unit_fuel_buffers.get_mut(target) {
        target.stored_micro += actual;
        target.transferred_in_micro += actual;
        target.capacity_micro = target.capacity_micro.max(old.capacity_micro).max(target.stored_micro);
        target.last_refill_hour = target.last_refill_hour.max(old.last_refill_hour);
        target.last_consume_hour = target.last_consume_hour.max(old.last_consume_hour);
    }
}

pub fn transfer_fleet_fuel_share(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    from: u32,
    to: Option<u32>,
    before_micro: u64,
    after_micro: u64,
) {
    let removed = before_micro.saturating_sub(after_micro);
    if before_micro == 0 || removed == 0 {
        return;
    }
    if let Some(to) = to {
        transfer_unit_fuel(w, (1, owner.raw(), from), (1, owner.raw(), to), removed, before_micro);
    } else {
        return_unit_fuel_share(w, host, (1, owner.raw(), from), removed, before_micro);
    }
}
