//! Factions, wargoals, collaboration, tech sharing, and targeted decision simulation.
#![forbid(unsafe_code)]
#![allow(
    clippy::needless_range_loop,
    clippy::inconsistent_digit_grouping,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::missing_const_for_thread_local
)]

use crate::targeted_decision_candidates::TargetId;
use crate::targeted_decision_runtime::{TargetScope, TargetedFinishKind};
use aoww_country::ai::BuildingKind;
use aoww_data::special_projects::SpOutput;
use aoww_data::targeted_decision_data::TargetedDecisionRecord;
use aoww_diplomacy::tension::TensionCause;
use aoww_script::{Script, ScriptValue};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::army_abilities::{ActiveArmyAbility, ArmyAbilityScope};
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::state::generated_navy_leaders::GeneratedNavyLeader;
use aoww_world::state::peace::PeaceAction;
use aoww_world::state::special_projects::SpCtx;
use aoww_world::types::{AirWingType, leader_extra};
use std::any::Any;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

pub use PoliticsCommandError as CommandError;
pub use aoww_country::research::ResearchBonus;
pub use aoww_types::{NONE, TargetedMissionError};
pub use aoww_world::types::{Division, DivisionKind, NO_SLOT, ResourceSabotage, kit_from_basic, resistance_after_daily_change};
pub use aoww_world::{
    Bin, FULL, KINDS, NO_HOP, OFFSITE_CIV, OFFSITE_MIL, Static, date_of, day_of, is_ally, is_puppet_of, military_hour, province_has_core,
    res, same_faction, state_has_core, state_holder, state_of_province, state_population, subject_tier, template_of,
};

pub mod advisor_traits;
pub mod branch_doctrine_mastery;
pub mod branch_experience;
pub mod character_traits;
pub mod civil_war;
mod command_error;
pub mod country_collaboration;
pub mod country_overview;
pub mod decision_lifecycle;
pub mod doctrine_progress;
pub mod exile;
pub mod exile_air;
pub mod faction_doctrine_sharing;
pub mod faction_influence;
pub mod faction_membership;
pub mod faction_theaters;
pub mod idea_lifecycle;
pub mod leader_role_expiry;
pub mod leader_sickness;
pub mod leader_traits;
pub mod leaders;
pub mod non_aggression;
pub mod occupation;
pub mod occupation_rules;
pub mod occupation_threshold_schedule;
pub mod occupation_world_runtime;
pub mod opinion_amounts;
pub mod opinion_modifiers;
pub mod peace;
pub mod peace_contribution;
pub mod peace_equipment;
pub mod player_journal;
pub mod relation_modifiers;
pub mod relations;
pub mod research_eligibility;
pub mod special_forces;
pub mod special_projects;
pub mod subject_levels;
pub mod targeted_decision_ai;
pub mod targeted_decision_candidates;
pub mod targeted_decision_frontend;
pub mod targeted_decision_runtime;
pub mod targeted_decisions;
pub mod targeted_economy;
pub mod targeted_runtime_state;
pub mod targeted_runtime_step;
pub mod tech_sharing;
pub mod war_coalitions;
pub mod war_goal_origins;
pub mod wargoals;
pub mod world_view;

pub use targeted_decision_ai::TargetedAiWeight;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoliticsCommandError {
    Forbidden(Cow<'static, str>),
    Insufficient(Cow<'static, str>),
    Invalid(Cow<'static, str>),
}

impl std::fmt::Display for PoliticsCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Forbidden(reason) | Self::Insufficient(reason) | Self::Invalid(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for PoliticsCommandError {}

impl PoliticsCommandError {
    pub fn forbidden(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Forbidden(msg.into())
    }
    pub fn insufficient(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Insufficient(msg.into())
    }
    pub fn invalid(msg: impl Into<Cow<'static, str>>) -> Self {
        Self::Invalid(msg.into())
    }
}

/// Cross-domain, script, intel, naval, and profiling hooks required by `aoww-sim-politics`.
pub type SortieBatcher<'a> = Box<dyn FnMut(&aoww_world::types::AirWing, u32, u8) -> Result<Vec<(Option<u32>, u32)>, String> + 'a>;

pub trait PoliticsHost: PoliticsOccupationHost + PoliticsMilitaryHost {
    // Script / Triggers / Effects / Invocation
    fn script_trigger(&self, w: &World, script: &Script, country: CountryId) -> Option<bool>;
    fn trigger_with_country_from(&self, w: &World, script: &Script, country: CountryId, from: u16) -> Option<bool>;
    fn eval_modifier_triggers(&self, w: &World, modifier: &Script, root: u16) -> Option<bool>;
    fn run_effects(&self, w: &mut World, script: &Script, country: CountryId);
    fn fire_wargoal_expire_on_action(&self, w: &mut World, actor: u16, recipient: u16);
    fn note_reward_failure(&self, w: &mut World, country: CountryId, key: &str);
    fn character_country(&self, w: &World, ch: u32) -> u16;
    fn country_script_number(&self, w: &World, value: &ScriptValue, country: CountryId) -> Option<f64>;
    fn targeted_invocation_trigger(&self, w: &World, script: &Script, owner: CountryId, target: Option<TargetScope>) -> Option<bool>;
    fn with_targeted_invocation(
        &self,
        w: &mut World,
        owner: CountryId,
        target: Option<TargetScope>,
        run: &mut dyn FnMut(&mut World),
    ) -> Result<(), String>;
    // World / Country / Military / Intel / Naval
    fn refresh_country_mods_of(&self, w: &mut World, c: u16);
    fn refresh_template_combat_of(&self, w: &mut World, c: u16);
    fn navy_leader_level(&self, w: &World, character: u32) -> Option<u8>;
    fn navy_leader_stats(&self, w: &World, character: u32) -> Option<[u8; 4]>;
    fn supportive_tech_sharing(&self, w: &World, country: CountryId, tech: u16) -> f64;
    fn migrate_intelligence_coordination(&self, w: &mut World, old_leader: u16, new_leader: u16);
    fn reconcile_intelligence_coordination(&self, w: &mut World);
    fn revoke_intelligence_faction_departure(&self, w: &mut World, country: CountryId);
    fn unit_medal_available(&self, w: &World, country: CountryId, index: usize) -> bool;
    fn tick_unit_medals(&self, w: &mut World, engaged: &HashSet<u32>);
    fn unlocked_tactics(&self, w: &World, country: CountryId) -> Vec<String>;
    fn is_preferable_tactic(&self, tactic: &str) -> bool;
    fn operation_tokens_targeted_combat(&self, w: &World, actor: CountryId, enemy: u16) -> Result<(f32, f32, f32), String>;
    fn report_reward_failure(&self, msg: &str);
    fn battles(&self, w: &World) -> Vec<(u32, u32)>;
    fn release_captured_army_leader(&self, w: &mut World, character: u32) -> bool;
    fn add_timed_unit_leader_trait(&self, w: &mut World, character: u32, name: &str, days: u32, now: u64) -> bool;
    fn timed_unit_leader_trait_active(&self, w: &World, ch: u32, name: &str, hour: u64) -> bool;
    fn change_advisor_trait(&self, w: &mut World, ch: u32, slot: &str, name: &str, add: bool) -> bool;
    fn change_navy_leader_trait(&self, w: &mut World, ch: u32, name: &str, add: bool) -> bool;
    fn refresh_army_status_skill_bonuses(&self, w: &mut World);
    fn script_weight(&self, w: &World, script: &Script, country: CountryId) -> f64;
    fn set_grand_doctrine(&self, w: &mut World, owner: CountryId, grand: &str);
    fn eval_tech_allow(&self, w: &World, script: &Script, root: u16, country: CountryId) -> Option<bool>;
    fn activate_equipment_designs(&self, w: &mut World, country: CountryId);
    fn activate_pending_naval_history(&self, w: &mut World, country: CountryId);
    fn refresh_line_costs_of(&self, w: &mut World, country: CountryId);
    fn license_research_bonus(&self, w: &World, country: CountryId, tech: u16) -> f32;
    fn mio_can_research(&self, w: &World, country: CountryId, tech: u16, mio: u32) -> bool;
    fn mio_research_bonus(&self, w: &World, mio: u32) -> f32;
    fn division_at_sea(&self, w: &World, division: u32) -> bool;
    fn army_ability_strength(&self, w: &World, record: &ActiveArmyAbility, hour: u64) -> f32;
    fn army_ability_scope_divisions(&self, w: &World, owner: CountryId, scope: ArmyAbilityScope) -> Vec<u32>;
    fn deployed_hq_modifier(&self, w: &World, division: &Division, key: &str, hour: u64) -> f64;
    fn reconcile_naval_organization(&self, w: &mut World);
    fn reconcile_supportive_scientists(&self, w: &mut World);
    fn has_scientist_support(&self, w: &World, scientist: usize) -> bool;
    fn share_supportive_iteration(&self, w: &mut World, facility: u32, project: u16, gain: i64);
    fn supportive_completion_xp(&self, w: &World, facility: u32, project: u16) -> Vec<(usize, f64)>;
    fn special_project_country_speed(&self, w: &World, country: CountryId, project: u16) -> f64;
    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    /// Mark a superset of all states that can have nonzero geographic
    /// modifiers for these keys. Hosts without a sparse index scan them all.
    fn mark_geographic_sources(&self, _w: &World, _keys: &[&str], states: &mut [bool]) {
        states.fill(true);
    }
    fn sp_trigger(&self, w: &World, script: &Script, ctx: SpCtx) -> Option<bool>;
    fn sp_weight(&self, w: &World, script: &Script, ctx: SpCtx) -> f64;
    fn sp_apply_output(&self, w: &mut World, out: &SpOutput, ctx: SpCtx) -> Result<(), String>;
    fn supportive_project_speed(&self, w: &World, facility: u32, project: u16) -> f64;
    fn diag_msg(&self, msg: &str);
    fn fire_on_action(&self, w: &mut World, name: &str, root: CountryId, from: u16);
    fn reconcile_land_reserves(&self, w: &mut World);
    fn peace_cost_modifier_answer(
        &self,
        w: &World,
        defeated: u16,
        bidder: CountryId,
        state: u32,
        recipient: u16,
        action: PeaceAction,
        script: &Script,
    ) -> Option<bool>;
    fn autonomy_rank(&self, w: &World, tier: &str) -> Option<f64>;
    fn is_faction_leader(&self, w: &World, c: CountryId) -> bool;
    fn set_subject_autonomy(&self, w: &mut World, subject: CountryId, master: CountryId, state: &str, freedom: f64);
    fn volunteer_belligerent(&self, w: &World, d: &Division) -> u16;
    fn transfer_state_ending_wars(&self, w: &mut World, state: usize, to: CountryId, limited_pairs: Option<&[(u16, u16)]>);
    fn clear_air_hour_country(&self, w: &mut World, c: CountryId);
    fn reconcile_border_hour_units(&self, w: &mut World);
    fn retire_country_intelligence(&self, w: &mut World, c: CountryId);
    fn inherit_recruitment_country(&self, w: &mut World, from: CountryId, to: u16) -> Result<(), String>;
    fn reconcile_unit_fuel_buffers(&self, w: &mut World);
    fn volunteer_opinion_milli(&self, w: &World, from: CountryId, to: CountryId) -> i64;
    fn ai_accepts_licence(&self, w: &World, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> bool;
    fn freeze_license_source_equipment(
        &self,
        w: &World,
        seller: CountryId,
        source: &aoww_economy::equipment_market::LicenseSource,
    ) -> Option<String>;
    fn reply_named_production_license(&self, w: &mut World, seller: CountryId, request: u64, accept: bool) -> Result<(), String>;
    fn reply_license_access(&self, w: &mut World, seller: CountryId, request: u64, accept: bool) -> Result<(), String>;
    fn trigger_with_operation_countries(&self, w: &World, script: &Script, root: CountryId, target: u16) -> Option<bool>;
    fn declare_war_relation_with_origin(
        &self,
        w: &mut World,
        attacker: CountryId,
        defender: CountryId,
        origin: Option<crate::war_goal_origins::WarGoalOrigin>,
    );
    fn character_scope_trigger(&self, w: &World, script: &Script, root: CountryId, character: u32) -> Option<bool>;
    fn state_scope_trigger(&self, w: &World, script: &Script, root: CountryId, state: usize) -> Option<bool>;
    fn transfer_state(&self, w: &mut World, state: usize, to: CountryId);
    fn clear_dynamic_country_state(&self, w: &mut World, c: CountryId);
    // Targeted decision AI command dispatch, profiling, and test observation
    fn apply_take_targeted_decision(&self, w: &mut World, owner: CountryId, category: String, decision: String, target: TargetId);
    fn cache_bypassed(&self) -> bool;
    fn profile_scope(&self, name: &'static str) -> Option<Box<dyn Any>>;
    fn observe_targeted_callback(
        &self,
        _w: &World,
        _owner: CountryId,
        _target: TargetId,
        _record: &TargetedDecisionRecord,
        _kind: TargetedFinishKind,
    ) {
    }
}

/// State control, resistance, garrisons and the consequences of occupation.
pub trait PoliticsOccupationHost {
    fn trigger_with_isolated_countries(&self, w: &World, script: &Script, owner: CountryId, target: Option<u16>) -> Option<bool>;
    fn refresh_occupation_threshold_pair(
        &self,
        w: &mut World,
        state: Option<usize>,
        occupier: CountryId,
        occupied: u16,
        resistance_raw: i64,
        compliance_raw: i64,
    ) -> Result<(), String>;
    fn refresh_occupation_threshold_group(&self, w: &mut World, occupier: CountryId, occupied: u16) -> Result<(), String>;
    fn reconcile_state_recruitment(&self, w: &mut World) -> Result<(), String>;
    fn resists(&self, w: &World, state: usize, occupier: CountryId) -> bool;
    fn resistance_eligibility(&self, w: &World, state: usize, occupier: CountryId) -> Option<bool>;
    fn resistance_eligibility_for(&self, w: &World, state: usize, occupier: CountryId, occupied: u16) -> Option<bool>;
    fn reconcile_captured_army_leaders(&self, w: &mut World);
    fn direct_state_occupied_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn garrison_take_lots(&self, w: &mut World, c: CountryId, kind: usize, committed: i64, amount: i64);
    fn garrison_return_lots(&self, w: &mut World, c: CountryId, kind: usize, committed: i64, returned: i64);
    fn garrison_draw_template_equipment(&self, w: &mut World, c: CountryId, template: u8, kind: usize, want: i64) -> i64;
    fn refresh_infra_at(&self, w: &mut World, province: usize);
    fn damage_nuclear_building(&self, w: &mut World, state: usize, province: u32, kind: BuildingKind, requested: u32);
    fn state_resource_deposits(&self, w: &World, state: usize) -> [i32; res::N];
    fn hand_over_capitulation_spoils(
        &self,
        w: &mut World,
        c: CountryId,
        enemies: &[u16],
        taken: &[u32],
        winner: u16,
        keep: f64,
        escaped: &BTreeSet<u32>,
        abandoned: [i64; KINDS],
    );
    fn add_tension(&self, w: &mut World, delta: i32, cause: TensionCause, a: CountryId, b: u16);
}

/// Personnel, equipment and force transfers for political events and exile.
pub trait PoliticsMilitaryHost {
    fn air_deploy_count_check(&self, w: &World, count: u32) -> Result<(), CommandError>;
    fn player_operation_validate_deploy_air_wing(
        &self,
        w: &World,
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    ) -> Result<(), CommandError>;
    fn apply_deploy_air_wing(
        &self,
        w: &mut World,
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    ) -> Result<(), CommandError>;
    fn synchronize_aircraft_service(&self, w: &mut World) -> Result<(), String>;
    fn aircraft_wing_crew_batches(&self, w: &World, wing: u32) -> Result<Vec<(Option<u32>, u32, u32)>, CommandError>;
    fn is_air_base_of(&self, w: &World, state: usize, owner: CountryId) -> bool;
    fn refresh_air_wing_efficiency(&self, w: &mut World, id: u32);
    fn detach_from_plans(&self, w: &mut World, owner: CountryId, ids: &[u32]);
    fn transfer_equipment_named_to_stock(
        &self,
        w: &mut World,
        from: CountryId,
        to: CountryId,
        kind: usize,
        want: i64,
        foreign_ok: bool,
    ) -> i64;
    fn lose_division_equipment_reconciled(
        &self,
        w: &mut World,
        id: u32,
        kind: usize,
        count: i64,
        model: Option<u32>,
    ) -> Result<i64, String>;
    fn reconcile_equipment_deficits(&self, w: &mut World);
    fn reconcile_named_divisions(&self, w: &mut World);
    fn division_equipment_missing(&self, w: &World, d: &Division) -> [i64; KINDS];
    fn division_equipment_required(&self, w: &World, d: &Division) -> [i64; KINDS];
    fn division_equipment_held(&self, w: &World, d: &Division) -> [i64; KINDS];
    fn push_generated_navy_character(&self, w: &mut World, record: &GeneratedNavyLeader) -> u32;
    fn generated_navy_leaders_valid(&self, w: &World) -> bool;
    fn state_generated_navy_leaders(&self, w: &mut World, b: &mut Bin);
    fn reconcile_air_hour_identities(&self, w: &mut World);
    fn move_service_wings_to(&self, w: &mut World, wings: &[u32], to: CountryId) -> [i64; 5];
    fn reconcile_carrier_air_wings(&self, w: &mut World);
    fn inherit_named_equipment_from(&self, w: &mut World, winner: CountryId, loser: CountryId);
    fn split_named_equipment_to(
        &self,
        w: &mut World,
        parent: CountryId,
        rebel: CountryId,
        share: f64,
        moved_stock: &[i64; KINDS],
        moved_captured: &[i64; KINDS],
    );
    fn lend_lease_convoys_at_sea(&self, w: &World, owner: CountryId) -> i64;
    fn raid_reserved_convoys(&self, w: &World, owner: CountryId) -> i64;
    fn move_named_fleet_to(&self, w: &mut World, engine: u32, to: CountryId);
    fn move_named_navy_to(&self, w: &mut World, from: CountryId, to: CountryId);
    fn split_named_navy_to(&self, w: &mut World, from: CountryId, to: CountryId, ratio: f64) -> u32;
    fn inherit_sea_refuel_country(&self, w: &mut World, from: CountryId, to: CountryId);
    fn reconcile_sea_refuel_stock_loss(&self, w: &mut World, owner: CountryId, reason: &str);
    fn split_recruitment_claims(&self, w: &mut World, parent: CountryId, revolter: CountryId, size: f64);
    fn prepare_civil_aircraft(&self, w: &mut World, country: CountryId) -> Result<(), String>;
    fn split_civil_aircraft_reserves(&self, w: &mut World, from: CountryId, to: CountryId, reserve: [u32; 5]) -> Result<(), String>;
    fn transfer_train_stock(&self, w: &mut World, from: CountryId, to: CountryId, amount: i64) -> Result<i64, String>;
    fn set_state_core(&self, w: &mut World, state: usize, country: CountryId, core: bool);
    fn train_inventory_valid(&self, w: &World) -> bool;
    fn unit_mastery_rule<'a>(&self, w: &'a World, owner: CountryId, track: &str) -> Option<&'a aoww_data::doctrines::MasteryRule>;
    fn unit_mastery_contribution_scale(&self) -> f64;
    fn gain_unit_mastery_contributions_with_theater_recipients(
        &self,
        w: &mut World,
        contribution: BTreeMap<(u16, String), u64>,
        shares: BTreeMap<(u16, String), Vec<(u16, f64)>>,
    );
    fn air_hour_wing_combat_allowed(&self, w: &World, wing_id: u32) -> bool;
    fn air_hour_zone_allowed(&self, w: &World, zone: u16) -> bool;
    fn air_wing_combat_group_is_fighter_sweep_or_intercept(&self, w: &World, wing: &aoww_world::types::AirWing) -> Option<bool>;
    fn air_mission_sorties_and_efficiency_if_unblocked(&self, w: &World, wing: &aoww_world::types::AirWing) -> Option<(u32, u8)>;
    fn air_mission_blocked(&self, w: &World, wing: &aoww_world::types::AirWing) -> bool;
    /// `(model, planes)` of one wing's sortie. The returned function builds the aircraft
    /// model table on its first call and reuses it, as `w` cannot change while it lives.
    fn aircraft_sortie_batcher<'a>(&self, w: &'a World) -> SortieBatcher<'a>;
    fn aircraft_batch_mission_supported(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>) -> bool;
    fn first_reachable_air_province(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>, zone: u16) -> Option<usize>;
    fn aircraft_model_manpower_and_types(
        &self,
        w: &World,
        wing: &aoww_world::types::AirWing,
        model: Option<u32>,
    ) -> Option<(String, f64, BTreeSet<String>)>;
    fn naval_repair_transit_zone(&self, w: &World, ship_id: u64) -> Option<u16>;
    fn naval_ship_mastery_metadata(&self, w: &World, ship_id: u64) -> Option<(f64, BTreeSet<String>)>;
    fn naval_fleet_province(&self, w: &World, fleet: u64) -> Option<u32>;
    fn naval_transfer_position_province(&self, w: &World, ship_id: u64) -> Option<u32>;
}

pub mod country_reset;
pub mod elections;
pub mod national_politics;
pub mod value_flags;
