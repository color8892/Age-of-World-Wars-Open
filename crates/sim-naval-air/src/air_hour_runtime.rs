//! v164 absolute aviation windows and user-selected carrier turnaround phases.
//! Daily fuel and XP receipts remain in AirWingFlight; transient phase inputs are never saved.
use crate::air_defense::{AirDetection, air_detection, air_detection_with_assessments_and_radar, radar_range, radar_state_center};
use crate::air_operations::air_mission_assessment_batch_at;
use crate::air_recon::tick_air_recon;
use crate::air_training::{gain_air_wing_xp, prepare_air_flights_day};
use crate::air_wing_names::reconcile_air_wing_names;
use crate::aircraft_service::air_accidents;
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use crate::carrier_recovery::carrier_recovery;
use crate::naval_air_recon::tick_naval_air_recon;
use crate::{AirMission, AirMissionAssessment, CountryId, NavalAirHost, NavalMission};
use aoww_navy::naval_ship_runtime::ShipId;
use aoww_save::{Bin, Saveable};
use aoww_world::World;
use rayon::iter::{IndexedParallelIterator, IntoParallelRefIterator, ParallelIterator};
use std::collections::{BTreeMap, BTreeSet};

pub use aoww_air_service::hour_records::{AirCombatReceipt, AirCountryXp, AirSearchWindow, CarrierSortie, NavalHourCarry};
pub use aoww_world::state::air_hour_runtime::{AirWingClock, PendingCarrierAir};

pub fn air_combat_interval(w: &World, mission: AirMission) -> u64 {
    let multiplier = if mission == AirMission::PortStrike { w.st.defines.air_port_strikes_delay_multiplier as f64 } else { 1.0 };
    aoww_types::cast::f64_to_u64((2.0 * w.st.defines.air_hours_delay_after_combat as f64 * multiplier).ceil().max(1.0))
}

fn clock_position(rows: &[AirWingClock], hint: usize, id: u32) -> Result<usize, usize> {
    if rows.get(hint).is_some_and(|r| r.wing == id) { Ok(hint) } else { rows.binary_search_by_key(&id, |r| r.wing) }
}

pub fn air_search_hour(world: &mut World, host: &dyn NavalAirHost, hour: u64) {
    let clock_profile = host.hot_profile_named("air search clock update");
    if world.air.wings.is_empty() {
        world.air.hour_runtime.wings.clear();
        world.air.hour_runtime.windows.clear();
        if world.air.hour_runtime.sorties.is_empty() {
            return;
        }
    } else {
        // Stable rosters already have a clock for each wing. Transfers and
        // reordered or missing rows still need an identity-based reconciliation.
        let clocks = &world.air.hour_runtime.wings;
        if clocks.len() != world.air.wings.len() || !clocks.iter().zip(&world.air.wings).all(|(r, w)| (r.wing, r.owner) == (w.id, w.owner))
        {
            let mut active_wings: Vec<_> = world.air.wings.iter().map(|w| (w.id, w.owner)).collect();
            active_wings.sort_unstable();
            world.air.hour_runtime.wings.retain(|r| active_wings.binary_search(&(r.wing, r.owner)).is_ok());
        }
        let mut active_window_keys: Vec<(u16, u16)> = world
            .air
            .wings
            .iter()
            .filter(|w| w.count > 0 && !matches!(w.mission, AirMission::None | AirMission::Training))
            .filter_map(|w| w.target_zone.map(|z| (w.owner, z)))
            .collect();
        active_window_keys.sort_unstable();
        active_window_keys.dedup();
        world.air.hour_runtime.windows.retain(|r| active_window_keys.binary_search(&(r.owner, r.zone)).is_ok());
        if !world.air.wings.iter().any(|w| w.count > 0 && w.mission != AirMission::None) && world.air.hour_runtime.sorties.is_empty() {
            return;
        }
    }
    world.air.hour_runtime.hour = Some(hour);
    if world.air.hour_runtime.last_search_hour.is_some_and(|last| last >= hour) {
        return;
    }
    world.air.hour_runtime.combat_zones.clear();
    world.air.hour_runtime.detection.clear();
    world.air.hour_runtime.mission_completion.clear();
    world.air.hour_runtime.batch_mission_completion.clear();
    world.air.hour_runtime.strike_filter = None;
    let previous = world.air.hour_runtime.last_search_hour;
    let combat_interval = air_combat_interval(world, AirMission::AirSuperiority);
    for idx in 0..world.air.wings.len() {
        let Some((wing_id, wing_owner, wing_zone, wing_mission, wing_days_in_zone)) =
            world.air.wings.get(idx).map(|w| (w.id, w.owner, w.target_zone, w.mission, w.days_in_zone))
        else {
            continue;
        };
        let interval = air_combat_interval(world, wing_mission);
        let rows = &mut world.air.hour_runtime.wings;
        let (existed, i) = match clock_position(rows, idx, wing_id) {
            Ok(i) => (true, i),
            Err(i) => {
                rows.insert(
                    i,
                    AirWingClock {
                        wing: wing_id,
                        owner: wing_owner,
                        zone: wing_zone,
                        mission: wing_mission,
                        region_hours: wing_days_in_zone as u64 * 24,
                        next_strike: hour.saturating_add(interval),
                        combat_ready: hour.saturating_add(combat_interval),
                        active: false,
                    },
                );
                (false, i)
            }
        };
        let Some(row) = rows.get_mut(i) else { continue };
        let changed = row.owner != wing_owner
            || row.zone != wing_zone
            || row.mission != wing_mission
            || (row.region_hours / 24).min(u16::MAX as u64) != wing_days_in_zone as u64;
        if changed {
            *row = AirWingClock {
                wing: wing_id,
                owner: wing_owner,
                zone: wing_zone,
                mission: wing_mission,
                region_hours: wing_days_in_zone as u64 * 24,
                next_strike: hour.saturating_add(interval),
                combat_ready: hour.saturating_add(combat_interval),
                active: false,
            };
        } else if existed
            && row.active
            && let Some(prev) = previous
        {
            row.region_hours = row.region_hours.saturating_add(hour.saturating_sub(prev));
        }
        let days = aoww_types::cast::to_u16((row.region_hours / 24).min(u16::MAX as u64));
        if let Some(wing) = world.air.wings.get_mut(idx) {
            wing.days_in_zone = days;
        }
    }
    drop(clock_profile);
    let funding_profile = host.hot_profile_named("air search flight funding");
    prepare_air_flights_day(world, host);
    drop(funding_profile);
    let assessment_profile = host.hot_profile_named("air search assessments presence");
    // Search and detection read one projection of this hour. Only the
    // current batch shares base loads, reach, weather and daylight.
    let assessments = air_mission_assessment_batch_at(world, host, hour);
    for (idx, (wing, assessment)) in world.air.wings.iter().zip(&assessments).enumerate() {
        let active = assessment.blocked.is_none() && !matches!(wing.mission, AirMission::None | AirMission::Training);
        let rows = &mut world.air.hour_runtime.wings;
        if let Ok(i) = clock_position(rows, idx, wing.id)
            && let Some(slot) = rows.get_mut(i)
        {
            slot.active = active;
        }
    }
    crate::air_navy::air_ops::refresh_air_operation_presence_with_assessments(world, host, &assessments);
    let mut keys: Vec<_> = world
        .air
        .wings
        .iter()
        .zip(&assessments)
        .filter(|(w, a)| {
            w.count > 0
                && w.target_zone.is_some()
                && !matches!(w.mission, AirMission::None | AirMission::Training | AirMission::AirSupply)
                // The assessment already rejects reserved wings on the same snapshot.
                && a.blocked.is_none()
        })
        .filter_map(|(w, _)| w.target_zone.map(|z| (z, w.owner)))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    world.air.hour_runtime.windows.retain(|w| keys.binary_search(&(w.zone, w.owner)).is_ok());
    let interval = air_combat_interval(world, AirMission::AirSuperiority);
    drop(assessment_profile);
    let detection_profile = host.hot_profile_named("air search detection batch");
    let detections = if keys.is_empty() { Vec::new() } else { air_search_detections(world, host, &keys, hour, &assessments) };
    drop(detection_profile);
    let window_profile = host.hot_profile_named("air search window commit");
    for ((zone, owner), d) in keys.into_iter().zip(detections) {
        let rows = &mut world.air.hour_runtime.windows;
        let i = match rows.binary_search_by_key(&(zone, owner), |w| (w.zone, w.owner)) {
            Ok(i) => i,
            Err(i) => {
                rows.insert(
                    i,
                    AirSearchWindow {
                        owner,
                        zone,
                        start: hour,
                        due: hour.saturating_add(interval),
                        no_contact: 1.0,
                        efficiency: d.efficiency,
                    },
                );
                i
            }
        };
        if let Some(row) = rows.get_mut(i) {
            if hour >= row.due {
                world.air.hour_runtime.combat_zones.insert(zone);
                world.air.hour_runtime.detection.insert((zone, owner), (1.0 - row.no_contact) * row.efficiency);
                row.start = hour;
                row.due = hour.saturating_add(interval);
                row.no_contact = 1.0;
            }
            row.no_contact *= 1.0 - d.chance;
            row.efficiency = d.efficiency;
        }
    }
    drop(window_profile);
    let recon_profile = host.hot_profile_named("air search naval recon");
    tick_naval_air_recon(world, host, hour);
    drop(recon_profile);
    world.air.hour_runtime.last_search_hour = Some(hour);
}

pub fn air_search_detections(
    w: &World,
    host: &dyn NavalAirHost,
    keys: &[(u16, u16)],
    hour: u64,
    assessments: &[AirMissionAssessment],
) -> Vec<AirDetection> {
    let mut owners: Vec<u16> = keys.iter().map(|&(_, owner)| owner).collect();
    owners.sort_unstable();
    owners.dedup();
    let d = &w.st.defines;
    let active_radars: Vec<(u16, ((f64, f64), f64))> = w
        .buildings
        .state_radar
        .iter()
        .enumerate()
        .filter_map(|(s, &level)| {
            if level == 0 {
                return None;
            }
            let holder = crate::state_holder(w, s);
            if w.alive.get(holder as usize) != Some(&true) {
                return None;
            }
            radar_state_center(w, host, s).map(|center| (holder, (center, radar_range(level, d))))
        })
        .collect();
    let collect_owner_radars = |owner: u16| -> (u16, Vec<((f64, f64), f64)>) {
        if active_radars.is_empty() || w.alive.get(owner as usize) != Some(&true) {
            return (owner, Vec::new());
        }
        let stations = active_radars
            .iter()
            .filter_map(|&(holder, station)| {
                (!w.wars.at_war(owner, holder) && (holder == owner || host.is_ally(w, CountryId(owner), CountryId(holder))))
                    .then_some(station)
            })
            .collect();
        (owner, stations)
    };
    let radar_by_owner: Vec<(u16, Vec<((f64, f64), f64)>)> =
        if !active_radars.is_empty() && aoww_types::parallel::RADAR_OWNERS.open(owners.len()) {
            owners.par_iter().with_min_len(8).map(|&owner| collect_owner_radars(owner)).collect()
        } else {
            owners.iter().map(|&owner| collect_owner_radars(owner)).collect()
        };
    let summary: Vec<(bool, u32)> = assessments.iter().map(|a| (a.blocked.is_some(), a.sorties)).collect();
    let detect = |&(zone, owner): &(u16, u16)| {
        let stations = radar_by_owner
            .binary_search_by_key(&owner, |&(o, _)| o)
            .ok()
            .and_then(|i| radar_by_owner.get(i))
            .map_or(&[][..], |entry| entry.1.as_slice());
        air_detection_with_assessments_and_radar(w, host, CountryId(owner), zone, hour, &summary, stations)
    };
    if aoww_types::parallel::AIR_DETECTION_KEYS.open(keys.len()) {
        keys.par_iter().with_min_len(4).map(detect).collect()
    } else {
        keys.iter().map(detect).collect()
    }
}

pub fn air_combat_hour(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    if w.air.hour_runtime.combat_zones.is_empty() {
        return;
    }
    if w.air.hour_runtime.last_combat_hour.is_some_and(|last| last >= hour) {
        return;
    }
    w.air.hour_runtime.hour = Some(hour);
    if !w.air.hour_runtime.combat_zones.is_empty() {
        let _profile = host.hot_profile_named("air hour: combat");
        crate::air_navy::air_ops::air_combat(w, host);
    }
    w.air.hour_runtime.last_combat_hour = Some(hour);
}

pub fn air_strikes_hour(world: &mut World, host: &dyn NavalAirHost, hour: u64) {
    if world.air.hour_runtime.carrier_attacks.is_empty()
        && !world.air.wings.iter().any(|w| w.count > 0 && w.mission != AirMission::None)
        && world.air.hour_runtime.sorties.is_empty()
        && !world.intel.effects.strikes.iter().any(|r| r.launched && !r.finished)
    {
        return;
    }
    if world.air.hour_runtime.last_strike_hour.is_some_and(|last| last >= hour) {
        return;
    }
    world.air.hour_runtime.hour = Some(hour);
    let profile = host.hot_profile_named("air hour: carrier attacks");
    if world.air.hour_runtime.carrier_attacks.is_empty() {
        // The same named ships would be counted twice without any intervening
        // mutation. Counts cancel, but navigation and contacts still need pruning.
        crate::naval_ships::refresh_naval_roster(world, host);
    } else {
        let before = crate::naval_ships::named_counts(world);
        for mut p in std::mem::take(&mut world.air.hour_runtime.carrier_attacks) {
            for ship in p.sides.iter_mut().flatten() {
                if let Some(now) = world.naval.runtime.ship(ship.id) {
                    ship.owner = now.owner;
                    ship.hp = now.hp;
                } else {
                    ship.hp = 0.0;
                }
            }
            let [s0, s1] = &p.sides;
            let [d0, d1] = &p.detected;
            crate::carrier_battle::tick_carrier_battle_air_with_positioning(
                world,
                host,
                p.zone,
                p.hour,
                p.start,
                [s0, s1],
                [d0, d1],
                p.positioning,
            );
        }
        crate::naval_ships::synchronize_naval_counts(world, host, &before);
    }
    drop(profile);
    let profile = host.hot_profile_named("air hour: due strikes and recon");
    if world.air.hour_runtime.wings.iter().any(|r| hour >= r.next_strike) {
        let due: BTreeSet<_> = world.air.hour_runtime.wings.iter().filter(|r| hour >= r.next_strike).map(|r| r.wing).collect();
        world.air.hour_runtime.strike_filter = Some(due);
        crate::air_navy::air_ops::refresh_air_presence_and_resolve_strikes(world, host);
        tick_air_recon(world, host);
        let due = world.air.hour_runtime.strike_filter.take().unwrap_or_default();
        let mut intervals: Vec<_> = world.air.wings.iter().map(|w| (w.id, air_combat_interval(world, w.mission))).collect();
        intervals.sort_unstable_by_key(|x| x.0);
        for r in &mut world.air.hour_runtime.wings {
            if due.contains(&r.wing) {
                let interval = intervals.binary_search_by_key(&r.wing, |x| x.0).ok().and_then(|i| intervals.get(i)).map_or(8, |x| x.1);
                r.next_strike = hour.saturating_add(interval);
            }
        }
    }
    drop(profile);
    let profile = host.hot_profile_named("air hour: coordinated strikes");
    host.coordinated_strikes_hour(world, hour);
    drop(profile);
    let profile = host.hot_profile_named("air hour: accidents");
    air_accidents(world, host);
    drop(profile);
    let profile = host.hot_profile_named("air hour: carrier reconcile");
    reconcile_carrier_air_wings(world, host);
    drop(profile);
    let profile = host.hot_profile_named("air hour: presence refresh");
    crate::air_navy::air_ops::refresh_air_operation_presence(world, host);
    drop(profile);
    if world.air.wings.is_empty() {
        world.air.hour_runtime.wings.clear();
    } else if world.air.hour_runtime.wings.len() <= 16 {
        world.air.hour_runtime.wings.retain(|r| world.air.wings.iter().any(|w| w.id == r.wing && w.owner == r.owner));
    } else {
        let mut valid: Vec<(u32, u16)> = world.air.wings.iter().map(|w| (w.id, w.owner)).collect();
        valid.sort_unstable();
        world.air.hour_runtime.wings.retain(|r| valid.binary_search(&(r.wing, r.owner)).is_ok());
    }
    host.record_air_support_probe(world, hour);
    world.air.hour_runtime.last_strike_hour = Some(hour);
}

pub fn air_hour_now(w: &World) -> Option<u64> {
    w.air.hour_runtime.hour.filter(|h| h / 24 == w.day as u64)
}

pub fn air_hourly_work(world: &World) -> bool {
    world.intel.effects.strikes.iter().any(|r| r.launched && !r.finished)
        || !world.air.hour_runtime.sorties.is_empty()
        || world.air.wings.iter().any(|w| w.count > 0 && w.mission != AirMission::None)
        || world
            .naval
            .fleet_registry
            .fleets
            .iter()
            .any(|f| f.target_zone.is_some() && !matches!(f.mission, NavalMission::Hold | NavalMission::Training))
}

pub fn air_hour_strike_allowed(w: &World, wing: u32) -> bool {
    w.air.hour_runtime.strike_filter.as_ref().is_none_or(|ids| ids.contains(&wing))
}

pub fn air_mission_completion(w: &World, wing: u32) -> f64 {
    w.air.hour_runtime.mission_completion.get(&wing).copied().unwrap_or(1.0)
}

pub fn air_batch_mission_completion(w: &World, wing: u32, model: Option<u32>) -> f64 {
    let rows = &w.air.hour_runtime.batch_mission_completion;
    if let Some(&factor) = rows.get(&(wing, model)) {
        return factor;
    }
    if rows.range((wing, None)..=(wing, Some(u32::MAX))).next().is_some() { 1.0 } else { air_mission_completion(w, wing) }
}

/// The strike phase advances next_strike after one accepted window. Land
/// CAS damage consumes that window once, rather than refilling it hourly.
pub fn air_cas_attack_allowed(w: &World, wing: u32) -> bool {
    air_hour_now(w).is_none_or(|hour| {
        w.air.hour_runtime.wings.binary_search_by_key(&wing, |r| r.wing).ok().is_some_and(|i| {
            w.air.hour_runtime.wings.get(i).is_some_and(|r| {
                hour >= r.combat_ready
                    && r.mission == AirMission::CloseAirSupport
                    && (r.next_strike == hour || r.next_strike == hour.saturating_add(air_combat_interval(w, r.mission)))
            })
        })
    })
}

pub fn air_hour_zone_allowed(w: &World, zone: u16) -> bool {
    air_hour_now(w).is_none() || w.air.hour_runtime.combat_zones.contains(&zone)
}

pub fn air_hour_wing_combat_allowed(w: &World, wing: u32) -> bool {
    air_hour_now(w).is_none_or(|h| {
        w.air
            .hour_runtime
            .wings
            .binary_search_by_key(&wing, |r| r.wing)
            .ok()
            .is_some_and(|i| w.air.hour_runtime.wings.get(i).is_some_and(|r| h >= r.combat_ready))
    })
}

pub fn air_hour_detection(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16) -> f64 {
    if air_hour_now(w).is_some() {
        w.air.hour_runtime.detection.get(&(zone, owner.raw())).copied().unwrap_or(0.0)
    } else {
        air_detection(w, host, owner, zone).engaged_fraction
    }
}

pub fn clear_air_hour_country(world: &mut World, c: u16) {
    let retained: BTreeSet<_> = world.air.wings.iter().filter(|w| w.owner != c).map(|w| w.id).collect();
    let r = &mut world.air.hour_runtime;
    r.windows.retain(|w| w.owner != c);
    r.wings.retain(|w| w.owner != c);
    r.sorties.retain(|s| s.owner != c);
    r.naval_carries.retain(|n| n.attacker != c && n.defender != c);
    r.combat_receipts.retain(|r| r.owner != c);
    r.daily_country_xp.retain(|r| r.owner != c);
    r.detection.retain(|&(_, owner), _| owner != c);
    r.carrier_attacks.retain(|p| !p.sides.iter().flatten().any(|s| s.owner == c));
    r.mission_completion.retain(|wing, _| retained.contains(wing));
    r.batch_mission_completion.retain(|(wing, _), _| retained.contains(wing));
}

/// Called after actual physical inheritance/transfer, before the old country slot is reclaimed.
/// Identity follows the existing wing; no new fuel bill or retroactive clock is manufactured.
pub fn reconcile_air_hour_identities(world: &mut World) {
    reconcile_air_wing_names(world);
    let owners: BTreeMap<_, _> = world.air.wings.iter().map(|w| (w.id, w.owner)).collect();
    let changed: BTreeSet<_> = world
        .air
        .wing_flights
        .iter()
        .map(|r| (r.wing, r.owner))
        .chain(world.air.hour_runtime.wings.iter().map(|r| (r.wing, r.owner)))
        .chain(world.air.hour_runtime.sorties.iter().map(|r| (r.wing, r.owner)))
        .chain(world.air.hour_runtime.combat_receipts.iter().map(|r| (r.wing, r.owner)))
        .filter_map(|(wing, owner)| (owners.get(&wing) != Some(&owner)).then_some(wing))
        .collect();
    for flight in &mut world.air.wing_flights {
        if let Some(&owner) = owners.get(&flight.wing) {
            flight.owner = owner;
        }
    }
    for recovery in &mut world.naval.carrier_recoveries {
        if let Some(&owner) = owners.get(&recovery.wing) {
            recovery.owner = owner;
        }
    }
    world.naval.carrier_recoveries.retain(|r| owners.contains_key(&r.wing));
    let r = &mut world.air.hour_runtime;
    r.mission_completion.retain(|wing, _| owners.contains_key(wing) && !changed.contains(wing));
    r.batch_mission_completion.retain(|(wing, _), _| owners.contains_key(wing) && !changed.contains(wing));
    r.wings.retain(|w| owners.contains_key(&w.wing));
    for w in &mut r.wings {
        if let Some(&owner) = owners.get(&w.wing) {
            w.owner = owner;
        }
    }
    r.sorties.retain(|s| owners.contains_key(&s.wing));
    for s in &mut r.sorties {
        if let Some(&owner) = owners.get(&s.wing) {
            s.owner = owner;
        }
    }
    r.combat_receipts.retain(|s| owners.contains_key(&s.wing));
    for s in &mut r.combat_receipts {
        if let Some(&owner) = owners.get(&s.wing) {
            s.owner = owner;
        }
    }
    let keys: BTreeSet<_> = world.air.wings.iter().filter_map(|w| w.target_zone.map(|z| (z, w.owner))).collect();
    r.windows.retain(|w| keys.contains(&(w.zone, w.owner)) && world.alive.get(w.owner as usize) == Some(&true));
    r.naval_carries.retain(|n| {
        world.alive.get(n.attacker as usize) == Some(&true)
            && world.alive.get(n.defender as usize) == Some(&true)
            && world.wars.at_war(n.attacker, n.defender)
    });
    for deck in &mut world.naval.carrier_battle_decks {
        if let Some(ship) = world.naval.runtime.ship(ShipId(deck.ship))
            && deck.owner != ship.owner
        {
            deck.owner = ship.owner;
            deck.stance = None;
        }
    }
}

pub fn state_air_hour_runtime(w: &mut World, b: &mut Bin) {
    Saveable::state(&mut w.air.hour_runtime, b);
    if !b.is_err() && !air_hour_runtime_valid(w) {
        b.fail("invalid hourly aviation runtime");
    }
    if !b.writing() {
        w.air.hour_runtime.hour = None;
        w.air.hour_runtime.strike_filter = None;
        w.air.hour_runtime.covert_target = None;
        w.air.hour_runtime.combat_zones.clear();
        w.air.hour_runtime.detection.clear();
        w.air.hour_runtime.carrier_attacks.clear();
        w.air.hour_runtime.mission_completion.clear();
        w.air.hour_runtime.batch_mission_completion.clear();
    }
}

pub fn air_hour_runtime_valid(world: &World) -> bool {
    let r = &world.air.hour_runtime;
    let limit = world.day as u64 * 24 + 24;
    let country = |c: u16| (c as usize) < world.st.n_countries;
    [r.last_search_hour, r.last_combat_hour, r.last_strike_hour, r.last_navy_hour].into_iter().flatten().all(|h| h <= limit)
        && r.carrier_attacks.is_empty()
        && r.windows.windows(2).all(|x| matches!(x, [a, b] if (a.zone, a.owner) < (b.zone, b.owner)))
        && r.windows.iter().all(|w| {
            country(w.owner)
                && (w.zone as usize) < world.st.num_air_zones
                && w.start <= limit
                && w.due == w.start.saturating_add(air_combat_interval(world, AirMission::AirSuperiority))
                && w.no_contact.is_finite()
                && (0.0..=1.0).contains(&w.no_contact)
                && w.efficiency.is_finite()
                && (0.0..=1.0).contains(&w.efficiency)
        })
        && r.wings.windows(2).all(|x| matches!(x, [a, b] if a.wing < b.wing))
        && r.wings.iter().all(|w| {
            country(w.owner)
                && world.air.wings.iter().any(|a| a.id == w.wing && a.owner == w.owner)
                && w.next_strike <= limit.saturating_add(air_combat_interval(world, w.mission))
                && w.combat_ready <= limit.saturating_add(air_combat_interval(world, AirMission::AirSuperiority))
                && w.zone.is_none_or(|z| (z as usize) < world.st.num_air_zones)
        })
        && r.sorties.windows(2).all(|x| matches!(x, [a, b] if a.wing < b.wing))
        && r.sorties.iter().all(|s| {
            world.air.wings.iter().any(|w| w.id == s.wing && w.owner == s.owner)
                && world.naval.runtime.ship(ShipId(s.carrier)).is_some()
                && s.launched <= limit
                && s.attacked
                && matches!(s.phase, CarrierSortie::RETURNING | CarrierSortie::READYING)
                && s.due == s.launched.saturating_add(if s.phase == CarrierSortie::RETURNING { 2 } else { 3 })
                && (s.phase != CarrierSortie::RETURNING
                    || carrier_recovery(world, s.wing).is_some_and(|r| {
                        r.owner == s.owner && r.carrier == s.carrier && r.launched_hour == s.launched && r.recover_hour == s.due
                    }))
        })
        && r.naval_carries
            .windows(2)
            .all(|x| matches!(x, [a, b] if (a.zone, a.attacker, a.defender, a.kind) < (b.zone, b.attacker, b.defender, b.kind)))
        && r.naval_carries.iter().all(|n| {
            country(n.attacker)
                && country(n.defender)
                && n.attacker != n.defender
                && (n.zone as usize) < world.st.num_sea_zones
                && n.kind <= 1
                && n.owed.iter().all(|&n| n < 24)
        })
        && r.combat_receipts.windows(2).all(|x| matches!(x, [a, b] if a.wing < b.wing))
        && r.combat_receipts.iter().all(|r| {
            country(r.owner)
                && r.wing < world.air.air_service.next_wing_id
                && r.day <= world.day
                && r.carrier_combat_micro <= 1_000_000
                && r.carrier_ground_micro <= 1_000_000
                && (r.lease_planes > 0 || r.carrier_combat_micro > 0 || r.carrier_ground_micro > 0)
        })
        && r.daily_country_xp.windows(2).all(|x| matches!(x, [a, b] if a.owner < b.owner))
        && r.daily_country_xp.iter().all(|x| {
            country(x.owner)
                && x.day <= world.day
                && x.micro > 0
                && x.micro <= aoww_types::cast::f64_to_u64((world.st.defines.air_field_experience_max_per_day as f64 * 1_000_000.0).round())
        })
}

pub fn naval_hour_losses(w: &mut World, zone: u16, attacker: CountryId, defender: CountryId, kind: u8, loss: [u32; 3]) -> [u32; 3] {
    let key = (zone, attacker, defender, kind);
    let rows = &mut w.air.hour_runtime.naval_carries;
    let i = match rows.binary_search_by_key(&key, |r| (r.zone, CountryId(r.attacker), CountryId(r.defender), r.kind)) {
        Ok(i) => i,
        Err(i) => {
            rows.insert(i, NavalHourCarry { zone, attacker: attacker.raw(), defender: defender.raw(), kind, ..Default::default() });
            i
        }
    };
    std::array::from_fn(|j| {
        let Some(row) = rows.get_mut(i) else {
            return 0;
        };
        let Some(owed) = row.owed.get_mut(j) else {
            return 0;
        };
        let sum = owed.saturating_add(loss.get(j).copied().unwrap_or(0) as u64);
        *owed = sum % 24;
        aoww_types::cast::to_u32((sum / 24).min(u32::MAX as u64))
    })
}

pub fn air_hour_lease_delta(w: &mut World, wing: u32, owner: CountryId, planes: u32) -> u32 {
    if air_hour_now(w).is_none() {
        return planes;
    }
    let rows = &mut w.air.hour_runtime.combat_receipts;
    rows.retain(|r| r.day == w.day);
    match rows.binary_search_by_key(&wing, |r| r.wing) {
        Ok(i) => {
            let Some(row) = rows.get_mut(i) else {
                return planes;
            };
            let old = row.lease_planes;
            row.lease_planes = old.max(planes);
            planes.saturating_sub(old)
        }
        Err(i) => {
            rows.insert(i, AirCombatReceipt { wing, owner: owner.raw(), day: w.day, lease_planes: planes, ..Default::default() });
            planes
        }
    }
}

pub fn accrue_air_field_experience(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, gain: f64) {
    if owner.index() >= w.st.n_countries || !gain.is_finite() || gain <= 0.0 {
        return;
    }
    let cap = aoww_types::cast::f64_to_u64((w.st.defines.air_field_experience_max_per_day as f64 * 1_000_000.0).round());
    if cap == 0 {
        return;
    }
    let rows = &mut w.air.hour_runtime.daily_country_xp;
    rows.retain(|r| r.day == w.day);
    let i = match rows.binary_search_by_key(&owner, |r| CountryId(r.owner)) {
        Ok(i) => i,
        Err(i) => {
            rows.insert(i, AirCountryXp { owner: owner.raw(), day: w.day, micro: 0 });
            i
        }
    };
    let Some(row) = rows.get_mut(i) else {
        return;
    };
    let accepted = aoww_types::cast::f64_to_u64((gain * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
    let accepted = accepted.min(cap.saturating_sub(row.micro));
    row.micro += accepted;
    if row.micro == 0 {
        rows.remove(i);
        return;
    }
    if accepted > 0 {
        host.accrue_branch_experience(w, owner, true, accepted as f64 / 1_000_000.0);
    }
}

pub fn award_carrier_hour_xp(w: &mut World, host: &dyn NavalAirHost, wing: u32, owner: CountryId, combat: u32, ground: u32, count: u32) {
    let proposed = |n: u32| aoww_types::cast::to_u32((n.min(count) as u64 * 1_000_000) / count.max(1) as u64);
    let combat = if w.air.wing_flights.iter().any(|r| r.wing == wing && r.combat_day == Some(w.day)) { 0 } else { proposed(combat) };
    let ground = proposed(ground);
    if combat == 0 && ground == 0 {
        return;
    }
    let rows = &mut w.air.hour_runtime.combat_receipts;
    rows.retain(|r| r.day == w.day);
    let i = match rows.binary_search_by_key(&wing, |r| r.wing) {
        Ok(i) => i,
        Err(i) => {
            rows.insert(i, AirCombatReceipt { wing, owner: owner.raw(), day: w.day, ..Default::default() });
            i
        }
    };
    let Some(row) = rows.get_mut(i) else {
        return;
    };
    let delta_combat = combat.saturating_sub(row.carrier_combat_micro);
    let delta_ground = ground.saturating_sub(row.carrier_ground_micro);
    row.carrier_combat_micro = row.carrier_combat_micro.max(combat);
    row.carrier_ground_micro = row.carrier_ground_micro.max(ground);
    let gain = (w.st.defines.air_wing_xp_combat as f64 * delta_combat as f64
        + w.st.defines.air_wing_xp_ground as f64 * delta_ground as f64)
        / 1_000_000.0
        * (1.0 + w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.air_mission_xp_gain_factor as f64)).max(0.0);
    gain_air_wing_xp(w, host, wing, gain, w.st.defines.air_wing_xp_max as f64);
}
