//! Base country modifiers from laws, doctrines, ideas and completed research.
use crate::world_view::{self, ModifierInputs};
use aoww_data::{doctrines::DoctrineData, ideas_data::IdeaData, modifiers::CountryMods};
use aoww_world::World;
/// The modifiers of a country with these ideas and grand doctrines.
pub fn compute(ideas: &IdeaData, doctrines: &DoctrineData, idea_ids: &[String], doctrine_ids: &[String]) -> CountryMods {
    let mut m = CountryMods::default();
    for id in idea_ids {
        if let Some(idea) = ideas.ideas.get(id) {
            // A conscription law idea states its own share as `conscription`; the engine already
            // reads that share from the law (`ConscriptionLaw::recruitable_ratio`), so it is not
            // counted a second time as a modifier.
            let law = aoww_country::pools::ConscriptionLaw::from_id(id).is_some();
            for (k, &v) in &idea.modifiers {
                if law && k == "conscription" {
                    continue;
                }
                m.add(k, v);
            }
        }
    }
    for id in doctrine_ids {
        if let Some(node) = doctrines.nodes.get(id) {
            for (k, &v) in &node.modifiers {
                m.add(k, v);
            }
        }
    }
    m
}

/// Rebuild the base layer before temporary and scripted effects are applied.
pub fn refresh_base(w: &mut World, c: usize) -> bool {
    let (mods, inputs) = world_view::split_modifiers(w);
    refresh_base_in(mods, &inputs, c)
}

/// [`refresh_base`] on `countries.country_mods` alone.
pub fn refresh_base_in(country_mods: &mut [CountryMods], r: &ModifierInputs, c: usize) -> bool {
    let docs = r.research.doctrines.grand_doctrines.get(c).map_or(&[][..], Vec::as_slice);
    let ideas = r.ideas.get(c).map_or(&[][..], Vec::as_slice);
    let computed = compute(&r.st.idea_data, &r.st.doctrine_data, ideas, docs);
    let Some(dst) = country_mods.get_mut(c) else { return false };
    *dst = computed;
    let researched = r.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    for (tech, &done) in r.st.tech.techs.iter().zip(researched) {
        if !done {
            continue;
        }
        let m = &tech.country_modifiers;
        dst.transport_capacity += m.transport_capacity;
        dst.land_reinforce_rate += m.land_reinforce_rate;
        dst.conscription += m.conscription;
        dst.global_building_slots += m.global_building_slots;
        dst.industry_repair += m.industry_repair;
        dst.production_efficiency_gain += m.production_efficiency_gain;
        dst.production_start_efficiency += m.production_start_efficiency;
        dst.line_change_efficiency += m.line_change_efficiency;
        dst.special_forces_cap += m.special_forces_cap;
        dst.special_forces_min += m.special_forces_min;
        dst.special_forces_cap_flat += m.special_forces_cap_flat;
        dst.paratrooper_weight_factor += m.paratrooper_weight_factor;
        dst.extra_paratrooper_supply_grace += m.extra_paratrooper_supply_grace;
        dst.paradrop_organization_factor += m.paradrop_organization_factor;
        dst.command_abilities_cost_factor += m.command_abilities_cost_factor;
        dst.air_invasion_preparation += m.air_invasion_preparation;
        dst.paratrooper_aa_defense += m.paratrooper_aa_defense;
        dst.naval_invasion_capacity += m.naval_invasion_capacity;
        dst.naval_invasion_division_cap += m.naval_invasion_division_cap;
        dst.naval_invasion_plan_cap += m.naval_invasion_plan_cap;
        dst.naval_invasion_prep_days += m.naval_invasion_prep_days;
        dst.naval_invasion_prep_speed += m.naval_invasion_prep_speed;
        dst.naval_invasion_penalty += m.naval_invasion_penalty;
        dst.invasion_preparation += m.invasion_preparation;
        dst.amphibious_invasion += m.amphibious_invasion;
        dst.amphibious_invasion_defence += m.amphibious_invasion_defence;
        dst.naval_invasion_planning_bonus_speed += m.naval_invasion_planning_bonus_speed;
        dst.static_anti_air_hit_chance_factor += m.static_anti_air_hit_chance_factor;
        dst.static_anti_air_damage_factor += m.static_anti_air_damage_factor;
        dst.air_detection += m.air_detection;
        dst.equipment_conversion_speed += m.equipment_conversion_speed;
        dst.ship_refit_speed_factor += m.ship_refit_speed_factor;
        dst.ship_repair_speed_factor += m.ship_repair_speed_factor;
        dst.naval_equipment_upgrade_xp_cost += m.naval_equipment_upgrade_xp_cost;
        dst.dockyard_output += m.dockyard_output;
        dst.naval_general_support_factor += m.naval_general_support_factor;
        dst.naval_general_support_value_factor += m.naval_general_support_value_factor;
        dst.naval_repair_support_factor += m.naval_repair_support_factor;
        dst.naval_repair_support_value_factor += m.naval_repair_support_value_factor;
        dst.dockyard_powered_output += m.dockyard_powered_output;
        dst.factory_powered_output += m.factory_powered_output;
        dst.construction_powered_speed += m.construction_powered_speed;
        dst.nuclear_production += m.nuclear_production;
        dst.thermonuclear_production += m.thermonuclear_production;
        dst.nuclear_production_factor += m.nuclear_production_factor;
        dst.thermonuclear_production_factor += m.thermonuclear_production_factor;
        dst.refit_ic_cost += m.refit_ic_cost;
        dst.air_advisor_cost_factor += m.air_advisor_cost_factor;
        dst.army_advisor_cost_factor += m.army_advisor_cost_factor;
        dst.navy_advisor_cost_factor += m.navy_advisor_cost_factor;
        dst.air_strategic_bomber_bombing_factor += m.air_strategic_bomber_bombing_factor;
        dst.industry_air_damage_factor += m.industry_air_damage_factor;
        dst.mines_planting_by_air_factor += m.mines_planting_by_air_factor;
        dst.mines_sweeping_by_air_factor += m.mines_sweeping_by_air_factor;
        dst.mines_planting_by_fleets_factor += m.mines_planting_by_fleets_factor;
        dst.mines_sweeping_by_fleets_factor += m.mines_sweeping_by_fleets_factor;
        dst.naval_mines_effect_reduction += m.naval_mines_effect_reduction;
        dst.air_carrier_night_penalty_reduction_factor += m.air_carrier_night_penalty_reduction_factor;
        dst.naval_retreat_speed += m.naval_retreat_speed;
        dst.naval_retreat_chance += m.naval_retreat_chance;
        dst.sub_retreat_speed += m.sub_retreat_speed;
        dst.operative_slot += m.operative_slot;
        dst.enemy_operative_capture_chance_factor += m.enemy_operative_capture_chance_factor;
        dst.party_popularity_stability_factor += m.party_popularity_stability_factor;
        dst.send_volunteer_divisions_required += m.send_volunteer_divisions_required;
        dst.send_volunteer_size += m.send_volunteer_size;
        dst.send_volunteer_factor += m.send_volunteer_factor;
        dst.trade_opinion_factor += m.trade_opinion_factor;
        dst.war_stability_factor += m.war_stability_factor;
        dst.defensive_war_stability_factor += m.defensive_war_stability_factor;
        dst.offensive_war_stability_factor += m.offensive_war_stability_factor;
        dst.weekly_casualties_war_support += m.weekly_casualties_war_support;
        dst.army_leader_cost_factor += m.army_leader_cost_factor;
        dst.annex_cost_factor += m.annex_cost_factor;
        dst.puppet_cost_factor += m.puppet_cost_factor;
        dst.supply_node_range += m.supply_node_range;
        dst.supply_combat_penalties_on_core_factor += m.supply_combat_penalties_on_core_factor;
        dst.extra_marine_supply_grace += m.extra_marine_supply_grace;
        dst.special_forces_out_of_supply_factor += m.special_forces_out_of_supply_factor;
        dst.naval_coordination += m.naval_coordination;
        dst.screening_efficiency += m.screening_efficiency;
        dst.positioning += m.positioning;
        dst.convoy_retreat_speed += m.convoy_retreat_speed;
        dst.naval_critical_score_chance_factor += m.naval_critical_score_chance_factor;
        dst.local_resources_factor += m.local_resources_factor;
        for (total, add) in dst.resource_factor.iter_mut().zip(m.resource_factor) {
            *total += add;
        }
    }
    for p in r.research.doctrines.doctrine_progress.get(c).into_iter().flatten() {
        if let Some(sub) = r.st.doctrine_data.nodes.get(&p.sub)
            && let Some(mods) = country_mods.get_mut(c)
        {
            for (key, &v) in &sub.modifiers {
                mods.add(key, v);
            }
        }
    }
    true
}
