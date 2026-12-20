//! Shared AI host contract and entry points. No dependency on the simulation engine or planner.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop, clippy::too_many_arguments, clippy::type_complexity)]

use aoww_country::ai::BuildingKind;
use aoww_data::map::AirBaseLocation;
use aoww_logistics::shipments::SeaRoute;
use aoww_navy::naval_invasion::{NavalInvasion, Sailing};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::state::paradrop::AirInvasion;
use aoww_world::types::{AirMission, AirWing, AirWingType, Division, Fleet, NavalMission};

/// What a country's active `ai_strategy` plans say about construction (`build_building`
/// and `building_target`), with ids resolved to kinds the construction queue can raise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildStrategy {
    /// Kind, optional target (a state id, or a province id for provincial kinds) and weight.
    pub builds: Vec<(BuildingKind, Option<u32>, i32)>,
    /// At least this many of the kind (levels over the country's states).
    pub targets: Vec<(BuildingKind, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiJointOrder {
    SetFleetMission {
        owner: CountryId,
        fleet_id: u32,
        mission: NavalMission,
        target_zone: Option<u16>,
    },
    RebaseAirWing {
        owner: CountryId,
        wing_id: u32,
        new_base_state: u16,
    },
    SetAirMission {
        owner: CountryId,
        wing_id: u32,
        mission: AirMission,
        target_zone: Option<u16>,
    },
    /// A new wing from reserve aircraft. It stands by until joint tasking gives it a mission.
    DeployAirWing {
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    },
    /// Puts these divisions into the country's exercise army, made on the first call, and
    /// starts the exercise.
    ExerciseDivisions {
        owner: CountryId,
        divisions: Vec<u32>,
    },
    /// Takes these divisions out of the exercise army and gives them back to the AI; an empty
    /// army is disbanded.
    ReleaseDivisions {
        owner: CountryId,
        divisions: Vec<u32>,
    },
    /// Disbands the country's exercise army; its divisions go back to the AI.
    StopExercise {
        owner: CountryId,
    },
}

/// The name of the army the AI exercises its divisions in.
pub const EXERCISE_ARMY_NAME: &str = "Exercise";

/// The army an AI country exercises in: named so, exercising, no commander and no plan. Any
/// other army of the country, such as one the player made before handing the country over,
/// is left alone.
pub fn is_exercise_army(a: &aoww_world::types::Army) -> bool {
    a.exercising && a.general.is_none() && a.plan.is_none() && a.name == EXERCISE_ARMY_NAME
}

pub trait AiHost: Sync + AiOperationsHost + AiConstructionHost {
    fn independent_modifier_reads(&self) -> bool {
        false
    }
    // Shared world/map/country queries
    fn is_ally(&self, w: &World, a: CountryId, b: CountryId) -> bool;
    fn exile_host(&self, w: &World, country: CountryId) -> Option<CountryId>;
    fn hot_profile_named(&self, label: &'static str) -> Option<Box<dyn std::any::Any>>;
    // Country AI (orchestration, construction, capitulation, diplomacy_war)
    fn profile_phase(&self, label: &'static str) -> Option<Box<dyn std::any::Any>>;
    fn refresh_infra_at(&self, w: &mut World, province: usize);
    fn add_tension(&self, w: &mut World, amount: i32, cause: aoww_diplomacy::tension::TensionCause, source: CountryId, target: u16);
    fn fire_on_action(&self, w: &mut World, name: &str, root: CountryId, from: u16);
    fn expire_decisions(&self, w: &mut World);
    fn ai_targeted_decisions(&self, w: &mut World);
    fn ai_railway_guns(&self, w: &mut World);
    fn historical_focus_plan<'a>(&self, w: &'a World, country: CountryId) -> Option<&'a [String]>;
    fn build_strategy(&self, w: &World, country: CountryId) -> BuildStrategy;
    fn note_reward_failure(&self, w: &mut World, country: CountryId, key: &str);
    fn add_autonomy_score(&self, w: &mut World, country: CountryId, amount: f64);
    fn is_puppet(&self, w: &World, country: CountryId) -> bool;
    fn is_puppet_of(&self, w: &World, subject: CountryId, master: u16) -> bool;
    fn master(&self, w: &World, country: CountryId) -> Option<CountryId>;
    fn is_faction_leader(&self, w: &World, country: CountryId) -> bool;
    fn same_faction(&self, w: &World, a: CountryId, b: u16) -> bool;
    fn change_faction_membership(&self, w: &mut World, member: CountryId, next: Option<u16>) -> bool;
    fn non_aggression_until(&self, w: &World, a: CountryId, b: u16) -> Option<u32>;
    fn has_truce(&self, w: &World, a: CountryId, b: u16) -> bool;
    fn truce_break_cost(&self, w: &World, a: CountryId, b: u16) -> Option<i32>;
    fn settle_war_join(&self, w: &mut World, ally: CountryId, enemy: u16) -> bool;
    fn has_usable_wargoal(&self, w: &World, owner: CountryId, target: u16) -> bool;
    fn consume_wargoal_target(&self, w: &mut World, owner: CountryId, target: u16) -> bool;
    fn grant_wargoal(&self, w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> Result<(), String>;
    fn expire_wargoals(&self, w: &mut World);
    fn wargoal_book_valid(&self, w: &World) -> bool;
    fn wargoal_generator_states_valid(&self, w: &World, states: &[u32]) -> bool;
    fn check_war_coalition_relation(
        &self,
        w: &World,
        attacker: CountryId,
        defender: CountryId,
        parent: Option<(u16, u16)>,
    ) -> Result<(), String>;
    fn prune_war_coalitions(&self, w: &mut World);
    fn record_war_coalition_relation(&self, w: &mut World, attacker: CountryId, defender: CountryId, parent: Option<(u16, u16)>) -> bool;
    fn record_war_goal_origin_with_selections(&self, w: &mut World, origin: aoww_world::state::war_goal_origins::WarGoalOrigin) -> bool;
    fn prune_war_goal_origins(&self, w: &mut World);
    fn clear_war_goal_origins_of(&self, w: &mut World, country: CountryId);
    fn tick_peace_conferences(&self, w: &mut World);
    fn hold_peace_conference(&self, w: &mut World, loser: CountryId) -> bool;
    fn may_generate_wargoals(&self, w: &World, country: CountryId) -> bool;
    fn restricted_subject(&self, w: &World, country: CountryId) -> bool;
    fn operative_holding_agency(&self, w: &World, country: CountryId) -> bool;
    fn retire_country_intelligence(&self, w: &mut World, country: CountryId);
    fn enact_conscription(&self, w: &mut World, country: CountryId, law: aoww_country::pools::ConscriptionLaw) -> bool;
    fn fill_advisor_vacancy(&self, w: &mut World, country: CountryId, budget: i32);
    fn civil_war_between(&self, w: &World, a: CountryId, b: u16) -> bool;
    fn in_civil_war(&self, w: &World, country: CountryId) -> bool;
    fn inherit_civil_war_loser(&self, w: &mut World, winner: CountryId, loser: u16) -> bool;
    fn country_collaboration_raw(&self, w: &World, owner: CountryId, target: u16) -> Result<i64, String>;
    fn release_country_garrison(&self, w: &mut World, country: CountryId) -> Result<(), String>;
    fn gie_host_for(&self, w: &World, country: CountryId, enemies: &[u16]) -> Option<CountryId>;
    fn capitulate_into_exile(&self, w: &mut World, country: CountryId, host: CountryId, enemies: &[u16], taken: &[u32], winner: u16);
    fn inherit_recruitment_country(&self, w: &mut World, loser: CountryId, winner: u16) -> Result<(), String>;
    fn reconcile_land_reserves(&self, w: &mut World);
    fn reconcile_naval_organization(&self, w: &mut World);
    fn reconcile_naval_runtime(&self, w: &mut World);
    fn reconcile_unit_fuel_buffers(&self, w: &mut World);
    fn reconcile_captured_army_leaders(&self, w: &mut World);
    fn train_inventory_valid(&self, w: &World) -> bool;
    fn take_train_stock(&self, w: &mut World, owner: CountryId, want: i64) -> Result<i64, String>;
    fn transfer_train_stock(&self, w: &mut World, from: CountryId, to: u16, want: i64) -> Result<i64, String>;
    fn division_equipment_held(&self, w: &World, div: &Division) -> [i64; aoww_logistics::lots::KINDS];
}

/// Unit availability, access and orders for land, airborne and naval plans.
pub trait AiOperationsHost: Sync {
    fn is_port_of(&self, w: &World, province: usize, owner: CountryId) -> bool;
    fn is_air_base_of(&self, w: &World, base: usize, owner: CountryId) -> bool;
    fn air_base_location(&self, w: &World, state: usize) -> Option<AirBaseLocation>;
    fn naval_base_provinces(&self, w: &World) -> Vec<u32>;
    // Airborne AI
    fn division_in_airborne_transit(&self, w: &World, division: u32) -> bool;
    fn division_at_sea(&self, w: &World, division: u32) -> bool;
    fn raid_wing_busy(&self, w: &World, wing_id: u32) -> bool;
    fn raid_division_busy(&self, w: &World, division_id: u32) -> bool;
    fn raid_ship_busy(&self, w: &World, ship_id: u64) -> bool;
    fn transport_base_available(&self, w: &World, wing: &AirWing) -> bool;
    fn airborne_transport_wing_reserved(&self, w: &World, wing_id: u32) -> bool;
    fn transport_planes_in_range(&self, w: &World, wing: &AirWing, target: usize) -> u32;
    fn paradrop_km(&self, w: &World, base_state: u16, target: usize) -> Option<f64>;
    fn paradrop_planes_needed_for(&self, w: &World, d: &Division, t: &DivisionTemplate) -> u32;
    fn paradrop_planes_required(&self, w: &World, t: &DivisionTemplate) -> u32;
    fn paradrop_air_route_provinces(&self, w: &World, base_state: u16, target: usize) -> Option<Vec<usize>>;
    fn airborne_equipment_available(&self, w: &World, owner: CountryId, existing: Option<u8>, draft: &DivisionTemplate) -> bool;
    fn special_forces_change_allowed(&self, w: &World, owner: CountryId, sf_delta: i64, other_delta: i64) -> bool;
    fn create_division_template(&self, w: &mut World, owner: CountryId, template: DivisionTemplate) -> Result<(), String>;
    fn country_training_days(&self, w: &World, owner: CountryId, t: &DivisionTemplate) -> u16;
    fn recruit_division(&self, w: &mut World, owner: CountryId, template: u8, count: u16) -> Result<(), String>;
    fn create_air_invasion(&self, w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, String>;
    fn designate_airborne_transports(&self, w: &mut World, owner: CountryId, plan_id: u32, wings: &[u32]) -> Result<(), String>;
    fn air_invasion_plan_days_left(&self, w: &World, plan: &AirInvasion) -> u32;
    fn execute_air_invasion(&self, w: &mut World, owner: CountryId, plan_id: u32) -> Result<(), String>;
    // Naval invasion AI
    fn naval_km(&self, w: &World, from: usize, to: usize) -> f64;
    fn sailing_route(&self, w: &World, sailing: &Sailing) -> Option<SeaRoute>;
    fn find_each_sea_routes(&self, w: &World, owner: CountryId, from: &[u32], targets: &[u32]) -> Vec<Option<SeaRoute>>;
    fn has_sea_navigation(&self, w: &World, owner: CountryId, from: u32, targets: &[u32]) -> bool;
    fn detach_from_plans(&self, w: &mut World, owner: CountryId, ids: &[u32]);
    fn create_naval_invasion(&self, w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, String>;
    fn execute_naval_invasion(&self, w: &mut World, owner: CountryId, plan_id: u32) -> Result<(), String>;
    fn naval_invasion_plan_days_left(&self, w: &World, plan: &NavalInvasion) -> u32;
    fn naval_invasion_assess_launch_no_sea_control(&self, w: &World, owner: CountryId, target: u32, divisions: &[u32]) -> bool;
    fn naval_invasion_free_convoys(&self, w: &World, owner: CountryId) -> i64;
    fn naval_invasion_division_cap(&self, w: &World, owner: CountryId) -> u32;
    fn naval_invasion_capacity(&self, w: &World, owner: CountryId) -> u64;
    fn naval_invasion_convoys_for_template(&self, w: &World, owner: CountryId, t: &DivisionTemplate) -> u32;
    fn invasion_sea_control(&self, w: &World, owner: CountryId, route: &SeaRoute) -> bool;
    fn invasion_control_batch<'a>(&'a self, w: &'a World, owner: CountryId) -> Box<dyn FnMut(&SeaRoute) -> bool + 'a> {
        Box::new(move |route| self.invasion_sea_control(w, owner, route))
    }
    fn sea_edge_allowed(&self, w: &World, owner: CountryId, from: u32, to: u32, check_canals: bool) -> bool;
    fn convoy_route(&self, w: &World, owner: CountryId, ports: &[u32], targets: &[u32], allow_contested: bool) -> Option<SeaRoute>;
    fn convoy_route_open(&self, w: &World, owner: CountryId, route: &SeaRoute, army: bool) -> bool;
    fn sea_supply_deliveries(&self, w: &World) -> Vec<(u16, u32, u64)>;
    fn air_mission_assessment_sorties(&self, w: &World, wing: &AirWing) -> u32;
    /// One result per selected wing, in input order.
    fn sorties_where(&self, w: &World, keep: fn(&AirWing) -> bool) -> Vec<(u32, u32)> {
        w.air.wings.iter().filter(|wing| keep(wing)).map(|wing| (wing.id, self.air_mission_assessment_sorties(w, wing))).collect()
    }
    // Joint operations AI
    fn carrier_aircraft_base_available(&self, w: &World, wing: &AirWing) -> bool;
    fn carrier_recovery_busy(&self, w: &World, wing_id: u32) -> bool;
    fn naval_ship_in_chase(&self, w: &World, ship_id: u64) -> bool;
    fn naval_fleet_province(&self, w: &World, runtime: aoww_navy::naval_ship_runtime::FleetId) -> Option<u32>;
    /// Whether `zone` is in the fleet's range. `range` keeps the fleet's range between
    /// calls for one unchanged `World` and fleet.
    fn sea_zone_reached(&self, w: &World, fleet: &Fleet, zone: u16, range: &mut Option<f32>) -> bool;
    fn sea_zone_reached_in(&self, w: &World, fleet: &Fleet, zone_provinces: &[usize], range: &mut Option<f32>) -> bool;
    fn refit_fleet_locked(&self, w: &World, fleet_id: u32) -> bool;
    fn naval_fleet_in_combat_hour(&self, w: &World, fleet: &Fleet, hour: u64) -> bool;
    fn aircraft_wing_any_coverage(&self, w: &World, wing: &AirWing, provinces: &[usize]) -> bool;
    fn aircraft_wing_range_bound_px2(&self, w: &World, wing: &AirWing) -> Option<f64>;
    fn aircraft_wing_total_coverage(&self, w: &World, wing: &AirWing, provinces: &[usize]) -> f64;
    fn air_mission_order_allowed(&self, w: &World, owner: CountryId, wing_id: u32, mission: AirMission, zone: Option<u16>) -> bool;
    fn aircraft_wing_mission_supported(&self, w: &World, wing: &AirWing) -> Option<bool>;
    fn air_mission_allowed(&self, wing_type: AirWingType, mission: AirMission) -> bool;
    fn apply_joint_orders(&self, w: &mut World, orders: &[AiJointOrder]);
}

/// Capacity, costs and queue updates for construction and repair decisions.
pub trait AiConstructionHost: Sync {
    // Construction AI
    fn queueable_levels(&self, w: &World, owner: CountryId, state: u32, province: u32, kind: BuildingKind) -> i32;
    fn building_dlc_allowed(&self, w: &World, country: CountryId, kind: BuildingKind) -> bool;
    fn free_civs(&self, w: &World, country: CountryId, civ: i64) -> i64;
    fn free_civs_by_country(&self, w: &World, economies: &[(i64, i64, i64)]) -> Vec<i64>;
    fn resource_project_gains(&self, w: &World, owner: CountryId, state: usize) -> [[i32; aoww_types::res::N]; 2];
    fn economy(&self, w: &World) -> Vec<(i64, i64, i64)>;
    fn civilian_construction_coverage_for(&self, w: &World, country: CountryId, total_civs: i64) -> f32;
    fn civilian_construction_coverages(&self, w: &World, economy: &[(i64, i64, i64)]) -> Result<Vec<f32>, String>;
    fn energy_class_coverage(&self, w: &World, country: CountryId) -> f32;
    fn catalog_building_limit(&self, w: &World, state: usize, province: u32, id: &str, hard: i32) -> i32;
    fn catalog_existing_levels(&self, w: &World, state: usize, province: u32, id: &str) -> i32;
    fn catalog_exclusive_conflict(&self, w: &World, state: usize, province: u32, id: &str) -> bool;
    fn catalog_reserved_slots(&self, w: &World, state: usize) -> i32;
    fn catalog_used_slots(&self, w: &World, state: usize) -> i32;
    fn catalog_repair_projects_count(&self, w: &World, owner: CountryId, selected: Option<u16>) -> usize;
    fn queue_catalog_repairs(&self, w: &mut World, owner: CountryId, selected: Option<u16>) -> usize;
    fn run_catalog_build_queue(&self, w: &mut World, owner: CountryId, factories: i64, cp_per_factory: f64, construction_factor: f64);
    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn direct_state_construction_factor(&self, w: &World, state: usize, kind: BuildingKind, repair: bool) -> f64;
    fn reactor_state_modifier(&self, w: &World, state: usize, key: &str) -> f64;
    fn reactor_used_slots(&self, w: &World, state: usize) -> i32;
    fn reactor_build_levels(&self, w: &World, country: CountryId, state: usize, kind: BuildingKind, ignore_queue: bool) -> i32;
    fn change_reactor_levels(&self, w: &mut World, state: usize, kind: BuildingKind, delta: i32) -> bool;
    fn repair_reactor(&self, w: &mut World, country: CountryId, state: usize, kind: BuildingKind) -> bool;
    fn nuclear_damage_is_provincial(&self, kind: BuildingKind) -> bool;
    fn nuclear_damage_kind(&self, kind: BuildingKind) -> bool;
    fn consume_nuclear_damage_level(&self, w: &mut World, state: u32, province: u32, kind: BuildingKind);
    fn repair_nuclear_building(&self, w: &mut World, country: CountryId, state: u32, province: u32, kind: BuildingKind) -> bool;
    fn rocket_site_build_levels(&self, w: &World, country: CountryId, state: usize, ignore_queue: bool) -> i32;
    fn queueable_air_defense_level(&self, w: &World, country: CountryId, state: usize, kind: BuildingKind) -> i32;
    fn complete_logistics_building(&self, w: &mut World, country: CountryId, project: aoww_country::ai::Project) -> bool;
    fn repairable_railway_segments(&self, w: &World, country: CountryId) -> Vec<(u32, u32, u32, u8)>;
    fn railway_edge_level(&self, w: &World, a: u32, b: u32) -> u8;
    fn railway_edge_damage(&self, w: &World, a: u32, b: u32) -> u8;
    fn railway_build_allowed(&self, w: &World, builder: CountryId, province: u32, owner: CountryId) -> bool;
    fn repair_railway_edge(&self, w: &mut World, a: u32, b: u32) -> bool;
    fn raise_railway_path(&self, w: &mut World, path: &[u32], delta: u8) -> bool;
    fn facility_build_location_allowed(&self, w: &World, province: u32, kind: BuildingKind) -> bool;
    fn add_special_project_facility(&self, w: &mut World, province: u32, kind: BuildingKind) -> bool;
    fn construction_project_cost(&self, w: &World, country: CountryId, project: &aoww_country::ai::Project) -> i64;
}

use aoww_country::ai::Project;
use aoww_world::state::war_goal_origins::WarGoalOrigin;
use aoww_world::{Bin, KINDS};

/// Immutable dispatch table supplied by the application before starting workers.
pub struct AiRuntime {
    pub construction_free_factories: fn(w: &World, host: &dyn AiConstructionHost, c: u16, civ: i64) -> i64,
    pub build_allocation: fn(w: &World, host: &dyn AiHost, c: u16, civ: i64) -> Vec<i64>,
    pub master_build_allowed: fn(w: &World, builder: u16, state: u32) -> bool,
    pub free_slots: fn(w: &World, host: &dyn AiHost, c: u16, state: u32, kind: BuildingKind) -> i32,
    pub queueable_levels: fn(w: &World, host: &dyn AiHost, c: u16, state: u32, province: u32, kind: BuildingKind) -> i32,
    pub unqueued_repair_levels: fn(w: &World, host: &dyn AiHost, c: u16) -> usize,
    pub queue_state_repairs_check: fn(w: &World, host: &dyn AiHost, c: u16, state: u16) -> Result<(), String>,
    pub construction_budget: fn(w: &World, host: &dyn AiHost, c: u16, civ: i64) -> (i64, f64),
    pub damaged_building_levels: fn(w: &World, host: &dyn AiConstructionHost, c: u16) -> usize,
    pub queue_repairs: fn(w: &mut World, host: &dyn AiHost, c: u16) -> usize,
    pub queue_state_repairs: fn(w: &mut World, host: &dyn AiHost, c: u16, state: u16) -> usize,
    pub run_build_queue: fn(w: &mut World, host: &dyn AiHost, c: u16, civ: i64),
    pub complete_project: fn(w: &mut World, host: &dyn AiHost, c: u16, p: Project) -> bool,
    pub country_ai: fn(w: &mut World, host: &dyn AiHost),
    pub try_country_ai: fn(w: &mut World, host: &dyn AiHost) -> Result<(), String>,
    pub land_neighbours: fn(w: &World) -> Vec<Vec<u16>>,
    pub agency_factory_use: fn(w: &World, host: &dyn AiHost, c: u16) -> i64,
    pub state_used_slots: fn(w: &World, host: &dyn AiConstructionHost, s: usize) -> i32,
    pub guarantee_cost: fn(w: &World, owner: CountryId) -> i32,
    pub state_building_slots: fn(w: &World, host: &dyn AiConstructionHost, s: usize) -> i32,
    pub hand_over_capitulation_spoils: fn(
        w: &mut World,
        host: &dyn AiHost,
        c: u16,
        enemies: &[u16],
        taken: &[u32],
        winner: u16,
        keep: f64,
        escaped: &std::collections::BTreeSet<u32>,
        abandoned: [i64; KINDS],
    ),
    pub diplo_status: fn(w: &World, host: &dyn AiHost, owner: CountryId, target: u16) -> u8,
    pub war_justification_check: fn(w: &World, host: &dyn AiHost, owner: CountryId, target: u16) -> Result<(), &'static str>,
    pub war_declaration_check: fn(w: &World, host: &dyn AiHost, owner: CountryId, target: u16) -> Result<(), &'static str>,
    pub call_ally_check: fn(w: &World, host: &dyn AiHost, owner: CountryId, ally: u16, enemy: u16) -> Result<(), &'static str>,
    pub justify_days: fn(w: &World, owner: CountryId, target: u16) -> u32,
    pub ai_calls_ally: fn(w: &World, caller: u16, ally: u16) -> bool,
    pub guarantee_join_tension: fn(w: &World, g: u16) -> i32,
    pub declare_war_tension: fn(w: &World, defender: CountryId, base: i32) -> i32,
    pub justify_tension: fn(w: &World, owner: CountryId, target: u16, base: i32) -> i32,
    pub finish_justifications: fn(w: &mut World, host: &dyn AiHost),
    pub player_justify: fn(w: &mut World, host: &dyn AiHost, owner: CountryId, target: u16),
    pub player_declare: fn(w: &mut World, host: &dyn AiHost, owner: CountryId, target: u16),
    pub set_guarantee: fn(w: &mut World, owner: CountryId, target: u16, enabled: bool),
    pub leave_faction: fn(w: &mut World, host: &dyn AiHost, owner: CountryId),
    pub call_ally: fn(w: &mut World, host: &dyn AiHost, owner: CountryId, ally: u16, enemy: u16),
    pub declare_war_relation: fn(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId),
    pub declare_war_relation_with_origin:
        fn(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId, origin: Option<WarGoalOrigin>),
    pub declare_war: fn(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId),
    pub declare_war_using_wargoal: fn(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId),
    pub declare_war_with_type: fn(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId, kind: Option<&str>),
    pub declare_war_with_generator: fn(
        w: &mut World,
        host: &dyn AiHost,
        attacker: CountryId,
        defender: CountryId,
        kind: Option<&str>,
        generator: Option<Vec<u32>>,
    ) -> Result<(), String>,
    pub check_capitulations: fn(w: &mut World, host: &dyn AiHost),
    pub prune_ai_airborne: fn(w: &mut World),
    pub state_ai_airborne: fn(w: &mut World, host: &dyn AiOperationsHost, b: &mut Bin),
    pub player_managed: fn(w: &World, c: usize) -> bool,
    pub prune_ai_naval_staging: fn(w: &mut World),
    pub state_ai_naval_staging: fn(w: &mut World, b: &mut Bin),
}
