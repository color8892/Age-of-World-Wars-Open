use crate::sim::air_volunteers::recall_air_volunteers;
use crate::sim::air_volunteers::send_air_volunteers;
use crate::sim::airborne_flight::division_in_airborne_transit;
use crate::sim::army_abilities::activate_army_ability;
use crate::sim::army_abilities::cancel_army_ability;
use crate::sim::army_hq::deploy_army_hq;
use crate::sim::army_hq::redeploy_army_hq;
use crate::sim::army_hq::set_army_hq_proximity;
use crate::sim::army_hq::set_army_hq_root;
use crate::sim::army_hq::withdraw_army_hq;
use crate::sim::battle_plan::detach_from_plans;
use crate::sim::carrier_battle::set_carrier_offensive_stance;
use crate::sim::energy::set_energy_priorities;
use crate::sim::intel_networks::set_intel_network_quiet;
use crate::sim::intelligence_coordination::set_agency_emblem;
use crate::sim::military_spirits::set_military_spirit;
use crate::sim::paradrop::cancel_airborne_flight_command;
use crate::sim::raids::execution::cancel_raid;
use crate::sim::special_projects::assign_scientist;
use crate::sim::special_projects::cancel_special_project;
use crate::sim::special_projects::recruit_scientist;
use crate::sim::special_projects::start_special_project;
use crate::sim::supportive_scientists::support_scientist;
use crate::sim::volunteers::recall_volunteers;
use crate::sim::volunteers::send_volunteers;
use crate::sim::{CommandError, CountryId, Division, NO_SLOT, OperationsCommand, World, command_error_intel, raids};

pub(crate) fn apply_operations(w: &mut World, cmd: &OperationsCommand) -> Result<(), CommandError> {
    match cmd {
        OperationsCommand::SetMilitarySpirit { owner: CountryId(owner), idea } => {
            set_military_spirit(w, CountryId(*owner), idea)?;
        }
        OperationsCommand::SetSpymaster { owner: CountryId(owner), country } => {
            crate::sim::intelligence_coordination::set_spymaster(w, CountryId(*owner), CountryId(*country))?;
        }
        OperationsCommand::SetAgencyEmblem { owner: CountryId(owner), picture } => {
            set_agency_emblem(w, CountryId(*owner), picture)?;
        }
        OperationsCommand::SetPlanSharing { owner: CountryId(owner), enabled } => {
            crate::sim::intelligence_coordination::set_plan_sharing(w, CountryId(*owner), *enabled)?;
        }
        OperationsCommand::SetAlliedPlansVisible { owner: CountryId(owner), enabled } => {
            crate::sim::intelligence_coordination::set_allied_plans_visible(w, CountryId(*owner), *enabled)?;
        }
        OperationsCommand::CancelAirborneFlight { owner: CountryId(owner), flight } => {
            if let Err(error) = cancel_airborne_flight_command(w, CountryId(*owner), *flight) {
                diag!("airborne cancellation refused: {error}");
                return Err(error);
            }
        }
        OperationsCommand::AddMissileLendLease { owner: CountryId(owner), target, model, amount, monthly, percent, daily } => {
            ops_add_missile_lend_lease(w, CountryId(*owner), target, model, amount, monthly, percent, daily)?
        }
        OperationsCommand::ActivateArmyAbility { owner, scope, ability } => {
            activate_army_ability(w, *owner, *scope, ability)?;
        }
        OperationsCommand::CancelArmyAbility { owner, scope, ability } => {
            cancel_army_ability(w, *owner, *scope, ability)?;
        }
        OperationsCommand::DeployArmyHq { owner, scope, template, province } => {
            deploy_army_hq(w, *owner, *scope, *template, *province)?;
        }
        OperationsCommand::RedeployArmyHq { owner, scope, division } => {
            redeploy_army_hq(w, *owner, *scope, *division)?;
        }
        OperationsCommand::SendVolunteers { owner, target, divisions } => {
            let mut ids = divisions.clone();
            ids.sort_unstable();
            send_volunteers(w, *owner, CountryId(*target), &ids)?;
        }
        OperationsCommand::RecallVolunteers { owner, target } => {
            recall_volunteers(w, *owner, CountryId(*target))?;
        }
        OperationsCommand::SendAirVolunteers { owner: CountryId(owner), target, wing } => {
            send_air_volunteers(w, CountryId(*owner), CountryId(*target), *wing)?;
        }
        OperationsCommand::RecallAirVolunteers { owner: CountryId(owner), wing } => {
            recall_air_volunteers(w, CountryId(*owner), *wing)?;
        }
        OperationsCommand::SetIntelNetworkQuiet { owner: CountryId(owner), target, quiet } => {
            set_intel_network_quiet(w, CountryId(*owner), *target, *quiet)?;
        }
        OperationsCommand::SetSamDefencePolicy { owner: CountryId(owner), mapping, targets } => {
            crate::sim::sam_defence::set_sam_defence_policy(w, CountryId(*owner), *mapping, targets)?;
        }
        OperationsCommand::SetSamDefenceLauncher { owner: CountryId(owner), launcher, enabled } => {
            crate::sim::sam_defence::set_sam_defence_launcher(w, CountryId(*owner), *launcher, *enabled)?;
        }
        OperationsCommand::SetEnergyPriorities { owner: CountryId(owner), priorities } => {
            set_energy_priorities(w, CountryId(*owner), *priorities)?;
        }
        OperationsCommand::SetFactionDoctrineSharing { owner: CountryId(owner), folder, enabled } => {
            crate::sim::faction_theaters::set_faction_doctrine_sharing(w, CountryId(*owner), folder, *enabled)?;
        }
        OperationsCommand::SetFactionTheater { owner: CountryId(owner), theater, commander, members, regions } => {
            crate::sim::faction_theaters::set_faction_theater(w, CountryId(*owner), *theater, *commander, members, regions)?;
        }
        OperationsCommand::RemoveFactionTheater { owner: CountryId(owner), theater } => {
            crate::sim::faction_theaters::remove_faction_theater(w, CountryId(*owner), *theater)?;
        }
        OperationsCommand::SetArmyHqRoot { owner, scope, root } => {
            set_army_hq_root(w, *owner, *scope, *root)?;
        }
        OperationsCommand::WithdrawArmyHq { owner, scope } => {
            withdraw_army_hq(w, *owner, *scope)?;
        }
        OperationsCommand::SetArmyHqProximity { owner, scope, proximity } => {
            set_army_hq_proximity(w, *owner, *scope, *proximity)?;
        }
        OperationsCommand::StartSpecialProject { owner: CountryId(owner), facility, project } => {
            let f = w.strategic.special_projects.sp_facilities.iter().position(|f| f.province == *facility).ok_or_else(|| {
                CommandError::not_found(format!("owner {owner}, facility {facility}: special project facility not found"))
            })?;
            start_special_project(w, *owner, f, *project).map_err(|error| {
                command_error_intel::with_context(format_args!("owner {owner}, facility {facility}, project {project}"), error)
            })?;
        }
        OperationsCommand::CancelSpecialProject { owner: CountryId(owner), facility } => {
            let f = w.strategic.special_projects.sp_facilities.iter().position(|f| f.province == *facility).ok_or_else(|| {
                CommandError::not_found(format!("owner {owner}, facility {facility}: special project facility not found"))
            })?;
            cancel_special_project(w, *owner, f)
                .map_err(|error| command_error_intel::with_context(format_args!("owner {owner}, facility {facility}"), error))?;
        }
        OperationsCommand::AssignScientist { owner: CountryId(owner), facility, scientist } => {
            let f = w.strategic.special_projects.sp_facilities.iter().position(|f| f.province == *facility).ok_or_else(|| {
                CommandError::not_found(format!("owner {owner}, facility {facility}: special project facility not found"))
            })?;
            assign_scientist(w, *owner, f, *scientist).map_err(|error| {
                command_error_intel::with_context(format_args!("owner {owner}, facility {facility}, scientist {scientist:?}"), error)
            })?;
        }
        OperationsCommand::RecruitScientist { owner: CountryId(owner), specialization } => {
            recruit_scientist(w, *owner, *specialization).map_err(|error| {
                command_error_intel::with_context(format_args!("owner {owner}, specialization {specialization}"), error)
            })?;
        }
        OperationsCommand::SupportScientist { owner: CountryId(owner), scientist, facility } => {
            support_scientist(w, CountryId(*owner), *scientist, *facility)?;
        }
        OperationsCommand::CreateRaid { owner: CountryId(owner), raid_type, target, source, unit, risk } => {
            crate::sim::raids::setup::create_raid(w, *owner, *raid_type, *target, *source, *unit, *risk)
                .map_err(command_error_intel::intel_refusal)?;
        }
        OperationsCommand::CreateShipRaid { owner: CountryId(owner), raid_type, target, ship, unit, risk } => {
            crate::sim::raid_origins::create_ship_raid(w, *owner, *raid_type, *target, *ship, *unit, *risk)
                .map_err(command_error_intel::intel_refusal)?;
        }
        OperationsCommand::CreateMissileLauncher { owner: CountryId(owner), state, ship, slot } => {
            crate::sim::missiles::create_missile_launcher(w, CountryId(*owner), *state, *ship, *slot)?;
        }
        OperationsCommand::LoadMissileLauncher { owner: CountryId(owner), launcher, design, amount } => {
            crate::sim::missiles::load_missile_launcher(w, CountryId(*owner), *launcher, *design, *amount)?;
        }
        OperationsCommand::UnloadMissileLauncher { owner: CountryId(owner), launcher, amount } => {
            crate::sim::missiles::unload_missile_launcher(w, CountryId(*owner), *launcher, *amount)?;
        }
        OperationsCommand::LaunchMissiles { owner: CountryId(owner), launcher, target, amount } => {
            crate::sim::missiles_strikes::launch_missiles(w, CountryId(*owner), *launcher, *target, *amount)?;
        }
        OperationsCommand::StartMissileProduction { owner: CountryId(owner), equipment, factories } => {
            crate::sim::missiles_strikes::start_missile_production(w, CountryId(*owner), equipment, *factories)?;
        }
        OperationsCommand::CreateCapturedLeaderRaid { owner: CountryId(owner), raid_type, leader, capture_id, source, unit, risk } => {
            crate::sim::raids::setup::create_captured_leader_raid(w, *owner, *raid_type, *leader, *capture_id, *source, *unit, *risk)
                .map_err(command_error_intel::intel_refusal)?;
        }
        OperationsCommand::SetCarrierOffensiveStance { owner: CountryId(owner), ship, stance } => {
            set_carrier_offensive_stance(w, CountryId(*owner), *ship, *stance)?;
        }
        OperationsCommand::LaunchRaid { owner: CountryId(owner), id } => {
            crate::sim::raids::execution::launch_raid(w, *owner, *id).map_err(command_error_intel::intel_refusal)?;
        }
        OperationsCommand::CancelRaid { owner: CountryId(owner), id } => {
            cancel_raid(w, *owner, *id)?;
        }
    }
    Ok(())
}

/// Handles `OperationsCommand::AddMissileLendLease`.
#[allow(clippy::too_many_arguments)]
fn ops_add_missile_lend_lease(
    w: &mut World,
    owner: CountryId,
    target: &u16,
    model: &u32,
    amount: &u32,
    monthly: &bool,
    percent: &bool,
    daily: &bool,
) -> Result<(), CommandError> {
    crate::sim::lend_lease::add_missile_lend_lease_line(
        w,
        owner,
        aoww_types::CountryId(*target),
        *model,
        *amount,
        *monthly,
        *percent,
        *daily,
    )?;
    Ok(())
}

/// Shared by order execution and the player's selection receipt.
pub fn division_accepts_order(w: &World, id: u32) -> bool {
    !crate::sim::naval_invasion::division_at_sea(w, id)
        && !division_in_airborne_transit(w, id)
        && !crate::sim::raids::setup::raid_unit_busy(w, raids::RaidUnit { kind: raids::RaidUnit::DIVISION, id })
}

/// Puts divisions under the player's command, marching to `order` or
/// holding a front against `front`.
pub(crate) fn order_divisions(w: &mut World, owner: CountryId, ids: &[u32], order: u32, front: u16) {
    // Divisions at sea take no orders; the rest of the selection still does.
    let ids: Vec<u32> = ids.iter().copied().filter(|&id| division_accepts_order(w, id)).collect();
    if ids.is_empty() {
        return;
    }
    let ids = ids.as_slice();
    detach_from_plans(w, owner, ids);
    for_divisions(w, owner, ids, |d| {
        d.manual = true;
        d.order = order;
        d.front = aoww_types::CountryId(front);
        d.order_slot = NO_SLOT;
    });
}

/// Runs `f` on the divisions of `owner` whose ids are listed.
pub(crate) fn for_divisions(w: &mut World, owner: CountryId, ids: &[u32], mut f: impl FnMut(&mut Division)) {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    for d in w.divisions.iter_mut().filter(|d| d.owner == owner && ids.binary_search(&d.id).is_ok()) {
        f(d);
    }
}
