//! Fuel request keys, per-day caches and their helpers.
pub use aoww_world::state::unit_fuel::{
    BorrowedDesignFuelKey, CachedDivisionFuel, CachedFleetFuel, CachedFleetShip, CachedOwnerDivState, DesignFuel, NavalDesignFuelState,
    OwnedDesignFuelKey, Request, UnitFuelDayCache,
};

use super::division;
use crate::LandHost;
use crate::division_template::equipment_slot;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_logistics::lots::AssignedEquipment;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::{ShipId, ShipInstance, ShipStatus};
use aoww_types::CountryId;
use aoww_world::state::division_template::TemplateCombat;
use aoww_world::types::{Division, Fleet};
use aoww_world::{World, template_of};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub trait DesignFuelKey {
    fn as_tuple(&self) -> (Option<&str>, u16, &str, Option<&str>);
}
impl PartialEq for dyn DesignFuelKey + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_tuple() == other.as_tuple()
    }
}
impl Eq for dyn DesignFuelKey + '_ {}
impl std::hash::Hash for dyn DesignFuelKey + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_tuple().hash(state);
    }
}
impl DesignFuelKey for OwnedDesignFuelKey {
    fn as_tuple(&self) -> (Option<&str>, u16, &str, Option<&str>) {
        (self.0.as_deref(), self.1, self.2.as_str(), self.3.as_deref())
    }
}
impl<'a> std::borrow::Borrow<dyn DesignFuelKey + 'a> for OwnedDesignFuelKey {
    fn borrow(&self) -> &(dyn DesignFuelKey + 'a) {
        self
    }
}
impl DesignFuelKey for BorrowedDesignFuelKey<'_> {
    fn as_tuple(&self) -> (Option<&str>, u16, &str, Option<&str>) {
        (self.0, self.1, self.2, self.3)
    }
}

pub type FleetShips = BTreeMap<(u64, u16), Vec<(u64, usize, bool)>>;

/// Anonymous fleet categories: capitals, screens, submarines.
pub fn ship_role_class(s: &ShipInstance) -> usize {
    match s.role {
        ShipRole::Capital => 0,
        ShipRole::Submarine => 2,
        _ => 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FuelModelKey<'a> {
    Anonymous(u16, &'a str),
    Named(u16, u32),
}
// Borrowed representatives are valid only during one unchanged division-ratio invocation.
pub type FuelRepresentatives<'a> = HashMap<(u16, &'a str), &'a str>;
// Internal task granularity only; no gameplay state or save-format dependency.
// Shared read-only tables are built before the parallel part, so a bigger chunk only
// amortises the per-chunk base memo.
pub const DIVISION_FUEL_CHUNK: usize = 256;
// The chunked path starts at more than one chunk.
const _: () = assert!(aoww_types::parallel::UNIT_FUEL_CHUNKED_DIVISIONS.min() == DIVISION_FUEL_CHUNK + 1);

/// The design set the world resolves hull designs from: designs are only added (or their pending
/// flag cleared), never edited in place, so this stamp changes whenever a resolution could.
pub fn naval_design_stamp(world: &World) -> (Option<u32>, usize, usize, usize) {
    let (history_start_day, total_player, total_hist) = naval_design_counts(world);
    let total_hist_ready: usize = world.naval.historical_designs.iter().flatten().filter(|d| !d.pending).count();
    (history_start_day, total_player, total_hist, total_hist_ready)
}

/// The part of `naval_design_stamp` that does not scan every historical record.
fn naval_design_counts(world: &World) -> (Option<u32>, usize, usize) {
    let total_player: usize = world.naval.designs.iter().map(Vec::len).sum();
    let total_hist: usize = world.naval.historical_designs.iter().map(Vec::len).sum();
    (world.naval.history_start_day, total_player, total_hist)
}

/// The static data address and `naval_design_stamp`: what the shared design fuel table is valid for.
pub type NavalDesignStamp = (usize, (Option<u32>, usize, usize, usize));

/// `naval_design_stamp` for one naval pass, read once.
#[derive(Default)]
pub struct NavalDesignStampMemo {
    cached: Option<NavalDesignStamp>,
    fixed_designs: bool,
    ordered_fleets: Option<bool>,
}

impl NavalDesignStampMemo {
    /// Use only for a single fuel-ratio read pass, discarded before any
    /// callback or design change. Avoid walking every country for each hull.
    pub fn for_fuel_pass() -> Self {
        Self { fixed_designs: true, ..Self::default() }
    }

    /// Pass-local registry order is immutable just like the design table.
    /// Keep first-match semantics for alias fixtures and unordered rosters.
    pub(super) fn fleet<'a>(&mut self, w: &'a World, id: u32) -> Option<&'a Fleet> {
        let fleets = &w.naval.fleet_registry.fleets;
        if self.fixed_designs
            && fleets.len() >= 64
            && *self.ordered_fleets.get_or_insert_with(|| fleets.windows(2).all(|p| matches!(p,[a,b] if a.id <= b.id)))
        {
            return fleets.get(fleets.partition_point(|f| f.id < id)).filter(|f| f.id == id);
        }
        fleets.iter().find(|f| f.id == id)
    }

    pub fn stamp(&mut self, world: &World) -> NavalDesignStamp {
        let st = Arc::as_ptr(&world.st) as usize;
        if self.fixed_designs {
            if let Some(stamp) = self.cached
                && stamp.0 == st
            {
                return stamp;
            }
            return *self.cached.insert((st, naval_design_stamp(world)));
        }
        let (history_start_day, total_player, total_hist) = naval_design_counts(world);
        match self.cached {
            Some(stamp @ (at, (day, player, hist, _))) if (at, day, player, hist) == (st, history_start_day, total_player, total_hist) => {
                stamp
            }
            _ => *self.cached.insert((st, naval_design_stamp(world))),
        }
    }
}

pub fn populate_owner_tables_for_division<'a>(
    world: &'a World,
    host: &dyn LandHost,
    d: &Division,
    div_named_inv: Option<&AssignedEquipment>,
    seen_templates: &mut HashSet<(u16, u8)>,
    enabled_cache: &mut [Option<HashSet<&'a str>>],
    design_index: &mut Option<HashMap<u32, &'a EquipmentDesign>>,
    owner_states: &mut [CachedOwnerDivState],
) {
    let Some(state) = owner_states.get_mut(d.owner.index()) else {
        return;
    };
    if seen_templates.insert((d.owner.raw(), d.template_id))
        && let Some(template) = template_of(&world.training_state.templates, d)
    {
        for (name, _) in template.sub_units().into_iter().filter(|&(_, n)| n > 0) {
            let Some(unit) = world.st.unit_data.get(name) else {
                continue;
            };
            for (archetype, &quantity) in &unit.need {
                if quantity <= 0 || equipment_slot(archetype).is_none() {
                    continue;
                }
                if !state.representatives.contains_key(archetype.as_str())
                    && let Some(slot) = enabled_cache.get_mut(d.owner.index())
                {
                    let en = slot.get_or_insert_with(|| host.enabled_equipment(world, d.owner.index()));
                    let rep = world.st.equipment.best_enabled_model(archetype, en);
                    state.representatives.insert(archetype.clone(), rep.to_owned());
                    if !state.anon_models.contains_key(rep) {
                        state.anon_models.insert(rep.to_owned(), division::anon_model_fuel(world, host, CountryId(d.owner.raw()), rep));
                    }
                }
            }
        }
    }
    if let Some(issued) = div_named_inv {
        let designs = design_index.get_or_insert_with(|| host.equipment_design_index(world));
        for &id in issued.lots.0.keys() {
            if !state.named_models.contains_key(&id)
                && let Some(design) = designs.get(&id).copied()
            {
                let fuel = host.equipment_model_fuel_consumption(world, d.owner, design);
                state.named_models.insert(id, fuel);
            }
        }
    }
}

pub fn world_named_designs_stamp(world: &World) -> Option<(usize, u64)> {
    if world.equipment.named_inventory.divisions.is_empty() {
        return None;
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut count = 0usize;
    for d in world.equipment.equipment_designs.iter().flatten() {
        count += 1;
        d.id.hash(&mut hasher);
        d.plan.equipment.hash(&mut hasher);
        d.plan.stats.get("fuel_consumption").map(|v| v.to_bits()).hash(&mut hasher);
        d.mio_equipment_bonus.get("fuel_consumption").map(|v| v.to_bits()).hash(&mut hasher);
        d.equipment_rewards.grants.len().hash(&mut hasher);
        for (&gid, bonus) in &d.equipment_rewards.grants {
            gid.hash(&mut hasher);
            bonus.get("fuel_consumption").map(|v| v.to_bits()).hash(&mut hasher);
        }
    }
    world.air.air_service.aircraft_design_profiles.len().hash(&mut hasher);
    for p in &world.air.air_service.aircraft_design_profiles {
        p.design.hash(&mut hasher);
        p.types.hash(&mut hasher);
    }
    Some((count, hasher.finish()))
}

pub fn support_fuel_matches(cached: &[Option<u32>], current: Option<&Vec<Option<TemplateCombat>>>) -> bool {
    let cur = current.map_or(&[][..], Vec::as_slice);
    cached.len() == cur.len() && cached.iter().zip(cur).all(|(&a, b)| a == b.map(|tc| tc.support.fuel.to_bits()))
}

pub fn fleet_matches_cached(world: &World, f: &Fleet, cached: &CachedFleetFuel) -> bool {
    if cached.owner != f.owner || cached.capitals != f.capitals || cached.screens != f.screens || cached.submarines != f.submarines {
        return false;
    }
    let navy_fuel_bits = world.countries.country_mods.get(f.owner as usize).map_or(0, |m| m.navy_fuel_consumption.to_bits());
    if cached.navy_fuel_consumption_bits != navy_fuel_bits {
        return false;
    }
    let runtime_fleet = world.naval.fleets.get(&f.id).copied();
    if cached.runtime_fleet != runtime_fleet.map(|id| id.0) {
        return false;
    }
    let Some(id) = runtime_fleet else {
        return cached.ships.is_empty();
    };
    let Some(fleet) = world.naval.runtime.fleet(id) else {
        return cached.ships.is_empty();
    };
    let has_snapshots = !world.naval.equipment_snapshots.is_empty();
    let mut idx = 0usize;
    for ship in fleet
        .members
        .iter()
        .filter_map(|&sid| world.naval.runtime.ship(ShipId(sid)))
        .filter(|s| s.status != ShipStatus::Sunk && s.owner == f.owner && s.fleet == Some(id))
    {
        let Some(c) = cached.ships.get(idx) else {
            return false;
        };
        let available = ship.status == ShipStatus::Available;
        let role = aoww_types::cast::to_u8(ship_role_class(ship));
        if c.id != ship.id.0 || c.role != role || c.available != available {
            return false;
        }
        if available {
            let snap_bits = if has_snapshots {
                world.naval.equipment_snapshots.get(&ship.id.0).map(|s| s.bonus("fuel_consumption").to_bits())
            } else {
                None
            };
            if c.hull != ship.hull || c.variant != ship.variant || c.snapshot_fuel_bonus_bits != snap_bits {
                return false;
            }
        }
        idx += 1;
    }
    idx == cached.ships.len()
}

pub fn build_cached_fleet_fuel(world: &World, f: &Fleet, base: f64) -> CachedFleetFuel {
    let runtime_fleet = world.naval.fleets.get(&f.id).copied();
    let navy_fuel_consumption_bits = world.countries.country_mods.get(f.owner as usize).map_or(0, |m| m.navy_fuel_consumption.to_bits());
    let has_snapshots = !world.naval.equipment_snapshots.is_empty();
    let mut ships = Vec::new();
    if let Some(id) = runtime_fleet
        && let Some(fleet) = world.naval.runtime.fleet(id)
    {
        for ship in fleet
            .members
            .iter()
            .filter_map(|&sid| world.naval.runtime.ship(ShipId(sid)))
            .filter(|s| s.status != ShipStatus::Sunk && s.owner == f.owner && s.fleet == Some(id))
        {
            let available = ship.status == ShipStatus::Available;
            ships.push(CachedFleetShip {
                id: ship.id.0,
                role: aoww_types::cast::to_u8(ship_role_class(ship)),
                available,
                hull: if available { ship.hull.clone() } else { String::new() },
                variant: if available { ship.variant.clone() } else { None },
                snapshot_fuel_bonus_bits: if available && has_snapshots {
                    world.naval.equipment_snapshots.get(&ship.id.0).map(|s| s.bonus("fuel_consumption").to_bits())
                } else {
                    None
                },
            });
        }
    }
    CachedFleetFuel {
        owner: f.owner,
        capitals: f.capitals,
        screens: f.screens,
        submarines: f.submarines,
        runtime_fleet: runtime_fleet.map(|id| id.0),
        navy_fuel_consumption_bits,
        ships,
        base,
    }
}

/// Locks `handle` and drops entries resolved under a different static data or design set.
pub fn naval_design_fuel_lock<'a>(
    handle: &'a std::sync::Mutex<NavalDesignFuelState>,
    world: &World,
    host: &dyn LandHost,
) -> std::sync::MutexGuard<'a, NavalDesignFuelState> {
    let mut state = handle.lock().unwrap_or_else(|e| e.into_inner());
    let stamp = (Arc::as_ptr(&world.st) as usize, naval_design_stamp(world));
    validate_design_table(&mut state, world, host, stamp);
    state
}

pub fn naval_design_fuel_designs(s: &mut NavalDesignFuelState) -> &mut DesignFuel {
    &mut s.designs
}

/// Like `lock`, but `None` when the table is already in use (a nested or concurrent caller):
/// that caller then resolves designs from an empty local table, as before the shared table.
pub fn naval_design_fuel_try_lock<'a>(
    handle: &'a std::sync::Mutex<NavalDesignFuelState>,
    world: &World,
    host: &dyn LandHost,
) -> Option<std::sync::MutexGuard<'a, NavalDesignFuelState>> {
    naval_design_fuel_try_lock_with(handle, world, host, || (Arc::as_ptr(&world.st) as usize, naval_design_stamp(world)))
}

/// `naval_design_fuel_try_lock` with the world's stamp from `stamp`, read only once the lock is held.
fn naval_design_fuel_try_lock_with<'a>(
    handle: &'a std::sync::Mutex<NavalDesignFuelState>,
    world: &World,
    host: &dyn LandHost,
    stamp: impl FnOnce() -> NavalDesignStamp,
) -> Option<std::sync::MutexGuard<'a, NavalDesignFuelState>> {
    let mut state = match handle.try_lock() {
        Ok(state) => state,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    validate_design_table(&mut state, world, host, stamp());
    Some(state)
}

fn validate_design_table(state: &mut NavalDesignFuelState, world: &World, host: &dyn LandHost, stamp: NavalDesignStamp) {
    let catalog = &world.st.naval_catalog;
    if state.catalog.as_ptr() != Arc::as_ptr(catalog) || state.stamp != Some(stamp) || host.cache_mode_bypassed() {
        state.catalog = Arc::downgrade(catalog);
        state.stamp = Some(stamp);
        state.designs.0.clear();
    }
}

/// Runs `f` on the world's shared design table, or on an empty one when it is in use.
pub fn naval_design_fuel_with<R>(world: &World, host: &dyn LandHost, f: impl FnOnce(&mut DesignFuel) -> R) -> R {
    let handle = world.naval.naval_design_fuel.handle();
    match naval_design_fuel_try_lock(&handle, world, host) {
        Some(mut state) => f(naval_design_fuel_designs(&mut state)),
        None => f(&mut DesignFuel::default()),
    }
}

/// `naval_design_fuel_with`, reading the design stamp through the pass's `memo`.
pub fn naval_design_fuel_with_memo<R>(
    world: &World,
    host: &dyn LandHost,
    memo: &mut NavalDesignStampMemo,
    f: impl FnOnce(&mut DesignFuel) -> R,
) -> R {
    let handle = world.naval.naval_design_fuel.handle();
    match naval_design_fuel_try_lock_with(&handle, world, host, || memo.stamp(world)) {
        Some(mut state) => f(naval_design_fuel_designs(&mut state)),
        None => f(&mut DesignFuel::default()),
    }
}

/// Drops the cached fleet bases when the design set they were derived from has changed.
pub fn unit_fuel_ensure_naval_designs(cache: &mut UnitFuelDayCache, world: &World) {
    unit_fuel_ensure_world(cache, world);
    let naval_stamp = naval_design_stamp(world);
    if cache.naval_catalog.as_ptr() != Arc::as_ptr(&world.st.naval_catalog) || cache.naval_designs_stamp != naval_stamp {
        cache.naval_catalog = Arc::downgrade(&world.st.naval_catalog);
        cache.naval_designs_stamp = naval_stamp;
        cache.fleet_bases.clear();
    }
}

pub fn unit_fuel_ensure_world(cache: &mut UnitFuelDayCache, world: &World) {
    let st_ptr = Arc::as_ptr(&world.st) as usize;
    if cache.st_ptr != st_ptr || cache.owner_states.len() != world.st.n_countries {
        cache.st_ptr = st_ptr;
        cache.owner_states.clear();
        cache.owner_states.resize_with(world.st.n_countries, Default::default);
        cache.div_bases.clear();
        cache.ratio_bases.clear();
        cache.naval_designs_stamp = (None, 0, 0, 0);
        cache.fleet_bases.clear();
    }
}
