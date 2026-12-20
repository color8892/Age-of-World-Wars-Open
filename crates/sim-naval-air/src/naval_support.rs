//! Physical native support-ship capacities and the six declared static effects.
//! Runtime structs and conserved micro-wear helpers live in `aoww_navy::naval_support`.
use crate::{Bin, NavalAirHost};
use aoww_data::map::ProvKind;
use aoww_navy::naval_ship_catalog::{ResolvedDesign, ShipRole};
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::{CombatApplyError, FleetId, ShipId, ShipInstance, ShipStatus};
pub use aoww_navy::naval_support::NavalSupportEffects;
pub(crate) use aoww_navy::naval_support::{NavalWearExposure, SupportCrew};
use aoww_types::ids::CountryId;
use aoww_world::World;
use aoww_world::types::{NavalMission, VoyagePhase};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavalSupportFitError(pub &'static str);

/// Exact values owned by one immutable pre-batch exposure snapshot only.
#[derive(Default)]
pub struct NavalSupportSpeedMemo(BTreeMap<(u64, u32), f64>);
impl NavalSupportSpeedMemo {
    pub fn get(&mut self, ship: u64, province: u32, read: impl FnOnce() -> f64) -> f64 {
        *self.0.entry((ship, province)).or_insert_with(read)
    }
}

type FleetSpeedChecks = std::collections::HashMap<(u64, u16, u32), bool>;

struct NavalSupportFleetLookup {
    nav_by_fleet: std::collections::HashMap<u64, usize>,
    fleet_info_by_runtime: std::collections::HashMap<u64, (bool, bool)>,
    active_members_by_fleet_owner: std::collections::HashMap<(u64, u16), Vec<u64>>,
}

impl NavalSupportFleetLookup {
    fn new(world: &World, host: &dyn NavalAirHost, hour: u64) -> Self {
        let mut nav_by_fleet = std::collections::HashMap::with_capacity(world.naval.navigation_runtime.fleets.len());
        for (idx, v) in world.naval.navigation_runtime.fleets.iter().enumerate() {
            nav_by_fleet.entry(v.fleet).or_insert(idx);
        }
        let mut engine_by_id = std::collections::HashMap::with_capacity(world.naval.fleet_registry.fleets.len());
        for (idx, f) in world.naval.fleet_registry.fleets.iter().enumerate() {
            engine_by_id.entry(f.id).or_insert(idx);
        }
        let combat = host.naval_combat_fleets(world, hour);
        let mut fleet_info_by_runtime = std::collections::HashMap::with_capacity(world.naval.fleets.len());
        for (&engine, &runtime) in &world.naval.fleets {
            fleet_info_by_runtime.entry(runtime.0).or_insert_with(|| {
                if let Some(f) = engine_by_id.get(&engine).and_then(|&idx| world.naval.fleet_registry.fleets.get(idx)) {
                    let in_combat = combat.contains(&f.id);
                    let hold_blocked =
                        f.mission == NavalMission::Hold && world.naval.hold_orders.get(&f.id).is_some_and(|o| o.stay || o.port.is_none());
                    (in_combat, hold_blocked)
                } else {
                    (false, false)
                }
            });
        }
        let mut active_members_by_fleet_owner: std::collections::HashMap<(u64, u16), Vec<u64>> = std::collections::HashMap::new();
        for s in world.naval.runtime.active_ships() {
            if s.status == ShipStatus::Available
                && s.hp > 0.0
                && let Some(fleet) = s.fleet
                && !crate::naval_condition::naval_ship_in_chase(world, s.id.0)
            {
                active_members_by_fleet_owner.entry((fleet.0, s.owner)).or_default().push(s.id.0);
            }
        }
        Self { nav_by_fleet, fleet_info_by_runtime, active_members_by_fleet_owner }
    }
}

/// Batch-cached live support lookups shared across per-tick ship stats and wear passes.
pub struct NavalSupportBatchCache<'a> {
    catalog_ok: bool,
    has_chases: bool,
    chases: std::collections::HashSet<u64>,
    general_modifiers: Option<&'a Vec<(String, f32)>>,
    repair_modifiers: Option<&'a Vec<(String, f32)>>,
    service_designs: crate::naval_construction::designs::ServiceDesignCache,
    fleet_effects: std::collections::HashMap<(u64, u16), NavalSupportEffects>,
    support_class_by_id: std::collections::HashMap<&'a str, bool>,
}

impl<'a> NavalSupportBatchCache<'a> {
    pub fn new(world: &'a World) -> Self {
        // One lookup per block serves both the catalog verdict and the effects.
        let general_modifiers = world.st.intel_data.static_modifiers.get(NAVAL_SUPPORT_BLOCKS[0].0);
        let repair_modifiers = world.st.intel_data.static_modifiers.get(NAVAL_SUPPORT_BLOCKS[1].0);
        // Every provider must have a crew row. Fleets without any providers
        // still use the design cache for reliability and speed.
        let catalog_ok = !world.naval.support_runtime.crews.is_empty()
            && naval_support_blocks_complete([general_modifiers.map(Vec::as_slice), repair_modifiers.map(Vec::as_slice)]);
        let has_chases = catalog_ok && !world.naval.condition_runtime.chases.is_empty();
        let chases = if has_chases { crate::naval_condition::chase_members(world) } else { Default::default() };
        Self {
            catalog_ok,
            has_chases,
            chases,
            general_modifiers,
            repair_modifiers,
            service_designs: crate::naval_construction::designs::ServiceDesignCache::default(),
            fleet_effects: std::collections::HashMap::new(),
            support_class_by_id: std::collections::HashMap::new(),
        }
    }

    fn is_support_class(&mut self, world: &'a World, class: &str) -> bool {
        if let Some(&cached) = self.support_class_by_id.get(class) {
            return cached;
        }
        if let Some((key, row)) = world.st.naval_catalog.classes.get_key_value(class) {
            let is_support = row.is_support_ship;
            self.support_class_by_id.insert(key.as_str(), is_support);
            is_support
        } else {
            false
        }
    }

    fn ship_ready(&mut self, world: &'a World, ship: &ShipInstance, owner: CountryId) -> bool {
        ship.owner == owner
            && ship.status == ShipStatus::Available
            && ship.hp > 0.0
            && !world.naval.repair_returns.contains_key(&ship.id.0)
            && !world.naval.transfer_voyages.contains_key(&ship.id.0)
            && !world.naval.refit_voyages.contains_key(&ship.id.0)
            && (!self.has_chases || !self.chases.contains(&ship.id.0))
            && (!self.is_support_class(world, &ship.class)
                || naval_support_crew_for_ship(world, ship).map_or(0.0, |(staffed, required)| staffed as f64 / required.max(1) as f64)
                    > 0.0)
    }

    pub(crate) fn service_design(
        &mut self,
        world: &'a World,
        _host: &dyn NavalAirHost,
        ship: &ShipInstance,
    ) -> Result<&ResolvedDesign, String> {
        self.service_designs
            .get_or_insert_with(ship, || crate::naval_construction::designs::shared_service_design(world, ship))
            .map(AsRef::as_ref)
    }

    pub fn fit_reliability(&mut self, world: &'a World, host: &dyn NavalAirHost, ship: &ShipInstance) -> Result<f32, String> {
        let bonus = world.naval.equipment_snapshots.get(&ship.id.0).map(|s| s.combined_bonus());
        let base = self.service_design(world, host, ship)?;
        if let Some(bonus) = bonus {
            let mut stats = base.stats.clone();
            stats.apply_equipment_bonus(&bonus);
            Ok(stats.reliability)
        } else {
            Ok(base.stats.reliability)
        }
    }

    fn fit_support_caps(&mut self, world: &'a World, host: &dyn NavalAirHost, ship: &ShipInstance) -> Option<(f32, f32)> {
        let bonus = world.naval.equipment_snapshots.get(&ship.id.0).map(|s| s.combined_bonus());
        let base = self.service_design(world, host, ship).ok()?;
        if let Some(bonus) = bonus {
            let mut stats = base.stats.clone();
            stats.apply_equipment_bonus(&bonus);
            Some((stats.naval_general_support, stats.naval_repair_support))
        } else {
            Some((base.stats.naval_general_support, base.stats.naval_repair_support))
        }
    }

    fn compute_fleet_effects(
        &mut self,
        world: &'a World,
        host: &dyn NavalAirHost,
        fleet_id: FleetId,
        owner: CountryId,
        after: Option<&BTreeMap<u64, f32>>,
    ) -> NavalSupportEffects {
        let zero = NavalSupportEffects::default();
        let Some(fleet) = world.naval.runtime.fleet(fleet_id) else {
            return zero;
        };
        if fleet.owner != owner {
            return zero;
        }
        let Some(position) = crate::naval_navigation::naval_fleet_province(world, fleet_id) else {
            return zero;
        };
        if world.st.is_land(position as usize) && !crate::naval_repair_return::repair_port_open(world, host, owner, position) {
            return zero;
        }
        let Some(country) = world.countries.country_mods.get(owner.index()) else {
            return zero;
        };
        let state = aoww_world::state_of_province(world, position).filter(|&state| {
            world.st.is_land(position as usize)
                && world.controller.get(position as usize) == Some(&owner)
                && crate::state_holder(world, state) == owner.raw()
                && crate::nuclear_strikes::naval_base_level(world, position) > 0
        });
        let local = |key: &str| state.map_or(0.0, |s| host.geographic_state_modifier(world, s, key));
        let value = [
            country.naval_general_support_value_factor as f64 + local("naval_general_support_value_factor"),
            country.naval_repair_support_value_factor as f64 + local("naval_repair_support_value_factor"),
        ];
        let factor = [
            country.naval_general_support_factor as f64 + local("naval_general_support_factor"),
            country.naval_repair_support_factor as f64 + local("naval_repair_support_factor"),
        ];
        let mut demand = 0.0;
        let mut capacity = [0.0; 2];
        for &member in &fleet.members {
            let Some(s) = world.naval.runtime.ship(ShipId(member)) else {
                continue;
            };
            if s.fleet != Some(fleet_id) || !self.ship_ready(world, s, owner) {
                continue;
            }
            if s.role != ShipRole::Other {
                // Explicit capacity-point demand rule; effective fitted maximum HP.
                demand += s.hp_max as f64;
                continue;
            }
            if !self.is_support_class(world, &s.class) {
                continue;
            }
            let Some((general_raw, repair_raw)) = self.fit_support_caps(world, host, s) else {
                continue;
            };
            let crew_ratio =
                naval_support_crew_for_ship(world, s).map_or(0.0, |(staffed, required)| staffed as f64 / required.max(1) as f64);
            let hp = after.and_then(|m| m.get(&member).copied()).unwrap_or(s.hp).min(s.hp).max(0.0);
            let readiness = hp as f64 / s.hp_max.max(f32::EPSILON) as f64 * crew_ratio;
            for ((slot, raw), val) in capacity.iter_mut().zip([general_raw, repair_raw]).zip(value) {
                if raw.is_finite() && raw > 0.0 {
                    *slot += raw as f64 * readiness * (1.0 + val).max(0.0);
                }
            }
        }
        if demand <= 0.0 || !demand.is_finite() {
            return zero;
        }
        let ratio = capacity.map(|n| (n / demand).clamp(0.0, 1.0));
        let scaled = [ratio[0] * (1.0 + factor[0]).max(0.0), ratio[1] * (1.0 + factor[1]).max(0.0)];
        let effect = |block: Option<&Vec<(String, f32)>>, key: &str, scale: f64| {
            block.into_iter().flatten().filter(|(k, v)| k == key && v.is_finite()).map(|(_, v)| *v as f64 * scale).sum::<f64>()
        };
        NavalSupportEffects {
            general_ratio: ratio[0],
            repair_ratio: ratio[1],
            organisation: effect(self.general_modifiers, "max_organisation", scaled[0]),
            range: effect(self.general_modifiers, "navy_max_range_factor", scaled[0]),
            morale: effect(self.general_modifiers, "naval_morale_factor", scaled[0]),
            critical_effect: effect(self.repair_modifiers, "naval_critical_effect_factor", scaled[1]),
            recovery_chance: effect(self.repair_modifiers, "naval_ship_recovery_chance", scaled[1]),
            attrition: effect(self.repair_modifiers, "naval_attrition", scaled[1]),
        }
    }

    pub fn ship_effects(&mut self, world: &'a World, host: &dyn NavalAirHost, ship: &ShipInstance) -> NavalSupportEffects {
        if !self.catalog_ok
            || ship.role == ShipRole::Other
            || !self.ship_ready(world, ship, CountryId(ship.owner))
            || world.alive.get(ship.owner as usize) != Some(&true)
        {
            return NavalSupportEffects::default();
        }
        let Some(fleet_id) = ship.fleet else {
            return NavalSupportEffects::default();
        };
        if let Some(&cached) = self.fleet_effects.get(&(fleet_id.0, ship.owner)) {
            return cached;
        }
        let effects = self.compute_fleet_effects(world, host, fleet_id, CountryId(ship.owner), None);
        self.fleet_effects.insert((fleet_id.0, ship.owner), effects);
        effects
    }

    pub fn ship_id_effects_after(
        &mut self,
        world: &'a World,
        host: &dyn NavalAirHost,
        id: u64,
        after: Option<&BTreeMap<u64, f32>>,
    ) -> NavalSupportEffects {
        let Some(ship) = world.naval.runtime.ship(ShipId(id)) else {
            return NavalSupportEffects::default();
        };
        if after.is_none_or(BTreeMap::is_empty) {
            return self.ship_effects(world, host, ship);
        }
        if !self.catalog_ok
            || ship.role == ShipRole::Other
            || !self.ship_ready(world, ship, CountryId(ship.owner))
            || world.alive.get(ship.owner as usize) != Some(&true)
        {
            return NavalSupportEffects::default();
        }
        let Some(fleet_id) = ship.fleet else {
            return NavalSupportEffects::default();
        };
        self.compute_fleet_effects(world, host, fleet_id, CountryId(ship.owner), after)
    }

    /// `naval_support_org_scale` against this cache's unchanged World.
    pub fn org_scale(&mut self, world: &'a World, host: &dyn NavalAirHost, id: u64) -> f32 {
        aoww_types::cast::f64_to_f32((1.0 + self.ship_id_effects_after(world, host, id, None).organisation).max(f64::from(f32::EPSILON)))
    }

    pub fn apply_live_stats(&mut self, world: &'a World, host: &dyn NavalAirHost, ship: &ShipInstance, combat: &mut CombatShip) {
        if let Some((crew, _)) = naval_support_crew_for_ship(world, ship) {
            combat.stats.manpower = crew as f32;
        }
        combat.stats.naval_critical_effect_factor += aoww_types::cast::f64_to_f32(self.ship_effects(world, host, ship).critical_effect);
    }
}

pub fn naval_ship_has_support_actor(w: &World, id: u64) -> bool {
    let Some(ship) = w.naval.runtime.ship(ShipId(id)) else {
        return false;
    };
    let support = |id: u64| {
        w.naval.runtime.ship(ShipId(id)).is_some_and(|s| {
            s.owner == ship.owner
                && s.status != ShipStatus::Sunk
                && w.st.naval_catalog.classes.get(&s.class).is_some_and(|c| c.is_support_ship)
        })
    };
    support(id) || ship.fleet.and_then(|f| w.naval.runtime.fleet(f)).is_some_and(|f| f.members.iter().any(|&id| support(id)))
}
pub fn naval_support_crew(w: &World, id: u64) -> Option<(u32, u32)> {
    let ship = w.naval.runtime.ship(ShipId(id))?;
    naval_support_crew_for_ship(w, ship)
}
pub fn naval_ship_support_info(w: &World, host: &dyn NavalAirHost, id: u64) -> NavalSupportEffects {
    naval_support_effects_after(w, host, id, &BTreeMap::new())
}
pub fn naval_ship_support_sources(w: &World, host: &dyn NavalAirHost, id: u64) -> Vec<u64> {
    let effects = naval_ship_support_info(w, host, id);
    if effects.general_ratio == 0.0 && effects.repair_ratio == 0.0 {
        return Vec::new();
    }
    let Some(target) = w.naval.runtime.ship(ShipId(id)) else {
        return Vec::new();
    };
    let Some(fleet) = target.fleet.and_then(|f| w.naval.runtime.fleet(f)) else {
        return Vec::new();
    };
    fleet
        .members
        .iter()
        .filter_map(|&id| {
            let s = w.naval.runtime.ship(ShipId(id)).filter(|_| support_ship_ready(w, id, CountryId(target.owner)))?;
            if !w.st.naval_catalog.classes.get(&s.class).is_some_and(|c| c.is_support_ship) {
                return None;
            }
            let d = resolve_naval_support_fit(w, host, s).ok()?;
            ((effects.general_ratio > 0.0 && d.stats.naval_general_support > 0.0)
                || (effects.repair_ratio > 0.0 && d.stats.naval_repair_support > 0.0))
                .then_some(id)
        })
        .collect()
}
/// The two native static support blocks and the effect keys each must declare.
const NAVAL_SUPPORT_BLOCKS: [(&str, [&str; 3]); 2] = [
    ("naval_general_support", ["max_organisation", "navy_max_range_factor", "naval_morale_factor"]),
    ("naval_repair_support", ["naval_critical_effect_factor", "naval_ship_recovery_chance", "naval_attrition"]),
];

pub fn naval_support_catalog_refusal(w: &World) -> Option<String> {
    for (id, keys) in NAVAL_SUPPORT_BLOCKS {
        let Some(block) = w.st.intel_data.static_modifiers.get(id) else {
            return Some(format!("missing native static support source `{id}`"));
        };
        for key in keys {
            if !block.iter().any(|(k, _)| k == key) {
                return Some(format!("missing native support value `{id}.{key}`"));
            }
            if block.iter().any(|(k, v)| k == key && !v.is_finite()) {
                return Some(format!("non-finite native support value `{id}.{key}`"));
            }
        }
    }
    None
}

/// Same verdict as `naval_support_catalog_refusal(w).is_none()` for the two
/// blocks already looked up, without formatting a refusal message.
fn naval_support_blocks_complete(blocks: [Option<&[(String, f32)]>; 2]) -> bool {
    blocks.into_iter().zip(NAVAL_SUPPORT_BLOCKS).all(|(block, (_, keys))| {
        block.is_some_and(|block| {
            keys.into_iter().all(|key| {
                let mut values = block.iter().filter(|(k, _)| k == key).map(|(_, v)| v).peekable();
                values.peek().is_some() && values.all(|v| v.is_finite())
            })
        })
    })
}

/// Actual immutable fitted snapshot, exactly once. The ordinary service
/// resolver composes only the recipe; combat adapters independently add
/// this same snapshot, so never change their existing call sites here.
pub fn resolve_naval_support_fit(w: &World, _host: &dyn NavalAirHost, ship: &ShipInstance) -> Result<ResolvedDesign, String> {
    let mut fitted = crate::naval_construction::designs::resolve_naval_service_design(w, ship).map_err(|e| e.to_string())?;
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&ship.id.0) {
        fitted.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    Ok(fitted)
}

pub fn validate_naval_support_fit(_w: &World, design: &ResolvedDesign) -> Result<(), NavalSupportFitError> {
    if design.ship_kind.as_deref() == Some("support_ship") {
        let s = &design.stats;
        if !s.manpower.is_finite()
            || s.manpower <= 0.0
            || s.manpower > 1_000_000.0
            || !s.naval_general_support.is_finite()
            || !s.naval_repair_support.is_finite()
            || s.naval_general_support < 0.0
            || s.naval_repair_support < 0.0
            || (s.naval_general_support == 0.0 && s.naval_repair_support == 0.0)
        {
            return Err(NavalSupportFitError("support hull lacks a valid native fitted crew/capacity source"));
        }
    }
    Ok(())
}

/// Live assembly tail shared with the uncached and exact-input cached
/// facades. These depend on current physical sources, never a cached key.
pub fn apply_naval_support_live_stats(w: &World, host: &dyn NavalAirHost, ship: &mut CombatShip) {
    if let Some((crew, _)) = naval_support_crew(w, ship.id.0) {
        ship.stats.manpower = crew as f32;
    }
    ship.stats.naval_critical_effect_factor += aoww_types::cast::f64_to_f32(naval_ship_support_info(w, host, ship.id.0).critical_effect);
}

/// Actual integer manpower, spent once on each physical support hull.
/// State recruitment claims already include spent/dead people; never delete
/// or enlarge those claims when assigning, capturing or losing these crews.
pub fn reconcile_naval_support_crews(w: &mut World, host: &dyn NavalAirHost) {
    let mut support_ships = Vec::new();
    for s in w.naval.runtime.active_ships() {
        if w.st.naval_catalog.classes.get(&s.class).is_some_and(|c| c.is_support_ship) {
            support_ships.push(s.id);
        }
    }
    if support_ships.is_empty() {
        if !w.naval.support_runtime.wear.is_empty() || !w.naval.support_runtime.crews.is_empty() {
            prune_naval_support_wear(w);
        }
        return;
    }
    for ship_id in support_ships {
        let Some(ship) = w.naval.runtime.ship(ship_id) else {
            continue;
        };
        let ship_owner = ship.owner;
        let Ok(design) = resolve_naval_support_fit(w, host, ship) else {
            continue;
        };
        let raw = design.stats.manpower;
        if !raw.is_finite() || raw <= 0.0 || raw > 1_000_000.0 {
            continue;
        }
        let required = aoww_types::cast::f32_to_u32(raw.ceil());
        let i = match w.naval.support_runtime.crews.binary_search_by_key(&ship_id.0, |r| r.ship) {
            Ok(i) => i,
            Err(i) => {
                w.naval
                    .support_runtime
                    .crews
                    .insert(i, SupportCrew { ship: ship_id.0, owner: ship_owner, required, staffed: 0, pending_owner: None });
                i
            }
        };
        let Some(row) = w.naval.support_runtime.crews.get_mut(i) else {
            continue;
        };
        // Captured crew does not silently become the new owner's workforce.
        if row.owner != ship_owner || row.pending_owner.is_some() {
            row.owner = ship_owner;
            row.staffed = 0;
            row.pending_owner = None;
        }
        let owner_idx = usize::from(ship_owner);
        let Some(manpower) = w.pools.manpower_mut(owner_idx) else {
            continue;
        };
        if row.staffed > required {
            let refund = i64::from(row.staffed - required);
            if let Some(total) = manpower.checked_add(refund) {
                *manpower = total;
                row.staffed = required;
            } else {
                continue;
            }
        }
        row.required = required;
        let needed = required - row.staffed;
        if w.alive.get(owner_idx) == Some(&true) && *manpower >= i64::from(needed) {
            *manpower -= i64::from(needed);
            row.staffed = required;
        }
    }
    prune_naval_support_wear(w);
}

/// Ownership commits invalidate a funded cohort immediately, without
/// refunding old claims or requiring a later hour merely to save safely.
pub fn invalidate_captured_naval_support_crews(w: &mut World) {
    for row in &mut w.naval.support_runtime.crews {
        if let Some(ship) = w.naval.runtime.ship(ShipId(row.ship))
            && (row.owner != ship.owner || row.pending_owner.is_some_and(|owner| owner != ship.owner))
        {
            row.pending_owner = Some(ship.owner);
        }
    }
}

pub fn naval_support_crew_for_ship(w: &World, ship: &ShipInstance) -> Option<(u32, u32)> {
    let i = w.naval.support_runtime.crews.binary_search_by_key(&ship.id.0, |r| r.ship).ok()?;
    let c = w.naval.support_runtime.crews.get(i)?;
    Some((if c.owner == ship.owner && c.pending_owner.is_none() { c.staffed } else { 0 }, c.required))
}

pub fn naval_support_crew_ratio(w: &World, id: u64) -> f64 {
    let Some(ship) = w.naval.runtime.ship(ShipId(id)) else {
        return 0.0;
    };
    if !w.st.naval_catalog.classes.get(&ship.class).is_some_and(|c| c.is_support_ship) {
        return 1.0;
    }
    naval_support_crew(w, id).map_or(0.0, |(staffed, required)| staffed as f64 / required.max(1) as f64)
}

fn support_ship_ready(w: &World, id: u64, owner: CountryId) -> bool {
    w.naval.runtime.ship(ShipId(id)).is_some_and(|s| s.owner == owner && s.status == ShipStatus::Available && s.hp > 0.0)
        && !w.naval.repair_returns.contains_key(&id)
        && !w.naval.transfer_voyages.contains_key(&id)
        && !w.naval.refit_voyages.contains_key(&id)
        && !crate::naval_condition::naval_ship_in_chase(w, id)
        && naval_support_crew_ratio(w, id) > 0.0
}

pub fn naval_support_ship_position(w: &World, id: u64) -> Option<u32> {
    let s = w.naval.runtime.ship(ShipId(id))?;
    if let Some(v) = w.naval.repair_returns.get(&id) {
        return v.route.get(v.leg as usize).copied();
    }
    if let Some(v) = w.naval.transfer_voyages.get(&id) {
        return v.route.get(v.leg as usize).copied();
    }
    if let Some(v) = w.naval.refit_voyages.get(&id) {
        return w.naval.fleets.get(&v.fleet).and_then(|&f| crate::naval_navigation::naval_fleet_province(w, f));
    }
    s.fleet.and_then(|f| crate::naval_navigation::naval_fleet_province(w, f)).or(s.home_port)
}

fn naval_support_effects_after(w: &World, host: &dyn NavalAirHost, id: u64, after: &BTreeMap<u64, f32>) -> NavalSupportEffects {
    NavalSupportBatchCache::new(w).ship_id_effects_after(w, host, id, Some(after))
}

/// Preserve the base-unit organisation book; dynamic support never leaves
/// an out-of-range persistent value when a source is removed or captured.
pub fn naval_support_org_scale(w: &World, host: &dyn NavalAirHost, id: u64) -> f32 {
    NavalSupportBatchCache::new(w).org_scale(w, host, id)
}

/// Each listed ship's `naval_support_org_scale` against one unchanged World,
/// sharing one batch cache instead of building one per ship.
pub fn naval_support_org_scales(w: &World, host: &dyn NavalAirHost, ids: impl IntoIterator<Item = u64>) -> BTreeMap<u64, f32> {
    let mut cache = NavalSupportBatchCache::new(w);
    ids.into_iter().map(|id| (id, cache.org_scale(w, host, id))).collect()
}

pub fn naval_support_hourly_work(w: &World) -> bool {
    w.naval.runtime.active_ships().any(|s| {
        s.status == ShipStatus::Available
            && naval_support_ship_position(w, s.id.0)
                .is_some_and(|p| w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea))
    })
}

pub fn naval_support_active_leg(w: &World, host: &dyn NavalAirHost, id: u64, hour: u64, speed: &mut impl FnMut(u64, u32) -> f64) -> bool {
    naval_support_active_leg_with_lookup(w, host, id, hour, None, speed)
}

fn naval_support_active_leg_with_lookup(
    w: &World,
    host: &dyn NavalAirHost,
    id: u64,
    hour: u64,
    lookup: Option<(&NavalSupportFleetLookup, &mut FleetSpeedChecks)>,
    speed: &mut impl FnMut(u64, u32) -> f64,
) -> bool {
    let Some(ship) = w.naval.runtime.ship(ShipId(id)) else {
        return false;
    };
    let edge = |route: &[u32], leg: u32, speed: &mut dyn FnMut(u64, u32) -> f64| {
        route.get(leg as usize).zip(route.get(leg as usize + 1)).is_some_and(|(&from, &to)| {
            crate::sea_access::sea_edge_allowed(w, host, CountryId(ship.owner), from, to, true) && speed(id, from) > 0.0
        })
    };
    if let Some(v) = w.naval.repair_returns.get(&id) {
        return v.phase != VoyagePhase::Docked
            && edge(&v.route, v.leg, speed)
            && w.naval
                .repair_returns
                .values()
                .filter(|o| o.owner == v.owner && o.group == v.group && o.started_hour == v.started_hour && o.phase == v.phase)
                .all(|o| o.route.get(o.leg as usize).is_some_and(|&p| speed(o.ship, p) > 0.0));
    }
    if let Some(v) = w.naval.transfer_voyages.get(&id) {
        return edge(&v.route, v.leg, speed);
    }
    let refit = w.naval.refit_voyages.get(&id);
    if refit.is_some_and(|v| v.phase == VoyagePhase::Docked) {
        return false;
    }
    let fleet = refit.and_then(|v| w.naval.fleets.get(&v.fleet).copied()).or(ship.fleet);
    let Some(fleet) = fleet else {
        return false;
    };
    let nav = match lookup.as_ref() {
        Some((l, _)) => l.nav_by_fleet.get(&fleet.0).and_then(|&idx| w.naval.navigation_runtime.fleets.get(idx)),
        None => w.naval.navigation_runtime.fleets.iter().find(|v| v.fleet == fleet.0),
    };
    let Some(nav) = nav else {
        return false;
    };
    if !edge(&nav.route, nav.leg, speed) {
        return false;
    }
    if let Some((l, _)) = lookup.as_ref() {
        if let Some(&(in_combat, hold_blocked)) = l.fleet_info_by_runtime.get(&fleet.0)
            && (in_combat || (refit.is_none() && hold_blocked))
        {
            return false;
        }
    } else {
        let engine = w.naval.fleets.iter().find_map(|(&engine, &runtime)| (runtime == fleet).then_some(engine));
        if let Some(f) = engine.and_then(|engine| w.naval.fleet_registry.fleets.iter().find(|f| f.id == engine)) {
            if host.naval_fleet_in_combat_hour(w, f, hour) {
                return false;
            }
            if refit.is_none()
                && f.mission == NavalMission::Hold
                && w.naval.hold_orders.get(&f.id).is_some_and(|o| o.stay || o.port.is_none())
            {
                return false;
            }
        }
    }
    if refit.is_some() {
        return !crate::naval_condition::naval_ship_in_chase(w, id);
    }
    let Some(&from) = nav.route.get(nav.leg as usize) else {
        return false;
    };
    if let Some((l, checks)) = lookup {
        if let Some(&cached) = checks.get(&(fleet.0, ship.owner, from)) {
            return cached;
        }
        let ok = l
            .active_members_by_fleet_owner
            .get(&(fleet.0, ship.owner))
            .is_some_and(|members| !members.is_empty() && members.iter().all(|&s_id| speed(s_id, from) > 0.0));
        checks.insert((fleet.0, ship.owner, from), ok);
        return ok;
    }
    let mut any = false;
    for s in w.naval.runtime.active_ships().filter(|s| {
        s.fleet == Some(fleet)
            && s.owner == ship.owner
            && s.status == ShipStatus::Available
            && s.hp > 0.0
            && !crate::naval_condition::naval_ship_in_chase(w, s.id.0)
    }) {
        any = true;
        if speed(s.id.0, from) <= 0.0 {
            return false;
        }
    }
    any
}

/// Freeze only actual present actors and their current source coefficients.
/// Called after serial naval/air work and callbacks, before the land batch.
/// An unobserved earlier hour is never manufactured from today's actors.
pub fn prepare_naval_support_wear_interval_with_speed(
    w: &mut World,
    host: &dyn NavalAirHost,
    start: u64,
    mut read_speed: impl FnMut(&World, u64, u32) -> f64,
) {
    prepare_wear_with_cache(w, host, start, Some(&mut read_speed));
}

pub fn prepare_naval_support_wear_interval(w: &mut World, host: &dyn NavalAirHost, start: u64) {
    prepare_wear_with_cache(w, host, start, None);
}

type SpeedReader<'a> = &'a mut dyn FnMut(&World, u64, u32) -> f64;

fn prepare_wear_with_cache(w: &mut World, host: &dyn NavalAirHost, start: u64, read_speed: Option<SpeedReader<'_>>) {
    if w.naval.support_runtime.last_hour.is_some_and(|last| last > start) || w.naval.support_runtime.pending_start == Some(start) {
        return;
    }
    assert!(w.naval.support_runtime.pending_start.is_none(), "naval wear interval must settle before next source snapshot");
    reconcile_naval_support_crews(w, host);
    let any_at_sea = !w.naval.repair_returns.is_empty()
        || !w.naval.transfer_voyages.is_empty()
        || !w.naval.refit_voyages.is_empty()
        || w.naval
            .navigation_runtime
            .fleets
            .iter()
            .any(|f| f.province().is_some_and(|p| w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea)));
    if !any_at_sea {
        w.naval.support_runtime.pending.clear();
        w.naval.support_runtime.pending_start = Some(start);
        return;
    }
    // Crew reconciliation is the last writer before this read-only span.
    // Keep exact f64 results only until pending exposure is committed below;
    // each original lazy query still decides whether a key is needed.
    let _profile = host.hot_profile_named("support wear prepare");
    let fleet_lookup = NavalSupportFleetLookup::new(w, host, start);
    let ships: Vec<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.status == ShipStatus::Available && w.alive.get(s.owner as usize) == Some(&true))
        .collect();
    let workers = rayon::current_num_threads().min(8);
    // The public custom reader can be stateful. The built-in reader has
    // only chunk-local memoization and runs entirely on this frozen world.
    let exposure = if workers > 1
        && aoww_types::parallel::NAVAL_WEAR_SHIPS.open(ships.len())
        && read_speed.is_none()
        && host.independent_modifier_reads()
    {
        use rayon::prelude::*;
        let chunks: Vec<_> = ships
            .par_chunks(ships.len().div_ceil(workers).max(80))
            .map(|batch| wear_exposures(w, host, start, &fleet_lookup, batch, None))
            .collect();
        chunks.into_iter().flatten().collect()
    } else {
        wear_exposures(w, host, start, &fleet_lookup, &ships, read_speed)
    };
    w.naval.support_runtime.pending = exposure;
    w.naval.support_runtime.pending_start = Some(start);
}

fn wear_exposures(
    w: &World,
    host: &dyn NavalAirHost,
    start: u64,
    fleet_lookup: &NavalSupportFleetLookup,
    ships: &[&ShipInstance],
    mut read_speed: Option<SpeedReader<'_>>,
) -> Vec<NavalWearExposure> {
    let mut inputs = crate::naval_navigation::SpeedInputs::new(host);
    let mut speeds = NavalSupportSpeedMemo::default();
    let mut checks = FleetSpeedChecks::new();
    let mut support_cache = NavalSupportBatchCache::new(w);
    let rules = &w.st.defines.naval_condition;
    let mut exposure = Vec::with_capacity(ships.len());
    for &ship in ships {
        if !naval_support_ship_position(w, ship.id.0)
            .is_some_and(|p| w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea))
        {
            continue;
        }
        let Ok(reliability) = support_cache.fit_reliability(w, host, ship) else {
            continue;
        };
        let Some(class) = w.st.naval_catalog.classes.get(&ship.class) else {
            continue;
        };
        // Reuse the design already resolved for this immutable interval.
        let mut speed = |id, p| {
            speeds.get(id, p, || match &mut read_speed {
                Some(read) => read(w, id, p),
                None => inputs.read(w, host, id, p, &mut support_cache.service_designs),
            })
        };
        let movement = if naval_support_active_leg_with_lookup(w, host, ship.id.0, start, Some((fleet_lookup, &mut checks)), &mut speed) {
            rules.attrition_moving as f64
        } else {
            1.0
        };
        let effects = support_cache.ship_effects(w, host, ship);
        let wear =
            (1.0 - reliability.clamp(0.0, 1.0) as f64) * rules.attrition_chance as f64 * movement * (1.0 + effects.attrition).max(0.0)
                / 24.0;
        let micro = |n: f64| aoww_types::cast::f64_to_u64(n.round());
        exposure.push(NavalWearExposure {
            ship: ship.id.0,
            owner: ship.owner,
            hp_per_hour_micro: micro(ship.hp_max as f64 * rules.attrition_strength as f64 * wear * 1_000_000.0),
            // Persistent org is in base-class units, so this frozen work
            // must not be re-scaled by a later provider/country change.
            org_per_hour_micro: micro(class.max_organisation as f64 * rules.attrition_org as f64 * wear * 1_000_000.0),
        });
    }
    exposure
}

/// Settle the frozen [start,end) interval BEFORE boundary callbacks or port
/// captures. The day-end 24th hour is paid by the same call as every hour.
pub fn advance_naval_support_wear(w: &mut World, host: &dyn NavalAirHost, end: u64) {
    let Some(start) = w.naval.support_runtime.pending_start else {
        return;
    };
    if end <= start {
        return;
    }
    let exposure = std::mem::take(&mut w.naval.support_runtime.pending);
    w.naval.support_runtime.pending_start = None;
    w.naval.support_runtime.last_hour = Some(end);
    let elapsed = end - start;
    let mut losses = Vec::new();
    let mut org_losses = Vec::new();
    for e in exposure {
        // Frozen past exposure belongs to this physical hull even if an
        // end-boundary ownership commit changed its payer/source. Ship IDs
        // are never reused; do not reprice or erase already observed work.
        let Some(ship) = w.naval.runtime.ship(ShipId(e.ship)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0) else {
            continue;
        };
        let current_hp = ship.hp;
        let (hp_loss, org_loss) = w.naval.support_runtime.accumulate_wear(&e, elapsed);
        if hp_loss > 0.0 {
            losses.push((ShipId(e.ship), (current_hp - hp_loss).max(0.0)));
        }
        if org_loss > 0.0 {
            org_losses.push((e.ship, org_loss));
        }
    }
    if !losses.is_empty() {
        let before = crate::naval_ships::named_counts(w);
        let _ = w.naval.runtime.apply_combat_outcomes(&losses, w.day);
        crate::naval_ships::synchronize_naval_counts(w, host, &before);
    }
    for (ship, base_loss) in org_losses {
        let Some((current, _)) = crate::naval_condition::naval_base_organisation(w, ship) else {
            continue;
        };
        let rows = &mut w.naval.condition_runtime.ships;
        let i = match rows.binary_search_by_key(&ship, |r| r.ship) {
            Ok(i) => i,
            Err(i) => {
                rows.insert(
                    i,
                    aoww_navy::naval_condition::ShipCondition { ship, organisation: current, changed_hour: start, ..Default::default() },
                );
                i
            }
        };
        if let Some(row) = rows.get_mut(i) {
            row.organisation = (row.organisation - base_loss).max(0.0);
        }
        // Ordinary org recovery still owns its existing elapsed-time clock.
        // Do not stamp `end` and accidentally erase its pending recovery.
        w.naval.condition_runtime.last_hour = Some(w.naval.condition_runtime.last_hour.unwrap_or(start).max(start));
    }
    crate::carrier_aircraft::reconcile_carrier_air_wings(w, host);
    crate::naval_condition::prune_naval_condition(w, host);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    prune_naval_support_wear(w);
}

pub fn prune_naval_support_wear(w: &mut World) {
    w.naval.support_runtime.wear.retain(|r| w.naval.runtime.ship(ShipId(r.ship)).is_some_and(|s| s.status != ShipStatus::Sunk));
    w.naval.support_runtime.crews.retain(|r| w.naval.runtime.ship(ShipId(r.ship)).is_some_and(|s| s.status != ShipStatus::Sunk));
}

/// One atomic final-outcome settlement. Recovery is evaluated once against
/// this report's surviving physical suppliers, before any Sunk commit.
pub fn settle_naval_supported_report(
    w: &mut World,
    host: &dyn NavalAirHost,
    report: &mut aoww_navy::naval_ship_combat::BattleReport,
    hour: u64,
) -> Result<Vec<ShipId>, CombatApplyError> {
    // Only a potential recovery needs the other ships' post-combat HP.
    let mut recovery = None;
    let candidates = report
        .sides
        .iter()
        .flat_map(|s| s.ships.iter())
        .filter(|s| s.sunk && s.hp_before > 0.0 && !w.naval.support_runtime.crews.is_empty())
        .filter_map(|s| {
            let ship = w.naval.runtime.ship(s.id).filter(|ship| ship.status == ShipStatus::Available && ship.hp > 0.0)?;
            let (support_cache, after) = recovery.get_or_insert_with(|| {
                let after = report.sides.iter().flat_map(|side| side.ships.iter().map(|s| (s.id.0, s.hp_after))).collect();
                (NavalSupportBatchCache::new(w), after)
            });
            let chance = support_cache.ship_id_effects_after(w, host, s.id.0, Some(after)).recovery_chance.clamp(0.0, 1.0);
            let roll = aoww_types::rng::unit(aoww_types::rng::Stream::NavalRecovery, &[hour, s.id.0]);
            let retained = ship.hp.min(ship.hp_max * w.st.defines.naval_condition.support_recovery_strength);
            (chance > 0.0 && roll < chance && retained > f32::EPSILON).then_some((ship.id, retained))
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        let outcomes = report.sides.iter().flat_map(|s| s.ships.iter().map(|s| (s.id, s.hp_after))).collect::<Vec<_>>();
        w.naval.runtime.apply_combat_outcomes(&outcomes, w.day)?;
        // A final Sunk transition must not leave a saved repair voyage
        // referencing that hull until an outer gun/chase/air tail runs.
        crate::naval_repair_return::prune_naval_repair_returns(w);
        crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
        prune_naval_support_wear(w);
        return Ok(Vec::new());
    }
    let mut staged = w.clone();
    let mut final_report = report.clone();
    let mut recovered = BTreeSet::new();
    for (ship, hp) in candidates {
        let Ok(h) = u32::try_from(hour) else {
            continue;
        };
        // Admission uses live operational port slots, supplier dockyard
        // budget, access and a real route. No port means no rescue.
        if !crate::naval_repair_return::begin_supported_repair_return(&mut staged, host, ship.0, h) {
            host.diag(&format!("naval support recovery {} refused: no admitted reachable operational repair port", ship.0));
            continue;
        }
        if let Some(row) = final_report.sides.iter_mut().flat_map(|s| s.ships.iter_mut()).find(|s| s.id == ship) {
            row.hp_after = hp;
            row.damage_taken = (row.hp_before - hp).max(0.0);
            row.sunk = false;
            row.killed_by = None;
            recovered.insert(ship);
        }
    }
    final_report.sunk.retain(|r| !recovered.contains(&r.ship));
    let outcomes = final_report.sides.iter().flat_map(|s| s.ships.iter().map(|s| (s.id, s.hp_after))).collect::<Vec<_>>();
    staged.naval.runtime.apply_combat_outcomes(&outcomes, staged.day)?;
    crate::naval_repair_return::prune_naval_repair_returns(&mut staged);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(&mut staged, host);
    prune_naval_support_wear(&mut staged);
    *w = staged;
    *report = final_report;
    Ok(recovered.into_iter().collect())
}

pub fn state_naval_support(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    if b.writing() && (w.naval.support_runtime.pending_start.is_some() || !w.naval.support_runtime.pending.is_empty()) {
        b.fail("naval support save requires settled physical exposure interval");
        return;
    }
    b.item(&mut w.naval.support_runtime);
    if w.naval.support_runtime.last_hour.is_some_and(|h| h > (w.day as u64 + 1) * 24)
        || (!w.naval.support_runtime.wear.is_empty() && w.naval.support_runtime.last_hour.is_none())
        || !w.naval.support_runtime.crews.windows(2).all(|r| matches!(r, [a, b] if a.ship < b.ship))
        || w.naval.support_runtime.crews.iter().any(|r| {
            r.required == 0
                || r.required > 1_000_000
                || r.staffed > r.required
                || r.owner as usize >= w.st.n_countries
                || w.naval.runtime.ship(ShipId(r.ship)).is_none_or(|s| {
                    s.status == ShipStatus::Sunk
                        || !w.st.naval_catalog.classes.get(&s.class).is_some_and(|c| c.is_support_ship)
                        || (match r.pending_owner {
                            Some(owner) => owner != s.owner,
                            None => r.owner != s.owner,
                        })
                        || resolve_naval_support_fit(w, host, s).ok().is_none_or(|d| {
                            !d.stats.manpower.is_finite() || d.stats.manpower <= 0.0 || d.stats.manpower.ceil() != r.required as f32
                        })
                })
        })
        || !w.naval.support_runtime.wear.windows(2).all(|r| matches!(r, [a, b] if a.ship < b.ship))
        || w.naval.support_runtime.wear.iter().any(|r| {
            r.hp_micro >= 1_000_000
                || r.org_micro >= 1000
                || w.naval.runtime.ship(ShipId(r.ship)).is_none_or(|s| s.status == ShipStatus::Sunk)
        })
    {
        b.fail("invalid naval support wear clock/identity/remainder");
    }
}
