//! Licensing, international market, lend-lease, and equipment simulation.
#![forbid(unsafe_code)]
#![allow(
    clippy::needless_range_loop,
    clippy::inconsistent_digit_grouping,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::missing_const_for_thread_local
)]

use aoww_air_service::{AircraftServiceLedger, ServiceModelSource, ServiceRole};
use aoww_data::doctrines::DoctrineReward;
use aoww_data::units_data::SubUnitModifier;
use aoww_diplomacy::requests::RequestKind;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_economy::naval_designs::NavalEquipmentSnapshot;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lots::{EquipmentLots, KINDS};
use aoww_logistics::shipments::SeaRoute;
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_script::Script;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::{Division, Reserves};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

pub use EconomyCommandError as CommandError;
pub use aoww_data::units_data;
pub use aoww_economy::equipment_market::{LicenseImportSnapshot, LicenseSource, MarketOffer};
pub use aoww_logistics::lend_lease::LendLeaseLine;
pub use aoww_world::state::division_template::{TemplateCombat, equipment_slot};
pub use aoww_world::state::peace::WarContribution;
pub use aoww_world::types::{AirWingType, DivisionKind, ProductionLine, Training};
pub use aoww_world::{
    BASIC_KINDS, Bin, Commerce, EquipmentMarketState, FULL, HOURS_PER_DAY, REINFORCE_PER_DAY, Static, TemplateCombatPlan, res,
    template_combat_with_mods, template_combat_with_plan, template_of,
};
pub use lend_lease::lend_lease_kind;
pub use market::MarketError;

pub mod ai_tank_design;
pub mod catalog_buildings;
mod command_error;
pub mod energy;
pub mod equipment_bonuses;
pub mod equipment_combat;
pub mod equipment_conversion;
pub mod equipment_designs;
pub mod equipment_families;
pub mod equipment_inventory;
pub mod equipment_movement;
pub mod equipment_readiness;
pub mod equipment_refit;
pub mod equipment_types;
pub mod factory_capacity;
pub mod hub_trucks;
pub mod issued_ledger;
pub mod lend_lease;
pub mod lend_lease_ai;
pub mod lend_lease_aircraft;
pub mod lend_lease_experience;
pub mod lend_lease_missiles;
pub mod license_acceptance;
pub mod license_ideology;
pub mod license_imports;
pub mod licenses;
pub mod logistics_runtime;
pub mod market;
pub mod market_ai;
pub mod market_models;
pub mod mio;
pub mod production;
pub mod production_lines;
pub mod production_plan;
pub mod queues;
pub mod resource_effects;
pub mod state_ticks;
pub mod supply;
pub mod supply_fairness;
pub mod supply_rail_cache;
pub mod trade;
pub mod truck_wear;
pub mod world_view;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EconomyCommandError {
    Forbidden(Cow<'static, str>),
    Insufficient(Cow<'static, str>),
    Conflict(Cow<'static, str>),
    Invalid(Cow<'static, str>),
    NotFound(Cow<'static, str>),
    Stale(Cow<'static, str>),
    MissingTechnology { what: &'static str, items: Vec<String> },
    Refusal(String),
}

impl std::fmt::Display for EconomyCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(what) => write!(f, "{what} not found"),
            Self::Insufficient(what) => write!(f, "not enough {what}"),
            Self::Forbidden(reason) | Self::Conflict(reason) | Self::Invalid(reason) | Self::Stale(reason) => f.write_str(reason),
            Self::MissingTechnology { what, items } => write!(f, "design awaits {what} technology: {}", items.join(", ")),
            Self::Refusal(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for EconomyCommandError {}

impl EconomyCommandError {
    pub fn forbidden(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Forbidden(msg.into())
    }
    pub fn insufficient(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Insufficient(msg.into())
    }
    pub fn conflict(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Conflict(msg.into())
    }
    pub fn invalid(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Invalid(msg.into())
    }
    pub fn not_found(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::NotFound(msg.into())
    }
    pub fn stale(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Stale(msg.into())
    }
    pub fn refusal(msg: impl Into<String>) -> Self {
        Self::Refusal(msg.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupplyHotSlot {
    Graph,
    GroundSupply,
    RailCapacity,
    NetSame,
    NetNew,
}

/// Cross-domain, script, diplomacy, trade, air, naval, and intel hooks required by `aoww-sim-economy`.
pub trait EconomyHost: Sync + EconomyEquipmentHost + EconomyProductionHost {
    /// Worker threads must be able to evaluate passage rules without caller-local script state.
    fn independent_modifier_reads(&self) -> bool {
        false
    }
    // Diplomacy / Relations / Politics
    fn can_request(&self, w: &World, from: u16, to: u16, kind: RequestKind) -> bool;
    fn send_diplomatic_request(&self, w: &mut World, from: u16, to: u16, kind: RequestKind);
    fn checked_script_opinion_milli(&self, w: &World, from: u16, to: u16, trade: bool) -> Option<i64>;
    fn diplomatic_opinion_milli(&self, w: &World, from: u16, to: u16) -> Option<i64>;
    fn relation_license_modifier_raw(&self, w: &World, owner: CountryId, target: CountryId, key: &str) -> Option<i64>;
    fn remember_leased_ic(&self, w: &mut World, sender: CountryId, receiver: CountryId, ic: f64);
    fn add_autonomy_score(&self, w: &mut World, country: CountryId, score: f64);
    fn has_usable_wargoal(&self, w: &World, country: CountryId, target: u16) -> bool;
    fn in_civil_war(&self, w: &World, c: u16) -> bool;
    fn exile_host(&self, w: &World, c: u16) -> Option<u16>;
    // Script / Modifiers / Characters / Doctrines
    fn script_trigger(&self, w: &World, script: &Script, country: CountryId) -> Option<bool>;
    fn trigger_in_country(&self, w: &World, script: &Script, root: CountryId, scope: CountryId) -> bool;
    fn trigger_with_country_from(&self, w: &World, script: &Script, country: CountryId, from: u16) -> Option<bool>;
    fn held_advisor_role(&self, w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String>;
    fn advisor_trait_changes(&self, w: &World, character: &str, role: u32) -> Result<Vec<(String, i64)>, String>;
    fn active_doctrine_rewards<'a>(&self, w: &'a World, owner: CountryId) -> Vec<&'a DoctrineReward>;
    fn leader_group(&self, w: &World, c: u16) -> &'static str;
    fn selected_targeted_decision_ids(&self, w: &World, owner: CountryId) -> Result<Vec<(String, String)>, String>;
    // Trade / Production / Logistics / Convoys / Trains / Missiles
    fn free_convoys(&self, w: &World, owner: CountryId) -> i64;
    fn take_train_model_stock(&self, w: &mut World, owner: CountryId, model: u32, want: i64) -> Result<(i64, EquipmentLots), String>;
    fn put_train_stock(&self, w: &mut World, owner: CountryId, amount: i64, lots: EquipmentLots) -> Result<(), String>;
    fn add_train_stock(&self, w: &mut World, owner: CountryId, model: Option<u32>, amount: i64) -> Result<i64, String>;
    // Air / Aircraft Service / Naval
    fn hot_profile_named(&self, name: &'static str) -> Option<Box<dyn std::any::Any>>;
    fn prospective_hub_truck_sources_checked(
        &self,
        w: &World,
        owner: CountryId,
        province: u32,
        level: u8,
    ) -> Result<(), EconomyCommandError>;
    fn hot_profile_timed(&self, slot: SupplyHotSlot) -> Option<Box<dyn std::any::Any>>;
    fn hot_profile_count(&self, slot: SupplyHotSlot);
    fn master_build_allowed(&self, w: &World, country: aoww_types::CountryId, state: u32) -> bool;
    fn civil_war_between(&self, w: &World, a: u16, b: u16) -> Option<usize>;
    fn deliver_persistent_air_supply(&self, w: &mut World);
    fn reapply_air_supply_drops(&self, w: &mut World, hour: u32);
    fn reconcile_airport_fuel_buffers(&self, w: &mut World);
    fn deliver_sea_supply_to_hubs(&self, w: &mut World);
    fn deliver_sea_supply_projection(&self, w: &mut World, deliveries: &[(u16, u32, u32)]);
    fn funded_sea_supply(&self, w: &World, domestic: &supply::GroundSupplyPlan) -> (Vec<(u16, u32, u32)>, Vec<u32>);
    fn allied_port_allowances(&self, w: &World) -> BTreeMap<(u16, u32), u32>;
    /// Live blockade result for each (shipment owner, traversed zone).
    fn sea_supply_blockades(&self, w: &World, pairs: &[(u16, u16)]) -> Vec<bool>;
    fn sea_edge_allowed(&self, w: &World, owner: CountryId, a: u32, b: u32, army: bool) -> bool;
    fn division_supply_need(&self, w: &World, division: &Division, consumption: &[(u32, f32)], hour: u64) -> i32;
    fn army_ability_hour(&self, w: &World) -> u64;
    fn province_modifier_values(&self, w: &World, key: &str) -> Vec<(u32, f32)>;
    fn effective_local_supply<'w>(&self, w: &'w World) -> Cow<'w, [i32]>;
    fn border_war_participant_ids(&self, w: &World) -> std::collections::BTreeSet<u32>;
    fn border_war_dig_in_modifiers(&self, w: &World, division: u32) -> (f64, f64, f64);
    fn leader_stats(&self, w: &World, character: u32) -> Option<[u8; 4]>;
    fn unit_leader_skill_bonus_factor(&self, w: &World, ch: u32) -> f64;
    fn unit_leader_has_trait(&self, w: &World, ch: u32, name: &str) -> bool;
    fn army_hq_communications_snapshot(&self, w: &World, hour: u64) -> HashMap<u32, u32>;
    fn add_deployed_hq_modifiers(&self, w: &World, mods: &mut aoww_data::modifiers::CountryMods, d: &Division, keys: &[&str], hour: u64);
    fn intel_network_strength_in(&self, w: &World, owner: CountryId, target: u16, state: u16) -> f64;
    fn intel_network_state_modifier_value(&self, w: &World, actor: u16, state: usize, key: &str) -> Option<f64>;
    fn volunteer_belligerent(&self, w: &World, d: &Division) -> u16;
    fn army_ability_planning_speed_for_day(&self, w: &World, d: &Division, day: u32) -> f32;
    fn ability_values_by_division(&self, w: &World, keys: &[&str], hour: u64) -> BTreeMap<u32, Vec<f32>>;
    fn naval_plan_target_planning_bonus(&self, w: &World, division: &Division) -> Option<f64>;
    fn advance_plan_planned_divisions(&self, w: &World) -> HashSet<u32>;
    fn battle_engaged_provinces(&self, w: &World) -> HashSet<u32>;
    fn refresh_nuclear_supply(&self, w: &mut World);
    fn funded_sea_supply_routes(&self, w: &World) -> Vec<(CountryId, u32, u32, u32, u64, u32)>;
    fn supply_edge_capacity100(&self, w: &World, a: u32, b: u32) -> u32;
    fn airport_fuel_reach(&self, w: &World) -> Vec<bool>;
    fn state_scope_modifier_value(&self, w: &World, owner: CountryId, state: usize, key: &str) -> Option<f64>;
    fn note_reward_failure(&self, w: &mut World, country: CountryId, msg: &str);
    fn country_intel_modifier(&self, w: &World, country: CountryId, key: &str) -> Option<f64>;
    fn add_direct_state_recruitment(&self, w: &mut World, state: usize, delta: f64) -> Result<(), String>;
    fn try_refresh_ground_supply_at(&self, w: &mut World, hour: u64) -> Result<(), String>;
    fn complete_project(&self, w: &mut World, owner: CountryId, p: aoww_country::ai::Project) -> bool;
    fn state_building_slots(&self, w: &World, state: usize) -> i32;
    fn state_used_slots(&self, w: &World, state: usize) -> i32;
    fn direct_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn build_allocation(&self, w: &World, owner: CountryId, civ: i64) -> Vec<i64>;
    fn construction_free_factories(&self, w: &World, owner: CountryId, civ: i64) -> i64;
    fn queueable_levels(&self, w: &World, owner: CountryId, state: u32, province: u32, kind: aoww_country::ai::BuildingKind) -> i32;
    fn refresh_country_mods_of(&self, w: &mut World, country: CountryId);
    fn trigger_allowed(&self, w: &World, script: &Script, country: CountryId) -> Option<bool>;
    fn relation_license_modifier(&self, w: &World, licensee: CountryId, licensor: CountryId, key: &str) -> Option<f64>;
    fn validate_naval_production_design(
        &self,
        w: &World,
        owner: CountryId,
        hull: &str,
        variant: Option<&str>,
    ) -> Result<(), EconomyCommandError>;
    fn resolve_naval_license_version(
        &self,
        w: &World,
        source: CountryId,
        hull: &str,
        version: Option<u32>,
        name: Option<&str>,
    ) -> Result<Option<String>, EconomyCommandError>;
    fn mio_trigger(&self, w: &World, script: &Script, m: u32) -> Option<bool>;
    fn mio_effects(&self, w: &mut World, script: &Script, m: u32);
    fn research_allowed(&self, w: &World, country: CountryId, tech: u16) -> bool;
    fn matching_research_bonus_index(&self, w: &World, country: CountryId, tech: u16) -> Option<usize>;
    fn preview_research_days_with_mio(&self, w: &World, country: CountryId, tech: u16, mio: Option<u32>) -> Option<u32>;
    fn research_base_speed_bonus(&self, w: &World, country: CountryId, tech: u16) -> f32;
}

/// Model selection, service inventories and equipment transfers.
pub trait EconomyEquipmentHost: Sync {
    fn change_named_missile_stock(&self, w: &mut World, owner: CountryId, design: u32, amount: i64) -> Result<(), String>;
    fn missile_production_ready(&self, w: &World, owner: CountryId, id: u32) -> bool;
    fn aircraft_design_profiles_valid(&self, w: &World) -> bool;
    fn catalog_design_valid(&self, w: &World, owner: CountryId, d: &EquipmentDesign) -> bool;
    /// Resolve named models and stock totals only. Flight statistics are outside this interface.
    fn aircraft_inventory(&self, w: &World) -> Box<dyn ServiceModelSource>;
    fn commit_aircraft_service_with_crew(&self, w: &mut World, ledger: AircraftServiceLedger, return_removed: bool) -> Result<(), String>;
    fn change_named_aircraft_stock(&self, w: &mut World, owner: CountryId, id: u32, kind: EquipmentType, amount: i64)
    -> Result<(), String>;
    fn full_aircraft_batch_properties_valid(&self, w: &World) -> bool;
    fn prepare_aircraft_role(
        &self,
        w: &World,
        ledger: &mut AircraftServiceLedger,
        c: u16,
        r: ServiceRole,
        src: &dyn ServiceModelSource,
    ) -> Result<(), String>;
    fn apply_instant_naval_equipment_rewards(&self, w: &mut World, owner: CountryId) -> Result<(), String>;
    fn import_licensed_naval_design(
        &self,
        w: &mut World,
        buyer: CountryId,
        name: &str,
        design: &ResolvedDesign,
        snapshot: &NavalEquipmentSnapshot,
    ) -> Result<u32, EconomyCommandError>;
    fn frozen_naval_design_snapshot(
        &self,
        w: &World,
        source: u16,
        hull: &str,
        variant: Option<&str>,
    ) -> Result<(ResolvedDesign, NavalEquipmentSnapshot), String>;
    // Land / Units / MIO / Design Bonuses / Licenses / Intel
    fn country_sub_unit_modifiers(&self, w: &World, c: u16) -> HashMap<String, SubUnitModifier>;
    fn refresh_template_combat_of(&self, w: &mut World, c: u16);
    fn draw_families_in_order(
        &self,
        stock: &mut [i64; KINDS],
        captured: &mut [i64; KINDS],
        named: &mut EquipmentLots,
        foreign: &mut EquipmentLots,
        models: &BTreeMap<u32, String>,
        needs: &BTreeMap<String, i64>,
        foreign_ok: bool,
        order: &[u32],
    ) -> (i64, EquipmentLots);
    fn country_training_days(&self, w: &World, country: usize, template: &DivisionTemplate) -> u16;
    fn special_forces_change_allowed(&self, w: &World, owner: CountryId, sf: i64, other: i64) -> bool;
    fn anonymous_reliability_for(&self, w: &World, owner: Option<u16>, t: &DivisionTemplate, enabled: &HashSet<&str>) -> [f64; KINDS];
    fn division_physical_reliability(&self, w: &World, d: &Division, upkeep: f32) -> f32;
    fn division_physical_reliability_from<'w>(
        &self,
        w: &'w World,
        d: &Division,
        upkeep: f32,
        enabled: &HashSet<&str>,
        kinds: &BTreeMap<u32, usize>,
        held_and_anon: (&[i64; KINDS], &[f64; KINDS]),
        design_of: &dyn Fn(u32) -> Option<&'w EquipmentDesign>,
    ) -> f32;
    fn design_template_bonus_preview(
        &self,
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        base_xp: i32,
    ) -> Result<(i32, Option<u64>), EconomyCommandError>;
    fn consume_design_template_bonus(&self, w: &mut World, owner: CountryId, id: Option<u64>) -> Result<(), EconomyCommandError>;
    fn intel_cost_equipment_lots_valid(&self, w: &World, id: &str, lots: &EquipmentLots, amount: u32) -> bool;
}

/// Industrial capacity, trade inputs and delivery of completed production.
pub trait EconomyProductionHost: Sync {
    fn agency_factory_use(&self, w: &World, c: CountryId) -> i64;
    fn gie_host_factories(&self, w: &World) -> Vec<(i32, i32)>;
    fn intel_preparation_factory_use(&self, w: &World, owner: CountryId) -> i64;
    fn license_civs_paid(&self, w: &World, c: CountryId) -> i64;
    fn naval_resource_need(&self, w: &World) -> Vec<[i32; res::N]>;
    fn refresh_sea_shipments(&self, w: &mut World);
    fn reactor_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn controlled_factory_cap(&self, w: &World, state: usize) -> i32;
    fn controlled_resource_bonus(&self, w: &World, state: usize) -> f32;
    fn trade_opinion_milli(&self, w: &World, from: CountryId, to: CountryId) -> Option<i64>;
    fn trade_convoy_route(
        &self,
        w: &World,
        owner: CountryId,
        from: Vec<u32>,
        to: Vec<u32>,
    ) -> aoww_world::state::sea_route::TradeRouteCache;
    fn convoy_route_open(&self, w: &World, owner: CountryId, route: &SeaRoute, army: bool) -> bool;
    fn special_project_resource_demand(&self, w: &World, country: CountryId) -> [f64; res::N];
    fn factory_handovers(&self, w: &World) -> Vec<(u16, u16, f64, f64)>;
    fn trade_privilege(&self, w: &World, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)>;
    fn trade_terms(&self, w: &World) -> Box<dyn trade::TradeTermsQuery>;
    fn operative_trade_influence(&self, w: &World, owner: CountryId, target: u16) -> f64;
    fn diag(&self, msg: &str);
    fn naval_work_day_with_energy_coverages(&self, w: &mut World, dockyards: &[i32], coverages: &[f32]) -> Vec<(u32, i64)>;
    fn train_inventory_valid(&self, w: &World) -> bool;
    fn reconcile_unit_fuel_buffers(&self, w: &mut World);
    fn gie_host_dockyards(&self, w: &World) -> Vec<i32>;
    fn receive_service_production_batch_with_properties(
        &self,
        w: &mut World,
        deliveries: &[(u16, EquipmentType, u32, u32, i32)],
    ) -> Result<(), String>;
    fn add_produced_missiles(&self, w: &mut World, owner: CountryId, design: u32, made: u32);
    fn licensed_equipment_production_speed(&self, w: &World, owner: CountryId, id: u32) -> f64;
}

pub mod production_allocation;

pub mod fuel_reach;

pub mod recruitment;
