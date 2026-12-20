//! Country AI construction, naval invasion, airborne operations, and joint tasking simulation.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop, clippy::too_many_arguments, clippy::type_complexity)]

pub mod ai_air;
pub mod ai_airborne;
pub mod ai_build;
pub mod ai_build_strategy;
pub mod ai_joint_operations;
pub mod ai_naval;
pub mod country_ai;
mod national;

use aoww_types::ai_rules::{BUILD as AI_RULES_BUILD, NAVAL as AI_RULES_NAVAL};

pub use aoww_ai_api::{AiHost, AiJointOrder, BuildStrategy};

pub static RUNTIME: aoww_ai_api::AiRuntime = aoww_ai_api::AiRuntime {
    construction_free_factories: country_ai::construction_free_factories,
    build_allocation: country_ai::build_allocation,
    master_build_allowed: country_ai::master_build_allowed,
    free_slots: country_ai::free_slots,
    queueable_levels: country_ai::queueable_levels,
    unqueued_repair_levels: country_ai::unqueued_repair_levels,
    queue_state_repairs_check: country_ai::queue_state_repairs_check,
    construction_budget: country_ai::construction_budget,
    damaged_building_levels: country_ai::damaged_building_levels,
    queue_repairs: country_ai::queue_repairs,
    queue_state_repairs: country_ai::queue_state_repairs,
    run_build_queue: country_ai::run_build_queue,
    complete_project: country_ai::complete_project,
    country_ai: country_ai::country_ai,
    try_country_ai: country_ai::try_country_ai,
    land_neighbours: country_ai::land_neighbours,
    agency_factory_use: country_ai::agency_factory_use,
    state_used_slots: country_ai::state_used_slots,
    guarantee_cost: country_ai::guarantee_cost,
    state_building_slots: country_ai::state_building_slots,
    hand_over_capitulation_spoils: country_ai::capitulation::hand_over_capitulation_spoils,
    diplo_status: country_ai::diplomacy_war::diplo_status,
    war_justification_check: country_ai::diplomacy_war::war_justification_check,
    war_declaration_check: country_ai::diplomacy_war::war_declaration_check,
    call_ally_check: country_ai::diplomacy_war::call_ally_check,
    justify_days: country_ai::diplomacy_war::justify_days,
    ai_calls_ally: country_ai::diplomacy_war::ai_calls_ally,
    guarantee_join_tension: country_ai::diplomacy_war::guarantee_join_tension,
    declare_war_tension: country_ai::diplomacy_war::declare_war_tension,
    justify_tension: country_ai::diplomacy_war::justify_tension,
    finish_justifications: country_ai::diplomacy_war::finish_justifications,
    player_justify: country_ai::diplomacy_war::player_justify,
    player_declare: country_ai::diplomacy_war::player_declare,
    set_guarantee: country_ai::diplomacy_war::set_guarantee,
    leave_faction: country_ai::diplomacy_war::leave_faction,
    call_ally: country_ai::diplomacy_war::call_ally,
    declare_war_relation: country_ai::diplomacy_war::declare_war_relation,
    declare_war_relation_with_origin: country_ai::diplomacy_war::declare_war_relation_with_origin,
    declare_war: country_ai::diplomacy_war::declare_war,
    declare_war_using_wargoal: country_ai::diplomacy_war::declare_war_using_wargoal,
    declare_war_with_type: country_ai::diplomacy_war::declare_war_with_type,
    declare_war_with_generator: country_ai::diplomacy_war::declare_war_with_generator,
    check_capitulations: country_ai::diplomacy_war::check_capitulations,
    prune_ai_airborne: ai_airborne::prune_ai_airborne,
    state_ai_airborne: ai_airborne::state_ai_airborne,
    player_managed: ai_naval::player_managed,
    prune_ai_naval_staging: ai_naval::prune_ai_naval_staging,
    state_ai_naval_staging: ai_naval::state_ai_naval_staging,
};
