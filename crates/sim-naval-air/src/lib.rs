//! Naval, air, carrier, and amphibious/airborne simulation.
#![forbid(unsafe_code)]
#![allow(
    clippy::needless_range_loop,
    clippy::inconsistent_digit_grouping,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::missing_const_for_thread_local
)]

mod command_error;
use aoww_diplomacy::tension::TensionCause;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::shipments::MissileOriginLot;
use aoww_navy::naval_ship_runtime::ShipInstance;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::missiles::MissileLauncher;
use aoww_world::state::nuclear_strikes::NuclearStrike;
use aoww_world::state::raids::RaidUnit;
use aoww_world::types::{AirMission, AirWing, AirWingType, Division, Fleet, NavalMission};
use std::collections::BTreeSet;

use aoww_world::Flow;
pub use aoww_world::{Bin, date_of, state_holder};

pub mod aces;
pub mod air_combat;
pub mod air_defense;
pub mod air_hour_runtime;
pub mod air_navy;
pub mod air_operations;
pub mod air_recon;
pub mod air_reinforcement;
pub mod air_training;
pub mod air_transport;
pub mod air_volunteers;
pub mod air_war_score;
pub mod air_wing_names;
pub mod air_wing_reorg_progress;
pub mod air_wing_reorganization;
pub mod air_wing_sizes;
pub mod airborne_flight;
pub mod aircraft_designs;
pub mod aircraft_service;
pub mod airport_fuel;
pub mod bombing_budget;
pub mod carrier_aircraft;
pub mod carrier_battle;
pub mod carrier_platforms;
pub mod carrier_recovery;
pub mod carrier_sortie_modifiers;
pub mod civil_war_aircraft;
pub mod covert_strike;
pub mod hourly;
pub mod kamikaze;
pub mod maritime_search_memo;
pub mod missile_sites;
pub mod missiles;
pub mod missiles_strikes;
pub mod naval_admiral_skills;
pub mod naval_admiral_traits;
pub mod naval_air_recon;
pub mod naval_assessment;
pub mod naval_condition;
pub mod naval_construction;
pub mod naval_engagement_policy;
pub mod naval_hold;
pub mod naval_invasion;
pub mod naval_mines;
pub mod naval_navigation;
pub mod naval_organization;
pub mod naval_physical_ports;
pub mod naval_refit_voyages;
pub mod naval_repair_return;
pub mod naval_search_runtime;
pub mod naval_search_stats_cache;
pub mod naval_ships;
pub mod naval_shore;
pub mod naval_spotting;
pub mod naval_support;
pub mod naval_transfer_commands;
pub mod naval_transfer_voyages;
pub mod navy_character_traits;
pub mod navy_leader_progress;
pub mod navy_leader_recruit;
pub mod navy_role_grants;
pub mod navy_role_removals;
pub mod nuclear;
pub mod nuclear_strikes;
pub mod paradrop;
pub mod port_strike;
pub mod raid_carriers;
pub mod repair_ship_fuel;
pub mod sam_defence;
pub mod sea_access;
pub mod sea_refuel;
pub mod sea_supply;
pub mod training_missions;
pub mod transport_planes;
pub mod world_view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirNavalContributionKind {
    AirIcLoss,
    StrategicBombing,
    SunkShipManpower,
    SunkShipIc,
    SunkConvoy,
}

/// Cross-domain, script, politics, economy, and land hooks required by `aoww-sim-naval-air`.
pub trait NavalAirHost: Sync + NavalAirLogisticsHost + NavalAirDesignHost {
    fn credit_war_score(&self, w: &mut World, actor: u16, enemy: u16, kind: AirNavalContributionKind, amount: f64);
    fn record_bombing_war_score(&self, w: &mut World, actor: u16, enemy: u16, hp: f64);
    fn economy(&self, w: &World) -> Vec<(i64, i64, i64)>;
    fn faction_theaters_valid(&self, w: &World) -> bool;
    fn fire_on_action(&self, w: &mut World, name: &str, root: CountryId, from: u16);
    fn add_tension(&self, w: &mut World, delta: i32, cause: TensionCause, a: CountryId, b: u16);
    fn script_trigger(&self, w: &World, script: &aoww_script::Script, country: CountryId) -> Option<bool>;
    fn advisor_and_balance_modifiers(&self, w: &World, country: CountryId) -> (Vec<(String, f32)>, Vec<(String, f64)>);
    fn special_project_script_key_sums(&self, w: &World, country: CountryId, keys: &[String]) -> Vec<f64>;
    fn master_build_allowed(&self, w: &World, country: CountryId, state: u32) -> bool;
    fn catalog_building_limit(&self, w: &World, state: usize, province: u32, building: &str, base_cap: i32) -> i32;
    fn state_building_slot_free(&self, w: &World, state: usize) -> i32;
    fn railway_edge_level(&self, w: &World, a: u32, b: u32) -> u8;
    fn damage_railway_edge(&self, w: &mut World, a: u32, b: u32) -> bool;
    fn raid_launcher_busy(&self, w: &World, launcher: u32) -> bool;
    fn is_ally(&self, w: &World, a: CountryId, b: CountryId) -> bool;
    fn equipment_design_missile_info(&self, w: &World, owner: CountryId, model: u32) -> Option<(EquipmentType, String, bool, bool, bool)>;
    fn draw_missile_stock(&self, w: &mut World, owner: CountryId, design: u32, amount: u32) -> (u32, Vec<MissileOriginLot>);
    fn add_missile_stock_origins(&self, w: &mut World, owner: CountryId, design: u32, origins: Vec<MissileOriginLot>);
    fn merge_missile_origins(&self, dst: &mut Vec<MissileOriginLot>, src: Vec<MissileOriginLot>);
    fn draw_launcher_origins(&self, launcher: &mut MissileLauncher, amount: u32) -> Vec<MissileOriginLot>;
    fn missile_lots_valid(&self, lots: &[MissileOriginLot], owner: CountryId, count: u64, n_countries: usize) -> bool;
    fn remove_missile_origin_ancestor(&self, lots: &mut Vec<MissileOriginLot>, country: CountryId);
    fn cancel_raid(&self, w: &mut World, owner: CountryId, id: u32);
    fn diag(&self, msg: &str);
    fn design_type_unlocked(&self, w: &World, owner: CountryId, equipment: &str) -> bool;
    fn bounded_production_factories(&self, w: &World, owner: CountryId, factories: u32) -> u32;
    fn grant_and_start_missile_production(
        &self,
        w: &mut World,
        owner: CountryId,
        equipment: &str,
        factories: u32,
    ) -> Result<(u32, u32), String>;
    fn apply_nuclear_land_damage(&self, w: &mut World, strike: &NuclearStrike, provinces: &[u32], hour: u64) -> (i64, Vec<u32>);
    fn raid_damage_wing(&self, w: &mut World, actor: CountryId, wing: u32, count: u32);
    fn fire_state_on_action(&self, w: &mut World, name: &str, actor: CountryId, state: usize);
    fn refresh_infra(&self, w: &mut World);
    fn refresh_infra_at(&self, w: &mut World, province: usize);
    fn refresh_nuclear_supply(&self, w: &mut World);
    fn refresh_nuclear_supply_at(&self, w: &mut World, hour: u64);
    fn damage_state_building(&self, w: &mut World, state: usize, kind: u8, amount: u32);
    fn raid_building_level(&self, w: &World, province: u32, id: &str) -> u32;
    fn province_modifier_values(&self, w: &World, key: &str) -> Vec<(u32, f32)>;
    fn division_supply_need(&self, w: &World, division: &Division, consumption: &[(u32, f32)], hour: u64) -> i32;
    fn player_fleet_available(&self, w: &World, owner: CountryId, id: u32) -> Result<(), naval_hold::NavalHoldError>;
    fn raid_ship_busy(&self, w: &World, ship: u64) -> bool;
    fn same_faction(&self, w: &World, a: u16, b: u16) -> bool;
    fn cache_mode_bypassed(&self) -> bool;
    fn independent_modifier_reads(&self) -> bool {
        false
    }
    fn raid_wing_busy(&self, w: &World, wing: u32) -> bool;
    fn exile_air_valid(&self, w: &World) -> bool;
    fn hot_profile_named(&self, name: &'static str) -> Option<Box<dyn std::any::Any>>;
    fn accrue_branch_experience(&self, w: &mut World, owner: CountryId, air: bool, gain: f64);
    fn equipment_design_any<'a>(&self, w: &'a World, id: u32) -> Option<&'a EquipmentDesign>;
    fn equipment_design_creation_state_valid(&self, w: &World, owner: CountryId, d: &EquipmentDesign) -> bool;
    fn equipment_design_reward_bonus(&self, w: &World, owner: CountryId, d: &EquipmentDesign, key: &str) -> f64;
    fn equipment_model_stat(&self, w: &World, owner: CountryId, d: &EquipmentDesign, key: &str) -> Option<f64>;
    fn settle_exile_air_crew_change(
        &self,
        w: &mut World,
        wing: u32,
        batches: &[(Option<u32>, u32, u32)],
        return_removed: bool,
    ) -> Result<(), String>;
    fn award_lend_lease_use(&self, w: &mut World, owner: CountryId, kind: EquipmentType, amount: f64);
    fn award_named_lend_lease_use(&self, w: &mut World, sender: CountryId, kind: EquipmentType, amount: f64);
    fn anonymous_equipment_reward_stats(&self, w: &World, owner: CountryId, equipment: &str, categories: &[String]) -> [f64; 4];
    fn record_air_combat_intel(&self, w: &mut World, observer: u16, target: u16, planes: u32);
    fn trace_air_combat_settlement(&self, w: &World, owner: CountryId, msg: &dyn Fn() -> String);
    fn record_air_combat_bomber_loss(&self, w: &mut World, owner: CountryId, count: u32);
    fn coordinated_strikes_hour(&self, w: &mut World, hour: u64);
    fn record_air_support_probe(&self, w: &mut World, hour: u64);
    fn raid_unit_busy(&self, w: &World, unit: RaidUnit) -> bool;
    fn army_ability_hour(&self, w: &World) -> u64;
    fn detach_from_plans(&self, w: &mut World, owner: CountryId, divisions: &[u32]);
    fn reconcile_equipment_deficits(&self, w: &mut World);
    fn reconcile_named_divisions(&self, w: &mut World);
    fn division_equipment_held(&self, w: &World, division: &Division) -> Vec<i64>;
    fn lose_division_equipment_reconciled(&self, w: &mut World, division: u32, kind: usize, count: i64);
    fn exile_starting_wing_experience(&self, w: &World, owner: CountryId) -> u32;
    fn prepare_active_air_unit_mastery(&self, w: &World, hours: u32, unblocked: &[Option<(u32, u8)>]) -> Box<dyn std::any::Any + Send>;
    fn settle_air_unit_mastery(
        &self,
        w: &mut World,
        mastery: Box<dyn std::any::Any>,
        contacts: &air_operations::AirOwnerContacts,
        accepted_zones: &BTreeSet<u16>,
    );
    fn reconcile_lend_lease_origins(&self, w: &mut World);
    fn loss_hub_trucks(&self, w: &mut World, province: u32, losses: u32) -> u32;
    fn live_hub_trucks_at(&self, w: &World, province: u32) -> u32;
    fn spill_logistics_railway_damage(&self, w: &mut World, target: usize, victim: CountryId, day: u32, zone: usize, added: u64);
    fn take_train_stock(&self, w: &mut World, owner: CountryId, losses: i64);
    fn record_naval_combat_intel(
        &self,
        w: &mut World,
        raider: u16,
        target: u16,
        a: u32,
        b: u32,
        c: u32,
        d: u32,
        e: u32,
        trade: u32,
        transfer: u32,
    );
    fn prepare_navy_fuel_buffers(&self, w: &mut World, hour: u64);
    fn fleet_ref_fuel_ratio(&self, w: &World, fleet: &Fleet) -> u16;
    /// `fleet_ref_fuel_ratio` of each fleet, under one design fuel table for the whole batch.
    fn fleet_mission_fuel_ratios(&self, w: &World, fleets: &[Fleet]) -> Vec<u16>;
    fn record_naval_air_intel(&self, w: &mut World, observer: u16, target: u16, internal: u32, external: u32);
    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn settle_naval_ship_fuel_event(&self, w: &mut World, ships: &[u64], hour: u64, combat: bool);
    fn settle_naval_unit_mastery(&self, w: &mut World, exposure: &[(u64, u32, bool)], air: bool, zones: &BTreeSet<u16>);
    fn naval_mission_mastery_factor(&self, w: &World, mission: NavalMission) -> f64;
    fn prepare_active_naval_mission_mastery(&self, w: &World, hours: u32) -> Option<Box<dyn std::any::Any>>;
    fn prepare_naval_unit_mastery(&self, w: &World, exposure: &[(u64, u32, bool)], air: bool) -> Option<Box<dyn std::any::Any>>;
    fn settle_prepared_branch_unit_mastery(
        &self,
        w: &mut World,
        mastery: Box<dyn std::any::Any>,
        accepted: Option<&BTreeSet<u16>>,
        excluded: &BTreeSet<u16>,
    );
    fn division_amphibious_movement(&self, w: &World, division: &Division) -> f32;
    fn add_active_army_ability_modifiers(
        &self,
        w: &World,
        mods: &mut aoww_data::modifiers::CountryMods,
        division: &Division,
        keys: &[&str],
        hour: u64,
    );
    fn add_deployed_hq_modifiers(
        &self,
        w: &World,
        mods: &mut aoww_data::modifiers::CountryMods,
        division: &Division,
        keys: &[&str],
        hour: u64,
    );
    fn intel_network_state_modifier_value(&self, w: &World, target: CountryId, state: usize, key: &str) -> Option<f64>;
    fn state_scope_modifier_value(&self, w: &World, owner: CountryId, state: usize, key: &str) -> Option<f64>;
    fn unit_leader_has_trait(&self, w: &World, ch: u32, name: &str) -> bool;
    fn sea_trade_route(&self, w: &World, owner: CountryId, seller: CountryId) -> Option<aoww_logistics::shipments::SeaRoute>;
    fn deal_convoy_need(&self, w: &World, owner: CountryId, deal: &aoww_economy::trade::Trade) -> f32;
    fn add_branch_experience(&self, w: &mut World, country: CountryId, air: bool, amount: f64);
    fn log_diag(&self, msg: &str);
}

/// Fuel accounting, transport routes and supply for air and naval operations.
pub trait NavalAirLogisticsHost: Sync {
    fn fleet_detach_base_micro(&self, w: &World, fleet: &Fleet) -> u64;
    fn reconcile_unit_fuel_buffers(&self, w: &mut World);
    fn naval_base_provinces(&self, w: &World) -> Vec<u32>;
    fn fleet_fuel_distribution_snapshot(&self, w: &World, owner: CountryId) -> Vec<(u32, u64)>;
    fn redistribute_fleet_fuel(&self, w: &mut World, owner: CountryId, snapshot: &[(u32, u64)], target: Option<u32>);
    fn settle_naval_fuel_hour(&self, w: &mut World, fleet: &Fleet, hour: u64, moved: bool);
    fn naval_combat_fleets(&self, w: &World, hour: u64) -> std::collections::BTreeSet<u32>;
    fn naval_fleet_in_combat_hour(&self, w: &World, fleet: &Fleet, hour: u64) -> bool;
    fn naval_navigation_settle_fuel(&self, w: &mut World, hour: u64, moved_fleets: &BTreeSet<u32>);
    fn flies_from_host(&self, w: &World, owner: CountryId, host_country: CountryId) -> bool;
    fn supply_seeds(&self, w: &World) -> Vec<(u32, Flow)>;
    fn refresh_airport_ground_supply(&self, w: &mut World);
    fn covert_daily_fuel_request(&self, w: &World, wing: u32, normal: u64) -> u64;
    fn carrier_raid_airborne_count(&self, w: &World, wing: u32) -> u32;
    fn supply_fuel_ratio(&self, w: &World, province: usize) -> f64;
    fn fleet_base_fuel_hour(&self, w: &World, fleet: &Fleet) -> f64;
    fn lend_lease_convoys_at_sea(&self, w: &World, owner: CountryId) -> i64;
    fn lend_lease_convoys_in_zone(&self, w: &World, owner: CountryId, zone: Option<u16>) -> i64;
    fn sink_lend_lease_convoys(&self, w: &mut World, owner: CountryId, zone: Option<u16>, pool: &mut u64, remaining: &mut u64);
    fn raid_reserved_convoys(&self, w: &World, owner: CountryId) -> i64;
    fn raid_convoys_in_zone(&self, w: &World, owner: CountryId, zone: Option<u16>) -> Vec<(u32, u32)>;
    fn damage_raid_convoys(&self, w: &mut World, id: u32, loss: u32) -> bool;
    fn finish_sunk_raids(&self, w: &mut World, sunk: &[u32]);
    fn energy_naval_coverages(&self, w: &World) -> Vec<f32>;
    fn land_connected_cached(&self, w: &World, a: CountryId, b: u16) -> bool;
    fn sea_trade_ports(&self, w: &World, owner: CountryId) -> Vec<u32>;
    fn refresh_supply_demand(&self, w: &mut World);
    fn rail_capacity_land(&self, w: &mut World);
    fn domestic_supply_plan(&self, w: &World) -> sea_supply::SupplyPlanSnapshot;
    fn current_domestic_supply_plan(&self, w: &World) -> sea_supply::SupplyPlanSnapshot;
    fn naval_ship_base_fuel_hour(&self, w: &World, ship: &ShipInstance) -> f64;
    fn naval_ship_base_fuel_hour_memo(&self, w: &World, ship: &ShipInstance, stamp: &mut dyn std::any::Any) -> f64;
    fn fleet_fuel_ratio(&self, w: &World, fleet: u32) -> u16;
    fn fleet_fuel_ratio_memo(&self, w: &World, fleet: u32, stamp: &mut dyn std::any::Any) -> u16;
    fn pay_naval_fuel_activity(
        &self,
        w: &mut World,
        kind: u8,
        owner: CountryId,
        ship: u64,
        fleet: Option<u32>,
        hour: u64,
        base: f64,
        rate: f64,
    );
    fn unit_fuel_micro(&self, value: f64) -> u64;
}

/// Equipment designs, production licenses and manufacturer rewards.
pub trait NavalAirDesignHost: Sync {
    fn equipment_reward_snapshot(
        &self,
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        inherited: Option<&aoww_economy::equipment_rewards::EquipmentRewardSnapshot>,
        instant_only: bool,
    ) -> aoww_economy::equipment_rewards::EquipmentRewardSnapshot;
    fn country_equipment_design_xp(&self, w: &World, owner: CountryId, licensed_fee: f64, branch: u8) -> Result<i32, String>;
    fn design_template_bonus_preview(
        &self,
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        base_xp: i32,
    ) -> Result<(i32, Option<u64>), String>;
    fn consume_design_template_bonus(&self, w: &mut World, owner: CountryId, id: Option<u64>) -> Result<(), String>;
    fn licensed_naval_production_speed(&self, w: &World, owner: CountryId, design: u32) -> f64;
    fn has_licensed_naval_origin(&self, w: &World, owner: CountryId, design: u32) -> bool;
    fn licensed_mio_change_xp(&self, w: &World, owner: CountryId, parent: u32, naval: bool, mio: Option<u32>) -> i32;
    fn licensed_mio_is_buyer_bound(&self, w: &World, owner: CountryId, parent: u32, naval: bool) -> bool;
    fn licensed_naval_mio_snapshot<'a>(
        &self,
        w: &'a World,
        owner: CountryId,
        parent: u32,
    ) -> Option<&'a aoww_economy::naval_designs::NavalEquipmentSnapshot>;
    fn licensed_upgrade_xp_factor(&self, w: &World, owner: CountryId, parent: u32, naval: bool) -> f64;
    fn record_licensed_derivative_with_mio(
        &self,
        w: &mut World,
        owner: CountryId,
        id: u32,
        parent: u32,
        naval: bool,
        buyer_mio_bound: bool,
    ) -> bool;
    fn mio_manufacturer_callback(&self, w: &mut World, owner: CountryId, org: u16, assigned: bool);
    fn assigned_variant_mio(&self, w: &mut World, owner: CountryId, org: u16);
    fn mio_design_change_xp(&self, w: &World, mio: u32) -> i32;
    fn mio_model_equipment_bonus(
        &self,
        w: &World,
        mio: u32,
        equipment: &str,
        categories: &[String],
    ) -> std::collections::BTreeMap<String, f64>;
    fn mio_model_production(
        &self,
        w: &World,
        mio: u32,
        equipment: &str,
        categories: &[String],
        has_equipment_snapshot: bool,
    ) -> aoww_economy::mio::MioProduction;
    fn mio_task_room(&self, w: &World, mio: u32, reuse_org: bool) -> bool;
    fn mio_can_design_model(&self, w: &World, owner: CountryId, equipment: &str, categories: &[String], mio: u32) -> bool;
    fn mio_country(&self, w: &World, mio: u32) -> CountryId;
    fn resolve_history_mio(&self, w: &World, owner: CountryId, token: &str) -> Option<u32>;
    fn record_dlc_naval_recipe_constructed(&self) {}
    fn new_naval_design_stamp_memo(&self) -> Box<dyn std::any::Any>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavalCommandError {
    Invalid(String),
    Forbidden(String),
    Conflict(String),
    Insufficient(String),
    NotFound(String),
}

impl NavalCommandError {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::Invalid(msg.into())
    }
    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self::Forbidden(msg.into())
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::Conflict(msg.into())
    }
    pub fn insufficient(msg: impl Into<String>) -> Self {
        Self::Insufficient(msg.into())
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }
}

impl std::fmt::Display for NavalCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(m) | Self::Forbidden(m) | Self::Conflict(m) | Self::Insufficient(m) | Self::NotFound(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for NavalCommandError {}

pub use aoww_types::outcomes::AirMissionBlock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirMissionAssessment {
    pub blocked: Option<AirMissionBlock>,
    pub coverage: f64,
    pub weather: f64,
    pub night_fraction: f64,
    pub night_effect: f64,
    pub efficiency: u8,
    pub sorties: u32,
}
