//! Physical daily air flights, local training and per-wing pilot XP (v152–153).
use crate::air_operations::AirMissionBatchCache;
use crate::airport_fuel::{air_fuel_available_micro, air_fuel_budget_key, consume_air_fuel_micro, prepare_airport_fuel_buffers};
use crate::carrier_aircraft::{BasePlaneTotals, aircraft_base_available, aircraft_base_crowding_with_totals, aircraft_base_location};
use crate::nuclear_strikes::military_hour;
use crate::{AirMission, AirMissionAssessment, AirMissionBlock, AirWing, AirWingType, CountryId, NavalAirHost, air_combat};
use aoww_data::defines::AirWingExperienceModifiers;
use aoww_data::map::ProvKind;
use aoww_save::Bin;
use aoww_types::{NONE, Pairs};
use aoww_world::World;
use aoww_world::state::raids::WingExperience;
use aoww_world::world_static::Static;
use std::collections::{BTreeMap, BTreeSet};

pub use aoww_world::state::air_training::AirWingFlight;

const MICRO: u64 = 1_000_000;

pub(crate) fn daily_night_effect(night_factor: f32, night_fraction: f64) -> f64 {
    1.0 - night_fraction * (1.0 - night_factor.clamp(0.0, 1.0) as f64)
}

pub(crate) fn province_weight(st: &Static, p: usize) -> u64 {
    if st.map.defs.get(p).is_none_or(|d| d.kind == ProvKind::Unknown) {
        return 0;
    }
    st.map.pixel_count.get(p).copied().unwrap_or(0) as u64
}

fn wing_by_id(w: &World, id: u32) -> Option<&AirWing> {
    w.air.wings.get(crate::air_operations::wing_slot(w, id)?)
}

pub fn air_wing_xp(w: &World, host: &dyn NavalAirHost, wing: u32) -> f64 {
    let value =
        w.air.wing_experience.binary_search_by_key(&wing, |x| x.wing).ok().and_then(|i| w.air.wing_experience.get(i)).map_or(0, |x| x.xp);
    let record = w.air.wing_flights.binary_search_by_key(&wing, |r| r.wing).ok().and_then(|i| w.air.wing_flights.get(i));
    let units = value as f64 + record.map_or(0.0, |r| r.xp_carry as f64 / MICRO as f64);
    let xp = (units / 10_000.0 * w.st.defines.air_wing_xp_max as f64).min(w.st.defines.air_wing_xp_max as f64);
    let Some(wing_row) = wing_by_id(w, wing) else {
        return xp;
    };
    let Some(r) = record.filter(|r| r.pilot_count > 0 && r.owner == wing_row.owner) else {
        return xp;
    };
    if wing_row.count == 0 {
        return 0.0;
    }
    let lost = r.pilot_count.saturating_sub(wing_row.count);
    let friendly = if r.mission == AirMission::Training {
        1.0
    } else if lost == 0 {
        // No pilot to charge: the region's friendly share cannot change the result.
        0.0
    } else {
        let mut total = 0u64;
        let mut friendly = 0u64;
        if let Some(zone) = wing_row.target_zone {
            for &p in w.st.prov_air_zone.provinces(zone) {
                let area = province_weight(&w.st, p);
                total += area;
                if w.controller.get(p).is_some_and(|&holder| holder != NONE && host.is_ally(w, CountryId(wing_row.owner), holder)) {
                    friendly += area;
                }
            }
        }
        if total == 0 { 0.0 } else { friendly as f64 / total as f64 }
    };
    // The define assumes each dead pilot held a fixed XP amount. Exact
    // combat locations are absent from the daily ledger; friendly ground
    // is its area-weighted share of the wing's region (documented estimate).
    // The `air_wing_xp_loss_when_killed_factor` of the wing's country scales what a lost pilot takes with it.
    let loss_factor =
        (1.0 + w.countries.country_mods.get(wing_row.owner as usize).map_or(0.0, |m| f64::from(m.air_wing_xp_loss_when_killed))).max(0.0);
    let killed =
        w.st.defines.air_wing_xp_killed as f64 * (1.0 - w.st.defines.air_wing_xp_friendly_reduction as f64 * friendly) * loss_factor;
    ((xp * r.pilot_count as f64 - killed * lost as f64) / wing_row.count as f64).clamp(0.0, w.st.defines.air_wing_xp_max as f64)
}

pub fn air_wing_level(w: &World, host: &dyn NavalAirHost, wing: u32) -> u8 {
    let xp = air_wing_xp(w, host, wing);
    aoww_types::cast::to_u8(w.st.defines.air_wing_xp_levels.iter().filter(|&&threshold| xp >= threshold as f64).count())
}

/// Full-day fuel at this number of sorties. Mixing uses the physical
/// batches' weighted fuel mean; no unknown old model identity is invented.
pub fn air_mission_fuel(w: &World, host: &dyn NavalAirHost, wing: &AirWing, sorties: u32) -> Option<f64> {
    mission_fuel(w, host, wing, sorties, false, None)
}

pub(crate) fn assessed_fuel(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    a: &crate::AirMissionAssessment,
    cache: Option<&mut crate::air_operations::AirMissionBatchCache>,
) -> Option<f64> {
    let covered = host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
        && wing.mission != AirMission::Training
        && a.blocked.is_none()
        && a.coverage > 0.0;
    mission_fuel(w, host, wing, a.sorties, covered, cache.filter(|_| covered))
}

fn mission_fuel(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    sorties: u32,
    covered: bool,
    mut cache: Option<&mut crate::air_operations::AirMissionBatchCache>,
) -> Option<f64> {
    if wing.count == 0 {
        return Some(0.0);
    }
    let mut total = 0.0;
    let mut physical = 0u64;
    let batches = crate::aircraft_designs::aircraft_wing_batches(w, wing);
    let sole_reachable = covered && batches.len() == 1;
    for (model, count) in batches {
        if count == 0 || !sole_reachable && !crate::aircraft_designs::aircraft_batch_has_target(w, host, wing, model) {
            continue;
        }
        let read = || {
            crate::aircraft_designs::aircraft_batch_property(w, host, wing, model, "fuel_consumption")
                .or_else(|| (model.is_none() && w.st.equipment.is_empty()).then_some(w.st.defines.transport_plane_fuel as f64))
        };
        let raw = match cache.as_deref_mut() {
            Some(cache) => *cache.model(wing, model).fuel.get_or_insert_with(read),
            None => read(),
        }?;
        if !raw.is_finite() || raw < 0.0 {
            return None;
        }
        total += count as f64 * raw;
        physical += count as u64;
    }
    if physical == 0 {
        return Some(0.0);
    }
    let d = &w.st.defines;
    let clean = |value: f32| (value as f64 * MICRO as f64).round() / MICRO as f64;
    let mission = match wing.mission {
        AirMission::AirSuperiority => 0,
        AirMission::CloseAirSupport => 1,
        AirMission::Interception => 2,
        AirMission::StrategicBombing => 3,
        AirMission::NavalStrike => 4,
        AirMission::NavalKamikaze => 7,
        AirMission::PortStrike => 8,
        AirMission::LogisticsStrike => 9,
        AirMission::Training => 11,
        AirMission::NavalMineLaying => 12,
        AirMission::NavalMineSweeping => 13,
        AirMission::Recon => 14,
        AirMission::NavalPatrol => 15,
        _ => return Some(0.0),
    };
    let fuel_mod = w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_fuel_consumption_factor);
    let factor = clean(d.air_mission_fuel_costs.get(mission).copied()?) * clean(d.air_fuel_cost_mult) * (1.0 + clean(fuel_mod)).max(0.0);
    let fuel = total / physical as f64 * (sorties as u64).min(physical) as f64 * 24.0 * factor;
    (fuel.is_finite() && fuel >= 0.0).then_some(fuel)
}

pub fn air_wing_experience_bonus(world: &World, host: &dyn NavalAirHost, wing: u32) -> AirWingExperienceModifiers {
    let level = air_wing_level(world, host, wing);
    let (source, scale) = match level {
        0 => (world.st.defines.air_wing_experience_min, 1.0),
        1 => (world.st.defines.air_wing_experience_min, 0.5),
        2 => return Default::default(),
        3 => (world.st.defines.air_wing_experience_max, 0.5),
        _ => (world.st.defines.air_wing_experience_max, 1.0),
    };
    // The `air_untrained_pilots_penalty_factor` of the country scales the penalties of the green levels.
    let scale = if level <= 1 {
        let owner = wing_by_id(world, wing).map_or(0, |w| w.owner);
        scale * (1.0 + world.countries.country_mods.get(owner as usize).map_or(0.0, |m| m.air_untrained_pilots_penalty)).max(0.0)
    } else {
        scale
    };
    AirWingExperienceModifiers {
        attack: source.attack * scale,
        agility: source.agility * scale,
        night_penalty: source.night_penalty * scale,
        accidents: source.accidents * scale,
    }
}

/// `cache` starts as `None` and may be reused only while the `World` stays unchanged.
pub fn air_wing_combat_night_effect(w: &World, host: &dyn NavalAirHost, wing: &AirWing, cache: &mut Option<AirMissionBatchCache>) -> f64 {
    let fraction = crate::air_hour_runtime::air_hour_now(w).map_or(0.5, |h| {
        let cache = cache.get_or_insert_with(|| crate::air_operations::air_mission_batch_cache(w));
        let fraction = crate::air_operations::air_mission_base_assessment_cached(w, host, wing, cache).night_fraction;
        debug_assert_eq!(
            fraction.to_bits(),
            crate::air_operations::air_mission_base_assessment_with_fuel_at(w, host, wing, 1.0, Some(h)).night_fraction.to_bits(),
            "stale night cache for wing {}",
            wing.id
        );
        fraction
    });
    let base = daily_night_effect(w.st.defines.air_attack_night_factor, fraction);
    let penalty = w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_night_penalty)
        + air_wing_experience_bonus(w, host, wing.id).night_penalty
        + aoww_types::cast::f64_to_f32(crate::aircraft_designs::aircraft_wing_equipment_modifier(w, host, wing, "night_penalty"));
    (1.0 - (1.0 - base) * (1.0 + penalty as f64).max(0.0)).clamp(0.0, 1.0)
}

pub fn store_air_wing_xp(world: &mut World, id: u32, xp: f64) {
    let Some(w) = world.air.wings.iter().find(|w| w.id == id).copied() else {
        return;
    };
    let units = xp.clamp(0.0, world.st.defines.air_wing_xp_max as f64) / world.st.defines.air_wing_xp_max as f64 * 10_000.0;
    let micro = aoww_types::cast::f64_to_u64((units * MICRO as f64).round().clamp(0.0, 10_000.0 * MICRO as f64));
    match world.air.wing_experience.binary_search_by_key(&id, |r| r.wing) {
        Ok(i) => {
            if let Some(slot) = world.air.wing_experience.get_mut(i) {
                slot.xp = aoww_types::cast::to_u16(micro / MICRO);
            }
        }
        Err(i) if micro > 0 => {
            world.air.wing_experience.insert(i, WingExperience { wing: id, xp: aoww_types::cast::to_u16(micro / MICRO) });
        }
        Err(_) => {}
    }
    match world.air.wing_flights.binary_search_by_key(&id, |r| r.wing) {
        Ok(i) => {
            if let Some(slot) = world.air.wing_flights.get_mut(i) {
                slot.xp_carry = (micro % MICRO) as u32;
                slot.pilot_count = w.count;
            }
        }
        Err(i) => {
            world.air.wing_flights.insert(
                i,
                AirWingFlight { wing: id, owner: w.owner, xp_carry: (micro % MICRO) as u32, pilot_count: w.count, ..Default::default() },
            );
        }
    }
}

pub fn reconcile_air_wing_pilots(world: &mut World, host: &dyn NavalAirHost) {
    let mut changed = Vec::new();
    for (i, w) in world.air.wings.iter().enumerate() {
        let rows = &world.air.wing_flights;
        if rows
            .get(i)
            .filter(|r| r.wing == w.id)
            .or_else(|| rows.binary_search_by_key(&w.id, |r| r.wing).ok().and_then(|idx| rows.get(idx)))
            .is_some_and(|r| r.pilot_count != w.count)
        {
            changed.push((w.id, air_wing_xp(world, host, w.id)));
        }
    }
    for (id, xp) in changed {
        store_air_wing_xp(world, id, xp);
    }
}

pub fn gain_air_wing_xp(w: &mut World, host: &dyn NavalAirHost, id: u32, gain: f64, cap: f64) {
    if !gain.is_finite() || gain <= 0.0 {
        return;
    }
    let old = air_wing_xp(w, host, id);
    if old < cap {
        store_air_wing_xp(w, id, (old + gain).min(cap));
    }
}

pub fn award_air_combat_wing_xp(world: &mut World, host: &dyn NavalAirHost, sorties: &[(u32, u16, u16, u32)], zones: &BTreeSet<u16>) {
    reconcile_air_wing_pilots(world, host);
    for &(id, owner, zone, flown) in sorties {
        let flight = world.air.wing_flights.binary_search_by_key(&id, |r| r.wing).ok().and_then(|i| world.air.wing_flights.get(i));
        if !zones.contains(&zone)
            || flight.is_some_and(|r| r.combat_day == Some(world.day))
            || world.air.hour_runtime.combat_receipts.iter().any(|r| r.wing == id && r.day == world.day && r.carrier_combat_micro > 0)
        {
            continue;
        }
        let Some(w) = world.air.wings.iter().find(|w| w.id == id) else {
            continue;
        };
        let count = flight.map_or(w.count, |r| r.pilot_count).max(1);
        let xp_factor = world.countries.country_mods.get(owner as usize).map_or(0.0, |m| m.air_mission_xp_gain_factor as f64);
        let gain = world.st.defines.air_wing_xp_combat as f64 * flown.min(count) as f64 / count as f64 * (1.0 + xp_factor).max(0.0);
        gain_air_wing_xp(world, host, id, gain, world.st.defines.air_wing_xp_max as f64);
        if let Ok(i) = world.air.wing_flights.binary_search_by_key(&id, |r| r.wing)
            && let Some(slot) = world.air.wing_flights.get_mut(i)
        {
            slot.combat_day = Some(world.day);
        }
    }
}

/// Completion receipts come from an actual target/battle, after losses.
/// The daily approximation credits the maximum physical participation of
/// a wing, rather than minting XP for every target/hour in that day's batch.
pub fn award_air_mission_completion(world: &mut World, host: &dyn NavalAirHost, id: u32, flown: f64) {
    if !flown.is_finite() || flown <= 0.0 {
        return;
    }
    let Some(record) = world
        .air
        .wing_flights
        .binary_search_by_key(&id, |r| r.wing)
        .ok()
        .and_then(|i| world.air.wing_flights.get(i))
        .filter(|r| r.last_day == Some(world.day))
        .cloned()
    else {
        return;
    };
    let Some(wing) = world.air.wings.iter().find(|w| w.id == id && w.owner == record.owner && w.mission == record.mission) else {
        return;
    };
    if crate::air_operations::air_mission_assessment(world, host, wing).blocked.is_some() || record.flight_count == 0 {
        return;
    }
    let gain = match record.mission {
        AirMission::CloseAirSupport
        | AirMission::StrategicBombing
        | AirMission::LogisticsStrike
        | AirMission::PortStrike
        | AirMission::NavalStrike
        | AirMission::NavalKamikaze => world.st.defines.air_wing_xp_ground as f64,
        AirMission::Recon | AirMission::NavalPatrol => world.st.defines.air_wing_xp_recon as f64,
        _ => return,
    };
    let proposed = aoww_types::cast::f64_to_u64((flown.min(record.sorties as f64) * MICRO as f64).round());
    let prior = if record.completion_day == Some(world.day) { record.completion_sorties_micro } else { 0 };
    if proposed <= prior {
        return;
    }
    let xp_factor = world.countries.country_mods.get(record.owner as usize).map_or(0.0, |m| m.air_mission_xp_gain_factor as f64);
    let gain = gain * (proposed - prior) as f64 / (MICRO as f64 * record.flight_count as f64) * (1.0 + xp_factor).max(0.0);
    reconcile_air_wing_pilots(world, host);
    gain_air_wing_xp(world, host, id, gain, world.st.defines.air_wing_xp_max as f64);
    if let Ok(i) = world.air.wing_flights.binary_search_by_key(&id, |r| r.wing)
        && let Some(slot) = world.air.wing_flights.get_mut(i)
    {
        slot.completion_day = Some(world.day);
        slot.completion_sorties_micro = proposed;
    }
}

pub fn award_air_ground_target(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    mission: AirMission,
    province: usize,
    plane_limit: f64,
    hour: Option<u32>,
) {
    let Some(&zone) = world.st.prov_air_zone.get(province) else {
        return;
    };
    let key = match mission {
        AirMission::StrategicBombing => "air_bombing",
        AirMission::CloseAirSupport | AirMission::LogisticsStrike => "air_ground_attack",
        AirMission::PortStrike | AirMission::NavalStrike => "naval_strike_attack",
        _ => return,
    };
    let mut receipts: Vec<_> = world
        .air
        .wings
        .iter()
        .filter(|w| w.owner == owner && w.target_zone == Some(zone) && w.mission == mission)
        .filter_map(|w| {
            let a = crate::air_operations::air_mission_assessment(world, host, w);
            if a.blocked.is_some() || a.sorties == 0 {
                return None;
            }
            let wing = AirWing { mission_efficiency: a.efficiency, ..*w };
            let batches = crate::aircraft_designs::aircraft_wing_batches(world, &wing)
                .into_iter()
                .filter(|&(id, n)| {
                    n > 0
                        && crate::aircraft_designs::aircraft_batch_reaches(world, host, &wing, id, province)
                        && crate::aircraft_designs::aircraft_batch_payload(world, host, &wing, id, key) > 0.0
                        && (!matches!(mission, AirMission::PortStrike | AirMission::NavalStrike)
                            || crate::aircraft_designs::aircraft_batch_payload(world, host, &wing, id, "naval_strike_targetting") > 0.0)
                })
                .collect::<Vec<_>>();
            let total = batches.iter().map(|&(_, n)| n as u64).sum::<u64>();
            let count = aoww_types::cast::to_u32(total.min(wing.count as u64));
            let completed = if total > 0 {
                batches
                    .iter()
                    .map(|&(model, n)| n as f64 * crate::air_hour_runtime::air_batch_mission_completion(world, wing.id, model))
                    .sum::<f64>()
                    / total as f64
            } else {
                0.0
            };
            let night = if let Some(hour) = hour {
                if crate::air_operations::is_night(&world.st.map, province, hour) {
                    crate::aircraft_designs::aircraft_cas_night_effect(world, host, &wing)
                } else {
                    1.0
                }
            } else {
                a.night_effect
            };
            let flown = crate::aircraft_designs::aircraft_batch_sortie_planes(world, host, &wing, count) as f64 * night * completed;
            (flown > 0.0).then_some((wing.id, flown))
        })
        .collect();
    receipts.sort_by_key(|r| r.0);
    let total: f64 = receipts.iter().map(|r| r.1).sum();
    let share = if plane_limit.is_finite() { if total > 0.0 { plane_limit.max(0.0) / total } else { 0.0 } } else { 1.0 };
    for (id, flown) in receipts {
        award_air_mission_completion(world, host, id, flown * share.min(1.0));
    }
}

/// After the land-combat barrier, credit only the physical allocations
/// accepted by CAS. Returns `(owner, fraction)` when the wing actually gained
/// lend-lease eligible flight progress.
pub fn award_cas_wing_flight(w: &mut World, host: &dyn NavalAirHost, wing: u32, flown: f64) -> Option<(u16, f64)> {
    if flown <= 0.0 {
        return None;
    }
    let record = w
        .air
        .wing_flights
        .binary_search_by_key(&wing, |r| r.wing)
        .ok()
        .and_then(|i| w.air.wing_flights.get(i).filter(|r| r.last_day == Some(w.day)).cloned())?;
    let before = if record.completion_day == Some(w.day) { record.completion_sorties_micro } else { 0 };
    award_air_mission_completion(w, host, wing, flown);
    let after = w
        .air
        .wing_flights
        .binary_search_by_key(&wing, |r| r.wing)
        .ok()
        .and_then(|i| w.air.wing_flights.get(i).filter(|r| r.completion_day == Some(w.day)).map(|r| r.completion_sorties_micro))
        .unwrap_or(before);
    let fraction = after.saturating_sub(before) as f64 / (MICRO as f64 * flown);
    (fraction > 0.0).then_some((record.owner, fraction))
}

pub fn air_training_base_assessment(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    base_totals: BasePlaneTotals<'_>,
) -> AirMissionAssessment {
    let mut a = AirMissionAssessment {
        blocked: None,
        coverage: 1.0,
        weather: 1.0,
        night_fraction: 0.5,
        night_effect: 1.0,
        efficiency: 0,
        sorties: 0,
    };
    a.blocked = if wing.count == 0 {
        Some(AirMissionBlock::Empty)
    } else if wing.wing_type == AirWingType::Transport
        || !crate::aircraft_designs::aircraft_wing_mission_supported(w, host, wing)
            .unwrap_or_else(|| crate::air_operations::air_mission_allowed(wing.wing_type, wing.mission))
    {
        Some(AirMissionBlock::InvalidMission)
    } else if w.alive.get(wing.owner as usize) != Some(&true) || !aircraft_base_available(w, host, wing) {
        Some(AirMissionBlock::InvalidBase)
    } else if host.raid_wing_busy(w, wing.id) {
        Some(AirMissionBlock::Reserved)
    } else if crate::carrier_battle::carrier_internal_reserved(w, host, wing.id) {
        Some(AirMissionBlock::CarrierCombat)
    } else {
        None
    };
    if a.blocked.is_some() {
        return a;
    }
    let Some(base) = aircraft_base_location(w, host, wing).map(|b| b.province) else {
        a.blocked = Some(AirMissionBlock::InvalidBase);
        return a;
    };
    a.weather = w.st.defines.air_weather(w.state_grid.weather.get(base as usize).copied().unwrap_or_default()).efficiency as f64;
    let mods = w.countries.country_mods.get(wing.owner as usize).copied().unwrap_or_default();
    a.weather = (1.0 - (1.0 - a.weather) * (1.0 + mods.air_weather_penalty as f64).max(0.0)).clamp(0.0, 1.0);
    let crowding = aircraft_base_crowding_with_totals(w, host, wing, base_totals);
    a.efficiency = aoww_types::cast::f64_to_u8((100.0 * crowding * a.weather).round().clamp(0.0, 100.0));
    a.sorties = air_combat::sortie_planes(wing.count, a.efficiency);
    if air_mission_fuel(w, host, wing, a.sorties).is_none() {
        a.blocked = Some(AirMissionBlock::MissingFuelData);
        a.efficiency = 0;
        a.sorties = 0;
    }
    a
}

/// All non-transport missions share a physical fuel budget. Local training
/// needs no region/range/recovery. Paid flights survive their own fuel debit.
pub fn air_flight_assessment(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> AirMissionAssessment {
    air_flight_assessment_at(w, host, wing, crate::air_hour_runtime::air_hour_now(w))
}

pub fn air_flight_assessment_at(world: &World, host: &dyn NavalAirHost, wing: &AirWing, hour: Option<u64>) -> AirMissionAssessment {
    air_flight_assessment_at_with_totals(world, host, wing, hour, BasePlaneTotals::Scan)
}

/// `air_flight_assessment_at` with every base assessment (this wing and the
/// unpaid-budget peers) reading crowding through `base_totals` of this same
/// unchanged World; exact integer totals keep the result bit-identical.
pub fn air_flight_assessment_at_with_totals(
    world: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    hour: Option<u64>,
    base_totals: BasePlaneTotals<'_>,
) -> AirMissionAssessment {
    let mut a = crate::air_operations::air_mission_base_assessment_with_fuel_at_totals(world, host, wing, 1.0, hour, base_totals);
    if a.blocked.is_some() {
        return a;
    }
    if air_mission_fuel(world, host, wing, a.sorties).is_none() {
        a.blocked = Some(AirMissionBlock::MissingFuelData);
        a.efficiency = 0;
        a.sorties = 0;
        return a;
    }
    if let Some(record) = world
        .air
        .wing_flights
        .binary_search_by_key(&wing.id, |r| r.wing)
        .ok()
        .and_then(|i| world.air.wing_flights.get(i))
        .filter(|r| r.owner == wing.owner && r.last_day == Some(world.day))
    {
        if record.mission != wing.mission {
            a.blocked = Some(AirMissionBlock::FlightSettled);
            a.efficiency = 0;
            a.sorties = 0;
            return a;
        }
        let base_sorties = a.sorties;
        a.efficiency = a.efficiency.min(record.efficiency);
        a.efficiency = a.efficiency.min((record.sorties as u64 * 100 / wing.count.max(1) as u64).min(100) as u8);
        a.sorties = air_combat::sortie_planes(wing.count, a.efficiency).min(record.sorties);
        if record.sorties == 0
            && base_sorties > 0
            && world.st.defines.mission_efficiency_at_lack_of_fuel <= 0.0
            && air_mission_fuel(world, host, wing, 1).is_some_and(|f| f > 0.0)
            && record.fuel_shortfall
        {
            a.blocked = Some(AirMissionBlock::NoFuel);
        }
        return a;
    }
    let budget = air_fuel_budget_key(world, host, wing);
    let mut demand = 0.0;
    let mut wings: Vec<_> = world
        .air
        .wings
        .iter()
        .filter(|other| {
            other.mission != AirMission::None
                && other.wing_type != AirWingType::Transport
                && air_fuel_budget_key(world, host, other) == budget
                && !world
                    .air
                    .wing_flights
                    .binary_search_by_key(&other.id, |r| r.wing)
                    .ok()
                    .and_then(|i| world.air.wing_flights.get(i))
                    .is_some_and(|r| r.last_day == Some(world.day))
        })
        .collect();
    wings.sort_by_key(|other| other.id);
    for other in wings {
        let base = crate::air_operations::air_mission_base_assessment_with_fuel_at_totals(world, host, other, 1.0, hour, base_totals);
        if base.blocked.is_some() {
            continue;
        }
        demand += air_mission_fuel(world, host, other, base.sorties).unwrap_or(0.0);
    }
    let available = air_fuel_available_micro(world, host, wing) as f64 / MICRO as f64;
    let ratio = if demand > 0.0 { (available / demand).min(1.0) } else { 1.0 };
    let lack = world.st.defines.mission_efficiency_at_lack_of_fuel.clamp(0.0, 1.0) as f64;
    // Exactly 1 when fully funded (lack+(1-lack) can round below 1).
    let rate = 1.0 - (1.0 - lack) * (1.0 - ratio);
    if wing.mission == AirMission::Training {
        a.efficiency = aoww_types::cast::f64_to_u8((a.efficiency as f64 * rate).round().clamp(0.0, 100.0));
    } else if rate != 1.0 {
        a = crate::air_operations::air_mission_base_assessment_with_fuel_at_totals(world, host, wing, rate, hour, base_totals);
    }
    a.sorties = air_combat::sortie_planes(wing.count, a.efficiency);
    if ratio == 0.0 && lack == 0.0 && demand > 0.0 {
        a.efficiency = 0;
        a.sorties = 0;
        a.blocked = Some(AirMissionBlock::NoFuel);
    }
    a
}

pub fn prepare_air_flights_day(world: &mut World, host: &dyn NavalAirHost) {
    prepare_airport_fuel_buffers(world, host, military_hour(world));
    let planning_profile = host.hot_profile_named("air flight planning");
    reconcile_air_wing_pilots(world, host);
    let wings_sorted = world.air.wings.windows(2).all(|w| matches!(w, [a, b] if a.id < b.id));
    let mut wings = Vec::new();
    let needs_flight = |w: &AirWing| w.mission != AirMission::None && w.wing_type != AirWingType::Transport;
    let records = &mut world.air.wing_flights;
    if wings_sorted && records.windows(2).all(|p| matches!(p,[a,b] if a.wing < b.wing)) {
        // The registry includes idle and transport wings without a flight.
        // Merge by id instead of assuming the records share its indices.
        let mut live = world.air.wings.iter().peekable();
        records.retain(|r| {
            while live.peek().is_some_and(|w| w.id < r.wing) {
                live.next();
            }
            live.peek().is_some_and(|w| (w.id, w.owner) == (r.wing, r.owner))
        });
        let mut settled = records.iter().peekable();
        for wing in world.air.wings.iter().filter(|w| needs_flight(w)) {
            while settled.peek().is_some_and(|r| r.wing < wing.id) {
                settled.next();
            }
            if !settled.peek().is_some_and(|r| r.wing == wing.id && r.last_day == Some(world.day)) {
                wings.push(*wing);
            }
        }
    } else {
        records.retain(|r| world.air.wings.iter().any(|w| w.id == r.wing && w.owner == r.owner));
        wings.extend(
            world
                .air
                .wings
                .iter()
                .filter(|w| {
                    needs_flight(w)
                        && !records
                            .binary_search_by_key(&w.id, |r| r.wing)
                            .ok()
                            .and_then(|i| records.get(i))
                            .is_some_and(|r| r.last_day == Some(world.day))
                })
                .copied(),
        );
        wings.sort_by_key(|w| w.id);
    }
    if wings.is_empty() {
        return;
    }
    // Assess all requests against the same pool, before any debit changes it.
    let hour = crate::air_hour_runtime::air_hour_now(world);
    // Read only through both planning loops below; the World first changes
    // at the debit loop, after the last use of these base plane totals.
    let base_totals = std::sync::OnceLock::new();
    // Each pass sees the same immutable inputs. Keep the floating-point
    // additions, debits and XP changes strictly in sorted wing order.
    fn plan_rows<T: Send, U: Send>(rows: Vec<T>, parallel: bool, f: impl Fn(T) -> U + Send + Sync) -> Vec<U> {
        use rayon::iter::{IndexedParallelIterator, IntoParallelIterator, ParallelIterator};
        if parallel { rows.into_par_iter().with_min_len(16).map(f).collect() } else { rows.into_iter().map(f).collect() }
    }
    let parallel =
        aoww_types::parallel::AIR_TRAINING_WINGS.open(wings.len()) && rayon::current_num_threads() > 1 && host.independent_modifier_reads();
    let base_plans = plan_rows(wings, parallel, |w| {
        let budget = air_fuel_budget_key(world, host, &w);
        let base = crate::air_operations::air_mission_base_assessment_with_fuel_at_totals(
            world,
            host,
            &w,
            1.0,
            hour,
            BasePlaneTotals::Lazy(&base_totals),
        );
        let fuel = if base.blocked.is_none() { assessed_fuel(world, host, &w, &base, None) } else { None };
        (w, budget, base, fuel)
    });
    let mut requests = BTreeMap::<(u16, Option<u32>), f64>::new();
    for &(_, budget, _, fuel) in &base_plans {
        *requests.entry(budget).or_default() += fuel.unwrap_or(0.0);
    }
    // Reserve the same proportional shares used by the preview. Native
    // lack-of-fuel flights may exceed the funded sorties; unpaid shortfall
    // is a daily deficit, never a debt or newly created fuel.
    let lack = world.st.defines.mission_efficiency_at_lack_of_fuel.clamp(0.0, 1.0) as f64;
    let planned = plan_rows(base_plans, parallel, |(w, budget, base, fuel)| {
        let mut share = fuel.unwrap_or(0.0);
        let available = air_fuel_available_micro(world, host, &w) as f64 / MICRO as f64;
        let demand = requests.get(&budget).copied().unwrap_or(0.0);
        let ratio = if demand > 0.0 { (available / demand).min(1.0) } else { 1.0 };
        if demand > 0.0 {
            share *= ratio;
        }
        let mut a = base;
        if a.blocked.is_none() {
            if fuel.is_none() {
                a.blocked = Some(AirMissionBlock::MissingFuelData);
                a.efficiency = 0;
                a.sorties = 0;
            } else {
                let rate = 1.0 - (1.0 - lack) * (1.0 - ratio);
                if w.mission == AirMission::Training {
                    a.efficiency = aoww_types::cast::f64_to_u8((a.efficiency as f64 * rate).round().clamp(0.0, 100.0));
                } else if rate != 1.0 {
                    a = crate::air_operations::air_mission_base_assessment_with_fuel_at_totals(
                        world,
                        host,
                        &w,
                        rate,
                        hour,
                        BasePlaneTotals::Lazy(&base_totals),
                    );
                }
                a.sorties = air_combat::sortie_planes(w.count, a.efficiency);
                if ratio == 0.0 && lack == 0.0 && demand > 0.0 {
                    a.efficiency = 0;
                    a.sorties = 0;
                    a.blocked = Some(AirMissionBlock::NoFuel);
                }
            }
        }
        (w, budget, base.sorties, fuel, a, share)
    });
    drop(planning_profile);
    let debit_profile = host.hot_profile_named("air flight debit");
    let mut country_xp = vec![0.0; world.st.n_countries];
    for (wing, budget, base_sorties, base_fuel, a, share) in planned {
        if a.blocked.is_some() && a.blocked != Some(AirMissionBlock::NoFuel) {
            continue;
        }
        let existing_idx = world.air.wing_flights.binary_search_by_key(&wing.id, |r| r.wing);
        let mut record = match existing_idx {
            Ok(i) => world.air.wing_flights.get(i).cloned().unwrap_or_else(|| AirWingFlight {
                wing: wing.id,
                owner: wing.owner,
                ..Default::default()
            }),
            Err(_) => AirWingFlight { wing: wing.id, owner: wing.owner, ..Default::default() },
        };
        let raw_fuel = if a.sorties == base_sorties && base_fuel.is_some() {
            base_fuel.unwrap_or(0.0)
        } else {
            air_mission_fuel(world, host, &wing, a.sorties).unwrap_or(0.0)
        };
        let requested = aoww_types::cast::f64_to_u64((raw_fuel * MICRO as f64).round().clamp(0.0, u64::MAX as f64));
        let share = aoww_types::cast::f64_to_u64((share * MICRO as f64).round().clamp(0.0, u64::MAX as f64));
        let before = world.pools.fuel.get(wing.owner as usize).copied().unwrap_or(0);
        let micro = consume_air_fuel_micro(world, host, &wing, requested.min(share));
        let used = if budget.1.is_none() {
            before - world.pools.fuel.get(wing.owner as usize).copied().unwrap_or(0)
        } else {
            aoww_types::cast::to_i64((micro / MICRO).min(i64::MAX as u64))
        };
        record.last_day = Some(world.day);
        record.mission = wing.mission;
        record.pilot_count = wing.count;
        record.flight_count = wing.count;
        record.completion_day = None;
        record.completion_sorties_micro = 0;
        record.naval_sorties_micro = 0;
        record.efficiency = a.efficiency;
        record.sorties = a.sorties;
        record.fuel_used = used;
        record.fuel_shortfall = micro < requested;
        match existing_idx {
            Ok(i) => {
                if let Some(slot) = world.air.wing_flights.get_mut(i) {
                    *slot = record;
                }
            }
            Err(i) => world.air.wing_flights.insert(i, record),
        }
        if wing.mission == AirMission::Training && wing.count > 0 {
            let gain = world.st.defines.air_training_wing_xp as f64 * a.sorties as f64 / wing.count as f64;
            gain_air_wing_xp(world, host, wing.id, gain, world.st.defines.air_wing_training_max as f64);
            let mods = world.countries.country_mods.get(wing.owner as usize).copied().unwrap_or_default();
            if let Some(xp_slot) = country_xp.get_mut(wing.owner as usize) {
                *xp_slot += a.sorties as f64
                    * world.st.defines.air_training_country_xp as f64
                    * world.st.defines.air_training_wing_xp as f64
                    * (1.0_f64 + mods.air_training_xp_gain_factor as f64).max(0.0)
                    * (1.0_f64 + mods.air_experience_factor as f64).max(0.0);
            }
        }
    }
    for (c, gain) in country_xp.into_iter().enumerate() {
        if gain > 0.0 {
            host.accrue_branch_experience(world, CountryId(aoww_types::cast::to_u16(c)), true, gain);
        }
    }
    drop(debit_profile);
}

pub fn state_air_flights(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.air.wing_flights);
    b.vec_len(&mut world.air.fuel_carry, world.st.n_countries);
    if world.air.wing_flights.pairs().any(|r| r[0].wing >= r[1].wing)
        || world.air.wing_flights.iter().any(|r| {
            r.wing == 0
                || r.wing >= world.air.air_service.next_wing_id
                || r.owner as usize >= world.st.n_countries
                || r.xp_carry >= aoww_types::cast::to_u32(MICRO)
                || r.last_day.is_some_and(|day| day > world.day)
                || r.combat_day.is_some_and(|day| day > world.day)
                || r.completion_day.is_some_and(|day| day > world.day || Some(day) != r.last_day)
                || r.completion_day.is_none() && r.completion_sorties_micro != 0
                || r.completion_day.is_some() && r.completion_sorties_micro == 0
                || r.completion_day.is_some()
                    && !matches!(
                        r.mission,
                        AirMission::CloseAirSupport
                            | AirMission::StrategicBombing
                            | AirMission::LogisticsStrike
                            | AirMission::PortStrike
                            | AirMission::NavalStrike
                            | AirMission::NavalKamikaze
                            | AirMission::Recon
                            | AirMission::NavalPatrol
                    )
                || r.naval_sorties_micro > r.sorties as u64 * MICRO
                || r.naval_sorties_micro != 0 && (r.last_day.is_none() || !matches!(r.mission, AirMission::Recon | AirMission::NavalPatrol))
                || r.completion_sorties_micro > r.sorties as u64 * MICRO
                || r.last_day.is_none()
                    && (r.mission != AirMission::None || r.sorties != 0 || r.fuel_used != 0 || r.efficiency != 0 || r.fuel_shortfall)
                || r.last_day.is_some() && matches!(r.mission, AirMission::None | AirMission::AirSupply)
                || r.efficiency > 100
                || r.fuel_used < 0
                || r.sorties > r.flight_count
                || world.air.wings.iter().any(|w| w.id == r.wing && (w.owner != r.owner || w.wing_type == AirWingType::Transport))
        })
        || world.air.fuel_carry.len() != world.st.n_countries
        || world.air.fuel_carry.iter().any(|&c| c >= aoww_types::cast::to_u32(MICRO))
    {
        b.fail("invalid air flight and pilot progress");
    }
}
