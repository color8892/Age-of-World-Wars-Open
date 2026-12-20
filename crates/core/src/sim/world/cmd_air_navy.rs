//! Player and AI commands: air wings and fleets.
//! Routed here from `World::apply_command`.

use super::command_error::CommandError;
use super::{AirNavyCommand, World};
use crate::sim::air_wing_reorganization::deploy_aircraft_batches;
use crate::sim::air_wing_reorganization::split_air_wing_batches;
#[cfg(any(test, feature = "test-support"))]
use crate::sim::aircraft_service::transfers::aircraft_service_synchronized;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::sim::aircraft_service::transfers::synchronize_aircraft_service;
use crate::sim::aircraft_service::transfers::synchronize_aircraft_service_reporting;
use crate::sim::naval_engagement_policy::set_fleet_aggression;
use crate::sim::naval_hold::set_fleet_hold;
use crate::sim::naval_organization::reassign_parent_fleet;
use crate::sim::naval_organization::remove_parent_fleet;
use crate::sim::naval_organization::rename_parent_fleet;
#[cfg(any(test, feature = "test-support"))]
use crate::sim::naval_spotting::naval_search_reconciled;
use crate::sim::naval_spotting::{reconcile_naval_search, reconcile_naval_search_fleet};

#[path = "cmd_air_navy/fleets.rs"]
mod fleets;
#[path = "cmd_air_navy/range.rs"]
mod range;
#[path = "cmd_air_navy/wings.rs"]
mod wings;

use fleets::{apply_create_fleet, apply_disband_fleet, apply_rebase_fleet, apply_set_fleet_mission};
#[cfg(feature = "test-support")]
pub use range::air_range_px;
#[cfg(feature = "test-support")]
pub(crate) use range::air_zone_in_range;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use range::naval_range_px;
pub use range::{NAVAL_RANGE_CAPITAL, NAVAL_RANGE_SCREEN, NAVAL_RANGE_SUBMARINE, sea_zone_in_range};
pub(crate) use range::{sea_zone_reached, sea_zone_reached_in};
use wings::{apply_air_wing_command, check_wing_locks};

/// Whether a wing of `wing_type` may be given `mission`.
pub(super) use aoww_sim_naval_air::air_operations::air_mission_allowed;

/// What an `apply_commands` batch knows, between two of its commands, about the two
/// reconciliations that end every air/naval command. Both flags start false in every batch and a
/// command of any other domain clears them, so a desync left by the hourly simulation or written
/// directly by a test is still repaired by the batch's first air/naval command.
#[derive(Default)]
pub(super) struct AirNavyBatchSync {
    /// The batch's last `synchronize_aircraft_service` prepared exactly the ledger it found, and
    /// no command since wrote any of its inputs (see `aircraft_sync_transparent`).
    aircraft: bool,
    /// The batch's last `reconcile_naval_search` ran after every write of its inputs, and no
    /// command since wrote any of them (see `naval_search_transparent`).
    search: bool,
}

/// Commands that write no input of `synchronize_aircraft_service`. It reads the service ledger,
/// `alive`, each air wing's id, owner, count and type and the order of the wings, the equipment
/// designs, the five aircraft pools, equipment rewards, research, static data and, in its commit,
/// the exiled air crews. `SetFleetMission` writes only the fleet's mission and target zone, the
/// naval search contacts, hold orders and navigation rows; `SetAirMission` only command power and
/// the wing's mission, target zone, days in zone and mission efficiency; `RebaseAirWing` only the
/// wing's base, days in zone and mission efficiency and the carrier deck rows. Each refuses before
/// its first write, and `reconcile_naval_search` writes only the search contacts.
fn aircraft_sync_transparent(cmd: &AirNavyCommand) -> bool {
    matches!(cmd, AirNavyCommand::SetFleetMission { .. } | AirNavyCommand::SetAirMission { .. } | AirNavyCommand::RebaseAirWing { .. })
}

/// Commands that write no input of `reconcile_naval_search`. It reads the search contacts, `alive`,
/// wars, active raids, the fleet registry, the fleet and ship runtimes, navigation rows, refit,
/// repair and transfer voyages and static data, never an air wing, command power or a carrier
/// deck row, which are all that `SetAirMission` and `RebaseAirWing` write (see
/// `aircraft_sync_transparent`). An aircraft synchronization writes only the service ledger,
/// manpower and the exiled air crews.
fn naval_search_transparent(cmd: &AirNavyCommand) -> bool {
    matches!(cmd, AirNavyCommand::SetAirMission { .. } | AirNavyCommand::RebaseAirWing { .. })
}

pub(super) fn apply_air_navy(w: &mut World, cmd: &AirNavyCommand) -> Result<(), CommandError> {
    apply_air_navy_tracked(w, cmd, None)
}

/// `apply_air_navy` for one command of an `apply_commands` batch. A reconciliation whose inputs
/// are unchanged since the batch's last run of it would only repeat that run's result: the
/// aircraft synchronization when that run changed nothing, the naval search reconciliation always
/// (it only drops contacts whose verdict is fixed by those inputs). Such a run is skipped.
pub(super) fn apply_air_navy_in_batch(w: &mut World, cmd: &AirNavyCommand, known: &mut AirNavyBatchSync) -> Result<(), CommandError> {
    apply_air_navy_tracked(w, cmd, Some(known))
}

fn apply_air_navy_tracked(w: &mut World, cmd: &AirNavyCommand, mut known: Option<&mut AirNavyBatchSync>) -> Result<(), CommandError> {
    // Any other command may write an input of either reconciliation, even when refused afterwards.
    // Whether every contact passed the batch's last reconciliation, before this command writes.
    let search_was_reconciled = known.as_deref().is_some_and(|known| known.search);
    if let Some(known) = known.as_deref_mut() {
        known.aircraft &= aircraft_sync_transparent(cmd);
        known.search &= naval_search_transparent(cmd);
    }
    check_wing_locks(w, cmd)?;
    // Logged/ignored domain failures historically still ran the common
    // reconciliation below. Preserve that path while returning the refusal;
    // explicit guard returns continue to skip reconciliation.
    let mut outcome = Ok(());
    match cmd {
        AirNavyCommand::DeployAirWing { .. }
        | AirNavyCommand::SetAirMission { .. }
        | AirNavyCommand::RebaseAirWing { .. }
        | AirNavyCommand::DisbandAirWing { .. } => apply_air_wing_command(w, cmd)?,
        AirNavyCommand::CreateFleet { owner, base_prov, capitals, screens, submarines } => {
            if apply_create_fleet(w, *owner, *base_prov, *capitals, *screens, *submarines)? {
                return Ok(());
            }
        }
        AirNavyCommand::SetFleetMission { owner, fleet_id, mission, target_zone } => {
            apply_set_fleet_mission(w, *owner, *fleet_id, *mission, *target_zone)?;
        }
        AirNavyCommand::RebaseFleet { owner, fleet_id, new_base_prov } => {
            apply_rebase_fleet(w, *owner, *fleet_id, *new_base_prov)?;
        }
        AirNavyCommand::DisbandFleet { owner, fleet_id } => {
            apply_disband_fleet(w, *owner, *fleet_id)?;
        }
        _ => outcome = apply_delegated_air_navy_command(w, cmd),
    }
    let profiling = crate::sim::hot_profile::runtime_enabled();
    let t = profiling.then(|| crate::sim::hot_profile::named("air_navy command: synchronize_aircraft_service"));
    match known.as_deref_mut() {
        // The batch's last synchronization changed nothing and none of its inputs changed since.
        Some(known) if known.aircraft => {
            #[cfg(any(test, feature = "test-support"))]
            assert!(aircraft_service_synchronized(w), "a skipped aircraft synchronization would have changed the world");
        }
        Some(known) => match synchronize_aircraft_service_reporting(w) {
            Ok(unchanged) => known.aircraft = unchanged,
            Err(e) => {
                diag!("aircraft reconciliation refused: {e}");
            }
        },
        None => {
            if let Err(e) = synchronize_aircraft_service(w) {
                diag!("aircraft reconciliation refused: {e}");
            }
        }
    }
    drop(t);
    let t = profiling.then(|| crate::sim::hot_profile::named("air_navy command: reconcile_naval_search"));
    match known {
        // Every contact already passed the batch's last reconciliation over these same inputs.
        Some(known) if known.search => {
            #[cfg(any(test, feature = "test-support"))]
            assert!(naval_search_reconciled(w), "a skipped naval search reconciliation would have dropped a contact");
        }
        // A fleet mission changes only its own fleet, so only the contacts that read that fleet can change.
        Some(known) if search_was_reconciled && matches!(cmd, AirNavyCommand::SetFleetMission { .. }) => {
            if let AirNavyCommand::SetFleetMission { fleet_id, .. } = cmd {
                reconcile_naval_search_fleet(w, *fleet_id);
            }
            known.search = true;
        }
        Some(known) => {
            reconcile_naval_search(w);
            known.search = true;
        }
        None => reconcile_naval_search(w),
    }
    drop(t);
    outcome
}

fn apply_delegated_air_navy_command(world: &mut World, cmd: &AirNavyCommand) -> Result<(), CommandError> {
    match cmd {
        AirNavyCommand::SetAirReinforcement { owner, wing_id, rule } => {
            crate::sim::air_reinforcement::set_air_reinforcement(world, *owner, *wing_id, *rule).map(|_| ())
        }
        AirNavyCommand::CreateParentFleet { owner, name, taskforces } => {
            crate::sim::naval_organization::create_parent_fleet(world, *owner, name, taskforces).map(|_| ())
        }
        AirNavyCommand::RenameParentFleet { owner, parent, name } => rename_parent_fleet(world, *owner, *parent, name).map(|_| ()),
        AirNavyCommand::ReassignParentFleetTaskforces { owner, parent, taskforces } => {
            reassign_parent_fleet(world, *owner, *parent, taskforces).map(|_| ())
        }
        AirNavyCommand::SetParentFleetAdmiral { owner, parent, admiral } => {
            crate::sim::naval_organization::set_parent_fleet_admiral(world, *owner, *parent, *admiral).map(|_| ())
        }
        AirNavyCommand::RemoveParentFleet { owner, parent } => remove_parent_fleet(world, *owner, *parent).map(|_| ()),
        AirNavyCommand::SetNavalPortRepairPolicy { owner, port, priority, enabled } => {
            crate::sim::naval_construction::work_orders::set_naval_port_repair_policy(world, *owner, *port, *priority, *enabled).map(|_| ())
        }
        AirNavyCommand::SetFleetRepairPolicy { owner, fleet_id, priority, split } => {
            crate::sim::naval_repair_return::set_fleet_repair_policy(world, *owner, *fleet_id, *priority, *split).map(|_| ())
        }
        AirNavyCommand::SetFleetAggression { owner, fleet_id, level } => set_fleet_aggression(world, *owner, *fleet_id, *level).map(|_| ()),
        AirNavyCommand::ScuttleNavalRefit { owner, id } => {
            crate::sim::naval_construction::work_orders::scuttle_naval_refit(world, *owner, *id).map(|_| ())
        }
        AirNavyCommand::CreateNavalDesign { owner, hull, name, source, modules, upgrades, mio } => {
            crate::sim::naval_construction::designs::create_naval_design(
                world,
                *owner,
                hull,
                name,
                source.as_deref(),
                modules,
                upgrades,
                *mio,
            )
            .map(|_| ())
        }
        AirNavyCommand::SetNavalDesignObsolete { owner, design, obsolete } => {
            crate::sim::naval_construction::designs::set_naval_design_obsolete(world, *owner, *design, *obsolete).map(|_| ())
        }
        AirNavyCommand::BuildNamedShip { owner, hull, variant, name, port, dockyards } => {
            crate::sim::naval_construction::work_orders::queue_named_ship(world, *owner, hull, variant.as_deref(), name, *port, *dockyards)
                .map(|_| ())
        }
        AirNavyCommand::RefitNamedShip { owner, ship, hull, variant, dockyards } => {
            crate::sim::naval_construction::work_orders::queue_ship_refit(world, *owner, *ship, hull, variant.as_deref(), *dockyards)
                .map(|_| ())
        }
        AirNavyCommand::SetNavalWorkPaused { owner, id, paused } => {
            crate::sim::naval_construction::work_orders::set_naval_work_paused(world, *owner, *id, *paused).map(|_| ())
        }
        AirNavyCommand::CancelNavalWork { owner, id } => {
            crate::sim::naval_construction::work_orders::cancel_naval_work(world, *owner, *id).map(|_| ())
        }
        AirNavyCommand::SetNavalRepairLimit { owner, limit } => {
            crate::sim::naval_construction::work_orders::set_naval_repair_limit(world, *owner, *limit).map(|_| ())
        }
        AirNavyCommand::SetNamedRepairPaused { owner, ship, paused } => {
            crate::sim::naval_construction::work_orders::set_named_repair_paused(world, *owner, *ship, *paused).map(|_| ())
        }
        AirNavyCommand::CreateNamedFleet { owner, base_prov, ships } => {
            crate::sim::naval_ships::create_named_fleet(world, *owner, *base_prov, ships).map(|_| ())
        }
        AirNavyCommand::TransferNamedShips { owner, ships, target } => {
            crate::sim::naval_ships::transfer_named_ships(world, *owner, ships, *target).map(|_| ())
        }
        AirNavyCommand::DeployAircraftModels { owner, base_state, wing_type, batches, name } => {
            deploy_aircraft_batches(world, *owner, *base_state, *wing_type, batches, name.as_deref()).map(|_| ())
        }
        AirNavyCommand::SplitAirWing { owner, wing_id, batches, name } => {
            split_air_wing_batches(world, *owner, *wing_id, batches, name.as_deref()).map(|_| ())
        }
        AirNavyCommand::AssignAircraftModels { owner, wing_id, batches } => {
            assign_aircraft_models(world, *owner, *wing_id, batches).map(|_| ())
        }
        AirNavyCommand::EmbarkAirWing { owner, wing_id, ship } => {
            crate::sim::carrier_aircraft::embark_air_wing(world, *owner, *wing_id, *ship).map(|_| ())
        }
        AirNavyCommand::SetFleetHold { owner, fleet_id, stay } => set_fleet_hold(world, *owner, *fleet_id, *stay),
        _ => unreachable!("routed by `World::apply_air_navy`"),
    }
}
