//! Simulation hooks used only by integration tests.
use super::{
    AirMission, AirWing, AirWingType, BTreeMap, BTreeSet, Bin, BorderWarSide, Command, CommandError, CountryId, Flow, FlowReach, GameData,
    KINDS, LicenseSource, NavalForce, PreparedProductionLicense, RunningOperation, Static, TransportSortie, World, peace, res,
};
use super::{
    economy_host::CORE_ECONOMY_HOST, intel_host::CORE_INTEL_HOST, land_host::CORE_LAND_HOST, naval_air_host::CORE_NAVAL_AIR_HOST,
    politics_host::CORE_POLITICS_HOST,
};
use crate::pdx::Script;

use super::{aircraft_designs::AircraftDesignProfile, equipment_inventory::EquipmentLots};
use crate::script::OccupationScope;
use crate::{
    country_ai::{BuildingKind, Project},
    intelligence::OperationDef,
    map::AirBaseLocation,
    naval_ship_combat::CombatShip,
    naval_ship_runtime::ForceCounts,
    sea_route::SeaRoute,
};
use aoww_intel::events::{OperativeActorId, OperativeHookFrame};
use aoww_sim_economy::energy::EnergyReport;
use aoww_sim_intel::intel_operation_effects::CovertSourcePhase;
use aoww_sim_naval_air::naval_construction::work_orders::NavalStrikeSync;
use aoww_sim_naval_air::{
    AirMissionAssessment,
    sea_supply::SeaSupplyFunding,
    transport_planes::{TransportFlight, TransportFlightBatch},
};
use aoww_sim_politics::{
    peace_equipment::LandEquipmentHourLoss,
    targeted_decision_runtime::{TargetedLookupError, TargetedPreview},
};
use aoww_world::state::{
    naval_transfer_voyages::NavalTransferPosition,
    special_projects::{ProjectState, SpCtx},
};

#[path = "scenarios/agency.rs"]
mod agency;
pub use agency::*;

#[path = "scenarios/aviation.rs"]
mod aviation;
pub use aviation::*;

#[path = "scenarios/industry.rs"]
mod industry;
pub use industry::*;

#[path = "scenarios/maritime.rs"]
mod maritime;
pub use maritime::*;

#[path = "scenarios/shared.rs"]
mod shared;
pub use shared::*;

#[path = "scenarios/statecraft.rs"]
mod statecraft;
pub use statecraft::*;

#[path = "scenarios/campaign.rs"]
mod campaign;
pub use campaign::*;

#[path = "scenarios/fleet.rs"]
mod fleet;
pub use fleet::*;

#[path = "scenarios/shipyard.rs"]
mod shipyard;
pub use shipyard::*;

#[path = "scenarios/airspace.rs"]
mod airspace;
pub use airspace::*;

#[path = "scenarios/strike.rs"]
mod strike;
pub use strike::*;

#[path = "scenarios/airfleet.rs"]
mod airfleet;
pub use airfleet::*;

#[path = "scenarios/fronts.rs"]
mod fronts;
pub use fronts::*;
