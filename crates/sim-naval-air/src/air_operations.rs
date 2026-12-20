//! Derived air mission validity, area coverage, weather and day/night effects.
//! Daily sorties and front ends share the v152 paid-flight assessment.
use crate::air_training::{
    air_flight_assessment, air_flight_assessment_at_with_totals, air_mission_fuel, air_training_base_assessment, air_wing_experience_bonus,
    daily_night_effect, province_weight,
};
use crate::aircraft_designs::{
    AircraftBatchReach, ReachCacheKey, air_base_location_static, air_reaches_with, aircraft_batch_mission_supported,
    aircraft_batch_reach_input, aircraft_batch_sortie_planes, aircraft_completed_strike_stat_at, aircraft_coverage_fraction,
    aircraft_sorties_at, aircraft_wing_any_coverage, aircraft_wing_batches, aircraft_wing_equipment_modifier,
    aircraft_wing_mission_supported, coverage_fraction_with, coverage_scan, fill_aircraft_coverage_inputs, with_aircraft_coverage_inputs,
};
use crate::carrier_aircraft::{
    BasePlaneTotals, air_base_plane_totals, aircraft_base_available, aircraft_base_crowding_with_totals, carrier_air_wing_ship,
};
use crate::carrier_sortie_modifiers::carrier_sortie_modifiers;
use crate::{AirMission, AirMissionAssessment, AirMissionBlock, AirWing, AirWingType, CountryId, NavalAirHost, air_combat};
use aoww_air_combat::GroupRole;
use aoww_data::map::{AirBaseLocation, MapData, ProvKind};
use aoww_types::WeatherCondition;
use aoww_world::World;
use aoww_world::world_static::Static;
use rayon::iter::{IndexedParallelIterator, ParallelIterator};
use rayon::slice::ParallelSlice;
use std::collections::{BTreeMap, BTreeSet};

pub use aoww_world::shared_reads::air_mission_allowed;

#[derive(Clone, Copy)]
struct CachedZoneReach {
    total: u64,
    covered: f64,
    weather: f64,
    night: f64,
}

#[derive(Default)]
pub(crate) struct ModelValues {
    pub night: Option<f64>,
    pub fuel: Option<Option<f64>>,
}

pub struct AirMissionBatchCache {
    // Only values derived from one immutable world and one holder.
    // A carrier can change the physical base independently of base_state.
    pub(crate) reservations: Option<std::sync::Arc<crate::carrier_battle::ReservationIndex>>,
    land_reach: std::collections::HashMap<(u16, AirWingType, u16, AirMission), AircraftBatchReach>,
    models: std::collections::HashMap<(u16, AirWingType, Option<u32>), ModelValues>,
    base_totals: std::sync::Arc<Vec<u64>>,
    pub(crate) airport_valid: std::collections::HashMap<(u16, u32), bool>,
    reach_scratch: Vec<(AircraftBatchReach, u32)>,
    zone_reach: std::collections::HashMap<(u16, bool, Option<u64>, ReachCacheKey), CachedZoneReach>,
}

impl AirMissionBatchCache {
    fn new(base_totals: std::sync::Arc<Vec<u64>>) -> Self {
        Self {
            base_totals,
            reservations: None,
            airport_valid: Default::default(),
            reach_scratch: Vec::new(),
            zone_reach: Default::default(),
            land_reach: Default::default(),
            models: Default::default(),
        }
    }

    pub(crate) fn model(&mut self, wing: &AirWing, model: Option<u32>) -> &mut ModelValues {
        self.models.entry((wing.owner, wing.wing_type, model)).or_default()
    }

    fn prepare_reach(&mut self, w: &World, host: &dyn NavalAirHost, wing: &AirWing) {
        if host.independent_modifier_reads()
            && !host.cache_mode_bypassed()
            && wing.count > 0
            && carrier_air_wing_ship(w, wing.id).is_none()
            && w.air.air_service.aircraft_service.wing_assignment(wing.id).is_none_or(|a| a.named.is_empty() && a.anonymous == wing.count)
        {
            let key = (wing.owner, wing.wing_type, wing.base_state, wing.mission);
            let input = self.land_reach.entry(key).or_insert_with(|| aircraft_batch_reach_input(w, host, wing, None));
            self.reach_scratch.clear();
            self.reach_scratch.push((*input, wing.count));
        } else {
            fill_aircraft_coverage_inputs(w, host, wing, &mut self.reach_scratch);
        }
    }
}

/// Necessary owner-pair contact eligibility for this frozen mission window.
/// This rejects wholly disjoint owners, without assigning planes by area or
/// redistributing fire among partially overlapping batches of the same owner.
/// Engine rule (docs/air.md#air-overlap, user decision 2026-10-26): once two
/// sides are in contact, at least this share of each side's sorties fights.
pub const AIR_MIN_OVERLAP_SHARE: f64 = 0.25;

#[derive(Default)]
pub struct AirOwnerContacts {
    pairs: BTreeSet<(u16, u16, u16)>,
    participants: BTreeSet<(u16, u16)>,
    /// (zone, owner, enemy) -> share of the owner's reachable area the enemy also reaches.
    reach: BTreeMap<(u16, u16, u16), f64>,
}

impl AirOwnerContacts {
    pub fn allows(&self, zone: u16, a: u16, b: u16) -> bool {
        self.pairs.contains(&(zone, a.min(b), a.max(b)))
    }
    pub fn participates(&self, zone: u16, owner: CountryId) -> bool {
        self.participants.contains(&(zone, owner.raw()))
    }
    /// Engine rule (docs/air.md#air-overlap): the share of `owner`'s
    /// reachable area in `zone` that `enemy` also reaches; 1 without a record.
    pub fn reach(&self, zone: u16, owner: CountryId, enemy: u16) -> f64 {
        self.reach.get(&(zone, owner.raw(), enemy)).copied().unwrap_or(1.0)
    }
}

const DAYLIGHT: std::ops::Range<u32> = 6..18;

/// Fixed local daylight [06:00, 18:00), with integer longitude time zones.
/// This is a deterministic approximation, without seasonal/polar daylight.
pub fn is_night(map: &MapData, province: usize, hour: u32) -> bool {
    let x = map.centroid.get(province).map_or(0.0, |p| p.0);
    let offset = aoww_types::cast::f64_to_u32((x as f64 / map.width.max(1) as f64 * 24.0).floor()) % 24;
    let local = (hour % 24 + offset) % 24;
    !DAYLIGHT.contains(&local)
}

/// Integer longitude shifts permute the same 24 local hours.
pub fn daily_night_fraction(_map: &MapData, _province: usize) -> f64 {
    (24 - DAYLIGHT.len()) as f64 / 24.0
}

pub fn reaches(st: &Static, kind: AirWingType, base: u16, province: usize) -> bool {
    air_reaches_with(st, kind, base, province, 1.0)
}

pub fn base_location(st: &Static, base: usize) -> Option<AirBaseLocation> {
    air_base_location_static(st, base)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirMissionOrderError {
    Conflict(&'static str),
    Forbidden(&'static str),
    NotFound(&'static str),
    Invalid(&'static str),
}

/// Wing IDs are unique. Normal deployments append in ID order. A transferred
/// or otherwise reordered list may miss the binary search, so confirm the
/// identity and fall back to a scan. Slots never survive a roster change.
pub(crate) fn wing_slot(w: &World, id: u32) -> Option<usize> {
    let wings = &w.air.wings;
    wings
        .binary_search_by_key(&id, |wing| wing.id)
        .ok()
        .filter(|&i| wings.get(i).is_some_and(|wing| wing.id == id))
        .or_else(|| wings.iter().position(|wing| wing.id == id))
}

pub fn owned_wing_slot(w: &World, owner: CountryId, id: u32) -> Option<usize> {
    wing_slot(w, id).filter(|&i| w.air.wings.get(i).is_some_and(|wing| wing.owner == owner))
}

pub fn air_mission_order_error(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    wing_id: u32,
    mission: AirMission,
    target_zone: Option<u16>,
) -> Option<AirMissionOrderError> {
    if crate::carrier_recovery::carrier_recovery_busy(w, wing_id) {
        return Some(AirMissionOrderError::Conflict("wing has aircraft awaiting carrier recovery"));
    }
    if mission == AirMission::NavalKamikaze && !aoww_world::country_rule(w, owner.raw(), "can_use_kamikaze_pilots").unwrap_or(false) {
        return Some(AirMissionOrderError::Forbidden("kamikaze pilots are not enabled for this country"));
    }
    if host.raid_wing_busy(w, wing_id) {
        return Some(AirMissionOrderError::Conflict("wing assigned to raid"));
    }
    let Some(wing) = owned_wing_slot(w, owner, wing_id).and_then(|i| w.air.wings.get(i)) else {
        return Some(AirMissionOrderError::NotFound("wing not found"));
    };
    let order = AirWing { mission, target_zone: target_zone.or(wing.target_zone), ..*wing };
    if mission != AirMission::None
        && !aircraft_wing_mission_supported(w, host, &order).unwrap_or_else(|| air_mission_allowed(wing.wing_type, mission))
    {
        return Some(AirMissionOrderError::Forbidden("mission unavailable for this wing type"));
    }
    if mission != AirMission::None && !aircraft_base_available(w, host, wing) {
        return Some(AirMissionOrderError::Forbidden("base unavailable"));
    }
    if mission == AirMission::Training {
        return None;
    }
    if target_zone.is_some_and(|zone| zone as usize >= w.st.num_air_zones) {
        return Some(AirMissionOrderError::Invalid("invalid target region"));
    }
    if mission != AirMission::None
        && let Some(zone) = order.target_zone
        && !aircraft_wing_any_coverage(w, host, &order, w.st.prov_air_zone.provinces(zone))
    {
        return Some(AirMissionOrderError::Invalid("target outside range"));
    }
    None
}

pub fn air_mission_assessment(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> AirMissionAssessment {
    if !crate::air_hour_runtime::air_hour_strike_allowed(w, wing.id) {
        return AirMissionAssessment {
            blocked: Some(AirMissionBlock::Reserved),
            coverage: 0.0,
            weather: 1.0,
            night_fraction: 0.0,
            night_effect: 0.0,
            efficiency: 0,
            sorties: 0,
        };
    }
    if wing.wing_type != AirWingType::Transport {
        return air_flight_assessment(w, host, wing);
    }
    air_mission_base_assessment(w, host, wing)
}

/// Pixel-area weighted province-centroid coverage. Partial coverage is an
/// approximation to intersecting an air range circle with the region polygon.
pub fn air_zone_coverage(w: &World, kind: AirWingType, base: u16, zone: u16) -> f64 {
    if zone as usize >= w.st.num_air_zones {
        return 0.0;
    }
    let (mut all, mut covered) = (0u64, 0u64);
    for &p in w.st.prov_air_zone.provinces(zone) {
        let area = province_weight(&w.st, p);
        all += area;
        if reaches(&w.st, kind, base, p) {
            covered += area;
        }
    }
    if all == 0 { 0.0 } else { covered as f64 / all as f64 }
}

pub fn air_mission_assessment_at(w: &World, host: &dyn NavalAirHost, wing: &AirWing, hour: u64) -> AirMissionAssessment {
    air_mission_assessment_at_with_totals(w, host, wing, hour, BasePlaneTotals::Scan)
}

/// `air_mission_assessment_at` with land-base crowding read through
/// `base_totals`, which must describe this same unchanged World. The plane
/// totals are exact integer sums of the scan's wing set, so the result is
/// bit for bit the per-call scan's; only the scan count changes.
pub fn air_mission_assessment_at_with_totals(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    hour: u64,
    base_totals: BasePlaneTotals<'_>,
) -> AirMissionAssessment {
    if wing.wing_type != AirWingType::Transport {
        air_flight_assessment_at_with_totals(w, host, wing, Some(hour), base_totals)
    } else {
        air_mission_base_assessment_with_fuel_at_totals(w, host, wing, 1.0, Some(hour), base_totals)
    }
}

pub fn air_owner_contacts(world: &World, host: &dyn NavalAirHost) -> AirOwnerContacts {
    air_owner_contacts_where(world, host, |_, w| air_mission_assessment(world, host, w).blocked.is_none())
}

/// `air_owner_contacts` reading `air_mission_assessment_batch` rows (wing order) taken from
/// this World. Between the batch and this call only wing efficiency may have been written,
/// which no assessment reads.
pub fn air_owner_contacts_assessed(world: &World, host: &dyn NavalAirHost, assessments: &[AirMissionAssessment]) -> AirOwnerContacts {
    air_owner_contacts_where(world, host, |i, w| {
        let open = assessments.get(i).is_some_and(|a| a.blocked.is_none());
        debug_assert_eq!(open, air_mission_assessment(world, host, w).blocked.is_none(), "stale assessment for wing {}", w.id);
        open
    })
}

fn air_owner_contacts_where(world: &World, host: &dyn NavalAirHost, open: impl Fn(usize, &AirWing) -> bool + Sync) -> AirOwnerContacts {
    type Coverage = BTreeMap<(u16, u16), (BTreeSet<usize>, BTreeSet<usize>)>;
    let reserved = crate::carrier_battle::carrier_reservations(world);
    let scan = |offset: usize, wings: &[AirWing]| {
        let mut footprints = Coverage::new();
        // Identical range inputs cover the same provinces. Include the
        // legacy base/type and fighter flag so neither can leak across roles.
        let mut seen = std::collections::HashSet::new();
        for (i, wing) in wings.iter().enumerate() {
            let Some(zone) = wing.target_zone.filter(|&z| crate::air_hour_runtime::air_hour_zone_allowed(world, z)) else { continue };
            if !crate::air_hour_runtime::air_hour_wing_combat_allowed(world, wing.id) || reserved(wing.id) {
                continue;
            }
            let Some(role) = crate::aircraft_service::aircraft_combat_group_role(world, host, wing) else { continue };
            if !open(offset + i, wing) || wing.count == 0 {
                continue;
            }
            let fighter = matches!(role, GroupRole::AirSuperiority | GroupRole::Interception);
            for (model, count) in aircraft_wing_batches(world, wing) {
                if count == 0
                    || !aircraft_batch_mission_supported(world, host, wing, model)
                    || aircraft_batch_sortie_planes(world, host, wing, count) == 0
                {
                    continue;
                }
                let input = aircraft_batch_reach_input(world, host, wing, model);
                let legacy = input.legacy_factor.map(|_| (wing.wing_type, wing.base_state));
                if !seen.insert((zone, wing.owner, fighter, input, legacy)) {
                    continue;
                }
                let row = footprints.entry((zone, wing.owner)).or_default();
                for &p in world.st.prov_air_zone.provinces(zone) {
                    if province_weight(&world.st, p) > 0 && input.reaches(&world.st, wing, p) {
                        row.0.insert(p);
                        if fighter {
                            row.1.insert(p);
                        }
                    }
                }
            }
        }
        footprints
    };
    let wings = &world.air.wings;
    let workers = rayon::current_num_threads().min(8);
    let footprints = if workers > 1
        && aoww_types::parallel::AIR_FOOTPRINT_WINGS.open(wings.len())
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
    {
        let size = wings.len().div_ceil(workers).max(32);
        let parts: Vec<_> = wings.par_chunks(size).enumerate().map(|(i, part)| scan(i * size, part)).collect();
        let mut all = Coverage::new();
        for part in parts {
            for (key, (covered, fighters)) in part {
                let row = all.entry(key).or_default();
                row.0.extend(covered);
                row.1.extend(fighters);
            }
        }
        all
    } else {
        scan(0, wings)
    };
    let mut contacts = AirOwnerContacts::default();
    let owners = footprints.iter().collect::<Vec<_>>();
    for (i, (&(zone, a), (left, af))) in owners.iter().copied().enumerate() {
        for (&(other_zone, b), (right, bf)) in owners.get(i + 1..).into_iter().flatten().copied() {
            if zone != other_zone {
                break;
            }
            if !world.wars.at_war(a, b)
                || world.alive.get(a as usize) != Some(&true)
                || world.alive.get(b as usize) != Some(&true)
                || (af.is_disjoint(right) && bf.is_disjoint(left))
            {
                continue;
            }
            contacts.pairs.insert((zone, a.min(b), a.max(b)));
            let area = |set: &BTreeSet<usize>| set.iter().map(|&p| province_weight(&world.st, p) as f64).sum::<f64>();
            let shared = left.intersection(right).map(|&p| province_weight(&world.st, p) as f64).sum::<f64>();
            let (la, ra) = (area(left), area(right));
            if la > 0.0 {
                contacts.reach.insert((zone, a, b), (shared / la).clamp(AIR_MIN_OVERLAP_SHARE, 1.0));
            }
            if ra > 0.0 {
                contacts.reach.insert((zone, b, a), (shared / ra).clamp(AIR_MIN_OVERLAP_SHARE, 1.0));
            }
            contacts.participants.insert((zone, a));
            contacts.participants.insert((zone, b));
        }
    }
    contacts
}

pub fn refresh_air_wing_efficiency(world: &mut World, host: &dyn NavalAirHost, id: u32) {
    let Some(i) = wing_slot(world, id) else {
        return;
    };
    let Some(wing) = world.air.wings.get(i) else {
        return;
    };
    let efficiency = air_mission_assessment(world, host, wing).efficiency;
    if let Some(wing) = world.air.wings.get_mut(i) {
        wing.mission_efficiency = efficiency;
    }
}

/// Lowest share of the zone area that counts in a wing's efficiency once any part of the zone is in
/// range (own design, docs/air.md#air-coverage-floor). Zero coverage still blocks the wing.
pub const AIR_COVERAGE_FLOOR: f64 = 0.5;

pub fn air_mission_base_assessment(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> AirMissionAssessment {
    air_mission_base_assessment_with_fuel(w, host, wing, 1.0)
}

pub fn air_mission_base_assessment_with_fuel(w: &World, host: &dyn NavalAirHost, wing: &AirWing, fuel_factor: f64) -> AirMissionAssessment {
    air_mission_base_assessment_with_fuel_at(w, host, wing, fuel_factor, crate::air_hour_runtime::air_hour_now(w))
}

pub fn air_mission_base_assessment_with_fuel_at(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    fuel_factor: f64,
    hour: Option<u64>,
) -> AirMissionAssessment {
    air_mission_base_assessment_with_fuel_at_impl(w, host, wing, fuel_factor, hour, None, BasePlaneTotals::Scan)
}

/// `air_mission_base_assessment_with_fuel_at` with crowding read through
/// `base_totals` of this same unchanged World (bit-identical result).
pub fn air_mission_base_assessment_with_fuel_at_totals(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    fuel_factor: f64,
    hour: Option<u64>,
    base_totals: BasePlaneTotals<'_>,
) -> AirMissionAssessment {
    air_mission_base_assessment_with_fuel_at_impl(w, host, wing, fuel_factor, hour, None, base_totals)
}

pub fn air_mission_batch_cache(w: &World) -> AirMissionBatchCache {
    AirMissionBatchCache::new(std::sync::Arc::new(air_base_plane_totals(w)))
}

/// `air_mission_base_assessment` through `cache`, which must come from
/// `air_mission_batch_cache` of this same unchanged world. Base plane totals
/// are exact integer sums and the zone reach key holds every scan input, so
/// the result equals the uncached call bit for bit.
pub fn air_mission_base_assessment_cached(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    cache: &mut AirMissionBatchCache,
) -> AirMissionAssessment {
    air_mission_base_assessment_with_fuel_at_impl(
        w,
        host,
        wing,
        1.0,
        crate::air_hour_runtime::air_hour_now(w),
        Some(cache),
        BasePlaneTotals::Scan,
    )
}

pub fn air_mission_assessment_batch(w: &World, host: &dyn NavalAirHost) -> Vec<AirMissionAssessment> {
    air_mission_assessment_batch_inner(w, host, true, crate::air_hour_runtime::air_hour_now(w))
}

pub fn air_mission_assessment_batch_at(w: &World, host: &dyn NavalAirHost, hour: u64) -> Vec<AirMissionAssessment> {
    air_mission_assessment_batch_inner(w, host, false, Some(hour))
}

fn air_mission_assessment_batch_inner(
    w: &World,
    host: &dyn NavalAirHost,
    check_strike_allowed: bool,
    hour: Option<u64>,
) -> Vec<AirMissionAssessment> {
    per_wing_with_cache(w, host, aoww_types::parallel::AIR_ASSESSMENT_WINGS, |_, wing, cache| {
        air_mission_assessment_cached(w, host, wing, check_strike_allowed, hour, cache)
    })
}

/// `assess(index, wing, cache)` for every wing, in wing order. The `World` is unchanged
/// during the batch and a cache only memoises values keyed by all their inputs, so a
/// large batch can give each worker's range of wings its own cache without changing a result.
pub(crate) fn per_wing_with_cache<T: Send>(
    w: &World,
    host: &dyn NavalAirHost,
    min_parallel: aoww_types::parallel::Gate,
    assess: impl Fn(usize, &AirWing, &mut AirMissionBatchCache) -> T + Sync,
) -> Vec<T> {
    let mut cache = air_mission_batch_cache(w);
    if !host.cache_mode_bypassed() && !w.naval.carrier_air_wings.is_empty() {
        cache.reservations = Some(Default::default());
    }
    let wings = w.air.wings.as_slice();
    let threads = rayon::current_num_threads();
    // Check evaluation-local frames on the calling thread before Rayon can steal work.
    if !min_parallel.open(wings.len()) || threads < 2 || !host.independent_modifier_reads() || host.cache_mode_bypassed() {
        let mut cache = cache;
        return wings.iter().enumerate().map(|(i, wing)| assess(i, wing, &mut cache)).collect();
    }
    // One contiguous range, and so one cold cache, per worker. A batch needs
    // about 100 µs at 300 wings with only a few distinct cache keys, so every
    // extra range repeats their misses and a wake-up: with two ranges per
    // worker, 4 threads used about 15% more CPU than one range each.
    // Explicit ranges also keep 3, 5, 6 and 7 workers at that many ranges,
    // which halving splits with a minimum length could not.
    let chunk = wings.len().div_ceil(threads.min(8)).max(16);
    let _batch = host.hot_profile_named("wing assessment dispatch");
    let ranges: Vec<Vec<T>> = wings
        .par_chunks(chunk)
        .enumerate()
        .map(|(r, range)| {
            let _work = host.hot_profile_named("wing assessment workers");
            let mut local = AirMissionBatchCache::new(cache.base_totals.clone());
            local.reservations = cache.reservations.clone();
            range.iter().enumerate().map(|(j, wing)| assess(r * chunk + j, wing, &mut local)).collect()
        })
        .collect();
    let mut out = Vec::with_capacity(wings.len());
    for range in ranges {
        out.extend(range);
    }
    out
}

/// `air_mission_base_assessment_cached` of every wing `wanted` marks (index-aligned with the
/// wings), `None` for the others, in worker chunks like the other batches: each chunk has its
/// own cache over this unchanged World, so the results equal the one-cache serial calls.
pub fn air_base_assessment_batch_indexed(w: &World, host: &dyn NavalAirHost, wanted: &[bool]) -> Vec<Option<AirMissionAssessment>> {
    per_wing_with_cache(w, host, aoww_types::parallel::AIR_ASSESSMENT_WINGS, |i, wing, cache| {
        (wanted.get(i) == Some(&true)).then(|| air_mission_base_assessment_cached(w, host, wing, cache))
    })
}

/// `air_mission_assessment` of each wing `keep` selects, `None` for the
/// others. The selected wings share one batch cache: base plane totals are
/// exact integer sums and the zone reach key holds every input of the scan,
/// so the results equal the uncached per-wing calls and skipping a wing
/// never changes another wing's result.
pub fn air_mission_assessment_batch_where(
    w: &World,
    host: &dyn NavalAirHost,
    mut keep: impl FnMut(&AirWing) -> bool,
) -> Vec<Option<AirMissionAssessment>> {
    let kept: Vec<bool> = w.air.wings.iter().map(&mut keep).collect();
    let hour = crate::air_hour_runtime::air_hour_now(w);
    per_wing_with_cache(w, host, aoww_types::parallel::AIR_ASSESSMENT_WINGS, |i, wing, cache| {
        (kept.get(i) == Some(&true)).then(|| air_mission_assessment_cached(w, host, wing, true, hour, cache))
    })
}

/// `air_mission_assessment_at` through a batch cache (no strike reservation check), for tests.
pub fn air_mission_assessment_cached_for_test(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    hour: u64,
    cache: &mut AirMissionBatchCache,
) -> AirMissionAssessment {
    air_mission_assessment_cached(w, host, wing, false, Some(hour), cache)
}

fn air_mission_assessment_cached(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    check_strike_allowed: bool,
    hour: Option<u64>,
    cache: &mut AirMissionBatchCache,
) -> AirMissionAssessment {
    if check_strike_allowed && !crate::air_hour_runtime::air_hour_strike_allowed(w, wing.id) {
        return AirMissionAssessment {
            blocked: Some(AirMissionBlock::Reserved),
            coverage: 0.0,
            weather: 1.0,
            night_fraction: 0.0,
            night_effect: 0.0,
            efficiency: 0,
            sorties: 0,
        };
    }
    if wing.wing_type == AirWingType::Transport {
        return air_mission_base_assessment_with_fuel_at_impl(w, host, wing, 1.0, hour, Some(cache), BasePlaneTotals::Scan);
    }
    let mut a = air_mission_base_assessment_with_fuel_at_impl(w, host, wing, 1.0, hour, Some(cache), BasePlaneTotals::Scan);
    if a.blocked.is_some() {
        return a;
    }
    if crate::air_training::assessed_fuel(w, host, wing, &a, Some(cache)).is_none() {
        a.blocked = Some(AirMissionBlock::MissingFuelData);
        a.efficiency = 0;
        a.sorties = 0;
        return a;
    }
    if let Some(record) = w
        .air
        .wing_flights
        .binary_search_by_key(&wing.id, |r| r.wing)
        .ok()
        .and_then(|i| w.air.wing_flights.get(i))
        .filter(|r| r.owner == wing.owner && r.last_day == Some(w.day))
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
            && w.st.defines.mission_efficiency_at_lack_of_fuel <= 0.0
            && air_mission_fuel(w, host, wing, 1).is_some_and(|f| f > 0.0)
            && record.fuel_shortfall
        {
            a.blocked = Some(AirMissionBlock::NoFuel);
        }
        return a;
    }
    // The fallback reuses the batch totals: same wing set, same unchanged World.
    air_flight_assessment_at_with_totals(w, host, wing, hour, BasePlaneTotals::Ready(cache.base_totals.as_slice()))
}

fn air_mission_base_assessment_with_fuel_at_impl(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    fuel_factor: f64,
    hour: Option<u64>,
    mut cache: Option<&mut AirMissionBatchCache>,
    base_totals: BasePlaneTotals<'_>,
) -> AirMissionAssessment {
    if wing.mission == AirMission::Training {
        // A batch cache's totals are this same unchanged World's, so training wings use them too.
        let totals = cache.as_ref().map_or(base_totals, |c| BasePlaneTotals::Ready(c.base_totals.as_slice()));
        return air_training_base_assessment(w, host, wing, totals);
    }
    let mut a = AirMissionAssessment {
        blocked: None,
        coverage: 0.0,
        weather: 1.0,
        night_fraction: 0.5,
        night_effect: 1.0,
        efficiency: 0,
        sorties: 0,
    };
    a.blocked = if wing.count == 0 {
        Some(AirMissionBlock::Empty)
    } else if wing.mission == AirMission::None || wing.target_zone.is_none() {
        Some(AirMissionBlock::Standby)
    } else if (wing.mission == AirMission::NavalKamikaze
        && !aoww_world::country_rule(w, CountryId(wing.owner).raw(), "can_use_kamikaze_pilots").unwrap_or(false))
        || !aircraft_wing_mission_supported(w, host, wing).unwrap_or_else(|| air_mission_allowed(wing.wing_type, wing.mission))
    {
        Some(AirMissionBlock::InvalidMission)
    } else if w.alive.get(wing.owner as usize) != Some(&true) || !aircraft_base_available(w, host, wing) {
        Some(AirMissionBlock::InvalidBase)
    } else if host.raid_wing_busy(w, wing.id) {
        Some(AirMissionBlock::Reserved)
    } else if crate::carrier_battle::reserved_in(w, wing.id, cache.as_ref().and_then(|c| c.reservations.as_deref())) {
        Some(AirMissionBlock::CarrierCombat)
    } else if wing.target_zone.is_some_and(|z| z as usize >= w.st.num_air_zones) {
        Some(AirMissionBlock::InvalidTarget)
    } else {
        None
    };
    if a.blocked.is_some() {
        return a;
    }
    let Some(zone) = wing.target_zone else {
        return a;
    };
    let sea_only = wing.mission == AirMission::NavalPatrol;
    let use_batch = cache.is_some();
    let scan_zone_reach = |reach_inputs: &[(AircraftBatchReach, u32)]| {
        // Keep the uncached evaluator independent for differential tests.
        let scan = use_batch.then(|| coverage_scan(&w.st, wing, reach_inputs));
        let (mut total, mut covered, mut weather, mut night) = (0u64, 0.0_f64, 0.0, 0.0);
        for &p in w.st.prov_air_zone.provinces(zone) {
            if sea_only && !w.st.map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea) {
                continue;
            }
            let area = province_weight(&w.st, p);
            total += area;
            let fraction = match &scan {
                Some(calc) => calc(p),
                None => coverage_fraction_with(&w.st, wing, reach_inputs, p),
            };
            if fraction <= 0.0 {
                continue;
            }
            let weight = area as f64 * fraction;
            covered += weight;
            // Existing seasonal weather has no rain/snow intensity; the
            // mapping to region weather is the documented engine rule.
            let factor = w.st.defines.air_weather(w.state_grid.weather.get(p).copied().unwrap_or(WeatherCondition::Clear)).efficiency;
            weather += weight * factor as f64;
            night += weight
                * hour.map_or_else(
                    || daily_night_fraction(&w.st.map, p),
                    |h| if is_night(&w.st.map, p, (h % 24) as u32) { 1.0 } else { 0.0 },
                );
        }
        CachedZoneReach { total, covered, weather, night }
    };
    let CachedZoneReach { total, covered, weather, night } = if let Some(cache) = cache.as_deref_mut() {
        cache.prepare_reach(w, host, wing);
        let reach_key = ReachCacheKey::new(wing, &cache.reach_scratch);
        let key = (zone, sea_only, hour, reach_key);
        if let Some(&cached) = cache.zone_reach.get(&key) {
            cached
        } else {
            let computed = scan_zone_reach(&cache.reach_scratch);
            cache.zone_reach.insert(key, computed);
            computed
        }
    } else {
        with_aircraft_coverage_inputs(w, host, wing, scan_zone_reach)
    };
    if covered <= 0.0 || total == 0 {
        a.blocked = Some(AirMissionBlock::OutOfRange);
        return a;
    }
    a.coverage = covered / total as f64;
    let mods = w.countries.country_mods.get(wing.owner as usize).copied().unwrap_or_default();
    // `air_weather_penalty` / `air_night_penalty` scale the penalty itself (−0.2 = a fifth less).
    a.weather = weather / covered;
    if mods.air_weather_penalty != 0.0 {
        a.weather = 1.0 - (1.0 - a.weather) * (1.0 + mods.air_weather_penalty as f64).max(0.0);
    }
    a.night_fraction = night / covered;
    let night_factor = match wing.mission {
        AirMission::CloseAirSupport => w.st.defines.air_cas_night_factor,
        AirMission::StrategicBombing | AirMission::LogisticsStrike | AirMission::PortStrike | AirMission::NavalStrike => {
            w.st.defines.air_bombing_night_factor
        }
        AirMission::AirSupply => 1.0,
        _ => w.st.defines.air_attack_night_factor,
    };
    a.night_effect = daily_night_effect(night_factor, a.night_fraction);
    let experience = air_wing_experience_bonus(w, host, wing.id).night_penalty;
    let equipment = if let Some(cache) = cache.as_mut()
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
    {
        crate::aircraft_designs::covered_night_penalty(w, host, wing, cache)
    } else {
        aircraft_wing_equipment_modifier(w, host, wing, "night_penalty")
    };
    let night_penalty = mods.air_night_penalty + experience + aoww_types::cast::f64_to_f32(equipment);
    if night_penalty != 0.0 {
        a.night_effect = (1.0 - (1.0 - a.night_effect) * (1.0 + night_penalty as f64).max(0.0)).clamp(0.0, 1.0);
    }
    // The wiki: 200 planes per air base level; "every additional percent of planes causes a
    // −2% overcrowding penalty", reaching −100% at 50% over capacity.
    let crowding_totals = cache.as_ref().map_or(base_totals, |c| BasePlaneTotals::Ready(c.base_totals.as_slice()));
    let crowding = aircraft_base_crowding_with_totals(w, host, wing, crowding_totals);
    let fuel = if wing.wing_type == AirWingType::Transport {
        if w.pools.fuel.get(wing.owner as usize).copied().unwrap_or(0) > 0 {
            1.0
        } else {
            w.st.defines.mission_efficiency_at_lack_of_fuel as f64
        }
    } else {
        fuel_factor
    };
    let recovery = if hour.is_some() {
        let elapsed = w
            .air
            .hour_runtime
            .wings
            .binary_search_by_key(&wing.id, |r| r.wing)
            .ok()
            .and_then(|i| w.air.hour_runtime.wings.get(i))
            .filter(|r| r.owner == wing.owner && r.zone == wing.target_zone && r.mission == wing.mission)
            .map_or(wing.days_in_zone as u64 * 24, |r| r.region_hours);
        crate::air_navy::air_region_recovery_hours(w, wing, elapsed)
    } else {
        crate::air_navy::air_region_recovery_hours(w, wing, wing.days_in_zone as u64 * 24)
    };
    // Keep the existing base/fuel/recovery floor, but coverage/weather may
    // reduce it to zero. A 5% floor must never make an unreachable wing fly.
    let readiness = (crowding * fuel * recovery).clamp(0.05, 1.0)
        * if let Some(ship) = carrier_air_wing_ship(w, wing.id) {
            carrier_sortie_modifiers(w, host, CountryId(wing.owner), ship, wing.wing_type).map_or(0.0, |s| s.efficiency())
        } else {
            1.0
        };
    // The mission's own efficiency modifier; efficiency stays at most 100%.
    let mission = 1.0
        + match wing.mission {
            AirMission::AirSuperiority => mods.air_superiority_efficiency,
            AirMission::Interception => mods.air_intercept_efficiency,
            AirMission::CloseAirSupport => mods.air_cas_efficiency,
            AirMission::PortStrike | AirMission::NavalStrike => mods.air_nav_efficiency,
            _ => 0.0,
        } as f64;
    // A wing that reaches part of its zone flies at least `AIR_COVERAGE_FLOOR` of a full sortie rate.
    let coverage = a.coverage.max(AIR_COVERAGE_FLOOR);
    a.efficiency = aoww_types::cast::f64_to_u8((readiness * coverage * a.weather * mission.max(0.0) * 100.0).round().clamp(0.0, 100.0));
    a.sorties = air_combat::sortie_planes(wing.count, a.efficiency);
    a
}

/// Only a wing flying this mission can reach this particular target state.
pub fn air_strike_reaches_state(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    mission: AirMission,
    state: usize,
) -> bool {
    let Some(st) = world.st.states.get(state) else {
        return false;
    };
    world.air.wings.iter().any(|w| {
        w.owner == owner
            && w.target_zone == Some(zone)
            && w.mission == mission
            && (world.air.hour_runtime.covert_target.is_none() || crate::air_hour_runtime::air_hour_strike_allowed(world, w.id))
            && air_combat::sortie_planes(w.count, w.mission_efficiency) > 0
            && aircraft_coverage_fraction(world, host, w, st.capital as usize) > 0.0
    })
}

pub fn air_strike_planes(world: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16, mission: AirMission, state: usize) -> i32 {
    let Some(st) = world.st.states.get(state) else {
        return 0;
    };
    world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.owner == owner
                && w.target_zone == Some(zone)
                && w.mission == mission
                && (world.air.hour_runtime.covert_target.is_none() || crate::air_hour_runtime::air_hour_strike_allowed(world, w.id))
                && aircraft_coverage_fraction(world, host, w, st.capital as usize) > 0.0
        })
        // Presence caps physical sorties. Darkness belongs to the payload
        // in strike_stats; flooring it here erased a one-plane night raid.
        .map(|w| aoww_types::cast::to_i32(aircraft_sorties_at(world, host, w, st.capital as usize).min(i32::MAX as u32)))
        .sum()
}

/// Full-darkness bombing effect shared with carrier naval payloads.
/// Native night.air_bombing_targetting is distinct from NAir's CAS factor,
/// whose source comment limits it to land combat damage.
pub fn aircraft_bombing_night_effect(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> f64 {
    let mods = w.countries.country_mods.get(wing.owner as usize);
    let strategic =
        if wing.mission == AirMission::StrategicBombing { mods.map_or(0.0, |m| m.air_strategic_bomber_night_penalty) } else { 0.0 };
    let penalty = mods.map_or(0.0, |m| m.air_night_penalty)
        + strategic
        + air_wing_experience_bonus(w, host, wing.id).night_penalty
        + aoww_types::cast::f64_to_f32(aircraft_wing_equipment_modifier(w, host, wing, "night_penalty"));
    (1.0 - (1.0 - w.st.defines.air_bombing_night_factor as f64) * (1.0 + penalty as f64).max(0.0)).clamp(0.0, 1.0)
}

/// Current post-AA payload, with mission loadout, holder rewards, physical
/// coverage, sortie efficiency, target weather and country-adjusted night factor.
pub fn air_strike_strength(world: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16, mission: AirMission, state: usize) -> f64 {
    let key = match mission {
        AirMission::StrategicBombing => "air_bombing",
        AirMission::LogisticsStrike => "air_ground_attack",
        _ => return 0.0,
    };
    let Some(st) = world.st.states.get(state) else {
        return 0.0;
    };
    let province = st.capital as usize;
    // Mission efficiency already limits the flying aircraft. Targeting is
    // a separate native weather modifier on the surviving bombing payload.
    let weather =
        world.st.defines.air_weather(world.state_grid.weather.get(province).copied().unwrap_or(WeatherCondition::Clear)).targetting as f64;
    world
        .air
        .wings
        .iter()
        .filter(|w| w.owner == owner && w.target_zone == Some(zone) && w.mission == mission)
        .filter(|w| crate::air_hour_runtime::air_hour_strike_allowed(world, w.id))
        .map(|w| {
            aircraft_completed_strike_stat_at(world, host, w, province, key) * air_mission_assessment(world, host, w).night_effect * weather
        })
        .sum()
}

/// No country-wide fallback: only current CAS sorties that reach the battle.
pub fn cas_sorties_at(st: &Static, wings: &[AirWing], province: usize, owner: CountryId, hour: u32) -> f32 {
    let Some(&zone) = st.prov_air_zone.get(province) else {
        return 0.0;
    };
    let planes: u32 = wings
        .iter()
        .filter(|w| {
            w.owner == owner
                && w.wing_type == AirWingType::CAS
                && w.mission == AirMission::CloseAirSupport
                && w.target_zone == Some(zone)
                && reaches(st, w.wing_type, w.base_state, province)
        })
        .map(|w| air_combat::sortie_planes(w.count, w.mission_efficiency))
        .sum();
    planes as f32 * if is_night(&st.map, province, hour) { st.defines.air_cas_night_factor } else { 1.0 }
}

/// Fighter opposition to local CAS also requires current reachable sorties.
pub fn fighter_sorties_at(st: &Static, wings: &[AirWing], province: usize, owner: CountryId) -> u32 {
    let Some(&zone) = st.prov_air_zone.get(province) else {
        return 0;
    };
    wings
        .iter()
        .filter(|w| {
            w.owner == owner
                && w.wing_type == AirWingType::Fighter
                && matches!(w.mission, AirMission::AirSuperiority | AirMission::Interception)
                && w.target_zone == Some(zone)
                && reaches(st, w.wing_type, w.base_state, province)
        })
        .map(|w| air_combat::sortie_planes(w.count, w.mission_efficiency))
        .sum()
}
