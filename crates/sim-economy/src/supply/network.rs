//! Supply network cache keys, cached graph/nodes/routes lookups.

use super::route_update;
use super::{Arc, CachedNetwork, NetworkInputs, NetworkKey, SupplyDefinesSnapshot, World, distribution};
use crate::EconomyHost;
use crate::hub_trucks::hub_motorization_actual_bonus;
use crate::supply::domestic_plan::nodes_from_sources;
#[cfg(any(test, feature = "test-support"))]
use crate::supply::domestic_plan::supply_distribution_graph_with_capacities;
#[cfg(any(test, feature = "test-support"))]
use crate::supply::domestic_plan::supply_distribution_nodes;
#[cfg(any(test, feature = "test-support"))]
use crate::supply::domestic_plan::supply_route_bottlenecks;
use crate::supply::domestic_plan::{graph_with_permissions, nodes_from_active, transit_permissions, update_train_scales};
use crate::supply::network_cache::StaticSupplyFields;
use aoww_world::NONE;

pub fn network_key(w: &World, host: &dyn EconomyHost, capital_capacity: &[u32]) -> NetworkKey {
    network_key_with_map(w, host, capital_capacity, None)
}

fn network_key_with_map(w: &World, host: &dyn EconomyHost, capital_capacity: &[u32], previous: Option<&NetworkInputs>) -> NetworkKey {
    let profile_details = host.hot_profile_named("").is_some();
    let _detail = profile_details.then(|| host.hot_profile_named("supply network key"));
    let n = w.controller.len();
    // No record and level zero implies zero fallback cost. Limit helper
    // binary searches to recorded or motorized provinces, retaining its
    // owner/held/fallback semantics even for zero-bonus and zero-held rows.
    let mut live_hub_trucks = vec![false; n];
    for record in &w.logistics.hub_truck_allocations {
        if let Some(flag) = live_hub_trucks.get_mut(record.province as usize) {
            *flag = true;
        }
    }
    for (p, flag) in live_hub_trucks.iter_mut().enumerate() {
        if *flag || w.logistics.hub_motorization.get(p).copied().unwrap_or(0) > 0 {
            *flag = crate::hub_trucks::live_hub_trucks_at(w, aoww_types::cast::to_u32(p)) > 0;
        }
    }
    let defines = {
        let _detail = profile_details.then(|| host.hot_profile_named("supply key defines"));
        SupplyDefinesSnapshot::from_defines(&w.st.defines)
    };
    let mut port_level: Vec<u8> = w.st.naval_bases.iter().take(n).map(|&b| b.min(10)).collect();
    port_level.resize(n, 0);
    let mut hub_level: Vec<u8> = w.st.hub.iter().take(n).map(|&h| u8::from(h)).collect();
    hub_level.resize(n, 0);
    let mut nondefault_ports_hubs = Vec::new();
    {
        let _detail = profile_details.then(|| host.hot_profile_named("supply key ports"));
        for b in &w.logistics.logistics_buildings {
            let p = b.province;
            let idx = p as usize;
            if let (Some(port_slot), Some(hub_slot)) = (port_level.get_mut(idx), hub_level.get_mut(idx))
                && (b.naval_extra > 0 || b.hub_extra > 0)
            {
                *port_slot = aoww_world::naval_base_level(w, p);
                *hub_slot = aoww_world::supply_hub_level(w, p);
                if *port_slot != w.st.naval_bases.get(idx).copied().unwrap_or(0).min(10)
                    || *hub_slot != u8::from(w.st.hub.get(idx).copied().unwrap_or(false))
                {
                    nondefault_ports_hubs.push(p);
                }
            }
        }
        for d in &w.strategic.nuclear_building_damage {
            let idx = d.province as usize;
            if let (Some(port_slot), Some(hub_slot)) = (port_level.get_mut(idx), hub_level.get_mut(idx))
                && d.levels > 0
                && matches!(d.kind, aoww_country::ai::BuildingKind::NavalBase | aoww_country::ai::BuildingKind::SupplyHub)
            {
                *port_slot = aoww_world::naval_base_level(w, d.province);
                *hub_slot = aoww_world::supply_hub_level(w, d.province);
                if *port_slot != w.st.naval_bases.get(idx).copied().unwrap_or(0).min(10)
                    || *hub_slot != u8::from(w.st.hub.get(idx).copied().unwrap_or(false))
                {
                    nondefault_ports_hubs.push(d.province);
                }
            }
        }
        nondefault_ports_hubs.sort_unstable();
        nondefault_ports_hubs.dedup();
    }
    NetworkKey {
        inputs: NetworkInputs {
            st: Arc::as_ptr(&w.st) as usize,
            map: Arc::as_ptr(&w.st.map) as usize,
            static_fields: previous
                .filter(|old| super::network_cache::static_matches(&old.static_fields, w))
                .map(|old| old.static_fields.clone())
                .unwrap_or_else(|| {
                    Arc::new(StaticSupplyFields {
                        map_adj_start: w.st.map.adj_start.clone(),
                        map_adj: w.st.map.adj.clone(),
                        map_river_edges: w.st.map.river_edges.to_vec(),
                        land: w.st.land.clone(),
                        hub: w.st.hub.clone(),
                        naval_bases: w.st.naval_bases.clone(),
                    })
                }),
            defines,
            capital_capacity: capital_capacity.to_vec(),
            controller: w.controller.iter().map(|c| c.raw()).collect(),
            capital: w.capital.iter().map(|c| c.raw()).collect(),
            alive: w.alive.clone(),
            overlord: w.diplomacy.subjects.overlord.clone(),
            faction_leader: w.diplomacy.factions.leader.clone(),
            railway_start: w.logistics.railway_start.clone(),
            railway_adj: w.logistics.railway_adj.clone(),
            railway_levels: w.logistics.railway_levels.clone(),
            railway_damage: w.logistics.railway_damage.clone(),
            railway_conversion_cooldown: w.logistics.railway_conversion_cooldown.clone(),
            train_need: w.logistics.train_need.iter().map(|x| x.to_bits()).collect(),
            train_stockpiles: w.equipment.train_stockpiles.clone(),
            port_level,
            hub_level,
            nondefault_ports_hubs,
            hub_motorization_owner: w.logistics.hub_motorization_owner.clone(),
            hub_motorization: w.logistics.hub_motorization.clone(),
            hub_motorization_bonus: {
                let _detail = profile_details.then(|| host.hot_profile_named("supply key motorization"));
                live_hub_trucks
                    .iter()
                    .enumerate()
                    .filter_map(|(p, &live)| {
                        if !live && w.logistics.hub_motorization.get(p).copied().unwrap_or(0) == 0 {
                            return None;
                        }
                        let p = aoww_types::cast::to_u32(p);
                        Some((p, hub_motorization_actual_bonus(w, p).to_bits()))
                    })
                    .collect()
            },
            live_hub_trucks,
            supply_disruption: w.logistics.supply_disruption.clone(),
            rail_connected: w.logistics.rail_connected.clone(),
            supply_drop: w.buildings.supply_drop.clone(),
            supply_node_range_bits: w.countries.country_mods.iter().map(|m| m.supply_node_range.to_bits()).collect(),
        },
    }
}

/// Only these sites can originate a last-mile spread. Keep all controllers
/// and intermediate provinces in the graph for the rail searches themselves.
fn source_candidates(inputs: &NetworkInputs, previous: Option<&CachedNetwork>) -> Arc<[usize]> {
    if let Some(old) = previous {
        let prior = &old.key.inputs;
        if prior.controller.len() == inputs.controller.len()
            && prior.capital == inputs.capital
            && prior.port_level == inputs.port_level
            && prior.hub_level == inputs.hub_level
        {
            return old.source_candidates.clone();
        }
    }
    let len = inputs.controller.len().min(inputs.port_level.len()).min(inputs.hub_level.len());
    let mut sites: Vec<_> = inputs
        .port_level
        .iter()
        .zip(&inputs.hub_level)
        .take(len)
        .enumerate()
        .filter_map(|(p, (&port, &hub))| (port > 0 || hub > 0).then_some(p))
        .collect();
    sites.extend(inputs.capital.iter().map(|&p| p as usize).filter(|&p| p < len));
    sites.sort_unstable();
    sites.dedup();
    sites.into()
}

/// The supply graph for the current network, rebuilt only when an input changed.
pub fn supply_network(w: &World, host: &dyn EconomyHost, capital_capacity: &[u32]) -> Arc<CachedNetwork> {
    let phase = host.hot_profile_named("supply network lookup");
    let (cached, related, previous) = {
        let list = w.logistics.supply_network_cache.networks.lock().unwrap_or_else(|e| e.into_inner());
        let hit = list.iter().rev().find(|c| crate::supply::network_cache::network_key_eq_world(&c.key, w, capital_capacity)).cloned();
        if let Some(network) = hit {
            (Some(network), None, None)
        } else {
            // Graph edges and allowed tables do not read `rail_connected`, so a land/sea
            // twin can share its built graph across `RAIL_LAND`/`RAIL_NAVAL` toggles.
            let graph = list
                .iter()
                .rev()
                .find(|c| {
                    crate::supply::network_cache::network_inputs_eq_world_with_rail_connected(
                        &c.key.inputs,
                        w,
                        capital_capacity,
                        &c.key.inputs.rail_connected,
                    )
                })
                .cloned();
            (None, graph, list.last().cloned())
        }
    };
    // The fuel reach pass often asks for the exact network that import
    // projection just built. Its parent matched every input but connectivity.
    // Look up that variant after releasing the list lock.
    let cached = cached.or_else(|| related.as_deref().and_then(|base| cached_twin(base, &w.logistics.rail_connected)));
    drop(phase);
    if let Some(network) = cached {
        host.hot_profile_count(crate::SupplyHotSlot::NetSame);
        #[cfg(any(test, feature = "test-support"))]
        assert!(
            *network.graph == supply_distribution_graph_with_capacities(w, host, capital_capacity),
            "a cached supply graph must equal its rebuild"
        );
        return network;
    }
    host.hot_profile_count(crate::SupplyHotSlot::NetNew);
    let key = network_key_with_map(w, host, capital_capacity, previous.as_ref().map(|n| &n.key.inputs));
    let graph = if let Some(base) = &related {
        base.graph.clone()
    } else if let Some(base) = previous
        .as_ref()
        .filter(|n| n.graph.allowed.len() == w.st.n_countries && super::network_cache::same_rail_layout(&n.key.inputs, &key.inputs))
    {
        let (before, after) = (&base.key.inputs, &key.inputs);
        let access = before.overlord != after.overlord || before.faction_leader != after.faction_leader;
        let trains = before.train_need != after.train_need || before.train_stockpiles != after.train_stockpiles;
        if !access && !trains && before.controller == after.controller {
            base.graph.clone()
        } else {
            let mut updated = (*base.graph).clone();
            if before.controller != after.controller {
                updated.controller.clone_from(&after.controller);
            }
            if access {
                updated.replace_permissions(transit_permissions(w));
            }
            if trains {
                update_train_scales(w, &mut updated);
            }
            Arc::new(updated)
        }
    } else {
        let permissions = previous
            .as_ref()
            .filter(|c| {
                c.graph.allowed.len() == w.st.n_countries
                    && c.key.inputs.overlord == w.diplomacy.subjects.overlord
                    && c.key.inputs.faction_leader == w.diplomacy.factions.leader
            })
            .map(|c| c.graph.allowed.clone());
        Arc::new(graph_with_permissions(w, host, capital_capacity, permissions))
    };
    #[cfg(any(test, feature = "test-support"))]
    assert!(*graph == supply_distribution_graph_with_capacities(w, host, capital_capacity), "rail graph reuse must match a fresh build");
    let inputs = &key.inputs;
    let source_candidates = source_candidates(inputs, previous.as_deref());
    let source_provinces = source_candidates
        .iter()
        .copied()
        .filter(|&p| {
            let owner = inputs.controller.get(p).copied().unwrap_or(NONE);
            owner != NONE
                && (inputs.capital.get(owner as usize).is_some_and(|&q| q as usize == p)
                    || inputs.port_level.get(p).is_some_and(|&v| v > 0)
                    || inputs.hub_level.get(p).is_some_and(|&v| v > 0))
        })
        .collect();
    let base = related.as_deref().or(previous.as_deref());
    let route_partitions = base.map(|n| route_update::inherit(&n.graph, &graph, &n.route_partitions)).unwrap_or_default();
    let routes = base
        .filter(|n| Arc::ptr_eq(&n.graph, &graph) && n.key.inputs.defines == inputs.defines)
        .map(|n| n.routes.clone())
        .unwrap_or_default();
    let network = Arc::new(CachedNetwork {
        key,
        graph,
        source_provinces,
        source_candidates,
        nodes: Default::default(),
        routes,
        route_partitions,
        sea_twins: Default::default(),
    });
    // Sea projection flips ports between land and sea connectivity within an
    // hour, so a few recent networks alternate; keep the last four.
    let mut list = w.logistics.supply_network_cache.networks.lock().unwrap_or_else(|e| e.into_inner());
    list.push(network.clone());
    if list.len() > 4 {
        list.remove(0);
    }
    network
}

fn cached_twin(parent: &CachedNetwork, connected: &[u8]) -> Option<Arc<CachedNetwork>> {
    parent.sea_twins.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|c| c.key.inputs.rail_connected == connected).cloned()
}

pub fn sea_twin_network(
    w: &World,
    host: &dyn EconomyHost,
    land_network: &CachedNetwork,
    #[allow(unused_variables)] capital_capacity: &[u32],
) -> Arc<CachedNetwork> {
    let hit = cached_twin(land_network, &w.logistics.rail_connected);
    if let Some(network) = hit {
        host.hot_profile_count(crate::SupplyHotSlot::NetSame);
        #[cfg(any(test, feature = "test-support"))]
        assert!(
            crate::supply::network_cache::network_key_eq_world(&network.key, w, capital_capacity)
                && *network.graph == supply_distribution_graph_with_capacities(w, host, capital_capacity),
            "a cached sea-twin supply network must match world"
        );
        return network;
    }
    host.hot_profile_count(crate::SupplyHotSlot::NetNew);
    let mut key = land_network.key.clone();
    key.inputs.rail_connected.clone_from(&w.logistics.rail_connected);
    let network = Arc::new(CachedNetwork {
        key,
        graph: land_network.graph.clone(),
        source_candidates: land_network.source_candidates.clone(),
        source_provinces: land_network.source_provinces.clone(),
        nodes: Default::default(),
        routes: land_network.routes.clone(),
        route_partitions: land_network.route_partitions.clone(),
        sea_twins: Default::default(),
    });
    #[cfg(any(test, feature = "test-support"))]
    assert!(
        crate::supply::network_cache::network_key_eq_world(&network.key, w, capital_capacity)
            && *network.graph == supply_distribution_graph_with_capacities(w, host, capital_capacity),
        "a built sea-twin supply network must match world"
    );
    let mut list = land_network.sea_twins.lock().unwrap_or_else(|e| e.into_inner());
    list.push(network.clone());
    if list.len() > 4 {
        list.remove(0);
    }
    network
}

/// `supply_distribution_nodes` for this network and root set, reused while both are unchanged.
#[cfg(any(test, feature = "test-support"))]
pub fn network_nodes<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    network: &CachedNetwork,
    roots: &[distribution::Root],
    capital_capacity: &[u32],
) -> Arc<Vec<distribution::Node>> {
    network_nodes_with_potential::<P>(w, host, network, roots, capital_capacity).0
}

pub fn potential_from_nodes(w: &World, nodes: &[distribution::Node]) -> Arc<Vec<i32>> {
    let mut potential = vec![0i32; w.controller.len()];
    for node in nodes {
        for &(p, flow) in &node.reach {
            if let Some(slot) = potential.get_mut(p as usize) {
                *slot = (*slot).max(aoww_types::cast::to_i32(flow.min(i32::MAX as u32)));
            }
        }
    }
    Arc::new(potential)
}

pub fn network_nodes_with_potential<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    network: &CachedNetwork,
    roots: &[distribution::Root],
    capital_capacity: &[u32],
) -> (Arc<Vec<distribution::Node>>, Arc<Vec<i32>>) {
    let hit = network
        .nodes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .rev()
        .find(|(r, _, _)| r[..] == *roots)
        .map(|(_, n, p)| (n.clone(), p.clone()));
    if let Some((nodes, potential)) = hit {
        #[cfg(any(test, feature = "test-support"))]
        assert!(
            *nodes == supply_distribution_nodes::<P>(w, &network.graph, roots, capital_capacity),
            "cached supply nodes must equal their rebuild"
        );
        return (nodes, potential);
    }
    // Imported nodes also need these domestic bottlenecks later in the same refresh.
    let phase = host.hot_profile_named("supply domestic routes");
    let routes = network_routes::<P>(w, host, network, roots);
    drop(phase);
    let phase = host.hot_profile_named("supply domestic nodes");
    let active: Vec<_> =
        network.source_provinces.iter().filter_map(|&p| (routes.0.get(p).copied()? > 0).then_some((p, *routes.1.get(p)?))).collect();
    let nodes = Arc::new(nodes_from_active(w, &network.graph, roots, capital_capacity, &active));
    drop(phase);
    let potential = potential_from_nodes(w, &nodes);
    let mut list = network.nodes.lock().unwrap_or_else(|e| e.into_inner());
    list.push((roots.to_vec(), nodes.clone(), potential.clone()));
    if list.len() > 4 {
        list.remove(0);
    }
    (nodes, potential)
}

pub fn network_nodes_with_potential_from_domestic<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    network: &CachedNetwork,
    all_roots: &[distribution::Root],
    capital_capacity: &[u32],
    land_network: &CachedNetwork,
    dom_roots: &[distribution::Root],
    dom_nodes: &[distribution::Node],
    sea_roots: &[distribution::Root],
) -> (Arc<Vec<distribution::Node>>, Arc<Vec<i32>>) {
    let hit = network
        .nodes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .rev()
        .find(|(r, _, _)| r[..] == *all_roots)
        .map(|(_, n, p)| (n.clone(), p.clone()));
    if let Some((nodes, potential)) = hit {
        #[cfg(any(test, feature = "test-support"))]
        assert!(
            *nodes == supply_distribution_nodes::<P>(w, &network.graph, all_roots, capital_capacity),
            "cached supply nodes must equal their rebuild"
        );
        return (nodes, potential);
    }
    debug_assert!(*land_network.graph == *network.graph);
    let phase = host.hot_profile_named("supply import routes");
    let dom_routes = network_routes::<P>(w, host, land_network, dom_roots);
    let sea_routes = network_routes::<P>(w, host, network, sea_roots);
    drop(phase);
    let phase = host.hot_profile_named("supply import nodes");
    let (dom_cap, dom_lvl) = &*dom_routes;
    let (sea_cap, sea_lvl) = &*sea_routes;
    let land_rail = &land_network.key.inputs.rail_connected;
    let mut nodes = Vec::with_capacity(dom_nodes.len());
    let mut changed_sources = Vec::new();
    let mut dom_idx = 0usize;
    for &p in network.source_provinces.iter() {
        while dom_nodes.get(dom_idx).is_some_and(|n| (n.province as usize) < p) {
            dom_idx += 1;
        }
        let s_cap = sea_cap.get(p).copied().unwrap_or(0);
        let d_cap = dom_cap.get(p).copied().unwrap_or(0);
        let s_lvl = sea_lvl.get(p).copied().unwrap_or(0);
        let d_lvl = dom_lvl.get(p).copied().unwrap_or(0);
        let (cap, lvl) = if s_cap > d_cap { (s_cap, s_lvl) } else { (d_cap, d_lvl) };
        if cap == 0 {
            continue;
        }
        if d_cap > 0 && lvl == d_lvl && w.logistics.rail_connected.get(p) == land_rail.get(p) {
            if let Some(node) = dom_nodes.get(dom_idx)
                && node.province as usize == p
            {
                nodes.push(node.clone());
            }
            continue;
        }
        changed_sources.push((p, lvl));
    }
    if !changed_sources.is_empty() {
        // Each province belongs to exactly one of these batches. Restore the
        // original province order before allocating any shared capacity.
        nodes.extend(nodes_from_sources(w, capital_capacity, &changed_sources));
        nodes.sort_unstable_by_key(|n| n.province);
    }
    #[cfg(any(test, feature = "test-support"))]
    assert!(
        nodes == supply_distribution_nodes::<P>(w, &network.graph, all_roots, capital_capacity),
        "incremental sea supply nodes must equal full rebuild"
    );
    let nodes = Arc::new(nodes);
    drop(phase);
    let potential = potential_from_nodes(w, &nodes);
    let mut list = network.nodes.lock().unwrap_or_else(|e| e.into_inner());
    list.push((all_roots.to_vec(), nodes.clone(), potential.clone()));
    if list.len() > 4 {
        list.remove(0);
    }
    (nodes, potential)
}

pub fn network_routes<P: distribution::SupplyProfiler>(
    w: &World,
    _host: &dyn EconomyHost,
    network: &CachedNetwork,
    roots: &[distribution::Root],
) -> Arc<(Vec<u32>, Vec<u8>)> {
    let hit = network.routes.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(r, _)| r[..] == *roots).map(|(_, b)| b.clone());
    if let Some(routes) = hit {
        #[cfg(any(test, feature = "test-support"))]
        assert!(*routes == supply_route_bottlenecks::<P>(w, &network.graph, roots), "cached supply routes must equal their rebuild");
        return routes;
    }
    let routes = Arc::new(route_update::project::<P>(&network.graph, &network.route_partitions, roots, w.st.defines.max_railway_level));
    #[cfg(any(test, feature = "test-support"))]
    assert!(*routes == supply_route_bottlenecks::<P>(w, &network.graph, roots), "incremental rail routes must match a full search");
    let mut list = network.routes.lock().unwrap_or_else(|e| e.into_inner());
    list.push((roots.to_vec(), routes.clone()));
    if list.len() > 8 {
        list.remove(0);
    }
    routes
}
