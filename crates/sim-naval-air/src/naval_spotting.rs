//! Live naval search identity, diplomacy and save adapters; no guessed hulls.
use crate::air_defense::{radar_range, radar_state_center};
use crate::air_operations::{air_mission_assessment_at_with_totals, is_night};
use crate::air_recon::recon_hostile;
use crate::aircraft_designs::{aircraft_batch_property, aircraft_batch_reach_input};
use crate::aircraft_service::{SortieSource, aircraft_sortie_batches};
use crate::carrier_aircraft::BasePlaneTotals;
use crate::naval_air_recon::{naval_recon_quality, naval_recon_ship_zone, naval_recon_visible};
use crate::naval_navigation::{naval_fleet_province, naval_order_zone};
use crate::naval_refit_voyages::naval_refit_transit_fleet;
use crate::naval_repair_return::naval_repair_transit_zone;
use crate::naval_search_runtime::{
    ContactQuality, SearchAccess, SearchHourInput, SearchIdentity, SearchRules, SearchTarget, search_rules_from_defines,
};
use crate::naval_search_stats_cache::build_search_templates;
use crate::{Bin, NavalAirHost};
use aoww_data::map::ProvKind;
use aoww_navy::naval_search::{NavalSearchContact, NavalSearchRuntime, SearchSources};
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::{AirMission, Fleet, NavalMission, VoyagePhase};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub trait NavalSpottingHost {
    fn capture_naval_strength_observations(
        &mut self,
        w: &mut World,
        hour: u64,
        inputs: &[SearchHourInput],
        ships: Option<&HashMap<u64, CombatShip>>,
    );
    fn independent_modifier_reads(&self) -> bool {
        false
    }
    fn prepare_naval_intel(&self, w: &World, pairs: &[(u16, u16)]);
    fn naval_intel_level(&self, w: &World, observer: CountryId, target: CountryId) -> (f64, bool);
    fn search_fuel(&mut self) -> &mut crate::repair_ship_fuel::NavalFuelRatioMemo;
    fn night_oracle_enabled(&self) -> bool {
        true
    }
    fn capture_enabled(&self) -> bool {
        false
    }
    fn capture_navy_source(&self, _observer: u16, _zone: u16, _sub: bool, _id: u64, _before: f64, _after: f64) {}
    fn capture_source_parts(&self, _observer: u16, _target: SearchTarget, _raw: &SearchSources) {}
}

/// Relations are valid only while this search tick holds an immutable World.
/// Owners include every active hull and fleet; observers still span all countries,
/// including countries whose only search sources are radar, aircraft or crypto.
pub struct TickReconRelations {
    incoming: Vec<Vec<u16>>,
    participants: Vec<bool>,
    has_participants: bool,
}
impl TickReconRelations {
    pub fn build(countries: u16, owners: impl IntoIterator<Item = u16>, mut hostile: impl FnMut(u16, u16) -> bool) -> Self {
        let n = countries as usize;
        let mut seen_owners = vec![false; n];
        for owner in owners {
            if let Some(slot) = seen_owners.get_mut(owner as usize) {
                *slot = true;
            }
        }
        let mut incoming = vec![Vec::new(); n];
        let mut participants = vec![false; n];
        let mut has_participants = false;
        for (owner_idx, &is_owner) in seen_owners.iter().enumerate() {
            if !is_owner {
                continue;
            }
            let owner = aoww_types::cast::to_u16(owner_idx);
            let mut observers = Vec::new();
            let mut outgoing = false;
            for country in 0..countries {
                if hostile(country, owner) {
                    observers.push(country);
                }
                // Do not infer symmetry: an owner may only be a search source,
                // or only be a target. Both directions determine relevance.
                outgoing |= hostile(owner, country);
            }
            if outgoing || !observers.is_empty() {
                if let Some(slot) = participants.get_mut(owner_idx) {
                    *slot = true;
                }
                has_participants = true;
            }
            if let Some(slot) = incoming.get_mut(owner_idx) {
                *slot = observers;
            }
        }
        Self { incoming, participants, has_participants }
    }
    pub fn observers(&self, owner: CountryId) -> &[u16] {
        self.incoming.get(owner.index()).map_or(&[], Vec::as_slice)
    }
    pub fn relevant(&self, owner: CountryId) -> bool {
        self.participants.get(owner.index()).copied().unwrap_or(false)
    }
}

struct CachedAirBatch {
    planes: u32,
    coverage: f64,
    night_effect: f64,
    factor: f64,
    surface_detection: f64,
    sub_detection: f64,
}

struct PaidSearchWing {
    index: usize,
    factor: f64,
    sorties: u32,
}

struct SearchTickGeoCache<'a> {
    sea_zones: HashMap<u16, std::sync::OnceLock<(Vec<usize>, u64, f64)>>,
    radars: Vec<(u16, (f64, f64), f64)>,
    wings_by_owner_air_zone: Option<HashMap<(u16, Option<u16>), Vec<PaidSearchWing>>>,
    air_sources: std::collections::HashMap<(u16, u16), Vec<CachedAirBatch>>,
    /// Land-base plane totals of the tick's immutable World, built on the
    /// first assessment that reaches land-base crowding.
    base_totals: std::sync::OnceLock<Vec<u64>>,
    // All zones read the same immutable tick. Avoid building every country's
    // model rows per zone, or at all when no eligible flight reaches batching.
    models: SortieSource<'a>,
}

impl<'a> SearchTickGeoCache<'a> {
    fn new(world: &'a World, host: &'a dyn NavalAirHost) -> Self {
        let mut radars = Vec::new();
        for (s, &level) in world.buildings.state_radar.iter().enumerate() {
            if level > 0
                && let Some(center) = radar_state_center(world, host, s)
            {
                radars.push((crate::state_holder(world, s), center, radar_range(level, &world.st.defines)));
            }
        }
        Self {
            sea_zones: world.st.prov_sea_zone.groups().map(|(z, _)| (z, std::sync::OnceLock::new())).collect(),
            radars,
            wings_by_owner_air_zone: None,
            air_sources: std::collections::HashMap::new(),
            base_totals: std::sync::OnceLock::new(),
            models: SortieSource::new(world, host),
        }
    }

    // Province IDs are indexed by the static assignments. Recheck map
    // kinds and weights only for zones used by this tick. Sparse or NONE
    // assignments must not force a 65,536-element allocation.
    fn sea_area(&self, world: &World, zone: u16) -> Option<&(Vec<usize>, u64, f64)> {
        Some(self.sea_zones.get(&zone)?.get_or_init(|| {
            let mut area = (Vec::new(), 0u64, 0.0);
            for &p in world.st.prov_sea_zone.provinces(zone) {
                if world.st.map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea) {
                    let weight = world.st.map.pixel_count.get(p).copied().unwrap_or(1).max(1) as u64;
                    area.0.push(p);
                    area.1 += weight;
                    area.2 += weight as f64;
                }
            }
            area
        }))
    }

    fn radar_coverage(&self, world: &World, host: &dyn NavalAirHost, observer: u16, zone: u16) -> f64 {
        if self.radars.is_empty() {
            return 0.0;
        }
        let stations: Vec<((f64, f64), f64)> = self
            .radars
            .iter()
            .filter(|&&(holder, _, _)| naval_search_shared(world, host, observer, holder))
            .map(|&(_, center, range)| (center, range))
            .collect();
        if stations.is_empty() {
            return 0.0;
        }
        let Some((provinces, total, _)) = self.sea_area(world, zone) else {
            return 0.0;
        };
        if *total == 0 {
            return 0.0;
        }
        let width = world.st.map.width.max(1) as f64;
        let mut covered = 0u64;
        for &p in provinces {
            let weight = world.st.map.pixel_count.get(p).copied().unwrap_or(1).max(1) as u64;
            let Some(&(x, y)) = world.st.map.centroid.get(p) else {
                continue;
            };
            if stations.iter().any(|&((rx, ry), range)| {
                let dx = (x as f64 - rx).abs().rem_euclid(width);
                dx.min(width - dx).hypot(y as f64 - ry) <= range
            }) {
                covered += weight;
            }
        }
        covered as f64 / *total as f64
    }

    fn ensure_wing_maps(&mut self, world: &World) {
        if self.wings_by_owner_air_zone.is_some() {
            return;
        }
        let flights = &world.air.wing_flights;
        let sorted = flights.windows(2).all(|pair| matches!(pair, [a, b] if a.wing <= b.wing));
        let mut map = HashMap::<_, Vec<PaidSearchWing>>::new();
        let mut cursor = 0;
        let mut previous = 0;
        for (wing_index, wing) in world.air.wings.iter().enumerate() {
            let index = match wing.mission {
                AirMission::AirSuperiority => 0,
                AirMission::CloseAirSupport => 1,
                AirMission::Interception => 2,
                AirMission::StrategicBombing => 3,
                AirMission::NavalStrike => 4,
                AirMission::NavalKamikaze => 7,
                AirMission::PortStrike => 8,
                AirMission::LogisticsStrike => 9,
                AirMission::Recon => 14,
                AirMission::NavalPatrol => 15,
                _ => continue,
            };
            let factor = world.st.defines.naval_search.air_missions.get(index).copied().unwrap_or(0.0);
            if factor <= 0.0 {
                continue;
            }
            // Merge the sorted ledgers once. A query can also inspect an
            // unordered roster or duplicate flight records. In those cases
            // keep the first matching flight, in original record order.
            let candidates = if sorted {
                if wing.id < previous {
                    cursor = flights.partition_point(|r| r.wing < wing.id);
                } else {
                    while flights.get(cursor).is_some_and(|r| r.wing < wing.id) {
                        cursor += 1;
                    }
                }
                previous = wing.id;
                let rest = flights.get(cursor..).unwrap_or_default();
                let count = rest.iter().take_while(|r| r.wing == wing.id).count();
                rest.get(..count).unwrap_or_default()
            } else {
                flights.as_slice()
            };
            let Some(flight) = candidates
                .iter()
                .find(|r| r.wing == wing.id && r.owner == wing.owner && r.last_day == Some(world.day) && r.mission == wing.mission)
            else {
                continue;
            };
            map.entry((wing.owner, wing.target_zone)).or_default().push(PaidSearchWing {
                index: wing_index,
                factor,
                sorties: flight.sorties,
            });
        }
        #[expect(clippy::iter_over_hash_type, reason = "sorts each list in place by wing id")]
        for list in map.values_mut() {
            list.sort_by_key(|row| world.air.wings.get(row.index).map_or(0, |w| w.id));
        }
        self.wings_by_owner_air_zone = Some(map);
    }

    fn build_air_sources(&mut self, world: &World, host: &dyn NavalAirHost, observer: u16, zone: u16, hour: u64) -> Vec<CachedAirBatch> {
        self.ensure_wing_maps(world);
        self.build_air_sources_readonly(world, host, observer, zone, hour)
    }

    fn build_air_sources_readonly(
        &self,
        world: &World,
        host: &dyn NavalAirHost,
        observer: u16,
        zone: u16,
        hour: u64,
    ) -> Vec<CachedAirBatch> {
        let air = world.st.sea_zone_air_zone.get(zone as usize).copied();
        let Some(wing_indices) = self.wings_by_owner_air_zone.as_ref().and_then(|map| map.get(&(observer, air))) else {
            return Vec::new();
        };
        let wing_indices = wing_indices.as_slice();
        let Some((provinces, _, total)) = self.sea_area(world, zone) else {
            return Vec::new();
        };
        if *total <= 0.0 {
            return Vec::new();
        }
        let total = *total;
        let provinces = provinces.as_slice();
        let mut out = Vec::new();
        for &PaidSearchWing { index, factor, sorties } in wing_indices {
            let Some(wing) = world.air.wings.get(index) else {
                continue;
            };
            let assessment = air_mission_assessment_at_with_totals(world, host, wing, hour, BasePlaneTotals::Lazy(&self.base_totals));
            if assessment.blocked.is_some() {
                continue;
            }
            let Ok(batches) = aircraft_sortie_batches(
                world,
                host,
                &world.air.air_service.aircraft_service,
                &self.models,
                wing,
                assessment.sorties.min(sorties),
                assessment.efficiency,
            ) else {
                continue;
            };
            for batch in batches {
                if batch.planes == 0 {
                    continue;
                }
                // Base, model and range are constant across this sortie's coverage scan.
                let reach = aircraft_batch_reach_input(world, host, wing, batch.model);
                let coverage: f64 = provinces
                    .iter()
                    .filter(|&&p| reach.reaches(&world.st, wing, p))
                    .map(|&p| world.st.map.pixel_count.get(p).copied().unwrap_or(1).max(1) as f64)
                    .sum::<f64>()
                    / total;
                let surface_detection =
                    aircraft_batch_property(world, host, wing, batch.model, "surface_detection").unwrap_or(0.0).max(0.0);
                let sub_detection = aircraft_batch_property(world, host, wing, batch.model, "sub_detection").unwrap_or(0.0).max(0.0);
                out.push(CachedAirBatch {
                    planes: batch.planes,
                    coverage,
                    night_effect: assessment.night_effect,
                    factor,
                    surface_detection,
                    sub_detection,
                });
            }
        }
        out
    }

    fn air_sources_fold(
        &mut self,
        world: &World,
        host: &dyn NavalAirHost,
        observer: u16,
        zone: u16,
        sub: bool,
        hour: u64,
        mut push: impl FnMut(u32, f64, f64),
    ) {
        if !self.air_sources.contains_key(&(observer, zone)) {
            let batches = self.build_air_sources(world, host, observer, zone, hour);
            self.air_sources.insert((observer, zone), batches);
        }
        if let Some(batches) = self.air_sources.get(&(observer, zone)) {
            for b in batches {
                let detection = if sub { b.sub_detection } else { b.surface_detection };
                // The count is the actual paid batch; only its reachable sea
                // area, current night and mission coefficient scale its stat.
                let effective = detection * b.coverage * b.night_effect;
                if effective > 0.0 {
                    push(b.planes, effective, b.factor);
                }
            }
        }
    }
}

struct CachedSearchSource {
    radar_fraction: f64,
    has_planes: bool,
    radar_part: f64,
    navy_part: f64,
    air_part: f64,
    valid_base: bool,
    raw_navy: Vec<f64>,
    raw_planes: Vec<(u32, f64, f64)>,
}

fn naval_search_roll(observer: u16, ship: u64, hour: u64, chance: f64) -> bool {
    aoww_types::rng::chance(aoww_types::rng::Stream::NavalSearch, &[hour, ship, u64::from(observer)], chance.clamp(0.0, 1.0))
}

pub fn naval_search_radar(w: &World, host: &dyn NavalAirHost, observer: u16, zone: u16) -> f64 {
    SearchTickGeoCache::new(w, host).radar_coverage(w, host, observer, zone)
}

pub fn naval_search_air_sources(
    w: &World,
    host: &dyn NavalAirHost,
    observer: u16,
    zone: u16,
    sub: bool,
    hour: u64,
) -> Vec<(u32, f64, f64)> {
    let mut sources = Vec::new();
    SearchTickGeoCache::new(w, host).air_sources_fold(w, host, observer, zone, sub, hour, |planes, effective, factor| {
        sources.push((planes, effective, factor));
    });
    sources
}

// The same physical navigation vertex used by naval_recon_ship_zone.
// Unknown positions do not acquire a synthetic night or a target position.
pub fn naval_search_source_province(w: &World, id: u64) -> Option<usize> {
    let ship = w.naval.runtime.ship(ShipId(id))?;
    let province = if let Some(fleet) = ship.fleet {
        naval_fleet_province(w, fleet)?
    } else {
        let r = w.naval.repair_returns.get(&id)?;
        *r.route.get(r.leg as usize)?
    };
    let p = province as usize;
    (p < w.st.map.centroid.len()).then_some(p)
}

pub fn naval_search_night_detection(w: &World, id: u64, hour: u64, value: f64, modifier: f32) -> f64 {
    if modifier == 0.0 {
        return value;
    }
    let Some(p) = naval_search_source_province(w, id) else {
        return value;
    };
    if !is_night(&w.st.map, p, (hour % 24) as u32) {
        return value;
    }
    value * (1.0 + modifier as f64).max(0.0)
}

/// The user selected the continuous 5/40 crypto interpolation, summed
/// native source curves and target visibility applied to all sources.
/// Every observed submarine still needs its own successful identity roll.
pub fn tick_naval_search(world: &mut World, host: &dyn NavalAirHost, spotting_host: &mut dyn NavalSpottingHost, hour: u64) {
    if world.naval.search_runtime.last_hour.is_some_and(|h| h >= hour) {
        return;
    }
    // Nothing below mutates diplomacy/alive before advance_naval_search.
    // Deduplicate owner relations once per tick; never reuse them next hour.
    let owners =
        world.naval.runtime.active_ships().map(|ship| ship.owner).chain(world.naval.fleet_registry.fleets.iter().map(|fleet| fleet.owner));
    let relations = TickReconRelations::build(aoww_types::cast::to_u16(world.st.n_countries), owners, |observer, target| {
        recon_hostile(world, observer, target)
    });
    if !relations.has_participants && world.naval.search_runtime.contacts.is_empty() {
        world.naval.naval_search_stats_cache.entries.clear();
        return;
    }
    let has_transits = !world.naval.repair_returns.is_empty() || !world.naval.transfer_voyages.is_empty();
    let mut recon_zone_by_runtime_owner: std::collections::HashMap<(u64, u16), Option<u16>> =
        std::collections::HashMap::with_capacity(world.naval.fleets.len());
    let mut has_active_anonymous = false;
    let mut presence_candidates: Vec<(u16, u16, Option<FleetId>, u32)> = Vec::new();
    for f in &world.naval.fleet_registry.fleets {
        if f.mission_efficiency == 0 {
            continue;
        }
        let non_hold = !matches!(f.mission, NavalMission::Hold | NavalMission::Training);
        if !non_hold && !naval_refit_transit_fleet(world, f.id) {
            continue;
        }
        if !relations.relevant(CountryId(f.owner)) {
            continue;
        }
        let runtime_opt = world.naval.fleets.get(&f.id).copied();
        if let Some(runtime) = runtime_opt {
            let zone = *recon_zone_by_runtime_owner.entry((runtime.0, f.owner)).or_insert_with(|| naval_order_zone(world, f));
            if non_hold && let Some(z) = zone {
                presence_candidates.push((f.owner, z, Some(runtime), 0));
            }
        } else {
            has_active_anonymous = true;
            if non_hold && let Some(z) = naval_order_zone(world, f) {
                presence_candidates.push((f.owner, z, None, f.capitals + f.screens + f.submarines));
            }
        }
    }
    if recon_zone_by_runtime_owner.is_empty() && !has_active_anonymous && !has_transits && world.naval.search_runtime.contacts.is_empty() {
        world.naval.naval_search_stats_cache.entries.clear();
        let rules = search_rules_from_defines(&world.st.defines);
        let known_identities = std::collections::HashMap::new();
        if let Err(error) =
            advance_naval_search_with_identities(world, host, spotting_host, hour, &rules, &[], Some(&known_identities), None)
        {
            host.diag(&format!("naval search refused: {error}"));
        }
        return;
    }
    let raid_busy: std::collections::HashSet<u64> = world.war.conflicts.active_raids.iter().filter_map(|r| r.origin_ship).collect();
    // Every consumer looks up a ship by ID. Target and source traversal
    // still use their ordered identity and membership lists.
    let mut ships: HashMap<u64, CombatShip> = HashMap::new();
    let mut ship_zones: std::collections::HashMap<u64, (u16, bool)> = std::collections::HashMap::new();
    let mut owned_ids: BTreeMap<(u16, u16), Vec<u64>> = BTreeMap::new();
    let mut active_fleets: BTreeSet<FleetId> = BTreeSet::new();
    let mut stats_cache = std::mem::take(&mut world.naval.naval_search_stats_cache);
    // Membership depends only on the immutable fleet roster and raid set.
    // Keep the mutable fuel callback on the calling thread.
    let mut targets = Vec::new();
    let fleets = &world.naval.fleet_registry.fleets;
    let parallel = aoww_types::parallel::SPOTTING_FLEETS.open(fleets.len())
        && rayon::current_num_threads() > 1
        && !spotting_host.capture_enabled()
        && spotting_host.independent_modifier_reads()
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed();
    let identify = |f: &Fleet| {
        naval_fleet_search_identity_with_busy(
            world,
            host,
            f,
            if world.naval.fleets.contains_key(&f.id) { SearchTarget::SurfaceFleet(f.id) } else { SearchTarget::AnonymousFleet(f.id) },
            Some(&raid_busy),
        )
    };
    let mut templates = || {
        let _phase = host.hot_profile_named("nav search templates");

        {
            let mut candidates = Vec::new();
            for ship in world.naval.runtime.active_ships() {
                if ship.status == ShipStatus::Available
                    && ship.hp > 0.0
                    && let Some(fleet) = ship.fleet
                {
                    active_fleets.insert(fleet);
                }
                // A hull is unused as either target or source only when both
                // directed relation sets are empty. This is not a fleet-only gate.
                if !relations.relevant(CountryId(ship.owner)) {
                    continue;
                }
                if ship.status != ShipStatus::Available || ship.hp <= 0.0 {
                    continue;
                }
                let Some(zone) = (if let Some(fleet) = ship.fleet {
                    recon_zone_by_runtime_owner.get(&(fleet.0, ship.owner)).copied().flatten()
                } else if has_transits {
                    naval_repair_transit_zone(world, ship.id.0)
                } else {
                    None
                }) else {
                    continue;
                };
                if raid_busy.contains(&ship.id.0) {
                    continue;
                }
                candidates.push((ship, zone));
            }
            ships.reserve(candidates.len());
            let weather = (!candidates.is_empty()).then(|| crate::naval_ships::naval_weather_modifiers(world));
            build_search_templates(
                &mut stats_cache,
                world,
                host,
                &candidates,
                weather.as_deref().unwrap_or_default(),
                |w, ship, design| spotting_host.search_fuel().ship_with_design(w, host, ship, design),
                |ship, zone, combat| {
                    // Hold refit detachments can be observed but do not proactively
                    // search with their detection statistics.
                    if !world.naval.refit_voyages.contains_key(&ship.id.0) && !world.naval.transfer_voyages.contains_key(&ship.id.0) {
                        owned_ids.entry((ship.owner, zone)).or_default().push(ship.id.0);
                    }
                    if combat.role == ShipRole::Submarine || ship.fleet.is_none() {
                        ship_zones.insert(ship.id.0, (zone, ship.fleet.is_none()));
                    }
                    ships.insert(ship.id.0, combat);
                },
            );
        }
        // Each accepted row was inserted only after its cache entry was
        // installed. A size difference therefore identifies stale entries.
        debug_assert!(ships.keys().all(|id| stats_cache.entries.contains_key(id)));
        if stats_cache.len() != ships.len() {
            stats_cache.prune(&ships);
        }
        drop(_phase);
    };
    // Air observations and sensor geography only need the post-flight
    // snapshot. They can be indexed while the caller resolves ship fuel.
    // Traced searches retain lazy geography and serial callback order.
    let observations = || {
        let mut contact_idx: Vec<(u16, SearchTarget, usize)> =
            world.naval.search_runtime.contacts.iter().enumerate().map(|(i, r)| (r.observer, r.identity.target, i)).collect();
        contact_idx.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| a.2.cmp(&b.2)));
        let mut air_recon_spots: Vec<(u16, u64)> = world
            .naval
            .air_recon_spots
            .iter()
            .filter(|r| {
                r.observed_hour == hour
                    && recon_hostile(world, r.observer, r.target)
                    && naval_recon_quality(world, r, hour) > 0.0
                    && world.naval.runtime.ship(ShipId(r.ship)).is_some_and(|ship| {
                        ship.owner == r.target
                            && ship.status == ShipStatus::Available
                            && ship.hp > 0.0
                            && (if let Some(fleet) = ship.fleet {
                                recon_zone_by_runtime_owner.get(&(fleet.0, ship.owner)).copied().flatten()
                            } else {
                                naval_repair_transit_zone(world, r.ship)
                            }) == Some(r.zone)
                    })
            })
            .map(|r| (r.observer, r.ship))
            .collect();
        air_recon_spots.sort_unstable();
        air_recon_spots.dedup();
        (contact_idx, air_recon_spots)
    };
    let mut prepared_geo = None;
    let (contact_idx, air_recon_spots) = if parallel {
        let mut indexes = Default::default();
        rayon::in_place_scope(|scope| {
            scope.spawn(|_| {
                let _phase = host.hot_profile_named("nav search fleet identities");
                targets = fleets.par_iter().with_min_len(32).filter_map(identify).collect();
            });
            scope.spawn(|_| {
                let _phase = host.hot_profile_named("nav search air and contacts");
                indexes = observations();
                let mut geo = SearchTickGeoCache::new(world, host);
                geo.ensure_wing_maps(world);
                prepared_geo = Some(geo);
            });
            templates();
            host.hot_profile_named("nav search join identities")
        });
        indexes
    } else {
        templates();
        targets.extend(fleets.iter().filter_map(identify));
        observations()
    };
    let _phase = host.hot_profile_named("nav search targets");
    let owned: BTreeMap<(u16, u16), Vec<&CombatShip>> =
        owned_ids.into_iter().map(|(k, ids)| (k, ids.into_iter().filter_map(|id| ships.get(&id)).collect())).collect();
    let mut presence_set: BTreeSet<(u16, u16)> = BTreeSet::new();
    for (owner, zone, runtime_opt, anon_count) in presence_candidates {
        if runtime_opt.map_or(anon_count > 0, |id| active_fleets.contains(&id)) {
            presence_set.insert((owner, zone));
        }
    }
    #[expect(clippy::iter_over_hash_type, reason = "targets are sorted by their unique target key right after")]
    for (&id, &(zone, _)) in &ship_zones {
        let Some(ship) = ships.get(&id) else {
            continue;
        };
        if world.alive.get(ship.owner as usize) != Some(&true) {
            continue;
        }
        let target = if ship.role == ShipRole::Submarine { SearchTarget::Submarine(id) } else { SearchTarget::SurfaceShip(id) };
        targets.push(SearchIdentity { target, owner: ship.owner, zone, members: vec![id], anonymous_revision: 0 });
    }
    targets.sort_by_key(|t| t.target);
    let rules = search_rules_from_defines(&world.st.defines);
    let rules_valid = rules.validate().is_ok();
    let native = &world.st.defines.naval_search;
    let capture_enabled = spotting_host.capture_enabled();
    let night_enabled = spotting_host.night_oracle_enabled();
    drop(_phase);
    let _phase = host.hot_profile_named("nav search inputs");
    // A small surviving fleet can still be observed by many countries.
    // Estimate directed observations before building per-zone inputs. A
    // traced search or a shared temporary scope needs the original order.
    let grouped = !capture_enabled
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
        && spotting_host.independent_modifier_reads()
        && (aoww_types::parallel::SEARCH_TARGETS.open(targets.len())
            || (rayon::current_num_threads() > 1
                && aoww_types::parallel::SEARCH_OBSERVERS
                    .open(targets.iter().map(|t| relations.observers(CountryId(t.owner)).len()).sum::<usize>())));
    let inputs = if grouped {
        tick_naval_search_inputs_parallel(
            world,
            host,
            spotting_host,
            hour,
            &targets,
            &ships,
            &relations,
            &owned,
            &presence_set,
            &contact_idx,
            &air_recon_spots,
            prepared_geo,
            &rules,
            rules_valid,
            native,
            night_enabled,
        )
    } else {
        let mut inputs = Vec::new();
        // Built on the first target only: a tick with no target never pays for the geo index.
        let mut geo_cache = prepared_geo;
        let mut zone_observer_cache: std::collections::HashMap<(u16, u16), (f64, Option<f64>, bool)> = std::collections::HashMap::new();
        let mut source_cache: std::collections::HashMap<(u16, u16, bool), CachedSearchSource> = std::collections::HashMap::new();
        let mut intel_cache: std::collections::HashMap<(u16, u16), f64> = std::collections::HashMap::new();
        let mut actual: Vec<&CombatShip> = Vec::new();
        let mut target_actual: Vec<&CombatShip> = Vec::new();
        for identity in &targets {
            let geo_cache = geo_cache.get_or_insert_with(|| SearchTickGeoCache::new(world, host));
            actual.clear();
            actual.extend(identity.members.iter().filter_map(|id| ships.get(id)));
            let anonymous = matches!(identity.target, SearchTarget::AnonymousFleet(_));
            let sub = matches!(identity.target, SearchTarget::Submarine(_))
                || (!actual.is_empty() && actual.iter().all(|s| s.role == ShipRole::Submarine));
            target_actual.clear();
            target_actual.extend(actual.iter().copied().filter(|s| sub || s.role != ShipRole::Submarine));
            let visibility = if anonymous {
                1.0
            } else {
                if target_actual.is_empty() {
                    continue;
                }
                target_actual
                    .iter()
                    .map(|s| {
                        let visibility = if sub { s.stats.sub_visibility } else { s.stats.surface_visibility };
                        let repair = world.naval.repair_returns.get(&s.id.0).is_some_and(|v| v.phase == VoyagePhase::Outbound);
                        visibility.max(0.0) as f64 * if repair { native.returning_visibility } else { 1.0 }
                    })
                    .sum::<f64>()
                    / target_actual.len() as f64
                    * native.visibility
            };
            let target_mods = world.countries.country_mods.get(identity.owner as usize);
            let navy_visibility = target_mods.map_or(0.0, |m| m.navy_visibility as f64);
            let against = target_mods.map_or(0.0, |m| m.spotting_chance_against as f64);
            let visibility = if navy_visibility != 0.0 { visibility * (1.0 + navy_visibility).max(0.0) } else { visibility };
            let target_speed = target_actual.iter().map(|s| s.stats.naval_speed.max(0.0) as f64).reduce(f64::min);
            let running_away = !actual.is_empty()
                && actual.iter().all(|s| {
                    world.naval.condition_runtime.ships.binary_search_by_key(&s.id.0, |r| r.ship).ok().is_some_and(|i| {
                        world.naval.condition_runtime.ships.get(i).is_some_and(|r| r.retreat_started.is_some_and(|h| h <= hour))
                    })
                });
            for &observer in relations.observers(CountryId(identity.owner)) {
                let own: &[&CombatShip] = owned.get(&(observer, identity.zone)).map_or(&[], Vec::as_slice);
                let (radar_fraction, own_speed, has_sub_detector) =
                    *zone_observer_cache.entry((observer, identity.zone)).or_insert_with(|| {
                        let radar = geo_cache.radar_coverage(world, host, observer, identity.zone);
                        let speed = own.iter().map(|s| s.stats.naval_speed.max(0.0) as f64).reduce(f64::min);
                        let sub_det = own.iter().any(|s| s.stats.sub_detection > 0.0);
                        (radar, speed, sub_det)
                    });
                let cached = source_cache.entry((observer, identity.zone, sub)).or_insert_with(|| {
                    let modifier = world.countries.country_mods.get(observer as usize).map_or(0.0, |m| m.night_spotting_chance);
                    let mut navy_valid = true;
                    let mut navy_sum = 0.0;
                    let mut raw_navy = if capture_enabled { Vec::with_capacity(own.len()) } else { Vec::new() };
                    for s in own {
                        let value = (if sub { s.stats.sub_detection } else { s.stats.surface_detection }).max(0.0) as f64;
                        let adjusted =
                            if night_enabled { naval_search_night_detection(world, s.id.0, hour, value, modifier) } else { value };
                        if capture_enabled {
                            spotting_host.capture_navy_source(observer, identity.zone, sub, s.id.0, value, adjusted);
                            raw_navy.push(adjusted);
                        }
                        if !adjusted.is_finite() || adjusted < 0.0 {
                            navy_valid = false;
                        }
                        navy_sum += adjusted;
                    }
                    let mut air_valid = true;
                    let mut has_planes = false;
                    let mut air_sum = 0.0;
                    let mut raw_planes = Vec::new();
                    geo_cache.air_sources_fold(world, host, observer, identity.zone, sub, hour, |planes, d, m| {
                        has_planes = true;
                        if capture_enabled {
                            raw_planes.push((planes, d, m));
                        }
                        if !d.is_finite() || d < 0.0 || !m.is_finite() || m < 0.0 {
                            air_valid = false;
                        }
                        air_sum += planes as f64 / rules.normalized_airwing_size * d * m;
                    });
                    let parts_res = if rules_valid && navy_valid && air_valid {
                        rules.source_parts_from_sums(radar_fraction, navy_sum, air_sum, 0.0, false)
                    } else {
                        Err("invalid naval search sources")
                    };
                    match parts_res {
                        Ok(parts) => CachedSearchSource {
                            radar_fraction,
                            has_planes,
                            radar_part: parts.radar,
                            navy_part: parts.navy,
                            air_part: parts.air,
                            valid_base: true,
                            raw_navy,
                            raw_planes,
                        },
                        Err(_) => CachedSearchSource {
                            radar_fraction,
                            has_planes,
                            radar_part: 0.0,
                            navy_part: 0.0,
                            air_part: 0.0,
                            valid_base: false,
                            raw_navy,
                            raw_planes,
                        },
                    }
                });
                let diff = *intel_cache.entry((observer, identity.owner)).or_insert_with(|| {
                    let (a, a_valid) = spotting_host.naval_intel_level(world, CountryId(observer), CountryId(identity.owner));
                    let (b, b_valid) = spotting_host.naval_intel_level(world, CountryId(identity.owner), CountryId(observer));
                    if a_valid && b_valid { a - b } else { 0.0 }
                });
                let decryption_fraction = native.crypto_fraction(diff);
                if capture_enabled {
                    let raw = SearchSources {
                        radar_fraction: cached.radar_fraction,
                        navy_detection: cached.raw_navy.clone(),
                        plane_detection: cached.raw_planes.clone(),
                        decryption_fraction,
                    };
                    spotting_host.capture_source_parts(observer, identity.target, &raw);
                }
                if let Some(input) = build_search_hour_input(
                    world,
                    hour,
                    identity,
                    observer,
                    against,
                    visibility,
                    target_speed,
                    running_away,
                    sub,
                    own_speed,
                    has_sub_detector,
                    cached,
                    decryption_fraction,
                    presence_set.contains(&(observer, identity.zone)),
                    &contact_idx,
                    &air_recon_spots,
                    &rules,
                    native,
                ) {
                    inputs.push(input);
                }
            }
        }
        inputs
    };
    drop(_phase);
    let _phase = host.hot_profile_named("nav search commit");
    let known_identities: std::collections::HashMap<SearchTarget, SearchIdentity> = targets.into_iter().map(|id| (id.target, id)).collect();
    // Only the contact ledger changes before capture. The assembled hulls
    // still describe the same equipment, crews, damage and fuel.
    if let Err(error) =
        advance_naval_search_with_identities(world, host, spotting_host, hour, &rules, &inputs, Some(&known_identities), Some(&ships))
    {
        host.diag(&format!("naval search refused: {error}"));
    }
    world.naval.naval_search_stats_cache = stats_cache;
}

#[allow(clippy::too_many_arguments)]
fn build_search_hour_input(
    world: &World,
    hour: u64,
    identity: &SearchIdentity,
    observer: u16,
    against: f64,
    visibility: f64,
    target_speed: Option<f64>,
    running_away: bool,
    sub: bool,
    own_speed: Option<f64>,
    has_sub_detector: bool,
    cached: &CachedSearchSource,
    decryption_fraction: f64,
    presence: bool,
    contact_idx: &[(u16, SearchTarget, usize)],
    air_recon_spots: &[(u16, u64)],
    rules: &SearchRules,
    native: &aoww_data::defines::NavalSearchRules,
) -> Option<SearchHourInput> {
    if !presence && cached.radar_fraction == 0.0 && !cached.has_planes && decryption_fraction <= 0.0 {
        return None;
    }
    if !cached.valid_base || !decryption_fraction.is_finite() {
        return None;
    }
    let decryption_part = rules.decryption_base * decryption_fraction;
    if !decryption_part.is_finite() {
        return None;
    }
    let base = rules.base + cached.radar_part + cached.navy_part + cached.air_part + decryption_part;
    let increment = native.progress(base, visibility, running_away, sub, own_speed, target_speed);
    let spot = world.countries.country_mods.get(observer as usize).map_or(0.0, |m| m.spotting_chance as f64);
    let increment = if spot != 0.0 || against != 0.0 { increment * (1.0 + spot).max(0.0) * (1.0 + against).max(0.0) } else { increment };
    let contact_start = contact_idx.partition_point(|&(o, t, _)| (o, t) < (observer, identity.target));
    let previous = contact_idx
        .get(contact_start..)?
        .iter()
        .take_while(|&&(o, t, _)| o == observer && t == identity.target)
        .find_map(|&(_, _, idx)| {
            let r = world.naval.search_runtime.contacts.get(idx)?;
            (r.identity == *identity).then_some(r.progress_percent)
        })
        .unwrap_or(0.0);
    let quality = rules.quality_for_progress((previous + increment).min(100.0));
    let mut observations = [None; 2];
    if let SearchTarget::Submarine(id) = identity.target {
        let detected = has_sub_detector
            && naval_search_roll(
                observer,
                id,
                hour,
                (native.sub_initial_base
                    + native.sub_initial_spotting * base.max(0.0).powf(native.sub_initial_power)
                    + native.sub_initial_speed * increment)
                    / 100.0,
            );
        if detected {
            observations[0] = Some(quality.max(ContactQuality::Low));
        }
        if air_recon_spots.binary_search(&(observer, id)).is_ok() {
            observations[1] = Some(quality.max(ContactQuality::Low));
        }
    } else if quality != ContactQuality::None {
        if presence || cached.radar_fraction > 0.0 || decryption_fraction > 0.0 {
            observations[0] = Some(quality);
        }
        if cached.has_planes {
            observations[1] = Some(quality);
        }
    }
    Some(SearchHourInput { observer, identity: identity.clone(), hourly_progress_percent: increment, observations })
}

#[allow(clippy::too_many_arguments)]
fn tick_naval_search_inputs_parallel<'w>(
    world: &'w World,
    host: &'w dyn NavalAirHost,
    spotting_host: &dyn NavalSpottingHost,
    hour: u64,
    targets: &[SearchIdentity],
    ships: &HashMap<u64, CombatShip>,
    relations: &TickReconRelations,
    owned: &BTreeMap<(u16, u16), Vec<&CombatShip>>,
    presence_set: &BTreeSet<(u16, u16)>,
    contact_idx: &[(u16, SearchTarget, usize)],
    air_recon_spots: &[(u16, u64)],
    prepared_geo: Option<SearchTickGeoCache<'w>>,
    rules: &SearchRules,
    rules_valid: bool,
    native: &aoww_data::defines::NavalSearchRules,
    night_enabled: bool,
) -> Vec<SearchHourInput> {
    struct PreparedTarget<'a> {
        identity: &'a SearchIdentity,
        against: f64,
        visibility: f64,
        target_speed: Option<f64>,
        running_away: bool,
        sub: bool,
    }
    // Limit splitting of short hourly passes on large pools. Large scenarios
    // can still use more workers once a partition exceeds 128 rows.
    let grain = |len: usize, minimum| len.div_ceil(8).clamp(minimum, 128);
    let prepared: Vec<PreparedTarget<'_>> = targets
        .par_iter()
        .with_min_len(grain(targets.len(), 16))
        .map_init(Vec::<&CombatShip>::new, |actual, identity| {
            if relations.observers(CountryId(identity.owner)).is_empty() {
                return None;
            }
            actual.clear();
            actual.extend(identity.members.iter().filter_map(|id| ships.get(id)));
            let anonymous = matches!(identity.target, SearchTarget::AnonymousFleet(_));
            let sub = matches!(identity.target, SearchTarget::Submarine(_))
                || (!actual.is_empty() && actual.iter().all(|s| s.role == ShipRole::Submarine));
            // Retreat considers the whole group. Only visibility and speed exclude
            // submarines from mixed groups. Retain preserves member summation order.
            let running_away = !actual.is_empty()
                && actual.iter().all(|s| {
                    world
                        .naval
                        .condition_runtime
                        .ships
                        .binary_search_by_key(&s.id.0, |r| r.ship)
                        .ok()
                        .and_then(|i| world.naval.condition_runtime.ships.get(i))
                        .is_some_and(|r| r.retreat_started.is_some_and(|h| h <= hour))
                });
            if !sub {
                actual.retain(|s| s.role != ShipRole::Submarine);
            }
            let visibility = if anonymous {
                1.0
            } else {
                if actual.is_empty() {
                    return None;
                }
                actual
                    .iter()
                    .map(|s| {
                        let visibility = if sub { s.stats.sub_visibility } else { s.stats.surface_visibility };
                        let repair = world.naval.repair_returns.get(&s.id.0).is_some_and(|v| v.phase == VoyagePhase::Outbound);
                        visibility.max(0.0) as f64 * if repair { native.returning_visibility } else { 1.0 }
                    })
                    .sum::<f64>()
                    / actual.len() as f64
                    * native.visibility
            };
            let target_mods = world.countries.country_mods.get(identity.owner as usize);
            let navy_visibility = target_mods.map_or(0.0, |m| m.navy_visibility as f64);
            let against = target_mods.map_or(0.0, |m| m.spotting_chance_against as f64);
            let visibility = if navy_visibility != 0.0 { visibility * (1.0 + navy_visibility).max(0.0) } else { visibility };
            let target_speed = actual.iter().map(|s| s.stats.naval_speed.max(0.0) as f64).reduce(f64::min);
            Some(PreparedTarget { identity, against, visibility, target_speed, running_away, sub })
        })
        .flatten_iter()
        .collect();
    if prepared.is_empty() {
        return Vec::new();
    }
    let mut source_keys: Vec<(u16, u16, bool)> = Vec::new();
    let mut intel_keys: Vec<(u16, u16)> = Vec::new();
    // Many targets share these three values, and the key sets below depend on nothing else.
    let mut target_kinds: Vec<(u16, u16, bool)> = prepared.iter().map(|t| (t.identity.owner, t.identity.zone, t.sub)).collect();
    target_kinds.sort_unstable();
    target_kinds.dedup();
    let mut previous_owner = None;
    for (owner, zone, sub) in target_kinds {
        let observers = relations.observers(CountryId(owner));
        source_keys.extend(observers.iter().map(|&observer| (observer, zone, sub)));
        // Owners are grouped and their directed observers are already unique.
        if previous_owner != Some(owner) {
            intel_keys.extend(observers.iter().map(|&observer| (observer, owner)));
            previous_owner = Some(owner);
        }
    }
    source_keys.sort_unstable();
    source_keys.dedup();
    // Removing the final key component preserves lexicographic order.
    let mut zone_observer_keys: Vec<_> = source_keys.iter().map(|&(observer, zone, _)| (observer, zone)).collect();
    zone_observer_keys.dedup();
    intel_keys.sort_unstable();

    // Both lookups use the same unique keys. Build each pair once, avoiding
    // a second parallel barrier and hash table on every simulated hour.
    struct ZoneInputs {
        radar: f64,
        speed: Option<f64>,
        sub_detector: bool,
        batches: Vec<CachedAirBatch>,
    }
    let mut zone_observer_cache = std::collections::HashMap::<(u16, u16), ZoneInputs>::new();
    // Keep the host's mutable intel memo on this thread. Geography reads only
    // the immutable tick snapshot and can run while the memo is populated.
    let (intel_cache, join) = rayon::in_place_scope(|scope| {
        scope.spawn(|_| {
            let _phase = host.hot_profile_named("nav search geography");
            let mut geo_cache = prepared_geo.unwrap_or_else(|| SearchTickGeoCache::new(world, host));
            geo_cache.ensure_wing_maps(world);
            zone_observer_cache = zone_observer_keys
                .par_iter()
                .with_min_len(zone_observer_keys.len().div_ceil(32).clamp(2, 64))
                .map(|&(observer, zone)| {
                    let own: &[&CombatShip] = owned.get(&(observer, zone)).map_or(&[], Vec::as_slice);
                    let radar = geo_cache.radar_coverage(world, host, observer, zone);
                    let speed = own.iter().map(|s| s.stats.naval_speed.max(0.0) as f64).reduce(f64::min);
                    let sub_det = own.iter().any(|s| s.stats.sub_detection > 0.0);
                    let batches = geo_cache.build_air_sources_readonly(world, host, observer, zone, hour);
                    ((observer, zone), ZoneInputs { radar, speed, sub_detector: sub_det, batches })
                })
                .collect();
        });
        let _phase = host.hot_profile_named("nav search intel");
        {
            let _rows = host.hot_profile_named("nav search country rows");
            spotting_host.prepare_naval_intel(world, &intel_keys);
        }
        let mut intel_cache: std::collections::HashMap<(u16, u16), f64> = std::collections::HashMap::with_capacity(intel_keys.len());
        for (observer, owner) in intel_keys {
            let (a, a_valid) = spotting_host.naval_intel_level(world, CountryId(observer), CountryId(owner));
            let (b, b_valid) = spotting_host.naval_intel_level(world, CountryId(owner), CountryId(observer));
            intel_cache.insert((observer, owner), if a_valid && b_valid { a - b } else { 0.0 });
        }
        drop(_phase);
        (intel_cache, host.hot_profile_named("nav search join geography"))
    });
    drop(join);

    let _phase = host.hot_profile_named("nav search sources");
    let source_cache: std::collections::HashMap<(u16, u16, bool), CachedSearchSource> = source_keys
        .par_iter()
        .with_min_len(grain(source_keys.len(), 8))
        .map(|&(observer, zone, sub)| {
            let own: &[&CombatShip] = owned.get(&(observer, zone)).map_or(&[], Vec::as_slice);
            let inputs = zone_observer_cache.get(&(observer, zone));
            let radar_fraction = inputs.map_or(0.0, |v| v.radar);
            let modifier = world.countries.country_mods.get(observer as usize).map_or(0.0, |m| m.night_spotting_chance);
            let mut navy_valid = true;
            let mut navy_sum = 0.0;
            for s in own {
                let value = (if sub { s.stats.sub_detection } else { s.stats.surface_detection }).max(0.0) as f64;
                let adjusted = if night_enabled { naval_search_night_detection(world, s.id.0, hour, value, modifier) } else { value };
                if !adjusted.is_finite() || adjusted < 0.0 {
                    navy_valid = false;
                }
                navy_sum += adjusted;
            }
            let mut air_valid = true;
            let mut has_planes = false;
            let mut air_sum = 0.0;
            if let Some(batches) = inputs.map(|v| &v.batches) {
                for b in batches {
                    let detection = if sub { b.sub_detection } else { b.surface_detection };
                    let effective = detection * b.coverage * b.night_effect;
                    if effective > 0.0 {
                        has_planes = true;
                        if !effective.is_finite() || !b.factor.is_finite() || b.factor < 0.0 {
                            air_valid = false;
                        }
                        air_sum += b.planes as f64 / rules.normalized_airwing_size * effective * b.factor;
                    }
                }
            }
            let parts_res = if rules_valid && navy_valid && air_valid {
                rules.source_parts_from_sums(radar_fraction, navy_sum, air_sum, 0.0, false)
            } else {
                Err("invalid naval search sources")
            };
            let cached = match parts_res {
                Ok(parts) => CachedSearchSource {
                    radar_fraction,
                    has_planes,
                    radar_part: parts.radar,
                    navy_part: parts.navy,
                    air_part: parts.air,
                    valid_base: true,
                    raw_navy: Vec::new(),
                    raw_planes: Vec::new(),
                },
                Err(_) => CachedSearchSource {
                    radar_fraction,
                    has_planes,
                    radar_part: 0.0,
                    navy_part: 0.0,
                    air_part: 0.0,
                    valid_base: false,
                    raw_navy: Vec::new(),
                    raw_planes: Vec::new(),
                },
            };
            ((observer, zone, sub), cached)
        })
        .collect();

    drop(_phase);
    let _phase = host.hot_profile_named("nav search rows");
    let per_target: Vec<Vec<SearchHourInput>> = prepared
        .par_iter()
        .with_min_len(grain(prepared.len(), 8))
        .map(|t| {
            let mut out = Vec::new();
            for &observer in relations.observers(CountryId(t.identity.owner)) {
                let Some((own_speed, has_sub_detector)) =
                    zone_observer_cache.get(&(observer, t.identity.zone)).map(|v| (v.speed, v.sub_detector))
                else {
                    continue;
                };
                let Some(cached) = source_cache.get(&(observer, t.identity.zone, t.sub)) else {
                    continue;
                };
                let diff = intel_cache.get(&(observer, t.identity.owner)).copied().unwrap_or(0.0);
                let decryption_fraction = native.crypto_fraction(diff);
                if let Some(input) = build_search_hour_input(
                    world,
                    hour,
                    t.identity,
                    observer,
                    t.against,
                    t.visibility,
                    t.target_speed,
                    t.running_away,
                    t.sub,
                    own_speed,
                    has_sub_detector,
                    cached,
                    decryption_fraction,
                    presence_set.contains(&(observer, t.identity.zone)),
                    contact_idx,
                    air_recon_spots,
                    rules,
                    native,
                ) {
                    out.push(input);
                }
            }
            out
        })
        .collect();
    per_target.into_iter().flatten().collect()
}

fn naval_fleet_search_identity(w: &World, host: &dyn NavalAirHost, fleet: &Fleet, target: SearchTarget) -> Option<SearchIdentity> {
    naval_fleet_search_identity_with_busy(w, host, fleet, target, None)
}

fn naval_fleet_search_identity_with_busy(
    w: &World,
    host: &dyn NavalAirHost,
    fleet: &Fleet,
    target: SearchTarget,
    raid_busy: Option<&std::collections::HashSet<u64>>,
) -> Option<SearchIdentity> {
    if fleet.mission_efficiency == 0
        || (matches!(fleet.mission, NavalMission::Hold | NavalMission::Training) && !naval_refit_transit_fleet(w, fleet.id))
        || w.alive.get(fleet.owner as usize) != Some(&true)
    {
        return None;
    }
    let zone = naval_order_zone(w, fleet)?;
    if let Some(&runtime) = w.naval.fleets.get(&fleet.id) {
        if !matches!(target, SearchTarget::SurfaceFleet(_)) {
            return None;
        }
        let mut members: Vec<_> = w
            .naval
            .runtime
            .fleet(runtime)
            .into_iter()
            .flat_map(|r| &r.members)
            .filter_map(|&id| w.naval.runtime.ship(ShipId(id)))
            .filter(|s| {
                s.fleet == Some(runtime)
                    && s.owner == fleet.owner
                    && s.status == ShipStatus::Available
                    && s.hp > 0.0
                    && raid_busy.map_or_else(|| !host.raid_ship_busy(w, s.id.0), |set| !set.contains(&s.id.0))
            })
            .map(|s| s.id.0)
            .collect();
        members.sort_unstable();
        if members.is_empty() {
            return None;
        }
        Some(SearchIdentity { target, owner: fleet.owner, zone, members, anonymous_revision: 0 })
    } else {
        if !matches!(target, SearchTarget::AnonymousFleet(_)) || fleet.capitals + fleet.screens + fleet.submarines == 0 {
            return None;
        }
        // A count revision detects regrouping; it is never a guessed ship identity.
        let revision = (fleet.capitals as u64).wrapping_mul(0x9e3779b97f4a7c15)
            ^ (fleet.screens as u64).wrapping_mul(0xbf58476d1ce4e5b9)
            ^ (fleet.submarines as u64).wrapping_mul(0x94d049bb133111eb);
        Some(SearchIdentity { target, owner: fleet.owner, zone, members: Vec::new(), anonymous_revision: revision })
    }
}

pub fn naval_search_identity(w: &World, host: &dyn NavalAirHost, target: SearchTarget) -> Option<SearchIdentity> {
    match target {
        SearchTarget::Invalid => None,
        SearchTarget::SurfaceFleet(id) | SearchTarget::AnonymousFleet(id) => {
            let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.id == id)?;
            naval_fleet_search_identity(w, host, fleet, target)
        }
        SearchTarget::SurfaceShip(id) | SearchTarget::Submarine(id) => {
            let ship = w.naval.runtime.ship(ShipId(id))?;
            if w.alive.get(ship.owner as usize) != Some(&true)
                || host.raid_ship_busy(w, ship.id.0)
                || (ship.role == ShipRole::Submarine) != matches!(target, SearchTarget::Submarine(_))
            {
                return None;
            }
            Some(SearchIdentity {
                target,
                owner: ship.owner,
                zone: naval_recon_ship_zone(w, host, id)?,
                members: vec![id],
                anonymous_revision: 0,
            })
        }
    }
}

pub fn naval_search_shared(w: &World, host: &dyn NavalAirHost, a: u16, b: u16) -> bool {
    w.alive.get(a as usize) == Some(&true)
        && w.alive.get(b as usize) == Some(&true)
        && (a == b
            || host.same_faction(w, a, b)
            || w.diplomacy.subjects.overlord.get(a as usize) == Some(&Some(b))
            || w.diplomacy.subjects.overlord.get(b as usize) == Some(&Some(a)))
}

/// Accept only final, explicitly resolved source values. The integration
/// never silently chooses an unpublished visibility/crypto composition.
pub fn advance_naval_search(
    w: &mut World,
    host: &dyn NavalAirHost,
    spotting_host: &mut dyn NavalSpottingHost,
    hour: u64,
    rules: &SearchRules,
    inputs: &[SearchHourInput],
) -> Result<bool, &'static str> {
    advance_naval_search_with_identities(w, host, spotting_host, hour, rules, inputs, None, None)
}

fn advance_naval_search_with_identities(
    w: &mut World,
    host: &dyn NavalAirHost,
    spotting_host: &mut dyn NavalSpottingHost,
    hour: u64,
    rules: &SearchRules,
    inputs: &[SearchHourInput],
    known_identities: Option<&std::collections::HashMap<SearchTarget, SearchIdentity>>,
    ships: Option<&HashMap<u64, CombatShip>>,
) -> Result<bool, &'static str> {
    let mut runtime = std::mem::take(&mut w.naval.search_runtime);
    let result = runtime.advance_hour_with_identity_map(
        hour,
        rules,
        inputs,
        known_identities,
        |t| naval_search_identity(w, host, t),
        |a, b| recon_hostile(w, a, b),
    );
    w.naval.search_runtime = runtime;
    if result == Ok(true) {
        spotting_host.capture_naval_strength_observations(w, hour, inputs, ships);
    }
    result
}

pub fn reconcile_naval_search(w: &mut World, host: &dyn NavalAirHost) {
    if w.naval.search_runtime.contacts.is_empty() {
        return;
    }
    let mut runtime = std::mem::take(&mut w.naval.search_runtime);
    reconcile_search_runtime(w, host, &mut runtime, |_| true);
    w.naval.search_runtime = runtime;
}

/// `reconcile_naval_search` after a command that changed only fleet `fleet_id`, when every
/// contact passed the reconciliation before it. A contact's verdict reads its observer, its
/// target and that target's own fleet (a ship's fleet, a fleet target's registry row), so only
/// the contacts on this fleet or on ships of its runtime fleet can have changed.
pub fn reconcile_naval_search_fleet(w: &mut World, host: &dyn NavalAirHost, fleet_id: u32) {
    if w.naval.search_runtime.contacts.is_empty() {
        return;
    }
    let runtime_fleet = w.naval.fleets.get(&fleet_id).copied();
    let mut runtime = std::mem::take(&mut w.naval.search_runtime);
    reconcile_search_runtime(w, host, &mut runtime, |contact| match contact.identity.target {
        SearchTarget::Invalid => true,
        SearchTarget::SurfaceFleet(id) | SearchTarget::AnonymousFleet(id) => id == fleet_id,
        SearchTarget::SurfaceShip(id) | SearchTarget::Submarine(id) => {
            w.naval.runtime.ship(ShipId(id)).is_none_or(|ship| ship.fleet.is_none() || ship.fleet == runtime_fleet)
        }
    });
    w.naval.search_runtime = runtime;
    debug_assert!(naval_search_reconciled(w, host), "a fleet-only naval search reconciliation left a stale contact");
}

/// Whether `reconcile_naval_search` would keep every contact and so leave the world as it is.
/// The reconciliation only removes contacts, so an equal count means it would change nothing.
pub fn naval_search_reconciled(w: &World, host: &dyn NavalAirHost) -> bool {
    let mut probe = w.naval.search_runtime.clone();
    reconcile_search_runtime(w, host, &mut probe, |_| true);
    probe.contacts.len() == w.naval.search_runtime.contacts.len()
}

/// `reconcile_naval_search` on a runtime taken out of `w`: keeps, in order, exactly the contacts
/// whose observer is still hostile to the target's owner and whose target's live identity still
/// matches. Each contact's verdict depends only on that contact and the world, so a second run
/// over unchanged inputs keeps every contact.
fn reconcile_search_runtime(
    w: &World,
    host: &dyn NavalAirHost,
    runtime: &mut NavalSearchRuntime,
    check: impl Fn(&NavalSearchContact) -> bool,
) {
    let raid_busy: std::collections::HashSet<u64> = w.war.conflicts.active_raids.iter().filter_map(|r| r.origin_ship).collect();
    let fleet_by_id =
        std::cell::LazyCell::new(|| w.naval.fleet_registry.fleets.iter().map(|f| (f.id, f)).collect::<std::collections::HashMap<_, _>>());
    let recon_zone_by_runtime_owner = std::cell::LazyCell::new(|| {
        let mut zones: std::collections::HashMap<(u64, u16), Option<u16>> = std::collections::HashMap::with_capacity(w.naval.fleets.len());
        for f in &w.naval.fleet_registry.fleets {
            if f.mission_efficiency > 0
                && (!matches!(f.mission, NavalMission::Hold | NavalMission::Training) || naval_refit_transit_fleet(w, f.id))
                && let Some(&runtime) = w.naval.fleets.get(&f.id)
            {
                zones.entry((runtime.0, f.owner)).or_insert_with(|| crate::naval_navigation::runtime_order_zone(w, runtime));
            }
        }
        zones
    });
    // Fleets can be observed by many countries. Materialize their member
    // list at most once. A single-hull identity can be checked in place.
    let mut fleets = std::collections::HashMap::new();
    runtime.contacts.retain(|r| {
        if !check(r) {
            return true;
        }
        let identity = &r.identity;
        if !recon_hostile(w, r.observer, identity.owner) {
            return false;
        }
        let target = identity.target;
        match target {
            SearchTarget::Invalid => false,
            SearchTarget::SurfaceFleet(id) | SearchTarget::AnonymousFleet(id) => {
                let current = fleets.entry(target).or_insert_with(|| {
                    let fleet = fleet_by_id.get(&id)?;
                    naval_fleet_search_identity_with_busy(w, host, fleet, target, Some(&raid_busy))
                });
                current.as_ref() == Some(identity)
            }
            SearchTarget::SurfaceShip(id) | SearchTarget::Submarine(id) => {
                let Some(ship) = w.naval.runtime.ship(ShipId(id)) else { return false };
                if ship.status != ShipStatus::Available
                    || ship.hp <= 0.0
                    || ship.owner != identity.owner
                    || identity.members.as_slice() != [id]
                    || identity.anonymous_revision != 0
                    || raid_busy.contains(&ship.id.0)
                    || (ship.role == ShipRole::Submarine) != matches!(target, SearchTarget::Submarine(_))
                {
                    return false;
                }
                let zone = if let Some(fleet) = ship.fleet {
                    recon_zone_by_runtime_owner.get(&(fleet.0, ship.owner)).copied().flatten()
                } else {
                    naval_repair_transit_zone(w, id)
                };
                zone == Some(identity.zone)
            }
        }
    });
}

pub fn naval_search_access(
    w: &World,
    host: &dyn NavalAirHost,
    observer: u16,
    target: SearchTarget,
    hour: u64,
    access: SearchAccess,
    rules: &SearchRules,
) -> bool {
    let Some(identity) = naval_search_identity(w, host, target) else {
        return false;
    };
    w.naval.search_runtime.allows(
        observer,
        &identity,
        hour,
        access,
        rules,
        |a, b| recon_hostile(w, a, b),
        |a, b| host.same_faction(w, a, b),
        |a, b| w.diplomacy.subjects.overlord.get(a as usize) == Some(&Some(b)),
    )
}

pub fn naval_search_submarine_visible(
    w: &World,
    host: &dyn NavalAirHost,
    observer: u16,
    ship: u64,
    hour: u64,
    rules: &SearchRules,
) -> bool {
    let Some(identity) = naval_search_identity(w, host, SearchTarget::Submarine(ship)) else {
        return false;
    };
    w.naval.search_runtime.submarine_observed(
        observer,
        &identity,
        hour,
        rules,
        |a, b| recon_hostile(w, a, b),
        |a, b| host.same_faction(w, a, b),
        |a, b| w.diplomacy.subjects.overlord.get(a as usize) == Some(&Some(b)),
    ) || w.naval.air_recon_spots.iter().any(|r| {
        r.ship == ship
            && r.zone == identity.zone
            && recon_hostile(w, observer, r.target)
            && naval_search_shared(w, host, observer, r.observer)
            && naval_recon_visible(w, host, r, hour)
    })
}

pub fn naval_search_ship_allowed(w: &World, host: &dyn NavalAirHost, observer: u16, ship: u64, hour: u64, access: SearchAccess) -> bool {
    let Some(s) = w.naval.runtime.ship(ShipId(ship)) else {
        return false;
    };
    let target = match s.fleet {
        Some(runtime) => {
            let Some((&id, _)) = w.naval.fleets.iter().find(|(_, id)| **id == runtime) else {
                return false;
            };
            SearchTarget::SurfaceFleet(id)
        }
        None => {
            if s.role == ShipRole::Submarine {
                SearchTarget::Submarine(ship)
            } else {
                SearchTarget::SurfaceShip(ship)
            }
        }
    };
    let rules = search_rules_from_defines(&w.st.defines);
    naval_search_access(w, host, observer, target, hour, access, &rules)
        && (s.role != ShipRole::Submarine || naval_search_submarine_visible(w, host, observer, ship, hour, &rules))
}

pub fn naval_search_owner_allowed(
    w: &World,
    host: &dyn NavalAirHost,
    observer: u16,
    target: u16,
    zone: u16,
    hour: u64,
    access: SearchAccess,
) -> bool {
    let rules = search_rules_from_defines(&w.st.defines);
    w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == target && naval_order_zone(w, f) == Some(zone)).any(|f| {
        if w.naval.fleets.contains_key(&f.id) {
            naval_fleet_search_identity(w, host, f, SearchTarget::SurfaceFleet(f.id))
                .is_some_and(|identity| identity.members.iter().any(|&id| naval_search_ship_allowed(w, host, observer, id, hour, access)))
        } else {
            // Anonymous submarine counts never acquire a discoverable identity.
            f.capitals + f.screens > 0 && naval_search_access(w, host, observer, SearchTarget::AnonymousFleet(f.id), hour, access, &rules)
        }
    })
}

pub fn clear_naval_search_country(w: &mut World, c: u16) {
    w.naval.search_runtime.contacts.retain(|r| r.observer != c && r.identity.owner != c);
    if w.naval.search_runtime.contacts.is_empty() {
        w.naval.search_runtime.last_hour = None;
    }
}

pub fn state_naval_search_runtime(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.item(&mut w.naval.search_runtime);
    // A fresh reader has not decoded FleetNavigation yet. Keep the writer
    // check here; readers validate the complete identity graph at the end
    // of state_all instead of relying on the destination world's old rows.
    if b.writing() && !b.is_err() && !validate_naval_search_references(w, host) {
        b.fail("invalid live naval search runtime");
    }
}

pub fn validate_naval_search_references(w: &World, host: &dyn NavalAirHost) -> bool {
    w.naval
        .search_runtime
        .validate(w.day as u64 * 24 + 24, w.st.n_countries, w.st.num_sea_zones, |t| naval_search_identity(w, host, t))
        .is_ok()
}
