//! Aircraft design stats, batch reach, coverage, sorties, and mission capability.
use crate::air_training::air_wing_experience_bonus;
use crate::carrier_aircraft::{aircraft_base_location, carrier_model_capable, is_carrier_air_wing};
use crate::{AirMission, AirWing, AirWingType, CountryId, EquipmentType, NavalAirHost};
use aoww_data::aircraft_design_validation::resources_for_config;
use aoww_data::map::{AirBaseLocation, ProvKind};
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_save::Bin;
use aoww_types::res;
use aoww_world::World;
use aoww_world::world_static::Static;
use std::collections::BTreeMap;

pub use aoww_economy::equipment_designs::AircraftDesignProfile;
mod coverage;
pub(crate) use coverage::ReachCacheKey;
pub use coverage::{aircraft_wing_any_coverage, aircraft_wing_range_bound_px2, aircraft_wing_total_coverage, coverage_scan};

pub use aoww_world::shared_reads::air_base_location_static;

pub fn air_range_px(st: &Static, kind: AirWingType) -> f32 {
    let km = match kind {
        AirWingType::Fighter | AirWingType::CAS => 700.0,
        AirWingType::StrategicBomber | AirWingType::Transport => 1000.0,
        AirWingType::Scout => 1300.0,
    };
    km * st.defines.naval_range_to_ingame_distance
}

pub fn air_reaches_with(st: &Static, kind: AirWingType, base: u16, province: usize, factor: f32) -> bool {
    let Some(base) = air_base_location_static(st, base as usize) else {
        return false;
    };
    legacy_reaches(st, base, air_range_px(st, kind) * factor.max(0.0), province)
}

fn legacy_reaches(st: &Static, base: AirBaseLocation, range: f32, province: usize) -> bool {
    let map = &st.map;
    let (bx, by) = base.position;
    let Some(&(x, y)) = map.centroid.get(province) else {
        return false;
    };
    let width = map.width.max(1) as f32;
    let dx = (x - bx).abs();
    let dx = if dx < width { dx } else { dx.rem_euclid(width) };
    let dx = dx.min(width - dx);
    dx * dx + (y - by) * (y - by) <= range * range
}

/// Exact leaf inputs of the existing reach branches. Float bits preserve the
/// physical f64 path and the legacy f64-to-f32 conversion separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AircraftBatchReach {
    pub base: Option<(u32, [u32; 2])>,
    pub sea_only: bool,
    pub allowed: bool,
    pub range: Option<u64>,
    pub range_factor: u64,
    pub legacy_factor: Option<u32>,
}

/// `aircraft_coverage_fraction` from prebuilt inputs: the same batch order and sum.
pub fn coverage_fraction_with(st: &Static, wing: &AirWing, inputs: &[(AircraftBatchReach, u32)], province: usize) -> f64 {
    if wing.count == 0 {
        return 0.0;
    }
    inputs
        .iter()
        .filter(|(input, _)| input.reaches(st, wing, province))
        .map(|&(_, n)| n as f64 / wing.count as f64)
        .sum::<f64>()
        .clamp(0.0, 1.0)
}

impl AircraftBatchReach {
    pub fn reaches(&self, st: &Static, wing: &AirWing, province: usize) -> bool {
        if self.sea_only && st.map.defs.get(province).is_none_or(|p| p.kind != ProvKind::Sea) {
            return false;
        }
        let (Some((_, position)), Some(&(x, y))) = (self.base, st.map.centroid.get(province)) else {
            return false;
        };
        let (bx, by) = (f32::from_bits(position[0]), f32::from_bits(position[1]));
        let width = st.map.width.max(1) as f64;
        let dx = (x as f64 - bx as f64).abs().rem_euclid(width).min(width - (x as f64 - bx as f64).abs().rem_euclid(width));
        let distance2 = dx * dx + (y as f64 - by as f64).powi(2);
        if !self.allowed {
            return false;
        }
        if let Some(bits) = self.legacy_factor {
            return air_reaches_with(st, wing.wing_type, wing.base_state, province, f32::from_bits(bits));
        }
        self.range.is_some_and(|bits| {
            let range = f64::from_bits(bits);
            range.is_finite()
                && range >= 0.0
                && distance2 <= (range * f64::from_bits(self.range_factor) * st.defines.naval_range_to_ingame_distance as f64).powi(2)
        })
    }
}

pub fn aircraft_mission_key(mission: AirMission) -> Option<&'static str> {
    match mission {
        AirMission::AirSuperiority => Some("air_superiority"),
        AirMission::Interception => Some("interception"),
        AirMission::CloseAirSupport => Some("cas"),
        AirMission::StrategicBombing => Some("strategic_bomber"),
        AirMission::LogisticsStrike => Some("attack_logistics"),
        AirMission::PortStrike => Some("port_strike"),
        AirMission::NavalStrike => Some("naval_bomber"),
        AirMission::Recon => Some("recon"),
        AirMission::NavalPatrol => Some("naval_patrol"),
        AirMission::NavalKamikaze => Some("naval_kamikaze"),
        AirMission::NavalMineLaying => Some("naval_mines_planting"),
        AirMission::NavalMineSweeping => Some("naval_mines_sweeping"),
        AirMission::AirSupply => Some("air_supply"),
        _ => None,
    }
}

/// A new model's active loadout uses its immutable MIO snapshot. Legacy
/// models retain their stored stats rather than acquiring guessed payloads.
pub fn aircraft_model_stat(w: &World, host: &dyn NavalAirHost, id: u32, mission: AirMission, key: &str) -> Option<f64> {
    let d = host.equipment_design_any(w, id)?;
    let value = aircraft_design_profile(w, id)
        .and_then(|p| aircraft_mission_key(mission).and_then(|m| p.missions.get(m)))
        .and_then(|s| s.get(key))
        .or_else(|| d.plan.stats.get(key))?;
    Some(*value * (1.0 + d.equipment_bonus(key)).max(0.0))
}

/// Crew demand follows the allocated physical models. Unidentified planes
/// use the existing researched representative, without creating model ids.
pub fn aircraft_wing_manpower(w: &World, host: &dyn NavalAirHost, wing_id: u32) -> Result<i64, &'static str> {
    let crew = aircraft_wing_crew_batches(w, host, wing_id)?
        .into_iter()
        .try_fold(0i64, |total, (_, count, crew)| total.checked_add(count as i64 * crew as i64).ok_or("aircraft manpower overflow"))?;
    // The `air_manpower_requirement_factor` of the wing's country scales the crew it needs.
    let owner = w.air.wings.iter().find(|w| w.id == wing_id).map_or(0, |w| w.owner);
    let factor = w.countries.country_mods.get(owner as usize).map_or(0.0, |m| f64::from(m.air_manpower_requirement));
    Ok(aoww_types::cast::f64_to_i64((crew as f64 * (1.0 + factor).max(0.0)).round()))
}

pub fn aircraft_wing_mission_supported(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<bool> {
    let batches = aircraft_wing_batches(w, wing);
    if !batches.iter().any(|(id, _)| id.is_some_and(|id| aircraft_batch_supports(w, host, id, wing.mission).is_some())) {
        return None;
    }
    Some(batches.iter().any(|&(id, n)| {
        n > 0
            && id
                .and_then(|id| aircraft_batch_supports(w, host, id, wing.mission))
                .unwrap_or_else(|| crate::air_operations::air_mission_allowed(wing.wing_type, wing.mission))
    }))
}

pub use aoww_world::shared_reads::aircraft_catalog;

pub fn aircraft_kind(w: &World, airframe: &str, modules: &BTreeMap<String, String>) -> Option<EquipmentType> {
    let s = aircraft_catalog(w)?
        .semantics(
            airframe,
            modules,
            w.st.defines.aircraft_thrust_weight_agility_factor,
            w.st.defines.aircraft_single_naval_armament_category,
        )
        .ok()?;
    aircraft_type_kind(&s.types)
}

pub fn aircraft_design_profile(w: &World, id: u32) -> Option<&AircraftDesignProfile> {
    aoww_world::shared_reads::aircraft_design_profile(&w.air.air_service.aircraft_design_profiles, id)
}

fn aircraft_profile_matches(w: &World, host: &dyn NavalAirHost, owner: CountryId, d: &EquipmentDesign, p: &AircraftDesignProfile) -> bool {
    let Some(catalog) = aircraft_catalog(w) else { return false };
    let Ok(s) = catalog.semantics(&d.plan.equipment, &d.plan.modules, p.thrust_factor, p.single_naval) else { return false };
    let Ok(resources) = resources_for_config(catalog, &d.plan.equipment, &d.plan.modules) else {
        return false;
    };
    let mut expected = [0i32; res::N];
    for (name, n) in resources {
        let Some(i) = res::NAMES.iter().position(|r| *r == name) else { return false };
        let Ok(n) = i32::try_from(n) else { return false };
        if let Some(slot) = expected.get_mut(i) {
            *slot = n;
        }
    }
    d.plan.complete
        && d.plan.upgrades.is_empty()
        && d.plan.modules == s.base.fitted.into_iter().collect()
        && d.plan.stats == s.base.totals
        && d.plan.ic_cost == aoww_types::cast::f64_to_i64((s.base.production_cost_ic.unwrap_or(0.0) * 100.0).round())
        && d.plan.resources == expected
        && d.kind == aircraft_type_kind(&s.types)
        && d.kind.is_some()
        && host.equipment_design_creation_state_valid(w, owner, d)
        && p.allowed_missions == s.allowed_missions
        && p.types == s.types
        && p.missions == s.missions
}

pub fn aircraft_design_profiles_valid(world: &World, host: &dyn NavalAirHost) -> bool {
    world.air.air_service.aircraft_design_profiles.windows(2).all(|w| matches!(w, [a, b] if a.design < b.design))
        && world.air.air_service.aircraft_design_profiles.iter().all(|p| {
            if p.design == 0
                || p.design >= world.equipment.next_design_id
                || p.xp_paid < 0
                || !p.thrust_factor.is_finite()
                || p.thrust_factor < 0.0
                || p.parent >= p.design
                || p.allowed_missions.windows(2).any(|m| matches!(m, [a, b] if a >= b))
                || p.missions.values().any(|s| s.values().any(|v| !v.is_finite()))
            {
                return false;
            }
            let Some((owner, d)) = world
                .equipment
                .equipment_designs
                .iter()
                .enumerate()
                .find_map(|(c, ds)| ds.iter().find(|d| d.id == p.design).map(|d| (aoww_types::cast::to_u16(c), d)))
            else {
                return false;
            };
            if p.parent != 0 && host.equipment_design_any(world, p.parent).is_none_or(|parent| parent.plan.equipment != d.plan.equipment) {
                return false;
            }
            aircraft_profile_matches(world, host, CountryId(owner), d, p)
        })
}

pub fn state_aircraft_design_profiles(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(&mut w.air.air_service.aircraft_design_profiles);
    // The reader validates after licensing origins have also been read.
    if b.writing() && !aircraft_design_profiles_valid(w, host) {
        b.fail("invalid aircraft design mission profiles");
    }
}

pub fn aircraft_model_stat_for(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    id: u32,
    mission: AirMission,
    key: &str,
) -> Option<f64> {
    let d = host.equipment_design_any(w, id)?;
    let raw = aircraft_design_profile(w, id)
        .and_then(|p| aircraft_mission_key(mission).and_then(|m| p.missions.get(m)))
        .and_then(|stats| stats.get(key))
        .or_else(|| d.plan.stats.get(key))?;
    Some(
        *raw * (1.0 + d.mio_equipment_bonus.get(key).copied().unwrap_or(0.0) + host.equipment_design_reward_bonus(w, owner, d, key))
            .max(0.0),
    )
}

fn representative_aircraft_info(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    kind: AirWingType,
    key: &str,
) -> Option<(Option<f64>, f64)> {
    let (equipment, stats) =
        crate::aircraft_service::cached_representative_model(w, host, owner, w.research.researched.get(owner.index())?, kind)?;
    let design = crate::aircraft_service::cached_representative_design(w, &equipment);
    let raw = match key {
        "air_defence" => Some(stats.defence as f64),
        "air_agility" => Some(stats.agility as f64),
        "maximum_speed" => Some(stats.speed as f64),
        _ => design.stats.as_ref().and_then(|s| s.get(key).copied()),
    };
    let bonus = host.equipment_reward_snapshot(w, owner, &equipment, &design.categories, None, true).bonus(key);
    Some((raw, bonus))
}

/// Only instant national rewards affect anonymous, unidentifiable old planes.
pub fn anonymous_aircraft_stat(w: &World, host: &dyn NavalAirHost, owner: CountryId, kind: AirWingType, key: &str, raw: f64) -> f64 {
    let Some((_, bonus)) = representative_aircraft_info(w, host, owner, kind, key) else {
        return raw;
    };
    raw * (1.0 + bonus).max(0.0)
}

pub use aoww_world::shared_reads::aircraft_wing_batches;

pub fn aircraft_wing_crew_batches(
    world: &World,
    host: &dyn NavalAirHost,
    wing_id: u32,
) -> Result<Vec<(Option<u32>, u32, u32)>, &'static str> {
    let wing = world.air.wings.iter().find(|w| w.id == wing_id).ok_or("air wing does not exist")?;
    let batches = aircraft_wing_batches(world, wing);
    if batches.iter().map(|(_, n)| *n as u64).sum::<u64>() != wing.count as u64 {
        return Err("air wing physical batches disagree with deployed count");
    }
    let mut result = Vec::new();
    for (model, count) in batches {
        let crew = aircraft_batch_property(world, host, wing, model, "manpower").ok_or("aircraft manpower is unknown")?;
        if !crew.is_finite() || crew < 0.0 || crew.fract() != 0.0 || crew > u32::MAX as f64 {
            return Err("aircraft manpower is not a finite nonnegative integer");
        }
        result.push((model, count, aoww_types::cast::f64_to_u32(crew)));
    }
    result.sort_by_key(|batch| batch.0);
    Ok(result)
}

/// Physical model stats for grounded/raid aircraft; anonymous batches keep
/// the existing researched representative rather than acquiring model ids.
pub fn aircraft_batch_property(w: &World, host: &dyn NavalAirHost, wing: &AirWing, model: Option<u32>, key: &str) -> Option<f64> {
    if let Some(id) = model {
        let d = host.equipment_design_any(w, id)?;
        let value = host.equipment_model_stat(w, CountryId(wing.owner), d, key)?;
        return Some(if key == "fuel_consumption" {
            value * (1.0 + aircraft_batch_equipment_modifier(w, host, wing, model, "fuel_consumption_factor")).max(0.0)
        } else {
            value
        });
    }
    let (raw, bonus) = representative_aircraft_info(w, host, CountryId(wing.owner), wing.wing_type, key)?;
    let value = raw? * (1.0 + bonus).max(0.0);
    Some(if key == "fuel_consumption" {
        value * (1.0 + aircraft_batch_equipment_modifier(w, host, wing, model, "fuel_consumption_factor")).max(0.0)
    } else {
        value
    })
}

/// Additive modifiers have a zero baseline. Missing raw stat keys cannot
/// erase a real frozen MIO or current-holder instant reward modifier.
pub fn aircraft_batch_equipment_modifier(w: &World, host: &dyn NavalAirHost, wing: &AirWing, model: Option<u32>, key: &str) -> f64 {
    let value = if let Some(id) = model {
        host.equipment_design_any(w, id).map_or(0.0, |d| {
            d.plan.stats.get(key).copied().unwrap_or(0.0)
                + d.mio_equipment_bonus.get(key).copied().unwrap_or(0.0)
                + host.equipment_design_reward_bonus(w, CountryId(wing.owner), d, key)
        })
    } else {
        representative_aircraft_info(w, host, CountryId(wing.owner), wing.wing_type, key).map_or(0.0, |(_, bonus)| bonus)
    };
    if value.is_finite() { value } else { 0.0 }
}

/// Positive coverage proves the sole batch has a legal target. Preserve
/// the original multiply/divide order even for a single model.
pub(crate) fn covered_night_penalty(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    cache: &mut crate::air_operations::AirMissionBatchCache,
) -> f64 {
    if let [(model, n)] = aircraft_wing_batches(w, wing).as_slice()
        && *n > 0
    {
        let value = *cache
            .model(wing, *model)
            .night
            .get_or_insert_with(|| aircraft_batch_equipment_modifier(w, host, wing, *model, "night_penalty"));
        return f64::from(*n) * value / f64::from(*n);
    }
    aircraft_wing_equipment_modifier(w, host, wing, "night_penalty")
}

pub fn aircraft_wing_equipment_modifier(w: &World, host: &dyn NavalAirHost, wing: &AirWing, key: &str) -> f64 {
    let mut total = 0.0;
    let mut planes = 0u64;
    for (model, count) in aircraft_wing_batches(w, wing) {
        if count == 0 || !aircraft_batch_has_target(w, host, wing, model) {
            continue;
        }
        total += count as f64 * aircraft_batch_equipment_modifier(w, host, wing, model, key);
        planes += count as u64;
    }
    if planes > 0 { total / planes as f64 } else { 0.0 }
}

/// One batch's native superiority power: the assembled stat of the actual
/// model scaled by MIO and reward bonuses, or the researched representative
/// scaled by instant national rewards for anonymous stock — never a named team. The
/// installed airframes carry the power itself (small fighters 1, quad
/// engines 0), so a missing value keeps the fighter baseline 1.0 instead of
/// the zero baseline; the executable's per-type table is not in the data.
pub fn aircraft_batch_superiority_power(w: &World, host: &dyn NavalAirHost, wing: &AirWing, model: Option<u32>) -> f64 {
    const BASELINE: f64 = 1.0;
    let (base, extra) = match model {
        Some(id) => match host.equipment_design_any(w, id) {
            Some(d) => (
                d.plan.stats.get("air_superiority").copied(),
                d.mio_equipment_bonus.get("air_superiority").copied().unwrap_or(0.0)
                    + host.equipment_design_reward_bonus(w, CountryId(wing.owner), d, "air_superiority"),
            ),
            None => return BASELINE,
        },
        None => match representative_aircraft_info(w, host, CountryId(wing.owner), wing.wing_type, "air_superiority") {
            Some((raw, bonus)) => (raw, bonus),
            None => return BASELINE,
        },
    };
    base.unwrap_or(BASELINE).max(0.0) * (1.0 + extra).max(0.0)
}

/// The count-weighted superiority power of a wing's reachable batches, so a
/// wing of mixed models contributes each model's own power. An empty set
/// keeps the 1.0 baseline.
pub fn air_wing_superiority_power(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> f64 {
    let mut total = 0.0;
    let mut planes = 0u64;
    for (model, count) in aircraft_wing_batches(w, wing) {
        if count == 0 || !aircraft_batch_has_target(w, host, wing, model) {
            continue;
        }
        total += count as f64 * aircraft_batch_superiority_power(w, host, wing, model);
        planes += count as u64;
    }
    if planes > 0 { (total / planes as f64).max(0.0) } else { 1.0 }
}

fn aircraft_batch_supports(w: &World, host: &dyn NavalAirHost, id: u32, mission: AirMission) -> Option<bool> {
    if mission == AirMission::NavalKamikaze {
        return host.equipment_design_any(w, id).map(|d| matches!(d.kind, Some(EquipmentType::Fighter | EquipmentType::Cas)));
    }
    if mission == AirMission::Training && host.equipment_design_any(w, id).is_some_and(|d| d.kind == Some(EquipmentType::Scout)) {
        return Some(false);
    }
    if aircraft_design_profile(w, id).is_none() && (mission == AirMission::NavalPatrol || carrier_model_capable(w, host, id)) {
        let design = host.equipment_design_any(w, id)?;
        let catalog = aircraft_catalog(w)?;
        if !catalog.airframes.contains_key(&design.plan.equipment) {
            return None;
        }
        let key = if mission == AirMission::Training { Some("training") } else { aircraft_mission_key(mission) };
        return Some(key.is_some_and(|key| {
            catalog
                .mission_capabilities(&design.plan.equipment, &design.plan.modules)
                .is_ok_and(|missions| missions.iter().any(|m| m == key))
        }));
    }
    let p = aircraft_design_profile(w, id)?;
    if mission == AirMission::Training {
        return Some(p.allowed_missions.iter().any(|m| m == "training"));
    }
    Some(aircraft_mission_key(mission).is_some_and(|key| p.allowed_missions.iter().any(|m| m == key)))
}

pub fn aircraft_batch_mission_supported(w: &World, host: &dyn NavalAirHost, wing: &AirWing, id: Option<u32>) -> bool {
    id.and_then(|id| aircraft_batch_supports(w, host, id, wing.mission))
        .unwrap_or_else(|| crate::air_operations::air_mission_allowed(wing.wing_type, wing.mission))
}

/// Reach fraction of actual physical batches. A short-range model cannot
/// borrow the range of another model in the same wing.
pub fn aircraft_coverage_fraction(w: &World, host: &dyn NavalAirHost, wing: &AirWing, province: usize) -> f64 {
    with_aircraft_coverage_inputs(w, host, wing, |inputs| coverage_fraction_with(&w.st, wing, inputs, province))
}

/// Per-wing reach inputs of every nonempty batch, in batch order. They do not
/// depend on the province, so zone scans build them once per wing.
pub fn aircraft_coverage_inputs(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Vec<(AircraftBatchReach, u32)> {
    let mut out = Vec::new();
    fill_aircraft_coverage_inputs(w, host, wing, &mut out);
    out
}

/// Populate `out` with per-wing reach inputs of every nonempty batch, in batch order,
/// reusing `out`'s allocation.
pub fn fill_aircraft_coverage_inputs(w: &World, host: &dyn NavalAirHost, wing: &AirWing, out: &mut Vec<(AircraftBatchReach, u32)>) {
    out.clear();
    if wing.count == 0 {
        return;
    }
    if let Some(a) = w.air.air_service.aircraft_service.wing_assignment(wing.id) {
        for (&id, &n) in &a.named {
            if n > 0 {
                out.push((aircraft_batch_reach_input(w, host, wing, Some(id)), n));
            }
        }
        if a.anonymous > 0 {
            out.push((aircraft_batch_reach_input(w, host, wing, None), a.anonymous));
        }
    } else {
        out.push((aircraft_batch_reach_input(w, host, wing, None), wing.count));
    }
}

/// Stack-fast path for per-wing reach inputs (avoids heap `Vec` for up to 4 batches).
pub fn with_aircraft_coverage_inputs<R>(
    w: &World,
    host: &dyn NavalAirHost,
    wing: &AirWing,
    f: impl FnOnce(&[(AircraftBatchReach, u32)]) -> R,
) -> R {
    if wing.count == 0 {
        return f(&[]);
    }
    let Some(a) = w.air.air_service.aircraft_service.wing_assignment(wing.id) else {
        let single = [(aircraft_batch_reach_input(w, host, wing, None), wing.count)];
        return f(&single);
    };
    let max_len = a.named.len() + usize::from(a.anonymous > 0);
    if max_len <= 4 {
        let mut buf = [(AircraftBatchReach::default(), 0u32); 4];
        let mut len = 0;
        for (&id, &n) in &a.named {
            if n > 0
                && let Some(slot) = buf.get_mut(len)
            {
                *slot = (aircraft_batch_reach_input(w, host, wing, Some(id)), n);
                len += 1;
            }
        }
        if a.anonymous > 0
            && let Some(slot) = buf.get_mut(len)
        {
            *slot = (aircraft_batch_reach_input(w, host, wing, None), a.anonymous);
            len += 1;
        }
        return f(buf.get(..len).unwrap_or(&[]));
    }
    let mut out = Vec::with_capacity(max_len);
    fill_aircraft_coverage_inputs(w, host, wing, &mut out);
    f(&out)
}

pub fn aircraft_batch_reaches(w: &World, host: &dyn NavalAirHost, wing: &AirWing, id: Option<u32>, province: usize) -> bool {
    if wing.mission == AirMission::NavalPatrol && w.st.map.defs.get(province).is_none_or(|p| p.kind != ProvKind::Sea) {
        return false;
    }
    if w.st.map.centroid.get(province).is_none() {
        return false;
    }
    aircraft_batch_reach_input(w, host, wing, id).reaches(&w.st, wing, province)
}

pub fn aircraft_batch_reach_input(w: &World, host: &dyn NavalAirHost, wing: &AirWing, id: Option<u32>) -> AircraftBatchReach {
    let range_factor = (1.0 + w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_range_factor) as f64).max(0.0);
    let mut input = AircraftBatchReach {
        base: aircraft_base_location(w, host, wing).map(|b| (b.province, [b.position.0.to_bits(), b.position.1.to_bits()])),
        sea_only: wing.mission == AirMission::NavalPatrol,
        allowed: false,
        range: None,
        range_factor: range_factor.to_bits(),
        legacy_factor: None,
    };
    if input.base.is_none() {
        return input;
    }
    match id {
        Some(id) => {
            input.allowed = wing.mission == AirMission::None || aircraft_batch_mission_supported(w, host, wing, Some(id));
            input.range = aircraft_model_stat_for(w, host, CountryId(wing.owner), id, wing.mission, "air_range").map(f64::to_bits);
            if input.range.is_none() {
                input.allowed &= !is_carrier_air_wing(w, wing.id)
                    && !matches!(wing.wing_type, AirWingType::Scout | AirWingType::Transport)
                    && aircraft_design_profile(w, id).is_none();
                input.legacy_factor = Some(aoww_types::cast::f64_to_f32(range_factor).to_bits());
            }
        }
        None => {
            input.allowed = wing.mission == AirMission::None || crate::air_operations::air_mission_allowed(wing.wing_type, wing.mission);
            if matches!(wing.wing_type, AirWingType::Scout | AirWingType::Transport) {
                input.range = aircraft_batch_property(w, host, wing, None, "air_range")
                    .or_else(|| (wing.wing_type == AirWingType::Transport && w.st.equipment.is_empty()).then_some(1000.0))
                    .map(f64::to_bits);
            } else {
                let reward_factor = anonymous_aircraft_stat(w, host, CountryId(wing.owner), wing.wing_type, "air_range", 1.0);
                input.legacy_factor = Some(aoww_types::cast::f64_to_f32(range_factor * reward_factor).to_bits());
            }
        }
    }
    input
}

pub fn aircraft_batch_has_target(w: &World, host: &dyn NavalAirHost, wing: &AirWing, id: Option<u32>) -> bool {
    if wing.mission == AirMission::Training {
        return aircraft_batch_mission_supported(w, host, wing, id);
    }
    if !aircraft_batch_mission_supported(w, host, wing, id) {
        return false;
    }
    let input = aircraft_batch_reach_input(w, host, wing, id);
    wing.target_zone.is_some_and(|zone| w.st.prov_air_zone.provinces(zone).iter().any(|&p| input.reaches(&w.st, wing, p)))
}

/// Assessment already includes the fraction of physical planes with a
/// legal reachable mission. Local consumers must not apply that fraction
/// again after excluding other batches.
fn aircraft_mission_physical_total(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> u64 {
    aircraft_wing_batches(w, wing).into_iter().filter(|&(id, _)| aircraft_batch_has_target(w, host, wing, id)).map(|(_, n)| n as u64).sum()
}

pub fn aircraft_batch_sortie_planes(w: &World, host: &dyn NavalAirHost, wing: &AirWing, count: u32) -> u32 {
    let eligible = aircraft_wing_mission_supported(w, host, wing).map(|_| aircraft_mission_physical_total(w, host, wing));
    aoww_air_combat::aircraft_batch_sortie_planes(wing.count, wing.mission_efficiency, count, eligible)
}

pub fn aircraft_sorties_at(w: &World, host: &dyn NavalAirHost, wing: &AirWing, province: usize) -> u32 {
    let count = aoww_types::cast::to_u32(
        aircraft_wing_batches(w, wing)
            .into_iter()
            .filter(|&(id, _)| aircraft_batch_reaches(w, host, wing, id, province))
            .map(|(_, n)| n as u64)
            .sum::<u64>()
            .min(wing.count as u64),
    );
    aircraft_batch_sortie_planes(w, host, wing, count)
}

pub fn aircraft_sortie_stat_factor(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> f64 {
    let eligible = aircraft_wing_mission_supported(w, host, wing).map(|_| aircraft_mission_physical_total(w, host, wing));
    aoww_air_combat::aircraft_sortie_stat_factor(wing.count, wing.mission_efficiency, eligible)
}

/// Bombing/logistics payload from each reachable physical batch. A known
/// model without this attack cannot borrow the anonymous attack proxy.
pub fn aircraft_batch_payload(w: &World, host: &dyn NavalAirHost, wing: &AirWing, id: Option<u32>, key: &str) -> f64 {
    let stat = match id {
        Some(id) => aircraft_model_stat_for(w, host, CountryId(wing.owner), id, wing.mission, key).unwrap_or(0.0),
        None if representative_aircraft_info(w, host, CountryId(wing.owner), wing.wing_type, key).is_some() => {
            aircraft_batch_property(w, host, wing, None, key).unwrap_or(0.0)
        }
        None if w.st.equipment.is_empty() => 1.0,
        None => 0.0,
    };
    aoww_air_combat::aircraft_payload_stat(stat, key == "air_bombing", w.st.defines.air_wing_max_stats_bombing)
}

pub fn aircraft_completed_strike_stat_at(w: &World, host: &dyn NavalAirHost, wing: &AirWing, province: usize, key: &str) -> f64 {
    let total = aircraft_wing_batches(w, wing)
        .into_iter()
        .filter(|&(id, n)| n > 0 && aircraft_batch_reaches(w, host, wing, id, province))
        .map(|(id, n)| {
            n as f64
                * aircraft_batch_payload(w, host, wing, id, key)
                * crate::air_hour_runtime::air_batch_mission_completion(w, wing.id, id)
        })
        .sum::<f64>();
    total * aircraft_sortie_stat_factor(w, host, wing)
}

pub fn aircraft_cas_night_effect(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> f64 {
    let penalty = w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_night_penalty)
        + air_wing_experience_bonus(w, host, wing.id).night_penalty
        + aoww_types::cast::f64_to_f32(aircraft_wing_equipment_modifier(w, host, wing, "night_penalty"));
    (1.0 - (1.0 - w.st.defines.air_cas_night_factor as f64) * (1.0 + penalty as f64).max(0.0)).clamp(0.0, 1.0)
}

pub fn aircraft_type_kind(types: &[String]) -> Option<EquipmentType> {
    if types.iter().any(|t| t == "scout_plane") {
        return Some(EquipmentType::Scout);
    }
    types.iter().find_map(|t| match t.as_str() {
        "fighter" | "interceptor" | "heavy_fighter" => Some(EquipmentType::Fighter),
        // Tactical bombers fly ground attack: the engine has one ground-support kind.
        "cas" | "tactical_bomber" | "naval_bomber" | "suicide" => Some(EquipmentType::Cas),
        "strategic_bomber" | "strat_bomber" => Some(EquipmentType::Bomber),
        "air_transport" => Some(EquipmentType::Transport),
        _ => None,
    })
}

/// Whether a saved design that the equipment data cannot resolve is an aircraft model of the
/// catalog, exactly as it would be committed today: same fitted modules, cost, resources and
/// statistics.
pub fn catalog_design_valid(w: &World, host: &dyn NavalAirHost, owner: CountryId, d: &EquipmentDesign) -> bool {
    aircraft_design_profile(w, d.id).is_some_and(|profile| aircraft_profile_matches(w, host, owner, d, profile))
}
