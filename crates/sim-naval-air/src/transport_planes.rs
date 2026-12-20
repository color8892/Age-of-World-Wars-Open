//! Transport planes (C2): the national stock, its save section and checks.
//!
//! Source: `common/units/equipment/quad_engine_airframe.txt`
//! (`transport_plane_equipment`, type `air_transport`, 38 IC, aluminium 3 and
//! rubber 2, 80 manpower, air_range 1000 / 1300 / 1800 for models 1 / 2 / 3),
//! the air OOB files (`transport_plane_equipment_1 = { amount = N }`).
use crate::{NavalAirHost, aces, air_combat, air_navy, air_transport, state_holder};
use aoww_air_combat::AirStats;
use aoww_air_service::ServiceRole;
use aoww_save::Bin;
use aoww_types::rng::Stream;
use aoww_types::{CountryId, WeatherCondition};
use aoww_world::ledger::Asset;
pub use aoww_world::state::transport_planes::TransportSortie;
use aoww_world::types::{AirMission, AirWing, AirWingType};
use aoww_world::{World, state_of_province};

/// One actual takeoff batch. This is transient: surviving aircraft remain in
/// the persistent service ledger, while `TransportSortie` caches the day's
/// aggregate outcome and prevents a second flight.
#[derive(Clone)]
pub struct TransportFlightBatch {
    pub model: Option<u32>,
    pub planes: u32,
    pub stats: AirStats,
    pub fighter_lost: u32,
    pub aa_lost: u32,
}

pub struct TransportFlight {
    pub outcome: TransportSortie,
    pub batches: Vec<TransportFlightBatch>,
}

/// Holding a state capital cannot keep an airfield operating after its province
/// is lost. Exile use follows the existing legitimacy/host qualification.
pub fn transport_base_available(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> bool {
    if wing.wing_type != AirWingType::Transport
        || crate::carrier_aircraft::is_carrier_air_wing(w, wing.id)
        || w.alive.get(wing.owner as usize) != Some(&true)
        || !air_navy::is_air_base_of(w, host, wing.base_state as usize, CountryId(wing.owner))
    {
        return false;
    }
    aoww_world::shared_reads::air_base_location_static(&w.st, wing.base_state as usize).is_some_and(|base| {
        w.controller
            .get(base.province as usize)
            .is_some_and(|&holder| holder == wing.owner || host.flies_from_host(w, CountryId(wing.owner), holder))
    })
}

pub fn transport_planes_in_range(w: &World, host: &dyn NavalAirHost, wing: &AirWing, target: usize) -> u32 {
    if !transport_base_available(w, host, wing) {
        return 0;
    }
    aoww_types::cast::f64_to_u32(
        (crate::aircraft_designs::aircraft_coverage_fraction(w, host, wing, target) * wing.count as f64)
            .floor()
            .clamp(0.0, wing.count as f64),
    )
}

/// A prospective lift consumes current target weather, actual airport
/// crowding and retained region recovery, without changing the idle wing.
/// Their composition for one drop is an estimate. Standby's cached zero
/// mission efficiency is not the readiness of a prospective flight.
pub fn transport_paradrop_sorties(w: &World, host: &dyn NavalAirHost, wing: &AirWing, target: usize) -> u32 {
    let reachable = transport_planes_in_range(w, host, wing, target);
    if reachable == 0 {
        return 0;
    }
    let mut weather = match w.state_grid.weather.get(target).copied().unwrap_or(WeatherCondition::Clear) {
        WeatherCondition::MonsoonRain => w.st.defines.air_rain_efficiency as f64,
        WeatherCondition::DeepSnow => w.st.defines.air_blizzard_efficiency as f64,
        _ => 1.0,
    };
    let modifier = w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_weather_penalty);
    weather = 1.0 - (1.0 - weather) * (1.0 + modifier as f64).max(0.0);
    let readiness = (crate::carrier_aircraft::aircraft_base_crowding(w, host, wing)
        * air_navy::region_recovery(&w.st.defines, wing.wing_type, wing.days_in_zone))
    .clamp(0.05, 1.0);
    let efficiency = aoww_types::cast::f64_to_u8((readiness * weather * 100.0).round().clamp(0.0, 100.0));
    air_combat::sortie_planes(reachable, efficiency)
}

pub fn transport_cruise_speed(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<f64> {
    crate::aircraft_designs::aircraft_batch_property(w, host, wing, None, "maximum_speed")
        .or_else(|| w.st.equipment.is_empty().then_some(400.0))
        .filter(|speed| speed.is_finite() && *speed > 0.0)
}

/// Planning uses the slowest actual batch that can reach this landing
/// province. Old unassigned wings keep their representative speed.
pub fn transport_cruise_speed_to(w: &World, host: &dyn NavalAirHost, wing: &AirWing, target: usize) -> Option<f64> {
    crate::aircraft_designs::aircraft_wing_batches(w, wing)
        .into_iter()
        .filter(|&(model, count)| count > 0 && crate::aircraft_designs::aircraft_batch_reaches(w, host, wing, model, target))
        .map(|(model, _)| {
            crate::aircraft_designs::aircraft_batch_property(w, host, wing, model, "maximum_speed")
                .or_else(|| (model.is_none() && w.st.equipment.is_empty()).then_some(400.0))
        })
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .filter(|speed| speed.is_finite() && *speed > 0.0)
        .reduce(f64::min)
}

/// Apportion this flight's single takeoff budget among only the batches
/// able to reach an actual delivery province. Largest remainder and model
/// id break ties in a stable order; anonymous is last.
pub fn transport_flight_batches(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    requested: u32,
    targets: &[usize],
) -> Option<Vec<TransportFlightBatch>> {
    let mut batches = Vec::new();
    for (model, count) in crate::aircraft_designs::aircraft_wing_batches(w, wing) {
        if count == 0 || !targets.iter().any(|&target| crate::aircraft_designs::aircraft_batch_reaches(w, host, wing, model, target)) {
            continue;
        }
        let stat = |key, fallback| {
            crate::aircraft_designs::aircraft_batch_property(w, host, wing, model, key)
                .or_else(|| (model.is_none() && w.st.equipment.is_empty()).then_some(fallback))
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        let stats = AirStats {
            attack: 0.0,
            defence: aoww_types::cast::f64_to_f32(stat("air_defence", AirStats::NEUTRAL.defence as f64)?),
            agility: aoww_types::cast::f64_to_f32(stat("air_agility", AirStats::NEUTRAL.agility as f64)?),
            speed: aoww_types::cast::f64_to_f32(stat("maximum_speed", AirStats::NEUTRAL.speed as f64)?),
        };
        batches.push((model, count, stats));
    }
    let total: u64 = batches.iter().map(|b| b.1 as u64).sum();
    if total == 0 {
        return Some(Vec::new());
    }
    let flown = (requested as u64).min(total);
    let mut counts: Vec<u32> = batches.iter().map(|b| aoww_types::cast::to_u32(b.1 as u64 * flown / total)).collect();
    let allocated = counts.iter().map(|&n| n as u64).sum::<u64>();
    let mut order: Vec<usize> = (0..batches.len()).collect();
    order.sort_by(|&a, &b| {
        let ba = batches.get(a);
        let bb = batches.get(b);
        bb.map_or(0, |x| x.1 as u64 * flown % total)
            .cmp(&ba.map_or(0, |x| x.1 as u64 * flown % total))
            .then_with(|| ba.and_then(|x| x.0).unwrap_or(u32::MAX).cmp(&bb.and_then(|x| x.0).unwrap_or(u32::MAX)))
    });
    for &i in order.iter().take(aoww_types::cast::to_usize(flown - allocated)) {
        if let Some(c) = counts.get_mut(i) {
            *c += 1;
        }
    }
    Some(
        batches
            .into_iter()
            .zip(counts)
            .filter_map(|((model, _, stats), planes)| {
                (planes > 0).then_some(TransportFlightBatch { model, planes, stats, fighter_lost: 0, aa_lost: 0 })
            })
            .collect(),
    )
}

/// Combat-calibrated interception estimate, using public interception defines.
/// Each fighter fires only over a crossed region it can actually reach.
/// Losses use both fighters' and transports' actual batches where recorded;
/// old anonymous transport stock retains its researched representative.
pub fn transport_interception_batches(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    batches: Vec<TransportFlightBatch>,
    provinces: &[usize],
    zones: &[u16],
    distance: f64,
) -> TransportFlight {
    let budget = w.st.defines.air_multiplane_cap.max(0.0) as f64 * batches.iter().map(|b| b.planes as u64).sum::<u64>() as f64;
    transport_interception_batches_budget(w, host, wing, batches, provinces, zones, distance, budget, 0).0
}

pub fn transport_interception_batches_budget(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    mut batches: Vec<TransportFlightBatch>,
    provinces: &[usize],
    zones: &[u16],
    distance: f64,
    budget: f64,
    event_salt: u64,
) -> (TransportFlight, f64) {
    let sorties: u32 = batches.iter().map(|b| b.planes).sum();
    let mut outcome =
        TransportSortie { wing: wing.id, owner: wing.owner, day: w.day, sorties, survived: sorties, disruption: 0, aa_lost: 0 };
    if sorties == 0 || zones.is_empty() {
        return (TransportFlight { outcome, batches }, budget);
    }
    let d = &w.st.defines;
    let contact = if d.air_interception_distance_scale > 0.0 {
        (distance / d.air_interception_distance_scale as f64 / zones.len() as f64).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if contact == 0.0 {
        return (TransportFlight { outcome, batches }, budget);
    }
    let src = crate::aircraft_service::SortieSource::new(w, host);
    let mut expected_by_batch = vec![0.0f64; batches.len()];
    let mut disrupted_by_batch = vec![0.0f64; batches.len()];
    let mut fighters: Vec<_> = w
        .air
        .wings
        .iter()
        .filter(|f| {
            f.wing_type == AirWingType::Fighter
                && matches!(f.mission, AirMission::AirSuperiority | AirMission::Interception)
                && w.alive.get(f.owner as usize) == Some(&true)
        })
        .collect();
    fighters.sort_by_key(|f| f.id);
    let fighter_stats = |f: &AirWing| -> Vec<(u32, AirStats)> {
        let a = crate::air_operations::air_mission_assessment(w, host, f);
        if a.sorties == 0 {
            return Vec::new();
        }
        if w.air.air_service.aircraft_service.wing_assignment(f.id).is_some() {
            let Ok(rows) = w.air.air_service.aircraft_service.wing_sortie_batches(&src, f.owner, f.id, a.sorties, a.efficiency) else {
                return Vec::new();
            };
            rows.into_iter()
                .map(|b| {
                    (
                        b.planes,
                        AirStats { attack: b.stats.attack, defence: b.stats.defence, agility: b.stats.agility, speed: b.stats.speed },
                    )
                })
                .collect()
        } else {
            vec![(
                a.sorties,
                w.st.equipment.aircraft.representative_shared(
                    &w.st.tech,
                    w.research.researched.get(f.owner as usize).map_or(&[][..], Vec::as_slice),
                    AirWingType::Fighter,
                ),
            )]
        }
    };
    let mut attack_budget = budget.max(0.0);
    for &zone in zones {
        let mut zone_disruption = vec![0.0; batches.len()];
        // Share hostile fire among the owner's other flying targets as well,
        // rather than giving every transport wing an entire fighter force.
        let others: u64 = w
            .air
            .wings
            .iter()
            .filter(|f| {
                f.id != wing.id
                    && host.is_ally(w, CountryId(f.owner), CountryId(wing.owner))
                    && f.target_zone == Some(zone)
                    && (f.combat_role().is_some()
                        || f.is_raiding_bomber()
                        || (f.wing_type == AirWingType::Transport && f.mission == AirMission::AirSupply))
            })
            .map(|f| crate::air_operations::air_mission_assessment(w, host, f).sorties as u64)
            .sum();
        let share = sorties as f64 / (others + sorties as u64) as f64;
        let escort_power = fighters
            .iter()
            .filter(|escort| {
                host.is_ally(w, CountryId(wing.owner), CountryId(escort.owner))
                    && escort.mission == AirMission::AirSuperiority
                    && escort.target_zone == Some(zone)
                    && fighters.iter().any(|enemy| {
                        enemy.target_zone == Some(zone)
                            && w.wars.at_war(wing.owner, enemy.owner)
                            && w.wars.at_war(escort.owner, enemy.owner)
                    })
                    && provinces.iter().any(|&p| {
                        w.st.prov_air_zone.get(p).copied() == Some(zone)
                            && crate::aircraft_designs::aircraft_coverage_fraction(w, host, escort, p) > 0.0
                    })
            })
            .map(|escort| {
                let bonus = aces::ace_bonus(w, escort.id, escort.count);
                fighter_stats(escort)
                    .into_iter()
                    .map(|(n, mut stats)| {
                        stats.attack = aoww_types::cast::f64_to_f32(stats.attack as f64 * bonus.attack);
                        stats.agility = aoww_types::cast::f64_to_f32(stats.agility as f64 * bonus.agility);
                        stats.speed = aoww_types::cast::f64_to_f32(stats.speed as f64 * bonus.speed);
                        air_combat::disruption_escort_power(n as f64 * share, &stats, d)
                    })
                    .sum::<f64>()
            })
            .sum::<f64>();
        for f in &fighters {
            if f.target_zone != Some(zone) || !w.wars.at_war(wing.owner, f.owner) {
                continue;
            }
            if !provinces.iter().any(|&p| {
                w.st.prov_air_zone.get(p).copied() == Some(zone) && crate::aircraft_designs::aircraft_coverage_fraction(w, host, f, p) > 0.0
            }) {
                continue;
            }
            let a = crate::air_operations::air_mission_assessment(w, host, f);
            if a.sorties == 0 {
                continue;
            }
            let bonus = aces::ace_bonus(w, f.id, f.count);
            let stats: Vec<(u32, AirStats)> = if w.air.air_service.aircraft_service.wing_assignment(f.id).is_some() {
                let Ok(batches) = w.air.air_service.aircraft_service.wing_sortie_batches(&src, f.owner, f.id, a.sorties, a.efficiency)
                else {
                    continue;
                };
                batches
                    .into_iter()
                    .map(|b| {
                        (
                            b.planes,
                            AirStats { attack: b.stats.attack, defence: b.stats.defence, agility: b.stats.agility, speed: b.stats.speed },
                        )
                    })
                    .collect()
            } else {
                vec![(
                    a.sorties,
                    w.st.equipment.aircraft.representative_shared(
                        &w.st.tech,
                        w.research.researched.get(f.owner as usize).map_or(&[][..], Vec::as_slice),
                        AirWingType::Fighter,
                    ),
                )]
            };
            let cap = (d.air_multiplane_cap as f64 * sorties as f64 / (a.sorties as f64 * share)).min(1.0);
            for (n, stats) in stats {
                let attackers = (n as f64 * share * cap).min(attack_budget);
                attack_budget -= attackers;
                let attacker = AirStats {
                    attack: aoww_types::cast::f64_to_f32(stats.attack as f64 * bonus.attack),
                    speed: aoww_types::cast::f64_to_f32(stats.speed as f64 * bonus.speed),
                    agility: aoww_types::cast::f64_to_f32(stats.agility as f64 * bonus.agility),
                    defence: stats.defence,
                };
                for (i, transport) in batches.iter().enumerate() {
                    // Use the same additive agility/relative/absolute speed
                    // combination as ordinary air combat, on actual batches.
                    let target = AirStats {
                        attack: transport.stats.attack,
                        defence: transport.stats.defence,
                        speed: transport.stats.speed,
                        agility: transport.stats.agility,
                    };
                    let lethal = attackers
                        * attacker.attack as f64
                        * d.air_damage_stats_mult as f64
                        * d.air_damage_scale as f64
                        * (24.0 / (2.0 * d.air_hours_delay_after_combat as f64).max(1.0))
                        * d.air_interception_damage_scale as f64
                        * contact
                        * air_combat::damage_factor(&attacker, &target, d)
                        * a.night_effect
                        / (transport.stats.defence as f64 * d.air_plane_hp_per_defence as f64).max(0.001)
                        * transport.planes as f64
                        / sorties as f64;
                    if let Some(slot) = expected_by_batch.get_mut(i) {
                        *slot += lethal;
                    }
                    // Escort suppression belongs only to delivery failure;
                    // it cannot refund an independently accepted shoot-down.
                    if let Some(slot) = zone_disruption.get_mut(i) {
                        *slot += air_combat::disruption_attack_power(
                            attackers,
                            &attacker,
                            crate::air_hour_runtime::air_hour_detection(w, host, CountryId(f.owner), zone),
                            false,
                            d,
                        ) * contact
                            * transport.planes as f64
                            / sorties as f64;
                    }
                }
            }
        }
        let received = zone_disruption.iter().sum::<f64>();
        let retained = if received > 0.0 { (1.0f64 - escort_power / received).clamp(0.0, 1.0) } else { 0.0 };
        for (total, zone) in disrupted_by_batch.iter_mut().zip(zone_disruption) {
            *total += zone * retained;
        }
    }
    for (batch, raw) in batches.iter_mut().zip(expected_by_batch) {
        let expected = raw.clamp(0.0, batch.planes as f64);
        let salt = 0x7A4A_1900 ^ event_salt ^ batch.model.map_or(0, |id| (id as u64 + 1) << 32);
        batch.fighter_lost = (aoww_types::cast::f64_to_u32(expected.floor())
            + u32::from(aces::roll(Stream::TransportFlight, w.day, wing.id as u64, salt) < expected.fract()))
        .min(batch.planes);
        outcome.survived -= batch.fighter_lost;
    }
    let disrupted = batches
        .iter()
        .zip(disrupted_by_batch)
        .map(|(batch, units)| {
            let survived = batch.planes.saturating_sub(batch.fighter_lost) as f64;
            survived * (1.0 - air_combat::disruption_damage_factor(units, survived, &batch.stats, d))
        })
        .sum::<f64>();
    outcome.disruption =
        aoww_types::cast::f64_to_u32((disrupted / outcome.survived.max(1) as f64 * 1_000_000.0).round().clamp(0.0, 1_000_000.0));
    (TransportFlight { outcome, batches }, attack_budget)
}

/// Compatibility view for callers that inspect an uncommitted anonymous
/// flight. Runtime missions use `transport_interception_batches` with the
/// precise actual takeoff list instead.
pub fn transport_interception(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    sorties: u32,
    provinces: &[usize],
    zones: &[u16],
    distance: f64,
) -> TransportSortie {
    let researched = w.research.researched.get(wing.owner as usize).map(Vec::as_slice).unwrap_or(&[]);
    let stats = w.st.equipment.aircraft.representative_shared(&w.st.tech, researched, AirWingType::Transport);
    transport_interception_batches(
        w,
        host,
        wing,
        vec![TransportFlightBatch { model: None, planes: sorties, stats, fighter_lost: 0, aa_lost: 0 }],
        provinces,
        zones,
        distance,
    )
    .outcome
}

/// Independent target-state static AA uses the same public coefficients as
/// the existing bombing-AA estimate, against this flight's physical survivors.
/// A positive airborne AA-defense bonus scales this source only. The native
/// closed-source combination is unknown; the 1-bonus reduction is an estimate.
pub fn paradrop_static_aa(w: &World, wing: &AirWing, target: u32, aa_defense: f32, flight: &mut TransportFlight) {
    if flight.outcome.survived == 0 {
        return;
    }
    let p = target as usize;
    let Some(&controller) = w.controller.get(p) else {
        return;
    };
    let Some(s) = state_of_province(w, target) else {
        return;
    };
    if s >= w.st.states.len() || !w.wars.at_war(wing.owner, controller.raw()) || !w.wars.at_war(wing.owner, state_holder(w, s)) {
        return;
    }
    let holder = state_holder(w, s);
    let strength = crate::air_defense::state_aa_strength(w, s);
    let hit_factor = w.countries.country_mods.get(holder as usize).map_or(0.0, |m| m.static_anti_air_hit_chance_factor as f64);
    let chance = w.st.defines.air_aa_plane_damage_chance as f64 * (1.0 + hit_factor).max(0.0);
    let power = strength * chance * w.st.defines.air_aa_plane_damage_factor as f64 * (1.0 - aa_defense as f64).max(0.0);
    if power.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    for batch in &mut flight.batches {
        let surviving = batch.planes - batch.fighter_lost;
        if surviving == 0 {
            continue;
        }
        let expected = (power / (batch.stats.defence as f64).max(0.1) * surviving as f64).clamp(0.0, surviving as f64);
        let salt = 0xAA_160000 ^ target as u64 ^ batch.model.map_or(0, |id| (id as u64 + 1) << 32);
        let roll = aces::roll(Stream::TransportFlight, w.day, wing.id as u64, salt);
        batch.aa_lost = (aoww_types::cast::f64_to_u32(expected.floor()) + u32::from(roll < expected.fract())).min(surviving);
        flight.outcome.aa_lost += batch.aa_lost;
        flight.outcome.survived -= batch.aa_lost;
    }
}

/// A physical airborne flight owns its wings until the complete return
/// outcome is archived, including the outbound reservation before takeoff.
pub fn airborne_transport_wing_reserved(w: &World, wing: u32) -> bool {
    w.air.airborne_runtime.flights.iter().any(|flight| flight.wings.iter().any(|actor| actor.wing == wing))
}

/// Validate the entire batch debit before changing the ledger, wing,
/// national stock, fuel or the same-day cache. Reserves never fly.
pub fn commit_transport_flight(world: &mut World, host: &dyn NavalAirHost, flight: TransportFlight, mission: usize) -> Result<(), String> {
    let s = flight.outcome;
    let pos = world
        .air
        .wings
        .iter()
        .position(|w| w.id == s.wing && w.owner == s.owner && w.wing_type == AirWingType::Transport)
        .ok_or("transport flight wing is missing")?;
    let lost = s.sorties.checked_sub(s.survived).ok_or("transport survivors exceed sorties")?;
    if s.sorties == 0
        || world.air.wings.get(pos).is_none_or(|w| s.sorties > w.count)
        || lost > aoww_types::cast::to_u32(world.pools.transports.get(s.owner as usize).copied().unwrap_or(0).max(0))
        || airborne_transport_wing_reserved(world, s.wing)
        || world.logistics.transit.transport_sorties.iter().any(|old| old.day == s.day && old.wing == s.wing)
    {
        return Err("transport flight budget or cache mismatch".into());
    }
    let counted = flight.batches.iter().map(|b| b.planes as u64).sum::<u64>();
    let fighter = flight.batches.iter().map(|b| b.fighter_lost as u64).sum::<u64>();
    let aa = flight.batches.iter().map(|b| b.aa_lost as u64).sum::<u64>();
    if counted != s.sorties as u64
        || fighter + aa != lost as u64
        || aa != s.aa_lost as u64
        || flight.batches.iter().any(|b| b.fighter_lost + b.aa_lost > b.planes)
    {
        return Err("transport flight batch losses are inconsistent".into());
    }
    let source = crate::aircraft_service::ledger_source(world, host);
    let mut ledger = world.air.air_service.aircraft_service.clone();
    crate::aircraft_service::transfers::prepare_aircraft_role(world, &mut ledger, s.owner, ServiceRole::Transport, &source)?;
    let losses: Vec<_> = flight
        .batches
        .iter()
        .filter_map(|b| {
            let n = b.fighter_lost + b.aa_lost;
            (n > 0).then_some((b.model, n))
        })
        .collect();
    if !losses.is_empty() {
        ledger.apply_losses(s.owner, s.wing, &losses).map_err(|e| e.to_string())?;
    }
    let burn = air_transport::transport_fuel_cost_for(world, host, CountryId(s.owner), s.sorties, mission);
    crate::aircraft_service::commit_aircraft_service_with_crew(world, host, ledger, false)?;
    if let Some(wing) = world.air.wings.get_mut(pos) {
        wing.count -= lost;
    }
    world.pools.debit(Asset::Transports, s.owner as usize, aoww_types::cast::to_i32(lost));
    if let Some(fuel) = world.pools.fuel_mut(s.owner as usize) {
        *fuel = fuel.saturating_sub(burn).max(0);
    }
    world.logistics.transit.transport_sorties.push(s);
    world.logistics.transit.transport_sorties.sort_by_key(|s| (s.day, s.wing));
    Ok(())
}

pub fn intercept_air_supply_transports(world: &mut World, host: &dyn NavalAirHost) {
    world.logistics.transit.transport_sorties.retain(|s| s.day == world.day);
    let mut flights = Vec::new();
    let mut fuel_left = world.pools.fuel.clone();
    let mut wings: Vec<_> = world.air.wings.iter().collect();
    wings.sort_by_key(|w| w.id);
    for w in wings {
        if w.wing_type != AirWingType::Transport
            || w.mission != AirMission::AirSupply
            || world.alive.get(w.owner as usize) != Some(&true)
            || !transport_base_available(world, host, w)
            || world.logistics.transit.lifts.iter().any(|l| l.wing == w.id && l.until_day > world.day)
            || airborne_transport_wing_reserved(world, w.id)
            || world.logistics.transit.transport_sorties.iter().any(|s| s.wing == w.id)
        {
            continue;
        }
        let Some(zone) = w.target_zone else { continue };
        let a = crate::air_operations::air_mission_assessment(world, host, w);
        if a.blocked.is_some() {
            continue;
        }
        // Assessment owns weather, physical range coverage and national
        // efficiency. A stale/manual readiness value may lower it only.
        let mut sorties = a.sorties.min(air_combat::sortie_planes(w.count, w.mission_efficiency));
        let unit_cost = air_transport::transport_fuel_cost_for(world, host, CountryId(w.owner), 1, air_transport::AIR_SUPPLY_MISSION_INDEX);
        if unit_cost > 0 {
            let available = fuel_left.get(w.owner as usize).copied().unwrap_or(0).max(0);
            let cost =
                air_transport::transport_fuel_cost_for(world, host, CountryId(w.owner), sorties, air_transport::AIR_SUPPLY_MISSION_INDEX);
            if cost > available {
                // Integer fuel is charged with a final ceiling; use a
                // monotone integer search so tiny costs do not round a
                // plane's .35 fuel up to 1 before multiplying.
                let (mut low, mut high) = (0, sorties);
                while low < high {
                    let mid = low + (high - low).div_ceil(2);
                    if air_transport::transport_fuel_cost_for(world, host, CountryId(w.owner), mid, air_transport::AIR_SUPPLY_MISSION_INDEX)
                        <= available
                    {
                        low = mid;
                    } else {
                        high = mid - 1;
                    }
                }
                sorties = low;
            }
        }
        if sorties == 0 {
            continue;
        }
        let mut zones = Vec::new();
        let mut provinces = Vec::new();
        let mut distance = 0.0f64;
        let mut targets: Vec<_> = world
            .divisions
            .iter()
            .filter(|div| {
                air_transport::air_supply_recipient(world, host, CountryId(w.owner), div.owner, div.loc as usize)
                    && div.strength > 0
                    && !crate::naval_invasion::division_at_sea(world, div.id)
                    && world.st.prov_air_zone.get(div.loc as usize) == Some(&zone)
                    && transport_planes_in_range(world, host, w, div.loc as usize) > 0
            })
            .map(|div| div.loc as usize)
            .collect();
        targets.sort_unstable();
        targets.dedup();
        for target in targets.iter().copied() {
            if let Some(route) = crate::paradrop::paradrop_air_route_zones(world, w.base_state, target) {
                zones.extend(route);
            }
            if let Some(route) = crate::paradrop::paradrop_air_route_provinces(world, w.base_state, target) {
                provinces.extend(route);
            }
            distance = distance.max(
                crate::paradrop::paradrop_km(world, w.base_state, target).unwrap_or(0.0) as f64
                    * world.st.defines.naval_range_to_ingame_distance as f64,
            );
        }
        if zones.is_empty() {
            continue;
        }
        let Some(batches) = transport_flight_batches(world, host, w, sorties, &targets) else {
            host.diag(&format!("transport flight has unresolved model attributes: wing {}", w.id));
            continue;
        };
        let sorties = batches.iter().map(|b| b.planes).sum::<u32>();
        if sorties == 0 {
            continue;
        }
        zones.sort_unstable();
        zones.dedup();
        provinces.sort_unstable();
        provinces.dedup();
        flights.push(transport_interception_batches(world, host, w, batches, &provinces, &zones, distance));
        if let Some(fuel) = fuel_left.get_mut(w.owner as usize) {
            *fuel = fuel.saturating_sub(air_transport::transport_fuel_cost_for(
                world,
                host,
                CountryId(w.owner),
                sorties,
                air_transport::AIR_SUPPLY_MISSION_INDEX,
            ));
        }
    }
    flights.sort_by_key(|s| s.outcome.wing);
    // All flight damage uses the same pre-loss snapshot.
    for flight in flights {
        if let Err(e) = commit_transport_flight(world, host, flight, air_transport::AIR_SUPPLY_MISSION_INDEX) {
            host.diag(&format!("transport flight refused: {e}"));
        }
    }
    world.air.wings.retain(|w| w.count > 0);
    crate::air_wing_names::reconcile_air_wing_names(world);
}

pub fn air_supply_transport_sorties(world: &World, host: &dyn NavalAirHost, w: &AirWing) -> f64 {
    if w.wing_type != AirWingType::Transport
        || w.mission != AirMission::AirSupply
        || !transport_base_available(world, host, w)
        || world.logistics.transit.lifts.iter().any(|l| l.wing == w.id && l.until_day > world.day)
        || airborne_transport_wing_reserved(world, w.id)
        || crate::air_operations::air_mission_assessment(world, host, w).blocked.is_some()
    {
        return 0.0;
    }
    world.logistics.transit.transport_sorties.iter().find(|s| s.day == world.day && s.wing == w.id && s.owner == w.owner).map_or(0.0, |s| {
        // A same-day physical withdrawal may reduce delivery. Weather
        // and readiness already reduced the committed flight once.
        let still_available = s.survived.min(w.count);
        still_available as f64 * (1.0 - s.disruption as f64 / 1_000_000.0)
    })
}

/// The saved transport stock and the day's transport sortie outcomes.
pub fn state_transports(w: &mut World, b: &mut Bin) {
    let n = w.st.n_countries;
    b.vec(w.pools.column_mut(Asset::Transports));
    if !b.writing() && (w.pools.transports.len() != n || w.pools.transports.iter().any(|&t| t < 0)) {
        b.fail("invalid transport plane stock");
    }
    b.vec(&mut w.logistics.transit.transport_sorties);
    if !b.writing()
        && (w.logistics.transit.transport_sorties.windows(2).any(|s| matches!(s, [a, b] if (a.day, a.wing) >= (b.day, b.wing)))
            || w.logistics.transit.transport_sorties.iter().any(|s| {
                s.owner as usize >= n
                    || s.day > w.day
                    || s.sorties == 0
                    || s.survived > s.sorties
                    || s.aa_lost > s.sorties.saturating_sub(s.survived)
                    || s.disruption > 1_000_000
            }))
    {
        b.fail("invalid transport sortie outcomes");
    }
}
