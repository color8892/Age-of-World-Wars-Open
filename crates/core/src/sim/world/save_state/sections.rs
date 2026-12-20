use super::super::{Bin, World};
#[path = "sections/cross_domain.rs"]
mod cross_domain;
#[path = "sections/domains.rs"]
mod domains;
use crate::script::effects_extra::state_event_targets;
use crate::script::event_sources::state_event_sources;
use crate::script::event_timing::state_hourly_events;
use crate::script::variables::world::state_global_variables;
use crate::sim::CountryId;
use crate::sim::aces::state_aces;
use crate::sim::advisor_traits::advisor_trait_book_valid;
use crate::sim::advisor_traits::state_advisor_trait_roles;
use crate::sim::ai_airborne::state_ai_airborne;
use crate::sim::ai_naval::state_ai_naval_staging;
use crate::sim::air_defense::state_air_defense;
use crate::sim::air_hour_runtime::state_air_hour_runtime;
use crate::sim::air_recon::state_air_recon;
use crate::sim::air_recon::state_scouts;
use crate::sim::air_reinforcement::state_air_reinforcement;
use crate::sim::air_training::state_air_flights;
use crate::sim::air_transport::state_air_transport;
use crate::sim::air_volunteers::state_air_volunteers;
use crate::sim::air_wing_names::state_air_wing_names;
use crate::sim::airborne_flight::validate_airborne_runtime_actual;
use crate::sim::aircraft_designs::aircraft_design_profiles_valid;
use crate::sim::aircraft_designs::state_aircraft_design_profiles;
use crate::sim::aircraft_service::operations::aircraft_origins_valid;
use crate::sim::aircraft_service::transfers::state_aircraft_service;
use crate::sim::airport_fuel::state_airport_fuel;
use crate::sim::army_abilities::army_abilities_valid;
use crate::sim::army_abilities::state_army_abilities;
use crate::sim::army_hq::army_hq_valid;
use crate::sim::army_hq::state_army_hq;
use crate::sim::attache::state_attaches;
use crate::sim::battle_capture::state_front_line;
use crate::sim::bombing_budget::state_bombing_runtime;
use crate::sim::border_war::border_hour_state_valid;
use crate::sim::border_war::state_border_wars;
use crate::sim::branch_doctrine_mastery::branch_doctrine_mastery_valid;
use crate::sim::branch_doctrine_mastery::state_branch_doctrine_mastery;
use crate::sim::branch_experience::state_branch_experience;
use crate::sim::captured_army_leaders::state_captured_army_leaders;
use crate::sim::carrier_aircraft::state_carrier_air_wings;
use crate::sim::carrier_battle::state_carrier_battle_decks;
use crate::sim::carrier_recovery::state_carrier_recoveries;
use crate::sim::catalog_buildings::state_catalog_buildings;
use crate::sim::character_traits::state_character_traits;
use crate::sim::civil_war::dynamic_reservations_valid;
use crate::sim::civil_war::state_dynamic_reservations;
use crate::sim::cosmetic_tags::state_cosmetic_tags;
use crate::sim::country_collaboration::state_country_collaboration;
use crate::sim::data_configuration::state_data_configuration;
use crate::sim::decision_lifecycle::state_decision_cooldowns;
use crate::sim::design_template_bonuses::design_template_bonuses_valid;
use crate::sim::design_template_bonuses::state_design_template_bonuses;
use crate::sim::direct_state_modifiers::state_direct_modifiers;
use crate::sim::elections::state_elections;
use crate::sim::energy::state_energy_priorities;
use crate::sim::equipment_bonuses::state_equipment_rewards;
use crate::sim::equipment_conversion::equipment_conversions_valid;
use crate::sim::equipment_conversion::state_equipment_conversions;
use crate::sim::equipment_designs::equipment_designs_valid;
use crate::sim::equipment_inventory::equipment_lot_origins_valid;
use crate::sim::equipment_inventory::full_world_batch_properties_valid;
use crate::sim::equipment_readiness::state_equipment_deficits;
use crate::sim::exile::state_exiles;
use crate::sim::exile::state_generated_leaders;
use crate::sim::exile_air::exile_air_valid;
use crate::sim::exile_air::state_exile_air;
use crate::sim::faction_doctrine_sharing::state_faction_mastery_sharing;
use crate::sim::faction_membership::state_faction_rules;
use crate::sim::faction_theaters::faction_theaters_valid;
use crate::sim::faction_theaters::state_faction_theaters;
use crate::sim::generated_navy_leaders::generated_navy_leaders_valid;
use crate::sim::hub_trucks::hub_trucks_valid;
use crate::sim::hub_trucks::state_hub_trucks;
use crate::sim::idea_lifecycle::state_timed_ideas;
use crate::sim::intel_networks::state_intel_networks;
use crate::sim::intel_operation_effects::state_intel_operation_effects;
use crate::sim::intel_preparation::state_intel_preparation;
use crate::sim::intel_sources::state_intel_sources;
use crate::sim::intelligence_coordination::state_intelligence_coordination;
use crate::sim::land_anti_air::land_aa_receipts_valid;
use crate::sim::land_anti_air::state_land_aa_receipts;
use crate::sim::land_reserves::state_land_reserves;
use crate::sim::land_tactics::state_land_tactics;
use crate::sim::leader_role_expiry::state_leader_role_expiries;
use crate::sim::leader_sickness::leader_sickness_identity_valid;
use crate::sim::leader_sickness::state_leader_sickness;
use crate::sim::leader_traits::state_leader_roster;
use crate::sim::leaders::state_leader_roles;
use crate::sim::leaders::state_province_modifiers;
use crate::sim::lend_lease::lend_lease_state_valid;
use crate::sim::lend_lease::state_lend_leases;
use crate::sim::lend_lease_experience::named_lend_lease_xp_valid;
use crate::sim::lend_lease_experience::state_lend_lease_origins;
use crate::sim::lend_lease_experience::state_named_lend_lease_xp;
use crate::sim::lend_lease_missiles::state_missile_lend_lease_origins;
use crate::sim::licenses::license_versions::state_production_licensing;
use crate::sim::licenses::state_licenses;
use crate::sim::logistics_runtime::state_logistics_buildings;
use crate::sim::market::state_market;
use crate::sim::mio::mio_reference_state_valid;
use crate::sim::mio::state_mios;
use crate::sim::missile_sites::state_missile_sites;
use crate::sim::missiles::state_missiles;
use crate::sim::national_politics::state_national_politics;
use crate::sim::naval_air_recon::state_naval_air_recon;
use crate::sim::naval_assessment::state_naval_strength_observations;
use crate::sim::naval_assessment::validate_naval_strength_observations;
use crate::sim::naval_condition::state_naval_condition;
use crate::sim::naval_condition::validate_naval_chase_targets;
use crate::sim::naval_construction::designs::state_naval_designs;
use crate::sim::naval_construction::naming_history::state_naval_history;
use crate::sim::naval_construction::naming_history::state_naval_names;
use crate::sim::naval_construction::work_orders::state_naval_work;
use crate::sim::naval_engagement_policy::state_naval_engagement_policies;
use crate::sim::naval_hold::state_naval_hold_orders;
use crate::sim::naval_hold::validate_naval_hold_orders;
use crate::sim::naval_invasion::state_naval_invasions;
use crate::sim::naval_invasion::state_sea_routes;
use crate::sim::naval_mines::validate_naval_mine_runtime;
use crate::sim::naval_navigation::validate_naval_navigation_runtime;
use crate::sim::naval_organization::state_naval_organization;
use crate::sim::naval_refit_voyages::state_naval_refit_voyages;
use crate::sim::naval_refit_voyages::validate_naval_refit_voyages;
use crate::sim::naval_repair_return::state_naval_repair_returns;
use crate::sim::naval_ships::state_naval_engagements;
use crate::sim::naval_ships::state_naval_ships;
use crate::sim::naval_spotting::state_naval_search_runtime;
use crate::sim::naval_spotting::validate_naval_search_references;
use crate::sim::naval_support::state_naval_support;
use crate::sim::naval_transfer_voyages::state_naval_transfer_voyages;
use crate::sim::naval_transfer_voyages::validate_naval_transfer_voyages;
use crate::sim::navy_character_traits::navy_character_traits_valid;
use crate::sim::navy_leader_progress::navy_leader_progress_valid;
use crate::sim::navy_leader_progress::state_navy_leader_progress;
use crate::sim::navy_role_grants::navy_role_grant_timers_valid;
use crate::sim::navy_role_grants::navy_role_grants_valid;
use crate::sim::navy_role_grants::state_navy_role_grant_timers;
use crate::sim::navy_role_grants::state_navy_role_grants;
use crate::sim::navy_role_removals::navy_role_removals_valid;
use crate::sim::navy_role_removals::state_navy_role_removals;
use crate::sim::nuclear::state_nuclear;
use crate::sim::nuclear_strikes::state_nuclear_strikes;
use crate::sim::occupation::state_garrison_loss_settlement;
use crate::sim::occupation_world_runtime::state_occupation_runtime;
use crate::sim::offsite_buildings::state_offsite_buildings;
use crate::sim::operative_events::state_operative_events;
use crate::sim::operative_lifecycle::state_operative_lifecycle;
use crate::sim::operative_missions::state_operative_missions;
use crate::sim::operative_recruitment::state_operative_recruitment;
use crate::sim::opinion_amounts::state_opinion_amounts;
use crate::sim::opinion_modifiers::state_opinion_modifiers;
use crate::sim::paradrop::state_paradrops;
use crate::sim::player_journal::state_player_journal;
use crate::sim::power_balance::state_power_balance;
use crate::sim::relation_modifiers::state_relation_modifiers;
use crate::sim::relations::state_relations;
use crate::sim::repair_ship_fuel::repair_ship_fuel_valid;
use crate::sim::repair_ship_fuel::state_repair_ship_fuel;
use crate::sim::resource_effects::state_resource_rights;
use crate::sim::rules::state_country_rules;
use crate::sim::sam_defence::state_sam_defence;
use crate::sim::sea_refuel::sea_refuel_reservations_valid;
use crate::sim::sea_refuel::state_sea_refuel;
use crate::sim::sea_supply::state_sea_supply;
use crate::sim::special_projects::pending_project_outputs_valid;
use crate::sim::special_projects::state_special_projects;
use crate::sim::state_recruitment::state_regional_recruitment;
use crate::sim::supply_fairness::state_supply_fairness;
use crate::sim::targeted_decisions::state_targeted_decisions;
use crate::sim::tech_sharing::state_tech_sharing;
use crate::sim::template_locks::state_template_locks;
use crate::sim::timed_leader_traits::state_timed_unit_leader_traits;
use crate::sim::train_inventory::state_train_inventory;
use crate::sim::training_missions::state_army_training_divisions;
use crate::sim::transport_planes::state_transports;
use crate::sim::truck_wear::state_truck_natural_wear;
use crate::sim::truck_wear::truck_wear_identities_valid;
use crate::sim::unit_doctrine_mastery::state_theater_mastery_carry;
use crate::sim::unit_doctrine_mastery::state_unit_mastery;
use crate::sim::unit_doctrine_mastery::theater_mastery_carry_valid;
use crate::sim::value_flags::state_value_flags;
use crate::sim::volunteers::state_volunteers;
use crate::sim::volunteers::volunteers_valid;
use crate::sim::war_goal_origins::state_war_goal_origins;
use crate::sim::wargoals::state_wargoal_book;
use crate::sim::world_country::refresh_country_mods;
pub(crate) use cross_domain::{state_raids, state_supportive_scientists, state_trickleback};
use domains::*;

/// Every dynamic field of the world, in one order for both directions.
/// `st` is the only field left out: it is static data rebuilt on load.
pub(crate) fn state_all(w: &mut World, b: &mut Bin) {
    state_all_with_tech_count(w, b, None);
}

pub(super) fn state_all_with_tech_count(w: &mut World, b: &mut Bin, saved_tech_count: Option<usize>) {
    if !b.writing() {
        w.air.wing_names.clear();
        w.naval.naval_search_stats_cache = Default::default();
        w.logistics.supply_rail_cache = Default::default();
        w.logistics.supply_network_cache = Default::default();
    }
    b.section("data");
    state_data_configuration(w, b);
    if b.is_err() {
        return;
    }
    b.section("logistics");
    // Port and hub identities must exist before dependent saved ledgers validate.
    state_logistics_buildings(w, b);
    if b.is_err() {
        return;
    }
    b.section("map");
    state_map(w, b);
    b.section("states");
    state_states(w, b);
    state_regional_recruitment(w, b);
    state_direct_modifiers(w, b);
    state_catalog_buildings(w, b);
    b.section("countries");
    state_countries(w, b);
    state_tech_events(w, b);
    if !b.writing() && saved_tech_count.is_some_and(|n| w.research.researched.iter().any(|row| row.len() != n)) {
        b.fail("research dimensions do not match the save header");
        return;
    }
    b.section("economy");
    state_economy(w, b);
    b.section("forces");
    // Leaders made in play, before the armies that may name them as commanders.
    state_generated_leaders(w, b);
    state_navy_role_grants(w, b);
    state_navy_role_grant_timers(w, b);
    state_leader_roles(w, b);
    state_navy_role_removals(w, b);
    state_forces(w, b);
    if b.is_err() {
        return;
    }
    b.section("transport");
    state_equipment_deficits(w, b);
    state_aircraft_design_profiles(w, b);
    state_transports(w, b);
    state_scouts(w, b);
    state_air_transport(w, b);
    state_paradrops(w, b);
    state_naval_invasions(w, b);
    state_sea_routes(w, b);
    state_sea_supply(w, b);
    state_sea_refuel(w, b);
    b.section("politics");
    state_branch_experience(w, b);
    state_offsite_buildings(w, b);
    state_opinion_modifiers(w, b);
    state_global_variables(w, b);
    for store in &mut w.script_vars.country_vars {
        store.state_raw(b);
    }
    state_opinion_amounts(w, b);
    state_country_rules(w, b);
    state_leader_roster(w, b);
    state_timed_ideas(w, b);
    state_character_traits(w, b);
    state_advisor_trait_roles(w, b);
    state_trickleback(w, b);
    state_front_line(w, b);
    state_event_targets(w, b);
    state_value_flags(w, b);
    state_cosmetic_tags(w, b);
    state_decision_cooldowns(w, b);
    state_operative_recruitment(w, b);
    state_targeted_decisions(w, b);
    state_national_politics(w, b);
    state_land_tactics(w, b);
    state_aircraft_service(w, b);
    state_exile_air(w, b);
    b.section("naval");
    state_naval_designs(w, b);
    state_naval_history(w, b);
    state_naval_names(w, b);
    state_naval_ships(w, b);
    state_naval_repair_returns(w, b);
    state_naval_engagements(w, b);
    state_naval_work(w, b);
    state_naval_refit_voyages(w, b);
    state_resource_rights(w, b);
    b.serde(&mut w.war.war_contribution);
    b.serde(&mut w.countries.bombing_war_score);
    b.vec(&mut w.war.war_capture_credit);
    b.vec_len(&mut w.war.peace_capitulated, w.st.n_countries);
    b.section("diplomacy");
    state_tech_sharing(w, b);
    state_exiles(w, b);
    state_attaches(w, b);
    state_province_modifiers(w, b);
    state_mios(w, b);
    state_lend_leases(w, b);
    state_lend_lease_origins(w, b);
    #[cfg(any(test, feature = "test-support"))]
    let named_xp_start = b.schema_position();
    state_named_lend_lease_xp(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(named_xp_start, "named lend-lease XP carry");
    state_unit_mastery(w, b);
    state_army_abilities(w, b);
    state_branch_doctrine_mastery(w, b);
    state_licenses(w, b);
    state_aces(w, b);
    state_border_wars(w, b);
    state_market(w, b);
    state_air_defense(w, b);
    state_player_journal(w, b);
    state_equipment_conversions(w, b);
    state_production_licensing(w, b);
    state_relations(w, b);
    state_power_balance(w, b);
    state_template_locks(w, b);
    state_army_training_divisions(w, b);
    b.section("strategic");
    state_special_projects(w, b);
    state_captured_army_leaders(w, b);
    state_missile_sites(w, b);
    state_missiles(w, b);
    state_missile_lend_lease_origins(w, b);
    state_raids(w, b);
    state_nuclear(w, b);
    state_nuclear_strikes(w, b);
    state_supportive_scientists(w, b);
    state_equipment_rewards(w, b);
    b.section("air-intel");
    state_air_flights(w, b);
    state_air_recon(w, b);
    state_naval_air_recon(w, b);
    state_carrier_air_wings(w, b);
    state_operative_lifecycle(w, b);
    state_intel_networks(w, b);
    state_carrier_battle_decks(w, b);
    state_carrier_recoveries(w, b);
    state_airport_fuel(w, b);
    state_intel_sources(w, b);
    state_intel_operation_effects(w, b);
    crate::sim::unit_fuel::ratios::state_unit_fuel(w, b);
    crate::sim::unit_fuel::activity::state_naval_fuel_activity(w, b);
    state_repair_ship_fuel(w, b);
    state_naval_transfer_voyages(w, b);
    state_naval_hold_orders(w, b);
    state_intel_preparation(w, b);
    state_operative_missions(w, b);
    #[cfg(any(test, feature = "test-support"))]
    let air_hour_at = b.schema_position();
    state_air_hour_runtime(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(air_hour_at, "hourly aviation state");
    #[cfg(any(test, feature = "test-support"))]
    let operative_events_at = b.schema_position();
    state_operative_events(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(operative_events_at, "operative actor/event state");
    #[cfg(any(test, feature = "test-support"))]
    let naval_search_at = b.schema_position();
    state_naval_search_runtime(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(naval_search_at, "naval search contacts");
    #[cfg(any(test, feature = "test-support"))]
    let hourly_events_at = b.schema_position();
    state_hourly_events(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(hourly_events_at, "hourly script events");
    #[cfg(any(test, feature = "test-support"))]
    let land_reserves_at = b.schema_position();
    state_land_reserves(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(land_reserves_at, "land reserve fronts");
    #[cfg(any(test, feature = "test-support"))]
    let army_hq_at = b.schema_position();
    state_army_hq(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(army_hq_at, "army HQ deployments");
    #[cfg(any(test, feature = "test-support"))]
    let volunteers_at = b.schema_position();
    state_volunteers(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(volunteers_at, "volunteer deployments");
    #[cfg(any(test, feature = "test-support"))]
    let air_volunteers_at = b.schema_position();
    state_air_volunteers(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(air_volunteers_at, "air volunteers");
    #[cfg(any(test, feature = "test-support"))]
    let naval_condition_at = b.schema_position();
    state_naval_condition(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(naval_condition_at, "naval ship organisation");
    #[cfg(any(test, feature = "test-support"))]
    let naval_support_at = b.schema_position();
    state_naval_support(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(naval_support_at, "physical naval support wear");
    #[cfg(any(test, feature = "test-support"))]
    let naval_policy_at = b.schema_position();
    state_naval_engagement_policies(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(naval_policy_at, "fleet engagement policies");
    #[cfg(any(test, feature = "test-support"))]
    let bombing_at = b.schema_position();
    state_bombing_runtime(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(bombing_at, "fractional bombing damage");
    #[cfg(any(test, feature = "test-support"))]
    let airborne_at = b.schema_position();
    b.item(&mut w.air.airborne_runtime);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(airborne_at, "physical airborne flights");
    if !b.is_err() && !w.air.airborne_runtime.validate(w.controller.len(), w.st.n_countries, w.day as u64 * 24 + 24) {
        b.fail("invalid physical airborne flight or outcome state");
    }
    #[cfg(any(test, feature = "test-support"))]
    let coalitions_at = b.schema_position();
    crate::sim::peace::war_coalitions::state_war_coalitions(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(coalitions_at, "observed war coalitions");
    #[cfg(any(test, feature = "test-support"))]
    let naval_ai_at = b.schema_position();
    state_ai_naval_staging(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(naval_ai_at, "AI naval staging");
    #[cfg(any(test, feature = "test-support"))]
    let airborne_ai_at = b.schema_position();
    state_ai_airborne(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(airborne_ai_at, "AI airborne operations");
    #[cfg(any(test, feature = "test-support"))]
    let strength_at = b.schema_position();
    state_naval_strength_observations(w, b);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(strength_at, "naval strength observations");
    state_faction_rules(w, b);
    #[cfg(any(test, feature = "test-support"))]
    let energy_at = b.schema_position();
    b.vec_len(&mut w.buildings.state_energy_infrastructure, w.st.states.len());
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(energy_at, "state energy infrastructure");
    if w.buildings.state_energy_infrastructure.iter().any(|&n| n > 1) {
        b.fail("invalid state energy infrastructure level");
    }
    #[cfg(any(test, feature = "test-support"))]
    let industrial_at = b.schema_position();
    b.vec_len(&mut w.buildings.state_industrial_infrastructure, w.st.states.len());
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(industrial_at, "state industrial infrastructure");
    if w.buildings
        .state_industrial_infrastructure
        .iter()
        .zip(&w.buildings.state_energy_infrastructure)
        .any(|(&industrial, &energy)| industrial > 1 || industrial as u16 + energy as u16 > 1)
    {
        b.fail("invalid shared infrastructure keystone levels");
    }
    if w.buildings.state_industrial_infrastructure.iter().zip(&w.buildings.state_energy_infrastructure).enumerate().any(
        |(state, (&industrial, &energy))| {
            let damaged = w
                .strategic
                .nuclear_building_damage
                .iter()
                .filter(|d| {
                    d.state as usize == state
                        && matches!(
                            d.kind,
                            crate::country_ai::BuildingKind::EnergyInfrastructure
                                | crate::country_ai::BuildingKind::IndustrialInfrastructure
                        )
                })
                .map(|d| d.levels as u32)
                .sum::<u32>();
            industrial as u32 + energy as u32 + damaged > 1
        },
    ) {
        b.fail("shared infrastructure keystone capacity includes damaged levels");
    }
    #[cfg(any(test, feature = "test-support"))]
    let mines_at = b.schema_position();
    b.item(&mut w.naval.mine_runtime);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(mines_at, "physical naval mine fields");
    if !b.is_err()
        && !w.naval.mine_runtime.validate(
            w.st.n_countries,
            w.st.num_sea_zones,
            aoww_types::cast::f64_to_u64(w.st.defines.naval_mines.capacity * 1_000_000.0),
            w.day as u64 * 24 + 24,
        )
    {
        b.fail("invalid physical naval mine field state");
    }
    #[cfg(any(test, feature = "test-support"))]
    let navigation_at = b.schema_position();
    b.item(&mut w.naval.navigation_runtime);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(navigation_at, "physical fleet navigation");
    if !b.is_err() && !validate_naval_navigation_runtime(w) {
        b.fail("invalid physical fleet navigation state");
    }
    b.section("operations");
    state_leader_role_expiries(w, b);
    state_timed_unit_leader_traits(w, b);
    state_leader_sickness(w, b);
    state_sam_defence(w, b);
    state_energy_priorities(w, b);
    state_supply_fairness(w, b);
    state_faction_theaters(w, b);
    state_intelligence_coordination(w, b);
    state_faction_mastery_sharing(w, b);
    state_garrison_loss_settlement(w, b);
    state_hub_trucks(w, b);
    state_truck_natural_wear(w, b);
    state_theater_mastery_carry(w, b);
    state_dynamic_reservations(w, b);
    state_design_template_bonuses(w, b);
    if !b.is_err() && !equipment_conversions_valid(w) {
        b.fail("invalid equipment conversion state");
    }
    if !b.is_err() && !mio_reference_state_valid(w) {
        b.fail("invalid MIO variable references");
    }
    if !b.is_err() && !branch_doctrine_mastery_valid(w) {
        b.fail("invalid doctrine mastery bank or timed sources");
    }
    if !b.is_err() && !aircraft_design_profiles_valid(w) {
        b.fail("invalid aircraft design mission profiles");
    }
    if !b.is_err() && !lend_lease_state_valid(w) {
        b.fail("invalid named lend-lease commitment or physical cargo");
    }
    if !b.is_err() && !equipment_designs_valid(w) {
        b.fail("invalid equipment designs or production references");
    }
    if !b.is_err() && !sea_refuel_reservations_valid(w) {
        b.fail("sea refuel reservations exceed physical convoy stock or duplicate target");
    }
    state_validate(w, b);
    if b.is_err() {
        return;
    }
    if b.writing() && w.state_grid.state_control_watch.len() != w.st.states.len() {
        b.fail("invalid state control pulse history length");
        return;
    }
    b.vec_len(&mut w.state_grid.state_control_watch, w.st.states.len());
    if w.state_grid.state_control_watch.iter().any(|&c| !c.is_none() && c.index() >= w.st.n_countries) {
        b.fail("invalid state control pulse history");
    }
    b.section("history");
    state_event_sources(w, b);
    state_elections(w, b);
    state_wargoal_book(w, b);
    state_land_aa_receipts(w, b);
    if !b.is_err() && !land_aa_receipts_valid(w) {
        b.fail("invalid CAS ground-AA windows after complete state restoration");
    }
    state_train_inventory(w, b);
    state_relation_modifiers(w, b);
    state_war_goal_origins(w, b);
    state_navy_leader_progress(w, b);
    if !b.is_err() && !navy_role_removals_valid(w) {
        b.fail("invalid removed naval offices after complete state restoration");
    }
    if !b.is_err() && (!navy_role_grants_valid(w) || !navy_role_grant_timers_valid(w)) {
        b.fail("invalid added naval office state after complete restoration");
    }
    if !b.is_err()
        && (!generated_navy_leaders_valid(w)
            || w.naval
                .generated_navy_leaders
                .iter()
                .any(|r| w.strategic.special_projects.sp_scientists.iter().any(|s| s.generated.is_some() && s.id == r.id)))
    {
        b.fail("invalid generated navy roles after complete state restoration");
    }
    if !b.is_err() && !navy_leader_progress_valid(w) {
        b.fail("invalid navy leader progress after complete state restoration");
    }
    if !b.is_err() && !navy_character_traits_valid(w) {
        b.fail("invalid navy character trait roles after complete state restoration");
    }
    if !b.is_err() && !faction_theaters_valid(w) {
        b.fail("invalid faction theater capacity after complete role restoration");
    }
    if !b.is_err() && !crate::sim::train_inventory::train_inventory_valid(w) {
        b.fail("invalid train inventory after complete state restoration");
    }
    if !b.writing() && !b.is_err() {
        crate::sim::targeted_runtime_state::sync_all_targeted_projections(w);
        // Preserve the historical wire fields and their dimension checks,
        // but researched membership is authoritative. Old script grants
        // could leave these caches stale; do not carry that defect forward.
        // All source-state decoding is complete.
        for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
            crate::sim::research_eligibility::refresh_technology_aggregates(w, CountryId(c));
        }
        refresh_country_mods(w);
    }
    if !b.is_err() && !validate_naval_search_references(w) {
        b.fail("invalid live naval search references after complete state restoration");
    }
    if !b.is_err() && !validate_naval_refit_voyages(w) {
        b.fail("invalid physical refit voyages after complete state restoration");
    }
    if !b.is_err() && !validate_naval_transfer_voyages(w) {
        b.fail("invalid ordinary physical transfers after complete state restoration");
    }
    if !b.is_err() && !validate_naval_hold_orders(w) {
        b.fail("invalid explicit naval Hold orders after complete state restoration");
    }
    if !b.is_err() && !validate_naval_chase_targets(w) {
        b.fail("invalid physical chase target after complete state restoration");
    }
    if !b.is_err() && !repair_ship_fuel_valid(w) {
        b.fail("invalid independent ship fuel references after complete state restoration");
    }
    if !b.is_err() && !crate::sim::unit_fuel::activity::naval_fuel_activity_references_valid(w) {
        b.fail("invalid naval hourly fuel activity after complete state restoration");
    }
    b.section("organisation");
    if !b.is_err() {
        state_naval_organization(w, b);
    }
    if !b.is_err() {
        state_air_wing_names(w, b);
    }
    if !b.is_err() {
        state_air_reinforcement(w, b);
    }
    if !b.is_err() {
        state_occupation_runtime(w, b);
    }
    if !b.is_err() {
        state_country_collaboration(w, b);
    }
    b.section("end");
}
