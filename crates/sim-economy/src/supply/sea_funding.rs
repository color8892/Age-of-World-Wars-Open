//! Daily sea-supply funding: shipment owners, hulls, passages and the cached funding result.

use super::{Arc, CachedSeaFunding, GroundSupplyPlan, World, distribution};
use crate::EconomyHost;
use aoww_logistics::shipments::SeaSupplyShipment;
use aoww_types::CountryId;
use aoww_world::helpers::port_capacity100;
use aoww_world::state::supply::{export_port_budget, remaining_export_budget};
use aoww_world::{RAIL_LAND, Static};

fn sea_supply_small_map_geo_hash(st: &Static) -> u64 {
    let map = &st.map;
    if !st.data_fingerprint.simulation_digest.is_empty() || map.adj_len_m.len() > 4096 {
        return 0;
    }
    let mut h = 0x517c_c1b7_2722_0a95u64;
    for def in &map.defs {
        let tag = ((def.kind as u64) << 1) | u64::from(def.coastal);
        h = (h.rotate_left(5) ^ tag).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    for &s in &map.adj_start {
        h = (h.rotate_left(5) ^ u64::from(s)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    for &a in &map.adj {
        h = (h.rotate_left(5) ^ u64::from(a)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    for &l in &map.adj_len_m {
        h = (h.rotate_left(5) ^ u64::from(l)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    for &(a, b) in map.sea_passages.keys() {
        h = (h.rotate_left(5) ^ u64::from(a)).wrapping_mul(0x517c_c1b7_2722_0a95);
        h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    h
}

// The sea-funding cache key below is built by `build_cached_sea_funding` and re-checked by
// `sea_funding_matches`. Both go through these `_into` helpers, so the key has one definition.
fn sea_supply_shipment_owners_into(n_countries: usize, shipments: &[SeaSupplyShipment], owners: &mut Vec<u16>) {
    owners.clear();
    owners.extend(shipments.iter().filter_map(|s| ((s.owner as usize) < n_countries).then_some(s.owner)));
    owners.sort_unstable();
    owners.dedup();
}

fn sea_supply_shipment_owners(n_countries: usize, shipments: &[SeaSupplyShipment]) -> Vec<u16> {
    let mut owners = Vec::new();
    sea_supply_shipment_owners_into(n_countries, shipments, &mut owners);
    owners
}

fn sea_supply_free_hulls(convoys: &[i32], owner: CountryId, reserved: &[i64]) -> u64 {
    aoww_types::cast::to_u64(
        (i64::from(convoys.get(owner.index()).copied().unwrap_or(0)) - reserved.get(owner.index()).copied().unwrap_or(0)).max(0),
    )
}

// Route endpoints are ports. Only the intermediate provinces are
// tested for a blockade, and only on behalf of the actual cargo owner.
fn sea_supply_traversed_zones(province_zones: &[u16], count: usize, shipments: &[SeaSupplyShipment]) -> Vec<(u16, u16)> {
    let mut pairs = Vec::new();
    for shipment in shipments {
        let provinces = &shipment.route.provinces;
        if let [_, middle @ .., _] = provinces.as_slice() {
            for &p in middle {
                if let Some(&zone) = province_zones.get(p as usize)
                    && (zone as usize) < count
                    && pairs.last() != Some(&(shipment.owner, zone))
                {
                    pairs.push((shipment.owner, zone));
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

fn sea_supply_has_foreign_target(shipments: &[SeaSupplyShipment], controller: &[aoww_types::CountryId], rail_connected: &[u8]) -> bool {
    shipments.iter().any(|s| {
        s.route.provinces.first().is_some_and(|&src| {
            controller.get(src as usize) == Some(&aoww_types::CountryId(s.owner))
                && s.convoys > 0
                && s.initial_convoys > 0
                && rail_connected.get(src as usize) == Some(&RAIL_LAND)
        }) && s.route.provinces.last().is_some_and(|&t| controller.get(t as usize) != Some(&aoww_types::CountryId(s.owner)))
    })
}

/// Convoy hulls already committed elsewhere, per country.
pub fn sea_supply_reserved_convoys_into(w: &World, reserved: &mut Vec<i64>) {
    let n_countries = w.st.n_countries;
    reserved.clear();
    reserved.resize(n_countries, 0);
    for s in &w.naval.sea_shipments {
        if let Some(slot) = reserved.get_mut(s.owner as usize) {
            *slot += s.convoys as i64;
        }
    }
    for s in &w.logistics.transit.sailings {
        if let Some(slot) = reserved.get_mut(s.owner as usize) {
            *slot += s.convoys as i64;
        }
    }
    for s in &w.commerce.lend_lease.lend_lease_shipments {
        if let Some(slot) = reserved.get_mut(s.convoy_owner() as usize) {
            *slot += s.convoys as i64;
        }
    }
    for r in &w.war.conflicts.active_raids {
        if let Some(slot) = reserved.get_mut(r.actor as usize) {
            for c in &r.cargo {
                if c.equipment == "convoy" {
                    *slot += c.amount as i64;
                }
            }
        }
    }
    for v in &w.naval.sea_refuel_runtime.voyages {
        if v.finished_hour.is_none()
            && let Some(slot) = reserved.get_mut(v.owner as usize)
        {
            *slot += v.convoys as i64;
        }
    }
}

pub fn sea_supply_hulls_by_owner(w: &World, owners: &[u16]) -> Vec<(u16, u64)> {
    let mut reserved = Vec::new();
    sea_supply_reserved_convoys_into(w, &mut reserved);
    owners.iter().map(|&o| (o, sea_supply_free_hulls(&w.pools.convoys, CountryId(o), &reserved))).collect()
}

fn shipment_passages<T>(passages: &std::collections::BTreeMap<(u32, u32), T>, shipments: &[SeaSupplyShipment]) -> Vec<(u16, u32, u32)> {
    if passages.is_empty() {
        return Vec::new();
    }
    // Most route edges cannot be passages. Collisions in this small filter
    // only cost a lookup: the map still decides every potential match.
    let mut candidates = [false; 1024];
    let bucket = |p: u32| (p & 1023) as usize;
    for &(a, _) in passages.keys() {
        if let Some(slot) = candidates.get_mut(bucket(a)) {
            *slot = true;
        }
    }
    let mut keys = Vec::new();
    for s in shipments {
        for pair in s.route.provinces.windows(2) {
            let [a, b] = *pair else { continue };
            let key = (a.min(b), a.max(b));
            if candidates.get(bucket(key.0)) == Some(&true) && passages.contains_key(&key) {
                keys.push((s.owner, key.0, key.1));
            }
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

pub fn sea_supply_passage_checks(w: &World, host: &dyn EconomyHost) -> Vec<(u16, u32, u32, bool)> {
    shipment_passages(&w.st.map.sea_passages, &w.naval.sea_supply_shipments)
        .into_iter()
        .map(|(owner, a, b)| (owner, a, b, host.sea_edge_allowed(w, CountryId(owner), a, b, false)))
        .collect()
}

fn export_origin(w: &World, owner: CountryId) -> Option<u32> {
    w.capital.get(owner.index()).map(|p| p.raw())
}

fn source_open(w: &World, rail: &[u8], owner: CountryId, source: u32) -> bool {
    w.controller.get(source as usize) == Some(&owner)
        && rail.get(source as usize) == Some(&RAIL_LAND)
        && w.logistics.rail_connected.get(source as usize) == Some(&RAIL_LAND)
}

// A new domestic graph often differs only in unrelated territory. Check
// every possible path (including residual detours), not only edges that won
// a previous payment. Index shifts invalidate the complete edge ledger.
fn same_export_paths(cached: &CachedSeaFunding, graph: &Arc<distribution::Graph>) -> bool {
    let old = &cached.graph;
    if Arc::ptr_eq(old, graph) {
        return true;
    }
    if old.controller.len() != graph.controller.len() || old.edges.len() != graph.edges.len() {
        return false;
    }
    for &(owner, _, _) in &cached.exporters {
        let i = usize::from(owner);
        if old.train_scale.get(i) != graph.train_scale.get(i) || old.allowed.get(i) != graph.allowed.get(i) {
            return false;
        }
    }
    if old.controller != graph.controller {
        for (&a, &b) in old.controller.iter().zip(&graph.controller) {
            if a != b
                && cached.exporters.iter().any(|&(owner, _, _)| {
                    old.allowed.get(usize::from(owner)).is_some_and(|row| row.binary_search(&a).is_ok() != row.binary_search(&b).is_ok())
                })
            {
                return false;
            }
        }
    }
    // Every exporter has the same permissions at every vertex in both
    // graphs. A changed edge is harmless only if neither version is usable.
    if old.edges == graph.edges {
        return true;
    }
    let owners: Vec<_> = cached.exporters.iter().map(|&(o, _, _)| o).collect();
    let accessible = edge_access(&owners, &old.allowed);
    let usable = |e: &distribution::Edge| {
        e.capacity > 0
            && old.controller.get(e.a as usize).zip(old.controller.get(e.b as usize)).is_some_and(|(&a, &b)| accessible(a, b, e.owner))
    };
    old.edges.iter().zip(&graph.edges).all(|(a, b)| a == b || (!usable(a) && !usable(b)))
}

pub fn sea_funding_matches(
    w: &World,
    host: &dyn EconomyHost,
    cached: &CachedSeaFunding,
    graph: &Arc<distribution::Graph>,
    dom_roots: &[distribution::Root],
    dom_nodes: &Arc<Vec<distribution::Node>>,
    dom_alloc: &distribution::Allocation,
    land_rail_connected: &[u8],
) -> bool {
    let sim_digest = &w.st.data_fingerprint.simulation_digest;
    let miss = |why| {
        drop(host.hot_profile_named(why));
        false
    };
    if cached.shipments != w.naval.sea_supply_shipments {
        return miss("sea funding miss ships");
    }
    if !(cached.st_ptr == Arc::as_ptr(&w.st) as usize
        && cached.map_ptr == Arc::as_ptr(&w.st.map) as usize
        && cached.sim_digest_ptr == sim_digest.as_ptr() as usize
        && cached.sim_digest_len == sim_digest.len()
        && cached.num_sea_zones == w.st.num_sea_zones
        && cached.sea_passages_len == w.st.map.sea_passages.len()
        && cached.small_map_geo_hash == sea_supply_small_map_geo_hash(&w.st)
        && cached.prov_sea_zone == w.st.prov_sea_zone
        && cached.sea_zone_air_zone == w.st.sea_zone_air_zone)
    {
        return miss("sea funding miss region");
    }
    if !same_export_paths(cached, graph) {
        return miss("sea funding miss graph");
    }
    if !cached.exporters.iter().all(|&(owner, origin, budget)| {
        export_origin(w, CountryId(owner)) == origin && remaining_export_budget(owner, dom_roots, dom_alloc) == budget
    }) {
        return miss("sea funding miss budget");
    }
    if !cached.sources.iter().all(|&(owner, port, open, left)| {
        source_open(w, land_rail_connected, CountryId(owner), port) == open
            && (!open || export_port_budget(w, owner, port, dom_nodes, dom_alloc) == left)
    }) || !cached.destinations.iter().all(|&(owner, port, owned, capacity)| {
        (w.controller.get(port as usize) == Some(&CountryId(owner))) == owned && (!owned || port_capacity100(w, port) == capacity)
    }) {
        return miss("sea funding miss port");
    }
    if !cached.relevant_edges.iter().all(|&(i, u)| dom_alloc.edge_used.get(i).copied() == Some(u)) {
        return miss("sea funding miss edge usage");
    }
    #[derive(Default)]
    struct SeaFundingMatchScratch {
        owners: Vec<u16>,
        reserved: Vec<i64>,
    }
    thread_local! {
        static SCRATCH: std::cell::RefCell<SeaFundingMatchScratch> = const { std::cell::RefCell::new(SeaFundingMatchScratch {
            owners: Vec::new(),
            reserved: Vec::new(),
        }) };
    }
    SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let scratch = &mut *scratch;
        let n_countries = w.st.n_countries;
        sea_supply_shipment_owners_into(n_countries, &w.naval.sea_supply_shipments, &mut scratch.owners);
        if scratch.owners.len() != cached.hulls_by_owner.len() {
            return miss("sea funding miss owner");
        }
        sea_supply_reserved_convoys_into(w, &mut scratch.reserved);
        for (&o, &(co, chull)) in scratch.owners.iter().zip(&cached.hulls_by_owner) {
            if o != co || sea_supply_free_hulls(&w.pools.convoys, CountryId(o), &scratch.reserved) != chull {
                return miss("sea funding miss hulls");
            }
        }
        if !cached.passage_checks.iter().all(|&(o, a, b, allow)| host.sea_edge_allowed(w, CountryId(o), a, b, false) == allow) {
            return miss("sea funding miss passage");
        }
        if cached.blockades != host.sea_supply_blockades(w, &cached.shipment_zones) {
            return miss("sea funding miss blockade");
        }
        let has_foreign = sea_supply_has_foreign_target(&w.naval.sea_supply_shipments, &w.controller, &w.logistics.rail_connected);
        has_foreign == cached.has_foreign_target
            && (!has_foreign || cached.allied_allowances.as_ref().is_some_and(|a| *a == host.allied_port_allowances(w)))
    })
}

// Transpose the permission rows once per cache build. The same shipment
// owner must be allowed at both endpoints, including owner-specific links.
fn edge_access<'a>(owners: &'a [u16], allowed: &'a [Vec<u16>]) -> impl Fn(u16, u16, Option<u16>) -> bool + 'a {
    let mut masks = vec![0u64; allowed.len()];
    if owners.len() <= 64 {
        for (i, &owner) in owners.iter().enumerate() {
            if let Some(row) = allowed.get(usize::from(owner)) {
                for &controller in row {
                    if let Some(mask) = masks.get_mut(usize::from(controller)) {
                        *mask |= 1u64 << i;
                    }
                }
            }
        }
    }
    move |a, b, restricted| {
        if owners.len() <= 64
            && let Some(&left) = masks.get(usize::from(a))
            && let Some(&right) = masks.get(usize::from(b))
        {
            let common = left & right;
            return match restricted {
                None => common != 0,
                Some(o) => owners.binary_search(&o).is_ok_and(|i| common & (1u64 << i) != 0),
            };
        }
        owners.iter().any(|&o| {
            restricted.is_none_or(|eo| eo == o)
                && allowed.get(usize::from(o)).is_some_and(|row| row.binary_search(&a).is_ok() && row.binary_search(&b).is_ok())
        })
    }
}

#[cfg(test)]
include!("sea_funding_direct_tests.rs");

pub fn build_cached_sea_funding(
    w: &World,
    host: &dyn EconomyHost,
    domestic: &GroundSupplyPlan,
    land_rail_connected: &[u8],
    deliveries: Vec<(u16, u32, u32)>,
    edge_used: Vec<u32>,
) -> CachedSeaFunding {
    let sim_digest = &w.st.data_fingerprint.simulation_digest;
    let owners = sea_supply_shipment_owners(w.st.n_countries, &w.naval.sea_supply_shipments);
    let hulls_by_owner = sea_supply_hulls_by_owner(w, &owners);
    let passage_checks = sea_supply_passage_checks(w, host);
    let shipment_zones = sea_supply_traversed_zones(&w.st.prov_sea_zone, w.st.num_sea_zones, &w.naval.sea_supply_shipments);
    let blockades = host.sea_supply_blockades(w, &shipment_zones);
    let has_foreign_target = sea_supply_has_foreign_target(&w.naval.sea_supply_shipments, &w.controller, &w.logistics.rail_connected);
    let allied_allowances = has_foreign_target.then(|| host.allied_port_allowances(w));
    let exporters = owners
        .iter()
        .map(|&owner| (owner, export_origin(w, CountryId(owner)), remaining_export_budget(owner, &domestic.roots, &domestic.allocation)))
        .collect();
    let mut sources = Vec::new();
    let mut destinations = Vec::new();
    for shipment in &w.naval.sea_supply_shipments {
        let p = &shipment.route.provinces;
        if let (Some(&from), Some(&to)) = (p.first(), p.last()) {
            sources.push((shipment.owner, from));
            destinations.push((shipment.owner, to));
        }
    }
    sources.sort_unstable();
    sources.dedup();
    destinations.sort_unstable();
    destinations.dedup();
    let sources = sources
        .into_iter()
        .map(|(owner, port)| {
            let open = source_open(w, land_rail_connected, CountryId(owner), port);
            let left = if open { export_port_budget(w, owner, port, &domestic.nodes, &domestic.allocation) } else { 0 };
            (owner, port, open, left)
        })
        .collect();
    let destinations = destinations
        .into_iter()
        .map(|(owner, port)| {
            let owned = w.controller.get(port as usize) == Some(&CountryId(owner));
            (owner, port, owned, if owned { port_capacity100(w, port) } else { 0 })
        })
        .collect();
    let _timer = host.hot_profile_named("sea funding edge access");
    let accessible = edge_access(&owners, &domestic.graph.allowed);
    let relevant_edges: Vec<(usize, u32)> = domestic
        .graph
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if e.capacity == 0 {
                return false;
            }
            let Some(&ctrl_a) = domestic.graph.controller.get(e.a as usize) else {
                return false;
            };
            let Some(&ctrl_b) = domestic.graph.controller.get(e.b as usize) else {
                return false;
            };
            accessible(ctrl_a, ctrl_b, e.owner)
        })
        .map(|(i, _)| (i, domestic.allocation.edge_used.get(i).copied().unwrap_or(0)))
        .collect();
    CachedSeaFunding {
        graph: domestic.graph.clone(),
        exporters,
        sources,
        destinations,
        relevant_edges,
        shipments: w.naval.sea_supply_shipments.clone(),
        st_ptr: Arc::as_ptr(&w.st) as usize,
        map_ptr: Arc::as_ptr(&w.st.map) as usize,
        sim_digest_ptr: sim_digest.as_ptr() as usize,
        sim_digest_len: sim_digest.len(),
        small_map_geo_hash: sea_supply_small_map_geo_hash(&w.st),
        num_sea_zones: w.st.num_sea_zones,
        sea_passages_len: w.st.map.sea_passages.len(),
        prov_sea_zone: w.st.prov_sea_zone.to_vec(),
        sea_zone_air_zone: w.st.sea_zone_air_zone.clone(),
        hulls_by_owner,
        passage_checks,
        shipment_zones,
        blockades,
        has_foreign_target,
        allied_allowances,
        deliveries,
        edge_used,
    }
}
