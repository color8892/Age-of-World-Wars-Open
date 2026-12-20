use aoww_data::defines;
use aoww_logistics::shipments::SeaSupplyShipment;
use aoww_rules::supply as distribution;
use std::sync::Arc;

pub type CachedNodeEntry = (Vec<distribution::Root>, Arc<Vec<distribution::Node>>, Arc<Vec<i32>>);
/// Per-owner, ordered root sets and their positive destinations. Shared by
/// land and sea projections, never serialized or used to fund an allocation.
pub struct OwnerRoutes {
    pub roots: Vec<distribution::Root>,
    pub reached: Vec<(u32, u32, u8)>,
}

pub type RoutePartitions = Arc<std::sync::Mutex<Vec<Vec<Arc<OwnerRoutes>>>>>;
pub type CachedRouteEntry = (Vec<distribution::Root>, Arc<(Vec<u32>, Vec<u8>)>);

pub struct GroundSupplyPlan {
    pub graph: Arc<distribution::Graph>,
    pub roots: Vec<distribution::Root>,
    pub nodes: Arc<Vec<distribution::Node>>,
    pub allocation: Arc<distribution::Allocation>,
}

/// The same residual goods budget is read by the sea allocator and its
/// snapshot validator. Demand at other roots cannot spend this balance.
pub fn remaining_export_budget(owner: u16, roots: &[distribution::Root], allocation: &distribution::Allocation) -> u32 {
    roots
        .binary_search_by_key(&owner, |r| r.owner)
        .ok()
        .map_or(0, |i| roots.get(i).map_or(0, |r| r.capacity).saturating_sub(allocation.root_used.get(i).copied().unwrap_or(0)))
}

pub fn export_port_budget(
    w: &crate::World,
    owner: u16,
    source: u32,
    nodes: &[distribution::Node],
    allocation: &distribution::Allocation,
) -> u32 {
    let Ok(i) = nodes.binary_search_by_key(&source, |n| n.province) else { return 0 };
    let Some(node) = nodes.get(i).filter(|n| n.owner == owner) else { return 0 };
    crate::helpers::port_capacity100(w, source).min(node.capacity).saturating_sub(allocation.node_used.get(i).copied().unwrap_or(0))
}

/// The demand-independent half of a domestic plan: the supply graph and the
/// last-mile nodes of each root set. Transient (never saved or hashed). A hit
/// needs every input the graph and nodes read to be identical (`NetworkKey`),
/// so it equals a rebuild; tests rebuild on every hit and compare.
#[derive(Default)]
pub struct NetworkCache {
    pub networks: std::sync::Mutex<Vec<Arc<CachedNetwork>>>,
    pub ground_refresh: std::sync::Mutex<Option<CachedGroundRefresh>>,
    pub sea_funding: std::sync::Mutex<Option<CachedSeaFunding>>,
    /// Validated rail charge histories for high-volume maritime exporters.
    pub export_rails: std::sync::Mutex<std::collections::BTreeMap<u16, distribution::ExportHistory>>,
    pub sea_projection: std::sync::Mutex<Option<Arc<CachedSeaProjection>>>,
    pub hourly_clean: std::sync::Mutex<Option<CachedHourlySupply>>,
    /// Last-mile spreads per node source, reused across network rebuilds.
    pub node_reach: std::sync::Mutex<NodeReachMemo>,
}

/// The last spread of each supply node source, kept across network rebuilds
/// (core `supply_distribution_nodes_reusing`). Transient: never saved, hashed
/// or cloned with the world. `base` holds the static data and the province
/// inputs the kept entries were spread from; an entry is dropped as soon as a
/// province its spread read differs from `base`, so a kept entry with the same
/// seed equals a fresh spread.
#[derive(Default)]
pub struct NodeReachMemo {
    pub base: Option<NodeReachBase>,
    /// Indexed by source province.
    pub entries: Vec<Option<NodeReachEntry>>,
}

/// What a spread reads besides its seed: map topology, rivers, land, the
/// supply defines, and each province's controller and supply drop.
pub struct NodeReachBase {
    /// Reverse adjacency for propagating a controller/drop edit to a
    /// spread that read it from a neighbouring province.
    pub incoming: Vec<Vec<u32>>,
    /// Built on the first local change. Each row lists sources whose
    /// current spread reached this province, independent of its cap.
    pub spread_readers: Vec<Vec<usize>>,
    pub st: usize,
    pub map: usize,
    pub map_adj_start: Vec<u32>,
    pub map_adj: Vec<u32>,
    pub map_river_edges: Vec<(u32, u32, u8)>,
    pub land: Vec<bool>,
    pub defines: SupplyDefinesSnapshot,
    pub controller: Vec<u16>,
    pub supply_drop: Vec<i32>,
}

pub struct NodeReachEntry {
    /// The seed's flow, steps and source kind; its cap only clamps values.
    pub seed: (i32, u8, u8),
    /// Every reached province with the flow reaching it, sorted by province.
    pub flows: Vec<(u32, i32)>,
}

/// The latest immutable projection. The per-world clock and opening
/// credits are owned by SupplyFairnessRuntime.
pub type CachedGroundRefresh = Arc<GroundRefreshData>;

pub struct NodeLinkRemap {
    pub old_node: Option<usize>,
    pub reach_map: Option<Vec<Option<usize>>>,
}

pub struct CachedSeaProjection {
    pub land_network: Arc<CachedNetwork>,
    pub domestic_roots: Vec<distribution::Root>,
    pub domestic_nodes: Arc<Vec<distribution::Node>>,
    pub pre_sea_hub_supply: Vec<f32>,
    pub sea_deliveries: Vec<(u16, u32, u32)>,
    pub post_sea_hub_supply: Arc<Vec<f32>>,
    pub post_sea_rail_connected: Arc<Vec<u8>>,
    pub sea_roots: Vec<distribution::Root>,
    pub nodes: Arc<Vec<distribution::Node>>,
    pub potential: Arc<Vec<i32>>,
    pub link_remap: Vec<NodeLinkRemap>,
}

pub struct GroundRefreshData {
    pub settlement: aoww_logistics::fairness::Settlement,
    pub capital_capacity: Vec<u32>,
    pub land_network: Arc<CachedNetwork>,
    pub graph: Arc<distribution::Graph>,
    pub domestic_roots: Vec<distribution::Root>,
    pub domestic_nodes: Arc<Vec<distribution::Node>>,
    pub domestic_index: Arc<aoww_logistics::fairness::DomesticIndex>,
    pub domestic_demand: Vec<u32>,
    pub domestic_allocation: Arc<distribution::Allocation>,
    pub sea_deliveries: Vec<(u16, u32, u32)>,
    pub sea_edge_used: Vec<u32>,
    pub post_sea_hub_supply: Arc<Vec<f32>>,
    pub post_sea_rail_connected: Arc<Vec<u8>>,
    pub nodes: Arc<Vec<distribution::Node>>,
    pub potential: Arc<Vec<i32>>,
    pub import_roots: Vec<distribution::Root>,
    pub import_demand: Vec<u32>,
    pub import_rail_reservations: Vec<u32>,
    pub import_index: Arc<aoww_logistics::fairness::DomesticIndex>,
    pub import_allocation: distribution::Allocation,
    pub merged_node_work: Vec<u32>,
    pub merged_link_work: Vec<Vec<u32>>,
    pub post_supply: Vec<i32>,
    pub post_supply_ratio: Vec<u16>,
    pub post_local_supply: Vec<i32>,
    pub post_hub_truck_allocations: Vec<aoww_logistics::trucks::HubTruckAllocation>,
    pub post_truck_wear_work: Vec<aoww_logistics::trucks::TruckWearWork>,
    pub post_truck_wear_last_hour: Option<u64>,
    pub post_supply_demand: Vec<i32>,
}

#[derive(Clone)]
pub struct CachedSeaFunding {
    pub graph: Arc<distribution::Graph>,
    /// Owner, current rail origin and residual goods.
    pub exporters: Vec<(u16, Option<u32>, u32)>,
    /// Owner and port paired with the live eligibility flag and throughput.
    pub sources: Vec<(u16, u32, bool, u32)>,
    pub destinations: Vec<(u16, u32, bool, u32)>,
    pub relevant_edges: Vec<(usize, u32)>,
    pub shipments: Vec<SeaSupplyShipment>,
    pub st_ptr: usize,
    pub map_ptr: usize,
    pub sim_digest_ptr: usize,
    pub sim_digest_len: usize,
    pub small_map_geo_hash: u64,
    pub num_sea_zones: usize,
    pub sea_passages_len: usize,
    pub prov_sea_zone: Vec<u16>,
    pub sea_zone_air_zone: Vec<u16>,
    pub hulls_by_owner: Vec<(u16, u64)>,
    pub passage_checks: Vec<(u16, u32, u32, bool)>,
    pub shipment_zones: Vec<(u16, u16)>,
    pub blockades: Vec<bool>,
    pub has_foreign_target: bool,
    pub allied_allowances: Option<std::collections::BTreeMap<(u16, u32), u32>>,
    pub deliveries: Vec<(u16, u32, u32)>,
    pub edge_used: Vec<u32>,
}

/// Additional hourly output only when air drops supplement the ground view.
/// Invalidated before any new ground computation.
#[derive(Clone)]
pub struct CachedHourlySupply {
    pub supply: Vec<i32>,
    pub supply_ratio: Vec<u16>,
    pub active_air_drops: Vec<(u32, i32)>,
}

pub struct CachedNetwork {
    pub key: NetworkKey,
    pub graph: Arc<distribution::Graph>,
    /// Held capitals, working ports and working hubs, in province order.
    /// Connectivity may change between projections without changing this list.
    pub source_provinces: Arc<[usize]>,
    /// Potential sites, including uncontrolled hubs and occupied capitals.
    pub source_candidates: Arc<[usize]>,
    /// Nodes and potential projection per root set, most recent last.
    pub nodes: std::sync::Mutex<Vec<CachedNodeEntry>>,
    /// Widest route capacities and bottleneck rail levels per root set.
    pub routes: Arc<std::sync::Mutex<Vec<CachedRouteEntry>>>,
    pub route_partitions: RoutePartitions,
    /// Sea-projected twin networks keyed by post-sea `rail_connected`.
    pub sea_twins: std::sync::Mutex<Vec<Arc<CachedNetwork>>>,
}

#[derive(Clone)]
pub struct NetworkKey {
    pub inputs: NetworkInputs,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SupplyDefinesSnapshot {
    pub floats: [u32; 37],
    pub ints: [i32; 3],
    pub bytes: [u8; 4],
    pub u16s: [u16; 3],
}

/// Static map topology fields shared via `Arc` so `sea_twin_network` clones
/// avoid duplicating whole-map `Vec`s while still detecting in-place test edits.
#[derive(Clone, PartialEq)]
pub struct StaticSupplyFields {
    pub map_adj_start: Vec<u32>,
    pub map_adj: Vec<u32>,
    pub map_river_edges: Vec<(u32, u32, u8)>,
    pub land: Vec<bool>,
    pub hub: Vec<bool>,
    pub naval_bases: Vec<u8>,
}

/// Static data is identified by address, with the fields the network reads
/// (and a defines snapshot) copied, so in-place test edits of a unique `Arc` also miss.
#[derive(Clone, PartialEq)]
pub struct NetworkInputs {
    pub st: usize,
    pub map: usize,
    // Owned physical traversal inputs: unique Map Arcs may be edited in place.
    pub static_fields: Arc<StaticSupplyFields>,
    pub defines: SupplyDefinesSnapshot,
    pub capital_capacity: Vec<u32>,
    pub controller: Vec<u16>,
    pub capital: Vec<u32>,
    pub alive: Vec<bool>,
    pub overlord: Vec<Option<u16>>,
    pub faction_leader: Vec<Option<u16>>,
    pub railway_start: Vec<u32>,
    pub railway_adj: Vec<u32>,
    pub railway_levels: Vec<u8>,
    pub railway_damage: Vec<u8>,
    pub railway_conversion_cooldown: Vec<u16>,
    pub train_need: Vec<u32>,
    pub train_stockpiles: Vec<i64>,
    pub port_level: Vec<u8>,
    pub hub_level: Vec<u8>,
    pub nondefault_ports_hubs: Vec<u32>,
    pub hub_motorization_owner: Vec<u16>,
    /// Exact levels permit a bulk comparison. Recheck computed bonuses and
    /// physical presence only at motorized or previously supplied sites.
    pub hub_motorization: Vec<u8>,
    pub hub_motorization_bonus: Vec<(u32, u32)>,
    // A zero bonus does not imply absence of physical trucks/truck paths.
    pub live_hub_trucks: Vec<bool>,
    pub supply_disruption: Vec<u32>,
    pub rail_connected: Vec<u8>,
    pub supply_drop: Vec<i32>,
    pub supply_node_range_bits: Vec<u32>,
}

impl Clone for NetworkCache {
    fn clone(&self) -> Self {
        // Ground and sea snapshots also reach the mutable route caches.
        // Start a clone cold so it never evicts or locks another world's routes.
        Self::default()
    }
}

impl SupplyDefinesSnapshot {
    pub fn from_defines(d: &defines::Defines) -> Self {
        Self {
            floats: [
                d.railway_base_flow.to_bits(),
                d.railway_flow_per_level.to_bits(),
                d.railway_flow_penalty_per_damaged.to_bits(),
                d.railway_min_flow.to_bits(),
                d.default_starting_train_ratio.to_bits(),
                d.supply_points_per_train.to_bits(),
                d.num_railways_train_factor.to_bits(),
                d.min_train_supply_factor.to_bits(),
                d.min_train_requirement.to_bits(),
                d.capital_supply_base.to_bits(),
                d.capital_supply_civilian_factories.to_bits(),
                d.capital_supply_military_factories.to_bits(),
                d.capital_supply_dockyards.to_bits(),
                d.capital_initial_supply_flow.to_bits(),
                d.capital_starting_penalty_per_province.to_bits(),
                d.capital_added_penalty_per_province.to_bits(),
                d.node_initial_supply_flow.to_bits(),
                d.node_starting_penalty_per_province.to_bits(),
                d.node_added_penalty_per_province.to_bits(),
                d.node_flow_bonus_per_rail_level.to_bits(),
                d.supply_hub_full_motorization_bonus.to_bits(),
                d.supply_hub_full_motorization_truck_cost.to_bits(),
                d.supply_hub_motorization_marginal_effect_decay.to_bits(),
                d.naval_base_initial_supply_flow.to_bits(),
                d.naval_base_starting_penalty_per_province.to_bits(),
                d.naval_base_added_penalty_per_province.to_bits(),
                d.naval_base_flow.to_bits(),
                d.naval_flow_per_level.to_bits(),
                d.supply_flow_drop_reduction_at_max_infra.to_bits(),
                d.supply_flow_penalty_crossing_rivers.to_bits(),
                d.infra_to_supply.to_bits(),
                d.vp_to_supply_base.to_bits(),
                d.vp_to_supply_bonus_conversion.to_bits(),
                d.supply_base_mult.to_bits(),
                d.supply_disruption_daily_recovery.to_bits(),
                d.supply_convoy_factor.to_bits(),
                d.hub_truck_capture_share.to_bits(),
            ],
            ints: [d.supply_capital, d.supply_hub, d.supply_rail],
            bytes: [d.max_railway_level, d.river_small_start, d.river_small_stop, d.river_large_stop],
            u16s: [d.railway_conversion_cooldown, d.railway_conversion_cooldown_core, d.railway_conversion_cooldown_civilwar],
        }
    }
    /// The field list lives only in `from_defines`; a fresh snapshot is a few hundred bytes.
    pub fn eq_defines(&self, d: &defines::Defines) -> bool {
        *self == Self::from_defines(d)
    }
}
