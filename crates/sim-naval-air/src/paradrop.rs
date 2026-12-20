//! Paradrops (C3): parachute divisions from transport wings onto a province.
//!
//! Original-game basis (`common/defines/00_defines.lua`): `NAir.MIN_PLANE_COUNT_PARADROP`
//! (50 planes at least), `NAir.BASE_UNIT_WEIGHT_IN_TRANSPORT_PLANES` (45), and in `NMilitary`
//! `PARACHUTE_COMPLETE_ORG` (0.4: the division lands with 40% organisation),
//! `PARACHUTE_ORG_REGAIN_PENALTY_DURATION`/`_MULT` (120 h of -80% organisation regain),
//! `PARADROP_PENALTY` (-0.3) and `PARADROP_HOURS` (48): the combat penalty window.
//! A division can be dropped only if every battalion and support company has
//! `can_be_parachuted = yes` (`common/units`).
//!
//! Approximations (see docs/air.md#paradrop): actual template weight times the native
//! transport-space coefficient and country/assigned-leader factor; saved flights advance physically and
//! interception/cargo penalties use the documented engine estimate; the used wings
//! are busy for their round trip at the researched transport's cruise speed. Combat and organisation-regain
//! penalties use the actual hourly land-combat clock; the combat penalty applies
//! to attack, defence and breakthrough. See air_transport.rs for mission costs.
pub use aoww_world::state::paradrop::{AirInvasion, AirPreparationClock, Lift, ParaDrop};

use crate::NavalAirHost;
use crate::aces;
use crate::air_defense::state_aa_strength;
use crate::air_hour_runtime::{accrue_air_field_experience, air_combat_interval};
use crate::air_operations::air_mission_assessment;
use crate::air_transport::{self, ensure_airborne_battle_front, transport_command_power_cost};
use crate::air_wing_names::reconcile_air_wing_names;
use crate::airborne_flight::{
    AirborneAaEncounter, AirborneBatch, AirborneEncounter, AirborneFlight, AirborneWing, airborne_fuel_reservation_available,
    cancel_airborne_flight, division_in_airborne_transit, initialize_airborne_flight_paths, next_airborne_flight_event,
};
use crate::aircraft_designs::{aircraft_batch_property, aircraft_sorties_at};
use crate::aircraft_service::transfers::{prepare_aircraft_role, synchronize_aircraft_service};
use crate::aircraft_service::{commit_aircraft_service_with_crew, ledger_source};
use crate::world_view::{LandingMut, split_landing};
use aoww_air_combat::AirStats;
use aoww_air_service::ServiceRole;
use aoww_types::rng::Stream;
use aoww_types::{CountryId, ParadropError};
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::state::raids::RaidUnit;
use aoww_world::types::{AirMission, AirWing, AirWingType, Division, NO_SLOT};
use aoww_world::{Bin, FULL, NO_HOP, NONE, World};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParadropCommandError {
    NotFound(&'static str),
    Invalid(&'static str),
    Forbidden(String),
    Paradrop(ParadropError),
}

/// What a legal drop would use.
#[derive(Debug, Clone, PartialEq)]
pub struct ParadropPlan {
    pub division: usize,
    /// Indices into `air_wings`, with the days each stays busy.
    pub wings: Vec<(usize, u32)>,
    pub planes_needed: u32,
}

/// Supercover pixels of the shortest horizontal-wrapping straight route. Every
/// crossed cell is included, including both sides of an exact grid boundary.
/// This is an engine route approximation, not the original pathfinder.
pub fn paradrop_route_pixels(width: usize, height: usize, from: (f32, f32), to: (f32, f32)) -> Option<Vec<usize>> {
    aoww_tactics::land_combat::paradrop_route_pixels(width, height, from, to)
}

pub fn paradrop_air_route_allowed(world: &World, host: &dyn NavalAirHost, owner: CountryId, base_state: u16, target: usize) -> bool {
    let Some(provinces) = paradrop_air_route_provinces(world, base_state, target) else { return false };
    let Some(zones) = paradrop_air_route_zones(world, base_state, target) else { return false };
    let enemies: Vec<u16> =
        (0..world.st.n_countries).map(|c| aoww_types::cast::to_u16(c)).filter(|&c| world.wars.at_war(owner.raw(), c)).collect();
    zones.into_iter().all(|zone| {
        let (mut friendly, mut hostile) = (0u64, 0u64);
        for w in &world.air.wings {
            if w.wing_type != AirWingType::Fighter || w.target_zone != Some(zone) {
                continue;
            }
            let assessment = air_mission_assessment(world, host, w);
            let sorties = provinces
                .iter()
                .copied()
                .filter(|&p| world.st.prov_air_zone.get(p).copied() == Some(zone))
                .map(|p| aircraft_sorties_at(world, host, w, p).min(assessment.sorties))
                .max()
                .unwrap_or(0) as u64;
            let force = match w.mission {
                AirMission::AirSuperiority => sorties,
                AirMission::Interception => sorties / 2,
                _ => continue,
            };
            if world.wars.at_war(owner.raw(), w.owner) {
                hostile += force;
            } else if w.owner == owner
                || (host.is_ally(world, owner, CountryId(w.owner)) && enemies.iter().any(|&enemy| world.wars.at_war(w.owner, enemy)))
            {
                friendly += force;
            }
        }
        hostile == 0
            || aoww_types::cast::f64_to_f32(friendly as f64 / (friendly + hostile) as f64)
                >= world.st.defines.paradrop_air_superiority_ratio
    })
}

pub fn paradrop_planes_needed_for(w: &World, host: &dyn NavalAirHost, division: &Division, template: &DivisionTemplate) -> u32 {
    paradrop_weighted_planes(w, template, paradrop_modifiers_at(w, host, division, host.army_ability_hour(w)).paratrooper_weight_factor)
}

/// Planes that must be ready to give a paradrop order for one division.
pub fn paradrop_planes_required(w: &World, template: &DivisionTemplate) -> u32 {
    paradrop_planes_needed(w, template).max(w.st.defines.paradrop_min_planes)
}

/// Distance from the actual airport position to a province, in kilometres.
pub fn paradrop_km(w: &World, base_state: u16, target: usize) -> Option<f32> {
    let map = &w.st.map;
    let (bx, by) = aoww_world::shared_reads::air_base_location_static(&w.st, base_state as usize)?.position;
    let &(x, y) = map.centroid.get(target)?;
    let width = map.width.max(1) as f32;
    let dx = (x - bx).abs().rem_euclid(width);
    let dx = dx.min(width - dx);
    Some((dx * dx + (y - by) * (y - by)).sqrt() / w.st.defines.naval_range_to_ingame_distance)
}

/// Whether `owner` may drop `division` onto `target`, and with which wings.
pub fn paradrop_plan(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    division: u32,
    target: u32,
) -> Result<ParadropPlan, ParadropError> {
    paradrop_plan_reserved(w, host, owner, division, target, &std::collections::BTreeSet::new())
}

pub fn paradrop_plan_reserved(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    division: u32,
    target: u32,
    reserved: &std::collections::BTreeSet<u32>,
) -> Result<ParadropPlan, ParadropError> {
    paradrop_plan_selected(w, host, owner, division, target, reserved, &[])
}

pub fn paradrop_plan_selected(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    division: u32,
    target: u32,
    reserved: &std::collections::BTreeSet<u32>,
    selected: &[u32],
) -> Result<ParadropPlan, ParadropError> {
    if division_in_airborne_transit(world, division) {
        return Err(ParadropError::DivisionUnavailable);
    }
    if crate::naval_invasion::division_at_sea(world, division) {
        return Err(ParadropError::DivisionAtSea);
    }
    let Some(di) = world.divisions.iter().position(|d| d.id == division && d.owner == owner && d.strength > 0) else {
        return Err(ParadropError::DivisionUnavailable);
    };
    let Some(d) = world.divisions.get(di) else {
        return Err(ParadropError::DivisionUnavailable);
    };
    let Some(template) = world.training_state.templates.get(owner.index()).and_then(|t| t.get(d.template_id as usize)) else {
        return Err(ParadropError::TemplateUnavailable);
    };
    if !template.can_paradrop(&world.st.unit_data) {
        return Err(ParadropError::DivisionCannotParadrop);
    }
    air_invasion_target_eligibility(world, owner, target)?;
    let t = target as usize;
    let modifiers = paradrop_modifiers_for_target(world, host, d, target, host.army_ability_hour(world))
        .ok_or(ParadropError::UnresolvedTargetModifiers)?;
    let needed = paradrop_weighted_planes(world, template, modifiers.paratrooper_weight_factor);
    let required = needed.max(world.st.defines.paradrop_min_planes);
    let mut wings = Vec::new();
    let mut planes = 0u32;
    let mut in_range_planes = 0u64;
    let mut candidates: Vec<usize> = world
        .air
        .wings
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            w.owner == owner
                && (selected.is_empty() || selected.contains(&w.id))
                && w.wing_type == AirWingType::Transport
                && w.count > 0
                && crate::transport_planes::transport_base_available(world, host, w)
                && !host.raid_unit_busy(world, RaidUnit { kind: RaidUnit::WING, id: w.id })
                && w.mission == AirMission::None
                && !reserved.contains(&w.id)
                && !world.logistics.transit.lifts.iter().any(|l| l.wing == w.id && l.until_day > world.day)
                && !world.logistics.transit.transport_sorties.iter().any(|s| s.wing == w.id && s.day == world.day)
                && !crate::transport_planes::airborne_transport_wing_reserved(world, w.id)
        })
        .map(|(i, _)| i)
        .collect();
    candidates.sort_by_key(|&i| world.air.wings.get(i).map_or(u32::MAX, |w| w.id));
    for i in candidates {
        let Some(wing) = world.air.wings.get(i) else { continue };
        let Some(km) = paradrop_km(world, wing.base_state, t) else { continue };
        let available = crate::transport_planes::transport_paradrop_sorties(world, host, wing, t);
        if available == 0 {
            continue;
        }
        in_range_planes += available as u64;
        if !paradrop_air_route_allowed(world, host, owner, wing.base_state, t) {
            continue;
        }
        let Some(speed) = crate::transport_planes::transport_cruise_speed_to(world, host, wing, t) else { continue };
        // Compatibility display only; the saved flight computes outbound
        // and return routes independently before reserving actual fuel.
        let days = aoww_types::cast::f64_to_u32((km as f64 / (speed * 24.0)).ceil()).max(1);
        wings.push((i, days));
        planes = planes.saturating_add(available);
        if planes >= required {
            break;
        }
    }
    if planes < required {
        if in_range_planes >= required as u64 {
            return Err(ParadropError::NoAirSuperiority);
        }
        return Err(ParadropError::InsufficientTransport);
    }
    let cost = transport_command_power_cost(world, needed, air_transport::PARADROP_MISSION_INDEX);
    if world.experience.command_power.get(owner.index()).copied().unwrap_or(0) < cost {
        return Err(ParadropError::InsufficientCommandPower);
    }
    let plan = ParadropPlan { division: di, wings, planes_needed: needed };
    let flight = prospective_airborne_flight(world, host, owner, division, target, &plan).map_err(|_| ParadropError::NoFuel)?;
    let fuel = flight.fuel_paid;
    if !airborne_fuel_reservation_available(world, owner, fuel) {
        return Err(ParadropError::NoFuel);
    }
    Ok(plan)
}

pub fn air_invasion_cancel_available(w: &World, owner: CountryId, plan: u32) -> bool {
    w.air.invasions.iter().any(|p| p.owner == owner && p.id == plan)
        || w.air.airborne_runtime.flights.iter().any(|f| f.owner == owner && f.plan == Some(plan))
}
pub fn airborne_flight_cancel_available(w: &World, owner: CountryId, flight: u64) -> bool {
    w.air.airborne_runtime.flights.iter().any(|f| f.owner == owner && f.id == flight && !f.cancelled)
}

/// Plans an airborne invasion: at most `AIR_INVASION_PLAN_CAP` plans per country and
/// `BASE_AIR_INVASION_DIVISION_CAP` divisions each; every division belongs to the owner,
/// can be parachuted, and is in no other plan. Returns the plan id.
pub fn air_invasion_target_eligibility(w: &World, owner: CountryId, target: u32) -> Result<(), ParadropError> {
    let t = target as usize;
    if t >= w.st.map.defs.len() || !w.st.is_land(t) {
        return Err(ParadropError::TargetNotLand);
    }
    let Some(&c) = w.controller.get(t) else {
        return Err(ParadropError::TargetNotLand);
    };
    if c != owner && !w.wars.at_war(owner.raw(), c.raw()) {
        return Err(ParadropError::TargetNotOwnedOrEnemy);
    }
    Ok(())
}

pub fn air_invasion_division_eligibility(w: &World, _host: &dyn NavalAirHost, owner: CountryId, id: u32) -> Result<(), ParadropError> {
    if crate::naval_invasion::division_at_sea(w, id) {
        return Err(ParadropError::DivisionAtSeaCreation);
    }
    let Some(div) = w.divisions.iter().find(|x| x.id == id && x.owner == owner && x.strength > 0) else {
        return Err(ParadropError::DivisionUnavailable);
    };
    let ok = w
        .training_state
        .templates
        .get(owner.index())
        .and_then(|t| t.get(div.template_id as usize))
        .is_some_and(|t| t.can_paradrop(&w.st.unit_data));
    if !ok {
        return Err(ParadropError::DivisionCannotParadrop);
    }
    if w.air.invasions.iter().any(|p| p.divisions.contains(&id)) {
        return Err(ParadropError::DivisionAssigned);
    }
    Ok(())
}

pub fn validate_air_invasion_creation(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
    divisions: &[u32],
) -> Result<Vec<u32>, ParadropError> {
    let d = &w.st.defines;
    let mut ids: Vec<u32> = divisions.to_vec();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(ParadropError::EmptySelection);
    }
    if aoww_types::cast::to_u32(ids.len()) > d.air_invasion_division_cap {
        return Err(ParadropError::DivisionCap);
    }
    if aoww_types::cast::to_u32(w.air.invasions.iter().filter(|p| p.owner == owner).count()) >= d.air_invasion_plan_cap {
        return Err(ParadropError::PlanCap);
    }
    air_invasion_target_eligibility(w, owner, target)?;
    for &id in &ids {
        air_invasion_division_eligibility(w, host, owner, id)?;
    }
    Ok(ids)
}

pub fn create_air_invasion(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
    divisions: &[u32],
) -> Result<u32, ParadropError> {
    let ids = validate_air_invasion_creation(w, host, owner, target, divisions)?;
    let id = w.air.invasions.iter().map(|p| p.id + 1).max().unwrap_or(0);
    let days_left = air_invasion_prepare_days_for(w, host, owner, &ids);
    let clock = AirPreparationClock {
        last_hour: host.army_ability_hour(w),
        work: if days_left == 0 { air_preparation_required_work(w) } else { 0 },
    };
    w.air.invasions.push(AirInvasion { id, owner: owner.raw(), target, divisions: ids, days_left, clock, selected_wings: Vec::new() });
    Ok(id)
}

pub fn air_invasion_prepare_days_for(w: &World, host: &dyn NavalAirHost, owner: CountryId, divisions: &[u32]) -> u16 {
    air_preparation_remaining_days(w, 0, air_preparation_rate_at(w, host, owner, divisions, host.army_ability_hour(w)))
}

pub fn air_invasion_plan_days_left(w: &World, host: &dyn NavalAirHost, plan: &AirInvasion) -> u16 {
    if plan.days_left == 0 {
        return 0;
    }
    air_preparation_remaining_days(
        w,
        plan.clock.work,
        air_preparation_rate_for_target(w, host, CountryId(plan.owner), &plan.divisions, host.army_ability_hour(w), Some(plan.target)),
    )
}

/// Launches a prepared plan: its divisions are dropped in id order, each by its own
/// `paradrop_plan` (so the wings one division uses are busy for the next). Divisions that
/// cannot be lifted stay in the prepared plan for another attempt. Dead or
/// foreign divisions are removed; successfully lifted members cannot repeat.
/// Returns (dropped, left behind).
pub fn execute_air_invasion(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, plan: u32) -> Result<(u32, u32), ParadropError> {
    let Some(pos) = w.air.invasions.iter().position(|p| p.id == plan && p.owner == owner) else {
        return Err(ParadropError::PlanNotFound);
    };
    let Some(inv) = w.air.invasions.get(pos) else {
        return Err(ParadropError::PlanNotFound);
    };
    if air_invasion_plan_days_left(w, host, inv) > 0 {
        return Err(ParadropError::Preparing);
    }
    let target = inv.target;
    let selected = inv.selected_wings.clone();
    let mut divisions = inv.divisions.clone();
    divisions.sort_unstable();
    divisions.dedup();
    let mut remaining = Vec::new();
    let mut dropped = 0;
    for division in divisions {
        if !w.divisions.iter().any(|d| d.id == division && d.owner == owner && d.strength > 0) {
            continue;
        }
        match paradrop_plan_selected(w, host, owner, division, target, &Default::default(), &selected) {
            Ok(p) => {
                if drop_division(w, host, owner, division, target, &p) {
                    if let Some(flight) = w.air.airborne_runtime.flights.last_mut() {
                        flight.plan = Some(plan);
                    }
                    dropped += 1;
                } else {
                    remaining.push(division);
                }
            }
            Err(_) => remaining.push(division),
        }
    }
    let left = aoww_types::cast::to_u32(remaining.len());
    if remaining.is_empty() {
        w.air.invasions.remove(pos);
    } else if let Some(inv) = w.air.invasions.get_mut(pos) {
        inv.divisions = remaining;
    }
    Ok((dropped, left))
}

pub fn validate_airborne_transport_selection(
    world: &World,
    owner: CountryId,
    plan: u32,
    wings: &[u32],
) -> Result<(), ParadropCommandError> {
    if !world.air.invasions.iter().any(|p| p.id == plan && p.owner == owner) {
        return Err(ParadropCommandError::NotFound("airborne plan is missing"));
    }
    if wings.iter().any(|id| !world.air.wings.iter().any(|w| w.id == *id && w.owner == owner && w.wing_type == AirWingType::Transport)) {
        return Err(ParadropCommandError::Invalid("designated transport wing is missing or foreign"));
    }
    Ok(())
}

/// Native transport-space coefficient times actual battalion/support weight.
/// The native files name both inputs but do not expose their composition;
/// this replaces the old fixed-45-per-division assumption explicitly.
pub fn paradrop_planes_needed(w: &World, template: &DivisionTemplate) -> u32 {
    paradrop_weighted_planes(w, template, 0.0)
}

/// Current sortie-weighted fighter presence of the owner's war sides.
/// Interception's half weight matches the existing engine superiority proxy.
pub fn paradrop_air_route_provinces(w: &World, base_state: u16, target: usize) -> Option<Vec<usize>> {
    let map = &w.st.map;
    let location = aoww_world::shared_reads::air_base_location_static(&w.st, base_state as usize)?;
    let base = location.province as usize;
    let mut provinces = vec![base, target];
    for province in [base, target] {
        let &zone = w.st.prov_air_zone.get(province)?;
        if zone as usize >= w.st.num_air_zones {
            return None;
        }
    }
    // Synthetic maps without pixels can check only their explicit endpoints.
    // A nonempty but incomplete map is invalid, rather than silently allowed.
    if !map.pixels.is_empty() {
        if map.width.checked_mul(map.height) != Some(map.pixels.len()) {
            return None;
        }
        let (from, &to) = (location.position, map.centroid.get(target)?);
        let pixels = paradrop_route_pixels(map.width, map.height, from, to)?;
        for pixel in pixels {
            let &prov_raw = map.pixels.get(pixel)?;
            let province = prov_raw as usize;
            let &zone = w.st.prov_air_zone.get(province)?;
            if province >= map.defs.len() || zone as usize >= w.st.num_air_zones {
                return None;
            }
            provinces.push(province);
        }
    }
    provinces.sort_unstable();
    provinces.dedup();
    Some(provinces)
}

pub fn paradrop_air_route_zones(w: &World, base_state: u16, target: usize) -> Option<Vec<u16>> {
    let provinces = paradrop_air_route_provinces(w, base_state, target)?;
    let mut zones: Vec<_> = provinces.into_iter().filter_map(|p| w.st.prov_air_zone.get(p).copied()).collect();
    zones.sort_unstable();
    zones.dedup();
    Some(zones)
}

fn paradrop_weighted_planes(w: &World, template: &DivisionTemplate, factor: f32) -> u32 {
    aoww_tactics::land_combat::paradrop_weighted_planes(w.st.defines.paradrop_plane_weight, template.weight_from(&w.st.unit_data), factor)
}

pub fn cancel_airborne_flight_command(
    w: &mut World,
    _host: &dyn NavalAirHost,
    owner: CountryId,
    flight: u64,
) -> Result<(), ParadropCommandError> {
    if !w.air.airborne_runtime.flights.iter().any(|f| f.id == flight && f.owner == owner) {
        return Err(ParadropCommandError::Forbidden("airborne flight does not belong to this country".into()));
    }
    cancel_airborne_flight(w, flight, aoww_world::military_hour(w)).map_err(ParadropCommandError::Forbidden)?;
    Ok(())
}

pub fn prospective_airborne_flight(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    division: u32,
    target: u32,
    plan: &ParadropPlan,
) -> Result<AirborneFlight, String> {
    let hour = aoww_world::military_hour(w);
    let mut remaining = plan.planes_needed;
    let mut wings = Vec::new();
    for &(index, _) in &plan.wings {
        let wing = w.air.wings.get(index).ok_or("airborne wing missing")?;
        let flown = remaining.min(crate::transport_planes::transport_paradrop_sorties(w, host, wing, target as usize));
        remaining -= flown;
        if flown == 0 {
            continue;
        }
        let mut batches = crate::transport_planes::transport_flight_batches(w, host, wing, flown, &[target as usize])
            .ok_or("airborne physical model stats are unknown")?
            .into_iter()
            .map(|b| AirborneBatch { model: b.model, departed: b.planes, survived: b.planes, ..Default::default() })
            .collect::<Vec<_>>();
        batches.sort_by_key(|batch| batch.model);
        wings.push(AirborneWing { wing: wing.id, base: wing.base_state, batches, ..Default::default() });
    }
    if remaining > 0 {
        return Err("airborne actual plane allocation is insufficient".into());
    }
    wings.sort_by_key(|wing| wing.wing);
    let source = w.divisions.get(plan.division).ok_or("airborne division missing")?.loc;
    let mut flight = AirborneFlight {
        id: w.air.airborne_runtime.next_id,
        owner: owner.raw(),
        division,
        source,
        target,
        started_hour: hour,
        last_hour: hour,
        wings,
        command_power_paid: transport_command_power_cost(w, plan.planes_needed, air_transport::PARADROP_MISSION_INDEX),
        ..Default::default()
    };
    initialize_airborne_flight_paths(w, host, &mut flight)?;
    Ok(flight)
}

/// Reserve a physical flight. Landing is a later actual arrival event.
pub fn drop_division(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, division: u32, target: u32, plan: &ParadropPlan) -> bool {
    let Ok(flight) = prospective_airborne_flight(w, host, owner, division, target, plan) else {
        return false;
    };
    if !airborne_fuel_reservation_available(w, owner, flight.fuel_paid)
        || w.experience.command_power.get(owner.index()).copied().unwrap_or(0) < flight.command_power_paid
        || w.air.airborne_runtime.next_id == u64::MAX
    {
        return false;
    }
    if let Err(e) = synchronize_aircraft_service(w, host) {
        host.diag(&format!("airborne allocation refused: {e}"));
        return false;
    }
    let mut ledger = w.air.air_service.aircraft_service.clone();
    let source = ledger_source(w, host);
    if let Err(e) = prepare_aircraft_role(w, &mut ledger, owner.raw(), ServiceRole::Transport, &source) {
        host.diag(&format!("airborne allocation refused: {e}"));
        return false;
    }
    if let Err(e) = commit_aircraft_service_with_crew(w, host, ledger, true) {
        host.diag(&format!("airborne crew allocation refused: {e}"));
        return false;
    }
    w.pools.debit_fuel(owner.index(), flight.fuel_paid);
    w.experience.spend_command_power(owner.index(), flight.command_power_paid);
    w.air.airborne_runtime.next_id = w.air.airborne_runtime.next_id.saturating_add(1);
    host.detach_from_plans(w, owner, &[division]);
    if !lift_in(&mut split_landing(w), plan.division) {
        return false;
    }
    w.air.airborne_runtime.flights.push(flight);
    true
}

/// Take the division at `index` off its orders and the front for its flight; false when it is gone.
fn lift_in(m: &mut LandingMut, index: usize) -> bool {
    let Some(d) = m.divisions.get_mut(index) else {
        return false;
    };
    d.next = NO_HOP;
    d.progress_m = 0;
    d.order = NO_HOP;
    d.order_slot = NO_SLOT;
    d.front = aoww_types::CountryId(NONE);
    d.manual = true;
    true
}

fn complete_airborne_landing(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    division: u32,
    target: u32,
    hour: u64,
    lost: f64,
    disrupted: f64,
) {
    let day = world.day;
    let Some(index) = world.divisions.iter().position(|d| d.id == division && d.owner == owner) else {
        return;
    };
    let Some(div) = world.divisions.get(index) else {
        return;
    };
    let Some(modifiers) = paradrop_modifiers_for_target(world, host, div, target, hour) else {
        return;
    };
    let drop_hour = aoww_types::cast::to_u32(hour.min(u32::MAX as u64));
    let grace = aoww_types::cast::f64_to_u32((modifiers.extra_paratrooper_supply_grace as f64).max(0.0).ceil().clamp(0.0, u32::MAX as f64));
    let supply_grace_until_hour = if grace > 0 { drop_hour.saturating_add(grace) } else { 0 };
    apply_paradrop_cargo_damage(world, host, division, target, lost, disrupted);
    world.air.wings.retain(|w| w.count > 0);
    reconcile_air_wing_names(world);
    host.detach_from_plans(world, owner, &[division]);
    // `paradrop_organization_factor` raises the organisation the division lands with.
    let factor = (1.0 + modifiers.paradrop_organization_factor).max(0.0);
    let full = aoww_types::cast::f32_to_i32((world.st.defines.parachute_complete_org * factor * FULL as f32).round().min(FULL as f32));
    let Some(org_mark) = set_down_in(&mut split_landing(world), index, target, full, grace > 0) else {
        return;
    };
    world.logistics.transit.paradrops.retain(|p| p.division != division);
    let contested = world.controller.get(target as usize).is_some_and(|c| world.wars.at_war(owner.raw(), c.raw()));
    world.logistics.transit.paradrops.push(ParaDrop {
        division,
        drop_day: day,
        org_mark,
        drop_hour,
        target: if contested { target } else { NO_HOP },
        supply_grace_until_hour,
    });
    world.logistics.transit.paradrops.sort_by_key(|p| p.division);
    ensure_airborne_battle_front(world);
}

/// Put the division at `index` down on `target` with `org` organisation, out of supply debt when the
/// drop gives it a grace period. Returns the organisation it landed with, or None when it is gone.
fn set_down_in(m: &mut LandingMut, index: usize, target: u32, org: i32, grace: bool) -> Option<i32> {
    let d = m.divisions.get_mut(index)?;
    d.loc = target;
    d.next = NO_HOP;
    d.progress_m = 0;
    d.manual = true;
    d.order = NO_HOP;
    d.order_slot = NO_SLOT;
    d.front = aoww_types::CountryId(NONE);
    d.entrenchment = 0;
    d.planning = 0;
    d.org = org;
    if grace {
        d.supply_lack = 0;
    }
    Some(d.org)
}

/// Movement emits permanent leg identities before the physical casualty
/// consumer. Fuel is already reserved; this phase never bills it again.
pub fn advance_airborne_flights(world: &mut World, host: &dyn NavalAirHost, hour: u64) {
    while let Some(event) = next_airborne_flight_event(world, host, hour) {
        if event.kind == 3 {
            host.diag(&format!("airborne flight stranded: flight={} wing={:?} province={}", event.flight, event.wing, event.from));
            continue;
        }
        if event.kind == 2 {
            if event.result == 1
                && !event.arrived
                && let Some(history) = world.air.airborne_runtime.history.iter().find(|h| h.id == event.flight).cloned()
            {
                apply_paradrop_cargo_damage(world, host, history.division, history.target, 1.0, 0.0);
            }
            continue;
        }
        let Some(flight) = world.air.airborne_runtime.flights.iter().find(|f| f.id == event.flight).cloned() else {
            continue;
        };
        if event.kind == 4 {
            if let Some(id) = event.wing
                && let Some(actor) = flight.wings.iter().find(|w| w.wing == id)
                && let Some(wing) = world.air.wings.iter_mut().find(|w| w.id == id && w.owner == flight.owner)
            {
                wing.base_state = actor.return_base;
            }
            continue;
        }
        if event.kind == 5 {
            let departed = flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed as u64).sum::<u64>();
            let clean = |value: f32| (value as f64 * 1_000_000.0).round() / 1_000_000.0;
            accrue_air_field_experience(
                world,
                host,
                CountryId(flight.owner),
                departed as f64
                    * clean(world.st.defines.air_paradrop_experience_scale)
                    * clean(world.st.defines.air_field_experience_factor)
                    * (1.0 + clean(world.countries.country_mods.get(flight.owner as usize).map_or(0.0, |m| m.air_experience_factor)))
                        .max(0.0),
            );
            continue;
        }
        if event.kind == 0 {
            let Some(wing_id) = event.wing else {
                continue;
            };
            let Some(actor) = flight.wings.iter().find(|w| w.wing == wing_id) else {
                continue;
            };
            let Some(wing) = world.air.wings.iter().find(|w| w.id == wing_id && w.owner == flight.owner).cloned() else {
                continue;
            };
            let interval = air_combat_interval(world, AirMission::Interception).max(1);
            let window = hour / interval * interval;
            let provinces = [event.from as usize, event.to as usize];
            let mut zones = provinces.into_iter().filter_map(|p| world.st.prov_air_zone.get(p).copied()).collect::<Vec<_>>();
            zones.sort_unstable();
            zones.dedup();
            zones.retain(|zone| !actor.encounters.iter().any(|e| e.zone == *zone && e.window == window));
            if !zones.is_empty() {
                let Some(batches) = airborne_survivor_batches(world, host, &wing, actor) else {
                    continue;
                };
                let path = if event.returning { &actor.return_path } else { &actor.outbound };
                let km = path.length_mm.get(actor.leg as usize).copied().unwrap_or(0) as f64 / 1_000_000.0;
                let salt = aoww_types::rng::roll(Stream::TransportFlight, &[event.flight, event.sequence, window]);
                let batch_structs = batches
                    .iter()
                    .map(|&(model, planes, stats)| crate::transport_planes::TransportFlightBatch {
                        model,
                        planes,
                        stats,
                        fighter_lost: 0,
                        aa_lost: 0,
                    })
                    .collect();
                let (damage, budget) = crate::transport_planes::transport_interception_batches_budget(
                    world,
                    host,
                    &wing,
                    batch_structs,
                    &provinces,
                    &zones,
                    km * world.st.defines.naval_range_to_ingame_distance as f64,
                    actor.interception_budget_micro as f64 / 1_000_000.0,
                    salt,
                );
                let losses: Vec<_> = damage.batches.into_iter().map(|b| (b.model, b.fighter_lost, b.aa_lost)).collect();
                let disruption = damage.outcome.disruption;
                if !commit_airborne_interception(world, host, CountryId(wing.owner), wing.id, &losses) {
                    continue;
                }
                if let Some(actor) = world
                    .air
                    .airborne_runtime
                    .flights
                    .iter_mut()
                    .find(|f| f.id == event.flight)
                    .and_then(|f| f.wings.iter_mut().find(|w| w.wing == wing_id))
                {
                    for &(model, fighter_lost, aa_lost) in &losses {
                        if let Some(record) = actor.batches.iter_mut().find(|r| r.model == model) {
                            record.survived = record.survived.saturating_sub(fighter_lost + aa_lost);
                        }
                    }
                    actor.disruption = aoww_types::cast::f64_to_u32(
                        (1_000_000.0 - (1_000_000 - actor.disruption) as f64 * (1.0 - disruption as f64 / 1_000_000.0))
                            .round()
                            .clamp(0.0, 1_000_000.0),
                    );
                    actor.interception_budget_micro = aoww_types::cast::f64_to_u64((budget * 1_000_000.0).round().max(0.0));
                    actor.encounters.extend(zones.into_iter().map(|zone| AirborneEncounter { zone, window }));
                    actor.encounters.sort_by_key(|e| (e.zone, e.window));
                }
            }
            // Fighter casualties consume this leg's physical plane budget
            // first. A previously encountered air zone can still contain a
            // new state's AA battery, so empty fighter zones do not skip AA.
            apply_airborne_route_aa(world, host, event.flight, event.wing, &[event.from, event.to], hour);
            continue;
        }
        let Some(index) = world.divisions.iter().position(|d| d.id == flight.division && d.owner == flight.owner) else {
            continue;
        };
        let Some(div) = world.divisions.get(index) else {
            continue;
        };
        let aa = paradrop_modifiers_for_target(world, host, div, flight.target, hour).map(|m| m.paratrooper_aa_defense);
        let Some(aa) = aa else {
            continue;
        };
        let _ = aa;
        // Arrival shares the route encounter identity, so crossing the
        // target state and landing there cannot charge AA twice per window.
        apply_airborne_route_aa(world, host, event.flight, None, &[flight.target], hour);
        let Some(current) = world.air.airborne_runtime.flights.iter().find(|f| f.id == event.flight).cloned() else {
            continue;
        };
        let departed = current.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed as u64).sum::<u64>();
        let survived = current.wings.iter().flat_map(|w| &w.batches).map(|b| b.survived as u64).sum::<u64>();
        let disrupted = current
            .wings
            .iter()
            .map(|w| w.batches.iter().map(|b| b.survived as u64).sum::<u64>() as f64 * w.disruption as f64 / 1_000_000.0)
            .sum::<f64>();
        let delivered = aoww_types::cast::f64_to_u32((survived as f64 - disrupted).floor().max(0.0));
        complete_airborne_landing(
            world,
            host,
            CountryId(current.owner),
            current.division,
            current.target,
            hour,
            1.0 - survived as f64 / departed.max(1) as f64,
            disrupted / departed.max(1) as f64,
        );
        if let Some(record) = world.air.airborne_runtime.flights.iter_mut().find(|f| f.id == event.flight) {
            record.delivered = delivered;
            record.result = if survived == 0 { 1 } else { 0 };
        }
    }
}

pub fn apply_airborne_route_aa(world: &mut World, host: &dyn NavalAirHost, id: u64, wing_id: Option<u32>, provinces: &[u32], hour: u64) {
    let Some(flight) = world.air.airborne_runtime.flights.iter().find(|f| f.id == id).cloned() else {
        return;
    };
    let Some(division) = world.divisions.iter().find(|d| d.id == flight.division && d.owner == flight.owner) else {
        return;
    };
    // Retain the existing validated division/target defensive composition.
    // Only the hostile AA source changes to the actual traversed state.
    let Some(defense) = paradrop_modifiers_for_target(world, host, division, flight.target, hour).map(|m| m.paratrooper_aa_defense) else {
        host.diag(&format!("airborne route AA unresolved: flight={id}"));
        return;
    };
    let interval = air_combat_interval(world, AirMission::Interception).max(1);
    let window = hour / interval * interval;
    let mut states = provinces.iter().filter_map(|&p| aoww_world::state_of_province(world, p).map(|s| (s, p))).collect::<Vec<_>>();
    states.sort_unstable();
    states.dedup_by_key(|x| x.0);
    for actor in flight.wings.iter().filter(|w| wing_id.is_none_or(|id| w.wing == id)) {
        for &(state, province) in &states {
            let Ok(state) = u16::try_from(state) else {
                continue;
            };
            if actor.aa_encounters.iter().any(|e| e.state == state && e.window == window) {
                continue;
            }
            let Some(current) = world
                .air
                .airborne_runtime
                .flights
                .iter()
                .find(|f| f.id == id)
                .and_then(|f| f.wings.iter().find(|w| w.wing == actor.wing))
                .cloned()
            else {
                continue;
            };
            let Some(wing) = world.air.wings.iter().find(|w| w.id == actor.wing && w.owner == flight.owner).cloned() else {
                continue;
            };
            let Some(batches) = airborne_survivor_batches(world, host, &wing, &current) else {
                continue;
            };
            let mut damage = crate::transport_planes::TransportFlight {
                outcome: crate::transport_planes::TransportSortie {
                    wing: wing.id,
                    owner: wing.owner,
                    day: world.day,
                    sorties: batches.iter().map(|b| b.1).sum(),
                    survived: batches.iter().map(|b| b.1).sum(),
                    ..Default::default()
                },
                batches: batches
                    .iter()
                    .map(|&(model, planes, stats)| crate::transport_planes::TransportFlightBatch {
                        model,
                        planes,
                        stats,
                        fighter_lost: 0,
                        aa_lost: 0,
                    })
                    .collect(),
            };
            crate::transport_planes::paradrop_static_aa(world, &wing, province, defense, &mut damage);
            let losses: Vec<_> = damage.batches.into_iter().map(|b| (b.model, b.fighter_lost, b.aa_lost)).collect();
            if !commit_airborne_interception(world, host, CountryId(wing.owner), wing.id, &losses) {
                continue;
            }
            if let Some(record) = world
                .air
                .airborne_runtime
                .flights
                .iter_mut()
                .find(|f| f.id == id)
                .and_then(|f| f.wings.iter_mut().find(|w| w.wing == actor.wing))
            {
                for &(model, _fighter_lost, aa_lost) in &losses {
                    if let Some(held) = record.batches.iter_mut().find(|b| b.model == model) {
                        held.survived = held.survived.saturating_sub(aa_lost);
                    }
                }
                record.aa_encounters.push(AirborneAaEncounter { state, window });
                record.aa_encounters.sort_by_key(|e| (e.state, e.window));
            }
        }
    }
}

fn airborne_survivor_batches(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    actor: &AirborneWing,
) -> Option<Vec<(Option<u32>, u32, AirStats)>> {
    actor
        .batches
        .iter()
        .filter(|b| b.survived > 0)
        .map(|b| {
            let stat = |key, legacy| {
                aircraft_batch_property(w, host, wing, b.model, key)
                    .or_else(|| (b.model.is_none() && w.st.equipment.is_empty()).then_some(legacy))
            };
            Some((
                b.model,
                b.survived,
                AirStats {
                    attack: 0.0,
                    defence: aoww_types::cast::f64_to_f32(stat("air_defence", AirStats::NEUTRAL.defence as f64)?),
                    agility: aoww_types::cast::f64_to_f32(stat("air_agility", AirStats::NEUTRAL.agility as f64)?),
                    speed: aoww_types::cast::f64_to_f32(stat("maximum_speed", 400.0)?),
                },
            ))
        })
        .collect()
}

fn commit_airborne_interception(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    wing: u32,
    losses: &[(Option<u32>, u32, u32)],
) -> bool {
    let map = losses
        .iter()
        .filter_map(|&(model, fighter_lost, aa_lost)| {
            let n = fighter_lost + aa_lost;
            (n > 0).then_some(((owner.raw(), wing, model), n))
        })
        .collect::<BTreeMap<_, _>>();
    crate::carrier_battle::apply_physical_air_losses(w, host, &map)
}

/// Separate original equipment/manpower/strength divisors are blended over
/// the lost/disrupted cargo shares. This engine stores personnel in strength,
/// so the worse personnel/strength fraction is its representable result.
pub fn apply_paradrop_cargo_damage(w: &mut World, host: &dyn NavalAirHost, division: u32, target: u32, lost: f64, disrupted: f64) {
    let defines = &w.st.defines;
    let lost = lost.clamp(0.0, 1.0);
    // Native PARACHUTE_DISRUPTED_AA_PENALTY scales state AA strength.
    // Its closed-source composition is unknown: amplify only cargo that
    // was actually disrupted, conserving the surviving cargo share. This
    // does not invent additional AA hits or another aircraft loss event.
    let aa = w
        .divisions
        .iter()
        .find(|d| d.id == division)
        .and_then(|d| {
            let state = aoww_world::state_of_province(w, target)?;
            (state < w.st.states.len()
                && w.controller.get(target as usize).is_some_and(|&c| w.wars.at_war(d.owner.raw(), c.raw()))
                && w.wars.at_war(d.owner.raw(), crate::state_holder(w, state)))
            .then(|| state_aa_strength(w, state))
        })
        .unwrap_or(0.0);
    let disrupted = disrupted * (1.0 + aa * defines.parachute_disrupted_aa_penalty.max(0.0) as f64);
    let disrupted = disrupted.clamp(0.0, 1.0 - lost);
    if lost == 0.0 && disrupted == 0.0 {
        return;
    }
    let noise =
        (aces::roll(Stream::Paradrop, w.day, division as u64, 0x7A4A_CA40) * 2.0 - 1.0) * defines.parachute_penalty_randomness as f64;
    let retain = |failed: f32, hit: f32| {
        let after = 1.0 - lost - disrupted + lost / (failed as f64).max(1.0) + disrupted / (hit as f64).max(1.0);
        (1.0 - (1.0 - after) * (1.0 + noise)).clamp(0.0, 1.0)
    };
    let equipment = retain(defines.parachute_failed_equipment_div, defines.parachute_disrupted_equipment_div);
    let manpower = retain(defines.parachute_failed_manpower_div, defines.parachute_disrupted_manpower_div);
    let strength = retain(defines.parachute_failed_strength_div, defines.parachute_disrupted_strength_div);
    let personnel = manpower.min(strength);
    let Some(pos) = w.divisions.iter().position(|d| d.id == division) else { return };
    if !keep_personnel_in(&mut split_landing(w), pos, personnel) {
        return;
    }
    host.reconcile_equipment_deficits(w);
    host.reconcile_named_divisions(w);
    let Some(div_ref) = w.divisions.get(pos) else { return };
    let held = host.division_equipment_held(w, div_ref);
    // Personnel loss already shrinks the issued equipment. Charge only the
    // additional equipment-specific loss, never both channels twice.
    let extra = if personnel > 0.0 { (1.0 - equipment / personnel).clamp(0.0, 1.0) } else { 0.0 };
    for (kind, count) in held.into_iter().enumerate() {
        let n = aoww_types::cast::f64_to_i64((count as f64 * extra).round());
        host.lose_division_equipment_reconciled(w, division, kind, n);
    }
}

/// Keep `personnel` of the strength of the division at `index`, at least 1; false when it is gone.
fn keep_personnel_in(m: &mut LandingMut, index: usize, personnel: f64) -> bool {
    let Some(d) = m.divisions.get_mut(index) else {
        return false;
    };
    d.strength = aoww_types::cast::f64_to_i32((d.strength as f64 * personnel).round().max(1.0));
    true
}

fn air_preparation_required_work(w: &World) -> u64 {
    (w.st.defines.air_invasion_prepare_days as u64).saturating_mul(24_000_000)
}

fn air_preparation_rate_at(w: &World, host: &dyn NavalAirHost, owner: CountryId, divisions: &[u32], hour: u64) -> u64 {
    air_preparation_rate_for_target(w, host, owner, divisions, hour, None)
}

fn air_preparation_rate_for_target(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    divisions: &[u32],
    hour: u64,
    target: Option<u32>,
) -> u64 {
    // Native -0.05 is a preparation-time reduction. Converting it into
    // incremental unmodified-hour work avoids repricing already elapsed hours.
    // The mixed-command slowest member and reciprocal composition are estimates.
    let country = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.air_invasion_preparation);
    let mut factor = None;
    for d in w.divisions.iter().filter(|d| d.owner == owner && d.strength > 0 && divisions.contains(&d.id)) {
        let mods = if let Some(target) = target {
            let Some(mods) = paradrop_modifiers_for_target(w, host, d, target, hour) else {
                return 0;
            };
            mods
        } else {
            paradrop_modifiers_at(w, host, d, hour)
        };
        factor = Some(factor.map_or(mods.air_invasion_preparation, |old: f32| old.max(mods.air_invasion_preparation)));
    }
    let factor = factor.unwrap_or(country);
    let time = (1.0 + factor as f64).max(0.0);
    if time == 0.0 {
        return u64::MAX;
    }
    aoww_types::cast::f64_to_u64((1_000_000.0 / time).floor().clamp(0.0, u64::MAX as f64))
}

fn air_preparation_remaining_days(w: &World, work: u64, rate: u64) -> u16 {
    let remaining = air_preparation_required_work(w).saturating_sub(work);
    if remaining == 0 || rate == u64::MAX {
        return 0;
    }
    if rate == 0 {
        return u16::MAX;
    }
    aoww_types::cast::to_u16(remaining.div_ceil(rate).div_ceil(24).min(u16::MAX as u64))
}

/// Called by the real hourly driver and daily reconciliation.
/// Repeated calls at the same hour never add preparation twice.
pub fn advance_air_invasion_preparation(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    let required = air_preparation_required_work(w);
    let updates: Vec<_> = w
        .air
        .invasions
        .iter()
        .map(|plan| {
            let mut clock = plan.clock;
            if hour <= clock.last_hour {
                return (clock, plan.days_left);
            }
            if plan.days_left == 0 {
                clock.last_hour = hour;
                return (clock, 0);
            }
            let mut boundaries = vec![clock.last_hour, hour];
            for r in &w.army_command.army_ability_activations {
                for boundary in [r.started_hour, r.expires_hour] {
                    if boundary > clock.last_hour && boundary < hour {
                        boundaries.push(boundary);
                    }
                }
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            for pair in boundaries.windows(2) {
                let &[h0, h1] = pair else { continue };
                let rate = air_preparation_rate_for_target(w, host, CountryId(plan.owner), &plan.divisions, h0, Some(plan.target));
                clock.work = clock.work.saturating_add((h1 - h0).saturating_mul(rate)).min(required);
            }
            clock.last_hour = hour;
            let days = air_preparation_remaining_days(
                w,
                clock.work,
                air_preparation_rate_for_target(w, host, CountryId(plan.owner), &plan.divisions, hour, Some(plan.target)),
            );
            (clock, days)
        })
        .collect();
    for (plan, (clock, days)) in w.air.invasions.iter_mut().zip(updates) {
        plan.clock = clock;
        plan.days_left = days;
    }
}

pub fn designate_airborne_transports(world: &mut World, owner: CountryId, plan: u32, wings: &[u32]) -> Result<(), ParadropCommandError> {
    validate_airborne_transport_selection(world, owner, plan, wings)?;
    let Some(pos) = world.air.invasions.iter().position(|p| p.id == plan && p.owner == owner) else {
        return Err(ParadropCommandError::NotFound("airborne plan is missing"));
    };
    let mut ids = wings.to_vec();
    ids.sort_unstable();
    ids.dedup();
    if ids.iter().any(|id| !world.air.wings.iter().any(|w| w.id == *id && w.owner == owner && w.wing_type == AirWingType::Transport)) {
        return Err(ParadropCommandError::Invalid("designated transport wing is missing or foreign"));
    }
    if let Some(inv) = world.air.invasions.get_mut(pos) {
        inv.selected_wings = ids;
    }
    Ok(())
}

/// Daily cleanup only; hourly movement applies regain before the org cap.
pub fn tick_paradrops(world: &mut World, host: &dyn NavalAirHost) {
    if !world.air.invasions.is_empty() {
        advance_air_invasion_preparation(world, host, world.day.saturating_add(1) as u64 * 24);
        let divisions = &world.divisions;
        for p in &mut world.air.invasions {
            p.divisions.retain(|&id| divisions.iter().any(|d| d.id == id && d.owner == p.owner && d.strength > 0));
        }
        world.air.invasions.retain(|p| !p.divisions.is_empty());
    }
    if world.logistics.transit.paradrops.is_empty() && world.logistics.transit.lifts.is_empty() {
        return;
    }
    let day = world.day;
    let hour = day.saturating_add(1).saturating_mul(24);
    let duration = world.st.defines.parachute_regain_hours.max(world.st.defines.paradrop_hours);
    let divisions = &world.divisions;
    let controller = &world.controller;
    let wars = &world.wars;
    world.logistics.transit.paradrops.retain_mut(|p| {
        let Some(d) = divisions.iter().find(|d| d.id == p.division && d.strength > 0) else { return false };
        if p.target != NO_HOP
            && (d.loc != p.target || !controller.get(d.loc as usize).is_some_and(|&c| wars.at_war(d.owner.raw(), c.raw())))
        {
            p.target = NO_HOP;
        }
        p.org_mark = d.org;
        p.target != NO_HOP || hour < p.drop_hour.saturating_add(duration) || hour < p.supply_grace_until_hour
    });
    let wings = &world.air.wings;
    world.logistics.transit.lifts.retain(|l| l.until_day > day && wings.iter().any(|w| w.id == l.wing));
}

pub fn state_paradrops(world: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(&mut world.logistics.transit.paradrops);
    b.vec(&mut world.logistics.transit.lifts);
    if !b.writing()
        && (world.logistics.transit.paradrops.windows(2).any(|p| matches!(p, [a, b] if a.division >= b.division))
            || world.logistics.transit.paradrops.iter().any(|p| {
                p.drop_day > world.day
            // Actual flight arrival may be any hour of its recorded day.
            // The day bound and matching quotient still reject future dates.
            || p.drop_hour / 24 != p.drop_day
            || !(0..=FULL).contains(&p.org_mark)
            || p.supply_grace_until_hour!=0&&p.supply_grace_until_hour<=p.drop_hour
            || (p.target != NO_HOP && (p.target as usize >= world.controller.len()
                || !world.st.is_land(p.target as usize)))
            }))
    {
        b.fail("invalid paradrop hourly state");
    }
    b.vec(&mut world.air.invasions);
    if world.air.invasions.iter().any(|p| p.selected_wings.windows(2).any(|w| matches!(w, [a, b] if a >= b))) {
        b.fail("invalid designated airborne transport ids");
    }
    if world.air.invasions.iter().any(|p| {
        let clock = p.clock;
        clock.last_hour > host.army_ability_hour(world)
            || clock.work > air_preparation_required_work(world)
            || (p.days_left == 0) != (clock.work == air_preparation_required_work(world))
    }) {
        b.fail("invalid airborne preparation clock");
    }
}

pub fn paradrop_modifiers_at(
    w: &World,
    host: &dyn NavalAirHost,
    division: &aoww_world::types::Division,
    hour: u64,
) -> aoww_data::modifiers::CountryMods {
    let mut mods = w.countries.country_mods.get(division.owner.index()).copied().unwrap_or_default();
    let keys = [
        "paratrooper_weight_factor",
        "extra_paratrooper_supply_grace",
        "paradrop_organization_factor",
        "paratrooper_aa_defense",
        "air_invasion_preparation",
    ];
    crate::naval_invasion::add_assigned_army_modifiers(w, host, &mut mods, division, &keys);
    host.add_active_army_ability_modifiers(w, &mut mods, division, &keys, hour);
    host.add_deployed_hq_modifiers(w, &mut mods, division, &keys, hour);
    mods
}

pub fn paradrop_modifiers_for_target(
    w: &World,
    host: &dyn NavalAirHost,
    division: &aoww_world::types::Division,
    target: u32,
    hour: u64,
) -> Option<aoww_data::modifiers::CountryMods> {
    let state = aoww_world::state_of_province(w, target)?;
    let mut mods = paradrop_modifiers_at(w, host, division, hour);
    for key in [
        "paratrooper_weight_factor",
        "extra_paratrooper_supply_grace",
        "paradrop_organization_factor",
        "paratrooper_aa_defense",
        "air_invasion_preparation",
    ] {
        let Some(value) = host.state_scope_modifier_value(w, division.owner, state, key) else {
            host.diag(&format!("unresolved paradrop modifier: state={state} division={} key={key}", division.id));
            return None;
        };
        mods.add(key, aoww_types::cast::f64_to_f32(value));
    }
    Some(mods)
}
