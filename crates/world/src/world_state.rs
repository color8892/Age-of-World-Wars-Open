use crate::world_domain_state::{
    ArmyCommandState, BuildingState, Commerce, DiplomacyState, EquipmentState, EventQueueState, OccupationState, PeopleState,
    ProductionState, ResourceState, ScriptVarState, TrainingState,
};
use crate::world_runtime_state::{
    AirState, CombatScratch, CountryRuntime, IntelState, LogisticsState, NavalState, SessionState, StateGrid, Statecraft,
    StrategicWeaponsState, WarState,
};
use crate::{Static, Wars, types::Division};
use aoww_country::{experience::ExperienceState, focus::FocusState, politics::PoliticsState, pools::PoolState, research::ResearchState};
use std::sync::Arc;

#[derive(Clone)]
pub struct World {
    pub st: Arc<Static>,
    pub day: u32,
    pub controller: Vec<aoww_types::CountryId>,
    /// Supply a province can give (hundredths of supply points), rebuilt
    /// daily (see `supply` and docs/economy-supply.md#supply).
    pub supply: Vec<i32>,
    pub logistics: LogisticsState,
    /// Hourly land-combat buffers (see [CombatScratch]).
    pub combat: CombatScratch,
    pub state_owner: Vec<aoww_types::CountryId>,
    pub occupation: OccupationState,
    pub resources: ResourceState,
    pub buildings: BuildingState,
    pub divisions: Vec<Division>,
    pub wars: Wars,
    pub war: WarState,
    /// Countries that still exist (have not capitulated).
    pub alive: Vec<bool>,
    /// Current capital province per country; moves when the old one is lost.
    pub capital: Vec<aoww_types::ProvinceId>,
    pub politics: PoliticsState,
    pub experience: ExperienceState,
    pub air: AirState,
    pub pools: PoolState,
    pub naval: NavalState,
    pub focus: FocusState,
    pub script_vars: ScriptVarState,
    pub diplomacy: DiplomacyState,
    pub strategic: StrategicWeaponsState,
    pub people: PeopleState,
    pub intel: IntelState,
    pub production: ProductionState,
    pub training_state: TrainingState,
    /// Trade, lend-lease and the equipment market, grouped out of [World] (see [Commerce]).
    pub commerce: Commerce,
    pub event_queue: EventQueueState,
    pub research: ResearchState,
    pub equipment: EquipmentState,
    pub army_command: ArmyCommandState,
    /// Per-country runtime tables that are not part of a larger domain, grouped out of [World] (see [CountryRuntime]).
    pub countries: CountryRuntime,
    /// Per-state tables of ownership-adjacent data, grouped out of [World] (see [StateGrid]).
    pub state_grid: StateGrid,
    /// Who is playing and how the data and rules were set up, grouped out of [World] (see [SessionState]).
    pub session: SessionState,
    /// Decisions, targeted decisions, war goals, technology sharing and world tension, grouped out of [World] (see [Statecraft]).
    pub statecraft: Statecraft,
}
