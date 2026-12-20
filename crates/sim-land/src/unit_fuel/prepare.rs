//! Hourly fuel preparation and the hour-required test.
use super::buffers::reconcile_unit_fuel_buffers;
use super::requests::unit_fuel_requests_with_ports_mode;
use super::{Request, UnitFuelBuffer, UnitFuelDayCache, apportion};
use crate::LandHost;
use crate::world_view::split_fuel;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_world::World;
use std::collections::HashSet;

pub fn prepare_navy_fuel_buffers(w: &mut World, host: &dyn LandHost, hour: u64) {
    if w.logistics.unit_fuel_last_hour.is_some_and(|old| old >= hour) {
        return;
    }
    let reachable = host.airport_fuel_reach(w);
    prepare_unit_fuel_at(w, host, hour, true, &reachable);
}

pub fn prepare_unit_fuel_hour(w: &mut World, host: &dyn LandHost, hour: u64) {
    if w.logistics.unit_fuel_last_hour.is_some_and(|old| old >= hour) {
        return;
    }
    let reachable = host.airport_fuel_reach(w);
    prepare_unit_fuel_hour_with_reach(w, host, hour, &reachable);
}

pub fn prepare_unit_fuel_hour_with_reach(w: &mut World, host: &dyn LandHost, hour: u64, reachable: &[bool]) {
    prepare_unit_fuel_hour_with_reach_mode(w, host, hour, reachable, true);
}

/// `cache` carries derived fuel tables across the hours of one day (never saved).
pub fn prepare_unit_fuel_hour_with_reach_cached(
    w: &mut World,
    host: &dyn LandHost,
    hour: u64,
    reachable: &[bool],
    cache: &mut UnitFuelDayCache,
) {
    prepare_unit_fuel_hour_with_reach_mode_cached(w, host, hour, reachable, true, cache);
}

pub fn unit_fuel_hour_required(w: &World, host: &dyn LandHost) -> bool {
    if w.logistics.repair_ship_fuel.iter().any(|b| {
        b.last_refill_hour == w.logistics.unit_fuel_last_hour
            && w.naval.runtime.ship(ShipId(b.ship)).is_some_and(|s| {
                s.owner == b.owner && s.fleet.is_none() && s.status != ShipStatus::Sunk && w.alive.get(s.owner as usize) == Some(&true)
            })
    }) {
        return true;
    }
    let is_fleet_repairing = |fleet_id: u32| {
        w.naval.repair_returns.values().any(|r| r.origin == Some(fleet_id))
            || w.naval.refit_voyages.values().any(|v| v.origin == Some(fleet_id))
            || w.naval.transfer_voyages.values().any(|v| v.target == Some(fleet_id))
    };
    let mut matching = w
        .logistics
        .unit_fuel_buffers
        .iter()
        .filter(|r| r.last_refill_hour == w.logistics.unit_fuel_last_hour && w.alive.get(r.owner as usize) == Some(&true));
    let Some(first) = matching.next() else {
        return false;
    };
    let live_divs: HashSet<(u32, u16)> = host.equipment_live_division_ids_and_owners(w).into_iter().collect();
    if first.branch == 0 {
        if live_divs.contains(&(first.id, first.owner)) {
            return true;
        }
    } else if w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .any(|f| f.id == first.id && f.owner == first.owner && (f.capitals + f.screens + f.submarines > 0 || is_fleet_repairing(f.id)))
    {
        return true;
    }
    let mut div_candidates = HashSet::new();
    let mut fleet_candidates = HashSet::new();
    for r in matching {
        if r.branch == 0 {
            div_candidates.insert((r.id, r.owner));
        } else {
            fleet_candidates.insert((r.id, r.owner));
        }
    }
    if !div_candidates.is_empty() && div_candidates.iter().any(|k| live_divs.contains(k)) {
        return true;
    }
    !fleet_candidates.is_empty()
        && w.naval
            .fleet_registry
            .fleets
            .iter()
            .any(|f| fleet_candidates.contains(&(f.id, f.owner)) && (f.capitals + f.screens + f.submarines > 0 || is_fleet_repairing(f.id)))
}

pub fn prepare_unit_fuel_hour_with_reach_mode(w: &mut World, host: &dyn LandHost, hour: u64, reachable: &[bool], parallel: bool) {
    prepare_unit_fuel_hour_with_reach_mode_cached(w, host, hour, reachable, parallel, &mut UnitFuelDayCache::default());
}

pub fn prepare_unit_fuel_hour_with_reach_mode_cached(
    w: &mut World,
    host: &dyn LandHost,
    hour: u64,
    reachable: &[bool],
    parallel: bool,
    cache: &mut UnitFuelDayCache,
) {
    if w.logistics.unit_fuel_last_hour.is_some_and(|old| old >= hour) {
        return;
    }
    let _hot = host.hot_profile_unit_fuel("UnitFuel");
    prepare_unit_fuel_at_mode(w, host, hour, false, reachable, parallel, cache);
    *split_fuel(w).0.unit_fuel_last_hour = Some(hour);
}

pub fn prepare_unit_fuel_at(w: &mut World, host: &dyn LandHost, hour: u64, navy_only: bool, reachable: &[bool]) {
    prepare_unit_fuel_at_mode(w, host, hour, navy_only, reachable, true, &mut UnitFuelDayCache::default());
}

pub fn prepare_unit_fuel_at_mode(
    w: &mut World,
    host: &dyn LandHost,
    hour: u64,
    navy_only: bool,
    reachable: &[bool],
    parallel: bool,
    cache: &mut UnitFuelDayCache,
) {
    {
        let _hot = host.hot_profile_unit_fuel("FuelReconcile");
        reconcile_unit_fuel_buffers(w, host);
    }
    let requests = unit_fuel_requests_with_ports_mode(
        w,
        host,
        navy_only,
        reachable,
        parallel,
        |f| host.fleet_task_force_physical_port(w, f),
        None,
        cache,
    );
    let ship_requests = {
        let _hot = host.hot_profile_unit_fuel("FuelRepairShips");
        host.repair_ship_fuel_requests(w, reachable)
    };
    let request_indices = match_buffers(split_fuel(w).0.unit_fuel_buffers, &requests);
    let mut by_owner = vec![Vec::new(); w.st.n_countries];
    for (r, &i) in requests.iter().zip(&request_indices) {
        let Some(b) = w.logistics.unit_fuel_buffers.get(i) else {
            continue;
        };
        if b.last_refill_hour.is_some_and(|old| old >= hour) {
            continue;
        }
        if let Some(owner_group) = by_owner.get_mut(r.key.1 as usize) {
            owner_group.push((false, i, r.capacity.saturating_sub(b.stored_micro).min(r.refill).min(u64::MAX - b.transferred_micro)));
        }
    }
    for (i, need) in ship_requests {
        let Some(b) = w.logistics.repair_ship_fuel.get(i) else {
            continue;
        };
        if b.last_refill_hour.is_some_and(|old| old >= hour) {
            continue;
        }
        if let Some(owner_group) = by_owner.get_mut(b.owner as usize) {
            owner_group.push((true, i, need));
        }
    }
    // Each nation has a separate balance. Plan land, fleet and repair grants
    // together, then debit in the original owner and request order.
    let plan = |(owner, group): (usize, &mut Vec<Refill>)| {
        if !group.is_empty() {
            let available = host.airport_fuel_national_available(
                w.pools.fuel.get(owner).copied().unwrap_or(0),
                w.air.fuel_carry.get(owner).copied().unwrap_or(0),
            );
            plan_refills(group, available);
        }
    };
    if parallel
        && aoww_types::parallel::UNIT_FUEL_REFILLS.open(requests.len())
        && (2..=8).contains(&rayon::current_num_threads())
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
    {
        use rayon::prelude::*;
        by_owner.par_iter_mut().enumerate().for_each(plan);
    } else {
        by_owner.iter_mut().enumerate().for_each(plan);
    }
    for (owner, group) in by_owner.into_iter().enumerate() {
        for (ship, i, n) in group {
            let actual = host.airport_fuel_debit_national(w, owner, n);
            let (fuel, _) = split_fuel(w);
            if ship {
                if let Some(b) = fuel.repair_ship_fuel.get_mut(i) {
                    b.stored_micro += actual;
                    b.transferred_micro += actual;
                    b.last_refill_hour = Some(hour);
                }
            } else if let Some(b) = fuel.unit_fuel_buffers.get_mut(i) {
                b.stored_micro += actual;
                b.transferred_micro += actual;
                b.last_refill_hour = Some(hour);
            }
        }
    }
    let (fuel, _) = split_fuel(w);
    for (r, i) in requests.into_iter().zip(request_indices) {
        if r.key.0 == 1 {
            continue;
        }
        let Some(b) = fuel.unit_fuel_buffers.get_mut(i) else {
            continue;
        };
        if b.last_consume_hour.is_some_and(|old| old >= hour) {
            continue;
        }
        let actual = r.consume.min(b.stored_micro);
        b.stored_micro -= actual;
        b.consumed_micro += actual;
        b.last_consume_hour = Some(hour);
    }
}

/// Merge sorted unit keys. On a warm hour this walks the buffers in place.
/// A new unit requires moving the remaining suffix only once. Preserve old
/// ledgers even when no request was made for them, and keep repeated keys.
fn match_buffers(buffers: &mut Vec<UnitFuelBuffer>, requests: &[Request]) -> Vec<usize> {
    let key = |b: &UnitFuelBuffer| (b.branch, b.owner, b.id);
    let mut indices = Vec::with_capacity(requests.len());
    let mut i = 0;
    for (j, r) in requests.iter().enumerate() {
        while buffers.get(i).is_some_and(|b| key(b) < r.key) {
            i += 1;
        }
        if let Some(b) = buffers.get_mut(i).filter(|b| key(b) == r.key) {
            b.capacity_micro = r.capacity.max(b.stored_micro);
            indices.push(i);
            continue;
        }
        let mut tail = buffers.split_off(i).into_iter().peekable();
        for request in requests.get(j..).unwrap_or_default() {
            while tail.peek().is_some_and(|b| key(b) <= request.key) {
                buffers.extend(tail.next());
            }
            if buffers.last().is_none_or(|b| key(b) != request.key) {
                let (branch, owner, id) = request.key;
                buffers.push(UnitFuelBuffer { branch, owner, id, ..Default::default() });
            }
            if let Some(b) = buffers.last_mut() {
                b.capacity_micro = request.capacity.max(b.stored_micro);
                indices.push(buffers.len() - 1);
            }
        }
        buffers.extend(tail);
        break;
    }
    indices
}

type Refill = (bool, usize, u64);

fn plan_refills(group: &mut [Refill], available: u64) {
    if available == 0 {
        for row in group {
            row.2 = 0;
        }
    } else if group.iter().map(|row| u128::from(row.2)).sum::<u128>() > u128::from(available) {
        let needs: Vec<_> = group.iter().map(|row| row.2).collect();
        for (row, share) in group.iter_mut().zip(apportion(available, &needs)) {
            row.2 = share;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn combined_refills_match_ordered_apportionment_even_when_totals_overflow_u64() {
        for amounts in [[0, 0, 0], [3, 3, 3], [u64::MAX, 1, u64::MAX]] {
            for available in [0, 1, 5, 9, 10, u64::MAX] {
                let mut rows = [(false, 7, amounts[0]), (false, 1, amounts[1]), (true, 0, amounts[2])];
                super::plan_refills(&mut rows, available);
                assert_eq!(rows.map(|r| r.2).as_slice(), super::apportion(available, &amounts));
                assert_eq!(rows.map(|(ship, id, _)| (ship, id)), [(false, 7), (false, 1), (true, 0)]);
            }
        }
    }

    use super::{Request, UnitFuelBuffer, match_buffers};

    #[test]
    fn buffer_merge_preserves_old_ledgers_and_original_request_indices() {
        let mut buffers: Vec<_> = [2, 4, 7, 12]
            .into_iter()
            .map(|id| UnitFuelBuffer { id, owner: 3, capacity_micro: 100, stored_micro: 42, transferred_micro: 90, ..Default::default() })
            .collect();
        let mut reference = buffers.clone();
        for keys in [
            vec![(0, 3, 2), (0, 3, 4), (0, 3, 4)],
            vec![(0, 2, 4), (0, 3, 3), (0, 3, 3), (0, 3, 7), (1, 3, 1)],
            vec![(0, 3, 3), (0, 3, 5), (0, 3, 12), (1, 3, 1)],
            vec![],
        ] {
            let reqs: Vec<_> =
                keys.into_iter().enumerate().map(|(j, key)| Request { key, capacity: j as u64 * 16, refill: 0, consume: 0 }).collect();
            let mut expected = Vec::new();
            for r in &reqs {
                let (branch, owner, id) = r.key;
                let index = reference.binary_search_by_key(&r.key, |b| (b.branch, b.owner, b.id)).unwrap_or_else(|i| {
                    reference.insert(i, UnitFuelBuffer { branch, owner, id, ..Default::default() });
                    i
                });
                reference[index].capacity_micro = r.capacity.max(reference[index].stored_micro);
                expected.push(index);
            }
            assert_eq!(match_buffers(&mut buffers, &reqs), expected);
            assert_eq!(buffers, reference);
        }
    }
}
