//! Bind presentation to the installed game rules. Only the application links both engines.
use aoww_core::sim::{CountryId, World};
pub use aoww_query::query::*;
use aoww_query::view::Snapshot;
use aoww_query::{Bindings, model};

/// Immutable bindings are shared by the runner, GUI and integration tests.
pub static RULES: Bindings = Bindings {
    economy: aoww_core::sim::economy_rules(),
    land: aoww_core::sim::land_rules(),
    intel: aoww_core::sim::intel_rules(),
    naval_air: aoww_core::sim::naval_air_rules(),
    politics: aoww_core::sim::politics_rules(),
    airport_fuel: model::airport_fuel::Rules {
        air_fuel_budget_key: aoww_core::sim::airport_fuel::air_fuel_budget_key,
        airport_planned_fuel_micro: aoww_core::sim::airport_fuel::airport_planned_fuel_micro,
        airport_fuel_reach: aoww_core::sim::airport_fuel::airport_fuel_reach,
        airport_fuel_base_valid: aoww_core::sim::airport_fuel::airport_fuel_base_valid,
    },
    army: model::army::Rules {
        leader_sickness_info: aoww_core::sim::leader_sickness::leader_sickness_info,
        army_division_capacity: aoww_core::sim::world_army::army_division_capacity,
        army_group_capacity: aoww_core::sim::world_army::army_group_capacity,
    },
    catalog_construction: model::catalog_construction::Rules {
        allocation: |w, owner| {
            let civ = aoww_core::sim::trade::economy(w).get(owner.index()).map_or(0, |e| e.1);
            aoww_core::sim::catalog_buildings::catalog_build_allocation(w, owner, civ)
        },
        allowed: aoww_core::country_ai::master_build_allowed,
        limit: |w, state, at, id, def| {
            let cap = aoww_core::sim::catalog_buildings::catalog_source_cap(w, state, def).ok()?;
            Some(aoww_core::sim::catalog_buildings::catalog_building_limit(w, state, at, id, cap))
        },
        error: |w, owner, state, at, id, repair| {
            aoww_core::sim::catalog_buildings::catalog_construction_check(w, owner, state, at, id, repair).err().map(|e| e.to_string())
        },
    },
    industry: model::economy_ui::Rules {
        energy_policy: |w, o| client::energy_policy_view(&RULES, w, o),
        host: aoww_core::sim::economy_rules(),
        reason: |err| aoww_core::sim::CommandError::from(err).to_string(),
    },
    naval_organization: model::naval_organization::Rules {
        naval_parent_skill_modifiers: aoww_core::sim::naval_admiral_skills::naval_parent_skill_modifiers,
        naval_parent_trait_modifiers: aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers,
        naval_parent_admiral_candidates: aoww_core::sim::naval_organization::naval_parent_admiral_candidates,
    },
    naval_policy: model::naval_policy::Rules {
        aggression_error: |w, owner, fleet, level| {
            aoww_core::sim::naval_engagement_policy::fleet_aggression_check(w, owner, fleet, level).err().map(|e| e.to_string())
        },
        fleet_combat_readiness: aoww_core::sim::naval_engagement_policy::fleet_combat_readiness,
    },
    production_licenses: model::production_licenses::Rules {
        request_error: |w, buyer, seller| {
            aoww_core::sim::licenses::license_versions::can_request_production_license(w, buyer, seller).err().map(|e| e.to_string())
        },
        freeze: |w, seller, source| aoww_core::sim::licenses::license_versions::freeze_license_source(w, seller, source).ok(),
        named_cost: aoww_core::sim::licenses::license_versions::named_license_cost,
        cost: aoww_core::sim::licenses::license_cost,
    },
    snapshot: model::snapshot::SnapshotRules {
        military_factory_counts: aoww_core::sim::cmd_economy::military_factory_counts,
        country_color: aoww_core::sim::cosmetic_tags::country_color,
        country_ui_color: aoww_core::sim::cosmetic_tags::country_ui_color,
        state_resource_deposits: aoww_core::sim::resource_effects::state_resource_deposits,
        battles: aoww_core::sim::world_army::battles,
        focus_available: aoww_core::sim::world_technology::focus_available,
        front_flags: aoww_core::sim::world_army::front_flags,
        land_production_weekly: |w| economy_ui::land_production_weekly(&RULES, w),
    },
    build_allocation: aoww_core::country_ai::build_allocation,
    construction_free_factories: aoww_core::country_ai::construction_free_factories,
    call_ally_check: aoww_core::country_ai::diplomacy_war::call_ally_check,
    diplo_status: aoww_core::country_ai::diplomacy_war::diplo_status,
    war_declaration_check: aoww_core::country_ai::diplomacy_war::war_declaration_check,
    war_justification_check: aoww_core::country_ai::diplomacy_war::war_justification_check,
    master_build_allowed: aoww_core::country_ai::master_build_allowed,
    queue_state_repairs_check: aoww_core::country_ai::queue_state_repairs_check,
    queueable_levels: aoww_core::country_ai::queueable_levels,
    unqueued_repair_levels: aoww_core::country_ai::unqueued_repair_levels,
    can_request: aoww_core::diplomacy::can_request,
    can_bypass_focus: aoww_core::script::can_bypass_focus,
    trigger: aoww_core::script::conditions::trigger,
    raid_chances: aoww_core::script::raids::raid_chances,
    raid_trigger: aoww_core::script::raids::raid_trigger,
    sp_trigger: aoww_core::script::special_projects::sp_trigger,
    trigger_with_operation_countries: aoww_core::script::trigger_with_operation_countries,
    sea_zone_in_range: aoww_core::sim::cmd_air_navy::sea_zone_in_range,
    can_create_agency: aoww_core::sim::cmd_intelligence::can_create_agency,
    can_prepare_operation: aoww_core::sim::cmd_intelligence::can_prepare_operation,
    can_recruit_candidate: aoww_core::sim::cmd_intelligence::can_recruit_candidate,
    peace_validate_command: aoww_core::sim::peace::peace_validate_command,
    player_operation_validate: aoww_core::sim::player_operations::player_operation_validate,
    sea_refuel_check: aoww_core::sim::sea_refuel::sea_refuel_check,
    state_recruitment_report: aoww_core::sim::state_recruitment::state_recruitment_report,
    check_subject_autonomy_change: aoww_core::sim::world_autonomy::check_subject_autonomy_change,
    advisor_cost: aoww_core::sim::world_country::advisor_cost,
    advisor_error: aoww_core::sim::world_country::advisor_error,
    advisor_slots: aoww_core::sim::world_country::advisor_slots,
    law_options: aoww_core::sim::world_country::law_options,
    preferred_tactic_cost: aoww_core::sim::world_country::preferred_tactic_cost,
    checksum: aoww_core::sim::world_day::checksum,
    decision_state: aoww_core::sim::world_decisions::decision_state,
};

/// Runtime snapshots evaluate option triggers with the event's FROM scope.
pub fn take_live_snapshot(w: &mut World, player: Option<u16>) -> Snapshot {
    let mut snap = take_snapshot_for(&RULES, w, player);
    if let (Some(p), Some((e, from))) = (player, snap.player_event) {
        snap.player_event_choices = aoww_core::script::event_sources::player_event_choices(w, e, CountryId(p), from);
    }
    if let Some(p) = player.filter(|&p| (p as usize) < w.st.n_countries) {
        snap.targeted_active = aoww_core::sim::targeted_decisions::targeted_rows(w, p);
        snap.targeted_offers = aoww_core::sim::targeted_decision_frontend::targeted_offers(w, p);
    }
    snap
}

pub mod designers;
pub mod operative_missions;
pub mod naval_designer {
    pub use aoww_query::query::naval_designer::error_key;
    pub type NavalDesignerQueries<'a> = aoww_query::model::naval_designer::NavalDesignerQueries<'a, super::designers::RuntimeRules>;
}
