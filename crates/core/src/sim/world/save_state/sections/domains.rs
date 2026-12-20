use super::{
    Bin, World, advisor_trait_book_valid, aircraft_origins_valid, army_abilities_valid, army_hq_valid, border_hour_state_valid,
    design_template_bonuses_valid, dynamic_reservations_valid, equipment_lot_origins_valid, exile_air_valid,
    full_world_batch_properties_valid, hub_trucks_valid, leader_sickness_identity_valid, named_lend_lease_xp_valid,
    pending_project_outputs_valid, theater_mastery_carry_valid, truck_wear_identities_valid, validate_airborne_runtime_actual,
    validate_naval_mine_runtime, validate_naval_strength_observations, volunteers_valid,
};

/// Save format section: provinces, supply, railways and the front.
pub(super) fn state_map(w: &mut World, b: &mut Bin) {
    b.num(&mut w.day);
    b.vec_len(&mut w.controller, w.st.land.len());
    b.vec_len(&mut w.supply, w.st.land.len());
    b.vec_len(&mut w.logistics.rail_connected, w.st.land.len());
    b.vec(&mut w.logistics.railway_start);
    b.vec(&mut w.logistics.railway_adj);
    b.vec(&mut w.logistics.railway_levels);
    b.vec(&mut w.logistics.railway_damage);
    if b.writing() {
        let max =
            w.st.defines
                .railway_conversion_cooldown
                .max(w.st.defines.railway_conversion_cooldown_core)
                .max(w.st.defines.railway_conversion_cooldown_civilwar);
        if w.logistics.railway_conversion_cooldown.iter().any(|&days| days > max) {
            b.fail("railway conversion duration exceeds the save domain");
            return;
        }
    }
    b.vec(&mut w.logistics.railway_conversion_cooldown);
    b.vec(&mut w.logistics.railway_controller_snapshot);
    b.vec(&mut w.combat.order_fields);
    b.vec(&mut w.combat.pressure);
    b.vec(&mut w.combat.incoming);
    b.vec(&mut w.combat.prov_str);
    b.vec(&mut w.combat.prov_divs);
    b.vec(&mut w.combat.prov_divs_next);
    if b.writing() {
        // Only the active prefix is read by the simulation. Worker capture
        // order can survive in the unused tail after the front is rebuilt;
        // keep the layout and live cache intact, but save that tail canonically.
        let mut saved_front = w.combat.front.clone();
        let Some(tail) = saved_front.get_mut(w.combat.front_len..) else {
            b.fail("invalid active front cache length");
            return;
        };
        tail.fill(0);
        b.vec(&mut saved_front);
    } else {
        b.vec(&mut w.combat.front);
    }
    b.usize(&mut w.combat.front_len);
    b.vec(&mut w.combat.in_front);
    b.vec(&mut w.combat.controller_alt);
    b.item(&mut w.combat.advance);
    b.vec(&mut w.combat.field);
    b.vec_len(&mut w.state_grid.state_eff, w.st.states.len());
    b.vec_len(&mut w.state_owner, w.st.states.len());
}

/// Save format section: state ownership, flags, buildings and modifiers.
pub(super) fn state_states(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.state_grid.state_cores);
    b.vec(&mut w.occupation.state_compliance);
    b.vec(&mut w.occupation.state_compliance_owner);
    b.vec(&mut w.occupation.state_compliance_growth_remainder);
    b.vec(&mut w.state_grid.state_population_growth);
    b.vec(&mut w.countries.faction_influence_added);
    b.vec(&mut w.people.unit_medals_awarded);
    b.vec(&mut w.army_command.preferred_tactics);
    b.vec(&mut w.countries.weekly_bombed);
    b.vec(&mut w.countries.weekly_convoys_lost);
    b.vec(&mut w.occupation.compliance_memory);
    b.vec(&mut w.state_grid.state_claims);
    b.vec(&mut w.occupation.default_occupation_law);
    b.vec(&mut w.occupation.occupation_policies);
    b.vec(&mut w.occupation.state_resistance);
    b.vec(&mut w.occupation.state_resistance_target);
    b.vec(&mut w.occupation.state_garrison_coverage);
    b.vec(&mut w.occupation.garrison_template);
    b.vec(&mut w.occupation.garrison_manpower);
    b.kits(&mut w.occupation.garrison_equipment);
    b.vec(&mut w.occupation.state_resistance_boost);
    b.vec_len(&mut w.state_grid.state_demilitarized, w.st.states.len());
    b.vec_len(&mut w.state_grid.state_scorched, w.st.states.len());
    b.vec_len(&mut w.buildings.state_civ, w.st.states.len());
    b.vec_len(&mut w.buildings.state_mil, w.st.states.len());
    b.vec_len(&mut w.buildings.state_dock, w.st.states.len());
    b.vec_len(&mut w.buildings.state_refinery, w.st.states.len());
    b.vec_len(&mut w.buildings.infra_bonus, w.st.land.len());
    b.vec_len(&mut w.buildings.state_extra_slots, w.st.states.len());
    b.vec(&mut w.diplomacy.guarantees);
    b.vec(&mut w.countries.tension_generated);
    b.vec(&mut w.countries.power_balance);
    b.vec(&mut w.countries.country_dynamic_mods);
    b.vec(&mut w.state_grid.state_dynamic_mods);
    crate::script::variables::world::state_country_arrays(w, b);
}

/// Save format section: divisions, wars and per-country state.
pub(super) fn state_countries(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.divisions);
    b.num(&mut w.army_command.next_div_id);
    b.item(&mut w.wars);
    b.num(&mut w.statecraft.world_tension.tension);
    b.vec_len(&mut w.alive, w.st.n_countries);
    b.vec_len(&mut w.capital, w.st.n_countries);
    b.vec_len(&mut w.politics.political_power, w.st.n_countries);
    b.vec_len(&mut w.experience.command_power, w.st.n_countries);
    b.vec_len(&mut w.politics.stability, w.st.n_countries);
    b.vec_len(&mut w.politics.war_support, w.st.n_countries);
    b.vec_len(&mut w.pools.fighters, w.st.n_countries);
    b.vec_len(&mut w.pools.cas, w.st.n_countries);
    b.vec_len(&mut w.pools.bombers, w.st.n_countries);
    b.vec_len(&mut w.pools.ships, w.st.n_countries);
    b.vec_len(&mut w.pools.submarines, w.st.n_countries);
    b.vec_len(&mut w.pools.convoys, w.st.n_countries);
    b.vec_len(&mut w.naval.progress, w.st.n_countries);
    b.vec_len(&mut w.pools.manpower, w.st.n_countries);
    b.vec_len(&mut w.pools.conscription_law, w.st.n_countries);
    b.vec_len(&mut w.pools.fuel, w.st.n_countries);
    b.vec_len(&mut w.pools.max_fuel, w.st.n_countries);
    w.focus.state_progress(b, w.st.n_countries);
    b.vec_len(&mut w.politics.ideology, w.st.n_countries);
    b.vec_len(&mut w.politics.popularity, w.st.n_countries);
    b.vec_len(&mut w.script_vars.flags, w.st.n_countries);
    b.item(&mut w.script_vars.global_flags);
    b.vec_len(&mut w.script_vars.state_flags, w.st.states.len());
    b.vec_len(&mut w.politics.ideas, w.st.n_countries);
    b.vec_len(&mut w.research.doctrines.grand_doctrines, w.st.n_countries);
    b.vec(&mut w.research.doctrines.doctrine_progress);
    b.vec(&mut w.research.doctrines.completed_subdoctrines);
    b.vec_len(&mut w.statecraft.war_goals.wargoals, w.st.n_countries);
    b.vec_len(&mut w.statecraft.war_goals.justifying, w.st.n_countries);
    w.diplomacy.subjects.state(b, w.st.n_countries);
    b.vec_len(&mut w.diplomacy.factions.leader, w.st.n_countries);
    b.vec(&mut w.diplomacy.military_access);
    b.vec(&mut w.diplomacy.non_aggression);
    b.vec(&mut w.diplomacy.pending_diplomacy);
    b.vec(&mut w.diplomacy.diplomacy_outcomes);
    b.item(&mut w.session.human_country);
}

/// Save format section: events, construction, research and technology.
pub(super) fn state_tech_events(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.event_queue.pending_events);
    b.vec_len(&mut w.event_queue.player_events, w.st.n_countries);
    b.num(&mut w.event_queue.script_from);
    b.vec_len(&mut w.countries.construction, w.st.n_countries);
    b.vec(&mut w.war.war_log);
    w.research.state(b, w.st.n_countries);
    b.vec(&mut w.diplomacy.truces);
    b.vec(&mut w.event_queue.events);
    b.vec_len(&mut w.state_grid.weather, w.st.land.len());
    b.vec_len(&mut w.buildings.land_forts, w.st.land.len());
    b.vec_len(&mut w.buildings.coastal_forts, w.st.land.len());
    b.vec_len(&mut w.combat.prov_entrench, w.st.land.len());
    b.kits_len(&mut w.equipment.stockpiles, w.st.n_countries);
    b.vec_len(&mut w.equipment.train_stockpiles, w.st.n_countries);
    b.vec(&mut w.logistics.train_loss_carry);
    b.vec(&mut w.logistics.supply_disruption);
    b.vec(&mut w.logistics.railway_spill_carry);
    b.kits_len(&mut w.equipment.captured, w.st.n_countries);
}

/// Save format section: production, training, trade, construction and templates.
pub(super) fn state_economy(w: &mut World, b: &mut Bin) {
    b.vec_len(&mut w.production.production_lines, w.st.n_countries);
    b.vec_len(&mut w.production.production_manual, w.st.n_countries);
    b.vec_len(&mut w.training_state.training, w.st.n_countries);
    b.vec_len(&mut w.training_state.recruit_manual, w.st.n_countries);
    w.statecraft.decisions.state_taken(b, w.st.n_countries);
    w.commerce.trade.state(b, w.st.n_countries);
    b.vec_len(&mut w.production.build_queue, w.st.n_countries);
    b.vec_len(&mut w.production.build_manual, w.st.n_countries);
    b.vec_len(&mut w.training_state.templates, w.st.n_countries);
    b.num(&mut w.training_state.next_template_id);
    b.num(&mut w.production.next_line_id);
    b.vec_len(&mut w.equipment.equipment_designs, w.st.n_countries);
    b.num(&mut w.equipment.next_design_id);
    b.item(&mut w.equipment.named_inventory);
    b.vec(&mut w.equipment.equipment_policies);
}

/// Save format section: air wings, fleets, zones, characters and missions.
pub(super) fn state_forces(w: &mut World, b: &mut Bin) {
    b.vec_len(&mut w.buildings.state_air_base, w.st.states.len());
    b.vec(&mut w.air.wings);
    b.num(&mut w.air.air_service.next_wing_id);
    b.vec(&mut w.war.zones.air_superiority);
    b.vec(&mut w.war.zones.cas);
    b.vec(&mut w.war.zones.bombers);
    b.vec(&mut w.naval.fleet_registry.fleets);
    b.num(&mut w.naval.fleet_registry.next_fleet_id);
    b.vec_len(&mut w.people.agency, w.st.n_countries);
    b.vec(&mut w.people.character_flags);
    b.vec(&mut w.army_command.armies);
    b.num(&mut w.army_command.next_army_id);
    b.vec(&mut w.army_command.army_groups);
    b.num(&mut w.army_command.next_army_group_id);
    b.vec(&mut w.army_command.battle_plans);
    b.num(&mut w.army_command.next_plan_id);
    b.vec(&mut w.resources.state_sabotage);
    b.vec(&mut w.buildings.infra_damage);
    b.vec(&mut w.resources.resource_sabotage);
    b.vec_len(&mut w.resources.refinery_rubber_bonus, w.st.n_countries);
    b.vec(&mut w.people.leader_progress);
    b.res_vec_len(&mut w.resources.state_resources, w.st.states.len());
    b.vec(&mut w.resources.timed_resource_changes);
    b.boolean(&mut w.war.peace_conference);
    b.vec(&mut w.war.peace_pending);
    b.vec(&mut w.war.zones.naval_supremacy);
    b.vec(&mut w.war.zones.naval_presence);
    b.vec(&mut w.war.zones.raiders);
    b.vec(&mut w.war.zones.escorts);
    b.vec_len(&mut w.script_vars.country_vars, w.st.n_countries);
    b.vec_len(&mut w.people.characters, w.st.n_countries);
    b.vec_len(&mut w.people.country_leaders, w.st.n_countries);
    w.statecraft.missions.state(b, w.st.n_countries);
    b.vec(&mut w.statecraft.world_tension.tension_log);
    b.vec(&mut w.experience.army_experience);
    b.vec(&mut w.buildings.state_civ_damage);
    b.vec(&mut w.buildings.state_mil_damage);
    b.vec(&mut w.buildings.land_fort_damage);
    b.vec(&mut w.experience.army_training_xp_carry);
    b.vec(&mut w.logistics.hub_motorization);
    b.vec(&mut w.logistics.hub_motorization_owner);
    b.vec(&mut w.war.conflicts.civil_wars);
    b.vec(&mut w.war.conflicts.civil_war_targets);
    b.vec_len(&mut w.countries.dynamic_original, w.st.n_countries);
}

/// Save format section: after loading: reject or repair impossible values.
pub(super) fn state_validate(w: &mut World, b: &mut Bin) {
    if b.is_err() {
        return;
    }
    if !leader_sickness_identity_valid(w) {
        b.fail("invalid restored sickness leader identity");
        return;
    }
    if !advisor_trait_book_valid(w) {
        b.fail("invalid restored advisor role trait state");
        return;
    }
    if !hub_trucks_valid(w) {
        b.fail("invalid hub truck allocations after complete state restoration");
        return;
    }
    if !truck_wear_identities_valid(w) {
        b.fail("invalid truck wear model identity after complete restoration");
        return;
    }
    if !theater_mastery_carry_valid(w) {
        b.fail("invalid theater mastery transfer carry after complete state restoration");
        return;
    }
    if !dynamic_reservations_valid(w) {
        b.fail("invalid dynamic country reservations after complete state restoration");
        return;
    }
    if !design_template_bonuses_valid(w) {
        b.fail("invalid design template bonuses after complete state restoration");
        return;
    }
    if !border_hour_state_valid(w) {
        b.fail("invalid border war hourly entities after complete state restoration");
        return;
    }
    if !pending_project_outputs_valid(w) {
        b.fail("invalid pending special project output after complete state restoration");
        return;
    }
    if !exile_air_valid(w) {
        b.fail("invalid exile air wing nationality after complete state restoration");
        return;
    }
    if !full_world_batch_properties_valid(w) {
        b.fail("invalid equipment batch properties after complete state restoration");
        return;
    }
    if !validate_naval_mine_runtime(w) {
        b.fail("invalid physical naval mine actors after complete state restoration");
        return;
    }
    if !validate_airborne_runtime_actual(w) {
        b.fail("invalid physical airborne actors after complete state restoration");
        return;
    }
    if !crate::sim::peace::war_coalitions::peace_coalition_contexts_valid(w) {
        b.fail("invalid peace conference war generation");
        return;
    }
    if !validate_naval_strength_observations(w) {
        b.fail("invalid naval strength observations");
        return;
    }
    if w.script_vars.event_targets.iter().any(|&(kind, _, id)| kind == 3 && id as usize >= w.production.mio.mios.len()) {
        b.fail("invalid saved MIO event target after complete state restoration");
        return;
    }
    if !army_hq_valid(w) {
        b.fail("invalid army HQ deployment after complete state restoration");
        return;
    }
    if !volunteers_valid(w) {
        b.fail("invalid volunteer deployment after complete state restoration");
        return;
    }
    if !crate::sim::unit_fuel::ratios::unit_fuel_valid(w) {
        b.fail("invalid unit fuel ledger after complete state restoration");
        return;
    }
    if !named_lend_lease_xp_valid(w) {
        b.fail("invalid named lend-lease XP carry after complete state restoration");
        return;
    }
    if !equipment_lot_origins_valid(w) {
        b.fail("invalid equipment lot origin after complete state restoration");
        return;
    }
    if !aircraft_origins_valid(w) {
        b.fail("invalid aircraft physical origin after complete state restoration");
        return;
    }
    if !army_abilities_valid(w) {
        b.fail("invalid saved army ability source after complete state restoration");
    }
}
