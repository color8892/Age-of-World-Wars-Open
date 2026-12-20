//! Land warfare, division templates, armies, reserves, and unit fuel simulation.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop, clippy::inconsistent_digit_grouping, clippy::too_many_arguments, clippy::type_complexity)]

use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::Division;
use std::borrow::Cow;

pub use LandCommandError as CommandError;

pub mod acclimatization;
pub mod armor_allocation;
pub mod army_abilities;
pub mod army_hq;
pub mod batch_damage;
pub mod batch_roster;
pub mod battle_capture;
pub mod battle_plan;
pub mod border_war;
pub mod combat;
pub mod combat_phase;
mod command_error;
pub mod division_template;
pub mod exercise_attrition;
pub mod hourly_modifiers;
pub mod land_anti_air;
pub mod land_reserves;
pub mod land_tactics;
pub mod light_tank_recon;
pub mod military_spirit_cost;
pub mod military_spirits;
pub mod movement_phase;
pub mod railway_guns;
pub mod scripted_army;
pub mod support_companies;
pub mod supportive_scientists;
pub mod template_locks;
pub mod theatres;
pub mod train_inventory;
pub mod unit_doctrine_mastery;
pub mod unit_fuel;
pub mod unit_fuel_ratios;
pub mod unit_medals;
pub mod volunteers;
pub mod world_view;
pub mod zones;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LandCommandError {
    Forbidden(Cow<'static, str>),
    Insufficient(Cow<'static, str>),
    Conflict(Cow<'static, str>),
    Invalid(Cow<'static, str>),
    InvalidOwner(CountryId),
    NotFound(Cow<'static, str>),
    Refusal(String),
}

impl std::fmt::Display for LandCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(what) => write!(f, "{what} not found"),
            Self::Insufficient(what) => write!(f, "not enough {what}"),
            Self::InvalidOwner(country) => write!(f, "invalid country {}", country.raw()),
            Self::Forbidden(reason) | Self::Conflict(reason) | Self::Invalid(reason) => f.write_str(reason),
            Self::Refusal(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for LandCommandError {}

impl LandCommandError {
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
    pub fn refusal(msg: impl Into<String>) -> Self {
        Self::Refusal(msg.into())
    }
}

pub trait LandHost: Sync {
    fn diag(&self, msg: &str);
    fn division_equipment_missing(&self, w: &World, d: &Division) -> [i64; aoww_world::KINDS];
    fn reconcile_equipment_deficits(&self, w: &mut World);
    fn reconcile_named_divisions(&self, w: &mut World);
    fn trigger(&self, w: &World, script: &aoww_script::Script, owner: CountryId) -> Option<bool>;
    fn apply_delete_template(&self, w: &mut World, owner: CountryId, index: u8) -> Result<(), LandCommandError>;
    fn active_doctrine_rewards<'a>(&self, w: &'a World, owner: CountryId) -> Vec<&'a aoww_data::doctrines::DoctrineReward>;
    fn held_advisor_role(&self, w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String>;
    fn advisor_trait_changes(&self, w: &World, character: &str, role: u32) -> Result<Vec<(String, i64)>, String>;
    fn selected_targeted_instances<'a>(
        &self,
        w: &'a World,
        owner: CountryId,
    ) -> Result<Vec<&'a aoww_world::state::targeted_runtime_state::TargetedRuntimeInstance>, String>;
    fn revoke_idea(&self, w: &mut World, owner: CountryId, id: &str) -> bool;
    fn grant_idea(&self, w: &mut World, owner: CountryId, id: &str) -> bool;
    fn grant_leader_xp(&self, w: &mut World, character: u32, owner: CountryId, xp: i32);
    fn equipment_design_any<'a>(&self, w: &'a World, id: u32) -> Option<&'a aoww_economy::equipment_designs::EquipmentDesign>;
    fn scientist_country(&self, w: &World, scientist: usize) -> u16;
    fn scientist_facility(&self, w: &World, scientist: usize) -> Option<u32>;
    fn scientist_level(&self, w: &World, scientist: usize, spec: u8) -> u8;
    fn scientist_project_speed(&self, w: &World, scientist: usize, project: u16) -> f64;
    fn special_project_completed(&self, w: &World, country: CountryId, project: u16) -> bool;
    fn add_special_project_progress(&self, w: &mut World, country: CountryId, project: u16, gain: i64);
    fn is_in_faction(&self, w: &World, country: CountryId) -> bool;
    fn same_faction(&self, w: &World, a: CountryId, b: CountryId) -> bool;
    fn draw_eligible(
        &self,
        stock: &mut [i64; aoww_world::KINDS],
        captured: &mut [i64; aoww_world::KINDS],
        named: &mut aoww_logistics::lots::EquipmentLots,
        foreign: &mut aoww_logistics::lots::EquipmentLots,
        kinds: &std::collections::BTreeMap<u32, usize>,
        kind: usize,
        want: i64,
        foreign_ok: bool,
        order: &[u32],
        strict: bool,
        allowed: &std::collections::BTreeSet<u32>,
    ) -> (i64, aoww_logistics::lots::EquipmentLots);
    fn equipment_reward_reliability(&self, w: &World, owner: CountryId, model: &str) -> f64;
    fn equipment_batch_reliability(
        &self,
        w: &World,
        owner: CountryId,
        design: &aoww_economy::equipment_designs::EquipmentDesign,
        delta_ppm: i32,
    ) -> f64;
    fn named_equipment_kinds(&self, w: &World) -> std::collections::BTreeMap<u32, usize>;
    fn lose_division_equipment_reconciled(
        &self,
        w: &mut World,
        id: u32,
        kind: usize,
        count: i64,
        model: Option<u32>,
    ) -> Result<i64, String>;
    fn enabled_equipment<'a>(&self, w: &'a World, c: usize) -> std::collections::HashSet<&'a str>;
    fn division_equipment_held(&self, w: &World, d: &Division) -> [i64; aoww_world::KINDS];
    fn military_hour(&self, w: &World) -> u64;
    fn check_aircraft_service_invariants(&self, w: &World, ledger: &aoww_air_service::AircraftServiceLedger) -> Result<(), String>;
    fn service_role(&self, wing_type: aoww_world::types::AirWingType) -> Option<aoww_air_service::ServiceRole>;
    fn prepare_aircraft_role(
        &self,
        w: &World,
        ledger: &mut aoww_air_service::AircraftServiceLedger,
        owner: CountryId,
        role: aoww_air_service::ServiceRole,
    ) -> Result<(), String>;
    fn commit_aircraft_service_with_crew(
        &self,
        w: &mut World,
        ledger: aoww_air_service::AircraftServiceLedger,
        return_removed: bool,
    ) -> Result<(), String>;
    fn finish_physical_air_losses(&self, w: &mut World, by_wing: std::collections::BTreeMap<(u16, u32), Vec<(Option<u32>, u32)>>) -> bool;
    fn record_air_kill_score(&self, w: &mut World, victim: u16, ic: f64, shooters: &[(u16, f64)]);
    fn month_days(&self, day: u32) -> u32;
    fn mastery_track_grand<'a>(&self, w: &'a World, owner: CountryId, track: &str) -> Option<&'a aoww_data::doctrines::DoctrineNode>;
    fn unit_mastery_tracks(&self, w: &World, owner: CountryId, folders: &[&str]) -> Vec<String>;
    fn doctrine_mastery_gain_factor(&self, w: &World, owner: CountryId, track: &str) -> Option<f64>;
    fn add_doctrine_mastery(&self, w: &mut World, owner: CountryId, track: &str, amount: f64);
    fn share_attache_unit_mastery(&self, w: &mut World, host: u16, track: &str, previous: u32, current: u32);
    fn faction_theater_unit_mastery_recipient(&self, w: &World, owner: CountryId, province: u32) -> Option<(u16, f64)>;
    fn country_rule(&self, w: &World, country: CountryId, key: &str) -> Option<bool>;
    fn division_at_sea(&self, w: &World, id: u32) -> bool;
    fn division_in_airborne_transit(&self, w: &World, id: u32) -> bool;
    fn add_tension(&self, w: &mut World, delta: i32, cause: aoww_diplomacy::tension::TensionCause, from: CountryId, to: CountryId);
    fn settle_volunteer_return_equipment(&self, w: &mut World, d: &Division, ratio: f64);
    fn reconcile_unit_fuel_buffers(&self, w: &mut World);
    fn direct_state_capture_share(&self, w: &World, province: u32, winner: CountryId, base: f64) -> f64;
    fn design_type_unlocked(&self, w: &World, country: CountryId, equipment: &str) -> bool;
    fn design_missing_modules(
        &self,
        w: &World,
        country: CountryId,
        design: &aoww_economy::equipment_designs::EquipmentDesign,
    ) -> Vec<String>;
    fn design_missing_upgrades(
        &self,
        w: &World,
        country: CountryId,
        design: &aoww_economy::equipment_designs::EquipmentDesign,
    ) -> Vec<String>;
    fn grant_equipment_design_ok(
        &self,
        w: &mut World,
        country: CountryId,
        design: aoww_economy::equipment_designs::EquipmentDesign,
    ) -> Option<u32>;
    fn design_production_kind_ok(&self, w: &World, country: CountryId, id: u32) -> bool;
    fn assign_named_equipment(&self, w: &mut World, division: u32, strength: i32, lots: aoww_logistics::lots::EquipmentLots);
    fn army_leader_available(&self, w: &World, owner: CountryId, commander: u32) -> bool;
    fn unit_leader_has_trait(&self, w: &World, commander: u32, name: &str) -> bool;
    fn note_reward_failure(&self, w: &mut World, country: CountryId, key: &str);
    fn unit_leader_active_trait_names<'a>(&self, w: &'a World, commander: u32) -> std::collections::BTreeSet<&'a str>;
    fn character_scope_trigger(&self, w: &World, script: &aoww_script::Script, owner: CountryId, commander: u32) -> Option<bool>;
    fn character_country(&self, w: &World, commander: u32) -> CountryId;
    fn advance_air_invasion_preparation(&self, w: &mut World, hour: u64);
    fn leader_level(&self, w: &World, leader: u32) -> u8;
    fn leader_stats(&self, w: &World, leader: u32) -> Option<[u8; 4]>;
    fn new_division(&self, w: &mut World, owner: CountryId, province: u32, kind: aoww_world::types::DivisionKind, template: u8)
    -> Division;
    fn refresh_template_combat_of(&self, w: &mut World, owner: CountryId);
    fn state_of_province(&self, w: &World, province: u32) -> Option<usize>;
    fn direct_state_supply_need_factor(&self, w: &World, state: usize, owner: CountryId) -> f64;
    fn direct_enemy_supply_grant(&self, w: &World, d: &Division) -> i64;
    fn supply_need_with_province_modifier(&self, w: &World, d: &Division, province: &[(u32, f32)]) -> i32;
    fn army_hq_requisition_allowed(
        &self,
        w: &World,
        owner: CountryId,
        template: u8,
        kind: usize,
    ) -> (std::collections::BTreeSet<u32>, bool);
    fn draw_template_equipment(
        &self,
        w: &mut World,
        country: usize,
        template: u8,
        kind: usize,
        need: i64,
        reserve_only: bool,
    ) -> (i64, aoww_logistics::lots::EquipmentLots);
    fn template_equipment_available(&self, w: &World, country: usize, template: u8, kind: usize, reserve_only: bool) -> i64;
    fn division_equipment_required(&self, w: &World, d: &Division) -> [i64; aoww_world::KINDS];
    fn refund_equipment(
        &self,
        w: &mut World,
        country: usize,
        lots: &mut aoww_logistics::lots::EquipmentLots,
        held: &[i64; aoww_world::KINDS],
        excess: &[i64; aoww_world::KINDS],
    ) -> Result<(), String>;
    fn division_combat(&self, w: &World, d: &Division) -> Option<aoww_world::state::division_template::TemplateCombat>;
    fn equipment_live_division_ids_and_owners(&self, w: &World) -> Vec<(u32, u16)>;
    fn country_sub_unit_modifiers(
        &self,
        w: &World,
        country: CountryId,
    ) -> std::collections::HashMap<String, aoww_data::units_data::SubUnitModifier>;
    fn vp_of(&self, w: &World, province: usize) -> i32;
    fn transfer_state(&self, w: &mut World, state: usize, winner: CountryId);
    fn reconcile_lend_lease_origins(&self, w: &mut World);
    fn award_lend_lease_land_combat(&self, w: &mut World, exposure: &[(u16, [f64; aoww_world::KINDS])]);
    fn award_named_lend_lease_land_combat(&self, w: &mut World, exposure: &[(u16, u8, f64)]);
    fn player_managed(&self, w: &World, country: CountryId) -> bool;
    fn add_railway_gun_production_line(&self, w: &mut World, owner: CountryId);
    fn railway_gun_draft_available(
        &self,
        w: &World,
        country: usize,
        draft: &aoww_world::state::division_template::DivisionTemplate,
        slot: usize,
    ) -> bool;
    fn create_division_template(
        &self,
        w: &mut World,
        owner: CountryId,
        template: aoww_world::state::division_template::DivisionTemplate,
    ) -> Result<(), String>;
    fn recruit_division(&self, w: &mut World, owner: CountryId, template: u8, count: u16);
    fn is_port_of(&self, w: &World, province: usize, owner: CountryId) -> bool;
    fn naval_ship_in_chase(&self, w: &World, ship: u64) -> bool;
    fn naval_effective_ship_speed(&self, w: &World, ship: u64, from: u32) -> f64;
    fn naval_order_zone(&self, w: &World, f: &aoww_world::types::Fleet) -> Option<u16>;
    fn naval_refit_movement_intent(&self, w: &World, fleet_id: u32) -> bool;
    fn sea_edge_allowed(&self, w: &World, owner: CountryId, from: u32, to: u32, check_canals: bool) -> bool;
    fn resolve_naval_service_design_fuel(&self, w: &World, ship: &aoww_navy::naval_ship_runtime::ShipInstance) -> Option<f64>;
    fn reconcile_repair_ship_fuel(&self, w: &mut World);
    fn repair_ship_fuel_requests(&self, w: &mut World, reachable: &[bool]) -> Vec<(usize, u64)>;
    fn named_ship_physical_port(&self, w: &World, ship: u64) -> Option<u32>;
    fn fleet_task_force_physical_port(&self, w: &World, f: &aoww_world::types::Fleet) -> Option<u32>;
    fn naval_port_capacity(&self, w: &World, owner: CountryId, province: u32) -> u32;
    fn airport_fuel_reach(&self, w: &World) -> Vec<bool>;
    fn airport_fuel_national_available(&self, fuel: i64, carry: u32) -> u64;
    fn airport_fuel_debit_national(&self, w: &mut World, owner: usize, amount: u64) -> u64;
    fn equipment_reward_fuel_bonus(&self, w: &World, owner: CountryId, representative: &str) -> f64;
    fn equipment_model_fuel_consumption(
        &self,
        w: &World,
        owner: CountryId,
        design: &aoww_economy::equipment_designs::EquipmentDesign,
    ) -> f64;
    fn equipment_design_index<'a>(
        &self,
        w: &'a World,
    ) -> std::collections::HashMap<u32, &'a aoww_economy::equipment_designs::EquipmentDesign>;
    fn is_ally(&self, w: &World, a: CountryId, b: CountryId) -> bool;
    fn cache_mode_bypassed(&self) -> bool;
    fn hot_profile_unit_fuel(&self, kind: &'static str) -> Option<Box<dyn std::any::Any>>;
    /// False when the calling interpreter owns a shared temporary scope.
    fn independent_modifier_reads(&self) -> bool {
        false
    }
    fn country_intel_modifier(&self, w: &World, country: CountryId, key: &str) -> Option<f64>;
    fn air_hour_wing_combat_allowed(&self, w: &World, wing_id: u32) -> bool;
    fn air_cas_attack_allowed(&self, w: &World, wing_id: u32) -> bool;
    fn aircraft_wing_batches(&self, w: &World, wing: &aoww_world::types::AirWing) -> Vec<(Option<u32>, u32)>;
    fn aircraft_batch_mission_supported(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>) -> bool;
    fn aircraft_batch_sortie_planes(&self, w: &World, wing: &aoww_world::types::AirWing, count: u32) -> u32;
    fn air_batch_mission_completion(&self, w: &World, wing_id: u32, model: Option<u32>) -> f64;
    fn aircraft_batch_payload(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>, key: &str) -> f64;
    fn aircraft_sortie_stat_factor(&self, w: &World, wing: &aoww_world::types::AirWing) -> f64;
    fn aircraft_batch_reaches(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>, province: usize) -> bool;
    fn air_operations_is_night(&self, map: &aoww_data::map::MapData, province: usize, hour: u32) -> bool;
    fn air_hour_now(&self, w: &World) -> Option<u64>;
    fn aircraft_cas_night_effect(&self, w: &World, wing: &aoww_world::types::AirWing) -> f64;
    fn aircraft_origin_flight(&self, w: &World, wing_id: u32, batches: &[(Option<u32>, u32)]) -> (f64, Vec<(u16, f64)>);
    fn cas_sorties_at(
        &self,
        st: &aoww_world::Static,
        wings: &[aoww_world::types::AirWing],
        province: usize,
        owner: CountryId,
        hour: u32,
    ) -> f32;
}

pub mod front_assignment;

pub mod orders;
