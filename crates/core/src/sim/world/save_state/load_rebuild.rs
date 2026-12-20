//! Everything a load does to the world besides decoding the save, in one place.
//!
//! A save can be loaded over any world built from the same game data: a fresh
//! start, or a game that has already played on. The result must not depend on
//! which. Three steps make sure of that, in this order:
//!
//! 1. [reset_before_decode]: fields whose old value could leak into the load are
//!    set to their empty value before the save is read.
//! 2. [rebuild_after_decode]: state derived from what the save restored is
//!    recomputed, right after the save's own structural checks.
//! 3. [rebuild_after_validation]: the supply seeds are rebuilt once every check
//!    has passed, and the transient supply caches start cold.
//!
//! The save sections themselves also start a few caches cold when they begin to
//! read (`sections::state_all_with_tech_count`), so a bare decode in tests gets
//! them too.
//!
//! [reset_before_decode] names every field of the structs it touches. Adding a
//! field to one of them does not compile until it is listed here: reset it if
//! the save does not restore it in full, or bind it to `_` if the save sections
//! decode it or the simulation recomputes it before reading it.

use super::World;
use crate::sim::supply::seeds::rail_capacity_to_hubs;
use crate::sim::world_country::{refresh_country_mods, refresh_line_costs, refresh_template_combat};
use crate::sim::world_map_state::refresh_infra;
use aoww_economy::trade::TradeState;
use aoww_world::{ArmyCommandState, BuildingState, Commerce, IntelState, LogisticsState, NavalState, PeopleState, StrategicWeaponsState};
use std::collections::BTreeMap;

/// Step 1. Runs on the staged copy, before the header is read.
///
/// Two kinds of field are reset. Transient caches the save never holds (the
/// supply network, land and sea trade routes, the fuel reach epoch) start empty.
/// The saved fields listed here start empty as well, so nothing that runs before
/// their own section is read can see the target world's old values.
pub(super) fn reset_before_decode(w: &mut World) {
    let World {
        st: _,
        day: _,
        controller: _,
        supply: _,
        logistics,
        combat: _,
        state_owner: _,
        occupation: _,
        resources: _,
        buildings,
        divisions: _,
        wars: _,
        war: _,
        alive: _,
        capital: _,
        politics: _,
        experience: _,
        air: _,
        pools: _,
        naval,
        focus: _,
        script_vars: _,
        diplomacy: _,
        strategic,
        people,
        intel,
        production: _,
        training_state: _,
        commerce,
        event_queue: _,
        research: _,
        equipment: _,
        army_command,
        countries: _,
        state_grid: _,
        session: _,
        statecraft: _,
    } = w;

    let LogisticsState {
        transit: _,
        supply_demand: _,
        supply_ratio: _,
        hub_supply: _,
        train_need: _,
        railway_start: _,
        railway_adj: _,
        railway_levels: _,
        railway_damage: _,
        railway_conversion_cooldown: _,
        hub_motorization: _,
        hub_motorization_owner: _,
        supply_network_cache,
        supply_fairness_runtime: _,
        hub_truck_allocations: _,
        airport_fuel_buffers,
        logistics_buildings,
        unit_fuel_buffers,
        unit_fuel_last_hour,
        repair_ship_fuel,
        fuel_reach_epoch,
        // Started cold by the save sections and again by step 3.
        supply_rail_cache: _,
        truck_wear: _,
        train_inventory: _,
        train_loss_carry: _,
        supply_disruption: _,
        railway_spill_carry: _,
        railway_controller_snapshot: _,
        rail_connected: _,
    } = logistics;
    *supply_network_cache = Default::default();
    airport_fuel_buffers.clear();
    logistics_buildings.clear();
    unit_fuel_buffers.clear();
    repair_ship_fuel.clear();
    *unit_fuel_last_hour = None;
    *fuel_reach_epoch = 0;

    let PeopleState {
        exile: _,
        captured_army_leaders: _,
        next_army_capture_id: _,
        leader_progress: _,
        generated_leaders: _,
        leader_roles: _,
        traits_added: _,
        traits_removed: _,
        characters: _,
        character_flags: _,
        country_leaders: _,
        leader_roster: _,
        unit_medals_awarded: _,
        agency: _,
        character_data: _,
        attaches: _,
        advisor_role_traits: _,
        leader_role_expiries: _,
        leader_sickness,
        timed_unit_leader_traits: _,
    } = people;
    *leader_sickness = Default::default();

    let Commerce { trade, lend_lease: _, equipment_market: _ } = commerce;
    let TradeState {
        trades: _,
        trade_manual: _,
        res_production: _,
        res_need: _,
        res_shortage: _,
        res_imported: _,
        res_exported: _,
        routes,
    } = trade;
    routes.clear();

    let NavalState {
        fleet_registry: _,
        air_recon_spots: _,
        air_recon_last_hour: _,
        invasions: _,
        progress: _,
        search_runtime: _,
        fuel_activity: _,
        designs: _,
        historical_designs: _,
        history_start_day: _,
        name_reservations: _,
        mastery_last_hour: _,
        port_repair_policies: _,
        fleet_repair_policies: _,
        fleet_aggression: _,
        strength_observations: _,
        repair_returns: _,
        transfer_voyages,
        hold_orders,
        refit_voyages: _,
        repair_return_last_hour: _,
        runtime: _,
        fleets: _,
        battles: _,
        engagements: _,
        work: _,
        equipment_snapshots: _,
        repair_limits: _,
        repair_paused: _,
        dockyards_used: _,
        organization: _,
        condition_runtime: _,
        support_runtime: _,
        mine_runtime: _,
        navigation_runtime: _,
        ai_naval_staging: _,
        sea_shipments: _,
        sea_supply_shipments,
        sea_refuel_runtime: _,
        sea_supply_day,
        sea_supply_funded,
        sailing_routes: _,
        sea_trade_routes,
        carrier_air_wings: _,
        carrier_battle_decks: _,
        carrier_recoveries,
        // Started cold by the save sections; cloning the world empties it too.
        naval_search_stats_cache: _,
        // Cloning the world empties these derived design caches.
        naval_design_fuel: _,
        composed_designs: _,
        navy_leader_progress: _,
        generated_navy_leaders: _,
        navy_role_grants: _,
        navy_role_grant_timers: _,
        navy_role_removals: _,
    } = naval;
    sea_trade_routes.clear();
    sea_supply_shipments.clear();
    *sea_supply_day = u32::MAX;
    sea_supply_funded.clear();
    transfer_voyages.clear();
    hold_orders.clear();
    carrier_recoveries.clear();

    let IntelState {
        recruitment: _,
        operative_lifecycle: _,
        preparation,
        operative_mission_state,
        operative_event_state: _,
        source_pools,
        effects,
        network_state,
        coordination,
    } = intel;
    *preparation = Default::default();
    *coordination = Default::default();
    *operative_mission_state = Default::default();
    source_pools.clear();
    *effects = Default::default();
    *network_state = Default::default();

    let ArmyCommandState {
        next_div_id: _,
        armies: _,
        next_army_id: _,
        army_groups: _,
        next_army_group_id: _,
        battle_plans: _,
        next_plan_id: _,
        front_line: _,
        preferred_tactics: _,
        ai_airborne_operations: _,
        army_ability_activations,
        land_reserve_front: _,
        land_reserve_battles: _,
        army_hq_deployments: _,
        volunteer_deployments: _,
        next_faction_theater_id: _,
        theater_mastery_carry: _,
        // Each entry is keyed by the railway and border it was computed for.
        theatre_distance_cache: _,
    } = army_command;
    army_ability_activations.clear();

    let StrategicWeaponsState {
        special_projects: _,
        nuclear_stock: _,
        nuclear_reactors: _,
        nuclear_production: _,
        nuclear_strikes: _,
        nuclear_history: _,
        nuclear_building_damage: _,
        missile_lend_lease_origins,
        missile_stock,
        sam_defence_launchers: _,
        sam_defence_policies: _,
        sam_interception_attempts: _,
        missile_launchers,
        missile_strikes,
        missile_history,
        next_nuclear_strike_id: _,
        next_missile_launcher_id,
        next_missile_strike_id,
    } = strategic;
    missile_lend_lease_origins.clear();
    missile_stock.iter_mut().for_each(BTreeMap::clear);
    missile_launchers.clear();
    *next_missile_launcher_id = 1;
    missile_strikes.clear();
    missile_history.clear();
    *next_missile_strike_id = 1;

    let BuildingState {
        infra_damage: _,
        land_forts: _,
        land_fort_damage: _,
        coastal_forts: _,
        state_air_base: _,
        state_anti_air: _,
        state_radar: _,
        state_civ: _,
        state_mil: _,
        state_civ_damage: _,
        state_mil_damage: _,
        state_dock: _,
        offsite_buildings: _,
        state_refinery: _,
        infra_bonus: _,
        // Rebuilt from `infra_bonus` and `infra_damage` by step 2.
        infra_eff: _,
        supply_drop: _,
        local_supply: _,
        state_extra_slots: _,
        catalog_buildings: _,
        catalog_construction: _,
        state_rocket_sites,
        state_energy_infrastructure,
        state_industrial_infrastructure,
    } = buildings;
    state_rocket_sites.fill(0);
    state_energy_infrastructure.fill(0);
    state_industrial_infrastructure.fill(0);
}

/// Step 2. Runs once the save is decoded and the divisions' provinces and the
/// capitals are known to be valid, because these rebuilds index province tables
/// by them. It runs before the remaining checks, at the point where the load
/// has always run it.
pub(super) fn rebuild_after_decode(w: &mut World) {
    refresh_infra(w);
    w.event_queue.script_reward_failures.clear();
    refresh_country_mods(w);
    refresh_line_costs(w);
    refresh_template_combat(w);
}

/// Step 3. Runs after every check has passed.
pub(super) fn rebuild_after_validation(w: &mut World) {
    // Supply and connection flags are the saved day's projection. Late
    // movement, research or losses can change the next export budget;
    // loading must not turn that into an extra supply tick. Rebuild the
    // unsaved hub/train caches only after infra and template modifiers
    // are restored, retaining the persisted connection snapshot.
    let saved_connections = w.logistics.rail_connected.clone();
    rail_capacity_to_hubs(w);
    w.logistics.rail_connected = saved_connections;
    // The rebuild above may populate the rail cache; loaded worlds start cold.
    w.logistics.supply_rail_cache = Default::default();
    w.logistics.supply_network_cache = Default::default();
}
