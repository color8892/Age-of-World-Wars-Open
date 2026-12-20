//! Paid hourly maritime flights, per-ship observations and their combat consumers.
//! Probability, quality composition and patrol XP association are estimates in air.md.
use crate::air_recon::{add_air_recon_intel, recon_areas, recon_hostile};
use crate::maritime_search_memo::{self, Counts};
use crate::naval_search_runtime::{ContactQuality, SearchTarget, search_rules_from_defines};
use crate::{Bin, NavalAirHost};
use aoww_data::map::ProvKind;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipStatus};
use aoww_types::NONE;
use aoww_world::World;
use aoww_world::types::{AirMission, NavalMission};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub use aoww_world::state::naval_air_recon::NavalReconSpot;

const MICRO: u64 = 1_000_000;

pub fn naval_recon_quality(w: &World, r: &NavalReconSpot, hour: u64) -> f64 {
    if hour < r.observed_hour {
        return 0.0;
    }
    let rules = w.st.defines.air_recon;
    let steps = (hour - r.observed_hour) / rules.naval_spot_drop_hours.max(1) as u64;
    // User-selected A2 quality steps: exact -> medium -> low -> absent.
    // An individual aircraft observation never becomes fleet-wide reveal.
    r.quality_micro as f64 / MICRO as f64 * (3u64.saturating_sub(steps) as f64 / 3.0)
}

pub fn naval_recon_visible(w: &World, host: &dyn NavalAirHost, r: &NavalReconSpot, hour: u64) -> bool {
    recon_hostile(w, r.observer, r.target)
        && naval_recon_quality(w, r, hour) > 0.0
        && w.naval.runtime.ship(ShipId(r.ship)).is_some_and(|s| s.owner == r.target)
        && naval_recon_ship_zone(w, host, r.ship) == Some(r.zone)
}

pub fn naval_recon_ship_zone(w: &World, _host: &dyn NavalAirHost, id: u64) -> Option<u16> {
    let ship = w.naval.runtime.ship(ShipId(id))?;
    if ship.status != ShipStatus::Available || ship.hp <= 0.0 {
        return None;
    }
    if let Some(fleet) = ship.fleet {
        w.naval
            .fleet_registry
            .fleets
            .iter()
            .find(|f| {
                f.owner == ship.owner
                    && w.naval.fleets.get(&f.id) == Some(&fleet)
                    && f.mission_efficiency > 0
                    && (!matches!(f.mission, NavalMission::Hold | NavalMission::Training)
                        || crate::naval_refit_voyages::naval_refit_transit_fleet(w, f.id))
            })
            .and_then(|f| crate::naval_navigation::naval_order_zone(w, f))
    } else {
        crate::naval_repair_return::naval_repair_transit_zone(w, id)
    }
}

/// For each (runtime fleet, owner), the zone `naval_recon_ship_zone` gives its ships: that
/// of the first eligible registry fleet. Valid while the `World` is unchanged.
fn recon_zone_by_runtime_owner(w: &World) -> HashMap<(u64, u16), Option<u16>> {
    let mut map = HashMap::with_capacity(w.naval.fleets.len());
    for f in &w.naval.fleet_registry.fleets {
        if f.mission_efficiency > 0
            && (!matches!(f.mission, NavalMission::Hold | NavalMission::Training)
                || crate::naval_refit_voyages::naval_refit_transit_fleet(w, f.id))
            && let Some(&runtime) = w.naval.fleets.get(&f.id)
        {
            map.entry((runtime.0, f.owner)).or_insert_with(|| crate::naval_navigation::naval_order_zone(w, f));
        }
    }
    map
}

/// Every submarine `naval_search_identity` accepts, with its owner and zone, in ship id order.
/// The fleet zones are built once instead of scanning the registry for each submarine.
pub(crate) fn submarine_search_zones(w: &World, host: &dyn NavalAirHost) -> Vec<(u16, u16, ShipId)> {
    let mut fleet_zones = None;
    let mut out = Vec::new();
    for s in w.naval.runtime.active_ships() {
        if s.role != ShipRole::Submarine || w.alive.get(s.owner as usize) != Some(&true) || host.raid_ship_busy(w, s.id.0) {
            continue;
        }
        let zone = if s.status != ShipStatus::Available || s.hp <= 0.0 {
            None
        } else if let Some(fleet) = s.fleet {
            fleet_zones.get_or_insert_with(|| recon_zone_by_runtime_owner(w)).get(&(fleet.0, s.owner)).copied().flatten()
        } else {
            crate::naval_repair_return::naval_repair_transit_zone(w, s.id.0)
        };
        debug_assert_eq!(zone, naval_recon_ship_zone(w, host, s.id.0), "submarine zone table differs for ship {}", s.id.0);
        if let Some(zone) = zone {
            out.push((s.owner, zone, s.id));
        }
    }
    out
}

/// Only an observation of this actual target may permit ASW fire. The caller
/// supplies the countries in the firing coalition, not a global revealed flag.
pub fn naval_recon_targets(w: &World, host: &dyn NavalAirHost, observers: &BTreeSet<u16>, zone: u16, hour: u64) -> BTreeSet<ShipId> {
    if observers.is_empty() {
        return BTreeSet::new();
    }
    let mut fleet_zones: Option<HashMap<(u64, u16), Option<u16>>> = None;
    let mut resolve_ship_zone = |ship_id: u64, owner: u16, status: ShipStatus, hp: f32, fleet: Option<FleetId>| -> Option<u16> {
        if status != ShipStatus::Available || hp <= 0.0 {
            return None;
        }
        if let Some(fleet) = fleet {
            let map = fleet_zones.get_or_insert_with(|| recon_zone_by_runtime_owner(w));
            map.get(&(fleet.0, owner)).copied().flatten()
        } else {
            crate::naval_repair_return::naval_repair_transit_zone(w, ship_id)
        }
    };
    let mut targets = BTreeSet::new();
    for r in &w.naval.air_recon_spots {
        if r.zone != zone || naval_recon_quality(w, r, hour) <= 0.0 || !recon_hostile(w, r.observer, r.target) {
            continue;
        }
        if !observers.iter().any(|&observer| {
            recon_hostile(w, observer, r.target) && crate::naval_spotting::naval_search_shared(w, host, observer, r.observer)
        }) {
            continue;
        }
        let Some(ship) = w.naval.runtime.ship(ShipId(r.ship)) else {
            continue;
        };
        if ship.owner == r.target && resolve_ship_zone(ship.id.0, ship.owner, ship.status, ship.hp, ship.fleet) == Some(zone) {
            targets.insert(ShipId(r.ship));
        }
    }
    let rules = search_rules_from_defines(&w.st.defines);
    for r in &w.naval.search_runtime.contacts {
        let SearchTarget::Submarine(id) = r.identity.target else {
            continue;
        };
        if r.identity.zone != zone || targets.contains(&ShipId(id)) {
            continue;
        }
        if w.naval.search_runtime.quality(r, hour, &rules) == ContactQuality::None || !recon_hostile(w, r.observer, r.identity.owner) {
            continue;
        }
        if !observers.iter().any(|&observer| {
            recon_hostile(w, observer, r.identity.owner)
                && (r.observer == observer
                    || host.same_faction(w, observer, r.observer)
                    || w.diplomacy.subjects.overlord.get(observer as usize) == Some(&Some(r.observer))
                    || w.diplomacy.subjects.overlord.get(r.observer as usize) == Some(&Some(observer)))
        }) {
            continue;
        }
        let Some(ship) = w.naval.runtime.ship(ShipId(id)) else {
            continue;
        };
        if ship.owner == r.identity.owner
            && ship.role == ShipRole::Submarine
            && w.alive.get(ship.owner as usize) == Some(&true)
            && r.identity.members.as_slice() == [id]
            && r.identity.anonymous_revision == 0
            && !host.raid_ship_busy(w, id)
            && resolve_ship_zone(ship.id.0, ship.owner, ship.status, ship.hp, ship.fleet) == Some(zone)
        {
            targets.insert(ShipId(id));
        }
    }
    targets
}

pub fn naval_hourly_work(world: &World) -> bool {
    !world.naval.repair_returns.is_empty()
        || !world.naval.refit_voyages.is_empty()
        || !world.naval.transfer_voyages.is_empty()
        || world.naval.fleet_registry.fleets.iter().any(|f| {
            world.naval.fleets.contains_key(&f.id)
                && (f.target_zone.is_some() || f.mission == NavalMission::Training)
                && f.mission != NavalMission::Hold
                && f.mission_efficiency > 0
        })
        || world.air.wings.iter().any(|w| {
            matches!(w.mission, AirMission::Recon | AirMission::NavalPatrol)
                && w.count > 0
                && w.target_zone.is_some_and(|zone| {
                    world
                        .st
                        .prov_air_zone
                        .provinces(zone)
                        .iter()
                        .any(|&p| world.st.map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea))
                })
        })
}

fn maritime_recon_roll(observer: u16, target: u16, ship: u64, hour: u64, chance: f64) -> bool {
    aoww_types::rng::chance(
        aoww_types::rng::Stream::MaritimeRecon,
        &[hour, ship, u64::from(observer), u64::from(target)],
        chance.clamp(0.0, 1.0),
    )
}

pub fn tick_naval_air_recon(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    let _ = tick_naval_air_recon_counted(w, host, hour);
}

/// Returns the invocation-local memo counters (tests and the profile env var read them).
pub fn tick_naval_air_recon_counted(world: &mut World, host: &dyn NavalAirHost, hour: u64) -> Counts {
    if hour / 24 != world.day as u64 || world.naval.air_recon_last_hour.is_some_and(|last| last >= hour) {
        return Default::default();
    }
    let mut memo = maritime_search_memo::Memo::new();
    let kept = world
        .naval
        .air_recon_spots
        .iter()
        .filter(|r| {
            naval_recon_quality(world, r, hour) > 0.0
                && world.alive.get(r.observer as usize) == Some(&true)
                && world.alive.get(r.target as usize) == Some(&true)
        })
        .cloned()
        .collect();
    world.naval.air_recon_spots = kept;
    let rules = world.st.defines.air_recon;
    let mut wings: Vec<_> =
        world.air.wings.iter().filter(|w| matches!(w.mission, AirMission::Recon | AirMission::NavalPatrol)).copied().collect();
    wings.sort_by_key(|w| w.id);
    let mut exposure: BTreeMap<(u16, u16, u64, u16), f64> = BTreeMap::new();
    let mut settled = false;
    for wing in wings {
        let Some(flight) = world
            .air
            .wing_flights
            .iter()
            .find(|r| r.wing == wing.id && r.owner == wing.owner && r.last_day == Some(world.day) && r.mission == wing.mission)
            .cloned()
        else {
            continue;
        };
        let a = crate::air_operations::air_mission_assessment(world, host, &wing);
        let Some((sorties, _)) = (a.blocked.is_none() && a.sorties > 0).then_some((a.sorties, a.night_effect)) else {
            continue;
        };
        if sorties == 0 || flight.sorties == 0 {
            continue;
        }
        let areas = recon_areas(world, host, &wing);
        let total: f64 = areas.iter().map(|r| r.1).sum();
        if total <= 0.0 {
            continue;
        }
        let mut flown = 0.0;
        let mut gains: BTreeMap<u16, [f64; 4]> = BTreeMap::new();
        // Only this current wing: XP commits happen after its province loop.
        let mut wing_detection = maritime_search_memo::WingDetection::default();
        for (p, weight) in areas {
            if world.st.map.defs.get(p).is_none_or(|d| d.kind != ProvKind::Sea) {
                continue;
            }
            let zone = world.st.prov_sea_zone.get(p).copied().unwrap_or(NONE);
            if zone == NONE {
                continue;
            }
            let night = air_wing_night_factor(world, host, &wing, p, (hour % 24) as u32);
            let planes = sorties.min(flight.sorties) as f64 * weight / total * night / 24.0;
            if planes <= 0.0 {
                continue;
            }
            settled = true;
            flown += planes;
            let topology = memo.topology(world, host, wing.owner, zone);
            let size = topology.size;
            if size == 0 {
                continue;
            }
            for (&target, &n) in &topology.sizes {
                let entry = gains.entry(target).or_default();
                for (slot, &dist) in entry.iter_mut().zip(&rules.sea_distribution) {
                    *slot += planes * n as f64 / size as f64 * rules.intel_base * dist;
                }
            }
            for ship in &topology.ships {
                let Some(visibility) = memo.visibility(world, host, ship) else {
                    continue;
                };
                let sub = ship.role == ShipRole::Submarine;
                let (capable, detection) = memo.detection(&mut wing_detection, world, host, &wing, p, sub);
                let visibility = visibility.get(usize::from(sub)).copied().unwrap_or(0.0);
                let mission =
                    rules.naval_mission_spotting.get(usize::from(wing.mission == AirMission::NavalPatrol)).copied().unwrap_or(0.0);
                let amount = planes / size as f64 / rules.naval_normalized_airwing_size * detection / capable.max(1) as f64 * visibility
                    / 100.0
                    * mission;
                *exposure.entry((wing.owner, ship.owner, ship.id.0, zone)).or_default() += amount;
            }
        }
        for (target, gain) in gains {
            add_air_recon_intel(world, wing.owner, target, gain);
        }
        let cumulative = flight
            .naval_sorties_micro
            .saturating_add(aoww_types::cast::f64_to_u64((flown * MICRO as f64).round()))
            .min(flight.sorties as u64 * MICRO);
        if let Some(record) = world.air.wing_flights.iter_mut().find(|r| r.wing == wing.id) {
            record.naval_sorties_micro = cumulative;
        }
        if wing.mission == AirMission::NavalPatrol {
            crate::air_training::award_air_mission_completion(world, host, wing.id, cumulative as f64 / MICRO as f64);
        }
    }
    for ((observer, target, ship, zone), amount) in exposure {
        if !maritime_recon_roll(observer, target, ship, hour, 1.0 - (-amount).exp()) {
            continue;
        }
        let fleet = world
            .naval
            .runtime
            .ship(ShipId(ship))
            .and_then(|s| s.fleet)
            .and_then(|runtime| world.naval.fleets.iter().find(|(_, id)| **id == runtime).map(|(&id, _)| id))
            .unwrap_or(0);
        let key = (observer, ship);
        let record =
            NavalReconSpot { observer, target, ship, zone, fleet, observed_hour: hour, quality_micro: aoww_types::cast::to_u32(MICRO) };
        match world.naval.air_recon_spots.binary_search_by_key(&key, |r| (r.observer, r.ship)) {
            Ok(i) => {
                if let Some(slot) = world.naval.air_recon_spots.get_mut(i) {
                    *slot = record;
                }
            }
            Err(i) => world.naval.air_recon_spots.insert(i, record),
        }
        crate::naval_assessment::record_naval_air_strength_observation(world, host, observer, ship, zone, hour);
    }
    if settled {
        world.naval.air_recon_last_hour = Some(hour);
    }
    memo.finish()
}

pub fn state_naval_air_recon(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.naval.air_recon_spots);
    b.item(&mut w.naval.air_recon_last_hour);
    let limit = w.day as u64 * 24 + 24;
    if w.naval.air_recon_last_hour.is_some_and(|h| h > limit)
        || w.air.wing_flights.iter().any(|r| {
            r.naval_sorties_micro > 0 && w.naval.air_recon_last_hour.is_none_or(|h| r.last_day.is_none_or(|day| h < (day as u64 * 24)))
        })
        || w.naval.air_recon_spots.windows(2).any(|r| matches!(r, [a, b] if (a.observer, a.ship) >= (b.observer, b.ship)))
        || w.naval.air_recon_spots.iter().any(|r| {
            r.observer as usize >= w.st.n_countries
                || r.target as usize >= w.st.n_countries
                || r.observer == r.target
                || r.zone as usize >= w.st.num_sea_zones
                || r.observed_hour > limit
                || r.fleet >= w.naval.fleet_registry.next_fleet_id
                || r.quality_micro == 0
                || r.quality_micro > aoww_types::cast::to_u32(MICRO)
                || w.naval.runtime.ship(ShipId(r.ship)).is_none()
                || w.naval.air_recon_last_hour.is_none_or(|h| r.observed_hour > h)
        })
    {
        b.fail("invalid hourly naval reconnaissance observations");
    }
}

fn air_wing_night_factor(w: &World, host: &dyn NavalAirHost, wing: &aoww_world::types::AirWing, province: usize, hour_of_day: u32) -> f64 {
    if crate::air_operations::is_night(&w.st.map, province, hour_of_day) {
        let penalty = w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_night_penalty)
            + crate::air_training::air_wing_experience_bonus(w, host, wing.id).night_penalty
            + aoww_types::cast::f64_to_f32(crate::aircraft_designs::aircraft_wing_equipment_modifier(w, host, wing, "night_penalty"));
        (1.0 - (1.0 - w.st.defines.air_attack_night_factor as f64) * (1.0_f64 + penalty as f64).max(0.0)).clamp(0.0, 1.0)
    } else {
        1.0
    }
}
