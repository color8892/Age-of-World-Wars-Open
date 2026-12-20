//! Static world data, core simulation state types, and `Saveable` encodings.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop, clippy::inconsistent_digit_grouping, clippy::too_many_arguments, clippy::type_complexity)]

pub mod air_zone_mapping;
pub mod aircraft_data;
pub mod border_war_traits;
pub mod core_owner_methods;
pub mod division_owner_methods;
pub mod equipment;
pub mod helpers;
pub mod id_hash;
pub mod inspection;
pub mod leader_sickness;
pub mod ledger;
pub mod occupation_runtime;
pub mod occupation_thresholds;
pub mod owner_methods;
pub mod sea_paths;
pub mod shared_reads;
pub mod state;
pub mod types;
pub mod variable_store;
pub mod wars;
pub mod world_domain_state;
pub mod world_runtime_state;
pub mod world_state;
pub mod world_static;

pub(crate) use types::serde_saveable;

pub use air_zone_mapping::{AirZoneMapping, ZoneMapping};
pub use border_war_traits::{BorderWarTerrainTrait, BorderWarTraitCatalog, BorderWarTraitDef};
pub use core_owner_methods::{AliveOwnerMethods, CapitalOwnerMethods, TerritoryOwnerMethods};
pub use division_owner_methods::DivisionOwnerMethods;
pub use helpers::{
    BASIC_KINDS, Bin, DISRUPTION_SCALE, FULL, Flow, FlowReach, HOURS_PER_DAY, HUB_MOTORIZATION_LEVELS, KINDS, NO_HOP, NONE, OFFSITE_CIV,
    OFFSITE_DOCK, OFFSITE_MIL, RAIL_LAND, RAIL_NAVAL, RAIL_NONE, RAILWAY_GUN_ATTACK_SCALE, RAILWAY_GUN_DEFENSE, RAILWAY_GUN_HARD_SHARE,
    RAILWAY_GUN_HP, RAILWAY_GUN_ORG, RAILWAY_GUN_PIERCING, RAILWAY_GUN_WIDTH, RAILWAY_SPILL_SCALE, REINFORCE_PER_DAY, SOURCE_CAPITAL,
    SOURCE_HUB, SOURCE_NAVAL, SUPER_HEAVY_RAILWAY_GUN_HP, TemplateCombatPlan, attack_score, built_naval_base_level, built_supply_hub_level,
    country_rule, date_of, day_of, event_from_state, is_ally, is_in_faction, is_puppet_of, master, military_hour, military_hour_of,
    naval_base_level, offsite_column, province_has_core, radar_range, railway_gun_profile, refinery_rubber_per_level, res, same_faction,
    same_faction_of, spread_flow, state_has_core, state_holder, state_of_province, state_population, subject_tier,
    supply_disruption_throughput_factor, supply_hub_level, template_combat_with_mods, template_combat_with_plan, template_of, vp_of,
};
pub use leader_sickness::LeaderSicknessRules;
pub use wars::{Wars, next_generation};
pub use world_domain_state::*;
pub use world_runtime_state::*;
pub use world_state::World;
pub use world_static::Static;
