//! Supply seeds and railway capacity to hubs.

use super::{World, distribution};
use crate::EconomyHost;
use crate::hub_trucks::hub_motorization_actual_bonus;
use crate::supply::network::{network_routes, supply_network};
use aoww_world::supply_disruption_throughput_factor;
use aoww_world::{Flow, NONE, RAIL_LAND, RAIL_NAVAL, RAIL_NONE, SOURCE_CAPITAL, SOURCE_HUB, SOURCE_NAVAL};

/// Calculates railway capacity to supply hubs for each country (Step 2).
/// Runs a widest-path (maximum bottleneck) search from each country's capital
/// over rail edges through controlled and allied provinces.
/// Naval throughput comes only from the funded daily sea-supply ledger.
/// Runs countries in parallel: each writes only its own hubs.
pub fn rail_capacity_to_hubs(w: &mut World, host: &dyn EconomyHost) {
    rail_capacity_land(w, host);
    host.deliver_sea_supply_to_hubs(w);
}

/// Where supply starts today: every capital, every hub its railway
/// reaches, and ports with funded land/sea connectivity; a convoy stock is not a source.
pub fn supply_seeds<P: distribution::SupplyProfiler>(w: &World, host: &dyn EconomyHost) -> Vec<(u32, Flow)> {
    supply_seeds_for_land_owner::<P>(w, host, None)
}

/// With an owner, keep only that country's capital-funded land sources.
/// Export reservations use the same flow/attenuation as actual supply.
pub fn supply_seeds_for_land_owner<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    owner: Option<u16>,
) -> Vec<(u32, Flow)> {
    let st = &*w.st;
    let d = &st.defines;
    let capital_capacity = crate::supply::domestic_plan::capital_supply_capacities100(w);
    let network = supply_network(w, host, &capital_capacity);
    let mut roots: Vec<_> = (0..aoww_types::cast::to_u16(st.n_countries))
        .filter_map(|owner| {
            let capacity = capital_capacity.get(owner as usize).copied().unwrap_or(0);
            let province = w.capital.get(owner as usize).map_or(u32::MAX, |p| p.raw());
            (capacity > 0).then_some(distribution::Root { owner, province, capacity })
        })
        .collect();
    let land_count = roots.len();
    // Imported capacity is what the latest ground supply refresh actually
    // funded, not a separate re-plan; a dead owner or lost port imports nothing.
    if owner.is_none() {
        roots.extend(
            w.naval
                .sea_supply_funded
                .iter()
                .filter(|&&(owner, province, _)| {
                    w.alive.get(owner as usize) == Some(&true)
                        && w.controller.get(province as usize).is_some_and(|&c| c == owner || aoww_world::is_ally(w, owner, c.raw()))
                })
                .map(|&(owner, province, capacity)| distribution::Root { owner, province, capacity }),
        );
    }
    // Every root is evaluated on the same immutable graph with its full
    // edge capacities. Reuse the domestic frontier instead of walking all
    // capitals again when adding imports. Keep import order and multiplicity.
    let (domestic, imported) = roots.split_at(land_count);
    let land_network = if !domestic.is_empty() && !imported.is_empty() {
        w.logistics
            .supply_network_cache
            .ground_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|c| std::sync::Arc::ptr_eq(&c.graph, &network.graph) && c.domestic_roots == domestic)
            .map(|c| c.land_network.clone())
    } else {
        None
    };
    let (land, imports) = if let Some(base) = land_network {
        (network_routes::<P>(w, host, &base, domestic), Some(network_routes::<P>(w, host, &network, imported)))
    } else {
        (network_routes::<P>(w, host, &network, &roots), None)
    };
    // A tie keeps the first root, just like supply_route_bottlenecks.
    let best_level = |p: usize| {
        let routes =
            imports.as_ref().filter(|sea| sea.0.get(p).copied().unwrap_or(0) > land.0.get(p).copied().unwrap_or(0)).unwrap_or(&land);
        routes.1.get(p).copied().unwrap_or(0)
    };
    let hundredths = |x: f32| aoww_types::cast::f32_to_i32((x * 100.0).round());
    // The capital's supply comes from the country's industry.
    let (mut civ, mut mil, mut dock) = (vec![0i32; st.n_countries], vec![0i32; st.n_countries], vec![0i32; st.n_countries]);
    for (i, o) in (0..w.state_owner.len()).map(|i| (i, aoww_world::state_holder(w, i))) {
        if o != NONE {
            if let (Some(civ_o), Some(&state_civ)) = (civ.get_mut(o as usize), w.buildings.state_civ.get(i)) {
                *civ_o += state_civ;
            }
            if let (Some(mil_o), Some(&state_mil)) = (mil.get_mut(o as usize), w.buildings.state_mil.get(i)) {
                *mil_o += state_mil;
            }
            if let (Some(dock_o), Some(&state_dock)) = (dock.get_mut(o as usize), w.buildings.state_dock.get(i)) {
                *dock_o += state_dock;
            }
        }
    }
    // Preserve port, hub, capital tie order locally. A captured capital
    // is still a possible port or hub but cannot draw on its former industry.
    // The host port list includes construction and may omit synthetic sites.
    let mut ports = crate::logistics_runtime::naval_base_provinces(w);
    if !ports.is_sorted() {
        ports.sort_unstable();
    }
    let mut ports = ports.into_iter().peekable();
    let mut seeds = Vec::with_capacity(network.source_provinces.len());
    let inputs = &network.key.inputs;
    for &p in network.source_provinces.iter() {
        let province = aoww_types::cast::to_u32(p);
        let Some(&c) = w.controller.get(p) else { continue };
        if owner.is_some_and(|o| c != o) {
            continue;
        }
        let mut seed = Flow::NONE;
        let rail = w.logistics.rail_connected.get(p).copied().unwrap_or(RAIL_NONE);
        let supplied = w.logistics.hub_supply.get(p).copied().unwrap_or(0.0);
        if supplied > 0.0 && (owner.is_none() || rail == RAIL_LAND) {
            let disruption = if rail == RAIL_NAVAL {
                1.0
            } else {
                supply_disruption_throughput_factor(w.logistics.supply_disruption.get(p).copied().unwrap_or(0))
            };
            let node_supply = supplied * disruption;
            let port = inputs.port_level.get(p).copied().unwrap_or(0);
            if port > 0 && rail != RAIL_NONE {
                while ports.next_if(|&q| q < province).is_some() {}
                if ports.peek() == Some(&province) {
                    let cap = hundredths(d.naval_base_flow + d.naval_flow_per_level * f32::from(port)).min(hundredths(node_supply));
                    seed =
                        seed.max_by_value(Flow { flow: hundredths(d.naval_base_initial_supply_flow), cap, steps: 0, kind: SOURCE_NAVAL });
                }
            }
            if node_supply > 0.0 && inputs.hub_level.get(p).copied().unwrap_or(0) > 0 {
                let node_range = w.countries.country_mods.get(c.index()).map_or(0.0, |m| m.supply_node_range);
                let motorization = if w.logistics.hub_motorization_owner.get(p).copied() == Some(c.raw()) {
                    hub_motorization_actual_bonus(w, province)
                } else {
                    0.0
                };
                let flow = hundredths(
                    d.node_initial_supply_flow + d.node_flow_bonus_per_rail_level * f32::from(best_level(p)) + motorization + node_range,
                );
                seed = seed.max_by_value(Flow { flow, cap: hundredths(node_supply), steps: 0, kind: SOURCE_HUB });
            }
        }
        let c = c.index();
        // Capital seeds also exist for owner-only requests without a land
        // connection. Keep the original f32 industrial sum (rail roots use f64).
        if c < st.n_countries && w.alive.get(c) == Some(&true) && w.capital.get(c).is_some_and(|cap| cap.raw() == province) {
            let total = d.capital_supply_base
                + d.capital_supply_civilian_factories * civ.get(c).copied().unwrap_or(0) as f32
                + d.capital_supply_military_factories * mil.get(c).copied().unwrap_or(0) as f32
                + d.capital_supply_dockyards * dock.get(c).copied().unwrap_or(0) as f32;
            seed = seed.max_by_value(Flow {
                flow: hundredths(d.capital_initial_supply_flow),
                cap: hundredths(total),
                steps: 0,
                kind: SOURCE_CAPITAL,
            });
        }
        if seed.flow > 0 {
            seeds.push((province, seed));
        }
    }
    seeds
}

pub fn rail_capacity_land(w: &mut World, host: &dyn EconomyHost) {
    let capital_capacity = crate::supply::domestic_plan::capital_supply_capacities100(w);
    rail_capacity_land_with_capacities(w, host, &capital_capacity);
}

pub fn rail_capacity_land_with_capacities(w: &mut World, host: &dyn EconomyHost, capital_capacity: &[u32]) {
    let mut cache = std::mem::take(&mut w.logistics.supply_rail_cache);
    crate::supply_rail_cache::restore_land(&mut cache, w, host, capital_capacity);
    w.logistics.supply_rail_cache = cache;
}
