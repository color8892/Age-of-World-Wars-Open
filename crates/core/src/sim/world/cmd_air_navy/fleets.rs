use super::super::command_error::CommandError;
use super::super::{CountryId, Fleet, NavalMission, World};
use crate::sim::naval_hold::cancel_fleet_hold_order;
use crate::sim::naval_navigation::reconcile_naval_navigation;
use crate::sim::naval_organization::reconcile_naval_organization;
use crate::sim::naval_refit_voyages::prune_naval_refit_voyages;
use crate::sim::naval_repair_return::prune_naval_repair_returns;
use crate::sim::naval_transfer_voyages::prune_naval_transfer_voyages;
use crate::sim::player_operations::player_fleet_available;
use crate::sim::raid_origins::raid_ship_busy;

pub(super) fn apply_create_fleet(
    world: &mut World,
    owner: CountryId,
    base_prov: u32,
    capitals: u32,
    screens: u32,
    submarines: u32,
) -> Result<bool, CommandError> {
    let Some(&reserve) = crate::sim::air_navy::reserves(world).get(owner.index()) else {
        return Err(CommandError::InvalidOwner(owner));
    };
    let mut want_cap = capitals;
    let mut want_scr = screens;
    let mut want_sub = submarines;
    let mut selected = Vec::new();
    let mut named_surface = 0u32;
    let mut named_subs = 0u32;
    for ship in world.naval.runtime.active_ships().filter(|s| s.owner == owner && s.fleet.is_none()) {
        let (wanted, counter) = match ship.role {
            crate::naval_ship_catalog::ShipRole::Capital => (&mut want_cap, &mut named_surface),
            crate::naval_ship_catalog::ShipRole::Screen => (&mut want_scr, &mut named_surface),
            crate::naval_ship_catalog::ShipRole::Submarine => (&mut want_sub, &mut named_subs),
            _ => continue,
        };
        *counter += 1;
        if *wanted > 0
            && crate::sim::naval_physical_ports::named_ship_physical_port(world, ship.id.0) == Some(base_prov)
            && crate::sim::naval_transfer_commands::named_ship_manual_transfer_available(world, owner, ship.id.0).is_ok()
        {
            *wanted -= 1;
            selected.push(ship.id.0);
        }
    }
    if want_cap == 0 && want_scr == 0 && want_sub == 0 && !selected.is_empty() {
        crate::sim::naval_ships::create_named_fleet(world, owner, base_prov, &selected)?;
        return Ok(true);
    }
    let reserve_ships = u32::try_from(reserve.ships).unwrap_or(0);
    let reserve_subs = u32::try_from(reserve.submarines).unwrap_or(0);
    if capitals.saturating_add(screens) > reserve_ships - named_surface.min(reserve_ships)
        || submarines > reserve_subs - named_subs.min(reserve_subs)
    {
        return Err(CommandError::Insufficient("unassigned reserve ships"));
    }
    if crate::sim::air_navy::is_port_of(world, base_prov as usize, owner)
        && capitals + screens <= reserve_ships
        && submarines <= reserve_subs
        && (capitals > 0 || screens > 0 || submarines > 0)
    {
        let target_zone = world.st.coastal_sea_zone.get(base_prov as usize).copied().filter(|&z| z != u16::MAX).or(Some(0));
        let fleet = Fleet {
            id: world.naval.fleet_registry.next_fleet_id,
            owner: owner.raw(),
            base_prov,
            target_zone,
            mission: NavalMission::Patrol,
            capitals,
            screens,
            submarines,
            mission_efficiency: 100,
        };
        world.naval.fleet_registry.next_fleet_id += 1;
        world.naval.fleet_registry.fleets.push(fleet);
    }
    Ok(false)
}

pub(super) fn apply_set_fleet_mission(
    world: &mut World,
    owner: CountryId,
    fleet_id: u32,
    mission: NavalMission,
    target_zone: Option<u16>,
) -> Result<(), CommandError> {
    if !world.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet_id && f.owner == owner) {
        return Err(CommandError::NotFound("owned fleet"));
    }
    if crate::sim::naval_refit_voyages::refit_fleet_locked(world, fleet_id) {
        return Err(CommandError::Conflict("fleet remains reserved by refit work"));
    }
    if world
        .naval
        .fleets
        .get(&fleet_id)
        .and_then(|&id| world.naval.runtime.fleet(id))
        .is_some_and(|f| f.members.iter().any(|&ship| raid_ship_busy(world, ship)))
    {
        return Err(CommandError::Conflict("fleet is assigned to a raid"));
    }
    if mission != NavalMission::Hold
        && world.naval.fleets.get(&fleet_id).is_some_and(|&id| {
            world.naval.runtime.fleet_active_ships(id).any(|s| s.status == crate::naval_ship_runtime::ShipStatus::Repairing)
        })
    {
        return Err(CommandError::Forbidden("repairing fleet cannot start this mission"));
    }
    // A sea zone beyond the task force's range from its home port cannot be its target.
    if let Some(tz) = target_zone
        && world
            .naval
            .fleet_registry
            .fleets
            .iter()
            .find(|f| f.id == fleet_id && f.owner == owner)
            .is_some_and(|f| Some(tz) != f.target_zone && !crate::sim::cmd_air_navy::sea_zone_in_range(world, f, tz))
    {
        return Err(CommandError::Invalid("target sea zone is out of range"));
    }
    if let Some(f) = world.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet_id && f.owner == owner) {
        if mission == NavalMission::Hold || target_zone.is_some_and(|z| Some(z) != f.target_zone) {
            world.naval.search_runtime.invalidate_fleet(fleet_id);
        }
        f.mission = mission;
        if let Some(tz) = target_zone {
            f.target_zone = Some(tz);
        }
    }
    if mission != NavalMission::Hold && world.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet_id && f.owner == owner) {
        cancel_fleet_hold_order(world, fleet_id);
    }
    Ok(())
}

pub(super) fn apply_rebase_fleet(world: &mut World, owner: CountryId, fleet_id: u32, new_base_prov: u32) -> Result<(), CommandError> {
    if crate::sim::naval_refit_voyages::refit_fleet_locked(world, fleet_id) {
        return Err(CommandError::Conflict("fleet remains reserved by refit work"));
    }
    if world
        .naval
        .fleets
        .get(&fleet_id)
        .and_then(|&id| world.naval.runtime.fleet(id))
        .is_some_and(|f| f.members.iter().any(|&ship| raid_ship_busy(world, ship)))
    {
        return Err(CommandError::Conflict("fleet is assigned to a raid"));
    }
    if world.naval.fleets.get(&fleet_id).and_then(|&id| world.naval.runtime.fleet(id)).is_some_and(|fleet| {
        world.naval.work.iter().any(|work| work.status != "completed" && work.ship.is_some_and(|ship| fleet.members.contains(&ship)))
    }) {
        return Err(CommandError::Conflict("fleet has unfinished naval work"));
    }
    if !crate::sim::air_navy::is_port_of(world, new_base_prov as usize, owner) {
        return Err(CommandError::Forbidden("naval base is not controlled by this country"));
    }
    if let Some(f) = world.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet_id && f.owner == owner) {
        f.base_prov = new_base_prov;
        if let Some(&id) = world.naval.fleets.get(&fleet_id) {
            world.naval.runtime.rebase_fleet(id, new_base_prov).map_err(CommandError::invalid)?;
        }
        if f.target_zone.is_none() {
            f.target_zone = world.st.coastal_sea_zone.get(new_base_prov as usize).copied().filter(|&z| z != u16::MAX);
        }
    }
    Ok(())
}

pub(super) fn apply_disband_fleet(world: &mut World, owner: CountryId, fleet_id: u32) -> Result<(), CommandError> {
    player_fleet_available(world, owner, fleet_id)?;
    if crate::sim::naval_refit_voyages::refit_fleet_locked(world, fleet_id) {
        return Err(CommandError::Conflict("fleet remains reserved by refit work"));
    }
    if world
        .naval
        .fleets
        .get(&fleet_id)
        .and_then(|&id| world.naval.runtime.fleet(id))
        .is_some_and(|f| f.members.iter().any(|&ship| raid_ship_busy(world, ship)))
    {
        return Err(CommandError::Conflict("fleet is assigned to a raid"));
    }
    if world.naval.fleets.get(&fleet_id).and_then(|&id| world.naval.runtime.fleet(id)).is_some_and(|fleet| {
        world.naval.work.iter().any(|work| work.status != "completed" && work.ship.is_some_and(|ship| fleet.members.contains(&ship)))
    }) {
        return Err(CommandError::Conflict("fleet has unfinished naval work"));
    }
    if let Some(pos) = world.naval.fleet_registry.fleets.iter().position(|f| f.id == fleet_id && f.owner == owner) {
        if let Some(&id) = world.naval.fleets.get(&fleet_id) {
            let ships: Vec<_> = world.naval.runtime.fleet(id).map(|f| f.members.iter().copied().collect()).unwrap_or_default();
            if !ships.is_empty() {
                crate::sim::naval_ships::transfer_named_ships(world, owner, &ships, None)?;
            }
            world.naval.fleets.remove(&fleet_id);
        }
        reconcile_naval_navigation(world);
        crate::sim::unit_fuel::buffers::return_unit_fuel_share(world, (1, owner.raw(), fleet_id), 1, 1);
        world.naval.fleet_registry.fleets.remove(pos);
        reconcile_naval_organization(world);
        world.naval.hold_orders.remove(&fleet_id);
        prune_naval_repair_returns(world);
        prune_naval_refit_voyages(world);
        prune_naval_transfer_voyages(world);
        crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(world);
    }
    Ok(())
}
