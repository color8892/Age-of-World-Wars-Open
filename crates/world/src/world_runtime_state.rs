use crate::state::{
    ai_naval, air_hour_runtime, air_recon, air_training, air_transport, air_volunteers, airborne_flight, bombing_budget, carrier_aircraft,
    carrier_battle, carrier_recovery, data_configuration, design_template_bonuses, direct_state_modifiers,
    division_template::TemplateCombat,
    elections,
    exile::{self},
    exile_air, faction_theaters, generated_navy_leaders,
    intelligence_coordination::IntelligenceCoordination,
    land_anti_air, logistics_runtime, missiles, naval_air_recon, naval_assessment,
    naval_construction::ComposedDesigns,
    naval_invasion as naval_invasion_state, naval_refit_voyages, naval_repair_return, naval_transfer_voyages, navy_leader_progress,
    navy_role_grants, navy_role_removals, nuclear, nuclear_strikes, opinion_amounts,
    paradrop::AirInvasion,
    peace::{self, PeacePending, WarContribution},
    player_journal::PlayerCommandJournal,
    power_balance, raids, rail_cache, repair_ship_fuel, sam_defence, sea_refuel, sea_route, state_recruitment, supply, supply_fairness,
    targeted_decision_runtime, targeted_decisions, targeted_runtime_state, unit_fuel,
    war_goal_origins::WarGoalOrigin,
};
use crate::types::{AirWing, res};
use crate::world_domain_state::{
    AirServiceState, ConflictState, FleetRegistry, SpecialProjectState, TacticsState, TransitState, WarGoalState,
};
use aoww_air_service::wing_policy::{self as air_reinforcement, self as air_wing_names};
use aoww_country::{decisions::DecisionState, missions::MissionState, tech_sharing::TechSharingState};
use aoww_data::modifiers;
use aoww_diplomacy::tension::WorldTensionState;
use aoww_economy::equipment_rewards as equipment_bonuses;
use aoww_economy::naval_designs;
use aoww_intel::{
    effects as intel_operation_effects, events as operative_events, lifecycle as operative_lifecycle, missions as operative_missions,
    networks as intel_networks, preparation as intel_preparation, sources as intel_sources,
};
use aoww_logistics::{
    equipment_types::EquipmentType,
    fuel::{self as airport_fuel, NavalFuelActivity, UnitFuelBuffer},
    lots as equipment_inventory,
    shipments::{self as lend_lease_missiles, self as sea_route_shipments, SeaSupplyShipment},
    trucks::{self as hub_trucks, TruckWearState},
};
use aoww_navy::{
    naval_condition, naval_engagement_policy, naval_hold, naval_invasion::NavalInvasion, naval_mines, naval_navigation, naval_organization,
    naval_search as naval_search_runtime, naval_search_stats_cache, naval_ship_combat, naval_ship_runtime, naval_support,
};
use aoww_operatives::operative_recruitment_runtime;
use aoww_types::WeatherCondition;
use std::collections::BTreeMap;

/// Session-level settings and the player's command journal, grouped out of [World].
#[derive(Clone)]
pub struct SessionState {
    pub human_country: Option<u16>,
    pub player_command_journal: PlayerCommandJournal,
    /// Game rules set to an option other than their default, sorted by rule (v131).
    pub game_rules: Vec<(String, String)>,
    pub data_configuration: data_configuration::DataConfiguration,
}

/// Per-province and per-division buffers of the hourly land-combat loop, grouped out of [World].
/// Most are rebuilt every hour or day; `prov_str`, `prov_divs`, `prov_divs_next`, `front`,
/// `front_len`, `in_front`, `controller_alt` and `advance` are still saved (see `state_all`).
#[derive(Clone)]
pub struct CombatScratch {
    /// Land-battle tactic state per battle and the tactics each country has enabled.
    pub tactics: TacticsState,
    /// Strength and division count per province, kept up to date incrementally
    /// during the hourly loop. Division counts are double-buffered there because
    /// movement reads the start-of-hour count while updating the next one.
    pub prov_str: Vec<i32>,
    /// Defensive strength per province (as `prov_str` is the attacking one).
    /// Rebuilt at the start of each day's hours, so not saved.
    pub prov_def: Vec<i32>,
    /// Division indices by province, rebuilt every hour (see `BattleView`).
    pub div_start: Vec<u32>,
    pub div_list: Vec<u32>,
    pub div_fill: Vec<u32>,
    /// Battle damage per division index this hour (see `BattleView`).
    pub dmg_org: Vec<i32>,
    pub dmg_str: Vec<i32>,
    /// Damage below a whole point (org, strength; millionths of FULL) carried
    /// to the next hour instead of being rounded away. Reset daily.
    pub dmg_carry: Vec<(i32, i32)>,
    pub prov_divs: Vec<u32>,
    pub prov_divs_next: Vec<u32>,
    /// Provinces that may see combat this hour (rebuilt daily, grown on captures).
    /// Sized to the province count so it never reallocates; `front_len` is in use.
    pub front: Vec<u32>,
    pub front_len: usize,
    pub in_front: Vec<bool>,
    /// Second controller buffer for the hourly loop (see `hours`).
    pub controller_alt: Vec<aoww_types::CountryId>,
    /// Per province: a province just captured from it, whose attackers should
    /// advance (`NO_HOP` if none). Double-buffered by hour (see `hours`).
    pub advance: [Vec<u32>; 2],
    /// Distance fields (hops to the target) of the player's move orders, one
    /// per (target, owner), rebuilt daily; divisions refer to them by slot.
    /// Provisional CAS ground-AA windows; zero-loss receipts prevent retry rolls.
    pub land_aa_receipts: Vec<land_anti_air::LandAaReceipt>,
    pub order_fields: Vec<Vec<u16>>,
    pub pressure: Vec<i32>,
    pub incoming: Vec<i32>,
    /// Per land province: flow-field distance to the nearest under-manned front
    /// of its controller, rebuilt daily by `ai` (`UNREACHED` if none in range).
    pub field: Vec<u16>,
    /// Maximum entrenchment of defending divisions per province.
    pub prov_entrench: Vec<u8>,
}

/// Per-country runtime tables that are not part of a larger domain, grouped out of [World]
#[derive(Clone)]
pub struct CountryRuntime {
    pub elections: Vec<elections::ElectionState>,
    /// Tension generated directly by this country (hundredths of a percent).
    pub tension_generated: Vec<i32>,
    /// Power balance value (-1.0 to 1.0) if enabled.
    pub power_balance: Vec<Option<f64>>,
    /// The balance behind each country's `power_balance` value (v141).
    pub power_balance_state: Vec<Option<power_balance::PowerBalance>>,
    pub equipment_rewards: Vec<equipment_bonuses::EquipmentReward>,
    pub energy_priorities: Vec<Option<[u8; 3]>>,
    /// Active dynamic modifier names per country.
    pub country_dynamic_mods: Vec<std::collections::BTreeSet<String>>,
    /// Victory points added by scripts: (province, points on top of the game's).
    pub vp_extra: Vec<(u32, i32)>,
    /// Per country: modifiers from `ideas` and `grand_doctrines`, refreshed
    /// when they change (see `refresh_country_mods`). Derived, so not saved.
    pub country_mods: Vec<modifiers::CountryMods>,
    /// Physical controllers contributing catalog modifiers at the last
    /// reconciliation. Rebuilt with country_mods on initialization and load.
    pub catalog_modifier_control: std::collections::BTreeSet<(u32, aoww_types::CountryId)>,
    /// Per country and template: its combat numbers with the equipment its
    /// technology unlocks (None without game data). Derived, not saved.
    pub template_combat: Vec<Vec<Option<TemplateCombat>>>,
    /// Resources one unit of each line kind costs, following the country's
    /// research (`enable_equipments`): the current variant's own cost, or
    /// the archetype's before anything is unlocked. Derived from `researched`.
    pub line_costs: Vec<[[i32; res::N]; EquipmentType::ALL.len()]>,
    pub construction: Vec<aoww_country::ai::Construction>,
    pub design_template_bonuses: Vec<design_template_bonuses::DesignTemplateBonus>,
    pub next_design_template_bonus_id: u64,
    /// Influence points scripts added to each country inside its faction, in millionths
    /// (`World::faction_influence_score`).
    pub faction_influence_added: Vec<i64>,
    /// Bombing damage (hit points, millionths) and convoys each country took since the last weekly tick.
    pub weekly_bombed: Vec<i64>,
    pub weekly_convoys_lost: Vec<i64>,
    /// The strategic-bombing share of `war_contribution`, which decays monthly.
    pub bombing_war_score: Vec<WarContribution>,
    /// Per country: the tag a dynamic country in use stands for (`NONE` for every other country).
    pub dynamic_original: Vec<u16>,
    pub dynamic_reserved: Vec<bool>,
    /// Returned casualties not yet whole people, per country, in millionths of a person
    /// (`casualty_trickleback`; v97).
    pub trickle_carry: Vec<i64>,
}

/// Per-state tables of ownership-adjacent data, grouped out of [World]
#[derive(Clone)]
pub struct StateGrid {
    pub state_eff: Vec<i32>,
    /// Current state cores. Scripted core changes are mutable and saved.
    pub state_cores: Vec<Vec<u16>>,
    /// People added to each state's population by monthly growth, on top of the 1936 figure in the
    /// game data (`World::state_population`). It only grows.
    pub state_population_growth: Vec<i64>,
    /// Countries with an explicit claim on each state, sorted by country id.
    pub state_claims: Vec<Vec<u16>>,
    /// States currently marked as demilitarized by history or script.
    pub state_demilitarized: Vec<bool>,
    /// States the player ordered scorched earth in: when the enemy takes the
    /// state, its industry burns (see `apply_scorched_earth`).
    pub state_scorched: Vec<bool>,
    pub state_dynamic_mods: Vec<std::collections::BTreeSet<String>>,
    pub state_recruitment: Vec<state_recruitment::StateRecruitment>,
    pub direct_state_modifiers: Vec<direct_state_modifiers::DirectStateModifiers>,
    /// Static modifiers on provinces (`add_province_modifier`), as (province, modifier), sorted (v126).
    pub province_modifiers: Vec<(aoww_types::ProvinceId, String)>,
    /// Holders at the last state-control pulse; pending changes survive clones and saves.
    pub state_control_watch: Vec<aoww_types::CountryId>,
    /// Prevailing weather condition per province, updated daily.
    pub weather: Vec<WeatherCondition>,
}

/// Per-zone air and naval control summaries, grouped out of [World].
#[derive(Clone, Default)]
pub struct ZoneState {
    /// Dominant air superiority per strategic air zone: Option<(country, dominance_ratio)>.
    pub air_superiority: Vec<Option<(u16, u16)>>,
    /// Effective Close Air Support (CAS) presence per zone and country.
    pub cas: Vec<Vec<i32>>,
    /// Effective Strategic Bomber presence per zone and country.
    pub bombers: Vec<Vec<i32>>,
    /// Dominant naval supremacy per strategic sea zone: Option<(country, dominance_ratio)>.
    pub naval_supremacy: Vec<Option<(u16, u16)>>,
    /// Effective naval supremacy points per sea zone and country.
    pub naval_presence: Vec<Vec<u32>>,
    /// Effective convoy raiders per sea zone and country.
    pub raiders: Vec<Vec<u32>>,
    /// Effective convoy escorts per sea zone and country.
    pub escorts: Vec<Vec<u32>>,
}

/// National focus trees and progress, grouped out of [World].
/// Opinion modifiers between countries, grouped out of [World].
#[derive(Clone, Default)]
pub struct OpinionState {
    pub modifiers: Vec<(u16, u16, String)>,
    pub expiry: Vec<(u16, u16, String, u32)>,
    /// Legacy save anchor, sorted by (from,to,id). New decay uses calendar
    /// events and mutable raw amounts rather than elapsed time from this day.
    pub started: Vec<(u16, u16, String, u32)>,
    pub amounts: Vec<opinion_amounts::OpinionAmount>,
    pub decay_day: Option<u32>,
}

/// Wars, war goals, contributions and peace conferences, grouped out of [World].
#[derive(Clone, Default)]
pub struct WarState {
    /// Civil wars, border wars and raids.
    pub conflicts: ConflictState,
    /// Air and naval control summaries per strategic zone.
    pub zones: ZoneState,
    pub war_coalitions: peace::WarCoalitions,
    /// Running wars with their start and last measured front position.
    pub war_log: Vec<aoww_country::ai::WarRecord>,
    /// Whether a country the human player defeats waits for their peace
    /// conference (set by the front ends; off keeps the immediate annexation).
    pub peace_conference: bool,
    /// Collapsed countries waiting for the player's conference.
    pub peace_pending: Vec<PeacePending>,
    /// Contribution accumulated against each opposing country during a war.
    pub war_contribution: Vec<WarContribution>,
    /// First occupation credit, retained through recaptures until war settlement.
    pub war_capture_credit: Vec<(u16, u16, u32)>,
    /// Surrendered countries stay in their coalition's war until its conference.
    pub peace_capitulated: Vec<bool>,
    /// Per country: the day its current stretch of war began, `u32::MAX` at peace (v123). Derived
    /// daily from the war table; kept out of the checksum like other bookkeeping of it.
    pub war_since: Vec<u32>,
    /// Direct declarations with a recorded war-goal cause; old/coalition wars
    /// without a recoverable cause remain unknown rather than borrowing goals.
    pub war_goal_origins: Vec<WarGoalOrigin>,
}

/// Targeted decision runtime, grouped out of [World].
#[derive(Clone, Default)]
pub struct TargetedDecisionState {
    /// Authoritative retained E8/100 instances, including idle/cooldown rows.
    pub runtime: Vec<Vec<targeted_runtime_state::TargetedRuntimeInstance>>,
    /// Derived front-end projection; never decoded into native runtime state.
    pub active: Vec<Vec<targeted_decision_runtime::ActiveTargetedDecision>>,
    /// Per country: the `fire_only_once` targeted decisions taken, by (category, decision, target).
    pub taken: Vec<Vec<(String, String, aoww_types::TargetId)>>,
    /// Per country: targeted decisions cooling down (category, decision, day it ends).
    pub cooldowns: Vec<Vec<(String, String, u32)>>,
    /// Per-target launch/retry and completion cooldown ledger (v117).
    pub uses: Vec<Vec<targeted_decisions::TargetedUse>>,
}

/// Governments in exile, grouped out of [World].
#[derive(Clone, Default)]
pub struct ExileState {
    pub air_wings: Vec<exile_air::ExileAirWing>,
    pub veteran_manpower: Vec<i64>,
    /// Per country: the country it is a government in exile in (v122).
    pub hosts: Vec<Option<u16>>,
    /// Per country: exile manpower gained since going into exile, for the cap on it (v124).
    pub manpower_gained: Vec<i64>,
    /// Exiled army leader levels (`GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS`) already granted per
    /// country, one bit each, since it went into exile (v125).
    pub leader_levels: Vec<u8>,
    /// Divisions escaping to their host, off the map until they arrive (v125).
    pub escapes: Vec<exile::EscapingDivision>,
}

/// Faction membership, rules, theaters and sharing, grouped out of [World].
#[derive(Clone, Default)]
pub struct FactionState {
    /// Per country: its faction leader if in a faction, else None.
    pub leader: Vec<Option<u16>>,
    pub rules: Vec<Vec<String>>,
    pub joined_day: Vec<Option<u32>>,
    pub kicked_until: Vec<(u16, u16, u32)>,
    pub doctrine_sharing: Vec<faction_theaters::FactionDoctrineSharing>,
    pub theaters: Vec<faction_theaters::FactionTheater>,
    pub initiative: Vec<f64>,
    pub mastery_sharing_month: Option<u32>,
}

/// Railways, supply hubs and the supply network, grouped out of [World].
#[derive(Clone, Default)]
pub struct LogisticsState {
    pub transit: TransitState,
    /// What the divisions in each province need (hundredths), and the share
    /// of it the province covers (per mille), rebuilt daily.
    pub supply_demand: Vec<i32>,
    pub supply_ratio: Vec<u16>,
    /// Flow capacity delivered to each supply hub province (rebuilt daily).
    pub hub_supply: Vec<f32>,
    /// Estimated train requirement from the current capital-to-hub railway
    /// graph, in train units.
    pub train_need: Vec<f32>,
    /// Live railway graph in CSR form. Scripts may add new rail connections,
    /// so topology and levels must travel together through saves and snapshots.
    pub railway_start: Vec<u32>,
    pub railway_adj: Vec<u32>,
    /// Current level for each directed edge in `railway_start` / `railway_adj`.
    pub railway_levels: Vec<u8>,
    /// Damaged built levels on the same directed edges. Effective capacity
    /// uses `railway_levels`; repair restores these levels without adding a
    /// second railway on the same segment.
    pub railway_damage: Vec<u8>,
    /// Days before rail in each province can be used after hostile capture.
    pub railway_conversion_cooldown: Vec<u16>,
    /// Hub motorization level and the country that paid its truck cost.
    pub hub_motorization: Vec<u8>,
    pub hub_motorization_owner: Vec<u16>,
    /// Transient cache of the demand-independent supply network; never saved or hashed.
    pub supply_network_cache: supply::NetworkCache,
    pub supply_fairness_runtime: supply_fairness::SupplyFairnessRuntime,
    pub hub_truck_allocations: Vec<hub_trucks::HubTruckAllocation>,
    pub airport_fuel_buffers: Vec<airport_fuel::AirportFuelBuffer>,
    pub logistics_buildings: Vec<logistics_runtime::LogisticsBuilding>,
    pub unit_fuel_buffers: Vec<UnitFuelBuffer>,
    pub unit_fuel_last_hour: Option<u64>,
    pub repair_ship_fuel: Vec<repair_ship_fuel::NavalShipFuelBuffer>,
    /// Invalidates the derived hourly fuel reach map after supply or infrastructure changes.
    /// This is transient and is never part of the save or checksum.
    pub fuel_reach_epoch: u64,
    pub supply_rail_cache: rail_cache::RailCache,
    pub truck_wear: TruckWearState,
    /// Known train lots are a subset of the total above; old/start stock remains unknown.
    pub train_inventory: Vec<equipment_inventory::EquipmentLots>,
    /// Fractional train losses from logistics strikes, stored as millionths.
    pub train_loss_carry: Vec<u64>,
    /// Accumulated logistics disruption at each supply-hub province, in
    /// hundredths. It recovers each day and reduces local supply throughput.
    pub supply_disruption: Vec<u32>,
    /// Fractional railway damage from logistics strikes, accumulated per state
    /// in millionths until a whole damage level can be applied.
    pub railway_spill_carry: Vec<u64>,
    /// Previous daily controller, used to detect captures from combat or scripts.
    pub railway_controller_snapshot: Vec<u16>,
    /// Per province: `RAIL_LAND` on a railway connected to its controller's
    /// capital through the controller's own territory, `RAIL_NAVAL` on one
    /// supplied by sea, else `RAIL_NONE` (rebuilt daily).
    pub rail_connected: Vec<u8>,
}

/// Intelligence networks, operatives and their missions, grouped out of [World].
#[derive(Clone, Default)]
pub struct IntelState {
    /// Named operative candidates (`create_operative_leader`), recruits in progress and the
    /// identities of delivered operatives; an agency operative links to one by `identity`.
    pub recruitment: operative_recruitment_runtime::OperativeRecruitmentRuntime,
    pub operative_lifecycle: operative_lifecycle::OperativeLifecycle,
    pub preparation: intel_preparation::IntelPreparationState,
    pub operative_mission_state: operative_missions::OperativeMissionState,
    pub operative_event_state: operative_events::OperativeEventState,
    pub source_pools: Vec<intel_sources::IntelSourcePool>,
    pub effects: intel_operation_effects::IntelEffects,
    pub network_state: intel_networks::IntelNetworkState,
    pub coordination: IntelligenceCoordination,
}

/// Nuclear, missile and surface-to-air defence state, grouped out of [World].
#[derive(Clone, Default)]
pub struct StrategicWeaponsState {
    pub special_projects: SpecialProjectState,
    /// Available nuclear and thermonuclear weapons; reservations belong to raids.
    pub nuclear_stock: Vec<[u32; 2]>,
    pub nuclear_reactors: Vec<nuclear::Reactor>,
    pub nuclear_production: Vec<nuclear::NuclearProduction>,
    pub nuclear_strikes: Vec<nuclear_strikes::NuclearStrike>,
    pub nuclear_history: Vec<nuclear_strikes::NuclearResult>,
    pub nuclear_building_damage: Vec<nuclear_strikes::NuclearBuildingDamage>,
    pub missile_lend_lease_origins: Vec<lend_lease_missiles::MissileOriginPool>,
    pub missile_stock: Vec<BTreeMap<u32, u32>>,
    pub sam_defence_launchers: Vec<u32>,
    pub sam_defence_policies: Vec<sam_defence::SamDefencePolicy>,
    pub sam_interception_attempts: Vec<sam_defence::SamInterceptionAttempt>,
    pub missile_launchers: Vec<missiles::MissileLauncher>,
    pub missile_strikes: Vec<missiles::MissileStrike>,
    pub missile_history: Vec<missiles::MissileResult>,
    pub next_nuclear_strike_id: u32,
    pub next_missile_launcher_id: u32,
    pub next_missile_strike_id: u32,
}

/// Air wings, air missions, recon, transport and air runtime state, grouped out of [World].
#[derive(Clone, Default)]
pub struct AirState {
    pub air_service: AirServiceState,
    pub experience: Vec<i32>,
    pub recon_intel: Vec<air_recon::ReconIntel>,
    pub recon_spots: Vec<air_recon::ReconSpot>,
    pub supply_drops: Vec<air_transport::AirSupplyDrop>,
    /// Airborne invasion plans (C4b, v81), by id.
    pub invasions: Vec<AirInvasion>,
    pub wing_experience: Vec<raids::WingExperience>,
    /// Paid non-transport flights and the per-wing fractional pilot XP/count.
    pub wing_flights: Vec<air_training::AirWingFlight>,
    pub hour_runtime: air_hour_runtime::AirHourRuntime,
    /// Shared national fractional debit across air, army and navy fuel transfers.
    pub fuel_carry: Vec<u32>,
    /// Active air wings in service.
    pub wings: Vec<AirWing>,
    pub wing_names: Vec<air_wing_names::AirWingName>,
    pub reinforcement: Vec<air_reinforcement::AirReinforcement>,
    /// Air wings on loan as volunteers (v228).
    pub air_volunteers: Vec<air_volunteers::AirVolunteer>,
    pub bombing_runtime: bombing_budget::BombingRuntime,
    pub airborne_runtime: airborne_flight::AirborneRuntime,
}

/// Naval construction, fleets, repairs, invasions and naval runtime state, grouped out of [World].
#[derive(Clone, Default)]
pub struct NavalState {
    pub fleet_registry: FleetRegistry,
    pub air_recon_spots: Vec<naval_air_recon::NavalReconSpot>,
    pub air_recon_last_hour: Option<u64>,
    /// Naval invasion plans and divisions crossing the sea (C4c, v82).
    pub invasions: Vec<NavalInvasion>,
    /// Daily dockyard progress toward building warships, submarines, and convoys [ships, subs, convoys].
    pub progress: Vec<[i32; 3]>,
    pub search_runtime: naval_search_runtime::NavalSearchRuntime,
    pub fuel_activity: Vec<NavalFuelActivity>,
    pub designs: Vec<Vec<naval_designs::NavalDesign>>,
    pub historical_designs: Vec<Vec<naval_designs::NavalHistoricalDesign>>,
    pub history_start_day: Option<u32>,
    pub name_reservations: Vec<naval_designs::NavalNameReservation>,
    pub mastery_last_hour: Option<u32>,
    pub port_repair_policies: BTreeMap<u32, naval_designs::NavalPortRepairPolicy>,
    pub fleet_repair_policies: BTreeMap<u32, naval_repair_return::FleetRepairPolicy>,
    pub fleet_aggression: BTreeMap<u32, naval_engagement_policy::FleetEngagementPolicy>,
    pub strength_observations: Vec<naval_assessment::NavalStrengthObservation>,
    pub repair_returns: BTreeMap<u64, naval_repair_return::NavalRepairReturn>,
    pub transfer_voyages: BTreeMap<u64, naval_transfer_voyages::NavalTransferVoyage>,
    pub hold_orders: BTreeMap<u32, naval_hold::NavalHoldOrder>,
    pub refit_voyages: BTreeMap<u64, naval_refit_voyages::NavalRefitVoyage>,
    pub repair_return_last_hour: Option<u32>,
    pub runtime: naval_ship_runtime::ShipRuntime,
    pub fleets: std::collections::BTreeMap<u32, naval_ship_runtime::FleetId>,
    pub battles: Vec<naval_ship_combat::BattleReport>,
    pub engagements: std::collections::BTreeMap<u16, naval_ship_combat::NavalEngagement>,
    pub work: Vec<naval_designs::NavalWorkOrder>,
    pub equipment_snapshots: std::collections::BTreeMap<u64, naval_designs::NavalEquipmentSnapshot>,
    pub repair_limits: Vec<u32>,
    pub repair_paused: std::collections::BTreeSet<u64>,
    /// Derived daily use, shared by repair, construction and refit allocation.
    pub dockyards_used: Vec<u32>,
    pub organization: naval_organization::NavalOrganization,
    pub condition_runtime: naval_condition::NavalConditionRuntime,
    pub support_runtime: naval_support::NavalSupportRuntime,
    pub mine_runtime: naval_mines::NavalMineRuntime,
    pub navigation_runtime: naval_navigation::NavalNavigationRuntime,
    pub ai_naval_staging: Vec<ai_naval::AiNavalStaging>,
    pub sea_shipments: Vec<naval_invasion_state::SeaShipment>,
    pub sea_supply_shipments: Vec<SeaSupplyShipment>,
    pub sea_refuel_runtime: sea_refuel::SeaRefuelRuntime,
    pub sea_supply_day: u32,
    /// (owner, receiving port, hundredths) funded by the latest ground supply
    /// refresh; fuel reach seeds read these instead of re-planning (v208).
    pub sea_supply_funded: Vec<(u16, u32, u32)>,
    pub sailing_routes: std::collections::BTreeMap<u32, sea_route_shipments::SeaRoute>,
    pub sea_trade_routes: std::collections::HashMap<(u16, u16), sea_route::TradeRouteCache>,
    pub carrier_air_wings: Vec<carrier_aircraft::CarrierAirWing>,
    pub carrier_battle_decks: Vec<carrier_battle::CarrierBattleDeck>,
    pub carrier_recoveries: Vec<carrier_recovery::CarrierRecovery>,
    pub naval_search_stats_cache: naval_search_stats_cache::NavalSearchStatsCache,
    /// Derived fuel use of naval designs, kept across hours and days (never saved; a clone starts empty).
    pub naval_design_fuel: unit_fuel::NavalDesignFuel,
    /// Derived ship stats of design recipes (never saved; a clone starts empty).
    pub composed_designs: ComposedDesigns,
    pub navy_leader_progress: Vec<navy_leader_progress::NavyLeaderProgress>,
    pub generated_navy_leaders: Vec<generated_navy_leaders::GeneratedNavyLeader>,
    pub navy_role_grants: Vec<navy_role_grants::NavyRoleGrant>,
    pub navy_role_grant_timers: Vec<navy_role_grants::NavyRoleGrantTimer>,
    pub navy_role_removals: Vec<navy_role_removals::NavyRoleRemoval>,
}

impl NavalState {
    fn available(ship: &naval_ship_runtime::ShipInstance) -> bool {
        ship.status == naval_ship_runtime::ShipStatus::Available && ship.hp > 0.0
    }

    pub fn available_ship(&self, id: u64) -> Option<&naval_ship_runtime::ShipInstance> {
        self.runtime.ship(naval_ship_runtime::ShipId(id)).filter(|s| Self::available(s))
    }

    /// The runtime exposes active hulls in unique ship-ID order.
    pub fn available_ships(&self) -> impl Iterator<Item = &naval_ship_runtime::ShipInstance> {
        self.runtime.active_ships().filter(|s| Self::available(s))
    }
}

/// Government-level decision, war-goal, technology-sharing and world-tension state, grouped out of [World].
#[derive(Clone)]
pub struct Statecraft {
    pub missions: MissionState,
    pub decisions: DecisionState,
    pub targeted: TargetedDecisionState,
    pub tech_sharing: TechSharingState,
    pub war_goals: WarGoalState,
    pub world_tension: WorldTensionState,
}

impl LogisticsState {
    pub fn truck_wear_source_ready(&self) -> Result<(), String> {
        self.truck_wear.source_error.clone().map_or(Ok(()), Err)
    }

    pub fn truck_wear_active(&self) -> bool {
        self.truck_wear.work.iter().any(|w| w.count > 0)
    }

    pub fn clear_hub_trucks_country(&mut self, c: u16) {
        self.truck_wear.work.retain(|w| w.owner != c);
        self.truck_wear.carry.retain(|w| w.owner != c);
        self.hub_truck_allocations.retain(|r| r.owner != c);
        for r in &mut self.hub_truck_allocations {
            r.lots.clear_origin_sender(c);
        }
    }

    pub fn railway_edge_index(&self, a: u32, b: u32) -> Option<usize> {
        let a = a as usize;
        let row = *self.railway_start.get(a)? as usize..*self.railway_start.get(a + 1)? as usize;
        self.railway_adj.get(row.clone())?.binary_search(&b).ok().map(|offset| row.start + offset)
    }
}

/// Borrow only the ledgers that can change after aircraft and ship losses.
/// Both tasks see the same surviving wings and neither can reorder the roster.
pub struct AirCrewSettlement<'a> {
    pub air: &'a AirState,
    pub crews: &'a mut Vec<exile_air::ExileAirWing>,
}

pub struct MineSettlement<'a> {
    pub wings: &'a [AirWing],
    pub alive: &'a [bool],
    pub ships: &'a naval_ship_runtime::ShipRuntime,
    pub mines: &'a mut naval_mines::NavalMineRuntime,
}

pub fn split_air_naval_settlement(world: &mut crate::World) -> (AirCrewSettlement<'_>, MineSettlement<'_>) {
    (
        AirCrewSettlement { air: &world.air, crews: &mut world.people.exile.air_wings },
        MineSettlement { wings: &world.air.wings, alive: &world.alive, ships: &world.naval.runtime, mines: &mut world.naval.mine_runtime },
    )
}
