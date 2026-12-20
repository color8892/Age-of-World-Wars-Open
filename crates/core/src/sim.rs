//! Deterministic, data-parallel simulation core.
//!
//! Design rules that make every phase safe to run on any number of threads
//! while producing bit-identical results:
//! - A parallel phase reads a snapshot and writes only to the element it owns
//!   (province `p` writes slot `p`, a division writes itself); results that touch
//!   shared state are collected and applied afterwards in a fixed order.
//! - Cross-element sums use integers, which are associative, so the way the
//!   scheduler splits work does not change the result.
//! - Order-dependent steps (spawning, removal) run sequentially.
//!
//! Granularity and locality matter as much as parallelism: the many short
//! hourly phases run in contiguous batches on one thread
//! them, each thread keeps the same home range of divisions all day (so their
//! data stays in its cache), tiny phases run sequentially, and combat only
//! visits front-line provinces.
//!
//! Rule fidelity varies by system: some follow verified vanilla sources, others
//! remain prototype stand-ins. `docs/current-status.md` and the domain docs record
//! which rules are source-backed; do not assume a formula is native from code alone.

use crate::atomic_slices;
use crate::game_data::GameData;
use crate::map::{MapData, ProvKind};
use crate::save::{self, Bin, Header};
pub use battle_plan::LineKind;
pub use cryptology::{CipherAction, CipherProgress};
pub use doctrine_progress::DoctrineProgress;
#[allow(unused_imports)]
pub use non_aggression::NapBreakRefusal;
use rayon::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use aoww_country::{
    decisions::DecisionState,
    doctrines::DoctrineState,
    experience::ExperienceState,
    focus::FocusState,
    missions::MissionState,
    politics::PoliticsState,
    pools::{ConscriptionLaw, PoolState},
    research::{ResearchBonus, ResearchState},
    tech_sharing::TechSharingState,
};
pub use aoww_diplomacy::subjects::SubjectState;
pub use aoww_diplomacy::tension::{TensionCause, TensionEntry, WorldTensionState};
pub use aoww_economy::trade::{Trade, TradeState};
pub use aoww_types::{CountryId, NONE, ProvinceId, StateId, WeatherCondition};

#[path = "sim/world/types.rs"]
mod types;
pub use types::*;

pub use aoww_world::{Wars, next_generation};

mod root_helpers;
pub use root_helpers::{PhaseTimes, compute_weather};
use root_helpers::{is_armor_tech, terrain_mods};

pub mod acclimatization;
pub use aoww_world::event_from_state;

// World behavior is grouped by domain; shared types remain in this module.
#[path = "sim/world/command_error_intel.rs"]
mod command_error_intel;
#[path = "sim/world/world_ai.rs"]
pub(crate) mod world_ai;
#[path = "sim/world/world_army.rs"]
pub mod world_army;
#[path = "sim/world/world_autonomy.rs"]
pub mod world_autonomy;
pub(crate) use aoww_types::command_error;
pub use command_error::{CommandBatchOutcome, CommandError, RejectionKind};
pub(crate) use land_wrappers::unit_fuel_ratios;
#[path = "sim/world/world_commands.rs"]
pub mod world_commands;
#[path = "sim/world/world_country.rs"]
pub mod world_country;
#[path = "sim/world/world_day.rs"]
pub mod world_day;
#[path = "sim/world/world_decisions.rs"]
pub mod world_decisions;
#[path = "sim/world/world_hourly.rs"]
mod world_hourly;
#[path = "sim/world/world_hourly_prep.rs"]
mod world_hourly_prep;
#[path = "sim/world/world_initialization.rs"]
mod world_initialization;
pub use world_initialization::{new_world, new_world_with_forces};
#[path = "sim/world/world_intelligence.rs"]
pub mod world_intelligence;
#[path = "sim/world/world_map_state.rs"]
pub mod world_map_state;
#[path = "sim/world/world_recruitment.rs"]
pub(crate) mod world_recruitment;
#[path = "sim/world/world_technology.rs"]
pub mod world_technology;

pub use aoww_world::{Flow, FlowReach, SOURCE_CAPITAL, SOURCE_HUB, SOURCE_NAVAL};

/// The provinces a source's flow reaches, with the best flow for each:
/// breadth-first over provinces its controller holds, until the growing
/// drop uses the flow up (a few provinces). `reach` is a reused buffer.
#[cfg(feature = "test-support")]
fn spread_flow(st: &Static, supply_drop: &[i32], controller: &[aoww_types::CountryId], source: u32, seed: Flow, reach: &mut FlowReach) {
    hot_profile::count(hot_profile::Hot::Spread);
    aoww_world::spread_flow(st, supply_drop, controller, source, seed, reach);
}

pub use aoww_profile::hot_profile;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/hourly.rs"]
pub(crate) mod test_hourly;
#[cfg(feature = "test-support")]
#[path = "testkit/scenarios.rs"]
pub(crate) mod test_scenarios;
#[cfg(feature = "test-support")]
#[path = "testkit/steps.rs"]
pub(crate) mod test_steps;

#[allow(unused_imports)]
pub use air_operations::AirMissionBlock;
use land_wrappers::exercise_attrition;
use naval_air_wrappers::air_combat;
pub use naval_air_wrappers::air_defense;
pub use naval_air_wrappers::air_navy;
pub use naval_air_wrappers::air_operations;
use naval_air_wrappers::air_transport;
pub(crate) use politics_wrappers::branch_experience;
#[path = "sim/world/offsite_buildings.rs"]
pub(crate) mod offsite_buildings;
pub use naval_air_wrappers::transport_planes;
pub(crate) use offsite_buildings::{OFFSITE_CIV, OFFSITE_MIL, offsite_column};
pub use player_journal::{PLAYER_COMMAND_LIMIT, PlayerCommandJournal, PlayerCommandReceipt};
use politics_wrappers::opinion_amounts;
pub(crate) use politics_wrappers::opinion_modifiers;
pub use transport_planes::TransportSortie;
#[path = "sim/ai_host.rs"]
pub(crate) mod ai_host;
#[path = "sim/ai_wrappers.rs"]
mod ai_wrappers;
pub(crate) use ai_wrappers::ai_airborne;
#[cfg(feature = "test-support")]
#[path = "testkit/planners.rs"]
pub mod test_planners;
pub(crate) use ai_wrappers::ai_naval;
// air_war_score moved to naval_air_wrappers
pub use naval_air_wrappers::naval_invasion;
pub use naval_air_wrappers::paradrop;
mod province_attrition;
use land_wrappers::unit_doctrine_mastery;
pub(crate) use land_wrappers::zones;
use naval_air_wrappers::sea_access;
pub(super) use naval_air_wrappers::sea_supply;
pub use naval_invasion::{Landing, LandingClock, NavalInvasion, Sailing};
pub use paradrop::{AirInvasion, Lift, ParaDrop};
pub use zones::AirZoneMapping;
#[path = "sim/world/cmd_country.rs"]
mod cmd_country;
#[path = "sim/world/start.rs"]
mod start;
#[path = "sim/world/stress.rs"]
pub mod stress;
#[path = "sim/land/template_terrain.rs"]
mod template_terrain;
pub use land_wrappers::battle_plan;
use land_wrappers::theatres;
pub use research_eligibility::*;
#[path = "sim/world/cmd_army.rs"]
mod cmd_army;
#[path = "sim/world/cmd_economy.rs"]
pub mod cmd_economy;
#[path = "sim/intel_host.rs"]
mod intel_host;
mod intel_wrappers;
pub use intel_wrappers::{
    cryptology, intel_networks, intel_operation_effects, intel_preparation, intel_visibility, intelligence_coordination, operative_events,
    operative_lifecycle, operative_missions, operative_recruitment,
};
pub(crate) use intel_wrappers::{intel_sources, intelligence_coup};
#[path = "sim/economy_host.rs"]
mod economy_host;

pub const fn economy_rules() -> &'static dyn aoww_sim_economy::EconomyHost {
    &economy_host::CORE_ECONOMY_HOST
}

pub const fn naval_air_rules() -> &'static dyn aoww_sim_naval_air::NavalAirHost {
    &naval_air_host::CORE_NAVAL_AIR_HOST
}
mod economy_wrappers;
#[path = "sim/land_host.rs"]
mod land_host;

/// Simulation callbacks used by read-only query projections and command preflights.
pub const fn land_rules() -> &'static dyn aoww_sim_land::LandHost {
    &land_host::CORE_LAND_HOST
}
pub const fn intel_rules() -> &'static (dyn aoww_sim_intel::IntelHost + Sync) {
    &intel_host::CORE_INTEL_HOST
}
mod land_wrappers;
#[cfg(feature = "test-support")]
pub(crate) use economy_wrappers::license_ideology;
pub use economy_wrappers::{
    equipment_bonuses, equipment_conversion, equipment_designs, equipment_families, equipment_inventory, equipment_movement,
    equipment_readiness, equipment_refit, lend_lease, lend_lease_ai, lend_lease_missiles, license_imports, market, market_models,
};
pub(crate) use economy_wrappers::{
    equipment_combat, equipment_types, lend_lease_aircraft, lend_lease_experience, license_acceptance, market_ai,
};
#[path = "sim/aircraft_service_wrapper.rs"]
pub mod aircraft_service;
#[path = "sim/naval_air_host.rs"]
mod naval_air_host;
#[path = "sim/naval_air_host_helpers.rs"]
mod naval_air_host_helpers;
mod naval_air_wrappers;
pub(crate) use naval_air_wrappers::{aces, naval_search_runtime};
pub use naval_air_wrappers::{
    air_reinforcement, air_volunteers, air_wing_names, air_wing_sizes, carrier_platforms, carrier_sortie_modifiers, naval_admiral_skills,
    naval_admiral_traits, naval_physical_ports,
};
use naval_air_wrappers::{air_war_score, missile_sites};
#[path = "sim/politics_host.rs"]
mod politics_host;
mod politics_wrappers;
#[cfg(feature = "test-support")]
pub use politics_wrappers::targeted_runtime_step;
pub(crate) use politics_wrappers::{
    character_traits, faction_doctrine_sharing, idea_lifecycle, leader_role_expiry, leader_traits, leaders, occupation_threshold_schedule,
    occupation_world_runtime, player_journal, subject_levels, targeted_economy, tech_sharing, war_goal_origins,
};
pub use politics_wrappers::{
    country_collaboration, country_overview, decision_lifecycle, doctrine_progress, exile_air, faction_influence, faction_membership,
    faction_theaters, leader_sickness, occupation_rules, research_eligibility, special_forces, special_projects, targeted_decision_ai,
    targeted_decision_frontend, targeted_decisions, targeted_runtime_state, wargoals,
};
#[path = "sim/peace_wrapper.rs"]
pub mod peace;
#[path = "sim/land/template_layout.rs"]
mod template_layout;
#[path = "sim/land/template_support.rs"]
mod template_support;
pub use peace::{PeaceAction, PeaceBid, PeaceCostModifier, PeaceParticipant, PeacePending, PeaceRules, WarContribution};
use politics_wrappers::peace_contribution;
#[path = "sim/world/cmd_air_navy.rs"]
pub mod cmd_air_navy;
#[path = "sim/world/cmd_diplomacy.rs"]
mod cmd_diplomacy;
#[path = "sim/world/cmd_intelligence.rs"]
pub mod cmd_intelligence;
pub use economy_wrappers::logistics_runtime;
pub(crate) use economy_wrappers::production;
pub use economy_wrappers::resource_effects;
pub(crate) use land_wrappers::railway_guns;
pub use naval_air_wrappers::repair_ship_fuel;
#[path = "sim/supply_wrapper.rs"]
pub mod supply;
pub use economy_wrappers::trade;
pub use land_wrappers::unit_fuel;
pub use resource_effects::ResourceRight;
#[path = "sim/world/design_template_bonuses.rs"]
pub(crate) mod design_template_bonuses;
pub use economy_wrappers::energy;
mod military_spirit_cost {
    #[allow(unused_imports)]
    pub(crate) use super::land_wrappers::military_spirit_cost::*;
}
#[path = "sim/world/rules.rs"]
pub mod rules;

pub use land_wrappers::military_spirits;
pub use military_spirits::{MILITARY_SPIRIT_SLOTS, MilitarySpiritOption};

use land_wrappers::battle_capture;
use land_wrappers::support_companies;
pub use politics_wrappers::non_aggression;
use support_companies::settle_casualties;
pub(crate) mod advisor_traits;
#[cfg(feature = "test-support")]
#[path = "testkit/diplomacy.rs"]
pub(crate) mod diplomacy_test_support;

#[cfg(feature = "test-support")]
pub(crate) mod equipment_test_support {
    pub use super::combat::move_test_support::move_one_with_unit_fuel;
    pub use super::equipment_combat::{division_combat, named_division_combat};
    use super::{CountryId, Division, DivisionKind, World};

    pub fn refresh_template_combat_of(w: &mut World, country: CountryId) {
        super::world_country::refresh_template_combat_of(w, country.0);
    }

    pub fn new_division(w: &mut World, owner: CountryId, loc: u32, kind: DivisionKind, template: u8) -> Division {
        super::world_recruitment::new_division(w, owner, loc, kind, template)
    }
}

#[path = "sim/world/save_state.rs"]
pub mod save_state;
pub use naval_air_wrappers::aircraft_designs;
pub use politics_wrappers::branch_doctrine_mastery;
pub(crate) use politics_wrappers::civil_war;
pub use targeted_runtime_state::TargetedRuntimeInstance;
#[path = "sim/world/player_operations.rs"]
pub mod player_operations;
pub use civil_war::CivilWar;
#[path = "sim/world/attache.rs"]
pub mod attache;
pub use lend_lease::{LEND_LEASE_FUEL, LendLease, LendLeaseError, LendLeaseLine, LendLeaseShipment, lend_lease_kind};
pub use politics_wrappers::exile;
#[path = "sim/land/land_reinforcement.rs"]
mod land_reinforcement;
pub use economy_wrappers::licenses;
pub(crate) use politics_wrappers::relation_modifiers;
pub use politics_wrappers::relations;
#[cfg(feature = "test-support")]
mod starting_compliance;
pub(super) use war_goal_origins::WarGoalOrigin;

pub(crate) use naval_air_wrappers::air_hour_runtime;
#[path = "sim/world/air_support_cache.rs"]
mod air_support_cache;
pub(crate) mod hourly;
#[cfg(feature = "test-support")]
pub(crate) use naval_air_wrappers::naval_search_stats_cache;
pub(crate) use naval_air_wrappers::naval_spotting;
pub use naval_air_wrappers::nuclear;
pub use naval_air_wrappers::nuclear_strikes;
pub mod power_balance;
pub use intel_wrappers::raid_routes;
pub use intel_wrappers::raids;
pub use land_wrappers::supportive_scientists;

pub(crate) use aoww_data::army_ability_data;
pub use land_wrappers::army_abilities;
pub use naval_air_wrappers::air_recon;
pub use naval_air_wrappers::air_training;
pub use naval_air_wrappers::airport_fuel;
pub use naval_air_wrappers::carrier_aircraft;
pub use naval_air_wrappers::carrier_battle;
// carrier_platforms moved to naval_air_wrappers
pub use naval_air_wrappers::carrier_recovery;

// missile_sites moved to naval_air_wrappers
pub use naval_air_wrappers::missiles;
pub use naval_air_wrappers::missiles_strikes;

pub use army_abilities::ArmyAbilityScope;
pub(crate) use land_wrappers::template_locks;
pub use naval_air_wrappers::naval_air_recon;
pub(crate) use naval_air_wrappers::port_strike;
pub(crate) use naval_air_wrappers::training_missions;

pub mod captured_army_leaders;
#[cfg(any(test, feature = "test-support"))]
#[path = "sim/naval/carrier_raid_test_fixture.rs"]
pub(crate) mod carrier_raid_test_fixture;
mod combat_intel;
pub mod data_configuration;

#[cfg(any(test, feature = "test-support"))]
pub(crate) use naval_air_wrappers::kamikaze;

pub use intel_wrappers::raid_origins;
use intel_wrappers::raid_returns;
pub use market::{EquipmentSubsidy, MarketError, MarketOffer, PurchaseContract, market_kinds, market_model_kind};
use politics_wrappers::peace_equipment;
// aces moved to naval_air_wrappers
pub use aces::{Ace, AceBonus};
pub use border_war::{BorderWar, BorderWarEnd, BorderWarSide, BorderWarTraitCatalog};
pub use economy_wrappers::catalog_buildings;
pub use economy_wrappers::mio;
pub use exile::{EquipExileError, EscapingDivision, GeneratedLeader, ReinstateExileError};
use land_wrappers::armor_allocation;
pub(crate) use land_wrappers::border_war;
pub use licenses::{
    LicenseAccess, LicenseCatalog, LicenseImportSnapshot, LicenseRequest, LicenseSource, LicensedDerivative, NamedProductionLicense,
    PreparedProductionLicense, ProductionLicense, ProductionLicensingState,
};
pub use mio::{MioEquipmentBonus, MioInstance, MioProduction, MioResearchWork, ResearchTeamChange};
pub use targeted_decision_ai::TargetedAiWeight;
pub use targeted_decision_frontend::{TargetedFeedback, TargetedOffer};
pub use targeted_decisions::TargetedMissionError;
pub use tech_sharing::{TechSharingData, TechSharingGroup};
pub mod direct_state_modifiers;
pub(crate) mod elections;
pub(crate) use land_wrappers::land_tactics;
pub mod national_politics;
pub use politics_wrappers::occupation;
#[path = "sim/world/occupation_threshold_refresh.rs"]
mod occupation_threshold_refresh;
#[path = "sim/world/scripted_army.rs"]
pub(crate) mod scripted_army;
#[path = "sim/world/state_recruitment.rs"]
pub mod state_recruitment;
pub use state_recruitment::StateRecruitmentReport;
// air_volunteers moved to naval_air_wrappers
pub use land_wrappers::army_hq;
pub(crate) use land_wrappers::combat;
pub(crate) use naval_air_wrappers::airborne_flight;
pub(crate) use naval_air_wrappers::bombing_budget;
#[path = "sim/world/cosmetic_tags.rs"]
pub mod cosmetic_tags;
pub use economy_wrappers::hub_trucks;
pub(crate) use land_wrappers::land_reserves;
pub use naval_air_wrappers::naval_condition;
pub(crate) use naval_air_wrappers::naval_mines;
pub(crate) use naval_air_wrappers::naval_navigation;
pub use naval_air_wrappers::naval_support;
mod resistance_rules;
pub(crate) use economy_wrappers::supply_fairness;
pub use naval_air_wrappers::sam_defence;
#[path = "sim/world/timed_leader_traits.rs"]
pub(crate) mod timed_leader_traits;
pub(crate) use economy_wrappers::truck_wear;
pub mod value_flags;
pub use land_wrappers::volunteers;
pub use truck_wear::HubTruckWearReport;

use combat::*;
pub use intelligence_coordination::{IntelligenceCoordination, IntelligenceCountrySettings, SpymasterAppointment};
use land_wrappers::land_anti_air;
pub(crate) use land_wrappers::train_inventory;
pub use land_wrappers::unit_medals;
use naval_air_wrappers::navy_leader_recruit;

/// Overrides `Defines::ai_attack_min_ratio` (per mille; 0 = always attack), e.g. for evaluation runs.
pub fn set_ai_attack_ratio(w: &mut World, ratio: i32) {
    // `make_mut` copies the shared static data when needed; `get_mut` would silently do nothing.
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).defines).ai_attack_min_ratio = ratio;
}

/// As `set_ai_legacy`, with the rules (`ai_rules` bits) switched off for each country.
pub fn set_ai_legacy_rules(w: &mut World, countries: &[(u16, u8)]) {
    // Benchmarks frequently start with a shared map and static rules.
    // The selected override belongs to this run only.
    let st = std::sync::Arc::make_mut(&mut w.st);
    st.ai_legacy.fill(0);
    for &(c, rules) in countries {
        if let Some(slot) = st.ai_legacy.get_mut(c as usize) {
            *slot |= rules;
        }
    }
}

/// Runs the listed countries' AI without the rules added on 2026-10-01 (see `docs/ai.md#ai-inventory`),
/// for head-to-head evaluation. Not saved: a loaded game starts with every country on the current AI.
#[cfg(any(test, feature = "test-support"))]
pub fn set_ai_legacy(w: &mut World, countries: &[u16]) {
    set_ai_legacy_rules(w, &countries.iter().map(|&c| (c, ai_rules::ALL)).collect::<Vec<_>>());
}

pub use aoww_types::ai_rules;

/// Turns the AI's extra construction (`Defines::ai_build_defences`) on or off, e.g. for evaluation runs.
pub fn set_ai_build_defences(w: &mut World, on: bool) {
    // `make_mut` copies the shared static data when needed; `get_mut` would silently do nothing.
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).defines).ai_build_defences = on;
}

pub use decision_lifecycle::MissionCompletionError;

#[cfg(all(feature = "real-data-tests", any(test, feature = "test-support")))]
#[path = "sim/naval/sea_refuel_fixture.rs"]
pub mod sea_refuel_fixture;

pub use naval_air_wrappers::sea_refuel;
pub use sea_refuel::{SeaRefuelPanel, SeaRefuelPort, SeaRefuelQuote, SeaRefuelVoyage};

// naval_admiral_skills moved to naval_air_wrappers
pub use naval_admiral_skills::NavalAdmiralSkillModifiers;
pub use naval_air_wrappers::naval_organization;
pub use naval_air_wrappers::naval_ships;
// naval_admiral_traits moved to naval_air_wrappers
pub use carrier_sortie_modifiers::CarrierSortieModifiers;
use land_wrappers::light_tank_recon;
pub use naval_admiral_traits::NavalAdmiralTraitModifiers;
pub(crate) use naval_air_wrappers::naval_assessment;
pub use naval_air_wrappers::naval_construction;
pub use naval_air_wrappers::naval_engagement_policy;
pub use naval_air_wrappers::naval_hold;
pub use naval_organization::NavalParentFleet;
// naval_physical_ports moved to naval_air_wrappers
pub use naval_air_wrappers::naval_refit_voyages;
pub use naval_air_wrappers::naval_repair_return;
pub use naval_air_wrappers::naval_shore;
pub use naval_air_wrappers::naval_transfer_commands;
pub use naval_air_wrappers::naval_transfer_voyages;
pub(crate) use naval_air_wrappers::navy_character_traits;
pub(crate) use naval_air_wrappers::navy_leader_progress;

#[path = "sim/world/generated_navy_leaders.rs"]
pub(crate) mod generated_navy_leaders;
pub(crate) use naval_air_wrappers::navy_role_grants;
pub(crate) use naval_air_wrappers::navy_role_removals;

#[path = "sim/world/initial_carrier_aircraft.rs"]
mod initial_carrier_aircraft;
#[path = "sim/world/initial_carrier_models.rs"]
mod initial_carrier_models;

pub use air_reinforcement::AIR_REINFORCEMENT_RULES;
// air_wing_sizes moved to naval_air_wrappers

// air_wing_reorg_progress moved to naval_air_wrappers
pub use naval_air_wrappers::air_wing_reorganization;

#[cfg(any(test, feature = "test-support"))]
#[path = "sim/intel/intel_operation_fixture.rs"]
pub(crate) mod intel_operation_fixture;

pub use aoww_commands::*;

pub use division_template::*;
pub use land_wrappers::division_template;

pub use equipment_types::*;

pub use aoww_world::World;
pub use aoww_world::world_domain_state::*;
pub use aoww_world::world_runtime_state::*;

#[path = "sim/world/world_static.rs"]
mod world_static;
pub use world_static::*;

// world_domain_state and world_runtime_state moved to aoww-world

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/fleet_fuel.rs"]
pub mod test_fleet_fuel;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/carrier.rs"]
pub mod test_carrier;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/fleet.rs"]
pub mod test_fleet;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/raid.rs"]
pub mod test_raid;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/observation.rs"]
pub mod test_observation;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/deck.rs"]
pub mod test_deck;

#[cfg(feature = "test-support")]
#[path = "testkit/spotting.rs"]
pub mod test_spotting;

#[cfg(any(test, feature = "test-support"))]
#[path = "testkit/regional.rs"]
pub mod test_regional;

/// Rule callbacks for read-only political projections.
pub const fn politics_rules() -> &'static (dyn aoww_sim_politics::PoliticsHost + Sync) {
    &politics_host::CORE_POLITICS_HOST
}

#[cfg(feature = "test-support")]
#[path = "testkit/sim_runtime.rs"]
pub mod test_runtime;
