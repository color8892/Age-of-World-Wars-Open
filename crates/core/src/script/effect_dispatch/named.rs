use super::{
    EffectCtx, World, effect_aces_and_border_wars, effect_army_rewards, effect_civil_war, effect_collaboration, effect_country,
    effect_country_scorer, effect_diplomacy, effect_direct_state_modifier, effect_economic_rewards, effect_equipment_rewards,
    effect_events, effect_exile, effect_extra, effect_ideas, effect_leader_role, effect_market, effect_military, effect_numeric_variable,
    effect_other, effect_power_balance, effect_production_license, effect_province_modifier, effect_recall_attache, effect_scopes,
    effect_states, effect_tech_sharing, effect_templates, effect_variables, is_extra_effect, is_scope_or_tooltip_effect,
};
pub(super) fn dispatch_named_effect(world: &mut World, ctx: &EffectCtx) {
    if world.st.decision_data.scripted_effects.contains_key(ctx.lk) {
        effect_other(world, ctx);
    } else if is_scope_or_tooltip_effect(ctx.lk) {
        effect_scopes(world, ctx);
    } else if is_extra_effect(ctx.lk) {
        effect_extra(world, ctx);
    } else {
        match ctx.lk {
            "add_state_modifier" => effect_direct_state_modifier(world, ctx),
            "set_building_level" | "send_equipment" | "give_resource_rights" | "remove_resource_rights" => {
                effect_economic_rewards(world, ctx)
            }
            "division_template" | "create_unit" => effect_army_rewards(world, ctx),
            "create_equipment_variant" | "add_equipment_production" | "add_equipment_bonus" => effect_equipment_rewards(world, ctx),
            "add_named_threat"
            | "add_threat"
            | "add_resource"
            | "modify_building_resources"
            | "add_political_power"
            | "add_autonomy_score"
            | "add_command_power"
            | "enable_tactic"
            | "add_stability"
            | "add_war_support"
            | "add_popularity"
            | "set_politics"
            | "hold_election"
            | "add_manpower"
            | "add_fuel"
            | "add_convoys"
            | "set_conscription_law"
            | "add_research_slot"
            | "set_technology"
            | "army_experience"
            | "navy_experience"
            | "air_experience"
            | "add_tech_bonus"
            | "add_doctrine_cost_reduction" => effect_country(world, ctx),
            "set_power_balance"
            | "add_power_balance_value"
            | "set_power_balance_value"
            | "remove_power_balance"
            | "add_power_balance_modifier"
            | "remove_power_balance_modifier"
            | "set_power_balance_gfx" => effect_power_balance(world, ctx),
            "delete_unit_template_and_units" | "set_division_template_lock" | "country_lock_all_division_template" | "activate_advisor" => {
                effect_templates(world, ctx)
            }
            "add_ideas" | "remove_ideas" | "add_dynamic_modifier" | "remove_dynamic_modifier" | "swap_ideas" | "add_timed_idea" => {
                effect_ideas(world, ctx)
            }
            "build_railway"
            | "add_building_construction"
            | "damage_building"
            | "add_land_fort"
            | "add_coastal_fort"
            | "add_air_base"
            | "add_air_wing"
            | "add_equipment"
            | "add_equipment_to_stockpile"
            | "add_extra_state_shared_building_slots" => effect_military(world, ctx),
            "add_state_claim"
            | "remove_state_claim"
            | "add_core_of"
            | "remove_core_of"
            | "add_state_core"
            | "remove_state_core"
            | "set_character_flag"
            | "clr_character_flag"
            | "clr_character_flag_delayed"
            | "set_character_flag_delayed"
            | "set_unit_leader_flag"
            | "clr_unit_leader_flag"
            | "set_state_flag"
            | "clr_state_flag"
            | "set_demilitarized_zone"
            | "set_country_flag"
            | "clr_country_flag"
            | "set_global_flag"
            | "clr_global_flag" => effect_states(world, ctx),
            "start_civil_war"
            | "create_dynamic_country"
            | "reserve_dynamic_country"
            | "add_civil_war_target"
            | "remove_civil_war_target" => effect_civil_war(world, ctx),
            "create_wargoal"
            | "declare_war_on"
            | "add_to_war"
            | "annex_country"
            | "transfer_state"
            | "transfer_state_to"
            | "set_rule"
            | "clear_rule"
            | "add_random_trait"
            | "add_trait"
            | "remove_trait"
            | "add_unit_leader_trait"
            | "remove_unit_leader_trait"
            | "add_timed_unit_leader_trait"
            | "remove_timed_unit_leader_trait"
            | "add_country_leader_trait"
            | "remove_country_leader_trait"
            | "swap_ruler_traits"
            | "swap_country_leader_traits"
            | "add_country_leader_role"
            | "promote_character"
            | "retire_country_leader"
            | "kill_country_leader"
            | "retire_character"
            | "recruit_character"
            | "create_country_leader"
            | "create_faction"
            | "create_faction_from_template"
            | "add_to_faction"
            | "puppet"
            | "set_autonomy"
            | "release"
            | "release_puppet"
            | "release_autonomy"
            | "give_guarantee"
            | "remove_guarantee"
            | "diplomatic_relation" => effect_diplomacy(world, ctx),
            "add_to_tech_sharing_group" | "remove_from_tech_sharing_group" | "modify_tech_sharing_bonus" => effect_tech_sharing(world, ctx),
            "become_exiled_in" | "end_exile" | "add_legitimacy" => effect_exile(world, ctx),
            "recall_attache" => effect_recall_attache(world, ctx),
            "create_production_license" => effect_production_license(world, ctx),
            "add_collaboration" | "set_collaboration" => effect_collaboration(world, ctx),
            "send_embargo" | "break_embargo" | "give_market_access" | "add_equipment_subsidy" => effect_market(world, ctx),
            "add_ace" | "start_border_war" | "set_border_war_data" | "cancel_border_war" | "finalize_border_war" => {
                effect_aces_and_border_wars(world, ctx)
            }
            "add_province_modifier" | "remove_province_modifier" => effect_province_modifier(world, ctx),
            "promote_leader" | "demote_leader" | "remove_unit_leader_role" => effect_leader_role(world, ctx),
            "set_variable"
            | "add_to_variable"
            | "subtract_from_variable"
            | "multiply_variable"
            | "divide_variable"
            | "clamp_variable"
            | "round_variable"
            | "clear_variable"
            | "set_temp_variable"
            | "add_to_temp_variable"
            | "subtract_from_temp_variable"
            | "multiply_temp_variable"
            | "divide_temp_variable"
            | "clamp_temp_variable"
            | "round_temp_variable"
            | "clear_temp_variable"
            | "set_variable_to_random"
            | "set_temp_variable_to_random" => effect_numeric_variable(world, ctx),
            "add_to_array" | "remove_from_array" | "clear_array" | "add_to_temp_array" | "remove_from_temp_array" | "clear_temp_array" => {
                effect_variables(world, ctx)
            }
            "get_highest_scored_country" | "get_highest_scored_country_temp" => effect_country_scorer(world, ctx),
            "country_event"
            | "news_event"
            | "state_event"
            | "unit_leader_event"
            | "activate_mission"
            | "activate_targeted_decision"
            | "complete_national_focus"
            | "load_focus_tree" => effect_events(world, ctx),
            _ => effect_other(world, ctx),
        }
    }
}
