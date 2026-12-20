use crate::world_view::split_country_books;
use aoww_world::{NONE, World};
pub fn reset_country_domain_arrays(world: &mut World, i: usize) {
    // Per-country state inventory: clear all runtime domains, not only
    // fields the previous civil war happened to use. Keep vector shapes
    // that index static catalogs (research and mission activation) below.
    macro_rules! reset {
        ($($($field:ident).+),* $(,)?) => {
            $(
                if let Some(slot) = world.$($field).+.get_mut(i) {
                    *slot = Default::default();
                }
            )*
        };
    }
    reset!(
        buildings.offsite_buildings,
        alive,
        politics.political_power,
        experience.army_experience,
        experience.navy_experience,
        air.experience,
        experience.branch_experience_carry,
        experience.army_training_xp_carry,
        experience.command_power,
        politics.stability,
        politics.war_support,
        pools.fighters,
        pools.cas,
        pools.bombers,
        pools.transports,
        pools.scouts,
        pools.ships,
        pools.submarines,
        pools.convoys,
        naval.progress,
        pools.manpower,
        pools.fuel,
        pools.max_fuel,
        pools.conscription_law,
        focus.tree_override,
        focus.current,
        focus.done,
        focus.manual,
        politics.ideology,
        script_vars.flags,
        politics.ideas,
        diplomacy.guarantees,
        countries.tension_generated,
        countries.power_balance,
        countries.power_balance_state,
        countries.country_dynamic_mods,
        script_vars.country_arrays,
        politics.cosmetic_tags,
        research.doctrines.grand_doctrines,
        research.doctrines.doctrine_progress,
        research.doctrines.completed_subdoctrines,
        countries.country_mods,
        production.production_manual,
        training_state.training,
        training_state.recruit_manual,
        statecraft.decisions.decisions_taken,
        statecraft.decisions.decisions_active,
        statecraft.decisions.decision_cooldowns,
        commerce.trade.trades,
        commerce.trade.trade_manual,
        commerce.trade.res_production,
        commerce.trade.res_need,
        commerce.trade.res_shortage,
        commerce.trade.res_imported,
        commerce.trade.res_exported,
        countries.line_costs,
        production.build_queue,
        production.build_manual,
        statecraft.war_goals.wargoals,
        statecraft.war_goals.justifying,
        diplomacy.subjects.overlord,
        diplomacy.subjects.autonomy_freedom,
        diplomacy.subjects.autonomy_freedom_remainder,
        event_queue.player_events,
        countries.construction,
        research.research_bonuses,
        research.tech_manual,
        research.tech_research_speed,
        research.tech_factory_output,
        research.tech_civ_speed,
        research.tech_soft_attack,
        research.tech_hard_attack,
        research.tech_defense,
        equipment.stockpiles,
        equipment.train_stockpiles,
        logistics.train_loss_carry,
        equipment.captured,
        production.production_lines,
        training_state.templates,
        people.agency,
        statecraft.targeted.active,
        statecraft.targeted.runtime,
        statecraft.targeted.taken,
        statecraft.targeted.cooldowns,
        statecraft.targeted.uses,
        script_vars.country_vars,
        script_vars.country_rules,
        statecraft.tech_sharing.tech_sharing_groups,
        statecraft.tech_sharing.tech_sharing_changes,
        people.exile.hosts,
        politics.legitimacy,
        war.war_since,
        people.exile.manpower_gained,
        people.exile.leader_levels,
        countries.trickle_carry,
        combat.tactics.enabled_tactics,
        people.characters,
        people.country_leaders,
        people.leader_roster,
        statecraft.missions.active_missions,
        occupation.garrison_template,
        occupation.garrison_manpower,
        occupation.garrison_equipment
    );
    let books = split_country_books(world).0;
    if let Some(combat) = books.countries.template_combat.get_mut(i) {
        combat.clear();
    }
    if let Some(slot) = books.capital.get_mut(i) {
        *slot = aoww_types::ProvinceId(u32::MAX);
    }
    if let Some(slot) = books.countries.dynamic_original.get_mut(i) {
        *slot = NONE;
    }
    if let Some(tree) = world.st.focus_tree.get(i).copied()
        && let Some(slot) = world.focus.tree.get_mut(i)
    {
        *slot = tree;
    }
    if let Some(slot) = world.politics.popularity.get_mut(i) {
        *slot = [0.0, 0.0, 0.0, 1.0];
    }
    if let Some(row) = world.research.researched.get_mut(i) {
        row.fill(false);
    }
    world.resources.clear_refinery_rubber_bonus(i);
    if let Some(slot) = world.research.research_slots.get_mut(i) {
        *slot = 0;
    }
    if let Some(row) = world.research.current_research.get_mut(i) {
        row.clear();
    }
    if let Some(row) = world.statecraft.missions.mission_activation_seen.get_mut(i) {
        row.fill(false);
    }
    if let Some(row) = world.statecraft.missions.mission_ever_activated.get_mut(i) {
        row.fill(false);
    }
    if let Some(slot) = world.diplomacy.subjects.autonomy_state.get_mut(i) {
        *slot = "autonomy_free".into();
    }
    if let Some(slot) = world.diplomacy.subjects.autonomy_level_changed_day.get_mut(i) {
        *slot = u32::MAX;
    }
    if let Some(slot) = world.occupation.default_occupation_law.get_mut(i) {
        *slot = world.st.occupation_laws.default;
    }
}
