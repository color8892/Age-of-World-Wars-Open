//! Independent pre-fast-path funding oracle and bounded synthetic witnesses.
use aoww_core::sim::CountryId;
use aoww_core::sim::{DivisionKind, FULL, Sailing};
use aoww_core::testkit::scenarios::allied_port_allowances;
use aoww_core::testkit::scenarios::convoy_route_open;
use aoww_core::testkit::scenarios::current_domestic_supply_plan;
use aoww_core::testkit::scenarios::damage_railway_edge;
use aoww_core::testkit::scenarios::funded_sea_supply;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::rail_capacity_land;
use aoww_core::testkit::scenarios::refresh_supply_demand;
use aoww_core::testkit::scenarios::route_blockaded_memo;
use aoww_core::testkit::steps::railway_graph_valid;
use aoww_sim_economy::lend_lease::lend_lease_convoys_at_sea;
use aoww_sim_economy::supply;
use aoww_sim_naval_air::sea_access::SeaBalanceMemo;
use aoww_sim_naval_air::sea_refuel::sea_refuel_reserved_convoys;
use aoww_sim_naval_air::sea_supply::deliver_sea_supply_projection;
use aoww_sim_naval_air::sea_supply::port_capacity100;
use aoww_sim_naval_air::sea_supply::supply_edge_capacity100;
use aoww_sim_naval_air::sea_supply::{ExportRails, FundedSeaSupplyRoute, SeaSupplyFunding};
use aoww_world::state::naval_invasion::SeaShipment;
use aoww_world::{RAIL_LAND, RAIL_NAVAL, RAIL_NONE, World, supply_disruption_throughput_factor};
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::Arc;

fn legacy_funded_sea_supply_with_balance_memo(
    w: &World,
    domestic: &supply::GroundSupplyPlan,
    balance_memo: &mut aoww_sim_naval_air::sea_access::SeaBalanceMemo,
) -> SeaSupplyFunding {
    let mut result = SeaSupplyFunding { deliveries: Vec::new(), routes: Vec::new(), edge_used: vec![0; domestic.graph.edges.len()] };
    let mut rails = ExportRails::new(domestic);
    let allied = allied_port_allowances(w);
    for owner in 0..w.st.n_countries as u16 {
        let mut budget = aoww_sim_naval_air::sea_supply::remaining_export_budget(CountryId(owner), domestic);
        let mut ports = BTreeMap::new();
        let mut receiving = BTreeMap::<u32, u32>::new();
        let trade: i64 = w.naval.sea_shipments.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum();
        let voyages: i64 = w.logistics.transit.sailings.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum();
        let mut hulls = (w.pools.convoys[owner as usize] as i64
            - trade
            - voyages
            - lend_lease_convoys_at_sea(w, CountryId(owner))
            - aoww_sim_intel::raids::setup::raid_reserved_convoys(w, CountryId(owner))
            - sea_refuel_reserved_convoys(w, CountryId(owner)))
        .max(0) as u64;
        for s in w.naval.sea_supply_shipments.iter().filter(|s| s.owner == owner) {
            let target = *s.route.provinces.last().unwrap();
            let source = s.route.provinces[0];
            let effective = hulls.min(s.convoys as u64);
            hulls -= effective;
            // An allied port stays a target only while its share lasts.
            let share = allied.get(&(owner, target)).copied();
            if w.controller.get(source as usize) != Some(&aoww_types::CountryId(owner))
                || (w.controller.get(target as usize) != Some(&aoww_types::CountryId(owner)) && share.is_none())
                || !convoy_route_open(w, CountryId(owner), &s.route, false)
                || route_blockaded_memo(w, CountryId(owner), &s.route, balance_memo)
                || s.initial_convoys == 0
            {
                continue;
            }
            let target_left = receiving.entry(target).or_insert_with(|| share.unwrap_or_else(|| port_capacity100(w, target)));
            let request = (s.capacity100 as u64 * effective / s.initial_convoys as u64) as u32;
            let amount = aoww_sim_naval_air::sea_supply::fund_export(
                w,
                CountryId(owner),
                source,
                request.min(*target_left),
                domestic,
                &mut budget,
                &mut ports,
                &mut rails,
            );
            *target_left -= amount;
            if amount > 0 {
                result.deliveries.push((owner, target, amount));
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
                        let zone = *w.st.prov_sea_zone.get(p as usize)?;
                        ((zone as usize) < w.st.num_sea_zones).then_some((Some(zone), count + u32::from(previous != Some(zone))))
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
        }
    }
    for (i, &used) in rails.used.iter().enumerate() {
        result.edge_used[i] = used - domestic.allocation.edge_used[i];
    }
    result
}

use aoww_core::testkit::ports::{complete_bytes, fixture};

fn assert_funding(a: &SeaSupplyFunding, b: &SeaSupplyFunding) {
    assert_eq!(a.deliveries, b.deliveries);
    assert_eq!(a.routes, b.routes);
    assert_eq!(a.edge_used, b.edge_used);
}

fn compare(w: &World, save_valid: bool) -> SeaSupplyFunding {
    let plan = current_domestic_supply_plan(w);
    let bytes = save_valid.then(|| complete_bytes(w));
    let shipments = w.naval.sea_supply_shipments.clone();
    let funded = w.naval.sea_supply_funded.clone();
    let convoys = w.pools.convoys.clone();
    let mut actual_memo = SeaBalanceMemo::default();
    let mut legacy_memo = SeaBalanceMemo::default();
    let actual = aoww_sim_naval_air::sea_supply::funding::funded_sea_supply_with_balance_memo(
        w,
        aoww_core::sim::naval_air_rules(),
        &plan,
        &mut actual_memo,
    );
    let expected = legacy_funded_sea_supply_with_balance_memo(w, &plan, &mut legacy_memo);
    assert_funding(&actual, &expected);
    let (deliveries, edges) = aoww_sim_economy::EconomyHost::funded_sea_supply(aoww_core::sim::economy_rules(), w, &plan);
    assert_eq!(deliveries, expected.deliveries);
    assert_eq!(edges, expected.edge_used);
    // A fresh memo per call: nothing may leak between invocations.
    let again = aoww_sim_naval_air::sea_supply::funding::funded_sea_supply_with_balance_memo(
        w,
        aoww_core::sim::naval_air_rules(),
        &plan,
        &mut SeaBalanceMemo::default(),
    );
    assert_funding(&actual, &again);
    assert_funding(&actual, &funded_sea_supply(w, &plan));
    assert_eq!(actual.edge_used.len(), plan.graph.edges.len());
    assert_eq!(shipments, w.naval.sea_supply_shipments);
    assert_eq!(funded, w.naval.sea_supply_funded);
    assert_eq!(convoys, w.pools.convoys);
    if let Some(bytes) = bytes {
        assert_eq!(bytes, complete_bytes(w), "funding query must preserve complete save bytes");
    }
    actual
}

#[test]
fn sea_supply_fast_paths_empty_shipments_keep_edge_shape_with_other_busy_ledgers() {
    let mut w = fixture(false);
    rail_capacity_land(&mut w);
    let result = compare(&w, true);
    assert!(result.deliveries.is_empty() && result.routes.is_empty());
    assert!(!result.edge_used.is_empty(), "empty voyages still retain the actual graph edge shape");
    assert!(result.edge_used.iter().all(|&used| used == 0));
    // Component-only busy ledgers deliberately need no live sailing identity.
    w.naval.sea_shipments.push(SeaShipment { owner: 0, convoys: 73, ..Default::default() });
    w.logistics.transit.sailings.push(Sailing { owner: 1, convoys: 91, ..Default::default() });
    let result = compare(&w, false);
    assert!(result.deliveries.is_empty() && result.routes.is_empty());
    assert!(result.edge_used.iter().all(|&used| used == 0));
}

#[test]
fn sea_supply_fast_paths_owned_ports_fund_in_order_and_skip_owners_without_voyages() {
    let mut w = fixture(true);
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.iter().all(|s| s.owner == 0));
    assert!(w.naval.sea_supply_shipments.iter().any(|s| s.route.provinces[0] == 61));
    assert!(w.naval.sea_supply_shipments.iter().any(|s| s.route.provinces[0] == 62));
    let allowances = allied_port_allowances(&w);
    for &(_, port) in allowances.keys() {
        assert!(!allowances.contains_key(&(w.controller[port as usize].raw(), port)));
    }
    let result = compare(&w, true);
    assert!(result.deliveries.iter().any(|&(owner, _, amount)| owner == 0 && amount > 0));
    // A busy owner with no supply voyages must not affect owner zero's ledger.
    w.naval.sea_shipments.push(SeaShipment { owner: 1, convoys: 500, ..Default::default() });
    w.logistics.transit.sailings.push(Sailing { owner: 1, convoys: 500, ..Default::default() });
    assert_funding(&result, &compare(&w, false));
}

#[test]
fn sea_supply_fast_paths_allied_shares_multiple_owners_and_sources_match_legacy() {
    let mut w = fixture(true);
    w.controller[63] = aoww_types::CountryId(1);
    w.capital[1] = aoww_types::ProvinceId(63);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.commerce.trade.routes.insert(
        (0, 1),
        aoww_economy::trade::CachedLandRoute { checked_day: w.day, capitals: [w.capital[0], w.capital[1]], connected: false },
    );
    for (owner, province) in [(0, 63), (1, 61)] {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), province, DivisionKind::Infantry, 0);
        d.strength = FULL;
        w.divisions.push(d);
    }
    refresh_supply_demand(&mut w);
    rail_capacity_land(&mut w);
    let allowances = allied_port_allowances(&w);
    let share = allowances.get(&(0, 63)).copied().expect("foreign troops receive an allied share");
    assert!(share > 0);
    assert!(!allowances.contains_key(&(1, 63)), "port holder never receives an allied allowance");
    assert!(!allowances.contains_key(&(0, 61)), "the other port holder is also excluded");
    prepare_sea_supply(&mut w);
    // Keep a real source/target sea route for both owner passes, even when the
    // synthetic planner did not need to create the reciprocal daily shipment.
    if !w.naval.sea_supply_shipments.iter().any(|s| s.owner == 1) {
        let mut reverse =
            w.naval.sea_supply_shipments.iter().find(|s| s.owner == 0 && s.route.provinces.last() == Some(&63)).unwrap().clone();
        reverse.owner = 1;
        reverse.route.provinces.reverse();
        w.naval.sea_supply_shipments.push(reverse);
        w.naval.sea_supply_shipments.sort_by_key(|s| (s.owner, *s.route.provinces.last().unwrap(), s.route.provinces[0]));
    }
    assert!(w.naval.sea_supply_shipments.iter().any(|s| s.owner == 0 && s.route.provinces[0] == 61));
    assert!(w.naval.sea_supply_shipments.iter().any(|s| s.owner == 0 && s.route.provinces[0] == 62));
    assert!(w.naval.sea_supply_shipments.iter().any(|s| s.owner == 1));
    let result = compare(&w, true);
    let foreign: u32 = result.deliveries.iter().filter(|&&(owner, port, _)| owner == 0 && port == 63).map(|r| r.2).sum();
    assert!(foreign > 0 && foreign <= share);
}

#[test]
fn sea_supply_fast_paths_rejected_and_zero_initial_voyages_keep_hull_order_and_memo() {
    let mut w = fixture(false);
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.len() >= 2);
    // These are nonserialized component witnesses: an invalid source still
    // consumes its effective hull allocation before the original route gate.
    let source = w.naval.sea_supply_shipments[0].route.provinces[0];
    w.pools.convoys[0] = w.naval.sea_supply_shipments[0].convoys as i32;
    assert!(w.pools.convoys[0] > 0);
    w.controller[source as usize] = aoww_types::CountryId(1);
    assert!(compare(&w, false).deliveries.is_empty(), "rejected first voyage still spends the remaining hull budget");
    w.controller[source as usize] = aoww_types::CountryId(0);
    w.naval.sea_supply_shipments[0].initial_convoys = 0;
    assert!(compare(&w, false).deliveries.is_empty(), "zero-initial first voyage is rejected after spending hulls");
    // A nonempty invalid route, and then an exhausted hull
    // budget, retain all original checks rather than being filtered up front.
    w.naval.sea_supply_shipments[0].route.provinces[1] = u32::MAX;
    let _ = compare(&w, false);
    w.pools.convoys[0] = 0;
    let result = compare(&w, false);
    assert!(result.deliveries.is_empty());
}

// Independent original projection body from this batch's frozen before-files.zip.
// Append this block to sea_supply_fast_path_tests.rs; existing funding oracle is untouched.
fn legacy_import_projection(w: &mut World, deliveries: &[(u16, u32, u32)]) {
    let mut grouped = BTreeMap::<(u16, u32), u32>::new();
    for &(owner, port, capacity) in deliveries {
        let n = grouped.entry((owner, port)).or_default();
        *n = n.saturating_add(capacity);
    }
    for ((owner, port), capacity) in grouped {
        let mut best = vec![0u32; w.controller.len()];
        let mut heap = BinaryHeap::new();
        best[port as usize] = capacity;
        heap.push((capacity, std::cmp::Reverse(port)));
        while let Some((flow, std::cmp::Reverse(p))) = heap.pop() {
            let i = p as usize;
            if best[i] != flow {
                continue;
            }
            if w.controller[i] == owner && w.logistics.rail_connected[i] != RAIL_LAND {
                // The destination port was already disrupted when funded.
                // Downstream nodes still suffer their own local disruption;
                // do not reduce the through-flow again at each rail vertex.
                let factor = if p == port { 1.0 } else { supply_disruption_throughput_factor(w.logistics.supply_disruption[i]) };
                w.logistics.hub_supply[i] = w.logistics.hub_supply[i].max(flow as f32 / 100.0 * factor);
                w.logistics.rail_connected[i] = RAIL_NAVAL;
            }
            for edge in w.logistics.railway_start[i] as usize..w.logistics.railway_start[i + 1] as usize {
                let q = w.logistics.railway_adj[edge] as usize;
                if w.logistics.rail_connected[q] == RAIL_LAND
                    || !(w.controller[q] == owner || aoww_world::helpers::is_ally(w, owner, w.controller[q].raw()))
                {
                    continue;
                }
                let next = flow.min(supply_edge_capacity100(w, p, q as u32));
                if next > best[q] {
                    best[q] = next;
                    heap.push((next, std::cmp::Reverse(q as u32)));
                }
            }
        }
    }
}

fn import_projection_seed() -> World {
    let mut w = fixture(true);
    w.logistics.hub_supply.fill(0.0);
    w.logistics.rail_connected.fill(RAIL_NONE);
    w.logistics.supply_disruption.fill(0);
    w
}

fn assert_import_projection(seed: &World, deliveries: &[(u16, u32, u32)]) -> World {
    assert!(railway_graph_valid(seed));
    let _ = complete_bytes(seed);
    let mut reference = seed.clone();
    let mut candidate = seed.clone();
    legacy_import_projection(&mut reference, deliveries);
    deliver_sea_supply_projection(&mut candidate, aoww_core::sim::naval_air_rules(), deliveries);
    assert_eq!(
        candidate.logistics.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        reference.logistics.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(candidate.logistics.rail_connected, reference.logistics.rail_connected);
    assert_eq!(complete_bytes(&candidate), complete_bytes(&reference), "complete current Header payload");
    candidate
}

#[test]
fn sea_import_projection_scratch_same_port_owners_and_zero_roots_match_original() {
    let mut w = import_projection_seed();
    w.controller[62] = aoww_types::CountryId(1);
    w.controller[63] = aoww_types::CountryId(1);
    w.capital[1] = aoww_types::ProvinceId(62);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    // First group reaches 62 without owning it. The later owner's weaker
    // search must not inherit that first best[] value and suppress its visit.
    let deliveries = [(1, 61, 200), (0, 61, 1600), (0, 61, 100), (1, 63, 0)];
    let result = assert_import_projection(&w, &deliveries);
    assert!(result.logistics.hub_supply[62] > 0.0, "later owner really reaches its own node");
    assert_eq!(result.logistics.rail_connected[62], RAIL_NAVAL);
    assert_eq!(result.logistics.hub_supply[63].to_bits(), 0.0f32.to_bits());
    assert_eq!(result.logistics.rail_connected[63], RAIL_NAVAL, "a zero-capacity root is still visited");
}

#[test]
fn sea_import_projection_scratch_paths_ties_damage_cooldown_and_land_gate_match_original() {
    let mut seed = import_projection_seed();
    {
        let st = Arc::make_mut(&mut seed.st);
        let d = Arc::make_mut(&mut st.defines);
        d.railway_base_flow = 8.0;
        d.railway_flow_penalty_per_damaged = 4.0;
        d.railway_min_flow = 0.0;
    }
    // Close a small cycle around an existing land-rail segment. Equal-width
    // alternatives retain the original (flow, Reverse(province)) heap order.
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut seed, &[13, 14, 26, 25], 1));
    let untouched = (0..seed.controller.len()).find(|&p| seed.logistics.railway_start[p] == seed.logistics.railway_start[p + 1]).unwrap();
    seed.logistics.hub_supply[untouched] = -0.0;
    for variant in 0..4 {
        let mut w = seed.clone();
        if variant == 1 {
            assert!(damage_railway_edge(&mut w, 13, 25));
        }
        if variant == 2 {
            w.logistics.rail_connected[37] = RAIL_LAND;
            w.logistics.hub_supply[37] = 17.0;
        }
        if variant == 3 {
            w.logistics.railway_conversion_cooldown[25] = 2;
        }
        let result = assert_import_projection(&w, &[(0, 62, 900), (0, 61, 400), (0, 61, 500)]);
        assert_eq!(result.logistics.hub_supply[untouched].to_bits(), (-0.0f32).to_bits());
        if variant == 1 {
            // The damaged direct edge gives 400; the cycle improves it to 800,
            // leaving the earlier 400 heap entry stale.
            assert_eq!(result.logistics.hub_supply[13].to_bits(), 8.0f32.to_bits());
        }
        if variant == 2 {
            assert_eq!(result.logistics.rail_connected[37], RAIL_LAND);
            assert_eq!(result.logistics.hub_supply[37].to_bits(), 17.0f32.to_bits());
        }
    }
}

#[test]
fn sea_import_projection_scratch_empty_alliance_and_changed_invocations_match_original() {
    let seed = import_projection_seed();
    let _ = assert_import_projection(&seed, &[]);
    for allied in [false, true] {
        let mut w = seed.clone();
        w.diplomacy.subjects.overlord.fill(None);
        w.diplomacy.factions.leader.fill(None);
        w.controller[62] = aoww_types::CountryId(1);
        w.controller[49] = aoww_types::CountryId(1);
        w.capital[1] = aoww_types::ProvinceId(49);
        if allied {
            w.diplomacy.factions.leader[0] = Some(0);
            w.diplomacy.factions.leader[1] = Some(0);
        }
        let first = assert_import_projection(&w, &[(1, 62, 300)]);
        assert_eq!(first.logistics.hub_supply[49] > 0.0, allied, "foreign-controlled transit uses the original alliance gate");
        let mut next = first;
        next.logistics.hub_supply.fill(0.0);
        next.logistics.rail_connected.fill(RAIL_NONE);
        next.logistics.railway_conversion_cooldown[61] = 2;
        let after = assert_import_projection(&next, &[(0, 61, u32::MAX), (0, 61, 1), (1, 62, 0)]);
        assert_eq!(after.logistics.rail_connected[62], RAIL_NAVAL);
    }
}

#[test]
fn sea_import_projection_scratch_invalid_port_is_ignored() {
    // The original body indexed out of bounds here. Production now uses checked
    // access, and loading rejects such a funded port, so the row has no effect.
    let seed = import_projection_seed();
    let invalid = seed.controller.len() as u32;
    for capacity in [0, 1] {
        let mut candidate = seed.clone();
        deliver_sea_supply_projection(&mut candidate, aoww_core::sim::naval_air_rules(), &[(0, invalid, capacity)]);
        assert_eq!(complete_bytes(&candidate), complete_bytes(&seed));
        let valid = assert_import_projection(&seed, &[(0, 61, 300)]);
        let mut mixed = seed.clone();
        deliver_sea_supply_projection(&mut mixed, aoww_core::sim::naval_air_rules(), &[(0, invalid, capacity), (0, 61, 300)]);
        assert_eq!(complete_bytes(&mixed), complete_bytes(&valid), "a bad row leaves the other ports unchanged");
    }
    // Deliberately malformed zero-province input: only prove the bounds
    // contract, never claim this malformed world passes full save validation.
    let mut candidate = seed.clone();
    candidate.controller.clear();
    let rail = candidate.logistics.rail_connected.clone();
    let hub: Vec<_> = candidate.logistics.hub_supply.iter().map(|v| v.to_bits()).collect();
    deliver_sea_supply_projection(&mut candidate, aoww_core::sim::naval_air_rules(), &[(0, 0, 0)]);
    assert_eq!(candidate.logistics.rail_connected, rail);
    assert_eq!(candidate.logistics.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), hub);
}

#[test]
fn repeated_export_rail_payments_match_the_legacy_solver_after_a_partial_change() {
    let mut w = fixture(true);
    prepare_sea_supply(&mut w);
    // Split the traffic into small shipments so that several residual
    // payments are made before and after a changed request.
    let mut sample = w.naval.sea_supply_shipments[0].clone();
    sample.initial_convoys = 1;
    sample.convoys = 1;
    sample.capacity100 = 10;
    w.naval.sea_supply_shipments = vec![sample; 24];
    let first = compare(&w, false);
    assert!(first.deliveries.len() > 8);
    assert!(first.edge_used.iter().any(|&v| v > 0));
    assert!(!w.logistics.supply_network_cache.export_rails.lock().unwrap().is_empty());
    assert_funding(&first, &compare(&w, false));
    w.naval.sea_supply_shipments[7].capacity100 = 3;
    let changed = compare(&w, false);
    assert_ne!(first.deliveries, changed.deliveries);
    assert_funding(&changed, &compare(&w, false));
    let cold = w.clone();
    assert!(cold.logistics.supply_network_cache.export_rails.lock().unwrap().is_empty());
    assert_funding(&changed, &compare(&cold, false));
}

#[test]
fn parallel_sea_funding_publishes_only_the_matching_ground_ledger() {
    use aoww_sim_economy::supply::ground_refresh::try_refresh_ground_supply_at;
    let mut seed = fixture(true);
    prepare_sea_supply(&mut seed);
    let mut shipment = seed.naval.sea_supply_shipments[0].clone();
    shipment.initial_convoys = 1;
    shipment.convoys = 1;
    shipment.capacity100 = 5;
    seed.naval.sea_supply_shipments = vec![shipment; 96];
    let reference = compare(&seed, false);
    assert!(reference.deliveries.len() > 16);
    for n in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap();
        let mut w = seed.clone();
        for (hour, convoys, wanted) in [(0, 100, 5), (0, 100, 2), (0, 12, 2), (1, 12, 2), (2, 100, 5)] {
            w.pools.convoys[0] = convoys;
            w.naval.sea_supply_shipments[7].capacity100 = wanted;
            let mut cold = w.clone();
            let expected = compare(&cold, false);
            cold.logistics.supply_network_cache = Default::default();
            try_refresh_ground_supply_at::<aoww_rules::supply::NoopProfiler>(&mut cold, aoww_core::sim::economy_rules(), hour).unwrap();
            pool.install(|| {
                try_refresh_ground_supply_at::<aoww_rules::supply::NoopProfiler>(&mut w, aoww_core::sim::economy_rules(), hour)
            })
            .unwrap();
            assert_eq!(w.naval.sea_supply_funded, expected.deliveries);
            assert_eq!(w.naval.sea_supply_funded, cold.naval.sea_supply_funded);
            assert_eq!(w.supply, cold.supply);
            assert_eq!(w.logistics.rail_connected, cold.logistics.rail_connected);
            assert_eq!(w.logistics.supply_ratio, cold.logistics.supply_ratio);
            let guard = w.logistics.supply_network_cache.sea_funding.lock().unwrap();
            let cached = guard.as_ref().unwrap();
            assert_eq!(cached.deliveries, expected.deliveries);
            assert_eq!(cached.edge_used, expected.edge_used);
            assert_eq!(cached.shipments, w.naval.sea_supply_shipments);
        }
    }
}

#[test]
fn direct_capital_exports_use_no_train_slots() {
    let mut w = fixture(true);
    prepare_sea_supply(&mut w);
    let shipment = &w.naval.sea_supply_shipments[0];
    let source = shipment.route.provinces[0];
    let owner = CountryId(shipment.owner);
    w.capital[owner.index()] = aoww_types::ProvinceId(source);
    let mut plan = current_domestic_supply_plan(&w);
    std::sync::Arc::make_mut(&mut plan.graph).train_scale[owner.index()] = 0;
    let mut rails = ExportRails::new(&plan);
    let mut budget = 12;
    let mut ports = std::collections::BTreeMap::from([(source, 10)]);
    for amount in [6, 4] {
        assert_eq!(aoww_sim_naval_air::sea_supply::fund_export(&w, owner, source, 6, &plan, &mut budget, &mut ports, &mut rails), amount);
    }
    assert_eq!(budget, 2);
    assert_eq!(ports[&source], 0);
}
