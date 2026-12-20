//! Reconnaissance from paid, reachable physical aircraft; saved intel and observations.
//! Daily aggregation and spotting estimates are recorded in docs/air.md.
use crate::{Bin, NavalAirHost};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::ledger::Asset;
use aoww_world::types::{AirMission, AirWing};
use std::collections::BTreeMap;

pub use aoww_world::state::air_recon::{ReconIntel, ReconSpot};

const MICRO: u64 = 1_000_000;

#[allow(dead_code)]
pub fn state_category(kind: &mut u8, b: &mut Bin) {
    b.num(kind);
}

pub use aoww_world::shared_reads::air_recon_intel_levels;

pub fn air_recon_visible(w: &World, observer: u16, province: u32) -> bool {
    w.air.recon_spots.iter().any(|r| {
        !r.naval
            && r.observer == observer
            && r.location == province
            && w.controller.get(province as usize) == Some(&CountryId(r.target))
            && recon_hostile(w, observer, r.target)
            && recon_spot_quality(w, r) > 0.0
    })
}

pub fn air_recon_fleet_quality(w: &World, observer: u16, fleet: u32) -> f64 {
    w.air
        .recon_spots
        .iter()
        .filter(|r| {
            r.naval
                && r.observer == observer
                && r.location == fleet
                && recon_hostile(w, observer, r.target)
                && w.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet && f.owner == r.target)
        })
        .map(|r| recon_spot_quality(w, r))
        .fold(0.0, f64::max)
}

pub fn recon_hostile(w: &World, observer: u16, target: u16) -> bool {
    observer != target
        && w.alive.get(observer as usize) == Some(&true)
        && w.alive.get(target as usize) == Some(&true)
        && w.wars.at_war(observer, target)
}

use aoww_world::shared_reads::recon_decay;

fn recon_spot_quality(w: &World, record: &ReconSpot) -> f64 {
    let r = w.st.defines.air_recon;
    let decay = if record.naval { r.naval_spot_decay } else { r.land_spot_decay };
    (record.quality_micro as f64 / MICRO as f64 - decay * w.day.saturating_sub(record.last_day) as f64).max(0.0)
}

pub fn record_recon_spot(w: &mut World, observer: u16, target: u16, location: u32, naval: bool) {
    let key = (observer, naval, location);
    let record = ReconSpot { observer, target, location, naval, quality_micro: aoww_types::cast::to_u32(MICRO), last_day: w.day };
    match w.air.recon_spots.binary_search_by_key(&key, |r| (r.observer, r.naval, r.location)) {
        Ok(i) => {
            if let Some(slot) = w.air.recon_spots.get_mut(i) {
                *slot = record;
            }
        }
        Err(i) => w.air.recon_spots.insert(i, record),
    }
}

fn recon_roll(w: &World, observer: u16, target: u16, location: u32, naval: bool, chance: f64) -> bool {
    aoww_types::rng::chance(
        aoww_types::rng::Stream::AirRecon,
        &[u64::from(w.day), u64::from(observer), u64::from(target), u64::from(location), u64::from(naval)],
        chance.clamp(0.0, 1.0),
    )
}

/// The provinces of a recon wing's zone that its planes reach, weighted by area and by the share of
/// the wing that can reach each one.
pub fn recon_areas(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Vec<(usize, f64)> {
    let Some(zone) = wing.target_zone else {
        return Vec::new();
    };
    let provinces = w.st.prov_air_zone.provinces(zone);
    if provinces.is_empty() {
        return Vec::new();
    }
    let batches = crate::aircraft_designs::aircraft_wing_batches(w, wing)
        .into_iter()
        .filter(|&(id, n)| n > 0 && crate::aircraft_designs::aircraft_batch_mission_supported(w, host, wing, id))
        .map(|(id, n)| (crate::aircraft_designs::aircraft_batch_reach_input(w, host, wing, id), n))
        .collect::<Vec<_>>();
    provinces
        .iter()
        .copied()
        .filter_map(|p| {
            let capable: u64 = batches.iter().filter(|(input, _)| input.reaches(&w.st, wing, p)).map(|(_, n)| *n as u64).sum();
            let weight = crate::air_training::province_weight(&w.st, p) as f64 * capable as f64 / wing.count.max(1) as f64;
            (weight > 0.0).then_some((p, weight))
        })
        .collect()
}

pub fn add_air_recon_intel(w: &mut World, observer: u16, target: u16, gain: [f64; 4]) {
    if !gain.iter().any(|&v| v > 0.0) {
        return;
    }
    let key = (observer, target);
    let i = match w.air.recon_intel.binary_search_by_key(&key, |r| (r.observer, r.target)) {
        Ok(i) => i,
        Err(i) => {
            w.air.recon_intel.insert(i, ReconIntel { observer, target, pool_micro: [0; 4], last_day: w.day });
            i
        }
    };
    let Some(record) = w.air.recon_intel.get(i) else {
        return;
    };
    let days = w.day.saturating_sub(record.last_day);
    let mut pool = record.pool_micro.map(|p| recon_decay(w, p, days));
    for (value, add) in pool.iter_mut().zip(gain) {
        *value = value.saturating_add(aoww_types::cast::f64_to_u64((add * MICRO as f64).round()));
    }
    if let Some(record) = w.air.recon_intel.get_mut(i) {
        record.pool_micro = pool;
        record.last_day = w.day;
    }
}

pub fn tick_air_recon(world: &mut World, host: &dyn NavalAirHost) {
    let rules = world.st.defines.air_recon;
    for i in 0..world.air.recon_intel.len() {
        let Some(last_day) = world.air.recon_intel.get(i).map(|r| r.last_day) else {
            continue;
        };
        let days = world.day.saturating_sub(last_day);
        let Some(pool_micro) = world.air.recon_intel.get(i).map(|r| r.pool_micro) else {
            continue;
        };
        let pool = pool_micro.map(|p| recon_decay(world, p, days));
        if let Some(record) = world.air.recon_intel.get_mut(i) {
            record.pool_micro = pool;
            record.last_day = world.day;
        }
    }
    world.air.recon_intel.retain(|r| r.pool_micro.iter().any(|&v| v > 0));
    let spots: Vec<_> = world
        .air
        .recon_spots
        .iter()
        .filter(|r| {
            recon_spot_quality(world, r) > 0.0
                && world.alive.get(r.observer as usize) == Some(&true)
                && world.alive.get(r.target as usize) == Some(&true)
        })
        .cloned()
        .collect();
    world.air.recon_spots = spots;
    let mut wings: Vec<_> = world.air.wings.iter().filter(|w| w.mission == AirMission::Recon).copied().collect();
    wings.sort_by_key(|w| w.id);
    let mut exposure: BTreeMap<(u16, u16, bool, u32), f64> = BTreeMap::new();
    for wing in wings {
        if wing.target_zone.is_none() {
            continue;
        }
        let Some(flight) = world
            .air
            .wing_flights
            .iter()
            .find(|r| r.wing == wing.id && r.owner == wing.owner && r.last_day == Some(world.day) && r.mission == AirMission::Recon)
            .cloned()
        else {
            continue;
        };
        let a = crate::air_operations::air_mission_assessment(world, host, &wing);
        let Some((sorties, night_effect)) = (a.blocked.is_none() && a.sorties > 0).then_some((a.sorties, a.night_effect)) else {
            continue;
        };
        if flight.sorties == 0 {
            continue;
        }
        let flown = (sorties.min(flight.sorties) as f64 * night_effect).max(0.0);
        let proposed = aoww_types::cast::f64_to_u64((flown * MICRO as f64).round());
        let prior = if flight.completion_day == Some(world.day) { flight.completion_sorties_micro } else { 0 };
        if proposed <= prior {
            continue;
        }
        let delta = (proposed - prior) as f64 / MICRO as f64;
        let areas = recon_areas(world, host, &wing);
        let total: f64 = areas.iter().map(|r| r.1).sum();
        if total <= 0.0 {
            continue;
        }
        let mut gains: BTreeMap<u16, [f64; 4]> = BTreeMap::new();
        for (p, weight) in areas {
            let planes = delta * weight / total;
            if world.st.is_land(p) {
                let Some(&target) = world.controller.get(p) else {
                    continue;
                };
                if !recon_hostile(world, wing.owner, target.raw()) {
                    continue;
                }
                let entry = gains.entry(target.raw()).or_default();
                for (slot, dist) in entry.iter_mut().zip(rules.land_distribution) {
                    *slot += planes * rules.intel_base * dist;
                }
                if world.divisions.iter().any(|d| d.loc == aoww_types::cast::to_u32(p) && d.owner == target && d.strength > 0) {
                    *exposure.entry((wing.owner, target.raw(), false, aoww_types::cast::to_u32(p))).or_default() +=
                        rules.land_spot_chance * planes;
                }
            }
        }
        for (target, gain) in gains {
            add_air_recon_intel(world, wing.owner, target, gain);
        }
        // Completion is the flown reconnaissance mission, including an empty region.
        crate::air_training::award_air_mission_completion(world, host, wing.id, flown);
    }
    for ((observer, target, naval, location), amount) in exposure {
        if recon_roll(world, observer, target, location, naval, 1.0 - (-amount).exp()) {
            record_recon_spot(world, observer, target, location, naval);
        }
    }
}

pub fn state_scouts(w: &mut World, b: &mut Bin) {
    b.vec_len(w.pools.column_mut(Asset::Scouts), w.st.n_countries);
    if w.pools.scouts.iter().any(|&v| v < 0) {
        b.fail("negative scout aircraft stock");
    }
}

pub fn state_air_recon(w: &mut World, _host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(&mut w.air.recon_intel);
    b.vec(&mut w.air.recon_spots);
    if b.is_err() {
        return;
    }
    if crate::air_navy::force_balance(w).iter().any(|r| r.scouts < 0) {
        b.fail("deployed scout aircraft exceed stock");
        return;
    }
    let valid_country = |c: u16| (c as usize) < w.st.n_countries;
    if w.air.recon_intel.windows(2).any(|r| matches!(r, [a, b] if (a.observer, a.target) >= (b.observer, b.target)))
        || w.air.recon_intel.iter().any(|r| {
            !valid_country(r.observer) || !valid_country(r.target) || r.observer == r.target || r.last_day > w.day || r.pool_micro == [0; 4]
        })
        || w.air
            .recon_spots
            .windows(2)
            .any(|r| matches!(r, [a, b] if (a.observer, a.naval, a.location) >= (b.observer, b.naval, b.location)))
        || w.air.recon_spots.iter().any(|r| {
            !valid_country(r.observer)
                || !valid_country(r.target)
                || r.observer == r.target
                || r.last_day > w.day
                || r.quality_micro == 0
                || r.quality_micro > aoww_types::cast::to_u32(MICRO)
                || (r.naval && (r.location == 0 || r.location >= w.naval.fleet_registry.next_fleet_id))
                || (!r.naval && (r.location as usize >= w.controller.len() || !w.st.is_land(r.location as usize)))
        })
    {
        b.fail("invalid reconnaissance intelligence or observations");
    }
}
