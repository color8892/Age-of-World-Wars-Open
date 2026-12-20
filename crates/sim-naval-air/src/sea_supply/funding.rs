//! Shared sea-supply funding, delegated from World with the original evaluation order.
use super::{FundedSeaSupplyRoute, FundingRails, SeaSupplyFunding, SeaSupplyShipment, SupplyPlanSnapshot, World};
use crate::NavalAirHost;
use crate::sea_access::{SeaBalanceMemo, SeaRouteChecker, route_blockaded_memo};
use crate::sea_supply::{allied_port_allowances, fund_export_with_port, port_capacity100};
use aoww_rules::supply::ExportHistory;
use aoww_types::CountryId;
use aoww_world::RAIL_LAND;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

#[cfg(feature = "test-support")]
thread_local! {
    static LAST_EXPORT_BATCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Number of independent batches dispatched by the last settlement on this thread.
#[cfg(feature = "test-support")]
pub fn last_export_batches() -> usize {
    LAST_EXPORT_BATCHES.get()
}

pub fn funded_sea_supply_with_balance_memo(
    world: &World,
    host: &dyn NavalAirHost,
    domestic: &SupplyPlanSnapshot,
    balance_memo: &mut SeaBalanceMemo,
) -> SeaSupplyFunding {
    calculate(world, host, domestic, balance_memo, true)
}

/// Ground refresh consumes only deliveries and rail usage. Skip the route
/// summaries used by voyage queries without changing allocation order.
pub fn delivery_allocation(world: &World, host: &dyn NavalAirHost, domestic: &SupplyPlanSnapshot) -> (Vec<(u16, u32, u32)>, Vec<u32>) {
    #[cfg(feature = "test-support")]
    LAST_EXPORT_BATCHES.set(0);
    let result = calculate(world, host, domestic, &mut SeaBalanceMemo::default(), false);
    (result.deliveries, result.edge_used)
}

// Limit temporary replay history by work, not by country ID. Rank only
// owners with a usable budget. Selection must never reorder settlement.
fn busiest_exporters(ranges: &[(usize, usize)], eligible: impl Fn(u16) -> bool) -> Vec<u16> {
    let mut candidates: Vec<_> = ranges
        .iter()
        .enumerate()
        .filter_map(|(i, &(start, end))| {
            let count = end - start;
            let owner = u16::try_from(i).ok()?;
            (count >= 16 && eligible(owner)).then_some((std::cmp::Reverse(count), owner))
        })
        .collect();
    candidates.sort_unstable();
    candidates.into_iter().take(8).map(|(_, c)| c).collect()
}

fn calculate(
    world: &World,
    host: &dyn NavalAirHost,
    domestic: &SupplyPlanSnapshot,
    balance_memo: &mut SeaBalanceMemo,
    collect_routes: bool,
) -> SeaSupplyFunding {
    if world.naval.sea_supply_shipments.is_empty() {
        return SeaSupplyFunding { deliveries: Vec::new(), routes: Vec::new(), edge_used: vec![0; domestic.graph.edges.len()] };
    }

    let n_countries = world.st.n_countries;
    let shipments = &world.naval.sea_supply_shipments;
    let mut owner_ranges = vec![(0usize, 0usize); n_countries];
    let mut monotonic = true;
    let mut prev_owner = 0u16;
    {
        let mut i = 0usize;
        while let Some(s) = shipments.get(i) {
            let o = s.owner;
            if o < prev_owner {
                monotonic = false;
                break;
            }
            prev_owner = o;
            let start = i;
            while shipments.get(i).is_some_and(|sh| sh.owner == o) {
                i += 1;
            }
            if let Some(slot) = owner_ranges.get_mut(o as usize) {
                *slot = (start, i);
            }
        }
    }
    let by_owner = if monotonic {
        Vec::new()
    } else {
        let mut grouped = vec![Vec::<usize>::new(); n_countries];
        for (idx, s) in shipments.iter().enumerate() {
            if let Some(slot) = grouped.get_mut(s.owner as usize) {
                slot.push(idx);
            }
        }
        grouped
    };

    let mut reserved_by_owner = vec![0i64; n_countries];
    for s in &world.naval.sea_shipments {
        if let Some(slot) = reserved_by_owner.get_mut(s.owner as usize) {
            *slot += s.convoys as i64;
        }
    }
    for s in &world.logistics.transit.sailings {
        if let Some(slot) = reserved_by_owner.get_mut(s.owner as usize) {
            *slot += s.convoys as i64;
        }
    }
    for s in &world.commerce.lend_lease.lend_lease_shipments {
        if let Some(slot) = reserved_by_owner.get_mut(s.convoy_owner() as usize) {
            *slot += s.convoys as i64;
        }
    }
    for r in &world.war.conflicts.active_raids {
        if let Some(slot) = reserved_by_owner.get_mut(r.actor as usize) {
            for c in &r.cargo {
                if c.equipment == "convoy" {
                    *slot += c.amount as i64;
                }
            }
        }
    }
    for v in &world.naval.sea_refuel_runtime.voyages {
        if v.finished_hour.is_none()
            && let Some(slot) = reserved_by_owner.get_mut(v.owner as usize)
        {
            *slot += v.convoys as i64;
        }
    }

    // Ground refresh may run several times in one hour. Keep only the last
    // pass, never hold the lock across a callback, and always recompute the
    // route summaries requested by voyage queries through the normal solver.
    let history = &world.logistics.supply_network_cache.export_rails;
    let mut previous =
        if collect_routes { Default::default() } else { std::mem::take(&mut *history.lock().unwrap_or_else(|e| e.into_inner())) };
    let budget_and_hulls = |owner: u16| {
        let budget = super::remaining_export_budget(CountryId(owner), domestic);
        let convoys = *world.pools.convoys.get(usize::from(owner))?;
        let reserved = *reserved_by_owner.get(usize::from(owner))?;
        let hulls = aoww_types::cast::to_u64((i64::from(convoys) - reserved).max(0));
        (budget > 0 && hulls > 0).then_some((budget, hulls))
    };
    let busy =
        if monotonic && !collect_routes { busiest_exporters(&owner_ranges, |owner| budget_and_hulls(owner).is_some()) } else { Vec::new() };
    let mut jobs = Vec::new();
    for owner in 0..aoww_types::cast::to_u16(n_countries) {
        let Some(&range) = owner_ranges.get(owner as usize) else {
            continue;
        };
        let empty = if monotonic { range.0 == range.1 } else { by_owner.get(owner as usize).is_none_or(Vec::is_empty) };
        if empty {
            continue;
        }
        let Some((budget, hulls)) = budget_and_hulls(owner) else { continue };
        let record = busy.contains(&owner);
        jobs.push(Exporter { owner, range, budget, hulls, record, prior: previous.remove(&owner) });
    }
    let pass = Pass { world, host, domestic, collect_routes, by_owner: &by_owner, allied: OnceLock::new() };
    let threads = rayon::current_num_threads().min(8);
    let parallel = threads > 1
        && monotonic
        && !collect_routes
        && jobs.len() > 1
        && aoww_types::parallel::SEA_EXPORT_SHIPMENTS.open(shipments.len())
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed();
    let (result, recorded) = if parallel && let Some(lanes) = partition(&jobs, &domestic.graph.allowed, threads) {
        let _dispatcher = host.hot_profile_named("sea funding parallel");
        let mut batches = BTreeMap::new();
        for (job, slot) in jobs.into_iter().zip(lanes.assignments) {
            batches.entry(slot).or_insert_with(|| (Vec::new(), balance_memo.worker(world, host))).0.push(job);
        }
        debug_assert_eq!(batches.len(), lanes.count);
        #[cfg(feature = "test-support")]
        LAST_EXPORT_BATCHES.set(batches.len());
        let completed: Vec<_> = batches
            .into_par_iter()
            .map(|(_, (batch, mut memo))| {
                let _worker = host.hot_profile_named("sea funding workers");
                pass.settle(batch, &mut memo)
            })
            .collect();
        merge(completed)
    } else {
        pass.settle(jobs, balance_memo)
    };
    if !collect_routes {
        *history.lock().unwrap_or_else(|e| e.into_inner()) = recorded;
    }
    result
}

struct Exporter {
    owner: u16,
    range: (usize, usize),
    budget: u32,
    hulls: u64,
    record: bool,
    prior: Option<ExportHistory>,
}

struct Lanes {
    count: usize,
    assignments: Vec<usize>,
}

// Countries sharing a transit controller can spend the same rail budget.
// Never split such a component, even when the busy exporters are far apart
// in country order. Assign the heaviest components first, then dispatch the
// jobs in their original order within each worker.
fn partition(jobs: &[Exporter], allowed: &[Vec<u16>], threads: usize) -> Option<Lanes> {
    let groups = aoww_logistics::fairness::transit_components(allowed, jobs.iter().map(|job| job.owner))?;
    let mut weights = vec![0usize; allowed.len()];
    let mut total = 0usize;
    for job in jobs {
        let root = *groups.get(usize::from(job.owner))?;
        let workload = job.range.1 - job.range.0;
        *weights.get_mut(root)? += workload;
        total += workload;
    }
    let mut rank: Vec<_> = weights.into_iter().enumerate().filter(|&(_, v)| v > 0).collect();
    let count = threads.min(rank.len()).min(total.div_ceil(24));
    if count < 2 || total < 64 {
        return None;
    }
    rank.sort_unstable_by_key(|&(g, len)| (std::cmp::Reverse(len), g));
    let mut costs = vec![0usize; count];
    let mut slots = vec![0usize; allowed.len()];
    for (g, len) in rank {
        let (slot, cost) = costs.iter_mut().enumerate().min_by_key(|(_, load)| **load)?;
        *cost += len;
        *slots.get_mut(g)? = slot;
    }
    let assignments = jobs.iter().map(|job| slots.get(*groups.get(usize::from(job.owner))?).copied()).collect::<Option<Vec<_>>>()?;
    Some(Lanes { count, assignments })
}

type FundedBatch = (SeaSupplyFunding, BTreeMap<u16, ExportHistory>);

fn merge(completed: Vec<FundedBatch>) -> FundedBatch {
    let mut completed = completed.into_iter();
    let (mut result, mut recorded) = completed.next().unwrap_or_default();
    for (other, history) in completed {
        recorded.extend(history);
        result.deliveries.extend(other.deliveries);
        for (left, right) in result.edge_used.iter_mut().zip(other.edge_used) {
            debug_assert!(*left == 0 || right == 0, "workers shared a rail");
            *left = left.saturating_add(right);
        }
    }
    // Stable: multiple shipments of one country retain request order.
    result.deliveries.sort_by_key(|r| r.0);
    (result, recorded)
}

struct Pass<'a> {
    world: &'a World,
    host: &'a dyn NavalAirHost,
    domestic: &'a SupplyPlanSnapshot,
    collect_routes: bool,
    by_owner: &'a [Vec<usize>],
    allied: OnceLock<BTreeMap<(u16, u32), u32>>,
}

impl Pass<'_> {
    fn settle(&self, jobs: Vec<Exporter>, balance_memo: &mut SeaBalanceMemo) -> FundedBatch {
        let (world, host, domestic, collect_routes, by_owner, allied) =
            (self.world, self.host, self.domestic, self.collect_routes, self.by_owner, &self.allied);
        let shipments = &world.naval.sea_supply_shipments;
        let mut recorded = BTreeMap::new();
        let mut rails = FundingRails::new();
        let mut result = SeaSupplyFunding { deliveries: Vec::new(), routes: Vec::new(), edge_used: Vec::new() };
        let mut ports = HashMap::<u32, u32>::default();
        let mut receiving = HashMap::<u32, u32>::default();
        let mut route_checker = SeaRouteChecker::new(world);

        for Exporter { owner, range, mut budget, mut hulls, record, prior } in jobs {
            ports.clear();
            receiving.clear();
            route_checker.prepare_owner(world, CountryId(owner));
            // Only busy exporters justify the pass over the residual graph.
            // Owners may share railways, so build this key in settlement order.
            if record && let Some(root) = world.capital.get(usize::from(owner)) {
                rails.ensure_init(domestic);
                rails.replay = aoww_rules::supply::ExportReplay::start(&domestic.graph, &rails.remaining, owner, root.raw(), prior);
            }

            let mut process_shipment = |s: &SeaSupplyShipment| -> bool {
                if hulls == 0 || budget == 0 {
                    return false;
                }
                let Some(&target) = s.route.provinces.last() else {
                    return true;
                };
                let Some(&source) = s.route.provinces.first() else {
                    return true;
                };
                let effective = hulls.min(s.convoys as u64);
                hulls -= effective;
                if effective == 0 || s.initial_convoys == 0 {
                    return true;
                }
                if world.controller.get(source as usize) != Some(&aoww_types::CountryId(owner)) {
                    return true;
                }
                if world.logistics.rail_connected.get(source as usize) != Some(&RAIL_LAND)
                    || ports.get(&source) == Some(&0)
                    || receiving.get(&target) == Some(&0)
                {
                    return true;
                }
                // An allied port stays a target only while its share lasts.
                // Allowances only contain foreign users: their need rows
                // exclude the port holder itself. Keep own-port queries lazy.
                let target_owned = world.controller.get(target as usize) == Some(&CountryId(owner));
                let share = if target_owned {
                    None
                } else {
                    allied.get_or_init(|| allied_port_allowances(world, host)).get(&(owner, target)).copied()
                };
                if (!target_owned && share.is_none())
                    || share == Some(0)
                    || !route_checker.convoy_route_open(world, host, &s.route)
                    || route_blockaded_memo(world, host, CountryId(owner), &s.route, balance_memo)
                    || s.initial_convoys == 0
                {
                    return true;
                }
                let target_left = receiving.entry(target).or_insert_with(|| share.unwrap_or_else(|| port_capacity100(world, target)));
                let request = aoww_types::cast::to_u32(s.capacity100 as u64 * effective / s.initial_convoys as u64);
                let max_wanted = request.min(*target_left).min(budget);
                if max_wanted == 0 {
                    return true;
                }
                let port = ports.entry(source).or_insert_with(|| super::export_port_budget(world, CountryId(owner), source, domestic));
                if *port == 0 {
                    return true;
                }
                let amount = fund_export_with_port(
                    world,
                    CountryId(owner),
                    source,
                    request.min(*target_left),
                    domestic,
                    &mut budget,
                    port,
                    &mut rails,
                );
                if amount < max_wanted && *port > 0 {
                    *port = 0;
                }
                *target_left -= amount;
                if amount > 0 {
                    result.deliveries.push((owner, target, amount));
                    if !collect_routes {
                        return true;
                    }
                    // The replacement-time rule counts consecutive sea-zone
                    // visits, not every sea province. Unknown regions cannot
                    // manufacture a travel-time estimate from a valid voyage.
                    let zones = s
                        .route
                        .provinces
                        .iter()
                        .skip(1)
                        .take(s.route.provinces.len().saturating_sub(2))
                        .try_fold((None::<u16>, 0u32), |(previous, count), &p| {
                            let zone = *world.st.prov_sea_zone.get(p as usize)?;
                            ((zone as usize) < world.st.num_sea_zones).then_some((Some(zone), count + u32::from(previous != Some(zone))))
                        })
                        .map(|(_, count)| count)
                        .filter(|&count| count > 0);
                    if let Some(sea_zones) = zones {
                        result.routes.push(FundedSeaSupplyRoute {
                            owner,
                            source,
                            target,
                            distance_m: s.route.distance_m,
                            sea_zones,
                            capacity100: amount,
                        });
                    }
                }
                true
            };

            if by_owner.is_empty() {
                if let Some(slice) = shipments.get(range.0..range.1) {
                    for s in slice {
                        if !process_shipment(s) {
                            break;
                        }
                    }
                }
            } else if let Some(indices) = by_owner.get(owner as usize) {
                for &idx in indices {
                    if let Some(s) = shipments.get(idx)
                        && !process_shipment(s)
                    {
                        break;
                    }
                }
            }
            if let Some(replay) = rails.replay.take() {
                recorded.insert(owner, replay.finish());
            }
        }

        result.edge_used = rails.into_edge_used(domestic.graph.edges.len());
        (result, recorded)
    }
}

#[cfg(test)]
#[path = "funding_unit_tests.rs"]
mod tests;
