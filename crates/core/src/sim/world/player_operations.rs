//! Preflight for player economy and air/naval orders against live domain rules.
//! Isolated trials of resultless handlers keep refused JSON actions atomic.
use super::{AirWingType, Command, CommandError, CountryId, NavalMission, World, res};
use crate::country_ai::BuildingKind;
use crate::sim::air_navy::is_air_base_of;
use crate::sim::air_transport::air_supply_activation_cost;
use crate::sim::air_wing_reorganization::deploy_aircraft_batches;
use crate::sim::air_wing_reorganization::split_air_wing_batches;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::sim::aircraft_service::transfers::synchronize_aircraft_service;
use crate::sim::carrier_recovery::carrier_recovery_busy;
use crate::sim::catalog_buildings::cancel_catalog_construction;
use crate::sim::catalog_buildings::move_catalog_construction;
use crate::sim::catalog_buildings::queue_catalog_constructions;
use crate::sim::world_commands::apply_command;

pub fn player_operation_validate(w: &World, command: &Command) -> Result<(), CommandError> {
    match command {
        Command::Economy(crate::sim::EconomyCommand::QueueCatalogConstruction {
            owner: CountryId(owner),
            state,
            province,
            building,
            repair,
            count,
        }) => {
            return queue_catalog_constructions(&mut w.clone(), CountryId(*owner), *state as usize, *province, building, *repair, *count);
        }
        Command::Economy(crate::sim::EconomyCommand::CancelCatalogConstruction { owner: CountryId(owner), index }) => {
            return cancel_catalog_construction(&mut w.clone(), CountryId(*owner), *index);
        }
        Command::Economy(crate::sim::EconomyCommand::MoveCatalogConstruction { owner: CountryId(owner), index, up }) => {
            return move_catalog_construction(&mut w.clone(), CountryId(*owner), *index, *up);
        }
        _ => {}
    }
    if matches!(
        command,
        Command::SeaRefuel(crate::sim::SeaRefuelCommand::LaunchSeaRefuel { .. })
            | Command::SeaRefuel(crate::sim::SeaRefuelCommand::CancelSeaRefuel { .. })
    ) {
        return crate::sim::sea_refuel::sea_refuel_check(w, command);
    }
    let owner = match command {
        Command::Economy(crate::sim::EconomyCommand::Build { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::BuildRailway { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::ConvertFactories { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::QueueRepairs { owner: CountryId(owner) })
        | Command::Economy(crate::sim::EconomyCommand::CancelBuild { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::QueueStateRepairs { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::MoveBuild { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::AddTrade { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::CancelTrade { owner: CountryId(owner), .. })
        | Command::Economy(crate::sim::EconomyCommand::CancelTradesOf { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::DeployAircraftModels { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::SplitAirWing { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing { owner: CountryId(owner), .. })
        | Command::ExileAir(crate::sim::ExileAirCommand::DeployExileAirWing { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::EmbarkAirWing { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::AssignAircraftModels { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::SetAirReinforcement { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::CreateNamedFleet { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::TransferNamedShips { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::SetFleetHold { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::RebaseFleet { owner: CountryId(owner), .. })
        | Command::AirNavy(crate::sim::AirNavyCommand::DisbandFleet { owner: CountryId(owner), .. }) => *owner,
        _ => return Err(CommandError::Invalid("unsupported player operation")),
    };
    let c = owner as usize;
    if w.alive.get(c) != Some(&true) {
        return Err(CommandError::Forbidden("operation requires a living player country"));
    }
    let require = |ok: bool, error: CommandError| if ok { Ok(()) } else { Err(error) };
    match command {
        Command::Economy(crate::sim::EconomyCommand::Build { state, province, kind, count, .. }) => {
            require(*kind != BuildingKind::Railway, CommandError::Invalid("use construction_railway for a complete railway route"))?;
            require(
                *count > 0 && crate::country_ai::queueable_levels(w, owner, *state, *province, *kind) >= *count as i32,
                CommandError::Forbidden("construction requires the full requested count to fit available controlled building levels"),
            )?;
            let extra = usize::from(w.countries.construction.get(c).is_some_and(|con| con.target.is_some()));
            require(
                w.production
                    .build_queue
                    .get(c)
                    .is_some_and(|q| q.len().saturating_add(*count as usize).saturating_add(extra) <= u16::MAX as usize + 1),
                CommandError::Invalid("construction queue index exhausted"),
            )
        }
        Command::Economy(crate::sim::EconomyCommand::BuildRailway { start, target, levels, .. }) => {
            require(*levels > 0 && start != target, CommandError::Invalid("railway requires distinct endpoints and positive levels"))?;
            let route = crate::sim::supply::railway::railway_build_route(w, owner, *start, *target)
                .ok_or(CommandError::Forbidden("railway route is not connected through controlled territory"))?;
            let mut count = 0usize;
            for pair in route.windows(2) {
                let [a, b] = pair else { continue };
                let free = crate::sim::supply::railway::railway_queueable_levels(w, owner, *a, *b);
                if free == 0 {
                    continue;
                }
                require(free >= *levels, CommandError::Forbidden("requested railway levels exceed a segment's available levels"))?;
                count += *levels as usize;
            }
            require(count > 0, CommandError::Forbidden("railway route has no available construction levels"))?;
            require(
                w.production.build_queue.get(c).is_some_and(|q| {
                    q.len()
                        .saturating_add(count)
                        .saturating_add(usize::from(w.countries.construction.get(c).is_some_and(|con| con.target.is_some())))
                        <= u16::MAX as usize + 1
                }),
                CommandError::Invalid("construction queue index exhausted"),
            )
        }
        Command::Economy(crate::sim::EconomyCommand::QueueStateRepairs { state, .. }) => {
            crate::country_ai::queue_state_repairs_check(w, owner, *state).map_err(CommandError::forbidden)
        }
        Command::Economy(crate::sim::EconomyCommand::QueueRepairs { .. }) => {
            let count = crate::country_ai::unqueued_repair_levels(w, owner);
            require(count > 0, CommandError::Conflict("no unqueued damaged buildings to repair"))?;
            require(
                w.production.build_queue.get(c).is_some_and(|q| q.len().saturating_add(count) <= u16::MAX as usize + 1),
                CommandError::Invalid("construction queue index exhausted"),
            )
        }
        Command::Economy(crate::sim::EconomyCommand::CancelBuild { index, .. }) => require(
            w.production.build_queue.get(c).is_some_and(|q| (*index as usize) < q.len()),
            CommandError::NotFound("construction entry"),
        ),
        Command::Economy(crate::sim::EconomyCommand::MoveBuild { index, up, .. }) => {
            let i = *index as usize;
            let len = w.production.build_queue.get(c).map_or(0, Vec::len);
            require(
                i < len && if *up { i > 0 } else { i + 1 < len },
                CommandError::Invalid("construction entry cannot cross the queue boundary"),
            )
        }
        Command::Economy(crate::sim::EconomyCommand::AddTrade { seller: CountryId(seller), res, .. }) => {
            require(
                (*res as usize) < res::N && (*seller as usize) < w.st.n_countries && *seller != owner,
                CommandError::Invalid("trade requires a valid foreign seller and resource"),
            )?;
            require(
                !w.commerce.trade.trades.get(c).is_some_and(|trades| {
                    trades.iter().any(|t| t.manual && t.seller == *seller && t.res == *res && t.factories == i32::MAX)
                }),
                CommandError::Forbidden("trade factory count exhausted"),
            )?;
            let count = |world: &World| {
                world.commerce.trade.trades.get(c).map_or(0, |trades| {
                    trades.iter().filter(|t| t.manual && t.seller == *seller && t.res == *res).map(|t| t.factories as i64).sum::<i64>()
                })
            };
            let before = count(w);
            let mut preview = w.clone();
            crate::sim::trade::add_trade(&mut preview, aoww_types::CountryId(owner), aoww_types::CountryId(*seller), *res);
            require(
                count(&preview) == before + 1,
                CommandError::Forbidden("trade rejected by export availability, factories, convoys, route, embargo or war status"),
            )
        }
        Command::Economy(crate::sim::EconomyCommand::CancelTrade { seller: CountryId(seller), res, .. }) => require(
            (*res as usize) < res::N
                && w.commerce.trade.trades.get(c).is_some_and(|trades| trades.iter().any(|t| t.seller == *seller && t.res == *res)),
            CommandError::NotFound("trade contract"),
        ),
        Command::Economy(crate::sim::EconomyCommand::CancelTradesOf { res, .. }) => require(
            (*res as usize) < res::N && w.commerce.trade.trades.get(c).is_some_and(|trades| trades.iter().any(|t| t.res == *res)),
            CommandError::not_found("no imports of this resource"),
        ),
        Command::ExileAir(crate::sim::ExileAirCommand::DeployExileAirWing {
            exile: CountryId(exile),
            base_state,
            wing_type,
            count,
            ..
        }) => crate::sim::exile_air::exile_air_deployment_check(w, CountryId(owner), *exile, *base_state, *wing_type, *count)
            .map_err(CommandError::forbidden),
        Command::AirNavy(crate::sim::AirNavyCommand::DeployAircraftModels { base_state, wing_type, batches, name, .. }) => {
            deploy_aircraft_batches(&mut w.clone(), CountryId(owner), *base_state, *wing_type, batches, name.as_deref()).map(|_| ())
        }
        Command::AirNavy(crate::sim::AirNavyCommand::SplitAirWing { wing_id, batches, name, .. }) => {
            split_air_wing_batches(&mut w.clone(), CountryId(owner), *wing_id, batches, name.as_deref()).map(|_| ())
        }
        Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing { base_state, wing_type, count, .. }) => {
            require(w.air.air_service.next_wing_id < u32::MAX, CommandError::Invalid("air wing id exhausted"))?;
            require(is_air_base_of(w, *base_state as usize, CountryId(owner)), CommandError::Forbidden("air base unavailable"))?;
            let Some(&stock) = crate::sim::air_navy::reserves(w).get(c) else {
                return Err(CommandError::InvalidOwner(CountryId(owner)));
            };
            let available = match wing_type {
                AirWingType::Fighter => stock.fighters,
                AirWingType::CAS => stock.cas,
                AirWingType::StrategicBomber => stock.bombers,
                AirWingType::Transport => stock.transports,
                AirWingType::Scout => stock.scouts,
            };
            require(
                *count > 0 && *count as i64 <= available as i64,
                CommandError::insufficient("air deployment requires sufficient reserve planes"),
            )?;
            let mut preview = w.clone();
            apply_command(&mut preview, command)?;
            synchronize_aircraft_service(&mut preview).map_err(CommandError::forbidden)?;
            require(preview.air.wings.len() == w.air.wings.len() + 1, CommandError::Forbidden("air deployment did not create a wing"))
        }
        Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission { wing_id, mission, target_zone, .. }) => {
            if let Some(reason) = crate::sim::air_operations::air_mission_order_error(w, CountryId(owner), *wing_id, *mission, *target_zone)
            {
                return Err(reason);
            }
            require(
                w.experience.command_power.get(c).copied().unwrap_or(0)
                    >= air_supply_activation_cost(w, CountryId(owner), *wing_id, *mission),
                CommandError::insufficient("insufficient command power for this mission"),
            )
        }
        Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { wing_id, new_base_state, .. }) => {
            require(!carrier_recovery_busy(w, *wing_id), CommandError::Conflict("wing has aircraft awaiting carrier recovery"))?;
            require(
                w.air.wings.iter().any(|wing| wing.id == *wing_id && wing.owner == owner),
                CommandError::not_found("your air wing was not found"),
            )?;
            require(is_air_base_of(w, *new_base_state as usize, CountryId(owner)), CommandError::Forbidden("air base unavailable"))
        }
        Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { wing_id, .. }) => {
            require(!carrier_recovery_busy(w, *wing_id), CommandError::Conflict("wing has aircraft awaiting carrier recovery"))?;
            require(
                w.air.wings.iter().any(|wing| wing.id == *wing_id && wing.owner == owner),
                CommandError::not_found("your air wing was not found"),
            )?;
            let mut preview = w.clone();
            apply_command(&mut preview, command)?;
            synchronize_aircraft_service(&mut preview).map_err(CommandError::forbidden)
        }
        Command::AirNavy(crate::sim::AirNavyCommand::AssignAircraftModels { wing_id, batches, .. }) => {
            assign_aircraft_models(&mut w.clone(), CountryId(owner), *wing_id, batches)
        }
        Command::AirNavy(crate::sim::AirNavyCommand::SetAirReinforcement { wing_id, rule, .. }) => {
            crate::sim::air_reinforcement::set_air_reinforcement(&mut w.clone(), CountryId(owner), *wing_id, *rule)
        }
        Command::AirNavy(crate::sim::AirNavyCommand::EmbarkAirWing { wing_id, ship, .. }) => {
            crate::sim::carrier_aircraft::embark_air_wing(&mut w.clone(), CountryId(owner), *wing_id, *ship)
        }
        Command::AirNavy(crate::sim::AirNavyCommand::CreateNamedFleet { base_prov, ships, .. }) => {
            require(w.naval.fleet_registry.next_fleet_id < u32::MAX, CommandError::Invalid("fleet id exhausted"))?;
            crate::sim::naval_ships::create_named_fleet(&mut w.clone(), CountryId(owner), *base_prov, ships).map(|_| ())
        }
        Command::AirNavy(crate::sim::AirNavyCommand::TransferNamedShips { ships, target, .. }) => {
            crate::sim::naval_ships::transfer_named_ships(&mut w.clone(), CountryId(owner), ships, *target)
        }
        Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission { fleet_id, mission, target_zone, .. }) => {
            let fleet = w
                .naval
                .fleet_registry
                .fleets
                .iter()
                .find(|f| f.id == *fleet_id && f.owner == owner)
                .ok_or(CommandError::not_found("your fleet was not found"))?;
            let zone = target_zone.or(fleet.target_zone);
            if *mission != NavalMission::Hold {
                require(zone.is_some(), CommandError::Invalid("a sailing mission requires a sea zone"))?;
            }
            if let Some(zone) = zone.filter(|_| *mission != NavalMission::Hold || target_zone.is_some()) {
                require(
                    (zone as usize) < w.st.num_sea_zones && crate::sim::cmd_air_navy::sea_zone_in_range(w, fleet, zone),
                    CommandError::Invalid("fleet target is invalid or outside range"),
                )?;
            }
            require(
                *mission == NavalMission::Hold
                    || !w.naval.fleets.get(fleet_id).is_some_and(|id| {
                        w.naval
                            .runtime
                            .active_ships()
                            .any(|s| s.fleet == Some(*id) && s.status == crate::naval_ship_runtime::ShipStatus::Repairing)
                    }),
                CommandError::Forbidden("fleet has ships in repair"),
            )
        }
        Command::AirNavy(crate::sim::AirNavyCommand::SetFleetHold { fleet_id, stay, .. }) => {
            crate::sim::naval_hold::fleet_hold_order_check(w, CountryId(owner), *fleet_id, *stay)
        }
        Command::AirNavy(crate::sim::AirNavyCommand::RebaseFleet { fleet_id, new_base_prov, .. }) => {
            player_fleet_available(w, CountryId(owner), *fleet_id)?;
            require(
                crate::sim::air_navy::is_port_of(w, *new_base_prov as usize, CountryId(owner)),
                CommandError::Forbidden("fleet port unavailable"),
            )
        }
        Command::AirNavy(crate::sim::AirNavyCommand::DisbandFleet { fleet_id, .. }) => {
            player_fleet_available(w, CountryId(owner), *fleet_id)
        }
        _ => Err(CommandError::Invalid("expected an air/navy command")),
    }
}

pub fn player_air_bases(w: &World, owner: CountryId) -> Vec<(u32, u8)> {
    aoww_sim_naval_air::air_navy::player_air_bases(w, crate::sim::naval_air_rules(), owner)
}

pub(super) fn player_fleet_available(w: &World, owner: CountryId, id: u32) -> Result<(), CommandError> {
    if !w.naval.fleet_registry.fleets.iter().any(|f| f.id == id && f.owner == owner) {
        return Err(CommandError::not_found("your fleet was not found"));
    }
    if crate::sim::naval_refit_voyages::refit_fleet_locked(w, id) {
        return Err(CommandError::Conflict("fleet remains reserved by refit work"));
    }
    if let Some(fleet) = w.naval.fleets.get(&id).and_then(|id| w.naval.runtime.fleet(*id)) {
        for &ship in &fleet.members {
            crate::sim::naval_transfer_commands::named_ship_manual_transfer_available(w, owner, ship)?;
        }
    }
    if w.naval.fleets.get(&id).and_then(|id| w.naval.runtime.fleet(*id)).is_some_and(|fleet| {
        w.naval.work.iter().any(|work| work.status != "completed" && work.ship.is_some_and(|ship| fleet.members.contains(&ship)))
    }) {
        return Err(CommandError::Conflict("fleet has unfinished engineering work"));
    }
    Ok(())
}
