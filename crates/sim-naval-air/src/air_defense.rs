//! State AA/radar, technology caps and derived regional air detection.
//! Public game defines determine coefficients; daily probability integration,
//! weighted state centers and AA plane losses are estimates (docs/air.md).
use crate::{Bin, NavalAirHost, aces, air_combat, state_holder};
use aoww_air_service::SortieBatch;
use aoww_country::ai::BuildingKind;
use aoww_data::map::MapData;
use aoww_types::rng::Stream;
use aoww_types::{CountryId, NONE, WeatherCondition};
use aoww_world::World;
use aoww_world::ledger::Asset;
use aoww_world::types::{AirMission, AirWing, AirWingType};
use aoww_world::world_static::Static;
use std::cmp::Ordering;
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub use aoww_world::radar_range;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AirDetection {
    pub occupation: f64,
    pub radar_coverage: f64,
    pub chance: f64,
    pub efficiency: f64,
    /// Expected detected share used by the daily air-combat integration.
    pub engaged_fraction: f64,
}

fn air_building_source_cap(st: &Static, kind: BuildingKind) -> u8 {
    st.buildings
        .defs
        .get(kind.vanilla_id())
        .map_or(if kind == BuildingKind::AntiAir { 5 } else { 6 }, |d| aoww_types::cast::to_u8(d.state_max.clamp(0, 15)))
}

/// Pixel-weighted province centers; unwrap longitude relative to one
/// member province so a state across the map seam has a local center.
fn radar_state_center_uncached(st: &Static, s: usize) -> Option<(f64, f64)> {
    let state = st.states.get(s)?;
    let anchor = st.map.centroid.get(*state.provinces.first()? as usize)?.0 as f64;
    let width = st.map.width.max(1) as f64;
    let (mut x, mut y, mut all) = (0.0, 0.0, 0.0);
    for &p in &state.provinces {
        let Some(&(px, py)) = st.map.centroid.get(p as usize) else { continue };
        let area = st.map.pixel_count.get(p as usize).copied().unwrap_or(0) as f64;
        if area == 0.0 {
            continue;
        }
        let dx = (px as f64 - anchor + width / 2.0).rem_euclid(width) - width / 2.0;
        x += (anchor + dx) * area;
        y += py as f64 * area;
        all += area;
    }
    (all > 0.0).then(|| ((x / all).rem_euclid(width), y / all))
}

fn cached_radar_state_centers(st: &Arc<Static>) -> Arc<Vec<Option<(f64, f64)>>> {
    type Cache = Vec<(Weak<Static>, Arc<Vec<Option<(f64, f64)>>>)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let st_ptr = Arc::as_ptr(st);
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    guard.retain(|(w, _)| w.strong_count() > 0);
    if let Some((_, centers)) = guard.iter().find(|(w, _)| std::ptr::eq(w.as_ptr(), st_ptr)) {
        return Arc::clone(centers);
    }
    let centers = Arc::new((0..st.states.len()).map(|s| radar_state_center_uncached(st, s)).collect());
    guard.push((Arc::downgrade(st), Arc::clone(&centers)));
    centers
}

fn radar_covers(map: &MapData, stations: &[((f64, f64), f64)], p: usize) -> bool {
    if stations.is_empty() {
        return false;
    }
    let width = map.width.max(1) as f64;
    let Some(&(x, y)) = map.centroid.get(p) else {
        return false;
    };
    stations.iter().any(|&((rx, ry), range)| {
        let dx = (x as f64 - rx).abs().rem_euclid(width);
        let dx = dx.min(width - dx);
        dx * dx + (y as f64 - ry).powi(2) <= range * range
    })
}

/// Observer's live, area-weighted air-zone radar coverage. Invalid observers
/// and unknown/empty zones return zero and never inspect foreign stations.
pub fn radar_coverage(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16) -> f64 {
    if w.alive.get(owner.index()) != Some(&true) || zone as usize >= w.st.num_air_zones {
        return 0.0;
    }
    let stations = radar_stations(w, host, owner);
    let has_radar = !stations.is_empty();
    let (mut total, mut covered) = (0u64, 0u64);
    for &p in w.st.prov_air_zone.provinces(zone) {
        let area = w.st.map.pixel_count.get(p).copied().unwrap_or(0) as u64;
        if area == 0 {
            continue;
        }
        total += area;
        if has_radar && radar_covers(&w.st.map, &stations, p) {
            covered += area;
        }
    }
    if total == 0 { 0.0 } else { covered as f64 / total as f64 }
}

/// Detection reads live control, allied radar, current search aircraft,
/// local night and the same coarse weather mapping as mission efficiency.
pub fn air_detection(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16) -> AirDetection {
    air_detection_with_hour(w, host, owner, zone, None, None, None)
}

pub fn state_bombing_damage_multiplier(w: &World, s: usize) -> f64 {
    // The source comment explicitly gives five levels = sixty percent.
    let base = (1.0 + state_aa_strength(w, s) * w.st.defines.air_aa_bombing_damage_factor as f64).clamp(0.0, 1.0);
    let holder = state_holder(w, s);
    let factor = w.countries.country_mods.get(holder as usize).map_or(0.0, |m| m.industry_air_damage_factor as f64);
    (base * (1.0 + factor).max(0.0)).max(0.0)
}

pub fn air_detection_at(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16, hour: u64) -> AirDetection {
    air_detection_with_hour(w, host, owner, zone, Some(hour), None, None)
}

/// Completed foreign history can exceed the current builder's technology;
/// construction may only add a level below its own researched source cap.
pub fn queueable_air_defense_level(w: &World, host: &dyn NavalAirHost, c: CountryId, s: usize, kind: BuildingKind) -> i32 {
    if !matches!(kind, BuildingKind::AntiAir | BuildingKind::Radar)
        || s >= w.st.states.len()
        || !host.master_build_allowed(w, c, aoww_types::cast::to_u32(s))
        || (kind == BuildingKind::AntiAir && w.state_grid.state_demilitarized.get(s) == Some(&true))
    {
        return 0;
    }
    let current = if kind == BuildingKind::AntiAir { w.buildings.state_anti_air.get(s) } else { w.buildings.state_radar.get(s) };
    let Some(&current) = current else { return 0 };
    let researched = w.research.researched.get(c.index()).map_or(&[][..], Vec::as_slice);
    let cap = host.catalog_building_limit(
        w,
        s,
        0,
        kind.vanilla_id(),
        w.st.tech.building_level_cap(researched, kind.vanilla_id(), air_building_source_cap(&w.st, kind)) as i32,
    );
    let damaged: i32 =
        w.strategic.nuclear_building_damage.iter().filter(|d| d.state as usize == s && d.kind == kind).map(|d| d.levels as i32).sum();
    (cap - current as i32 - damaged).max(0)
}

/// Pixel-weighted province centers; unwrap longitude relative to one
/// member province so a state across the map seam has a local center.
pub fn radar_state_center(w: &World, host: &dyn NavalAirHost, s: usize) -> Option<(f64, f64)> {
    if host.cache_mode_bypassed() {
        radar_state_center_uncached(&w.st, s)
    } else {
        cached_radar_state_centers(&w.st).get(s).copied().flatten()
    }
}

// Shared by air detection and observer-only map queries; station ordering and
// coverage predicate are the original air-detection calculation.
pub fn radar_stations(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> Vec<((f64, f64), f64)> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Vec::new();
    }
    let d = &w.st.defines;
    let centers = (!host.cache_mode_bypassed()).then(|| cached_radar_state_centers(&w.st));
    w.buildings
        .state_radar
        .iter()
        .enumerate()
        .filter_map(|(s, &level)| {
            let holder = state_holder(w, s);
            let friendly = w.alive.get(holder as usize) == Some(&true)
                && !w.wars.at_war(owner.raw(), holder)
                && (holder == owner || host.is_ally(w, owner, CountryId(holder)));
            if level == 0 || !friendly {
                return None;
            }
            let center = match &centers {
                Some(centers) => centers.get(s).copied().flatten(),
                None => radar_state_center_uncached(&w.st, s),
            };
            center.map(|center| (center, radar_range(level, d)))
        })
        .collect()
}

pub fn air_detection_with_assessments(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    hour: u64,
    assessments: &[(bool, u32)],
) -> AirDetection {
    assert_eq!(assessments.len(), w.air.wings.len());
    air_detection_with_hour(w, host, owner, zone, Some(hour), Some(assessments), None)
}

pub fn air_detection_with_assessments_and_radar(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    hour: u64,
    assessments: &[(bool, u32)],
    stations: &[((f64, f64), f64)],
) -> AirDetection {
    assert_eq!(assessments.len(), w.air.wings.len());
    air_detection_with_hour(w, host, owner, zone, Some(hour), Some(assessments), Some(stations))
}

pub fn state_aa_strength(w: &World, s: usize) -> f64 {
    let base = w.st.buildings.defs.get("anti_air_building").map_or(1.0, |b| b.air_defence) as f64;
    let holder = state_holder(w, s);
    let modifier = w.countries.country_mods.get(holder as usize).map_or(0.0, |m| m.static_anti_air_damage_factor as f64);
    w.buildings.state_anti_air.get(s).copied().unwrap_or(0) as f64 * base * (1.0 + modifier).max(0.0)
}

/// Static guns attack actual bombing batches. Their public chance/damage
/// coefficients and each model's air defense are kept; the daily expected
/// loss formula is estimated until an executable comparison is available.
pub fn state_aa_strike_losses(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, zone: u16, mission: AirMission, s: usize) -> u32 {
    let strength = state_aa_strength(w, s);
    if strength <= 0.0 || !w.wars.at_war(owner.raw(), state_holder(w, s)) {
        return 0;
    }
    let holder = state_holder(w, s);
    let modifier = w.countries.country_mods.get(holder as usize).map_or(0.0, |m| m.static_anti_air_hit_chance_factor as f64);
    let chance = w.st.defines.air_aa_plane_damage_chance as f64 * (1.0 + modifier).max(0.0);
    // The `tech_air_damage_factor` of the attacking country scales what the guns do to its planes.
    let damage = w.st.defines.air_aa_plane_damage_factor as f64
        * (1.0 + w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.tech_air_damage))).max(0.0);
    if chance <= 0.0 || damage <= 0.0 {
        return 0;
    }
    let Some(capital) = w.st.states.get(s).map(|st| st.capital as usize) else {
        return 0;
    };
    aa_strike_losses(w, host, owner, zone, mission, capital, 0xAA300000 ^ s as u64, strength * chance * damage)
}

/// Anti-air guns of total expected effect `power` (strength × hit chance × damage) shoot at
/// `owner`'s wings flying `mission` in `zone` that reach `province`: each model batch loses
/// `power` ÷ its air defence × its planes (at most all of them), rounded by a fixed roll.
pub fn aa_strike_losses(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    mission: AirMission,
    province: usize,
    salt: u64,
    power: f64,
) -> u32 {
    if power.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return 0;
    }
    strike_batch_losses(w, host, owner, zone, mission, province, salt, |_, _, batch| power / batch.stats.defence.max(0.1) as f64)
}

pub fn strike_batch_losses(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    mission: AirMission,
    province: usize,
    salt: u64,
    fraction: impl Fn(u32, &[SortieBatch], &SortieBatch) -> f64,
) -> u32 {
    if let Err(e) = crate::aircraft_service::transfers::synchronize_aircraft_service(world, host) {
        host.diag(&format!("state AA reconciliation refused: {e}"));
        return 0;
    }
    let mut wings: Vec<_> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.owner == owner
                && w.target_zone == Some(zone)
                && w.mission == mission
                && (world.air.hour_runtime.covert_target.is_none() || crate::air_hour_runtime::air_hour_strike_allowed(world, w.id))
                && air_combat::sortie_planes(w.count, w.mission_efficiency) > 0
                && crate::air_operations::air_mission_assessment(world, host, w).blocked.is_none()
                && crate::aircraft_designs::aircraft_sorties_at(world, host, w, province) > 0
        })
        .copied()
        .collect();
    if wings.is_empty() {
        return 0;
    }
    let source = crate::aircraft_service::SortieSource::new(world, host);
    let mut ledger = world.air.air_service.aircraft_service.clone();
    for wing in &wings {
        let Some(role) = crate::aircraft_service::service_role(wing.wing_type) else { continue };
        if let Err(e) = crate::aircraft_service::transfers::prepare_aircraft_role(world, &mut ledger, owner.raw(), role, &source) {
            host.diag(&format!("state AA batch preparation refused: {e}"));
            return 0;
        }
    }
    wings.sort_by_key(|w| w.id);
    let mut changes = Vec::new();
    for w in wings {
        let flown = air_combat::sortie_planes(w.count, w.mission_efficiency);
        let mut batches =
            match crate::aircraft_service::aircraft_sortie_batches(world, host, &ledger, &source, &w, flown, w.mission_efficiency) {
                Ok(batches) => batches,
                Err(e) => {
                    host.diag(&format!("state AA model batch refused: {e}"));
                    return 0;
                }
            };
        batches.retain(|batch| crate::aircraft_designs::aircraft_batch_reaches(world, host, &w, batch.model, province));
        let mut losses = Vec::new();
        for batch in &batches {
            let expected = (fraction(w.id, &batches, batch) * batch.planes as f64).clamp(0.0, batch.planes as f64);
            let roll = aces::roll(Stream::AirDefence, world.day, w.id as u64, salt ^ batch.model.map_or(0, |m| (m as u64 + 1) << 32));
            let lost = (aoww_types::cast::f64_to_u32(expected.floor()) + u32::from(roll < expected.fract())).min(batch.planes);
            if lost > 0 {
                losses.push((batch.model, lost));
            }
        }
        let lost = losses.iter().map(|&(_, n)| n).sum::<u32>();
        if lost == 0 {
            continue;
        }
        if let Err(e) = ledger.apply_losses(owner.raw(), w.id, &losses) {
            host.diag(&format!("state AA loss refused: {e}"));
            return 0;
        }
        changes.push((w.id, lost));
    }
    let mut lost = 0u32;
    for (id, n) in changes {
        if let Some(w) = world.air.wings.iter_mut().find(|w| w.id == id) {
            w.count -= n;
            if let Some(stock) = world.pools.count_mut(Asset::from(w.wing_type), owner.index()) {
                *stock = stock.saturating_sub(aoww_types::cast::to_i32(n)).max(0);
            }
            if let Some(row) = world.war.zones.bombers.get_mut(zone as usize)
                && let Some(planes) = row.get_mut(owner.index())
            {
                *planes = planes.saturating_sub(aoww_types::cast::to_i32(air_combat::sortie_planes(n, w.mission_efficiency))).max(0);
            }
            lost = lost.saturating_add(n);
        }
    }
    world.air.air_service.aircraft_service = ledger;
    world.air.wings.retain(|w| w.count > 0);
    crate::air_wing_names::reconcile_air_wing_names(world);
    lost
}

pub fn enemy_aa_superiority_reduction(w: &World, owner: CountryId, zone: u16) -> i32 {
    aoww_types::cast::f64_to_i32(
        w.buildings
            .state_anti_air
            .iter()
            .enumerate()
            .filter(|&(s, &level)| level > 0 && w.st.state_air_zone.get(s) == Some(&zone) && w.wars.at_war(owner.raw(), state_holder(w, s)))
            .map(|(_, &level)| level as f64 * w.st.defines.air_aa_superiority_mult as f64)
            .sum::<f64>()
            .round()
            .clamp(0.0, i32::MAX as f64),
    )
}

pub fn state_air_defense(w: &mut World, b: &mut Bin) {
    let n = w.st.states.len();
    b.vec_len(&mut w.buildings.state_anti_air, n);
    b.vec_len(&mut w.buildings.state_radar, n);
    if w.buildings.state_anti_air.len() != n
        || w.buildings.state_radar.len() != n
        || w.buildings.state_anti_air.iter().any(|&l| l > air_building_source_cap(&w.st, BuildingKind::AntiAir))
        || w.buildings.state_radar.iter().any(|&l| l > air_building_source_cap(&w.st, BuildingKind::Radar))
    {
        b.fail("invalid state anti-air/radar levels");
    }
}

fn air_detection_with_hour(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    hour: Option<u64>,
    assessments: Option<&[(bool, u32)]>,
    precomputed_stations: Option<&[((f64, f64), f64)]>,
) -> AirDetection {
    if world.alive.get(owner.index()) != Some(&true) || zone as usize >= world.st.num_air_zones {
        return AirDetection::default();
    }
    let d = &world.st.defines;
    let friendly = |holder: u16| {
        world.alive.get(holder as usize) == Some(&true)
            && !world.wars.at_war(owner.raw(), holder)
            && (holder == owner.raw() || host.is_ally(world, owner, CountryId(holder)))
    };
    let owned_stations;
    let stations = match precomputed_stations {
        Some(s) => s,
        None => {
            owned_stations = radar_stations(world, host, owner);
            &owned_stations
        }
    };
    let has_radar = !stations.is_empty();
    let (mut total, mut occupied, mut covered, mut weather, mut night) = (0u64, 0u64, 0u64, 0.0, 0.0);
    for &p in world.st.prov_air_zone.provinces(zone) {
        let area = world.st.map.pixel_count.get(p).copied().unwrap_or(0) as u64;
        if area == 0 {
            continue;
        }
        total += area;
        if friendly(world.controller.get(p).copied().unwrap_or(CountryId(NONE)).raw()) {
            occupied += area;
        }
        if has_radar && radar_covers(&world.st.map, stations, p) {
            covered += area;
        }
        weather +=
            area as f64 * d.air_weather(world.state_grid.weather.get(p).copied().unwrap_or(WeatherCondition::Clear)).detection as f64;
        night += area as f64
            * hour.map_or_else(
                || crate::air_operations::daily_night_fraction(&world.st.map, p),
                |h| if crate::air_operations::is_night(&world.st.map, p, (h % 24) as u32) { 1.0 } else { 0.0 },
            );
    }
    if total == 0 {
        return AirDetection::default();
    }
    air_detection_from_zone_totals(world, host, owner, zone, hour, assessments, total, occupied, covered, weather, night, None)
}

#[allow(clippy::too_many_arguments)]
fn air_detection_from_zone_totals(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    hour: Option<u64>,
    assessments: Option<&[(bool, u32)]>,
    total: u64,
    occupied: u64,
    covered: u64,
    weather: f64,
    night: f64,
    zone_wings: Option<&[usize]>,
) -> AirDetection {
    let d = &world.st.defines;
    let friendly = |holder: u16| {
        world.alive.get(holder as usize) == Some(&true)
            && !world.wars.at_war(owner.raw(), holder)
            && (holder == owner.raw() || host.is_ally(world, owner, CountryId(holder)))
    };
    let occupation = occupied as f64 / total as f64;
    let radar_coverage = covered as f64 / total as f64;
    let (mut planes, mut hostile, mut seen) = (0.0f64, 0u64, 0.0f64);
    let mut visit_wing = |i: usize, w: &AirWing| {
        if w.target_zone != Some(zone) {
            return;
        }
        if w.wing_type != AirWingType::Transport && friendly(w.owner) {
            let (blocked, assessment_sorties) = assessments.map_or_else(
                || {
                    let a = hour.map_or_else(
                        || crate::air_operations::air_mission_assessment(world, host, w),
                        |h| crate::air_operations::air_mission_assessment_at(world, host, w, h),
                    );
                    (a.blocked.is_some(), a.sorties)
                },
                |a| a.get(i).copied().unwrap_or((false, 0)),
            );
            if !blocked {
                let sorties = if hour.is_some() { assessment_sorties } else { air_combat::sortie_planes(w.count, w.mission_efficiency) };
                // Engine rule (docs/air.md#detection-modifiers): the wing owner's
                // interception／air superiority detection factors.
                let m = world.countries.country_mods.get(w.owner as usize).copied().unwrap_or_default();
                let mission = match w.mission {
                    AirMission::Interception => m.air_interception_detect_factor,
                    AirMission::AirSuperiority => m.air_superiority_detect_factor,
                    _ => 0.0,
                };
                let mission = if mission != 0.0 { (1.0 + mission as f64).max(0.0) } else { 1.0 };
                planes += sorties as f64
                    * mission
                    * if matches!(w.mission, AirMission::AirSuperiority | AirMission::Interception) {
                        1.0
                    } else {
                        1.0 + d.air_detect_no_search as f64
                    };
            }
        }
        if w.count > 0 && world.wars.at_war(owner.raw(), w.owner) {
            hostile += w.count as u64;
            if w.wing_type == AirWingType::StrategicBomber {
                seen +=
                    w.count as f64 * world.countries.country_mods.get(w.owner as usize).map_or(0.0, |m| m.strategic_bomb_visibility as f64);
            }
        }
    };
    if let Some(indices) = zone_wings {
        for &i in indices {
            if let Some(w) = world.air.wings.get(i) {
                visit_wing(i, w);
            }
        }
    } else {
        for (i, w) in world.air.wings.iter().enumerate() {
            visit_wing(i, w);
        }
    }
    let base = occupation * d.air_detect_occupation as f64
        + radar_coverage * d.air_detect_radar as f64
        + (planes / d.air_detect_effective_count.max(1) as f64).min(1.0) * d.air_detect_aircrafts as f64;
    // Clamp each light condition before integrating. Averaging the night
    // malus first would erase valid daytime detection for small groups.
    let night_fraction = night / total as f64;
    let (day, dark) = (base.clamp(0.0, 1.0), (base + d.air_detect_night as f64).clamp(0.0, 1.0));
    // Equal light conditions need no blend (and stay exact).
    let chance = if day == dark { day } else { day * (1.0 - night_fraction) + dark * night_fraction };
    let chance = (chance
        * (1.0 + weather / total as f64 + world.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.air_detection as f64))
            .max(0.0))
    .clamp(0.0, 1.0);
    // Engine rule: enemy strategic bombers' visibility, weighted by planes in the zone.
    let chance = if seen != 0.0 && hostile > 0 { (chance * (1.0 + seen / hostile as f64).max(0.0)).clamp(0.0, 1.0) } else { chance };
    let efficiency = (d.air_detect_efficiency_base as f64
        + radar_coverage * d.air_detect_efficiency_radar as f64
        + d.air_detect_efficiency_random as f64 * aces::roll(Stream::AirDetection, world.day, owner.raw() as u64, u64::from(zone)))
    .clamp(0.0, 1.0);
    // `chance` is rolled every hour; a combat slot lasts 2 × `HOURS_DELAY_AFTER_EACH_COMBAT`
    // hours, so the planes engaged in a slot are those of at least one detection in it.
    let window = if hour.is_some() { 1.0 } else { (2.0 * d.air_hours_delay_after_combat as f64).max(1.0) };
    let detected = if chance >= 1.0 { 1.0 } else { 1.0 - (1.0 - chance).powf(window) };
    AirDetection { occupation, radar_coverage, chance, efficiency, engaged_fraction: detected * efficiency }
}
