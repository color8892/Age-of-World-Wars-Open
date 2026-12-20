//! Saved physical airborne flights and permanent outcomes (v165).
//! Route, time and XP composition are policy choices, not hidden vanilla data.
use crate::NavalAirHost;
use crate::air_operations::air_mission_assessment;
use crate::aircraft_designs::{aircraft_batch_property, aircraft_sorties_at, aircraft_wing_batches};
use aoww_types::CountryId;
use aoww_world::World;
pub use aoww_world::state::airborne_flight::{
    AirborneAaEncounter, AirborneBatch, AirborneEncounter, AirborneFlight, AirborneOutcome, AirbornePath, AirborneWing,
};
use aoww_world::types::{AirMission, AirWingType};
use std::collections::{BTreeMap, BTreeSet};
pub const FLIGHT_MICRO: u64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirborneEvent {
    pub flight: u64,
    pub wing: Option<u32>,
    pub sequence: u64,
    pub hour: u64,
    /// 0 new leg encounter, 1 delivery, 2 completed return, 3 stranded diagnostic,
    /// 4 actual individual return-airport arrival, 5 accepted flight departure.
    pub kind: u8,
    pub returning: bool,
    pub arrived: bool,
    pub from: u32,
    pub to: u32,
    pub departed: u32,
    pub delivered: u32,
    pub result: u8,
}

/// An ordered line through the real pixel map, with distance distributed
/// along its travel order. Coverage's sorted supercover is never a route.
pub fn airborne_ordered_path(w: &World, host: &dyn NavalAirHost, owner: CountryId, from: u32, to: u32) -> Result<AirbornePath, String> {
    let map = &w.st.map;
    let (Some(&a), Some(&b)) = (map.centroid.get(from as usize), map.centroid.get(to as usize)) else {
        return Err("invalid airborne endpoints".into());
    };
    airborne_path_positions(w, host, owner, from, to, a, b)
}

fn airborne_path_positions(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    from: u32,
    to: u32,
    a: (f32, f32),
    b: (f32, f32),
) -> Result<AirbornePath, String> {
    let map = &w.st.map;
    if from as usize >= map.num_provinces() || to as usize >= map.num_provinces() {
        return Err("invalid airborne endpoints".into());
    }
    if from == to {
        return Ok(AirbornePath { provinces: vec![from], length_mm: vec![] });
    }
    let mut dx = (b.0 - a.0) as f64;
    let dy = (b.1 - a.1) as f64;
    if map.width > 0 {
        if dx > map.width as f64 / 2.0 {
            dx -= map.width as f64;
        }
        if dx < -(map.width as f64 / 2.0) {
            dx += map.width as f64;
        }
    }
    let distance = (dx.hypot(dy) * aoww_data::map::KM_PER_PIXEL * FLIGHT_MICRO as f64).round();
    if !distance.is_finite() || distance < 0.0 || distance >= u64::MAX as f64 {
        return Err("invalid airborne distance".into());
    }
    let total = aoww_types::cast::f64_to_u64(distance).max(1);
    let mut path = AirbornePath { provinces: vec![from], length_mm: Vec::new() };
    if !map.pixels.is_empty() {
        if map.width.checked_mul(map.height) != Some(map.pixels.len()) || map.width == 0 {
            return Err("invalid airborne pixel map".into());
        }
        let mut cuts = vec![0.0, 1.0];
        for (start, delta) in [(a.0 as f64, dx), (a.1 as f64, dy)] {
            if delta == 0.0 {
                continue;
            }
            for grid in aoww_types::cast::f64_to_i64(start.min(start + delta).floor())
                ..=aoww_types::cast::f64_to_i64(start.max(start + delta).ceil())
            {
                let t = (grid as f64 - start) / delta;
                if t > 0.0 && t < 1.0 {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        let mut previous = 0u64;
        for pair in cuts.windows(2) {
            let &[c0, c1] = pair else { continue };
            let t = (c0 + c1) / 2.0;
            let x = aoww_types::cast::to_usize(
                aoww_types::cast::f64_to_i64((a.0 as f64 + dx * t).floor()).rem_euclid(aoww_types::cast::to_i64(map.width)),
            );
            let y = aoww_types::cast::f64_to_i64((a.1 as f64 + dy * t).floor());
            if y < 0 || y >= aoww_types::cast::to_i64(map.height) {
                return Err("airborne path leaves map".into());
            }
            let Some(&prov_raw) = map.pixels.get(aoww_types::cast::to_usize(y) * map.width + x) else {
                return Err("airborne path leaves map".into());
            };
            let province = prov_raw as u32;
            if province as usize >= map.num_provinces() {
                return Err("unknown airborne province".into());
            }
            if path.provinces.last() != Some(&province) {
                let at = aoww_types::cast::f64_to_u64((c0 * total as f64).round());
                path.length_mm.push(at.saturating_sub(previous).max(1));
                path.provinces.push(province);
                previous = at;
            }
        }
        if path.provinces.last() != Some(&to) {
            path.length_mm.push(total.saturating_sub(previous).max(1));
            path.provinces.push(to);
        } else if let Some(last) = path.length_mm.last_mut() {
            *last = last.saturating_add(total.saturating_sub(previous));
        }
    } else {
        path.provinces.push(to);
        path.length_mm.push(total);
    }
    if !path.valid(map.num_provinces()) || !airborne_path_allowed(w, host, owner, &path) {
        return Err("airborne route is not currently legal".into());
    }
    Ok(path)
}

fn airborne_path_allowed(world: &World, host: &dyn NavalAirHost, owner: CountryId, path: &AirbornePath) -> bool {
    let enemies =
        (0..world.st.n_countries).map(|c| aoww_types::cast::to_u16(c)).filter(|&c| world.wars.at_war(owner.raw(), c)).collect::<Vec<_>>();
    let zones = path.provinces.iter().filter_map(|&p| world.st.prov_air_zone.get(p as usize).copied()).collect::<BTreeSet<_>>();
    zones.iter().all(|&zone| {
        if zone as usize >= world.st.num_air_zones {
            return false;
        }
        let (mut friendly, mut hostile) = (0u64, 0u64);
        for wing in world.air.wings.iter().filter(|w| w.wing_type == AirWingType::Fighter && w.target_zone == Some(zone)) {
            let assessment = air_mission_assessment(world, host, wing);
            let sorties = path
                .provinces
                .iter()
                .filter(|&&p| world.st.prov_air_zone.get(p as usize).copied() == Some(zone))
                .map(|&p| aircraft_sorties_at(world, host, wing, p as usize).min(assessment.sorties))
                .max()
                .unwrap_or(0) as u64;
            let force = match wing.mission {
                AirMission::AirSuperiority => sorties,
                AirMission::Interception => sorties / 2,
                _ => continue,
            };
            if world.wars.at_war(owner.raw(), wing.owner) {
                hostile += force;
            } else if wing.owner == owner
                || host.is_ally(world, owner, CountryId(wing.owner)) && enemies.iter().any(|&e| world.wars.at_war(wing.owner, e))
            {
                friendly += force;
            }
        }
        hostile == 0
            || aoww_types::cast::f64_to_f32(friendly as f64 / (friendly + hostile) as f64)
                >= world.st.defines.paradrop_air_superiority_ratio
    })
}

pub fn initialize_airborne_flight_paths(world: &World, host: &dyn NavalAirHost, flight: &mut AirborneFlight) -> Result<(), String> {
    let mut candidate = flight.clone();
    let mut reserve = 0u64;
    if candidate
        .wings
        .iter()
        .flat_map(|w| &w.batches)
        .try_fold(0u64, |n, b| n.checked_add(b.departed as u64))
        .is_none_or(|n| n > u32::MAX as u64)
    {
        return Err("airborne plane budget overflow".into());
    }
    for actor in &mut candidate.wings {
        let wing = world
            .air
            .wings
            .iter()
            .find(|w| w.id == actor.wing && w.owner == candidate.owner && w.base_state == actor.base)
            .ok_or("actual transport wing is missing")?;
        if !crate::transport_planes::transport_base_available(world, host, wing) {
            return Err("transport airport unavailable".into());
        }
        let airport = aoww_world::shared_reads::air_base_location_static(&world.st, actor.base as usize)
            .ok_or("transport airport has no physical location")?;
        let origin = airport.province;
        let target_position = *world.st.map.centroid.get(candidate.target as usize).ok_or("airborne target position unavailable")?;
        actor.outbound =
            airborne_path_positions(world, host, CountryId(candidate.owner), origin, candidate.target, airport.position, target_position)?;
        actor.return_path =
            airborne_path_positions(world, host, CountryId(candidate.owner), candidate.target, origin, target_position, airport.position)?;
        actor.return_base = actor.base;
        for batch in &mut actor.batches {
            let speed = aircraft_batch_property(world, host, wing, batch.model, "maximum_speed")
                .or_else(|| (batch.model.is_none() && world.st.equipment.is_empty()).then_some(400.0))
                .ok_or("actual transport speed unavailable")?;
            let fuel = aircraft_batch_property(world, host, wing, batch.model, "fuel_consumption")
                .or_else(|| {
                    (batch.model.is_none() && world.st.equipment.is_empty()).then_some(world.st.defines.transport_plane_fuel as f64)
                })
                .ok_or("actual transport fuel unavailable")?;
            let clean = |v: f64| (v * FLIGHT_MICRO as f64).round() / FLIGHT_MICRO as f64;
            let rate = clean(fuel)
                * (1.0
                    + clean(
                        world.countries.country_mods.get(candidate.owner as usize).map_or(0.0, |m| m.air_fuel_consumption_factor as f64),
                    ))
                .max(0.0)
                * clean(world.st.defines.air_mission_fuel_costs.get(crate::air_transport::PARADROP_MISSION_INDEX).copied().unwrap_or(1.0)
                    as f64)
                * clean(world.st.defines.air_fuel_cost_mult as f64);
            if !speed.is_finite()
                || speed <= 0.0
                || !rate.is_finite()
                || rate < 0.0
                || speed * FLIGHT_MICRO as f64 >= u64::MAX as f64
                || rate * FLIGHT_MICRO as f64 >= u64::MAX as f64
            {
                return Err("invalid actual airborne attributes".into());
            }
            batch.speed_mm_per_hour = aoww_types::cast::f64_to_u64((speed * FLIGHT_MICRO as f64).round()).max(1);
            batch.fuel_micro_per_hour = aoww_types::cast::f64_to_u64((rate * FLIGHT_MICRO as f64).round());
        }
        actor.phase = 0;
        actor.leg = 0;
        actor.progress_mm = 0;
        actor.last_hour = candidate.started_hour;
        actor.time_left_micro = 0;
        actor.observed_leg = None;
        actor.fuel_burned_micro = 0;
        actor.fuel_remainder = 0;
        actor.fuel_budget_micro = actor
            .required(&actor.outbound, 0, 0)
            .and_then(|a| a.checked_add(actor.required(&actor.return_path, 0, 0)?))
            .ok_or("airborne fuel budget overflow")?;
        actor.interception_budget_micro = aoww_types::cast::f64_to_u64(
            (actor.batches.iter().map(|b| b.departed as u64).sum::<u64>() as f64
                * world.st.defines.air_multiplane_cap.max(0.0) as f64
                * FLIGHT_MICRO as f64)
                .round()
                .clamp(0.0, u64::MAX as f64),
        );
        reserve = reserve.checked_add(actor.fuel_budget_micro).ok_or("airborne reservation overflow")?;
    }
    candidate.fuel_paid = i64::try_from(reserve.div_ceil(FLIGHT_MICRO)).map_err(|_| "airborne fuel budget exceeds stock units")?;
    if !u64::try_from(candidate.fuel_paid).is_ok_and(|v| v <= u64::MAX / FLIGHT_MICRO) {
        return Err("airborne reservation overflow".into());
    }
    *flight = candidate;
    Ok(())
}

pub fn division_in_airborne_transit(world: &World, id: u32) -> bool {
    aoww_world::shared_reads::division_in_airborne_transit(&world.air.airborne_runtime.flights, id)
}

pub fn airborne_fuel_reservation_available(w: &World, owner: CountryId, paid: i64) -> bool {
    let c = owner.index();
    paid >= 0
        && w.pools.fuel.get(c).zip(w.air.fuel_carry.get(c)).is_some_and(|(&fuel, &carry)| {
            (u128::try_from(fuel.max(0)).unwrap_or(0) * FLIGHT_MICRO as u128).saturating_sub(carry as u128)
                >= u128::try_from(paid).unwrap_or(0) * FLIGHT_MICRO as u128
        })
}

fn emergency_airborne_return(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    w: &mut AirborneWing,
    max_topup: u64,
) -> Option<u64> {
    let old = w.active_path().clone();
    let from = *old.provinces.get(w.leg as usize)?;
    let mut bases = (0..world.st.states.len())
        .filter(|&s| crate::air_navy::is_air_base_of(world, host, s, owner))
        .filter_map(|s| {
            aoww_world::shared_reads::air_base_location_static(&world.st, s)
                .filter(|a| world.controller.get(a.province as usize).is_some_and(|&c| c == owner || host.flies_from_host(world, owner, c)))
                .map(|a| (aoww_types::cast::to_u16(s), a))
        })
        .collect::<Vec<_>>();
    bases.sort_by(|a, b| {
        (a.0 != w.base)
            .cmp(&(b.0 != w.base))
            .then_with(|| {
                aoww_world::shared_reads::raid_distance(world, from, a.1.province).total_cmp(&aoww_world::shared_reads::raid_distance(
                    world,
                    from,
                    b.1.province,
                ))
            })
            .then(a.0.cmp(&b.0))
    });
    for (base, airport) in bases {
        let mut path;
        let progress;
        if w.progress_mm > 0 {
            let next = *old.provinces.get(w.leg as usize + 1)?;
            let length = *old.length_mm.get(w.leg as usize)?;
            let Some(&next_pos) = world.st.map.centroid.get(next as usize) else {
                continue;
            };
            let Ok(tail) = airborne_path_positions(world, host, owner, next, airport.province, next_pos, airport.position) else {
                continue;
            };
            path = AirbornePath { provinces: vec![from], length_mm: vec![length] };
            path.provinces.extend(tail.provinces);
            path.length_mm.extend(tail.length_mm);
            progress = w.progress_mm;
        } else {
            let Some(&from_pos) = world.st.map.centroid.get(from as usize) else {
                continue;
            };
            let Ok(route) = airborne_path_positions(world, host, owner, from, airport.province, from_pos, airport.position) else {
                continue;
            };
            path = route;
            progress = 0;
        }
        if !airborne_path_allowed(world, host, owner, &path) {
            continue;
        }
        let required = w.required(&path, 0, progress)?;
        let burned = w.fuel_burned_micro.saturating_add(u64::from(w.fuel_remainder > 0));
        let available = w.fuel_budget_micro.saturating_sub(burned).saturating_sub(w.refunded_micro);
        let topup = required.saturating_sub(available).div_ceil(FLIGHT_MICRO);
        if topup > max_topup {
            continue;
        }
        if !airborne_fuel_reservation_available(world, owner, i64::try_from(topup).ok()?) {
            continue;
        }
        let budget = w.fuel_budget_micro.checked_add(topup.checked_mul(FLIGHT_MICRO)?)?;
        world.pools.debit_fuel(owner.index(), aoww_types::cast::to_i64(topup));
        w.return_path = std::mem::take(&mut path);
        w.return_base = base;
        w.phase = 2;
        w.leg = 0;
        w.progress_mm = progress;
        w.observed_leg = None;
        w.fuel_budget_micro = budget;
        w.failure_reported = false;
        return Some(topup);
    }
    None
}

/// Pull one permanent event at a time. The caller settles its interception
/// immediately, so physical survivors feed every subsequent leg and burn.
pub fn next_airborne_flight_event(world: &mut World, host: &dyn NavalAirHost, hour: u64) -> Option<AirborneEvent> {
    for index in 0..world.air.airborne_runtime.flights.len() {
        let mut flight = world.air.airborne_runtime.flights.remove(index);
        if hour <= flight.started_hour || hour < flight.last_hour {
            world.air.airborne_runtime.flights.insert(index, flight);
            continue;
        }
        flight.last_hour = hour;
        if !flight.arrived && !world.divisions.iter().any(|d| d.id == flight.division && d.owner == flight.owner && d.loc == flight.source)
        {
            recall_airborne_flight(&mut flight);
            flight.cancelled = true;
            flight.result = 3;
        }
        if !flight.arrived && flight.cancelled {
            recall_airborne_flight(&mut flight);
        }
        if !flight.cancelled
            && !flight.arrived
            && flight.wings.iter().all(|w| w.phase == 0)
            && (crate::paradrop::air_invasion_target_eligibility(world, CountryId(flight.owner), flight.target).is_err()
                || flight.wings.iter().any(|w| !airborne_path_allowed(world, host, CountryId(flight.owner), &w.outbound)))
        {
            recall_airborne_flight(&mut flight);
            flight.cancelled = true;
            flight.result = 3;
        }
        // A leg consumer requires the complete target modifiers. Missing
        // definitions pause this actor before any departure, movement or burn.
        if !flight.cancelled
            && world
                .divisions
                .iter()
                .find(|d| d.id == flight.division && d.owner == flight.owner)
                .is_some_and(|d| crate::paradrop::paradrop_modifiers_for_target(world, host, d, flight.target, hour).is_none())
        {
            world.air.airborne_runtime.flights.insert(index, flight);
            continue;
        }
        if !flight.cancelled
            && !flight.arrived
            && flight.next_event == 0
            && flight.wings.iter().any(|w| matches!(w.phase, 0 | 1) && w.batches.iter().any(|b| b.survived > 0))
        {
            for wing in flight.wings.iter_mut().filter(|w| w.phase == 0) {
                wing.phase = 1;
            }
            let event = AirborneEvent {
                flight: flight.id,
                wing: None,
                sequence: 0,
                hour,
                kind: 5,
                returning: false,
                arrived: false,
                from: flight.source,
                to: flight.source,
                departed: flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.survived).sum(),
                delivered: 0,
                result: 0,
            };
            flight.next_event = 1;
            world.air.airborne_runtime.flights.insert(index, flight);
            return Some(event);
        }
        for wing in &mut flight.wings {
            if wing.phase == 0 {
                wing.phase = 1;
            }
            if wing.last_hour < hour {
                wing.last_hour = hour;
                wing.time_left_micro = aoww_types::cast::to_u32(FLIGHT_MICRO);
            }
            if wing.phase == 5 {
                if let Some(topup) = emergency_airborne_return(
                    world,
                    host,
                    CountryId(flight.owner),
                    wing,
                    (u64::MAX / FLIGHT_MICRO).saturating_sub(u64::try_from(flight.fuel_paid).unwrap_or(0)),
                ) {
                    flight.fuel_paid += aoww_types::cast::to_i64(topup);
                } else {
                    wing.time_left_micro = 0;
                    continue;
                }
            }
            if wing.batches.iter().all(|b| b.survived == 0) {
                wing.phase = 3;
                wing.leg = 0;
                wing.progress_mm = 0;
                wing.observed_leg = None;
                wing.time_left_micro = 0;
                continue;
            }
            while matches!(wing.phase, 1 | 2) && wing.time_left_micro > 0 {
                let path = wing.active_path().clone();
                if wing.leg as usize >= path.length_mm.len() {
                    break;
                }
                if !airborne_path_allowed(
                    world,
                    host,
                    CountryId(flight.owner),
                    &AirbornePath {
                        provinces: path.provinces.get(wing.leg as usize..).unwrap_or_default().to_vec(),
                        length_mm: path.length_mm.get(wing.leg as usize..).unwrap_or_default().to_vec(),
                    },
                ) {
                    if let Some(topup) = emergency_airborne_return(
                        world,
                        host,
                        CountryId(flight.owner),
                        wing,
                        (u64::MAX / FLIGHT_MICRO).saturating_sub(u64::try_from(flight.fuel_paid).unwrap_or(0)),
                    ) {
                        flight.fuel_paid += aoww_types::cast::to_i64(topup);
                        if !flight.arrived {
                            flight.cancelled = true;
                            flight.result = 3;
                        }
                        continue;
                    }
                    wing.return_path = path;
                    wing.phase = 5;
                    wing.time_left_micro = 0;
                    let unused = wing
                        .fuel_budget_micro
                        .saturating_sub(wing.fuel_burned_micro.saturating_add(u64::from(wing.fuel_remainder > 0)))
                        .saturating_sub(wing.refunded_micro);
                    wing.refunded_micro = wing.refunded_micro.saturating_add(unused);
                    flight.refunded_micro = flight.refunded_micro.saturating_add(unused);
                    refund_airborne_fuel(world, CountryId(flight.owner), unused);
                    wing.failure_reported = true;
                    if !flight.arrived {
                        flight.cancelled = true;
                        flight.result = 3;
                    }
                    let event = AirborneEvent {
                        flight: flight.id,
                        wing: Some(wing.wing),
                        sequence: wing.next_event,
                        hour,
                        kind: 3,
                        returning: true,
                        arrived: flight.arrived,
                        from: wing.return_path.provinces.get(wing.leg as usize).copied().unwrap_or(0),
                        to: wing.return_path.provinces.get(wing.leg as usize).copied().unwrap_or(0),
                        departed: 0,
                        delivered: 0,
                        result: flight.result,
                    };
                    wing.next_event = wing.next_event.saturating_add(1);
                    world.air.airborne_runtime.flights.insert(index, flight);
                    return Some(event);
                }
                if wing.observed_leg != Some(wing.leg) {
                    wing.observed_leg = Some(wing.leg);
                    let event = AirborneEvent {
                        flight: flight.id,
                        wing: Some(wing.wing),
                        sequence: wing.next_event,
                        hour,
                        kind: 0,
                        returning: wing.phase == 2,
                        arrived: flight.arrived,
                        from: path.provinces.get(wing.leg as usize).copied().unwrap_or(0),
                        to: path.provinces.get(wing.leg as usize + 1).copied().unwrap_or(0),
                        departed: 0,
                        delivered: 0,
                        result: 0,
                    };
                    wing.next_event = wing.next_event.saturating_add(1);
                    world.air.airborne_runtime.flights.insert(index, flight);
                    return Some(event);
                }
                let Some(speed) = wing.speed() else {
                    wing.phase = 3;
                    break;
                };
                let Some(&length) = path.length_mm.get(wing.leg as usize) else {
                    wing.phase = 3;
                    break;
                };
                let old_time = (wing.progress_mm as u128 * FLIGHT_MICRO as u128).div_ceil(speed as u128);
                let end_time = old_time + wing.time_left_micro as u128;
                let progressed = aoww_types::cast::to_u64((end_time * speed as u128 / FLIGHT_MICRO as u128).min(length as u128));
                if progressed <= wing.progress_mm {
                    wing.time_left_micro = 0;
                    break;
                }
                let new_time = (progressed as u128 * FLIGHT_MICRO as u128).div_ceil(speed as u128);
                let used = aoww_types::cast::to_u32((new_time - old_time).min(wing.time_left_micro as u128));
                let fuel = wing.rate().unwrap_or(0) as u128 * used as u128 + wing.fuel_remainder as u128;
                wing.fuel_burned_micro =
                    wing.fuel_burned_micro.saturating_add(aoww_types::cast::to_u64((fuel / FLIGHT_MICRO as u128).min(u64::MAX as u128)));
                wing.fuel_remainder = aoww_types::cast::to_u32(fuel % FLIGHT_MICRO as u128);
                wing.time_left_micro -= used;
                wing.progress_mm = progressed;
                if wing.progress_mm == length {
                    wing.leg += 1;
                    wing.progress_mm = 0;
                    wing.observed_leg = None;
                }
            }
            if matches!(wing.phase, 1 | 2) && wing.leg as usize >= wing.active_path().length_mm.len() {
                let returning = wing.phase == 2;
                let destination = wing.active_path().provinces.last().copied().unwrap_or(flight.target);
                wing.phase = if wing.phase == 1 { 4 } else { 3 };
                wing.time_left_micro = 0;
                if wing.phase == 3 {
                    wing.leg = 0;
                    wing.progress_mm = 0;
                    wing.observed_leg = None;
                    let event = AirborneEvent {
                        flight: flight.id,
                        wing: Some(wing.wing),
                        sequence: wing.next_event,
                        hour,
                        kind: 4,
                        returning,
                        arrived: flight.arrived,
                        from: destination,
                        to: destination,
                        departed: 0,
                        delivered: 0,
                        result: flight.result,
                    };
                    wing.next_event = wing.next_event.saturating_add(1);
                    world.air.airborne_runtime.flights.insert(index, flight);
                    return Some(event);
                }
            }
        }
        if !flight.arrived
            && !flight.cancelled
            && flight.wings.iter().all(|w| matches!(w.phase, 3 | 4))
            && flight.wings.iter().any(|w| w.phase == 4)
        {
            if crate::paradrop::air_invasion_target_eligibility(world, CountryId(flight.owner), flight.target).is_err() {
                recall_airborne_flight(&mut flight);
                flight.cancelled = true;
                flight.result = 3;
                world.air.airborne_runtime.flights.insert(index, flight);
                continue;
            }
            let ready = world
                .divisions
                .iter()
                .find(|d| d.id == flight.division && d.owner == flight.owner)
                .is_some_and(|d| crate::paradrop::paradrop_modifiers_for_target(world, host, d, flight.target, hour).is_some());
            if !ready {
                world.air.airborne_runtime.flights.insert(index, flight);
                continue;
            }
            flight.arrived = true;
            flight.arrival_hour = hour;
            for wing in flight.wings.iter_mut().filter(|w| w.phase == 4) {
                wing.phase = 2;
                wing.leg = 0;
                wing.progress_mm = 0;
                wing.observed_leg = None;
                wing.time_left_micro = 0;
            }
            let event = AirborneEvent {
                flight: flight.id,
                wing: None,
                sequence: flight.next_event,
                hour,
                kind: 1,
                returning: false,
                arrived: true,
                from: flight.source,
                to: flight.target,
                departed: flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed).sum(),
                delivered: 0,
                result: 0,
            };
            flight.next_event = flight.next_event.saturating_add(1);
            world.air.airborne_runtime.flights.insert(index, flight);
            return Some(event);
        }
        if flight.wings.iter().all(|w| w.phase == 3) {
            let departed = flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed).sum();
            if !flight.arrived && !flight.cancelled {
                flight.result = 1;
            }
            let burned = flight
                .wings
                .iter()
                .fold(0u64, |n, w| n.saturating_add(w.fuel_burned_micro.saturating_add(u64::from(w.fuel_remainder > 0))));
            refund_airborne_fuel(
                world,
                CountryId(flight.owner),
                u64::try_from(flight.fuel_paid)
                    .unwrap_or(0)
                    .saturating_mul(FLIGHT_MICRO)
                    .saturating_sub(burned)
                    .saturating_sub(flight.refunded_micro),
            );
            world.air.airborne_runtime.history.push(AirborneOutcome {
                id: flight.id,
                owner: flight.owner,
                division: flight.division,
                source: flight.source,
                target: flight.target,
                started_hour: flight.started_hour,
                finished_hour: hour,
                departed,
                delivered: flight.delivered,
                result: flight.result,
            });
            world.air.airborne_runtime.history.sort_by_key(|h| h.id);
            return Some(AirborneEvent {
                flight: flight.id,
                wing: None,
                sequence: flight.next_event,
                hour,
                kind: 2,
                returning: true,
                arrived: flight.arrived,
                from: flight.target,
                to: flight.source,
                departed,
                delivered: flight.delivered,
                result: flight.result,
            });
        }
        world.air.airborne_runtime.flights.insert(index, flight);
    }
    None
}

pub fn refund_airborne_fuel(w: &mut World, owner: CountryId, micro: u64) {
    let c = owner.index();
    let (Some(fuel), Some(carry)) = (w.pools.fuel_mut(c), w.air.fuel_carry.get_mut(c)) else {
        return;
    };
    let units = micro / FLIGHT_MICRO;
    let fraction = micro % FLIGHT_MICRO;
    if fraction <= *carry as u64 {
        *fuel = fuel.saturating_add(aoww_types::cast::to_i64(units));
        *carry -= aoww_types::cast::to_u32(fraction);
    } else {
        *fuel = fuel.saturating_add(aoww_types::cast::to_i64(units) + 1);
        *carry = aoww_types::cast::to_u32(FLIGHT_MICRO + *carry as u64 - fraction);
    }
}

pub fn validate_airborne_runtime_actual(world: &World) -> bool {
    world.air.airborne_runtime.validate(world.controller.len(), world.st.n_countries, world.day as u64 * 24 + 24)
        && world.air.airborne_runtime.flights.iter().all(|f| {
            if world.alive.get(f.owner as usize) != Some(&true)
                || !(f.cancelled && f.result == 3)
                    && !world.divisions.iter().any(|d| d.id == f.division && d.owner == f.owner && (f.arrived || d.loc == f.source))
            {
                return false;
            }
            f.wings.iter().all(|w| {
                if w.base as usize >= world.st.states.len()
                    || w.return_base as usize >= world.st.states.len()
                    || w.aa_encounters.iter().any(|e| e.state as usize >= world.st.states.len())
                    || aoww_world::shared_reads::air_base_location_static(&world.st, w.base as usize).map(|a| a.province)
                        != w.outbound.provinces.first().copied()
                    || w.phase != 5
                        && aoww_world::shared_reads::air_base_location_static(&world.st, w.return_base as usize).map(|a| a.province)
                            != w.return_path.provinces.last().copied()
                {
                    return false;
                }
                let Some(actual) =
                    world.air.wings.iter().find(|a| a.id == w.wing && a.owner == f.owner && a.wing_type == AirWingType::Transport)
                else {
                    return w.batches.iter().all(|b| b.survived == 0);
                };
                let held = aircraft_wing_batches(world, actual).into_iter().collect::<BTreeMap<_, _>>();
                w.batches.iter().all(|b| b.survived <= held.get(&b.model).copied().unwrap_or(0))
            })
        })
}

/// All prospective routes and fuel differences are checked on a clone.
/// A failed top-up preserves the original route, cursor and reservation.
pub fn reroute_airborne_wing(
    world: &mut World,
    host: &dyn NavalAirHost,
    id: u64,
    wing_id: u32,
    path: AirbornePath,
    returning: bool,
) -> Result<(), String> {
    let i = world.air.airborne_runtime.flights.iter().position(|f| f.id == id).ok_or("airborne flight missing")?;
    let mut candidate = world.air.airborne_runtime.flights.get(i).ok_or("airborne flight missing")?.clone();
    let w = candidate.wings.iter_mut().find(|w| w.wing == wing_id).ok_or("airborne wing missing")?;
    if !matches!(w.phase, 1 | 2 | 5)
        || matches!(w.phase, 2 | 5) != returning
        || !path.valid(world.controller.len())
        || !airborne_path_allowed(world, host, CountryId(candidate.owner), &path)
    {
        return Err("invalid live airborne reroute".into());
    }
    let old = w.active_path();
    let from = *old.provinces.get(w.leg as usize).ok_or("airborne leg missing")?;
    let destination = if returning {
        aoww_world::shared_reads::air_base_location_static(&world.st, w.return_base as usize).map(|a| a.province)
    } else {
        Some(candidate.target)
    };
    if path.provinces.first() != Some(&from) || path.provinces.last().copied() != destination {
        return Err("reroute endpoints do not preserve actor".into());
    }
    if w.progress_mm > 0
        && (path.provinces.get(1) != old.provinces.get(w.leg as usize + 1) || path.length_mm.first() != old.length_mm.get(w.leg as usize))
    {
        return Err("reroute cannot teleport a partial leg".into());
    }
    let required = w
        .required(&path, 0, w.progress_mm)
        .and_then(|n| if returning { Some(n) } else { n.checked_add(w.required(&w.return_path, 0, 0)?) })
        .ok_or("reroute budget overflow")?;
    let burned = w.fuel_burned_micro.saturating_add(u64::from(w.fuel_remainder > 0));
    let short = required.saturating_sub(w.fuel_budget_micro.saturating_sub(burned).saturating_sub(w.refunded_micro));
    let topup = short.div_ceil(FLIGHT_MICRO);
    let c = candidate.owner as usize;
    let fuel_val = world.pools.fuel.get(c).copied().unwrap_or(0);
    let carry_val = world.air.fuel_carry.get(c).copied().unwrap_or(0);
    let available = (u128::try_from(fuel_val.max(0)).unwrap_or(0) * FLIGHT_MICRO as u128).saturating_sub(carry_val as u128);
    if topup as u128 * FLIGHT_MICRO as u128 > available {
        return Err("insufficient airborne reroute fuel; original route retained".into());
    }
    let observed = if old.provinces.get(w.leg as usize + 1) == path.provinces.get(1) && w.observed_leg.is_some() { Some(0) } else { None };
    let old_leg = w.leg as usize;
    let mut replacement = AirbornePath {
        provinces: old.provinces.get(..old_leg).unwrap_or_default().to_vec(),
        length_mm: old.length_mm.get(..old_leg).unwrap_or_default().to_vec(),
    };
    replacement.provinces.extend(path.provinces);
    replacement.length_mm.extend(path.length_mm);
    if returning {
        w.return_path = replacement;
    } else {
        w.outbound = replacement;
    }
    if w.phase == 5 {
        w.phase = 2;
        w.failure_reported = false;
    }
    w.observed_leg = observed.map(|_| w.leg);
    w.fuel_budget_micro = w
        .fuel_budget_micro
        .checked_add(topup.checked_mul(FLIGHT_MICRO).ok_or("reroute reservation overflow")?)
        .ok_or("reroute reservation overflow")?;
    let topup_i64 = i64::try_from(topup).map_err(|_| "reroute reservation overflow")?;
    candidate.fuel_paid = candidate.fuel_paid.checked_add(topup_i64).ok_or("reroute reservation overflow")?;
    if !u64::try_from(candidate.fuel_paid).is_ok_and(|v| v <= u64::MAX / FLIGHT_MICRO) {
        return Err("reroute reservation overflow".into());
    }
    world.pools.debit_fuel(c, topup_i64);
    if let Some(slot) = world.air.airborne_runtime.flights.get_mut(i) {
        *slot = candidate;
    }
    Ok(())
}

/// Retire active records before resetting country fuel/carry or live units.
/// Physical inventory removal belongs to the country lifecycle; this does
/// not invent plane losses, move cargo or reverse an accepted landing.
pub fn clear_airborne_country(world: &mut World, _host: &dyn NavalAirHost, owner: CountryId) {
    let hour = aoww_world::military_hour(world);
    let flights = std::mem::take(&mut world.air.airborne_runtime.flights);
    for flight in flights {
        if flight.owner != owner {
            world.air.airborne_runtime.flights.push(flight);
            continue;
        }
        let burned =
            flight.wings.iter().fold(0u64, |n, w| n.saturating_add(w.fuel_burned_micro.saturating_add(u64::from(w.fuel_remainder > 0))));
        let unused = u64::try_from(flight.fuel_paid.max(0))
            .unwrap_or(0)
            .saturating_mul(FLIGHT_MICRO)
            .saturating_sub(burned)
            .saturating_sub(flight.refunded_micro);
        refund_airborne_fuel(world, owner, unused);
        if flight.next_event == 0 && flight.wings.iter().all(|w| w.phase == 0) {
            world.experience.refund_command_power(owner.index(), flight.command_power_paid);
        }
        if world.air.airborne_runtime.history.binary_search_by_key(&flight.id, |h| h.id).is_err() {
            let outcome = AirborneOutcome {
                id: flight.id,
                owner: owner.raw(),
                division: flight.division,
                source: flight.source,
                target: flight.target,
                started_hour: flight.started_hour,
                finished_hour: hour.max(flight.last_hour),
                departed: flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed).sum(),
                delivered: flight.delivered,
                result: if flight.arrived { flight.result } else { 3 },
            };
            let at = world.air.airborne_runtime.history.partition_point(|h| h.id < flight.id);
            world.air.airborne_runtime.history.insert(at, outcome);
        }
    }
}

/// Pre-takeoff cancellation refunds the whole reservation. Once airborne,
/// reverse the physically flown prefix; landing results are never undone.
pub fn cancel_airborne_flight(world: &mut World, id: u64, hour: u64) -> Result<bool, String> {
    let i = world.air.airborne_runtime.flights.iter().position(|f| f.id == id).ok_or("airborne flight missing")?;
    let mut flight = world.air.airborne_runtime.flights.get(i).ok_or("airborne flight missing")?.clone();
    if flight.wings.iter().all(|w| w.phase == 0) {
        refund_airborne_fuel(
            world,
            CountryId(flight.owner),
            u64::try_from(flight.fuel_paid)
                .map_err(|_| "airborne refund overflow")?
                .checked_mul(FLIGHT_MICRO)
                .ok_or("airborne refund overflow")?,
        );
        world.experience.refund_command_power(flight.owner as usize, flight.command_power_paid);
        world.air.airborne_runtime.flights.remove(i);
        world.air.airborne_runtime.history.push(AirborneOutcome {
            id: flight.id,
            owner: flight.owner,
            division: flight.division,
            source: flight.source,
            target: flight.target,
            started_hour: flight.started_hour,
            finished_hour: hour.max(flight.started_hour),
            departed: flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed).sum(),
            delivered: 0,
            result: 2,
        });
        world.air.airborne_runtime.history.sort_by_key(|h| h.id);
        return Ok(true);
    }
    recall_airborne_flight(&mut flight);
    flight.cancelled = true;
    if !flight.arrived {
        flight.result = 2;
    }
    if let Some(slot) = world.air.airborne_runtime.flights.get_mut(i) {
        *slot = flight;
    }
    Ok(false)
}
fn recall_airborne_flight(flight: &mut AirborneFlight) {
    for w in &mut flight.wings {
        if matches!(w.phase, 2 | 3 | 5) {
            continue;
        }
        if w.phase == 0 {
            w.phase = 3;
            w.leg = 0;
            w.progress_mm = 0;
        } else if w.phase == 1 {
            let end = (w.leg as usize + 1).min(w.outbound.provinces.len().saturating_sub(1));
            let provinces = w.outbound.provinces.get(..=end).unwrap_or_default().iter().rev().copied().collect::<Vec<_>>();
            let lengths = w.outbound.length_mm.get(..end).unwrap_or_default().iter().rev().copied().collect::<Vec<_>>();
            let progress = lengths.first().copied().unwrap_or(0).saturating_sub(w.progress_mm);
            w.return_path = AirbornePath { provinces, length_mm: lengths };
            w.phase = 2;
            w.leg = 0;
            w.progress_mm = progress;
            w.observed_leg = None;
            if w.return_path.length_mm.first() == Some(&w.progress_mm) {
                w.leg = 1;
                w.progress_mm = 0;
            }
        } else if w.phase == 4 {
            w.phase = 2;
            w.leg = 0;
            w.progress_mm = 0;
            w.observed_leg = None;
        }
        w.time_left_micro = 0;
    }
}
