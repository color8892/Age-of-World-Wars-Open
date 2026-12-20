//! Supply, railways and logistics: hub flow, railway damage and repair, motorisation,
//! and the supply seeds. See docs/economy-supply.md#supply.
use crate::EconomyHost;
use aoww_world::{World, military_hour};
use std::sync::Arc;

pub mod distribution {
    pub use aoww_rules::supply::{Allocation, Edge, Graph, Node, Root, Routes, SupplyEvent, SupplyProfiler};
}

pub use aoww_world::state::supply::GroundSupplyPlan;

/// Reservations already use the combined node/reach order. Reuse their storage
/// for actual work, retaining the old extra-first saturating addition.
pub fn merge_reserved_work(nodes: &mut [u32], links: &mut [Vec<u32>], extra: &distribution::Allocation) {
    for (node, &grant) in nodes.iter_mut().zip(&extra.node_used) {
        *node = grant.saturating_add(*node);
    }
    for (row, grants) in links.iter_mut().zip(&extra.link_used).take(nodes.len()) {
        for (link, &grant) in row.iter_mut().zip(grants) {
            *link = grant.saturating_add(*link);
        }
    }
}

pub mod network_cache;
pub(crate) use self::network_cache::{
    CachedGroundRefresh, CachedHourlySupply, CachedNetwork, CachedSeaFunding, CachedSeaProjection, GroundRefreshData, NetworkInputs,
    NetworkKey, NodeLinkRemap, SupplyDefinesSnapshot,
};

pub mod domestic_plan;
pub mod ground_refresh;
pub mod hourly;
pub mod network;
pub mod railway;
mod route_update;
pub mod sea_funding;
pub mod seeds;

/// The game's supply model (docs/economy-supply.md#supply): capitals, hubs fed by rail
/// and naval bases fed by convoys push supply flow into the provinces
/// around them, losing more with each province stepped; every province
/// may combine several sources. Source, physical-rail, node and last-mile
/// budgets are shared. Local supply covers demand first; deterministic
/// proportional rounds fund the remainder, independent of thread count.
pub fn supply<P: distribution::SupplyProfiler>(w: &mut World, host: &dyn EconomyHost) {
    domestic_plan::refresh_supply_demand(w, host);
    ground_refresh::refresh_ground_supply::<P>(w, host);
    railway::deliver_air_supply(w, host);
    ground_refresh::refresh_projected_ratios(w);
}

/// Rebuild land/sea flows and demand without launching or intercepting an
/// air-supply sortie. Nuclear impact and physical repairs use this path
/// within the shared hourly cursor, retaining only already delivered drops.
pub fn refresh_nuclear_supply<P: distribution::SupplyProfiler>(w: &mut World, host: &dyn EconomyHost) {
    refresh_nuclear_supply_at::<P>(w, host, military_hour(w));
}

pub fn refresh_nuclear_supply_at<P: distribution::SupplyProfiler>(w: &mut World, host: &dyn EconomyHost, hour: u64) {
    domestic_plan::refresh_supply_demand(w, host);
    ground_refresh::refresh_ground_supply_at::<P>(w, host, hour);
    host.reconcile_airport_fuel_buffers(w);
    let hour = aoww_types::cast::to_u32(hour.min(u32::MAX as u64));
    host.reapply_air_supply_drops(w, hour);
    ground_refresh::refresh_projected_ratios(w);
}
