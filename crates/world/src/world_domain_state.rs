use crate::state::{
    aces, advisor_traits, ai_airborne, army_abilities, army_hq, border_war, captured_army_leaders, catalog_buildings,
    civil_war::CivilWar,
    country_collaboration,
    division_template::DivisionTemplate,
    exile::{self},
    land_tactics, leader_role_expiry, leader_sickness, lend_lease_experience,
    paradrop::{Lift, ParaDrop},
    raids,
    resource_effects::{self, ResourceRight},
    special_projects, supportive_scientists, timed_leader_traits,
    transport_planes::TransportSortie,
    unit_doctrine_mastery, value_flags, volunteers,
};
use crate::types::{
    Agency, Army, ArmyGroup, BattlePlan, Fleet, GlobalFlag, LeaderProgress, ProductionLine, ResourceSabotage, Training, res,
};
use crate::variable_store::VariableStore;
use crate::world_runtime_state::{ExileState, FactionState, OpinionState};
use aoww_air_service as aircraft_service_runtime;
use aoww_country::ai::Project;
use aoww_country::special_projects as sp_data;
use aoww_data::{characters, world_data as game_data};
use aoww_diplomacy::{self as diplomacy, subjects::SubjectState};
use aoww_economy::{
    equipment_designs::{self as aircraft_designs, self},
    equipment_market::{self as licenses, self as market},
    mio::{self, MioResearchWork},
    production as equipment_conversion, production as equipment_refit,
    trade::TradeState,
};
use aoww_logistics::lots::{self as equipment_inventory, self as equipment_readiness, KINDS};
use aoww_logistics::{lend_lease, shipments as lend_lease_shipments};
use aoww_navy::naval_invasion::{Landing, Sailing};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

#[derive(Clone)]
pub struct DiplomacyState {
    pub subjects: SubjectState,
    /// Opinion modifiers between countries, grouped out of [World].
    pub opinions: OpinionState,
    /// Guarantees active per country: guarantees[c] contains tags guaranteed by c.
    pub guarantees: Vec<Vec<u16>>,
    pub factions: FactionState,
    /// Bilateral diplomacy created by player and AI requests.
    pub military_access: Vec<(u16, u16)>, // (granter, beneficiary)
    /// Non-aggression pacts: sorted pair, expiry day, day signed (v99; older saves had a 365-day
    /// pact and no signing day).
    pub non_aggression: Vec<(u16, u16, u32, u32)>,
    pub pending_diplomacy: Vec<diplomacy::requests::DiplomaticRequest>,
    pub diplomacy_outcomes: Vec<diplomacy::requests::DiplomaticOutcome>,
    /// (lower country, higher country, until day, start day): one row per pair
    /// that made peace and may not fight yet, sorted (docs/country.md#truce-nap-clocks).
    pub truces: Vec<(u16, u16, u32, u32)>,
    pub embargoes: Vec<(u16, u16)>,
    pub market_access: Vec<(u16, u16)>,
    /// Diplomatic relations (v141): running improve-relations actions as sorted (actor, target),
    /// the opinion they built as sorted (holder, towards, thousandths) and the lend-lease value
    /// a receiver remembers as sorted (receiver, sender, IC thousandths).
    pub relation_boosts: Vec<(u16, u16)>,
    pub improved_opinion: Vec<(u16, u16, i64)>,
    /// Sorted unique (owner,target,static modifier ID), directed native relations.
    pub relation_modifiers: Vec<(u16, u16, String)>,
}

#[derive(Clone)]
pub struct WarGoalState {
    pub wargoals: Vec<Vec<u16>>,
    pub wargoal_book: diplomacy::wargoals::WargoalBook,
    /// War goal being justified: (target, day it is ready).
    pub justifying: Vec<Option<(u16, u32)>>,
}

#[derive(Clone, Default)]
pub struct SpecialProjectState {
    /// Special projects (v143): breakthrough progress per country and specialization (in
    /// ten-thousandths of a point), scientists, facilities and per-country project progress.
    pub sp_breakthrough: Vec<Vec<i64>>,
    pub sp_scientists: Vec<sp_data::Scientist>,
    pub sp_facilities: Vec<sp_data::Facility>,
    pub sp_projects: Vec<special_projects::ProjectState>,
    /// The project scripts are running for, while they run (not saved).
    pub sp_ctx: Option<special_projects::SpCtx>,
    pub sp_support: Vec<supportive_scientists::SupportScientist>,
}

/// Trade, lend-lease and the equipment market, grouped out of [World].
#[derive(Clone)]
pub struct Commerce {
    pub trade: TradeState,
    pub lend_lease: LendLeaseState,
    pub equipment_market: EquipmentMarketState,
}

#[derive(Clone)]
pub struct LendLeaseState {
    pub lend_lease_origins: Vec<lend_lease_experience::LendLeasePool>,
    pub named_lend_lease_xp_carry: Vec<lend_lease_experience::NamedLendLeaseXpCarry>,
    /// Lend-leases, sorted by (sender, receiver) (v129).
    pub lend_leases: Vec<lend_lease::LendLease>,
    /// Lend-lease deliveries at sea (v131).
    pub lend_lease_shipments: Vec<lend_lease_shipments::LendLeaseShipment>,
}

#[derive(Clone)]
pub struct MioState {
    /// Each country's military industrial organizations, sorted by (country, organization) (v127).
    pub mios: Vec<mio::MioInstance>,
    /// Active design teams: (country, research slot, organization catalog index), sorted.
    pub mio_research_teams: Vec<(u16, u8, u16)>,
    /// Fixed-point work retained when an active project's team changes (v135), sorted by country/slot.
    pub mio_research_work: Vec<MioResearchWork>,
}

#[derive(Clone)]
pub struct EquipmentMarketState {
    /// The equipment market (v133): offers sorted by (seller, kind), purchase contracts,
    /// subsidies, embargoes as sorted (from, to) and granted market access as sorted pairs.
    pub equipment_offers: Vec<market::MarketOffer>,
    pub purchase_contracts: Vec<market::PurchaseContract>,
    pub equipment_subsidies: Vec<market::EquipmentSubsidy>,
    pub leased_ic: Vec<(u16, u16, i64)>,
    /// Production licenses, sorted by (licensor, licensee, equipment) (v130).
    pub licenses: Vec<licenses::ProductionLicense>,
    pub production_licensing: licenses::ProductionLicensingState,
}

#[derive(Clone)]
pub struct BuildingState {
    /// Infrastructure levels sabotaged in each province (a new infrastructure
    /// project repairs them first).
    pub infra_damage: Vec<u8>,
    /// Land fort / bunker levels per province (0..=10).
    pub land_forts: Vec<u8>,
    pub land_fort_damage: Vec<u8>,
    /// Coastal fort / coastal bunker levels per province (0..=10).
    pub coastal_forts: Vec<u8>,
    /// Live air base levels per state (0..=10).
    pub state_air_base: Vec<u8>,
    pub state_anti_air: Vec<u8>,
    pub state_radar: Vec<u8>,
    /// Live factory counts per state (country AI builds more).
    pub state_civ: Vec<i32>,
    pub state_mil: Vec<i32>,
    /// Damaged levels remain built slots until repaired; only live levels
    /// contribute production. Bombing moves a level from live to damaged.
    pub state_civ_damage: Vec<i32>,
    pub state_mil_damage: Vec<i32>,
    pub state_dock: Vec<i32>,
    /// Country-owned off-map civil factories, military factories and dockyards.
    pub offsite_buildings: Vec<[i32; 3]>,
    /// Live refinery count per state (the queue builds more).
    pub state_refinery: Vec<i32>,
    /// Infrastructure levels built during the game, on top of the data's
    /// starting levels (capped at 5 like the game). The source of truth for
    /// the derived arrays below, so it is what gets saved.
    pub infra_bonus: Vec<u8>,
    /// Effective infrastructure per province (`st.infra + bonus`, max 5).
    pub infra_eff: Vec<i32>,
    /// Supply-flow drop per province with the effective infrastructure.
    pub supply_drop: Vec<i32>,
    /// Local supply per province with the effective infrastructure.
    pub local_supply: Vec<i32>,
    pub state_extra_slots: Vec<i32>,
    pub catalog_buildings: Vec<catalog_buildings::CatalogBuilding>,
    pub catalog_construction: Vec<catalog_buildings::CatalogProject>,
    pub state_rocket_sites: Vec<u8>,
    pub state_energy_infrastructure: Vec<u8>,
    pub state_industrial_infrastructure: Vec<u8>,
}

#[derive(Clone)]
pub struct OccupationState {
    /// Occupation compliance in hundredths of a percent, per state.
    pub state_compliance: Vec<u16>,
    /// Actual resistance and its daily target, in hundredths of a percent.
    pub state_resistance: Vec<u16>,
    pub state_resistance_target: Vec<u16>,
    /// Extra resistance target from operations (`operation_boost_resistance`),
    /// in hundredths of a percentage point; it lasts while the state stays occupied.
    pub state_resistance_boost: Vec<u16>,
    /// Garrison strength supplied in each state, per mille of its need.
    pub state_garrison_coverage: Vec<u16>,
    /// Selected division template and personnel/equipment reserved for
    /// occupation duty. Reserved resources are removed from the field pool.
    pub garrison_template: Vec<u8>,
    pub garrison_manpower: Vec<i64>,
    pub garrison_equipment: Vec<[i64; KINDS]>,
    pub default_occupation_law: Vec<u16>,
    /// (occupier, original owner, law index). Sparse overrides of the default.
    pub occupation_policies: Vec<(u16, u16, u32)>,
    /// Resistance targets added by `add_resistance_target`.
    pub resistance_mods: Vec<value_flags::ResistanceMod>,
    /// `force_enable_resistance` / `force_disable_resistance` rules, in the order they were set.
    pub resistance_rules: Vec<value_flags::ResistanceRule>,
    /// (state, country) where `start_resistance = TAG` named a country other than the original owner; sorted.
    pub resistance_country: Vec<(u32, u16)>,
    /// Identity, cached eligibility and hysteresis are independent persistent
    /// inputs. Unknown must not be reconstructed from today's threshold value.
    pub occupation_runtime: crate::occupation_runtime::OccupationRuntime,
    pub country_collaboration: Vec<country_collaboration::CountryCollaboration>,
    /// Fractional compliance growth below one state_compliance unit, carried
    /// across days so modifiers and partial garrison coverage do not vanish
    /// through daily integer rounding. Units are 1 / 1,000,000 of compliance.
    pub state_compliance_growth_remainder: Vec<i32>,
    /// (state, former occupier, compliance hundredths): what an occupier held
    /// in a state it lost, decaying daily (docs/country.md#occupation-engine-rules).
    /// Sorted, one row per (state, occupier).
    pub compliance_memory: Vec<(u16, u16, u16)>,
    pub state_compliance_owner: Vec<u16>,
    pub garrison_last_loss_day: Option<u32>,
}

#[derive(Clone)]
pub struct ArmyCommandState {
    /// The id the next division created in play will take.
    pub next_div_id: u32,
    /// The player's armies: named groups with a commander and a plan.
    pub armies: Vec<Army>,
    pub next_army_id: u32,
    /// The player's army groups; each holds several armies under a field marshal.
    pub army_groups: Vec<ArmyGroup>,
    pub next_army_group_id: u32,
    /// Drawn battle plans of every country.
    pub battle_plans: Vec<BattlePlan>,
    pub next_plan_id: u32,
    /// The divisions (by id, sorted) that held the front line in the last hour of the last day;
    /// the others in a battle wait in reserve (v98).
    pub front_line: Vec<u32>,
    /// Each country's preferred tactic, if it chose one.
    pub preferred_tactics: Vec<land_tactics::PreferredTactic>,
    pub ai_airborne_operations: BTreeMap<u16, ai_airborne::AiAirborneOperation>,
    pub army_ability_activations: Vec<army_abilities::ActiveArmyAbility>,
    pub land_reserve_front: Vec<(u32, u32)>,
    pub land_reserve_battles: Vec<u32>,
    pub army_hq_deployments: Vec<army_hq::ArmyHqDeployment>,
    pub volunteer_deployments: Vec<volunteers::VolunteerDeployment>,
    pub next_faction_theater_id: u32,
    pub theater_mastery_carry: Vec<unit_doctrine_mastery::TheaterMasteryCarry>,
    /// Cached `theatres::border_distance` per `(owner, enemy)` keyed by `(land_rail_hash, border)`.
    pub theatre_distance_cache: HashMap<(u16, u16), (u64, Vec<u32>, Vec<u16>)>,
}

#[derive(Clone)]
pub struct PeopleState {
    /// Governments in exile: their air wings, manpower, leaders and escaping divisions.
    pub exile: ExileState,
    pub captured_army_leaders: Vec<captured_army_leaders::CapturedArmyLeader>,
    pub next_army_capture_id: u64,
    /// Experience and level ups of commanders and marshals.
    pub leader_progress: Vec<LeaderProgress>,
    /// Army leaders made in play (exiled army leaders), in the order they were made (v125). Their
    /// characters follow the game files' in `character_data`.
    pub generated_leaders: Vec<exile::GeneratedLeader>,
    /// Commanders whose role changed in play, by character: 0 none, 1 corps commander, 2 field
    /// marshal (v126). Applied over the game files' in `character_data`.
    pub leader_roles: Vec<(u32, u8)>,
    /// Traits added to and removed from characters' roles after the start, by character (and an
    /// at-sign and the slot for an advisor role).
    pub traits_added: std::collections::BTreeMap<String, Vec<String>>,
    pub traits_removed: std::collections::BTreeMap<String, Vec<String>>,
    /// Recruited characters per country.
    pub characters: Vec<std::collections::BTreeSet<String>>,
    /// Flags set on individual characters, by index into
    /// `CharacterData::characters` (`set_character_flag` and its trigger).
    pub character_flags: Vec<std::collections::BTreeSet<String>>,
    /// Ruling country leader per country.
    pub country_leaders: Vec<Option<game_data::LeaderInfo>>,
    /// Each country's lines of succession, by ideology group; the first of the ruling group leads.
    pub leader_roster: Vec<Vec<game_data::RosterLeader>>,
    /// Medals given to divisions: (division id, medal index in `st.unit_medals`), sorted.
    pub unit_medals_awarded: Vec<(u32, u8)>,
    /// One agency slot per country (`None` until created).
    pub agency: Vec<Option<Agency>>,
    /// The characters of this world: the game files' (`Static::character_data`) followed by
    /// `generated_leaders`. Indices into it are stable.
    pub character_data: Arc<characters::CharacterData>,
    /// Military attachés as (sender, receiver), sorted (v126).
    pub attaches: Vec<(u16, u16)>,
    /// Current advisor trait sequence by stable character/role identity.
    pub advisor_role_traits: Vec<advisor_traits::AdvisorRoleTraits>,
    pub leader_role_expiries: Vec<leader_role_expiry::LeaderRoleExpiry>,
    pub leader_sickness: leader_sickness::LeaderSicknessState,
    pub timed_unit_leader_traits: Vec<timed_leader_traits::TimedUnitLeaderTrait>,
}

#[derive(Clone)]
pub struct EventQueueState {
    /// Events waiting to fire: (day, event, country, sent by).
    pub pending_events: Vec<(u32, u32, u16, u16)>,
    /// Per country: events waiting for the player's choice (event, sent by).
    pub player_events: Vec<VecDeque<(u32, u16)>>,
    /// The country `FROM` refers to while an event's scripts run.
    pub script_from: u16,
    /// The state `FROM` refers to while a state-targeted decision's scripts run (`usize::MAX`
    /// otherwise); then `FROM = { ... }`, `FROM.owner` and a `FROM` state argument name it.
    pub script_from_state: usize,
    /// Wars declared and capitulations since the front end last drained them.
    pub events: Vec<aoww_country::ai::Event>,
    /// Recent reward failures for the front end; diagnostics are not save state.
    pub script_reward_failures: Vec<(u16, String)>,
    /// Transient clock while a day is advancing; saves occur at day boundaries.
    pub script_military_hour: Option<u64>,
    pub pending_hourly_events: Vec<(u64, u32, u16, u16)>,
    pub event_sources: Vec<crate::state::event_sources::EventSource>,
    pub event_schedule_sequence: u64,
}

#[derive(Clone)]
pub struct ScriptVarState {
    pub flags: Vec<std::collections::BTreeSet<String>>,
    /// Flags shared by the entire world (`set_global_flag`).
    pub global_flags: std::collections::BTreeMap<String, GlobalFlag>,
    /// Shared ordered arrays survive any country's reset.
    pub global_arrays: std::collections::BTreeMap<String, Vec<String>>,
    /// Script arrays per country.
    pub country_arrays: Vec<std::collections::BTreeMap<String, Vec<String>>>,
    /// Per state: flags set by scripts (`set_state_flag`).
    pub state_flags: Vec<std::collections::BTreeSet<String>>,
    /// Value, set day and lifetime of country and state flags (`sim/value_flags.rs`).
    pub flag_info: std::collections::BTreeMap<(u8, u32, String), value_flags::FlagInfo>,
    /// Scripted variables per country (`set_variable` / `check_variable`).
    pub country_vars: Vec<VariableStore>,
    /// `global.` script variables, shared by every country (v90).
    pub global_vars: std::collections::BTreeMap<String, f64>,
    /// Rules scripts set per country (`set_rule`), by name; absent = not restricted.
    pub country_rules: Vec<std::collections::BTreeMap<String, bool>>,
    /// Scopes a script saved by name (`save_event_target_as`), as (kind: 0 country, 1 state index,
    /// 2 character; name; id). One table for local and global targets (v100).
    pub event_targets: Vec<(u16, String, u32)>,
}

#[derive(Clone)]
pub struct ProductionState {
    pub mio: MioState,
    /// Per country: the player has set its production lines, so the AI
    /// leaves them alone.
    pub production_manual: Vec<bool>,
    /// Per country: the player's construction queue, in priority order.
    pub build_queue: Vec<Vec<Project>>,
    /// Per country: the player builds, so the AI picks no projects.
    pub build_manual: Vec<bool>,
    /// Active equipment production lines per country.
    pub production_lines: Vec<Vec<ProductionLine>>,
    pub next_line_id: u32,
}

#[derive(Clone)]
pub struct TrainingState {
    /// Per country: divisions in training, in queue order.
    pub training: Vec<Vec<Training>>,
    /// Per country: the player recruits, so the AI raises no divisions.
    pub recruit_manual: Vec<bool>,
    /// Available division templates per country.
    pub templates: Vec<Vec<DivisionTemplate>>,
    pub next_template_id: u32,
}

#[derive(Clone)]
pub struct EquipmentState {
    /// Equipment stockpiles [InfantryWeapons, SupportEquipment, Artillery, Tanks, Motorized] per country.
    pub stockpiles: Vec<[i64; KINDS]>,
    /// Trains do not reinforce divisions and therefore use a separate pool.
    pub train_stockpiles: Vec<i64>,
    /// Equipment taken from annihilated enemy divisions, same slots. Only
    /// templates with `foreign_equipment` may draw on it (see `draw_equipment`).
    pub captured: Vec<[i64; KINDS]>,
    pub equipment_designs: Vec<Vec<equipment_designs::EquipmentDesign>>,
    pub named_inventory: equipment_inventory::NamedInventory,
    pub equipment_policies: Vec<equipment_refit::EquipmentPolicy>,
    pub equipment_conversions: Vec<equipment_conversion::EquipmentConversion>,
    pub next_design_id: u32,
    /// Division templates locked by script (v141): sorted (owner, template id), and countries
    /// whose every template is locked.
    pub template_locks: Vec<(u16, u32)>,
    pub country_template_locks: Vec<u16>,
    pub equipment_deficits: std::collections::BTreeMap<u32, equipment_readiness::EquipmentDeficit>,
}

#[derive(Clone)]
pub struct TacticsState {
    /// Old files lack a loss receipt; skip only their current day without inventing one.
    pub land_tactics: Vec<Option<aoww_tactics::land_tactics_runtime::BattleTacticState>>,
    pub enabled_tactics: Vec<std::collections::BTreeSet<String>>,
}

#[derive(Clone, Default)]
pub struct ConflictState {
    /// Civil wars in progress: a dynamic country that split from its parent.
    pub civil_wars: Vec<CivilWar>,
    /// Civil war targets (`add_civil_war_target`): pairs (smaller id first) that count as civil war participants.
    pub civil_war_targets: Vec<(u16, u16)>,
    /// Border wars (v132).
    pub border_wars: Vec<border_war::BorderWar>,
    pub active_raids: Vec<raids::ActiveRaid>,
    pub raid_history: Vec<raids::RaidHistory>,
    pub next_raid_id: u32,
}

#[derive(Clone, Default)]
pub struct TransitState {
    pub transport_sorties: Vec<TransportSortie>,
    /// Recently dropped divisions (sorted by division id) and the transport wings busy flying
    /// drops (sorted by wing id): see `paradrop.rs` (v79).
    pub paradrops: Vec<ParaDrop>,
    pub lifts: Vec<Lift>,
    pub sailings: Vec<Sailing>,
    /// Divisions that landed from the sea and are still invading (C4d, v83), by division id.
    pub landings: Vec<Landing>,
}

#[derive(Clone, Default)]
pub struct FleetRegistry {
    pub next_naval_work_id: u64,
    /// Active naval fleets in service.
    pub fleets: Vec<Fleet>,
    pub next_fleet_id: u32,
}

#[derive(Clone, Default)]
pub struct AirServiceState {
    pub aircraft_service: aircraft_service_runtime::AircraftServiceLedger,
    pub aircraft_design_profiles: Vec<aircraft_designs::AircraftDesignProfile>,
    pub next_wing_id: u32,
    /// Air aces (v132).
    pub aces: Vec<aces::Ace>,
}

#[derive(Clone)]
pub struct ResourceState {
    /// Sabotage by resistance not yet a whole building level, hundredths of a
    /// level: five values per state (`SABOTAGE_*` kinds), from
    /// `common/resistance_activity`.
    pub state_sabotage: Vec<u16>,
    /// Resource output cut by sabotage for a while (oil, rubber, ...).
    pub resource_sabotage: Vec<ResourceSabotage>,
    /// Rubber that focus and character effects add to each of a country's synthetic refinery levels.
    pub refinery_rubber_bonus: Vec<u16>,
    /// Mutable permanent deposits, initialized from installed data for a new world.
    pub state_resources: Vec<[i32; res::N]>,
    pub timed_resource_changes: Vec<resource_effects::TimedResourceChange>,
    /// Scripted resource rights; production follows the current state controller.
    pub resource_rights: Vec<ResourceRight>,
}
