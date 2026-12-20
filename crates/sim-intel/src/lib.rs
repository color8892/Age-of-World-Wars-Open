//! Intelligence, cryptology, networks, operations, and operative lifecycle simulation.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop, clippy::inconsistent_digit_grouping, clippy::too_many_arguments, clippy::type_complexity)]

use aoww_logistics::lots::EquipmentLots;
use aoww_script::Script;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::{AirMission, AirWing, AirWingType, CovertSourcePhase};
use std::borrow::Cow;

mod command_error;
pub use command_error::intel_refusal;
pub mod agency;
pub mod command_power;
pub mod cryptology;
pub mod intel_networks;
pub mod intel_operation_effects;
pub mod intel_preparation;
pub mod intel_sources;
pub mod intel_visibility;
pub mod intelligence_coordination;
pub mod intelligence_coup;
pub mod operative_events;
pub mod operative_lifecycle;
pub mod operative_missions;
pub mod operative_recruitment;
pub mod raid_origins;
pub mod raid_returns;
pub mod raid_routes;
pub mod raids;
pub mod world_view;

use operative_events::OperativeHookFrame;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntelCommandError {
    Forbidden(Cow<'static, str>),
    Insufficient(Cow<'static, str>),
    Conflict(Cow<'static, str>),
    Invalid(Cow<'static, str>),
    NotFound(Cow<'static, str>),
    Refusal(String),
}

impl IntelCommandError {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatedStrikePrep {
    pub owner: CountryId,
    pub operation: usize,
    pub target: u16,
    pub operatives: Vec<u8>,
    pub strategic_region: u16,
    pub wing: u32,
    pub mission: AirMission,
}

/// Cross-domain, script, modifier, air, naval, and economy hooks required by `aoww-sim-intel`.
pub trait IntelHost {
    fn cache_bypassed(&self) -> bool;

    // Script hooks
    fn script_trigger(&self, w: &World, script: &Script, country: CountryId) -> Option<bool>;
    fn trigger_with_country_from(&self, w: &World, script: &Script, country: CountryId, from: u16) -> Option<bool>;
    fn state_scope_trigger(&self, w: &World, script: &Script, from_country: CountryId, state: usize) -> Option<bool>;
    fn run_effects(&self, w: &mut World, script: &Script, country: CountryId);
    fn country_script_number(&self, w: &World, value: &aoww_script::ScriptValue, country: CountryId) -> Option<f64>;
    fn note_reward_failure(&self, w: &mut World, country: CountryId, reason: &str);
    fn enqueue_operative_hook_event(&self, w: &mut World, event: &aoww_script::ScriptValue, frame: &OperativeHookFrame) -> bool;
    fn operative_script_trigger(&self, w: &World, script: &Script, frame: &OperativeHookFrame) -> Option<bool>;
    fn run_operative_script_with_negative_status(&self, w: &mut World, script: &Script, frame: OperativeHookFrame, factor: f64);
    fn state_local_intel_modifier(&self, w: &World, holder: CountryId, state: usize) -> Option<f64>;
    fn state_local_intel_remove_trigger(&self, w: &World, holder: CountryId, state: usize, id: &str) -> Option<bool>;

    // Country / Economy / Occupation / Modifiers
    /// Free civilian factories the owner has left once intel preparation is paid, from the daily economy.
    fn free_civs_without_intel(&self, w: &World, owner: CountryId) -> i64;
    fn occupation_threshold_modifier(&self, w: &World, state: usize, key: &str) -> f32;
    fn direct_state_occupied_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn free_dynamic_country(&self, w: &World) -> Option<u16>;
    fn start_civil_war(&self, w: &mut World, parent: u16, block: &Script) -> Option<u16>;

    // Air / Naval / Equipment / Operations
    fn radar_state_center(&self, w: &World, s: usize) -> Option<(f64, f64)>;
    /// Air and naval checks of the physical wing for a covert naval air strike, in order.
    #[allow(clippy::too_many_arguments)]
    fn covert_strike_wing_error(
        &self,
        w: &World,
        owner: CountryId,
        target: u16,
        region: u16,
        wing: u32,
        order: AirMission,
        phase: CovertSourcePhase,
    ) -> Result<(), String>;
    /// Sorties the wing flies now, and the fuel per day they burn (`None` when the rate is unknown).
    fn covert_strike_sorties_and_fuel(&self, w: &World, wing: &AirWing) -> (u32, Option<f64>);
    fn consume_air_fuel_micro(&self, w: &mut World, wing: &AirWing, wanted: u64) -> u64;
    fn checked_operation_preparation(
        &self,
        w: &World,
        owner: CountryId,
        operation: usize,
        target: u16,
        slots: &[u8],
    ) -> Result<(), IntelCommandError>;
    fn draw_equipment_named(&self, w: &mut World, c: usize, kind: usize, want: i64, foreign_ok: bool) -> (i64, EquipmentLots);
    fn cargo_aircraft_batch_properties_valid(&self, w: &World, lots: &EquipmentLots, counts: &[i64; 5]) -> bool;
    fn draw_cargo_aircraft(&self, w: &mut World, owner: CountryId, p: usize, want: i64, selected: &EquipmentLots) -> (i64, EquipmentLots);
    fn receive_cargo_aircraft(
        &self,
        w: &mut World,
        owner: CountryId,
        counts: &[i64; 5],
        models: &EquipmentLots,
    ) -> ([i64; 5], EquipmentLots);
    /// One covert naval air strike in strategic region `zone`: a port strike on the region's states
    /// when `port`, else a naval strike.
    fn covert_air_strike(&self, w: &mut World, port: bool, zone: u16, owner: CountryId, attackers: i32);

    // Raid hooks
    fn diag(&self, msg: &str);
    fn is_air_base_of(&self, w: &World, state: usize, owner: CountryId) -> bool;
    fn sea_edge_allowed(&self, w: &World, owner: CountryId, from: u32, to: u32, check_canals: bool) -> bool;
    fn convoys_for_lend_lease(&self, w: &World, country: CountryId) -> f64;
    fn division_equipment_required(&self, w: &World, d: &aoww_world::types::Division) -> [i64; aoww_world::KINDS];
    fn reconcile_land_reserves(&self, w: &mut World);
    /// Resync aircraft service (ignoring its error, as the raid end always did), then named divisions.
    fn reconcile_aircraft_service_and_named_divisions(&self, w: &mut World);
    fn new_wing(&self, w: &mut World, owner: CountryId, state: u16, kind: AirWingType, count: u32) -> AirWing;
    fn reconcile_air_wing_pilots(&self, w: &mut World);
    fn reconcile_air_wing_names(&self, w: &mut World);
    fn synchronize_aircraft_service(&self, w: &mut World) -> Result<(), String>;
    fn aircraft_batch_property(&self, w: &World, wing: &AirWing, model: Option<u32>, key: &str) -> Option<f64>;
    /// Start province of a raid from an owned named ship whose class is in `starting_types`.
    fn raid_ship_origin(&self, w: &World, owner: CountryId, starting_types: &[String], ship: u64) -> Result<u32, String>;
    /// Whether the owner's carrier wing is embarked on `ship` and free to fly a raid from it.
    fn carrier_raid_wing_ready(&self, w: &World, owner: CountryId, wing: u32, ship: u64) -> bool;
    fn takeoff_raid_wing(&self, w: &mut World, owner: CountryId, wing: u32, origin: Option<u64>) -> Result<(), String>;
    fn land_raid_wing_from(
        &self,
        w: &mut World,
        owner: CountryId,
        wing: u32,
        province: u32,
        ship: Option<u64>,
        origin_ship: Option<u64>,
    ) -> Result<(), String>;
    fn missile_launch_distance(&self, w: &World, launcher: u32, target: u32) -> Option<f64>;
    fn missile_raid_unit_matches(
        &self,
        w: &World,
        actor: CountryId,
        def: &aoww_data::raids::RaidType,
        source: u32,
        unit: raids::RaidUnit,
        ship: Option<u64>,
    ) -> bool;
    fn missile_raid_profile(&self, w: &World, actor: CountryId, launcher: u32) -> Result<(f64, f64), String>;
    fn launch_raid_missiles(
        &self,
        w: &mut World,
        actor: CountryId,
        launcher: u32,
        def: &aoww_data::raids::RaidType,
    ) -> Result<aoww_world::state::missiles::MissileFlight, String>;
    fn reconcile_missile_launchers(&self, w: &mut World);
    fn missile_flight_valid(&self, w: &World, raid: &raids::ActiveRaid) -> bool;
    fn sam_intercept_volley(
        &self,
        w: &mut World,
        kind: u8,
        id: u64,
        actor: CountryId,
        target: u32,
        model: u32,
        amount: u32,
        hour: u64,
    ) -> Result<u32, String>;
    fn army_leader_visible(&self, w: &World, actor: CountryId, character: u32) -> Option<bool>;
    fn raid_state_trigger(&self, w: &World, script: &Script, ctx: raids::RaidContext, state: usize) -> Option<bool>;
    fn raid_trigger(&self, w: &World, script: &Script, ctx: raids::RaidContext) -> Option<bool>;
    fn raid_source_trigger(&self, w: &World, script: &Script, ctx: raids::RaidContext) -> Option<bool>;
    fn raid_chances(&self, w: &World, raid: &raids::ActiveRaid) -> Option<[f64; 3]>;
    fn apply_raid_outcome(&self, w: &mut World, output: &aoww_data::raids::RaidOutcome, ctx: raids::RaidContext);
}
