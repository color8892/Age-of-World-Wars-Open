//! Publication-time airborne-invasion queries; borrow World and reserve wing ids only.
use aoww_types::CountryId;

use crate::view::paradrop::*;
use aoww_commands::Command;
use aoww_world::World;
use aoww_world::types::{AirMission, AirWingType};
use std::collections::BTreeSet;

fn transports(bindings: &crate::Bindings, w: &World, owner: u16, target: Option<u32>) -> Vec<TransportView> {
    let mut wings: Vec<_> = w
        .air
        .wings
        .iter()
        .filter(|a| a.owner == owner && a.wing_type == AirWingType::Transport)
        .map(|a| {
            let distance_km = target.and_then(|t| aoww_sim_naval_air::paradrop::paradrop_km(w, a.base_state, t as usize));
            TransportView {
                id: a.id,
                base_state: a.base_state,
                count: a.count,
                mission: a.mission,
                busy_days: w
                    .logistics
                    .transit
                    .lifts
                    .iter()
                    .filter(|l| l.wing == a.id)
                    .map(|l| l.until_day.saturating_sub(w.day))
                    .max()
                    .unwrap_or(0),
                base_province: aoww_sim_intel::raids::setup::air_base_location(w, a.base_state as usize).map(|base| base.province),
                available: aoww_sim_naval_air::transport_planes::transport_base_available(w, bindings.naval_air, a)
                    && a.count > 0
                    && a.mission == AirMission::None
                    && !w.logistics.transit.lifts.iter().any(|l| l.wing == a.id && l.until_day > w.day)
                    && !w.logistics.transit.transport_sorties.iter().any(|s| s.wing == a.id && s.day == w.day)
                    && !aoww_sim_intel::raids::setup::raid_unit_busy(
                        w,
                        aoww_world::state::raids::RaidUnit { kind: aoww_world::state::raids::RaidUnit::WING, id: a.id },
                    ),
                distance_km,
                in_range: target
                    .map(|t| aoww_sim_naval_air::transport_planes::transport_planes_in_range(w, bindings.naval_air, a, t as usize) > 0),
                route_allowed: target.map(|t| {
                    aoww_sim_naval_air::paradrop::paradrop_air_route_allowed(
                        w,
                        bindings.naval_air,
                        CountryId(owner),
                        a.base_state,
                        t as usize,
                    )
                }),
            }
        })
        .collect();
    wings.sort_by_key(|a| a.id);
    wings
}

pub fn catalog(bindings: &crate::Bindings, w: &World, owner: u16) -> ParadropCatalog {
    let mut divisions: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| d.owner == owner)
        .map(|d| {
            let template = w.training_state.templates.get(owner as usize).and_then(|ts| ts.get(d.template_id as usize));
            DivisionView {
                id: d.id,
                source: d.loc,
                strength: d.strength,
                org: d.org,
                template_name: template.map(|t| t.name.clone()).unwrap_or_default(),
                planes_needed: template
                    .map_or(0, |t| aoww_sim_naval_air::paradrop::paradrop_planes_needed_for(w, bindings.naval_air, d, t)),
                can_paradrop: template.is_some_and(|t| t.can_paradrop(&w.st.unit_data)),
                eligibility: aoww_sim_naval_air::paradrop::air_invasion_division_eligibility(w, bindings.naval_air, CountryId(owner), d.id)
                    .err(),
            }
        })
        .collect();
    divisions.sort_by_key(|d| d.id);
    let mut sources: Vec<_> = divisions.iter().map(|d| d.source).collect();
    sources.sort_unstable();
    sources.dedup();
    let targets = (0..aoww_types::cast::to_u32(w.st.map.defs.len()))
        .filter(|&t| aoww_sim_naval_air::paradrop::air_invasion_target_eligibility(w, CountryId(owner), t).is_ok())
        .map(|province| TargetView {
            province,
            controller: w.controller.get(province as usize).copied().unwrap_or(aoww_types::CountryId::NONE).raw(),
        })
        .collect();
    ParadropCatalog { sources, targets, divisions, transports: transports(bindings, w, owner, None) }
}

fn lift_assessment(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    target: u32,
    ids: &[u32],
    days_left: u16,
    selected: &[u32],
) -> ParadropAssessment {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let transports = transports(bindings, w, owner, Some(target));
    let mut result = ParadropAssessment {
        prepare_days: aoww_sim_naval_air::paradrop::air_invasion_prepare_days_for(w, bindings.naval_air, CountryId(owner), &ids),
        days_left,
        plan_count: aoww_types::cast::to_u32(w.air.invasions.iter().filter(|p| p.owner == owner).count()),
        plan_cap: w.st.defines.air_invasion_plan_cap,
        division_count: aoww_types::cast::to_u32(ids.len()),
        division_cap: w.st.defines.air_invasion_division_cap,
        transport_wings: aoww_types::cast::to_u32(transports.len()),
        transport_planes: transports.iter().fold(0u32, |n, t| n.saturating_add(t.count)),
        idle_wings: aoww_types::cast::to_u32(transports.iter().filter(|t| t.available).count()),
        idle_planes: transports.iter().filter(|t| t.available).fold(0u32, |n, t| {
            let ready =
                w.air.wings.iter().find(|a| a.id == t.id).map_or(0, |a| {
                    aoww_sim_naval_air::transport_planes::transport_paradrop_sorties(w, bindings.naval_air, a, target as usize)
                });
            n.saturating_add(ready)
        }),
        transports,
        ..Default::default()
    };
    let mut reserved = BTreeSet::new();
    for id in ids {
        let div = w.divisions.iter().find(|d| d.id == id && d.owner == owner && d.strength > 0);
        let planes_needed = div
            .and_then(|d| {
                w.training_state
                    .templates
                    .get(owner as usize)?
                    .get(d.template_id as usize)
                    .map(|t| aoww_sim_naval_air::paradrop::paradrop_planes_needed_for(w, bindings.naval_air, d, t))
            })
            .unwrap_or(0);
        let mut member = MemberView { division: id, planes_needed, wings: Vec::new(), error: None, removed: div.is_none() };
        if member.removed {
            result.removed += 1;
        } else {
            result.planes_needed += planes_needed as u64;
            match aoww_sim_naval_air::paradrop::paradrop_plan_selected(
                w,
                bindings.naval_air,
                CountryId(owner),
                id,
                target,
                &reserved,
                selected,
            ) {
                Ok(p) => {
                    result.planes_needed =
                        result.planes_needed.saturating_sub(member.planes_needed as u64).saturating_add(p.planes_needed as u64);
                    member.planes_needed = p.planes_needed;
                    member.wings = p.wings.iter().filter_map(|&(i, _)| w.air.wings.get(i).map(|wing| wing.id)).collect();
                    reserved.extend(member.wings.iter().copied());
                    result.launchable += 1;
                }
                Err(error) => {
                    member.error = Some(error);
                    result.launch_error_after_prepare.get_or_insert(error);
                    result.remaining += 1;
                }
            }
        }
        result.members.push(member);
    }
    result
}

pub fn assessment(bindings: &crate::Bindings, w: &World, owner: u16, target: u32, divisions: &[u32]) -> ParadropAssessment {
    let mut result = lift_assessment(bindings, w, owner, target, divisions, 0, &[]);
    result.days_left = result.prepare_days;
    result.create_error =
        aoww_sim_naval_air::paradrop::validate_air_invasion_creation(w, bindings.naval_air, CountryId(owner), target, divisions).err();
    result
}

pub fn plan_assessment(bindings: &crate::Bindings, w: &World, owner: u16, plan: u32) -> ParadropAssessment {
    let Some(p) = w.air.invasions.iter().find(|p| p.id == plan && p.owner == owner) else {
        return ParadropAssessment { execute_error: Some(ParadropError::PlanNotFound), ..Default::default() };
    };
    let days_left = aoww_sim_naval_air::paradrop::air_invasion_plan_days_left(w, bindings.naval_air, p);
    let mut result = lift_assessment(bindings, w, owner, p.target, &p.divisions, days_left, &p.selected_wings);
    result.execute_error = (days_left > 0).then_some(ParadropError::Preparing);
    result
}

pub fn overview(bindings: &crate::Bindings, w: &World, owner: u16) -> ParadropOverview {
    let mut plans: Vec<_> = w
        .air
        .invasions
        .iter()
        .filter(|p| p.owner == owner)
        .map(|p| PlanView {
            id: p.id,
            target: p.target,
            divisions: p.divisions.clone(),
            selected_wings: p.selected_wings.clone(),
            assessment: plan_assessment(bindings, w, owner, p.id),
        })
        .collect();
    plans.sort_by_key(|p| p.id);
    let mut drops: Vec<_> = w
        .logistics
        .transit
        .paradrops
        .iter()
        .filter_map(|p| {
            let d = w.divisions.iter().find(|d| d.id == p.division && d.owner == owner && d.strength > 0)?;
            Some(DropView {
                division: p.division,
                province: d.loc,
                drop_day: p.drop_day,
                combat_days_left: p.drop_day.saturating_add(w.st.defines.paradrop_hours.div_ceil(24)).saturating_sub(w.day),
                regain_days_left: p.drop_day.saturating_add(w.st.defines.parachute_regain_hours.div_ceil(24)).saturating_sub(w.day),
                supply_grace_hours_left: p.supply_grace_until_hour.saturating_sub(w.day.saturating_mul(24)),
            })
        })
        .collect();
    drops.sort_by_key(|d| d.division);
    let mut lifts: Vec<_> = w
        .logistics
        .transit
        .lifts
        .iter()
        .filter(|l| l.until_day > w.day)
        .filter_map(|l| {
            let a = w.air.wings.iter().find(|a| a.id == l.wing && a.owner == owner)?;
            Some(LiftView {
                wing: l.wing,
                base_state: a.base_state,
                count: a.count,
                until_day: l.until_day,
                days_left: l.until_day.saturating_sub(w.day),
            })
        })
        .collect();
    lifts.sort_by_key(|l| l.wing);
    let mut units: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| d.owner == owner)
        .map(|d| UnitLocationView { id: d.id, province: d.loc, alive: d.strength > 0 })
        .collect();
    units.sort_by_key(|d| d.id);
    let flights = w
        .air
        .airborne_runtime
        .flights
        .iter()
        .filter(|f| f.owner == owner)
        .map(|f| {
            let wings: Vec<_> = f
                .wings
                .iter()
                .map(|a| AirborneWingView {
                    wing: a.wing,
                    base: a.base,
                    return_base: a.return_base,
                    phase: match a.phase {
                        0 => "pre_takeoff",
                        1 => "outbound",
                        2 => "returning",
                        3 => "home",
                        4 => "awaiting_delivery",
                        5 => "stranded",
                        _ => "invalid",
                    },
                    departed: a.batches.iter().map(|b| b.departed).sum(),
                    survived: a.batches.iter().map(|b| b.survived).sum(),
                })
                .collect();
            AirborneFlightView {
                id: f.id,
                plan: f.plan,
                division: f.division,
                source: f.source,
                target: f.target,
                started_hour: f.started_hour,
                last_hour: f.last_hour,
                arrived: f.arrived,
                cancelled: f.cancelled,
                delivered: f.delivered,
                departed: wings.iter().map(|a| a.departed).sum(),
                survived: wings.iter().map(|a| a.survived).sum(),
                cancel_available: aoww_sim_naval_air::paradrop::airborne_flight_cancel_available(w, CountryId(owner), f.id),
                wings,
            }
        })
        .collect();
    let outcomes = w
        .air
        .airborne_runtime
        .history
        .iter()
        .filter(|h| h.owner == owner)
        .map(|h| AirborneOutcomeView {
            id: h.id,
            division: h.division,
            source: h.source,
            target: h.target,
            started_hour: h.started_hour,
            finished_hour: h.finished_hour,
            departed: h.departed,
            delivered: h.delivered,
            result: match h.result {
                0 => "landed",
                1 => "cargo_destroyed",
                2 => "cancelled",
                3 => "actor_invalidated",
                _ => "invalid",
            },
        })
        .collect();
    ParadropOverview { day: w.day, plans, drops, lifts, units, flights, outcomes }
}

pub fn cancel_flight_command(w: &World, owner: u16, flight: u64) -> Result<Command, String> {
    if !aoww_sim_naval_air::paradrop::airborne_flight_cancel_available(w, CountryId(owner), flight) {
        return Err("your active uncancelled airborne flight was not found".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::CancelAirborneFlight { owner: CountryId(owner), flight }))
}

/// Match live command rejection, including zero-drop legal retries and idempotent cancellation.
pub fn validate_command(bindings: &crate::Bindings, w: &World, command: &Command) -> Result<(), String> {
    if let Command::Paradrop(aoww_commands::ParadropCommand::CancelAirInvasion { owner: CountryId(owner), plan }) = command {
        return if aoww_sim_naval_air::paradrop::air_invasion_cancel_available(w, CountryId(*owner), *plan) {
            Ok(())
        } else {
            Err("your airborne invasion plan or active flight was not found".into())
        };
    }
    if let Command::Operations(aoww_commands::OperationsCommand::CancelAirborneFlight { owner: CountryId(owner), flight }) = command {
        return cancel_flight_command(w, *owner, *flight).map(|_| ());
    }
    if let Command::Paradrop(aoww_commands::ParadropCommand::SetAirInvasionTransports { owner: CountryId(owner), plan, wings }) = command {
        return aoww_sim_naval_air::paradrop::validate_airborne_transport_selection(w, CountryId(*owner), *plan, wings)
            .map_err(aoww_commands::CommandError::from)
            .map_err(|error| error.to_string());
    }
    let error = match command {
        Command::Paradrop(aoww_commands::ParadropCommand::CreateAirInvasion { owner: CountryId(owner), target, divisions }) => {
            aoww_sim_naval_air::paradrop::validate_air_invasion_creation(w, bindings.naval_air, CountryId(*owner), *target, divisions).err()
        }
        Command::Paradrop(aoww_commands::ParadropCommand::ExecuteAirInvasion { owner: CountryId(owner), plan }) => {
            match w.air.invasions.iter().find(|p| p.id == *plan && p.owner == *owner) {
                None => Some(ParadropError::PlanNotFound),
                Some(p) if aoww_sim_naval_air::paradrop::air_invasion_plan_days_left(w, bindings.naval_air, p) > 0 => {
                    Some(ParadropError::Preparing)
                }
                _ => None,
            }
        }
        Command::Paradrop(aoww_commands::ParadropCommand::Paradrop { owner: CountryId(owner), division, target }) => {
            aoww_sim_naval_air::paradrop::paradrop_plan_reserved(
                w,
                bindings.naval_air,
                CountryId(*owner),
                *division,
                *target,
                &BTreeSet::new(),
            )
            .err()
        }
        _ => None,
    };
    error.map_or(Ok(()), |e| Err(e.command_message().to_owned()))
}
