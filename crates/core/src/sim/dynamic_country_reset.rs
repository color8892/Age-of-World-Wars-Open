//! Retired Dxx tags lose country state and all live references before reuse.
use crate::script::event_sources::reset_script_event_sources;
use crate::sim::CountryId;
use crate::sim::air_hour_runtime::clear_air_hour_country;
use crate::sim::airborne_flight::clear_airborne_country;
use crate::sim::border_war::reconcile_border_hour_units;
use crate::sim::captured_army_leaders::reset_captured_army_leaders_of;
use crate::sim::civil_war::clear_dynamic_reservation_country;
use crate::sim::country_collaboration::clear_country_collaboration;
use crate::sim::design_template_bonuses::clear_design_template_bonus_country;
use crate::sim::equipment_inventory::clear_equipment_lot_origins_country;
use crate::sim::equipment_inventory::clear_named_garrison_country;
use crate::sim::exile_air::retire_exile_air_country;
use crate::sim::faction_membership::change_faction_membership;
use crate::sim::faction_theaters::clear_faction_theaters_country;
use crate::sim::intel_networks::clear_intel_network_country;
use crate::sim::intel_operation_effects::clear_intel_operation_effects_country;
use crate::sim::intel_preparation::clear_intel_preparation_country;
use crate::sim::intel_sources::clear_intel_source_country;
use crate::sim::intelligence_coordination::forget_intelligence_coordination_country;
use crate::sim::leader_role_expiry::clear_leader_role_expiries_country;
use crate::sim::leader_sickness::clear_country_leader_sickness;
use crate::sim::license_imports::reset_production_licensing;
use crate::sim::mio::reset_mios_of;
use crate::sim::missiles::reset_missiles_of;
use crate::sim::naval_assessment::clear_naval_strength_country;
use crate::sim::naval_condition::clear_naval_condition_country;
use crate::sim::naval_organization::clear_naval_organization_country;
use crate::sim::naval_refit_voyages::prune_naval_refit_voyages;
use crate::sim::naval_spotting::clear_naval_search_country;
use crate::sim::naval_support::prune_naval_support_wear;
use crate::sim::navy_role_grants::clear_navy_role_grants_for_characters;
use crate::sim::navy_role_removals::reconcile_navy_removal_after_source_reset;
use crate::sim::occupation_world_runtime::clear_occupation_runtime_country;
use crate::sim::operative_events::reset_operative_events;
use crate::sim::operative_lifecycle::reset_operative_lifecycle;
use crate::sim::operative_missions::clear_operative_mission_country;
use crate::sim::relations::reset_relations_of;
use crate::sim::sam_defence::clear_sam_defence_country;
use crate::sim::sea_refuel::clear_sea_refuel_country;
use crate::sim::special_projects::reset_special_projects_of;
use crate::sim::state_recruitment::move_recruitment_claims;
use crate::sim::supply_fairness::clear_supply_fairness_country;
use crate::sim::targeted_runtime_state::sync_targeted_projection;
use crate::sim::unit_doctrine_mastery::clear_theater_mastery_carry_country;
use crate::sim::volunteers::clear_volunteers_country;
use crate::sim::{NO_SLOT, NONE, World};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::sim) fn clear_dynamic_country_state(world: &mut World, c: u16) {
    let i = c as usize;
    clear_initial_country_state(world, c, i);
    let removed_divisions: BTreeSet<_> = world.divisions.iter().filter(|d| d.owner == c).map(|d| d.id).collect();
    let removed_wings: BTreeSet<_> = world.air.wings.iter().filter(|w| w.owner == c).map(|w| w.id).collect();
    clear_pre_unit_removal_state(world, c, i, &removed_wings);
    let removed_armies: BTreeSet<_> = world.army_command.armies.iter().filter(|a| a.owner == c).map(|a| a.id).collect();
    let removed_characters = world.people.characters.get(i).cloned().unwrap_or_default();
    clear_commerce_diplomacy_and_mios(world, c, i, &removed_divisions);
    clear_forces_and_naval_runtime(world, c, i, &removed_divisions, &removed_wings, &removed_armies);
    reset_country_domain_arrays(world, c, i);
    clear_bilateral_and_global_refs(world, c);
    clear_other_country_refs(world, c);
    clear_zones_characters_and_reconcile(world, c, i, removed_characters);
}

fn clear_initial_country_state(world: &mut World, c: u16, i: usize) {
    move_recruitment_claims(world, c, NONE);
    clear_country_leader_sickness(world, CountryId(c));
    clear_sea_refuel_country(world, CountryId(c));
    for row in &mut world.people.advisor_role_traits {
        if row.appointed_owner == Some(c) {
            row.appointed_owner = None;
        }
    }
    clear_country_collaboration(world, CountryId(c));
    forget_intelligence_coordination_country(world, CountryId(c));
    if let Some(rows) = world.statecraft.war_goals.wargoal_book.rows.get_mut(i) {
        rows.clear();
    }
    if let Some(untyped) = world.statecraft.war_goals.wargoal_book.untyped.get_mut(i) {
        untyped.clear();
    }
    world.combat.land_aa_receipts.retain(|r| r.owner != c);
    world.naval.fuel_activity.retain(|r| r.owner != c);
    if let Some(slot) = world.logistics.train_inventory.get_mut(i) {
        *slot = Default::default();
    }
    reset_script_event_sources(world, CountryId(c));
    if let Some(slot) = world.countries.elections.get_mut(i) {
        *slot = Default::default();
    }
    clear_dynamic_reservation_country(world, c);
    clear_design_template_bonus_country(world, c);
    if let Some(rules) = world.diplomacy.factions.rules.get_mut(i) {
        rules.clear();
    }
    if let Some(slot) = world.diplomacy.factions.joined_day.get_mut(i) {
        *slot = None;
    }
    world.diplomacy.factions.kicked_until.retain(|&(leader, member, _)| leader != c && member != c);
    clear_airborne_country(world, CountryId(c));
    world.naval.mine_runtime.clear(c);
    world.naval.navigation_runtime.clear(c);
    world.naval.hold_orders.retain(|_, o| o.owner != c);
    clear_leader_role_expiries_country(world, c);
    clear_sam_defence_country(world, CountryId(c));
    if let Some(slot) = world.countries.energy_priorities.get_mut(i) {
        *slot = None;
    }
    clear_supply_fairness_country(world, c);
    world.logistics.clear_hub_trucks_country(c);
    clear_theater_mastery_carry_country(world, c);
    clear_named_garrison_country(world, c);
    clear_faction_theaters_country(world, c);
    clear_equipment_lot_origins_country(world, CountryId(c));
    // Return travelling divisions before collecting ids that must be removed.
    crate::sim::raids::execution::reset_raids_of(world, CountryId(c));
    clear_volunteers_country(world, c);
    reset_operative_lifecycle(world, CountryId(c));
    clear_intel_preparation_country(world, CountryId(c));
    clear_operative_mission_country(world, CountryId(c));
    reset_operative_events(world, CountryId(c));
    clear_air_hour_country(world, c);
    retire_exile_air_country(world, c);
    clear_naval_search_country(world, c);
    clear_naval_condition_country(world, c);
    world.event_queue.pending_hourly_events.retain(|&(_, _, owner, from)| owner != c && from != c);
    reset_captured_army_leaders_of(world, CountryId(c));
    world
        .naval
        .carrier_battle_decks
        .retain(|r| world.naval.runtime.ship(crate::naval_ship_runtime::ShipId(r.ship)).is_some_and(|s| s.owner != c));
    // Preserve globally unique design definitions: captured/transferred
    // equipment abroad may still refer to them. They are retired locally.
    if let Some(designs) = world.equipment.equipment_designs.get_mut(i) {
        for design in designs {
            design.obsolete = true;
            design.retired = true;
        }
    }
}

fn clear_pre_unit_removal_state(world: &mut World, c: u16, i: usize, removed_wings: &BTreeSet<u32>) {
    world.air.wing_flights.retain(|r| r.owner != c);
    world.logistics.airport_fuel_buffers.retain(|r| r.owner != c);
    // Unit IDs are global. Keep their consumed/lost history when a dynamic
    // country slot is recycled, while its replacement inherits no store.
    for fuel in world.logistics.unit_fuel_buffers.iter_mut().filter(|r| r.owner == c) {
        fuel.lost_micro += fuel.stored_micro;
        fuel.stored_micro = 0;
    }
    for fuel in world.logistics.repair_ship_fuel.iter_mut().filter(|r| r.owner == c) {
        fuel.lost_micro += fuel.stored_micro;
        fuel.stored_micro = 0;
    }
    world.naval.carrier_recoveries.retain(|r| r.owner != c);
    clear_intel_source_country(world, CountryId(c));
    clear_intel_operation_effects_country(world, CountryId(c));
    clear_intel_network_country(world, CountryId(c));
    world.army_command.army_ability_activations.retain(|a| a.owner != c);
    reset_missiles_of(world, CountryId(c));
    world.commerce.lend_lease.lend_lease_shipments.retain(|s| s.sender != c && s.receiver != c);
    world.air.wing_experience.retain(|r| !removed_wings.contains(&r.wing));
    world.naval.carrier_air_wings.retain(|r| !removed_wings.contains(&r.wing));
    if let Some(slot) = world.air.fuel_carry.get_mut(i) {
        *slot = 0;
    }
    world.air.recon_intel.retain(|r| r.observer != c && r.target != c);
    world.air.recon_spots.retain(|r| r.observer != c && r.target != c);
    world.naval.air_recon_spots.retain(|r| r.observer != c && r.target != c);
}

fn clear_commerce_diplomacy_and_mios(world: &mut World, c: u16, i: usize, removed_divisions: &BTreeSet<u32>) {
    reset_special_projects_of(world, c);
    for reward in &mut world.countries.equipment_rewards {
        if reward.country == c {
            reward.retired = true;
        }
    }
    world.divisions.retain(|d| d.owner != c);
    world.army_command.army_hq_deployments.retain(|r| r.owner != c);
    world.army_command.land_reserve_front.retain(|&(id, _)| !removed_divisions.contains(&id));
    world.people.exile.escapes.retain(|e| e.division.owner != c);
    world.people.attaches.retain(|&(s, r)| s != c && r != c);
    world.commerce.lend_lease.lend_leases.retain(|l| l.sender != c && l.receiver != c);
    world.logistics.transit.transport_sorties.retain(|s| s.owner != c);
    world.experience.unit_mastery_daily.retain(|s| s.country != c);
    world.research.doctrines.doctrine_mastery_banks.retain(|s| s.owner != c);
    world.research.doctrines.mastery_effects.retain(|s| s.owner != c);
    world.commerce.lend_lease.lend_lease_origins.retain(|p| p.receiver != c);
    world.commerce.lend_lease.named_lend_lease_xp_carry.retain(|p| p.sender != c);
    for pool in &mut world.commerce.lend_lease.lend_lease_origins {
        pool.origins.retain(|o| o.sender != c);
    }
    world.commerce.lend_lease.lend_lease_origins.retain(|p| !p.origins.is_empty());
    world.commerce.equipment_market.licenses.retain(|l| l.licensor != c && l.licensee != c);
    reset_production_licensing(world, CountryId(c));
    if let Some(designs) = world.naval.historical_designs.get_mut(i) {
        for record in designs {
            record.retired = true;
            record.obsolete = true;
        }
    }
    world.air.air_service.aces.retain(|a| a.owner != c);
    world.commerce.equipment_market.equipment_offers.retain(|o| o.seller != c);
    world.commerce.equipment_market.purchase_contracts.retain(|p| p.buyer != c && p.seller != c);
    world.commerce.equipment_market.equipment_subsidies.retain(|s| s.country != c);
    world.diplomacy.embargoes.retain(|&(a, b)| a != c && b != c);
    world.diplomacy.market_access.retain(|&(a, b)| a != c && b != c);
    world.war.conflicts.border_wars.retain(|w| w.attacker.country != c && w.defender.country != c);
    reset_relations_of(world, c);
    world.equipment.template_locks.retain(|&(o, _)| o != c);
    world.equipment.country_template_locks.retain(|&o| o != c);
    let old_mio_keys = world.production.mio.mios.iter().map(|m| (m.country, m.org)).collect::<Vec<_>>();
    reset_mios_of(world, CountryId(c));
    let new_mio_ids = world
        .production
        .mio
        .mios
        .iter()
        .enumerate()
        .map(|(index, m)| ((m.country, m.org), aoww_types::cast::to_u32(index)))
        .collect::<BTreeMap<_, _>>();
    world.script_vars.event_targets.retain_mut(|(kind, _, id)| {
        if *kind != 3 {
            return true;
        }
        let Some(&key) = old_mio_keys.get(*id as usize) else {
            return false;
        };
        if key.0 == c {
            return false;
        }
        if let Some(&index) = new_mio_ids.get(&key) {
            *id = index;
            true
        } else {
            false
        }
    });
}

fn clear_forces_and_naval_runtime(
    world: &mut World,
    c: u16,
    i: usize,
    removed_divisions: &BTreeSet<u32>,
    removed_wings: &BTreeSet<u32>,
    removed_armies: &BTreeSet<u32>,
) {
    world.air.wings.retain(|w| w.owner != c);
    crate::sim::air_wing_names::reconcile_air_wing_names(world);
    world.naval.fleet_registry.fleets.retain(|f| f.owner != c);
    world.army_command.armies.retain(|a| a.owner != c);
    for army in &mut world.army_command.armies {
        army.divisions.retain(|id| !removed_divisions.contains(id));
    }
    world.army_command.army_groups.retain(|a| a.owner != c);
    for group in &mut world.army_command.army_groups {
        group.armies.retain(|id| !removed_armies.contains(id));
    }
    world.army_command.battle_plans.retain(|p| p.owner != c);
    world.air.invasions.retain(|p| p.owner != c);
    world.air.supply_drops.retain(|p| p.owner != c);
    world.equipment.equipment_conversions.retain(|p| p.owner != c);
    world.naval.invasions.retain(|p| p.owner != c);
    world.logistics.transit.sailings.retain(|p| p.owner != c);
    world.naval.sea_shipments.retain(|s| s.owner != c && s.seller != c);
    world.naval.sea_supply_shipments.retain(|s| s.owner != c);
    if world.naval.sea_supply_shipments.is_empty() {
        world.naval.sea_supply_day = u32::MAX;
    }
    world.naval.sailing_routes.retain(|id, _| world.logistics.transit.sailings.iter().any(|s| s.division == *id));
    world.naval.sea_trade_routes.retain(|&(a, b), _| a != c && b != c);
    world.logistics.transit.paradrops.retain(|p| !removed_divisions.contains(&p.division));
    world.logistics.transit.landings.retain(|p| !removed_divisions.contains(&p.division));
    world.logistics.transit.lifts.retain(|p| !removed_wings.contains(&p.wing));
    world.army_command.front_line.retain(|id| !removed_divisions.contains(id));
    world.equipment.equipment_deficits.retain(|id, _| !removed_divisions.contains(id));
    world.equipment.named_inventory.divisions.retain(|id, _| !removed_divisions.contains(id));
    if let Some(slot) = world.equipment.named_inventory.stock.get_mut(i) {
        *slot = Default::default();
    }
    if let Some(slot) = world.equipment.named_inventory.captured.get_mut(i) {
        *slot = Default::default();
    }
    world.equipment.equipment_policies.retain(|p| p.owner != c);
    let mut service = world.air.air_service.aircraft_service.snapshot();
    service.stock.retain(|s| s.owner != c);
    service.wings.retain(|w| w.owner != c);
    if let Ok(restored) = crate::aircraft_service_runtime::AircraftServiceLedger::restore(service) {
        world.air.air_service.aircraft_service = restored;
    }
    world.naval.repair_paused.retain(|id| world.naval.runtime.ship(crate::naval_ship_runtime::ShipId(*id)).is_some_and(|s| s.owner != c));
    world.naval.work.retain(|work| work.owner != c);
    world.naval.port_repair_policies.retain(|_, policy| policy.owner != c);
    world.naval.fleet_repair_policies.retain(|_, policy| policy.owner != c);
    world.naval.repair_returns.retain(|_, voyage| voyage.owner != c);
    world.naval.transfer_voyages.retain(|_, voyage| voyage.owner != c);
    world.naval.refit_voyages.retain(|_, voyage| voyage.owner != c);
    if let Some(designs) = world.naval.designs.get_mut(i) {
        for design in designs {
            design.obsolete = true;
            design.retired = true;
        }
    }
    if let Some(slot) = world.naval.repair_limits.get_mut(i) {
        *slot = u32::MAX;
    }
    if let Some(slot) = world.naval.dockyards_used.get_mut(i) {
        *slot = 0;
    }
    world.naval.runtime.remove_country(c);
    prune_naval_support_wear(world);
    world.naval.fuel_activity.retain(|r| r.kind != 1 || world.naval.runtime.ship(crate::naval_ship_runtime::ShipId(r.id)).is_some());
    prune_naval_refit_voyages(world);
    world.naval.fleets.retain(|engine, _| world.naval.fleet_registry.fleets.iter().any(|f| f.id == *engine));
    world.naval.battles.retain(|b| !b.sides.iter().any(|s| s.ships.iter().any(|ship| ship.owner == c)));
    let mut recruits = world.intel.recruitment.snapshot();
    recruits.pool.entries.retain(|e| e.country != c);
    recruits.in_flight.retain(|e| e.country != c);
    recruits.delivered.retain(|e| e.country != c);
    if let Ok(restored) = crate::operative_recruitment_runtime::OperativeRecruitmentRuntime::restore(
        recruits,
        Some(aoww_types::cast::to_u16(world.st.n_countries)),
    ) {
        world.intel.recruitment = restored;
    }
}

fn reset_country_domain_arrays(world: &mut World, c: u16, i: usize) {
    change_faction_membership(world, c, None);
    aoww_sim_politics::country_reset::reset_country_domain_arrays(world, i);
    world.wars.end_all(c);
    crate::sim::peace::war_coalitions::prune_war_coalitions(world);
    world.naval.ai_naval_staging.retain(|r| r.owner != c);
    world.army_command.ai_airborne_operations.remove(&c);
    clear_naval_strength_country(world, c);
    crate::sim::war_goal_origins::clear_war_goal_origins_of(world, CountryId(c));
}

fn clear_bilateral_and_global_refs(world: &mut World, c: u16) {
    // Bilateral/global references must not silently bind to the next
    // country that borrows the same numeric tag.
    for state in 0..world.state_grid.state_cores.len() {
        crate::sim::world_map_state::set_state_core(world, state, CountryId(c), false);
    }
    clear_occupation_runtime_country(world, CountryId(c));
    for claims in &mut world.state_grid.state_claims {
        claims.retain(|&owner| owner != c);
    }
    for s in 0..world.occupation.state_compliance_owner.len() {
        if world.occupation.state_compliance_owner.get(s).copied() == Some(c)
            && let Some(&owner) = world.state_owner.get(s)
            && let Some(slot) = world.occupation.state_compliance_owner.get_mut(s)
        {
            *slot = owner.raw();
        }
    }
    world.occupation.occupation_policies.retain(|&(a, b, _)| a != c && b != c);
    world.occupation.resistance_country.retain(|&(_, owner)| owner != c);
    world.occupation.resistance_mods.retain(|r| r.occupier != c && r.occupied != c);
    world.occupation.resistance_rules.retain(|r| r.occupier != c && r.occupied != c);
    world.script_vars.flag_info.retain(|(kind, owner, _), _| *kind != 0 || *owner != c as u32);
    world.script_vars.event_targets.retain(|&(kind, _, owner)| kind != 0 || owner != c as u32);
    world.politics.timed_ideas.retain(|&(owner, _, _)| owner != c);
    world.diplomacy.opinions.modifiers.retain(|&(a, b, _)| a != c && b != c);
    world.diplomacy.opinions.expiry.retain(|&(a, b, _, _)| a != c && b != c);
    world.diplomacy.opinions.started.retain(|&(a, b, _, _)| a != c && b != c);
    world.diplomacy.opinions.amounts.retain(|r| r.from != c && r.to != c);
    world.diplomacy.military_access.retain(|&(a, b)| a != c && b != c);
    world.diplomacy.non_aggression.retain(|&(a, b, _, _)| a != c && b != c);
    world.diplomacy.truces.retain(|&(a, b, _, _)| a != c && b != c);
    world.occupation.compliance_memory.retain(|&(_, occupier, _)| occupier != c);
    world.commerce.trade.routes.retain(|&(a, b), _| a != c && b != c);
    world.diplomacy.pending_diplomacy.retain(|r| r.from != c && r.to != c);
    world.diplomacy.diplomacy_outcomes.retain(|r| r.from != c && r.to != c);
    world.event_queue.pending_events.retain(|&(_, _, owner, from)| owner != c && from != c);
    world.war.war_log.retain(|w| w.a != c && w.b != c);
    world.statecraft.world_tension.tension_log.retain(|entry| entry.a != c && entry.b != c);
    world.war.peace_pending.retain(|p| p.defeated != c && p.winner != c);
    world.war.conflicts.civil_war_targets.retain(|&(a, b)| a != c && b != c);
    world.war.conflicts.civil_wars.retain(|w| w.parent != c && w.revolter != c);
    world.event_queue.events.retain(|e| match e {
        crate::country_ai::Event::War { attacker, defender, .. } => *attacker != c && *defender != c,
        crate::country_ai::Event::Justify { country, target, .. } => *country != c && *target != c,
        crate::country_ai::Event::Guarantee { guarantor, attacker, defender, .. } => *guarantor != c && *attacker != c && *defender != c,
        crate::country_ai::Event::CallToArms { caller, ally, enemy, .. } => *caller != c && *ally != c && *enemy != c,
        crate::country_ai::Event::Capitulation { country, annexed_by, .. } => *country != c && *annexed_by != c,
        crate::country_ai::Event::Peace { a, b, .. } => *a != c && *b != c,
        crate::country_ai::Event::Focus { country, .. }
        | crate::country_ai::Event::Tech { country, .. }
        | crate::country_ai::Event::EventAnswered { country, .. } => *country != c,
    });
}

fn clear_other_country_refs(world: &mut World, c: u16) {
    for other in 0..world.st.n_countries {
        if let Some(row) = world.diplomacy.guarantees.get_mut(other) {
            row.retain(|&target| target != c);
        }
        if let Some(row) = world.statecraft.war_goals.wargoals.get_mut(other) {
            row.retain(|&target| target != c);
        }
        world.statecraft.war_goals.wargoal_book.remove_target(other, c);
        if world.statecraft.war_goals.justifying.get(other).is_some_and(|j| j.is_some_and(|(target, _)| target == c))
            && let Some(slot) = world.statecraft.war_goals.justifying.get_mut(other)
        {
            *slot = None;
        }
        if world.diplomacy.subjects.overlord.get(other).copied().flatten() == Some(c) {
            if let Some(slot) = world.diplomacy.subjects.overlord.get_mut(other) {
                *slot = None;
            }
            if let Some(slot) = world.diplomacy.subjects.autonomy_state.get_mut(other) {
                *slot = "autonomy_free".into();
            }
            if let Some(slot) = world.diplomacy.subjects.autonomy_freedom.get_mut(other) {
                *slot = 0;
            }
            if let Some(slot) = world.diplomacy.subjects.autonomy_freedom_remainder.get_mut(other) {
                *slot = 0;
            }
            if let Some(slot) = world.diplomacy.subjects.autonomy_level_changed_day.get_mut(other) {
                *slot = world.day;
            }
        }
        // The invested manpower stays with this training unit. After its
        // source country dissolves, cancellation refunds its host rather
        // than a future borrower of the same tag; no equipment is lost.
        if let Some(trainings) = world.training_state.training.get_mut(other) {
            for training in trainings {
                if training.colonial_from == Some(c) {
                    training.colonial_from = None;
                    training.subject_manpower = 0;
                }
            }
        }
        if world.diplomacy.factions.leader.get(other).copied().flatten() == Some(c) {
            change_faction_membership(world, aoww_types::cast::to_u16(other), None);
            if let Some(slot) = world.diplomacy.factions.joined_day.get_mut(other) {
                *slot = None;
            }
        }
        if let Some(trades) = world.commerce.trade.trades.get_mut(other) {
            trades.retain(|t| t.seller != c);
        }
        if let Some(events) = world.event_queue.player_events.get_mut(other) {
            events.retain(|&(_, from)| from != c);
        }
        if let Some(active) = world.statecraft.targeted.active.get_mut(other) {
            active.retain(|a| a.target != crate::targeted_decision_candidates::TargetId::Country(c));
        }
        if let Some(runtime) = world.statecraft.targeted.runtime.get_mut(other) {
            runtime.retain(|a| a.target != crate::targeted_decision_candidates::TargetId::Country(c));
        }
        if let Some(taken) = world.statecraft.targeted.taken.get_mut(other) {
            taken.retain(|(_, _, t)| *t != crate::targeted_decision_candidates::TargetId::Country(c));
        }
        if let Some(uses) = world.statecraft.targeted.uses.get_mut(other) {
            uses.retain(|u| u.target != crate::targeted_decision_candidates::TargetId::Country(c));
        }
        sync_targeted_projection(world, CountryId(aoww_types::cast::to_u16(other)));
        if let Some(Some(agency)) = world.people.agency.get_mut(other) {
            agency.networks.retain(|&(target, _)| target != c);
            agency.collaboration.retain(|&(target, _)| target != c);
            agency.decryption.retain(|&(target, _)| target != c);
            agency.ciphers.retain(|p| p.target != c);
            agency.operations.retain(|o| o.target != c);
            for operative in &mut agency.operatives {
                if operative.captured == Some(c) {
                    operative.captured = None;
                    operative.days_left = 0;
                    operative.ready = true;
                }
            }
        }
    }
}

fn clear_zones_characters_and_reconcile(world: &mut World, c: u16, i: usize, removed_characters: BTreeSet<String>) {
    for zone in world.war.zones.cas.iter_mut().chain(world.war.zones.bombers.iter_mut()) {
        if let Some(slot) = zone.get_mut(i) {
            *slot = 0;
        }
    }
    for zone in
        world.war.zones.naval_presence.iter_mut().chain(world.war.zones.raiders.iter_mut()).chain(world.war.zones.escorts.iter_mut())
    {
        if let Some(slot) = zone.get_mut(i) {
            *slot = 0;
        }
    }
    for dominant in world.war.zones.air_superiority.iter_mut().chain(world.war.zones.naval_supremacy.iter_mut()) {
        if dominant.is_some_and(|(owner, _)| owner == c) {
            *dominant = None;
        }
    }
    for owner in &mut world.logistics.hub_motorization_owner {
        if *owner == c {
            *owner = NONE;
        }
    }
    for (p, owner) in world.logistics.hub_motorization_owner.iter().enumerate() {
        if *owner == NONE
            && let Some(slot) = world.logistics.hub_motorization.get_mut(p)
        {
            *slot = 0;
        }
    }
    if world.session.human_country == Some(c) {
        world.session.human_country = None;
    }
    if world.event_queue.script_from == c {
        world.event_queue.script_from = NONE;
    }
    // Character state belongs to a stable character ID, not to the numeric
    // country slot. Only erase it when no surviving country recruits it.
    for character in removed_characters {
        if world.people.characters.iter().any(|set| set.contains(&character)) {
            continue;
        }
        world.people.traits_added.retain(|key, _| key.split('@').next() != Some(character.as_str()));
        world.people.traits_removed.retain(|key, _| key.split('@').next() != Some(character.as_str()));
        world.people.advisor_role_traits.retain(|row| row.character != character);
        if let Some(at) = world.people.character_data.characters.iter().position(|ch| ch.id == character) {
            clear_navy_role_grants_for_characters(world, &BTreeSet::from([aoww_types::cast::to_u32(at)]));
            reconcile_navy_removal_after_source_reset(world, aoww_types::cast::to_u32(at));
            if let Some(flags) = world.people.character_flags.get_mut(at) {
                flags.clear();
            }
            world.script_vars.flag_info.retain(|(kind, id, _), _| *kind != 2 || *id != aoww_types::cast::to_u32(at));
            world.script_vars.event_targets.retain(|&(kind, _, id)| kind != 2 || id != aoww_types::cast::to_u32(at));
            world.people.leader_progress.retain(|p| p.character != aoww_types::cast::to_u32(at));
            world.naval.navy_leader_progress.retain(|p| p.character != aoww_types::cast::to_u32(at));
        }
    }
    for battle in &mut world.combat.tactics.land_tactics {
        if battle.as_ref().is_some_and(|b| b.attacker_country == c || b.defender_country == c) {
            *battle = None;
        }
    }
    world.combat.order_fields.clear();
    for d in &mut world.divisions {
        d.order_slot = NO_SLOT;
    }
    crate::sim::world_country::refresh_country_mods_of(world, c);
    reconcile_border_hour_units(world);
    clear_naval_organization_country(world, CountryId(c));
    crate::sim::world_army::rebuild_front(world);
}
