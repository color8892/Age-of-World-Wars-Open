//! Physical model batches under the existing deployed + reserve aircraft totals.
use crate::aces::ace_accident_outcomes;
use crate::air_training::{air_wing_experience_bonus, province_weight};
use crate::air_wing_names::reconcile_air_wing_names;
use crate::aircraft_designs::{
    AircraftBatchReach, ReachCacheKey, aircraft_batch_has_target, aircraft_batch_mission_supported, aircraft_model_stat,
    aircraft_model_stat_for, aircraft_wing_crew_batches, aircraft_wing_mission_supported, anonymous_aircraft_stat, coverage_scan,
    with_aircraft_coverage_inputs,
};
use crate::carrier_aircraft::{aircraft_base_key, is_carrier_air_wing};
use crate::{AirMission, AirWing, AirWingType, CountryId, EquipmentType, NavalAirHost, air_combat};
use aoww_air_combat::{AirStats, GroupRole};
use aoww_air_service::{
    AircraftServiceLedger, ModelIssue, ModelSpec, ServiceModelSource, ServicePropertyEntry, ServiceRole, ServiceStats, SortieBatch,
    SortieError, usable_stat,
};
use aoww_data::tech::TechData;
use aoww_types::rng::Stream;
use aoww_world::World;
use aoww_world::equipment::EquipmentData;
use aoww_world::ledger::Asset;
use aoww_world::world_static::Static;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use self::transfers::{prepare_aircraft_roles, synchronize_aircraft_service_with};

pub fn service_role(kind: AirWingType) -> Option<ServiceRole> {
    match kind {
        AirWingType::Fighter => Some(ServiceRole::Fighter),
        AirWingType::CAS => Some(ServiceRole::Cas),
        AirWingType::StrategicBomber => Some(ServiceRole::Bomber),
        AirWingType::Scout => Some(ServiceRole::Scout),
        AirWingType::Transport => Some(ServiceRole::Transport),
    }
}

pub fn equipment_role(kind: EquipmentType) -> Option<ServiceRole> {
    match kind {
        EquipmentType::Fighter => Some(ServiceRole::Fighter),
        EquipmentType::Cas => Some(ServiceRole::Cas),
        EquipmentType::Bomber => Some(ServiceRole::Bomber),
        EquipmentType::Scout => Some(ServiceRole::Scout),
        EquipmentType::Transport => Some(ServiceRole::Transport),
        _ => None,
    }
}

pub struct ModelSource {
    pub models: BTreeMap<u32, Result<ModelSpec, ModelIssue>>,
    pub totals: Vec<[i64; 5]>,
    pub anonymous: Vec<[ServiceStats; 5]>,
}

pub const SERVICE_SOURCE_ROLES: [AirWingType; 5] =
    [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber, AirWingType::Scout, AirWingType::Transport];
pub type RepresentativeRow = [Option<(String, AirStats)>; 5];

/// Supplies each country's representative model row while a source is built.
/// Production uses [`RepresentativeCache`]; tests can pass an uncached reference.
pub trait RepresentativeRows {
    fn with_row<R>(
        &mut self,
        w: &World,
        host: &dyn NavalAirHost,
        country: usize,
        research: &[bool],
        f: impl FnOnce(&RepresentativeRow) -> R,
    ) -> R;
}

const REPRESENTATIVE_CACHE_MAX_ROWS: usize = 4096;

/// The catalog side of one representative equipment for the hourly anonymous
/// consumers (fuel and other batch stats, reward categories, superiority).
/// Both fields read only the equipment catalog and the equipment name.
pub struct RepresentativeDesign {
    /// Stats of `resolve_design(equipment, None, {}, {})`; `None` when it fails.
    pub stats: Option<BTreeMap<String, f64>>,
    /// `equipment_types(equipment)` in its (sorted) iteration order.
    pub categories: Vec<String>,
}

/// Rows keyed by a country's full research vector, kept per thread across calls.
/// The `Weak` handles keep the catalog allocations from being reused, so a new
/// catalog (including an `Arc::make_mut` copy) always has a new address and resets the cache.
#[derive(Default)]
pub struct RepresentativeCache {
    equipment: std::sync::Weak<EquipmentData>,
    tech: std::sync::Weak<TechData>,
    by_country: Vec<Option<usize>>,
    rows_vec: Vec<(Vec<bool>, RepresentativeRow)>,
    rows_map: std::collections::HashMap<Vec<bool>, usize>,
    /// Default designs by equipment name under the same pinned equipment catalog.
    designs: BTreeMap<String, Rc<RepresentativeDesign>>,
}

impl RepresentativeCache {
    pub fn ensure_world(&mut self, st: &Static) {
        if !std::ptr::eq(self.equipment.as_ptr(), Arc::as_ptr(&st.equipment))
            || !std::ptr::eq(self.tech.as_ptr(), Arc::as_ptr(&st.tech))
            || self.by_country.len() != st.n_countries
        {
            self.equipment = Arc::downgrade(&st.equipment);
            self.tech = Arc::downgrade(&st.tech);
            self.by_country.clear();
            self.by_country.resize(st.n_countries, None);
            self.rows_vec.clear();
            self.rows_map.clear();
            self.designs.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.rows_vec.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows_vec.is_empty()
    }
}

impl RepresentativeRows for RepresentativeCache {
    fn with_row<R>(
        &mut self,
        w: &World,
        host: &dyn NavalAirHost,
        c: usize,
        research: &[bool],
        f: impl FnOnce(&RepresentativeRow) -> R,
    ) -> R {
        const EMPTY_ROW: RepresentativeRow = [None, None, None, None, None];
        let idx = if let Some(idx) = self.by_country.get(c).copied().flatten()
            && self.rows_vec.get(idx).is_some_and(|r| r.0.as_slice() == research)
        {
            idx
        } else if let Some(&idx) = self.rows_map.get(research) {
            if let Some(slot) = self.by_country.get_mut(c) {
                *slot = Some(idx);
            }
            idx
        } else {
            if self.rows_vec.len() >= REPRESENTATIVE_CACHE_MAX_ROWS {
                self.rows_vec.clear();
                self.rows_map.clear();
                self.by_country.fill(None);
            }
            let row = SERVICE_SOURCE_ROLES.map(|r| source_representative(w, host, research, r));
            let idx = self.rows_vec.len();
            self.rows_vec.push((research.to_vec(), row));
            self.rows_map.insert(research.to_vec(), idx);
            if let Some(slot) = self.by_country.get_mut(c) {
                *slot = Some(idx);
            }
            idx
        };
        f(self.rows_vec.get(idx).map_or(&EMPTY_ROW, |(_, row)| row))
    }
}

thread_local! {
    /// Uncached representative evaluations on this thread (tests read and reset it).
    pub static SOURCE_EVALUATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Uncached representative design evaluations on this thread (tests read and reset it).
    pub static DESIGN_EVALUATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static REPRESENTATIVE_CACHE: std::cell::RefCell<RepresentativeCache> =
        std::cell::RefCell::new(RepresentativeCache::default());
}

pub fn role_index(r: ServiceRole) -> usize {
    match r {
        ServiceRole::Fighter => 0,
        ServiceRole::Cas => 1,
        ServiceRole::Bomber => 2,
        ServiceRole::Scout => 3,
        ServiceRole::Transport => 4,
    }
}

impl ServiceModelSource for ModelSource {
    fn resolve_model(&self, id: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        self.models.get(&id).cloned().transpose()
    }
    fn role_total(&self, c: u16, r: ServiceRole) -> Option<i64> {
        self.totals.get(usize::from(c)).and_then(|t| t.get(role_index(r)).copied())
    }
    fn anonymous_stats(&self, c: u16, r: ServiceRole) -> Option<ServiceStats> {
        self.anonymous.get(usize::from(c)).and_then(|t| t.get(role_index(r)).copied())
    }
}

/// Commit candidate physical assignments only after exile crew has passed
/// its own nationality budget. Candidate counts are used solely to read
/// real per-model manpower; scalar wing changes remain the caller's job.
pub fn commit_aircraft_service_with_crew(
    world: &mut World,
    host: &dyn NavalAirHost,
    ledger: AircraftServiceLedger,
    return_removed: bool,
) -> Result<(), String> {
    let affected: Vec<_> = world
        .people
        .exile
        .air_wings
        .iter()
        .filter(|r| world.air.air_service.aircraft_service.wing_assignment(r.wing) != ledger.wing_assignment(r.wing))
        .map(|r| r.wing)
        .collect();
    if affected.is_empty() {
        world.air.air_service.aircraft_service = ledger;
        return Ok(());
    }
    let mut staged = world.clone();
    staged.air.air_service.aircraft_service = ledger;
    for wing in affected {
        let mut batches = if let Some(assignment) = staged.air.air_service.aircraft_service.wing_assignment(wing) {
            let count = assignment.total();
            let real = staged.air.wings.iter_mut().find(|w| w.id == wing).ok_or("exile aircraft assignment has no real wing")?;
            real.count = count;
            aircraft_wing_crew_batches(&staged, host, wing)?
        } else {
            Vec::new()
        };
        batches.sort_by_key(|b| b.0);
        host.settle_exile_air_crew_change(&mut staged, wing, &batches, return_removed)?;
    }
    world.pools.restore_manpower(staged.pools.manpower);
    world.people.set_exile_air_crews(staged.people.exile.air_wings, staged.people.exile.veteran_manpower);
    world.air.air_service.aircraft_service = staged.air.air_service.aircraft_service;
    Ok(())
}

/// Freeze actual takeoff provenance before any combat losses or refill.
/// Named domestic/captured models are excluded from anonymous donor pools.
pub fn aircraft_origin_flight(world: &World, wing: u32, batches: &[(Option<u32>, u32)]) -> (f64, Vec<(u16, f64)>) {
    let origins = world.air.air_service.aircraft_service.wing_origins(wing);
    let assignment = world.air.air_service.aircraft_service.wing_assignment(wing);
    aoww_air_service::wing_policy::origin_flight_shares(
        &origins,
        |model| assignment.and_then(|w| w.batch_of(Some(model))).unwrap_or(0),
        batches,
    )
}

pub fn award_aircraft_origin_flight(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    kind: EquipmentType,
    delta: u32,
    flown: u32,
    budget: &(f64, Vec<(u16, f64)>),
) {
    if delta == 0 || flown == 0 {
        return;
    }
    let d = &w.st.defines;
    let unit = d.air_field_experience_scale as f64 * d.air_field_experience_factor as f64 * d.lend_lease_air_experience_scale as f64;
    let fraction = delta.min(flown) as f64 / flown as f64;
    host.award_lend_lease_use(w, owner, kind, unit * budget.0 * fraction);
    for &(sender, planes) in &budget.1 {
        host.award_named_lend_lease_use(w, CountryId(sender), kind, unit * planes * fraction);
    }
}

/// Allocate the assessment's already-covered sorties only among physical
/// batches allowed to fly this mission. Old wings keep their byte-pinned
/// largest-remainder path. All snapshots and tie breaks remain ordered.
pub fn aircraft_sortie_batches(
    w: &World,
    host: &dyn NavalAirHost,
    ledger: &AircraftServiceLedger,
    src: &impl ServiceModelSource,
    wing: &AirWing,
    sorties: u32,
    efficiency: u8,
) -> Result<Vec<SortieBatch>, SortieError> {
    if aircraft_wing_mission_supported(w, host, wing).is_none() {
        return ledger.wing_sortie_batches(src, wing.owner, wing.id, sorties, efficiency);
    }
    let batches = ledger.wing_sortie_batches(src, wing.owner, wing.id, wing.count, 100)?;
    Ok(aoww_air_service::wing_policy::rebalance_filtered_sortie_batches(batches, sorties, |model| {
        aircraft_batch_has_target(w, host, wing, model)
    }))
}

pub fn aircraft_combat_group_role(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<GroupRole> {
    match aircraft_wing_mission_supported(w, host, wing) {
        None => air_combat::group_role(wing.wing_type, wing.mission),
        Some(false) => None,
        Some(true) => match wing.mission {
            AirMission::AirSuperiority => Some(GroupRole::AirSuperiority),
            AirMission::Interception => Some(GroupRole::Interception),
            AirMission::CloseAirSupport => Some(GroupRole::CloseAirSupport),
            AirMission::StrategicBombing
            | AirMission::LogisticsStrike
            | AirMission::PortStrike
            | AirMission::NavalStrike
            | AirMission::Recon
            | AirMission::NavalPatrol
            | AirMission::NavalKamikaze
            | AirMission::NavalMineLaying
            | AirMission::NavalMineSweeping => Some(GroupRole::Bomber),
            _ => None,
        },
    }
}

pub fn aircraft_active_service_stats(
    w: &World,
    host: &dyn NavalAirHost,
    model: u32,
    mission: AirMission,
) -> Result<ServiceStats, ModelIssue> {
    let required = |key: &'static str| {
        aircraft_model_stat(w, host, model, mission, key).ok_or(ModelIssue::MissingStat(key)).and_then(|v| usable_stat(key, v))
    };
    Ok(ServiceStats {
        attack: usable_stat("air_attack", aircraft_model_stat(w, host, model, mission, "air_attack").unwrap_or(0.0))?,
        defence: required("air_defence")?,
        agility: required("air_agility")?,
        speed: required("maximum_speed")?,
    })
}

pub fn aircraft_active_service_stats_for(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    model: u32,
    mission: AirMission,
) -> Result<ServiceStats, ModelIssue> {
    let required = |key: &'static str| {
        aircraft_model_stat_for(w, host, owner, model, mission, key)
            .ok_or(ModelIssue::MissingStat(key))
            .and_then(|value| usable_stat(key, value))
    };
    Ok(ServiceStats {
        attack: usable_stat("air_attack", aircraft_model_stat_for(w, host, owner, model, mission, "air_attack").unwrap_or(0.0))?,
        defence: required("air_defence")?,
        agility: required("air_agility")?,
        speed: required("maximum_speed")?,
    })
}

/// Daily accident losses in actual flying fighter/CAS/bomber batches.
// A settled flight can only cap the otherwise possible sorties. Transport
// assessments follow the separate base-assessment path and ignore this cap.
fn accident_candidate(w: &World, wing: &AirWing, independent: bool) -> bool {
    if service_role(wing.wing_type).is_none() || w.alive.get(usize::from(wing.owner)) != Some(&true) {
        return false;
    }
    if !independent || wing.wing_type == AirWingType::Transport {
        return true;
    }
    w.air
        .wing_flights
        .binary_search_by_key(&wing.id, |r| r.wing)
        .ok()
        .and_then(|i| w.air.wing_flights.get(i))
        .is_none_or(|r| r.owner != wing.owner || r.last_day != Some(w.day) || (r.mission == wing.mission && r.sorties > 0))
}

pub fn air_accidents(world: &mut World, host: &dyn NavalAirHost) {
    let independent = host.independent_modifier_reads() && !host.cache_mode_bypassed();
    if !world
        .air
        .wings
        .iter()
        .any(|w| accident_candidate(world, w, independent) && crate::air_operations::air_mission_assessment(world, host, w).sorties > 0)
    {
        return;
    }
    // Reconciliation only needs model IDs and totals. Crew changes cannot
    // change research, equipment rewards or stock. Resolve anonymous stats
    // on first sortie, retaining eager reads for auditing and scoped scripts.
    let src = if independent { service_inventory(world) } else { service_source(world, host) };
    if let Err(e) = synchronize_aircraft_service_with(world, host, &src) {
        host.diag(&format!("air accident reconciliation refused: {e}"));
        return;
    }
    let src = SortieSource::after_reconciliation(world, host, src);
    let mut ledger = world.air.air_service.aircraft_service.clone();
    let assessments = crate::air_operations::air_mission_assessment_batch_where(world, host, |w| accident_candidate(world, w, independent));
    let mut roles = BTreeSet::new();
    for (w, a) in world.air.wings.iter().zip(&assessments) {
        let (Some(role), Some(a)) = (service_role(w.wing_type), a) else {
            continue;
        };
        if a.sorties == 0 || roles.contains(&(w.owner, role)) {
            continue;
        }
        let research = world.research.researched.get(usize::from(w.owner)).map_or(&[][..], Vec::as_slice);
        let reliability_known = cached_representative_model(world, host, CountryId(w.owner), research, w.wing_type).is_some()
            || world.air.air_service.aircraft_service.wing_assignment(w.id).is_some_and(|assignment| {
                assignment.named.keys().any(|&id| {
                    host.equipment_design_any(world, id).and_then(|d| d.equipment_stat("reliability")).is_some_and(|r| r.is_finite())
                })
            });
        if reliability_known {
            roles.insert((w.owner, role));
        }
    }
    if let Err(e) = prepare_aircraft_roles(world, &mut ledger, &src, roles) {
        host.diag(&format!("air accident batch preparation refused: {e}"));
        return;
    }
    let mut changes = Vec::new();
    let mut at_base = BTreeMap::new();
    let active: Vec<_> = world
        .air
        .wings
        .iter()
        .zip(&assessments)
        .filter_map(|(wing, a)| {
            let assessment = a.as_ref().filter(|a| a.sorties > 0)?;
            *at_base.entry(aircraft_base_key(world, wing)).or_insert(0u32) += 1;
            Some((wing, assessment))
        })
        .collect();
    // Each forecast reads only its wing's allocation. The draw uses the
    // wing ID, day, hour and model. Settle losses in original wing order.
    let mut apply = |ledger: &mut AircraftServiceLedger, loss: AccidentLoss| {
        if !loss.models.is_empty()
            && let Err(e) = ledger.apply_losses(loss.owner, loss.wing, &loss.models)
        {
            host.diag(&format!("air accident loss refused: {e}"));
            return false;
        }
        if let Err(e) = ledger.apply_physical_property_losses(&loss.physical) {
            host.diag(&format!("air accident property loss refused: {e}"));
            return false;
        }
        changes.push((loss.wing, loss.lost));
        true
    };
    if aoww_types::parallel::AIRCRAFT_LOSS_WINGS.open(active.len())
        && rayon::current_num_threads() > 1
        && host.independent_modifier_reads()
        && active.windows(2).all(|p| matches!(p, [a,b] if a.0.id < b.0.id))
    {
        use rayon::prelude::*;
        let losses: Vec<_> = active
            .par_iter()
            .with_min_len(16)
            .map_init(std::collections::HashMap::new, |memo, &(wing, a)| {
                wing_accident_loss(world, host, &ledger, &src, &at_base, wing, a, memo)
            })
            .collect();
        for loss in losses.into_iter().flatten() {
            if !apply(&mut ledger, loss) {
                return;
            }
        }
    } else {
        let mut memo = std::collections::HashMap::new();
        for (wing, a) in active {
            if let Some(loss) = wing_accident_loss(world, host, &ledger, &src, &at_base, wing, a, &mut memo)
                && !apply(&mut ledger, loss)
            {
                return;
            }
        }
    }
    if let Err(e) = commit_aircraft_service_with_crew(world, host, ledger, false) {
        host.diag(&format!("air accident crew loss refused: {e}"));
        return;
    }
    for &(id, lost) in &changes {
        let Some(w) = world.air.wings.iter_mut().find(|w| w.id == id) else {
            continue;
        };
        w.count -= lost;
        let owner_idx = usize::from(w.owner);
        let total = world.pools.count_mut(Asset::from(w.wing_type), owner_idx);
        if let Some(total) = total {
            *total -= aoww_types::cast::to_i32(lost);
        }
    }
    world.air.wings.retain(|w| w.count > 0);
    reconcile_air_wing_names(world);
    ace_accident_outcomes(world, host, &changes);
}

struct AccidentLoss {
    owner: u16,
    wing: u32,
    lost: u32,
    models: Vec<(Option<u32>, u32)>,
    physical: Vec<ServicePropertyEntry>,
}

fn wing_accident_loss(
    world: &World,
    host: &dyn NavalAirHost,
    ledger: &AircraftServiceLedger,
    src: &impl ServiceModelSource,
    at_base: &BTreeMap<(u16, bool, u64), u32>,
    w: &AirWing,
    a: &crate::AirMissionAssessment,
    weather_memo: &mut std::collections::HashMap<WeatherKey, f64>,
) -> Option<AccidentLoss> {
    let d = &world.st.defines;
    let batches = aircraft_sortie_batches(world, host, ledger, src, w, a.sorties, a.efficiency).ok()?;
    let weather_accidents = air_wing_weather_accidents_memo(world, host, w, weather_memo);
    let mut losses = Vec::new();
    let mut property_losses = Vec::new();
    for batch in batches {
        if !aircraft_batch_mission_supported(world, host, w, batch.model) {
            continue;
        }
        let reliability = match batch.model {
            Some(id) => {
                host.equipment_design_any(world, id).and_then(|e| host.equipment_model_stat(world, CountryId(w.owner), e, "reliability"))
            }
            None => cached_representative_model(
                world,
                host,
                CountryId(w.owner),
                world.research.researched.get(usize::from(w.owner)).map_or(&[][..], Vec::as_slice),
                w.wing_type,
            )
            .map(|(name, _)| {
                anonymous_aircraft_stat(
                    world,
                    host,
                    CountryId(w.owner),
                    w.wing_type,
                    "reliability",
                    world.st.equipment.reliability_of(&name) as f64,
                )
            }),
        };
        let Some(reliability) = reliability.filter(|r| r.is_finite()) else { continue };
        let wings = at_base.get(&aircraft_base_key(world, w)).copied().unwrap_or(1).max(1) as f64;
        if ledger.has_wing_reliability_delta(w.id, batch.model) {
            let Ok(rows) = ledger.wing_sortie_property_batches(w.id, batch.model, batch.planes) else {
                continue;
            };
            let mut by_delta = BTreeMap::<i32, Vec<ServicePropertyEntry>>::new();
            for row in rows {
                by_delta.entry(row.reliability_delta_ppm).or_default().push(row);
            }
            for (delta, mut rows) in by_delta {
                let planes = rows.iter().map(|r| r.count).sum::<u32>();
                let reliability = (reliability + delta as f64 / 1_000_000.0).clamp(0.0, 1.0);
                let hourly = (d.air_accident_chance_base as f64
                    * 0.01
                    * d.air_accident_balance as f64
                    * d.air_accident_reliability as f64
                    * (1.0 - reliability)
                    * (1.0
                        + world.countries.country_mods.get(usize::from(w.owner)).map_or(0.0, |m| f64::from(m.air_accidents))
                        + air_wing_experience_bonus(world, host, w.id).accidents as f64
                        + weather_accidents)
                        .max(0.0)
                    * if w.mission == AirMission::Training { 1.0 + d.air_training_accidents as f64 } else { 1.0 }
                    * if is_carrier_air_wing(world, w.id) { d.carrier_accident_mult as f64 } else { 1.0 })
                .clamp(0.0, 1.0);
                let duration = if crate::air_hour_runtime::air_hour_now(world).is_some() { 1.0 } else { 24.0 };
                let expected = (duration * hourly * d.air_accident_effect as f64 * 0.5 / wings * planes as f64).clamp(0.0, planes as f64);
                let delta_bits = u64::from_le_bytes(i64::from(delta).to_le_bytes());
                let model = batch.model.map_or(0, |id| id as u64 + 1);
                let draw = crate::air_hour_runtime::air_hour_now(world).map_or_else(
                    || aoww_types::rng::unit(Stream::AirAccident, &[u64::from(world.day), w.id as u64, model, delta_bits]),
                    |h| aoww_types::rng::unit(Stream::AirAccident, &[u64::from(world.day), w.id as u64, model, delta_bits, h]),
                );
                let n = (aoww_types::cast::f64_to_u32(expected.floor()) + u32::from(draw < expected.fract())).min(planes);
                if n == 0 {
                    continue;
                }
                let mut assigned = 0;
                let mut remainders = Vec::new();
                for (i, row) in rows.iter_mut().enumerate() {
                    let product = row.count as u64 * n as u64;
                    row.count = aoww_types::cast::to_u32(product / planes as u64);
                    assigned += row.count;
                    remainders.push((product % planes as u64, row.sender, i));
                }
                remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                for &(_, _, i) in remainders.iter().take(aoww_types::cast::to_usize(n - assigned)) {
                    if let Some(row) = rows.get_mut(i) {
                        row.count += 1;
                    }
                }
                property_losses.extend(rows.into_iter().filter(|r| r.count > 0));
            }
            continue;
        }
        let hourly = (d.air_accident_chance_base as f64
            * 0.01
            * d.air_accident_balance as f64
            * d.air_accident_reliability as f64
            * (1.0 - reliability.clamp(0.0, 1.0))
            * (1.0
                + world.countries.country_mods.get(usize::from(w.owner)).map_or(0.0, |m| f64::from(m.air_accidents))
                + air_wing_experience_bonus(world, host, w.id).accidents as f64
                + weather_accidents)
                .max(0.0)
            * if w.mission == AirMission::Training { 1.0 + d.air_training_accidents as f64 } else { 1.0 }
            * if is_carrier_air_wing(world, w.id) { d.carrier_accident_mult as f64 } else { 1.0 })
        .clamp(0.0, 1.0);
        let duration = if crate::air_hour_runtime::air_hour_now(world).is_some() { 1.0 } else { 24.0 };
        let expected =
            (duration * hourly * d.air_accident_effect as f64 * 0.5 / wings * batch.planes as f64).clamp(0.0, batch.planes as f64);
        let model = batch.model.map_or(0, |id| id as u64 + 1);
        let draw = crate::air_hour_runtime::air_hour_now(world).map_or_else(
            || aoww_types::rng::unit(Stream::AirAccident, &[u64::from(world.day), w.id as u64, model]),
            |h| aoww_types::rng::unit(Stream::AirAccident, &[u64::from(world.day), w.id as u64, model, h]),
        );
        let n = (aoww_types::cast::f64_to_u32(expected.floor()) + u32::from(draw < expected.fract())).min(batch.planes);
        if n > 0 {
            losses.push((batch.model, n));
        }
    }
    let lost = losses.iter().map(|&(_, n)| n).sum::<u32>() + property_losses.iter().map(|r| r.count).sum::<u32>();
    (lost > 0).then_some(AccidentLoss { owner: w.owner, wing: w.id, lost, models: losses, physical: property_losses })
}

/// Engine rule (docs/air.md#air-weather): the `air_accidents` of the
/// weather over the part of the wing's air region it can reach, averaged
/// by area; zero without a region or reach.
pub fn air_wing_weather_accidents(world: &World, host: &dyn NavalAirHost, w: &AirWing) -> f64 {
    let Some(zone) = w.target_zone else { return 0.0 };
    with_aircraft_coverage_inputs(world, host, w, |inputs| weather_accidents_over(world, w, zone, inputs))
}

type WeatherKey = (u16, ReachCacheKey);

/// `air_wing_weather_accidents` through a memo that lives while `world` is unchanged.
fn air_wing_weather_accidents_memo(
    world: &World,
    host: &dyn NavalAirHost,
    w: &AirWing,
    memo: &mut std::collections::HashMap<WeatherKey, f64>,
) -> f64 {
    let Some(zone) = w.target_zone else { return 0.0 };
    with_aircraft_coverage_inputs(world, host, w, |inputs| {
        let key = (zone, ReachCacheKey::new(w, inputs));
        *memo.entry(key).or_insert_with(|| weather_accidents_over(world, w, zone, inputs))
    })
}

fn weather_accidents_over(world: &World, w: &AirWing, zone: u16, inputs: &[(AircraftBatchReach, u32)]) -> f64 {
    let (mut covered, mut sum) = (0.0, 0.0);
    let scan = coverage_scan(&world.st, w, inputs);
    for &p in world.st.prov_air_zone.provinces(zone) {
        let fraction = scan(p);
        if fraction <= 0.0 {
            continue;
        }
        let weight = province_weight(&world.st, p) as f64 * fraction;
        covered += weight;
        sum += weight * world.st.defines.air_weather(world.state_grid.weather.get(p).copied().unwrap_or_default()).accidents as f64;
    }
    if covered > 0.0 { sum / covered } else { 0.0 }
}

pub fn service_source(w: &World, host: &dyn NavalAirHost) -> ModelSource {
    REPRESENTATIVE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.ensure_world(&w.st);
        build_service_source_with(w, host, &mut *cache)
    })
}

/// Named models, pool totals and per-country anonymous stats. Only the
/// representative rows come from `rows`; every formula is shared.
pub fn build_service_source_with(w: &World, host: &dyn NavalAirHost, rows: &mut impl RepresentativeRows) -> ModelSource {
    let mut source = service_inventory(w);
    let mut has_instant_reward = vec![false; w.st.n_countries];
    for reward in &w.countries.equipment_rewards {
        if !reward.retired
            && reward.instant
            && let Some(slot) = has_instant_reward.get_mut(usize::from(reward.country))
        {
            *slot = true;
        }
    }
    let mut categories_cache: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    source.anonymous = (0..w.st.n_countries)
        .map(|c| {
            let research = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
            let _t = host.hot_profile_named("svc anon: row and per-role rewards");
            rows.with_row(w, host, c, research, |row| {
                country_service_stats(w, host, c, row, has_instant_reward.get(c).copied().unwrap_or(false), &mut categories_cache)
            })
        })
        .collect();
    source
}

fn named_models(w: &World) -> BTreeMap<u32, Result<ModelSpec, ModelIssue>> {
    let mut models = BTreeMap::new();
    for (c, list) in w.equipment.equipment_designs.iter().enumerate() {
        for d in list {
            let Some(role) = d.kind.and_then(equipment_role) else {
                continue;
            };
            let spec = (|| {
                let required =
                    |key: &'static str| d.equipment_stat(key).ok_or(ModelIssue::MissingStat(key)).and_then(|v| usable_stat(key, v));
                let attack = d.equipment_stat("air_attack");
                Ok(ModelSpec {
                    role,
                    creator: aoww_types::cast::to_u16(c),
                    attack_stated: attack.is_some(),
                    stats: ServiceStats {
                        attack: usable_stat("air_attack", attack.unwrap_or(0.0))?,
                        defence: required("air_defence")?,
                        agility: required("air_agility")?,
                        speed: required("maximum_speed")?,
                    },
                })
            })();
            models.insert(d.id, spec);
        }
    }
    models
}

fn pool_totals(w: &World, c: usize) -> [i64; 5] {
    [
        i64::from(w.pools.fighters.get(c).copied().unwrap_or(0)),
        i64::from(w.pools.cas.get(c).copied().unwrap_or(0)),
        i64::from(w.pools.bombers.get(c).copied().unwrap_or(0)),
        i64::from(w.pools.scouts.get(c).copied().unwrap_or(0)),
        i64::from(w.pools.transports.get(c).copied().unwrap_or(0)),
    ]
}

fn country_service_stats(
    w: &World,
    host: &dyn NavalAirHost,
    c: usize,
    row: &RepresentativeRow,
    country_has_reward: bool,
    categories_cache: &mut std::collections::HashMap<String, Vec<String>>,
) -> [ServiceStats; 5] {
    std::array::from_fn(|idx| {
        let model = row.get(idx).and_then(Option::as_ref);
        let a = model.map_or(AirStats::NEUTRAL, |(_, s)| *s);
        let rewards = if country_has_reward {
            model.map(|(equipment, _)| {
                let categories = categories_cache
                    .entry(equipment.clone())
                    .or_insert_with(|| w.st.equipment.equipment_types(equipment).into_iter().collect());
                host.anonymous_equipment_reward_stats(w, CountryId(aoww_types::cast::to_u16(c)), equipment, categories)
            })
        } else {
            None
        };
        let stat = |i: usize, raw: f64| match rewards {
            Some(bonuses) => raw * (1.0_f64 + bonuses.get(i).copied().unwrap_or(0.0)).max(0.0),
            None => raw,
        };
        ServiceStats {
            attack: aoww_types::cast::f64_to_f32(stat(0, f64::from(a.attack))),
            defence: aoww_types::cast::f64_to_f32(stat(1, f64::from(a.defence))),
            agility: aoww_types::cast::f64_to_f32(stat(2, f64::from(a.agility))),
            speed: aoww_types::cast::f64_to_f32(stat(3, f64::from(a.speed))),
        }
    })
}

// Inventory reconciliation uses model identities and stock counts only.
// Do not use this partial snapshot to evaluate sorties.
/// Inventory mutations only inspect model identity and stock totals.
/// Retain full modifier evaluation when a caller observes read side effects.
/// Use SortieSource or service_source for flight and combat statistics.
pub fn ledger_source(w: &World, host: &dyn NavalAirHost) -> ModelSource {
    if host.independent_modifier_reads() && !host.cache_mode_bypassed() { service_inventory(w) } else { service_source(w, host) }
}

fn service_inventory(w: &World) -> ModelSource {
    ModelSource { models: named_models(w), totals: (0..w.st.n_countries).map(|c| pool_totals(w, c)).collect(), anonymous: Vec::new() }
}

/// A read-only sortie query pays for named models on the first named
/// batch and for each anonymous owner on first use. Keep the world borrow
/// alive so neither its research nor its rewards can change between reads.
pub struct SortieSource<'a> {
    w: &'a World,
    host: &'a dyn NavalAirHost,
    models: OnceLock<BTreeMap<u32, Result<ModelSpec, ModelIssue>>>,
    anonymous: OnceLock<Vec<OnceLock<[ServiceStats; 5]>>>,
}

impl<'a> SortieSource<'a> {
    pub fn new(w: &'a World, host: &'a dyn NavalAirHost) -> Self {
        if !host.independent_modifier_reads() || host.cache_mode_bypassed() {
            return Self::after_reconciliation(w, host, service_source(w, host));
        }
        Self { w, host, models: OnceLock::new(), anonymous: OnceLock::new() }
    }

    fn after_reconciliation(w: &'a World, host: &'a dyn NavalAirHost, source: ModelSource) -> Self {
        let anonymous = if source.anonymous.is_empty() {
            OnceLock::new()
        } else {
            OnceLock::from(source.anonymous.into_iter().map(OnceLock::from).collect::<Vec<_>>())
        };
        Self { w, host, models: OnceLock::from(source.models), anonymous }
    }
}

impl ServiceModelSource for SortieSource<'_> {
    fn resolve_model(&self, id: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        self.models.get_or_init(|| named_models(self.w)).get(&id).cloned().transpose()
    }

    fn role_total(&self, raw: u16, r: ServiceRole) -> Option<i64> {
        let c = CountryId(raw).index();
        (c < self.w.st.n_countries).then(|| pool_totals(self.w, c)).and_then(|row| row.get(role_index(r)).copied())
    }

    fn anonymous_stats(&self, raw: u16, role: ServiceRole) -> Option<ServiceStats> {
        let owner = CountryId(raw);
        let c = owner.index();
        let w = self.w;
        let rows = self.anonymous.get_or_init(|| (0..w.st.n_countries).map(|_| OnceLock::new()).collect());
        let stats = rows.get(c)?.get_or_init(|| {
            let _timer = self.host.hot_profile_named("sortie anonymous owner");
            let reward = w.countries.equipment_rewards.iter().any(|r| r.country == owner && !r.retired && r.instant);
            let research = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
            REPRESENTATIVE_CACHE.with(|cell| {
                let mut cache = cell.borrow_mut();
                cache.ensure_world(&w.st);
                cache
                    .with_row(w, self.host, c, research, |row| country_service_stats(w, self.host, c, row, reward, &mut Default::default()))
            })
        });
        stats.get(role_index(role)).copied()
    }
}

pub fn source_representative(w: &World, host: &dyn NavalAirHost, research: &[bool], role: AirWingType) -> Option<(String, AirStats)> {
    SOURCE_EVALUATIONS.with(|n| n.set(n.get() + 1));
    let _t = host.hot_profile_named("svc anon: representative evaluation (memo miss)");
    w.st.equipment.aircraft.representative_model_shared(&w.st.tech, research, role)
}

pub fn cached_representative_model(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    research: &[bool],
    role: AirWingType,
) -> Option<(String, AirStats)> {
    let Some(slot) = SERVICE_SOURCE_ROLES.iter().position(|&r| r == role) else {
        return source_representative(w, host, research, role);
    };
    REPRESENTATIVE_CACHE.with(|cell| {
        let Ok(mut cache) = cell.try_borrow_mut() else {
            return source_representative(w, host, research, role);
        };
        cache.ensure_world(&w.st);
        if owner.index() >= cache.by_country.len() {
            return source_representative(w, host, research, role);
        }
        cache.with_row(w, host, owner.index(), research, |row| row.get(slot).cloned().flatten())
    })
}

pub fn representative_design(w: &World, equipment: &str) -> RepresentativeDesign {
    DESIGN_EVALUATIONS.with(|n| n.set(n.get() + 1));
    RepresentativeDesign {
        stats: w.st.equipment.resolve_design(equipment, None, &Default::default(), &Default::default()).ok().map(|plan| plan.stats),
        categories: w.st.equipment.equipment_types(equipment).into_iter().collect(),
    }
}

pub fn cached_representative_design(w: &World, equipment: &str) -> Rc<RepresentativeDesign> {
    REPRESENTATIVE_CACHE.with(|cell| {
        let Ok(mut cache) = cell.try_borrow_mut() else {
            return Rc::new(representative_design(w, equipment));
        };
        cache.ensure_world(&w.st);
        if let Some(design) = cache.designs.get(equipment) {
            return Rc::clone(design);
        }
        if cache.designs.len() >= REPRESENTATIVE_CACHE_MAX_ROWS {
            cache.designs.clear();
        }
        let design = Rc::new(representative_design(w, equipment));
        cache.designs.insert(equipment.to_owned(), Rc::clone(&design));
        design
    })
}

pub mod operations;
pub mod transfers;
