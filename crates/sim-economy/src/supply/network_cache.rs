//! The transient supply caches and the keys that decide whether a hit equals a rebuild.
pub use aoww_world::state::supply::{
    CachedGroundRefresh, CachedHourlySupply, CachedNetwork, CachedSeaFunding, CachedSeaProjection, GroundRefreshData, NetworkInputs,
    NetworkKey, NodeLinkRemap, StaticSupplyFields, SupplyDefinesSnapshot,
};

use super::{Arc, World, distribution};
use crate::hub_trucks::hub_motorization_actual_bonus;

#[allow(dead_code)]
pub type CachedNodeEntry = (Vec<distribution::Root>, Arc<Vec<distribution::Node>>, Arc<Vec<i32>>);
#[allow(dead_code)]
pub type CachedRouteEntry = (Vec<distribution::Root>, Arc<(Vec<u32>, Vec<u8>)>);

pub fn network_key_eq_inputs(a: &NetworkKey, b: &NetworkKey) -> bool {
    a.inputs == b.inputs
}

pub fn network_inputs_eq_world(inputs: &NetworkInputs, world: &World, capital_capacity: &[u32]) -> bool {
    network_inputs_eq_world_with_rail_connected(inputs, world, capital_capacity, &world.logistics.rail_connected)
}

pub fn network_key_eq_world(key: &NetworkKey, world: &World, capital_capacity: &[u32]) -> bool {
    network_inputs_eq_world(&key.inputs, world, capital_capacity)
}

pub fn network_inputs_eq_world_with_rail_connected(
    inputs: &NetworkInputs,
    world: &World,
    capital_capacity: &[u32],
    rail_connected: &[u8],
) -> bool {
    let n = world.controller.len();
    inputs.st == Arc::as_ptr(&world.st) as usize
        && inputs.map == Arc::as_ptr(&world.st.map) as usize
        && inputs.rail_connected.as_slice() == rail_connected
        && inputs.capital_capacity.as_slice() == capital_capacity
        && inputs.controller == world.controller
        && inputs.capital == world.capital
        && inputs.alive == world.alive
        && inputs.overlord == world.diplomacy.subjects.overlord
        && inputs.faction_leader == world.diplomacy.factions.leader
        && inputs.supply_disruption == world.logistics.supply_disruption
        && inputs.supply_drop == world.buildings.supply_drop
        && inputs.supply_node_range_bits.iter().copied().eq(world.countries.country_mods.iter().map(|m| m.supply_node_range.to_bits()))
        && inputs.railway_levels == world.logistics.railway_levels
        && inputs.railway_damage == world.logistics.railway_damage
        && inputs.railway_conversion_cooldown == world.logistics.railway_conversion_cooldown
        && inputs.railway_start == world.logistics.railway_start
        && inputs.railway_adj == world.logistics.railway_adj
        && inputs.train_stockpiles == world.equipment.train_stockpiles
        && inputs.hub_motorization_owner == world.logistics.hub_motorization_owner
        && inputs.train_need.len() == world.logistics.train_need.len()
        && inputs.train_need.iter().zip(&world.logistics.train_need).all(|(&a, b)| a == b.to_bits())
        && static_matches(&inputs.static_fields, world)
        && network_inputs_eq_ports_and_hubs(inputs, world, n)
        && network_inputs_eq_live_hub_trucks(inputs, world, n)
        && inputs.defines.eq_defines(&world.st.defines)
}

fn network_inputs_eq_ports_and_hubs(inputs: &NetworkInputs, world: &World, n: usize) -> bool {
    if inputs.port_level.len() != n
        || inputs.hub_level.len() != n
        || inputs.static_fields.naval_bases.len() != n
        || inputs.static_fields.hub.len() != n
    {
        return false;
    }
    for &p in &inputs.nondefault_ports_hubs {
        let idx = p as usize;
        if inputs.port_level.get(idx).copied() != Some(aoww_world::naval_base_level(world, p))
            || inputs.hub_level.get(idx).copied() != Some(aoww_world::supply_hub_level(world, p))
        {
            return false;
        }
    }
    for b in &world.logistics.logistics_buildings {
        let p = b.province;
        let idx = p as usize;
        if idx < n
            && ((b.naval_extra > 0 && inputs.port_level.get(idx).copied() != Some(aoww_world::naval_base_level(world, p)))
                || (b.hub_extra > 0 && inputs.hub_level.get(idx).copied() != Some(aoww_world::supply_hub_level(world, p))))
        {
            return false;
        }
    }
    for d in &world.strategic.nuclear_building_damage {
        let idx = d.province as usize;
        if idx < n && d.levels > 0 {
            match d.kind {
                aoww_country::ai::BuildingKind::NavalBase
                    if inputs.port_level.get(idx).copied() != Some(aoww_world::naval_base_level(world, d.province)) =>
                {
                    return false;
                }
                aoww_country::ai::BuildingKind::SupplyHub
                    if inputs.hub_level.get(idx).copied() != Some(aoww_world::supply_hub_level(world, d.province)) =>
                {
                    return false;
                }
                _ => {}
            }
        }
    }
    true
}

fn network_inputs_eq_live_hub_trucks(inputs: &NetworkInputs, world: &World, n: usize) -> bool {
    if inputs.live_hub_trucks.len() != n || inputs.hub_motorization != world.logistics.hub_motorization {
        return false;
    }
    let unchanged = |p: u32| {
        inputs.live_hub_trucks.get(p as usize).is_none_or(|&cached| cached == (crate::hub_trucks::live_hub_trucks_at(world, p) > 0))
    };
    // Identical levels cover all legacy fallback sites. Check both sides
    // of the ledger so arrivals at level zero and a last truck removed
    // without a level change cannot slip through. Partial losses with an
    // unchanged effective bonus and a positive remaining fleet still hit.
    inputs.hub_motorization_bonus.iter().all(|&(p, bonus)| unchanged(p) && bonus == hub_motorization_actual_bonus(world, p).to_bits())
        && world.logistics.hub_truck_allocations.iter().all(|a| unchanged(a.province))
}

// An Arc may be edited in place when uniquely owned, so compare the actual map.
pub(super) fn static_matches(fields: &StaticSupplyFields, world: &World) -> bool {
    fields.map_adj_start == world.st.map.adj_start
        && fields.map_adj == world.st.map.adj
        && fields.map_river_edges.as_slice() == world.st.map.river_edges.as_slice()
        && fields.land == world.st.land
        && fields.hub == world.st.hub
        && fields.naval_bases == world.st.naval_bases
}

// The compact rail adjacency depends on track, capitals and map edges.
// Control, train availability and transit rights are independent projections.
pub(super) fn same_rail_layout(a: &NetworkInputs, b: &NetworkInputs) -> bool {
    Arc::ptr_eq(&a.static_fields, &b.static_fields)
        && a.controller.len() == b.controller.len()
        && a.capital == b.capital
        && a.capital_capacity == b.capital_capacity
        && a.railway_start == b.railway_start
        && a.railway_adj == b.railway_adj
        && a.railway_levels == b.railway_levels
        && a.railway_damage == b.railway_damage
        && a.railway_conversion_cooldown == b.railway_conversion_cooldown
        && a.defines == b.defines
}
