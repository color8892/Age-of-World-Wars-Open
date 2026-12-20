//! Ground supply refresh and the airport refresh shortcut.

use super::{
    Arc, CachedGroundRefresh, CachedSeaProjection, GroundRefreshData, GroundSupplyPlan, NodeLinkRemap, World, distribution, domestic_plan,
    merge_reserved_work,
};
use crate::EconomyHost;
use crate::supply::domestic_plan::domestic_supply_plan_with_network_and_potential;
use crate::supply::network::{network_nodes_with_potential_from_domestic, sea_twin_network};
use crate::supply::sea_funding::{build_cached_sea_funding, sea_funding_matches};
use crate::supply::seeds::rail_capacity_land_with_capacities;
use aoww_types::{NONE, Pairs};

#[derive(Default)]
struct GroundScratch {
    domestic_demand: Vec<u32>,
    old_nodes: Vec<((u16, u32), usize)>,
    node_indices: Vec<Option<usize>>,
    reach_scratch: Vec<(u32, usize)>,
}

thread_local! {
    static GROUND_SCRATCH: std::cell::RefCell<GroundScratch> = const { std::cell::RefCell::new(GroundScratch {
        domestic_demand: Vec::new(),
        old_nodes: Vec::new(),
        node_indices: Vec::new(),
        reach_scratch: Vec::new(),
    }) };
}

fn project_ground_supply(
    supply: &mut [i32],
    land: &[bool],
    controller: &[aoww_types::CountryId],
    supply_demand: &[i32],
    local_supply: &[i32],
    potential: &[i32],
    domestic_delivered: &[u32],
    extra_delivered: &[u32],
) {
    for (p, slot) in supply.iter_mut().enumerate() {
        let is_land = land.get(p).copied().unwrap_or(false);
        let ctrl = controller.get(p).copied().unwrap_or(aoww_types::CountryId(NONE));
        *slot = if is_land && ctrl.raw() != NONE {
            let demand = supply_demand.get(p).copied().unwrap_or(0);
            let delivered = if demand <= 0 {
                potential.get(p).copied().unwrap_or(0)
            } else {
                let dom = domestic_delivered.get(p).copied().unwrap_or(0);
                let ext = extra_delivered.get(p).copied().unwrap_or(0);
                aoww_types::cast::to_i32(dom.saturating_add(ext).min(i32::MAX as u32))
            };
            local_supply.get(p).copied().unwrap_or(0).max(0).saturating_add(delivered)
        } else {
            0
        };
    }
}

fn finish_cached_ground_refresh(
    world: &mut World,
    host: &dyn EconomyHost,
    hour: u64,
    c: &CachedGroundRefresh,
    local_supply_owned: Option<&Vec<i32>>,
    domestic_demand: Vec<u32>,
    details: bool,
    empty_sea: bool,
) -> Result<(), String> {
    if !c.sea_deliveries.is_empty() {
        world.logistics.hub_supply.clone_from(&c.post_sea_hub_supply);
        world.logistics.rail_connected.clone_from(&c.post_sea_rail_connected);
    }
    if empty_sea {
        world.naval.sea_supply_funded.clear();
    } else {
        world.naval.sea_supply_funded.clone_from(&c.sea_deliveries);
    }
    world.logistics.supply_fairness_runtime.0.replay_settlement(hour, &c.settlement);
    let phase = details.then(|| host.hot_profile_named("ground supply potential projection"));
    {
        let mut supply = std::mem::take(&mut world.supply);
        let local_supply = local_supply_owned.map_or(world.buildings.local_supply.as_slice(), Vec::as_slice);
        // Both stages and the network have already matched. Net demand alone
        // does not imply an identical projection when local supply changes.
        if supply.len() == c.post_supply.len()
            && local_supply == c.post_local_supply
            && world.logistics.supply_demand == c.post_supply_demand
        {
            supply.copy_from_slice(&c.post_supply);
        } else {
            project_ground_supply(
                &mut supply,
                &world.st.land,
                &world.controller,
                &world.logistics.supply_demand,
                local_supply,
                &c.potential,
                &c.domestic_allocation.delivered,
                &c.import_allocation.delivered,
            );
        }
        world.supply = supply;
    }
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply truck sampling"));
    reuse_or_sample_truck_wear_work(world, host, hour, c)?;
    GROUND_SCRATCH.with(|cell| cell.borrow_mut().domestic_demand = domestic_demand);
    drop(phase);
    Ok(())
}

fn sea_reservations_from_cache(p: &CachedSeaProjection, domestic: &GroundSupplyPlan) -> (Vec<u32>, Vec<Vec<u32>>) {
    if Arc::ptr_eq(&p.nodes, &domestic.nodes) {
        return (domestic.allocation.node_used.clone(), domestic.allocation.link_used.clone());
    }
    let node_reserved: Vec<u32> =
        p.link_remap.iter().map(|r| r.old_node.and_then(|old| domestic.allocation.node_used.get(old).copied()).unwrap_or(0)).collect();
    let link_reserved: Vec<Vec<u32>> = p
        .nodes
        .iter()
        .zip(&p.link_remap)
        .map(|(n, r)| match (r.old_node, &r.reach_map) {
            (None, _) => vec![0; n.reach.len()],
            (Some(old), None) => domestic.allocation.link_used.get(old).cloned().unwrap_or_default(),
            (Some(old), Some(map)) => {
                let old_links = domestic.allocation.link_used.get(old);
                map.iter().map(|opt| opt.and_then(|k| old_links.and_then(|v| v.get(k).copied())).unwrap_or(0)).collect()
            }
        })
        .collect();
    (node_reserved, link_reserved)
}

fn compute_sea_reservations(
    host: &dyn EconomyHost,
    nodes: &Arc<Vec<distribution::Node>>,
    domestic: &GroundSupplyPlan,
    details: bool,
) -> (Vec<u32>, Vec<Vec<u32>>, Vec<NodeLinkRemap>) {
    if Arc::ptr_eq(nodes, &domestic.nodes) {
        let _phase = details.then(|| host.hot_profile_named("ground supply node reservations"));
        let node_reserved = domestic.allocation.node_used.clone();
        drop(_phase);
        let _phase = details.then(|| host.hot_profile_named("ground supply link reservations"));
        let link_reserved = domestic.allocation.link_used.clone();
        return (node_reserved, link_reserved, Vec::new());
    }
    let (mut old_nodes, mut node_indices, mut scratch) = GROUND_SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        (std::mem::take(&mut s.old_nodes), std::mem::take(&mut s.node_indices), std::mem::take(&mut s.reach_scratch))
    });
    let phase = details.then(|| host.hot_profile_named("ground supply node reservations"));
    old_nodes.clear();
    old_nodes.extend(domestic.nodes.iter().enumerate().map(|(i, n)| ((n.owner, n.province), i)));
    old_nodes.sort_unstable_by_key(|x| x.0);
    node_indices.clear();
    node_indices.extend(
        nodes
            .iter()
            .map(|n| old_nodes.binary_search_by_key(&(n.owner, n.province), |x| x.0).ok().and_then(|k| old_nodes.get(k).map(|x| x.1))),
    );
    let node_reserved: Vec<_> =
        node_indices.iter().map(|opt| opt.and_then(|i| domestic.allocation.node_used.get(i).copied()).unwrap_or(0)).collect();
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply link reservations"));
    let mut link_remap = Vec::with_capacity(nodes.len());
    let link_reserved: Vec<Vec<u32>> = nodes
        .iter()
        .zip(&node_indices)
        .map(|(n, &opt)| {
            let Some(old) = opt else {
                link_remap.push(NodeLinkRemap { old_node: None, reach_map: None });
                return vec![0; n.reach.len()];
            };
            let Some(old_node) = domestic.nodes.get(old) else {
                link_remap.push(NodeLinkRemap { old_node: None, reach_map: None });
                return vec![0; n.reach.len()];
            };
            let old_reach = &old_node.reach;
            let old_used = domestic.allocation.link_used.get(old).map_or(&[][..], Vec::as_slice);
            if n.reach.len() == old_reach.len() && n.reach.iter().zip(old_reach).all(|(a, b)| a.0 == b.0) {
                link_remap.push(NodeLinkRemap { old_node: Some(old), reach_map: None });
                return old_used.to_vec();
            }
            if n.reach.pairs().all(|w| w[0].0 < w[1].0) && old_reach.pairs().all(|w| w[0].0 < w[1].0) {
                let mut out = Vec::with_capacity(n.reach.len());
                let mut reach_map = Vec::with_capacity(n.reach.len());
                let mut j = 0;
                for &(prov, _) in &n.reach {
                    while let Some(&(old_prov, _)) = old_reach.get(j)
                        && old_prov < prov
                    {
                        j += 1;
                    }
                    if old_reach.get(j).is_some_and(|&(old_prov, _)| old_prov == prov) {
                        out.push(old_used.get(j).copied().unwrap_or(0));
                        reach_map.push(Some(j));
                    } else {
                        out.push(0);
                        reach_map.push(None);
                    }
                }
                link_remap.push(NodeLinkRemap { old_node: Some(old), reach_map: Some(reach_map) });
                return out;
            }
            scratch.clear();
            scratch.extend(old_reach.iter().enumerate().map(|(j, r)| (r.0, j)));
            scratch.sort_unstable_by_key(|x| x.0);
            let mut out = Vec::with_capacity(n.reach.len());
            let mut reach_map = Vec::with_capacity(n.reach.len());
            for r in &n.reach {
                if let Ok(k) = scratch.binary_search_by_key(&r.0, |x| x.0)
                    && let Some(&(_, idx)) = scratch.get(k)
                {
                    out.push(old_used.get(idx).copied().unwrap_or(0));
                    reach_map.push(Some(idx));
                } else {
                    out.push(0);
                    reach_map.push(None);
                }
            }
            link_remap.push(NodeLinkRemap { old_node: Some(old), reach_map: Some(reach_map) });
            out
        })
        .collect();
    GROUND_SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        s.old_nodes = old_nodes;
        s.node_indices = node_indices;
        s.reach_scratch = scratch;
    });
    drop(phase);
    (node_reserved, link_reserved, link_remap)
}

pub fn refresh_ground_supply<P: distribution::SupplyProfiler>(w: &mut World, host: &dyn EconomyHost) {
    refresh_ground_supply_at::<P>(w, host, aoww_world::military_hour(w));
}

pub fn refresh_ground_supply_at<P: distribution::SupplyProfiler>(w: &mut World, host: &dyn EconomyHost, hour: u64) {
    if let Err(error) = try_refresh_ground_supply_at::<P>(w, host, hour) {
        crate::truck_wear::note_truck_wear_source_error(w, host, error);
    }
}

pub fn reuse_or_sample_truck_wear_work(w: &mut World, host: &dyn EconomyHost, hour: u64, c: &CachedGroundRefresh) -> Result<(), String> {
    if w.logistics.hub_truck_allocations == c.post_hub_truck_allocations {
        if c.post_truck_wear_work.is_empty() {
            if w.logistics.truck_wear.last_hour.is_none_or(|last| hour >= last) {
                if w.logistics.truck_wear.last_hour.is_some() || !w.logistics.truck_wear.carry.is_empty() {
                    w.logistics.truck_wear.last_hour = Some(hour);
                }
                w.logistics.truck_wear.work.clear();
                w.logistics.truck_wear.source_error = None;
            }
            return Ok(());
        }
        if w.logistics.truck_wear.work == c.post_truck_wear_work
            && w.logistics.truck_wear.source_error.is_none()
            && w.logistics.truck_wear.last_hour.is_none_or(|last| hour >= last)
            && !crate::truck_wear::refresh_truck_wear_rate_snapshot_at(w, host, hour)?
        {
            if w.logistics.truck_wear.last_hour.is_some() || !w.logistics.truck_wear.carry.is_empty() {
                w.logistics.truck_wear.last_hour = Some(hour);
            }
            return Ok(());
        }
    }
    crate::truck_wear::sample_truck_wear_work(w, host, hour, &c.nodes, &c.merged_node_work, &c.merged_link_work)
}

pub fn try_refresh_ground_supply_at<P: distribution::SupplyProfiler>(
    w: &mut World,
    host: &dyn EconomyHost,
    hour: u64,
) -> Result<(), String> {
    *w.logistics.supply_network_cache.hourly_clean.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let details = host.hot_profile_named("").is_some();
    let phase = details.then(|| host.hot_profile_named("ground supply wear settle"));
    crate::truck_wear::settle_truck_natural_wear_at(w, hour);
    drop(phase);
    let _hot = host.hot_profile_timed(crate::SupplyHotSlot::GroundSupply);
    w.logistics.fuel_reach_epoch = w.logistics.fuel_reach_epoch.wrapping_add(1);
    // Only this refresh owns the snapshot. Rail, fairness and sea projection
    // below do not change capitals, controllers, factories or native defines.
    let phase = details.then(|| host.hot_profile_named("ground supply capital snapshot"));
    let capital_capacity = crate::supply::domestic_plan::capital_supply_capacities100(w);
    drop(phase);
    {
        let _detail = details.then(|| host.hot_profile_named("ground supply rail state"));
        let _hot = host.hot_profile_timed(crate::SupplyHotSlot::RailCapacity);
        rail_capacity_land_with_capacities(w, host, &capital_capacity);
    }
    let phase = details.then(|| host.hot_profile_named("ground supply domestic plan"));
    let mut domestic_demand = GROUND_SCRATCH.with(|cell| std::mem::take(&mut cell.borrow_mut().domestic_demand));
    // Rail connectivity is final for this phase. Occupation-adjusted
    // local demand and the network projection read that same snapshot.
    // Keep the scratch allocation on the caller and settle fairness once.
    let network = || domestic_supply_plan_with_network_and_potential::<P>(w, host, &w.logistics.supply_demand, false, &capital_capacity);
    let mut demand =
        || {
            let local_supply_owned = match host.effective_local_supply(w) {
                std::borrow::Cow::Borrowed(_) => None,
                std::borrow::Cow::Owned(v) => Some(v),
            };
            domestic_demand.clear();
            {
                let local_supply = local_supply_owned.as_deref().unwrap_or(&w.buildings.local_supply);
                domestic_demand.extend(w.logistics.supply_demand.iter().enumerate().map(|(p, &n)| {
                    aoww_types::cast::to_u32(n.max(0).saturating_sub(local_supply.get(p).copied().unwrap_or(0).max(0)).max(0))
                }));
            }
            local_supply_owned
        };
    let ((mut domestic, domestic_potential, land_network), local_supply_owned) = if aoww_types::parallel::GROUND_REFRESH_DEMAND
        .open(w.logistics.supply_demand.len())
        && (2..=8).contains(&rayon::current_num_threads())
        && host.independent_modifier_reads()
    {
        rayon::join(network, demand)
    } else {
        (network(), demand())
    };
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply domestic allocation"));
    let cached_refresh = w.logistics.supply_network_cache.ground_refresh.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let same_network =
        cached_refresh.as_ref().filter(|c| Arc::ptr_eq(&domestic.graph, &c.graph) && Arc::ptr_eq(&domestic.nodes, &c.domestic_nodes));
    let same_sources = same_network.filter(|c| domestic.roots == c.domestic_roots);
    let stage0_cached = same_sources
        .filter(|c| domestic_demand == c.domestic_demand && w.logistics.supply_fairness_runtime.0.matches_domestic(hour, &c.settlement));
    let both_stages = stage0_cached.filter(|c| w.logistics.supply_fairness_runtime.0.matches_settlement(hour, &c.settlement));
    // A changed import credit can require a new second pass while all
    // domestic deliveries and reservations are still valid.
    domestic.allocation = if let Some(c) = stage0_cached {
        c.domestic_allocation.clone()
    } else if let Some(allocation) = cached_refresh.as_ref().and_then(|c| {
        use aoww_logistics::fairness::DomesticInputs;
        let runtime = &mut w.logistics.supply_fairness_runtime.0;
        #[cfg(feature = "test-support")]
        let mut reference = runtime.clone();
        let allocation = runtime.try_update_domestic::<P>(
            hour,
            DomesticInputs { graph: &domestic.graph, roots: &domestic.roots, nodes: &domestic.nodes, demand: &domestic_demand },
            DomesticInputs { graph: &c.graph, roots: &c.domestic_roots, nodes: &c.domestic_nodes, demand: &c.domestic_demand },
            &c.domestic_allocation,
            &c.settlement,
            &c.domestic_index,
        )?;
        #[cfg(feature = "test-support")]
        {
            let full = reference.allocate_uncached::<aoww_rules::supply::NoopProfiler>(
                hour,
                0,
                &domestic.graph,
                &domestic.roots,
                &domestic.nodes,
                &domestic_demand,
                &[],
                &[],
                &[],
            );
            assert_eq!(full, allocation, "incremental domestic supply");
            assert_eq!(runtime.carry, reference.carry, "incremental domestic fairness");
        }
        Some(allocation)
    }) {
        let _reuse = details.then(|| host.hot_profile_named("ground supply partial settlement"));
        Arc::new(allocation)
    } else {
        Arc::new(w.logistics.supply_fairness_runtime.allocate::<P>(
            hour,
            0,
            &domestic.graph,
            &domestic.roots,
            &domestic.nodes,
            &domestic_demand,
            &[],
            &[],
            &[],
        ))
    };
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply sea funding"));
    let (sea_deliveries, sea_edge_used) = if w.naval.sea_supply_shipments.is_empty() {
        let empty_hit = both_stages.filter(|c| {
            c.sea_deliveries.is_empty() && c.sea_edge_used.len() == domestic.graph.edges.len() && c.sea_edge_used.iter().all(|&u| u == 0)
        });
        if let Some(c) = empty_hit {
            drop(phase);
            return finish_cached_ground_refresh(w, host, hour, c, local_supply_owned.as_ref(), domestic_demand, details, true);
        }
        (Vec::new(), vec![0; domestic.graph.edges.len()])
    } else {
        let cached_sea = {
            let _timer = details.then(|| host.hot_profile_named("sea funding validate"));
            let guard = w.logistics.supply_network_cache.sea_funding.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_ref()
                .filter(|sf| {
                    sea_funding_matches(
                        w,
                        host,
                        sf,
                        &domestic.graph,
                        &domestic.roots,
                        &domestic.nodes,
                        &domestic.allocation,
                        &land_network.key.inputs.rail_connected,
                    )
                })
                .map(|sf| (sf.deliveries.clone(), sf.edge_used.clone()))
        };
        if let Some(pair) = cached_sea {
            pair
        } else {
            // Both operations read the same settled domestic ledger. Capture
            // its dependencies while the rail solver pays owners in order.
            // Publish only after its deliveries and charges are attached.
            let calculate = || {
                let _routes = details.then(|| host.hot_profile_named("sea funding calculate"));
                host.funded_sea_supply(w, &domestic)
            };
            let dependencies = || {
                let _cache = details.then(|| host.hot_profile_named("sea funding dependencies"));
                build_cached_sea_funding(w, host, &domestic, &land_network.key.inputs.rail_connected, Vec::new(), Vec::new())
            };
            let ((deliveries, edge_used), mut cached_entry) = if aoww_types::parallel::GROUND_REFRESH_SEA_SHIPMENTS
                .open(w.naval.sea_supply_shipments.len())
                && rayon::current_num_threads() > 1
                && host.independent_modifier_reads()
            {
                rayon::join(calculate, dependencies)
            } else {
                (calculate(), dependencies())
            };
            cached_entry.deliveries.clone_from(&deliveries);
            cached_entry.edge_used.clone_from(&edge_used);
            *w.logistics.supply_network_cache.sea_funding.lock().unwrap_or_else(|e| e.into_inner()) = Some(cached_entry);
            (deliveries, edge_used)
        }
    };
    drop(phase);
    let stage1_cached = both_stages.filter(|c| sea_deliveries == c.sea_deliveries && sea_edge_used == c.sea_edge_used);
    if let Some(c) = stage1_cached {
        return finish_cached_ground_refresh(w, host, hour, c, local_supply_owned.as_ref(), domestic_demand, details, false);
    }
    let sea_proj_hit = if !sea_deliveries.is_empty() {
        w.logistics
            .supply_network_cache
            .sea_projection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|p| {
                Arc::ptr_eq(&p.land_network, &land_network)
                    && Arc::ptr_eq(&p.domestic_nodes, &domestic.nodes)
                    && p.domestic_roots == domestic.roots
                    && p.sea_deliveries == sea_deliveries
                    && p.pre_sea_hub_supply == w.logistics.hub_supply
            })
            .cloned()
    } else {
        None
    };
    let (roots, nodes, potential, post_sea_hub_supply, post_sea_rail_connected, mut node_reserved, mut link_reserved) =
        if let Some(p) = sea_proj_hit {
            let phase = details.then(|| host.hot_profile_named("ground supply import projection"));
            w.logistics.hub_supply.clone_from(&p.post_sea_hub_supply);
            w.logistics.rail_connected.clone_from(&p.post_sea_rail_connected);
            w.naval.sea_supply_funded.clone_from(&sea_deliveries);
            drop(phase);
            let (node_reserved, link_reserved) = sea_reservations_from_cache(&p, &domestic);
            (
                p.sea_roots.clone(),
                p.nodes.clone(),
                p.potential.clone(),
                p.post_sea_hub_supply.clone(),
                p.post_sea_rail_connected.clone(),
                node_reserved,
                link_reserved,
            )
        } else {
            let pre_sea_hub_supply = (!sea_deliveries.is_empty()).then(|| w.logistics.hub_supply.clone());
            let phase = details.then(|| host.hot_profile_named("ground supply import projection"));
            host.deliver_sea_supply_projection(w, &sea_deliveries);
            w.naval.sea_supply_funded.clone_from(&sea_deliveries);
            let mut roots: Vec<_> =
                sea_deliveries.iter().map(|&(owner, province, capacity)| distribution::Root { owner, province, capacity }).collect();
            roots.sort_unstable_by_key(|r| (r.owner, r.province));
            roots.dedup_by(|b, a| {
                if a.owner == b.owner && a.province == b.province {
                    a.capacity = a.capacity.saturating_add(b.capacity);
                    true
                } else {
                    false
                }
            });
            drop(phase);
            let phase = details.then(|| host.hot_profile_named("ground supply imported nodes"));
            let (nodes, potential) = if roots.is_empty() {
                (domestic.nodes.clone(), domestic_potential)
            } else {
                let mut all_roots = Vec::with_capacity(domestic.roots.len() + roots.len());
                all_roots.extend_from_slice(&domestic.roots);
                all_roots.extend_from_slice(&roots);
                let network = sea_twin_network(w, host, &land_network, &capital_capacity);
                network_nodes_with_potential_from_domestic::<P>(
                    w,
                    host,
                    &network,
                    &all_roots,
                    &capital_capacity,
                    &land_network,
                    &domestic.roots,
                    &domestic.nodes,
                    &roots,
                )
            };
            drop(phase);
            let post_sea_hub_supply = Arc::new(w.logistics.hub_supply.clone());
            let post_sea_rail_connected = Arc::new(w.logistics.rail_connected.clone());
            let (node_reserved, link_reserved, link_remap) = compute_sea_reservations(host, &nodes, &domestic, details);
            if let Some(pre_sea_hub_supply) = pre_sea_hub_supply {
                *w.logistics.supply_network_cache.sea_projection.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(Arc::new(CachedSeaProjection {
                        land_network: land_network.clone(),
                        domestic_roots: domestic.roots.clone(),
                        domestic_nodes: domestic.nodes.clone(),
                        pre_sea_hub_supply,
                        sea_deliveries: sea_deliveries.clone(),
                        post_sea_hub_supply: post_sea_hub_supply.clone(),
                        post_sea_rail_connected: post_sea_rail_connected.clone(),
                        sea_roots: roots.clone(),
                        nodes: nodes.clone(),
                        potential: potential.clone(),
                        link_remap,
                    }));
            }
            (roots, nodes, potential, post_sea_hub_supply, post_sea_rail_connected, node_reserved, link_reserved)
        };
    if let Some(c) = stage0_cached {
        w.logistics.supply_fairness_runtime.0.replay_domestic(hour, &c.settlement);
    }
    let phase = details.then(|| host.hot_profile_named("ground supply residual demand"));
    // The local supply snapshot and supply_demand are unchanged by fairness
    // funding and sea projection (which only updates hub/rail connectivity).
    let demand: Vec<_> = domestic_demand.iter().zip(&domestic.allocation.delivered).map(|(&d, &used)| d.saturating_sub(used)).collect();
    let rails: Vec<_> = domestic.allocation.edge_used.iter().zip(&sea_edge_used).map(|(&a, &b)| a.saturating_add(b)).collect();
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply extra allocation"));
    let runtime = &mut w.logistics.supply_fairness_runtime.0;
    // The dependency comparison scans old and new topology even if only
    // one port delivers. Below 64 sources a full pass is usually cheaper.
    // This cutoff selects a solver only; it never changes grant eligibility.
    let incremental = cached_refresh.as_ref().filter(|c| roots.len() >= 64 && c.import_roots.len() >= 64).and_then(|c| {
        use aoww_logistics::fairness::{DomesticInputs, ImportReservations};
        #[cfg(feature = "test-support")]
        let mut reference = runtime.clone();
        let allocation = runtime.try_update_imports::<P>(
            hour,
            DomesticInputs { graph: &domestic.graph, roots: &roots, nodes: &nodes, demand: &demand },
            DomesticInputs { graph: &c.graph, roots: &c.import_roots, nodes: &c.nodes, demand: &c.import_demand },
            &c.import_allocation,
            &c.settlement,
            &c.import_index,
            ImportReservations {
                rails: &rails,
                nodes: &node_reserved,
                links: &link_reserved,
                prior_rails: &c.import_rail_reservations,
                prior_merged_nodes: &c.merged_node_work,
                prior_merged_links: &c.merged_link_work,
            },
        )?;
        #[cfg(feature = "test-support")]
        {
            let full = reference.allocate_uncached::<aoww_rules::supply::NoopProfiler>(
                hour,
                1,
                &domestic.graph,
                &roots,
                &nodes,
                &demand,
                &rails,
                &node_reserved,
                &link_reserved,
            );
            assert_eq!(full, allocation, "incremental imported supply");
            assert_eq!(runtime.carry, reference.carry, "incremental import fairness");
        }
        Some(allocation)
    });
    let extra = if let Some(allocation) = incremental {
        let _reuse = details.then(|| host.hot_profile_named("ground supply partial imports"));
        allocation
    } else {
        runtime.allocate::<P>(hour, 1, &domestic.graph, &roots, &nodes, &demand, &rails, &node_reserved, &link_reserved)
    };
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply potential projection"));
    // With no consuming unit, retain the existing map/arrival projection.
    // These advertised capacities reserve nothing; positive-demand slots
    // use only the actual shared-budget allocation above.
    {
        let mut supply = std::mem::take(&mut w.supply);
        let local_supply = local_supply_owned.as_deref().unwrap_or(&w.buildings.local_supply);
        project_ground_supply(
            &mut supply,
            &w.st.land,
            &w.controller,
            &w.logistics.supply_demand,
            local_supply,
            &potential,
            &domestic.allocation.delivered,
            &extra.delivered,
        );
        w.supply = supply;
    }
    drop(phase);
    let phase = details.then(|| host.hot_profile_named("ground supply truck sampling"));
    // Last-mile deliveries of both stages share one actual working fleet.
    merge_reserved_work(&mut node_reserved, &mut link_reserved, &extra);
    crate::truck_wear::sample_truck_wear_work(w, host, hour, &nodes, &node_reserved, &link_reserved)?;
    let post_local_supply = local_supply_owned.unwrap_or_else(|| w.buildings.local_supply.clone());
    let post_supply_ratio: Vec<u16> = w
        .supply
        .iter()
        .zip(&w.logistics.supply_demand)
        .map(|(&s, &d)| if d <= 0 { 1000 } else { aoww_types::cast::to_u16((i64::from(s) * 1000 / i64::from(d)).clamp(0, 1000)) })
        .collect();
    let import_index = cached_refresh
        .as_ref()
        .filter(|c| Arc::ptr_eq(&domestic.graph, &c.graph) && Arc::ptr_eq(&nodes, &c.nodes))
        .map(|c| c.import_index.clone())
        .unwrap_or_else(|| Arc::new(aoww_logistics::fairness::DomesticIndex::controlled()));
    *w.logistics.supply_network_cache.ground_refresh.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(GroundRefreshData {
        settlement: w.logistics.supply_fairness_runtime.0.settlement(),
        capital_capacity,
        land_network,
        graph: domestic.graph,
        domestic_roots: domestic.roots,
        domestic_nodes: domestic.nodes,
        // supply_distribution_node_memo takes its owner from the source's
        // controller, and spread_flow stops at every controller boundary.
        domestic_index: same_network
            .map(|c| c.domestic_index.clone())
            .unwrap_or_else(|| Arc::new(aoww_logistics::fairness::DomesticIndex::controlled())),
        domestic_demand,
        domestic_allocation: domestic.allocation,
        sea_deliveries,
        sea_edge_used,
        post_sea_hub_supply,
        post_sea_rail_connected,
        nodes,
        potential,
        import_roots: roots,
        import_demand: demand,
        import_rail_reservations: rails,
        import_index,
        import_allocation: extra,
        merged_node_work: node_reserved,
        merged_link_work: link_reserved,
        post_supply: w.supply.clone(),
        post_supply_ratio,
        post_local_supply,
        post_hub_truck_allocations: w.logistics.hub_truck_allocations.clone(),
        post_truck_wear_work: w.logistics.truck_wear.work.clone(),
        post_truck_wear_last_hour: w.logistics.truck_wear.last_hour,
        post_supply_demand: w.logistics.supply_demand.clone(),
    }));
    drop(phase);
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum SupplyView {
    Ground,
    Hourly,
}

/// Both consumers depend on the same settled land and sea ledgers. Test
/// the immutable snapshot without holding its lock over any host callback.
/// The caller owns advancing the clock and any wear sampling.
pub(super) fn matching_ground_refresh(w: &World, host: &dyn EconomyHost, hour: u64, view: SupplyView) -> Option<CachedGroundRefresh> {
    if w.logistics.truck_wear.source_error.is_some() {
        return None;
    }
    let c = w.logistics.supply_network_cache.ground_refresh.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    if !w.logistics.supply_fairness_runtime.0.matches_settlement(hour, &c.settlement) {
        return None;
    }
    let wear = &w.logistics.truck_wear;
    let wear_clock_ok = match (view, wear.last_hour) {
        (_, None) => wear.carry.is_empty() && c.post_truck_wear_work.is_empty() && c.post_truck_wear_last_hour.is_none(),
        (SupplyView::Ground, Some(prev)) => hour <= prev && c.post_truck_wear_last_hour == Some(prev),
        // The hourly path has already settled the interval and refreshed the rate.
        (SupplyView::Hourly, Some(prev)) => hour == prev && c.post_truck_wear_last_hour.is_some(),
    };
    let output_ok = match view {
        SupplyView::Ground => w.supply == c.post_supply && w.logistics.supply_ratio == c.post_supply_ratio,
        SupplyView::Hourly => super::hourly::matches_hourly_output(w, hour, &c),
    };
    if !(wear_clock_ok
        && output_ok
        && w.logistics.supply_demand == c.post_supply_demand
        && w.logistics.hub_supply == *c.post_sea_hub_supply
        && w.logistics.rail_connected == *c.post_sea_rail_connected
        && w.naval.sea_supply_funded == c.sea_deliveries
        && w.logistics.hub_truck_allocations == c.post_hub_truck_allocations
        && w.logistics.truck_wear.work == c.post_truck_wear_work
        && host.effective_local_supply(w).as_ref() == c.post_local_supply.as_slice())
    {
        return None;
    }
    let capital_capacity = crate::supply::domestic_plan::capital_supply_capacities100(w);
    if !(capital_capacity == c.capital_capacity
        && crate::supply::network_cache::network_inputs_eq_world_with_rail_connected(
            &c.land_network.key.inputs,
            w,
            &capital_capacity,
            &c.land_network.key.inputs.rail_connected,
        ))
    {
        return None;
    }
    let sea_ok = if w.naval.sea_supply_shipments.is_empty() {
        c.sea_deliveries.is_empty() && c.sea_edge_used.len() == c.graph.edges.len() && c.sea_edge_used.iter().all(|&u| u == 0)
    } else {
        let sf_guard = w.logistics.supply_network_cache.sea_funding.lock().unwrap_or_else(|e| e.into_inner());
        let sf = sf_guard.as_ref()?;
        sea_funding_matches(
            w,
            host,
            sf,
            &c.graph,
            &c.domestic_roots,
            &c.domestic_nodes,
            &c.domestic_allocation,
            &c.land_network.key.inputs.rail_connected,
        ) && sf.deliveries == c.sea_deliveries
            && sf.edge_used == c.sea_edge_used
    };
    sea_ok.then_some(c)
}

pub fn can_skip_airport_ground_refresh(w: &mut World, host: &dyn EconomyHost) -> bool {
    let hour = aoww_world::military_hour(w);
    let Some(c) = matching_ground_refresh(w, host, hour, SupplyView::Ground) else {
        return false;
    };
    *w.logistics.supply_network_cache.hourly_clean.lock().unwrap_or_else(|e| e.into_inner()) = None;
    w.logistics.fuel_reach_epoch = w.logistics.fuel_reach_epoch.wrapping_add(1);
    w.logistics.supply_fairness_runtime.0.replay_settlement(hour, &c.settlement);
    if !c.post_truck_wear_work.is_empty()
        && w.logistics.truck_wear.last_hour == Some(hour)
        && let Err(error) = crate::truck_wear::sample_truck_wear_work(w, host, hour, &c.nodes, &c.merged_node_work, &c.merged_link_work)
    {
        crate::truck_wear::note_truck_wear_source_error(w, host, error);
    }
    true
}

pub fn refresh_airport_ground_supply<P: distribution::SupplyProfiler>(w: &mut World, host: &dyn EconomyHost) {
    if can_skip_airport_ground_refresh(w, host) {
        return;
    }
    refresh_ground_supply::<P>(w, host);
    refresh_projected_ratios(w);
}

/// Ground refresh already computed the ratios for its snapshot. Air drops,
/// changed local supply and partial buffers still need the ordinary calculation.
pub(super) fn refresh_projected_ratios(w: &mut World) {
    let (mut econ, _) = crate::world_view::split(w);
    refresh_projected_ratios_in(&mut econ)
}

pub(super) fn refresh_projected_ratios_in(econ: &mut crate::world_view::EconomyMut<'_>) {
    let logistics = &mut econ.logistics;
    {
        let guard = logistics.supply_network_cache.ground_refresh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = guard.as_ref()
            && c.post_supply_ratio.len() == logistics.supply_ratio.len()
            && c.post_supply == *econ.supply
            && c.post_supply_demand == logistics.supply_demand
        {
            logistics.supply_ratio.copy_from_slice(&c.post_supply_ratio);
            return;
        }
    }
    domestic_plan::refresh_supply_ratios(econ.supply, logistics);
}
