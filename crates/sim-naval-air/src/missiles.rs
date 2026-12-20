//! Real one-use missile stock and launchers backed by rocket sites or named hulls.
use crate::{Bin, NavalAirHost, state_holder};
use aoww_country::ai::BuildingKind;
use aoww_data::map::AirBaseLocation;
use aoww_data::raids::{RaidType, UnitRequirement};
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::raids::{ActiveRaid, RaidUnit};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use aoww_world::state::missiles::{MissileFlight, MissileLauncher, MissileResult, MissileStrike};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissileError {
    Invalid(&'static str),
    Forbidden(&'static str),
    Conflict(&'static str),
    NotFound(&'static str),
    Insufficient(&'static str),
}

impl fmt::Display for MissileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) | Self::Forbidden(msg) | Self::Conflict(msg) | Self::NotFound(msg) | Self::Insufficient(msg) => {
                f.write_str(msg)
            }
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MissileStockEntry {
    design: u32,
    count: u32,
}
impl aoww_save::Saveable for MissileStockEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self);
    }
}

/// One country's missile stock: (design, count) entries sorted by design.
fn missile_stock(stock: &mut BTreeMap<u32, u32>, b: &mut Bin) {
    let mut entries =
        if b.writing() { stock.iter().map(|(&design, &count)| MissileStockEntry { design, count }).collect() } else { Vec::new() };
    b.vec(&mut entries);
    if !b.writing() && !b.is_err() {
        if entries.iter().enumerate().any(|(i, e)| {
            e.design == 0 || e.count == 0 || i.checked_sub(1).and_then(|p| entries.get(p)).is_some_and(|p| p.design >= e.design)
        }) {
            b.fail("invalid sorted missile inventory");
            return;
        }
        *stock = entries.into_iter().map(|e| (e.design, e.count)).collect();
    }
}

pub fn rocket_site_build_levels(w: &World, host: &dyn NavalAirHost, owner: CountryId, state: usize, queued: bool) -> i32 {
    if owner.index() >= w.st.n_countries
        || state >= w.st.states.len()
        || !host.master_build_allowed(w, owner, aoww_types::cast::to_u32(state))
    {
        return 0;
    }
    let Some(def) = w.st.buildings.defs.get("rocket_site").filter(|d| d.is_rocket_site) else {
        return 0;
    };
    if def.disabled_in_dmz && w.state_grid.state_demilitarized.get(state).copied().unwrap_or(false)
        || def.dlc_allowed.as_ref().is_some_and(|s| host.script_trigger(w, s, owner) != Some(true))
    {
        return 0;
    }
    let researched = w.research.researched.get(owner.index()).map_or(&[][..], Vec::as_slice);
    let cap = host.catalog_building_limit(
        w,
        state,
        0,
        "rocket_site",
        w.st.tech.building_level_cap(researched, "rocket_site", aoww_types::cast::to_u8(def.state_max.clamp(0, 255))) as i32,
    );
    let damage = w
        .strategic
        .nuclear_building_damage
        .iter()
        .filter(|d| d.state as usize == state && d.kind == BuildingKind::RocketSite)
        .map(|d| d.levels as i32)
        .sum::<i32>();
    let reserved = if queued {
        aoww_types::cast::to_i32(
            w.production
                .build_queue
                .iter()
                .flatten()
                .filter(|p| p.state as usize == state && p.kind == BuildingKind::RocketSite && !p.repair)
                .count(),
        )
    } else {
        0
    };
    let used_slots = if queued {
        aoww_types::cast::to_i32(
            w.production.build_queue.iter().flatten().filter(|p| p.state as usize == state && p.kind.takes_slot() && !p.repair).count(),
        )
    } else {
        0
    };
    (cap - aoww_types::cast::to_i32(missile_site_level(w, state)) - damage - reserved)
        .min(if def.shares_slots { host.state_building_slot_free(w, state) - used_slots } else { i32::MAX })
        .max(0)
}

pub use aoww_world::shared_reads::missile_kind;

pub fn missile_model_valid(w: &World, host: &dyn NavalAirHost, id: u32) -> bool {
    host.equipment_design_missile_info(w, CountryId(0), id).is_some_and(|(kind, equipment, complete, _, has_stats)| {
        complete && missile_kind(kind) && w.st.equipment.missile_one_use_only(&equipment) && has_stats
    })
}

pub fn missile_production_ready(w: &World, host: &dyn NavalAirHost, owner: CountryId, id: u32) -> bool {
    missile_model_valid(w, host, id)
        && host.equipment_design_missile_info(w, owner, id).is_some_and(|(_, equipment, _, tech_ready, _)| {
            tech_ready
                && w.st.equipment.equipment_production_condition(&equipment).is_none_or(|s| host.script_trigger(w, s, owner) == Some(true))
        })
}

pub fn missile_stock_count(w: &World, owner: CountryId, design: u32) -> u32 {
    aoww_world::shared_reads::missile_stock_count(&w.strategic.missile_stock, owner, design)
}

pub use aoww_world::shared_reads::missile_site_level;

pub fn missile_platform_slots(w: &World, host: &dyn NavalAirHost, owner: CountryId, state: Option<u32>, ship: Option<u64>) -> u32 {
    let slots = w.st.defines.missile_launcher_slots;
    match (state, ship) {
        (Some(s), None)
            if (s as usize) < w.st.states.len()
                && state_holder(w, s as usize) == owner
                && missile_site_location(w, s as usize).is_some_and(|p| w.controller.get(p.province as usize) == Some(&owner)) =>
        {
            missile_site_level(w, s as usize)
                .saturating_mul(w.st.buildings.defs.get("rocket_site").map_or(0, |d| d.rocket_launch_capacity))
                .saturating_mul(slots)
        }
        (None, Some(ship)) => {
            missile_ship_modules(w, host, owner, ship).map_or(0, |m| aoww_types::cast::to_u32(m.len()).saturating_mul(slots))
        }
        _ => 0,
    }
}

pub fn missile_launcher_location(w: &World, host: &dyn NavalAirHost, launcher: u32) -> Option<AirBaseLocation> {
    let l = w.strategic.missile_launchers.iter().find(|l| l.id == launcher)?;
    if l.slot >= missile_platform_slots(w, host, CountryId(l.owner), l.state, l.ship) {
        return None;
    }
    if let Some(state) = l.state {
        let location = missile_site_location(w, state as usize)?;
        (w.controller.get(location.province as usize) == Some(&CountryId(l.owner))).then_some(location)
    } else {
        crate::carrier_aircraft::carrier_location(w, host, l.ship?)
    }
}

pub fn missile_launcher_accepts(w: &World, host: &dyn NavalAirHost, l: &MissileLauncher, design: u32) -> bool {
    if !missile_model_valid(w, host, design) {
        return false;
    }
    if l.state.is_some() {
        return true;
    }
    let Some(modules) = l.ship.and_then(|ship| missile_ship_modules(w, host, CountryId(l.owner), ship)) else {
        return false;
    };
    let slots = w.st.defines.missile_launcher_slots;
    if slots == 0 {
        return false;
    }
    let Some(allowed) = modules.get((l.slot / slots) as usize) else {
        return false;
    };
    let Some(equipment) = host.equipment_design_any(w, design).map(|d| d.plan.equipment.clone()) else {
        return false;
    };
    let types = w.st.equipment.equipment_types(&equipment);
    allowed.iter().any(|kind| types.contains(kind))
}

pub fn create_missile_launcher(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    state: Option<u32>,
    ship: Option<u64>,
    slot: u32,
) -> Result<u32, MissileError> {
    if owner.index() >= w.st.n_countries
        || w.alive.get(owner.index()).copied() != Some(true)
        || state.is_some_and(|s| s as usize >= w.st.states.len())
        || slot >= missile_platform_slots(w, host, owner, state, ship)
    {
        return Err(MissileError::Forbidden("actual owned missile platform and available launcher slot required"));
    }
    if w.strategic.missile_launchers.iter().any(|l| l.state == state && l.ship == ship && l.slot == slot) {
        return Err(MissileError::Conflict("missile launcher slot already registered"));
    }
    let id = w.strategic.next_missile_launcher_id;
    let next = id.checked_add(1).ok_or(MissileError::Invalid("missile launcher id exhausted"))?;
    let launcher = MissileLauncher { id, owner: owner.raw(), state, ship, slot, ..Default::default() };
    w.strategic.missile_launchers.push(launcher);
    if missile_launcher_location(w, host, id).is_none() {
        w.strategic.missile_launchers.pop();
        return Err(MissileError::Forbidden("missile platform location unavailable"));
    }
    w.strategic.next_missile_launcher_id = next;
    Ok(id)
}

pub fn missile_loading_platform(w: &World, host: &dyn NavalAirHost, l: &MissileLauncher) -> bool {
    if l.state.is_some() {
        return missile_launcher_location(w, host, l.id).is_some();
    }
    // National inventory cannot teleport ammunition to a submarine at sea.
    l.ship.and_then(|ship| w.naval.runtime.ship(ShipId(ship))).is_some_and(|s| {
        s.status == ShipStatus::Available
            && crate::carrier_aircraft::carrier_location(w, host, s.id.0).is_some_and(|p| {
                w.st.is_land(p.province as usize) && crate::air_navy::is_port_of(w, host, p.province as usize, CountryId(l.owner))
            })
    })
}

pub fn load_missile_launcher(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    launcher: u32,
    design: u32,
    amount: u32,
) -> Result<(), MissileError> {
    let i = w
        .strategic
        .missile_launchers
        .iter()
        .position(|l| l.id == launcher && l.owner == owner)
        .ok_or(MissileError::NotFound("owned missile launcher not found"))?;
    let l = w.strategic.missile_launchers.get(i).ok_or(MissileError::NotFound("owned missile launcher not found"))?;
    if amount == 0
        || host.raid_launcher_busy(w, launcher)
        || !missile_loading_platform(w, host, l)
        || !missile_launcher_accepts(w, host, l, design)
        || l.count > 0 && l.model != design
    {
        return Err(MissileError::Forbidden("missile launcher unavailable or model incompatible"));
    }
    if l.count.checked_add(amount).is_none_or(|n| n > w.st.defines.missile_launcher_capacity)
        || missile_stock_count(w, owner, design) < amount
    {
        return Err(MissileError::Insufficient("insufficient actual missiles or launcher capacity"));
    }
    let (taken, origins) = host.draw_missile_stock(w, owner, design, amount);
    debug_assert_eq!(taken, amount);
    let l = w.strategic.missile_launchers.get_mut(i).ok_or(MissileError::NotFound("owned missile launcher not found"))?;
    host.merge_missile_origins(&mut l.origins, origins);
    l.model = design;
    l.count += amount;
    Ok(())
}

pub fn unload_missile_launcher(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    launcher: u32,
    amount: u32,
) -> Result<(), MissileError> {
    let i = w
        .strategic
        .missile_launchers
        .iter()
        .position(|l| l.id == launcher && l.owner == owner)
        .ok_or(MissileError::NotFound("owned missile launcher not found"))?;
    let l = w.strategic.missile_launchers.get(i).ok_or(MissileError::NotFound("owned missile launcher not found"))?;
    if amount == 0
        || amount > l.count
        || !missile_loading_platform(w, host, l)
        || host.raid_launcher_busy(w, launcher)
        || missile_stock_count(w, owner, l.model).checked_add(amount).is_none()
    {
        return Err(MissileError::Forbidden("missile unloading unavailable"));
    }
    let design = l.model;
    let origins = {
        let l = w.strategic.missile_launchers.get_mut(i).ok_or(MissileError::NotFound("owned missile launcher not found"))?;
        host.draw_launcher_origins(l, amount)
    };
    if change_named_missile_stock(w, host, owner, design, i64::from(amount)).is_err() {
        return Err(MissileError::Forbidden("invalid missile stock"));
    }
    host.add_missile_stock_origins(w, owner, design, origins);
    let l = w.strategic.missile_launchers.get_mut(i).ok_or(MissileError::NotFound("owned missile launcher not found"))?;
    l.count -= amount;
    if l.count == 0 {
        l.model = 0;
    }
    Ok(())
}

pub use aoww_world::shared_reads::missile_site_location;

pub fn change_named_missile_stock(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    design: u32,
    amount: i64,
) -> Result<(), String> {
    if !missile_model_valid(w, host, design) {
        return Err("actual one-use missile model required".into());
    }
    if owner.index() >= w.strategic.missile_stock.len() {
        return Err("invalid missile owner".into());
    }
    if amount < 0 {
        host.draw_missile_stock(w, owner, design, aoww_types::cast::to_u32(amount.saturating_abs().min(i64::from(u32::MAX))));
        return Ok(());
    }
    let stocks = w.strategic.missile_stock.get_mut(owner.index()).ok_or("invalid missile owner")?;
    let old = stocks.get(&design).copied().unwrap_or(0);
    let new = if amount >= 0 {
        old.saturating_add(aoww_types::cast::to_u32(amount.min(i64::from(u32::MAX))))
    } else {
        old.saturating_sub(aoww_types::cast::to_u32(amount.saturating_abs().min(i64::from(u32::MAX))))
    };
    if new == 0 {
        stocks.remove(&design);
    } else {
        stocks.insert(design, new);
    }
    Ok(())
}

pub fn add_produced_missiles(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, design: u32, made: u32) {
    let _ = change_named_missile_stock(w, host, owner, design, i64::from(made));
}

fn missile_ship_modules(w: &World, _host: &dyn NavalAirHost, owner: CountryId, ship: u64) -> Option<Vec<Vec<String>>> {
    let s = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.owner == owner && s.status != ShipStatus::Sunk && s.hp > 0.0)?;
    let design = crate::naval_construction::designs::resolve_naval_service_design(w, s).ok()?;
    if design.ship_kind.as_deref() != Some("submarine") {
        return None;
    }
    Some(
        design
            .modules
            .values()
            .filter_map(|name| w.st.naval_catalog.modules.get(name))
            .filter(|m| m.add_equipment_type.as_deref() == Some("missile_launcher"))
            .map(|m| m.allow_equipment_type.clone())
            .collect(),
    )
}

pub fn missile_requirement(w: &World, host: &dyn NavalAirHost, l: &MissileLauncher, r: &UnitRequirement) -> bool {
    let Some(equipment) = host.equipment_design_any(w, l.model).map(|d| d.plan.equipment.clone()) else {
        return false;
    };
    let archetype = w.st.equipment.archetype_of(&equipment);
    let types = w.st.equipment.equipment_types(&equipment);
    r.battalions.is_empty()
        && !r.equipment_types.is_empty()
        && r.modules.is_empty()
        && r.amount.contains(l.count as f64)
        && r.equipment_types.iter().any(|id| id == &equipment || archetype == Some(id.as_str()) || types.contains(id))
}

pub fn missile_raid_unit_matches(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    def: &RaidType,
    source: u32,
    unit: RaidUnit,
    ship: Option<u64>,
) -> bool {
    unit.kind == RaidUnit::MISSILE_LAUNCHER
        && def.arrow == "ballistic"
        && w.strategic.missile_launchers.iter().find(|l| l.id == unit.id && l.owner == owner && l.ship == ship).is_some_and(|l| {
            l.count > 0
                && missile_launcher_accepts(w, host, l, l.model)
                && host
                    .equipment_design_any(w, l.model)
                    .is_some_and(|d| w.st.equipment.missile_missions(&d.plan.equipment).iter().any(|m| m == "drop_nuke"))
                && missile_launcher_location(w, host, l.id).is_some_and(|p| p.province == source)
                && def.unit_requirements.iter().any(|r| missile_requirement(w, host, l, r))
        })
}

pub fn missile_raid_profile(w: &World, host: &dyn NavalAirHost, owner: CountryId, launcher: u32) -> Result<(f64, f64), String> {
    let l = w
        .strategic
        .missile_launchers
        .iter()
        .find(|l| l.id == launcher && l.owner == owner && l.count > 0)
        .ok_or("loaded missile launcher unavailable")?;
    let d = host
        .equipment_design_any(w, l.model)
        .filter(|_| missile_model_valid(w, host, l.model))
        .ok_or("actual missile model unavailable")?;
    let speed = host.equipment_model_stat(w, owner, d, "maximum_speed");
    let range = host.equipment_model_stat(w, owner, d, "air_range");
    let speed = speed.filter(|v| v.is_finite() && *v > 0.0).ok_or("actual missile flight statistic unavailable")?;
    let range = range.filter(|v| v.is_finite() && *v > 0.0).ok_or("actual missile flight statistic unavailable")?;
    Ok((speed, range))
}

pub use aoww_world::shared_reads::missile_distance_from;

pub fn missile_launch_distance(w: &World, host: &dyn NavalAirHost, launcher: u32, target: u32) -> Option<f64> {
    missile_distance_from(w, missile_launcher_location(w, host, launcher)?.position, target)
}

pub fn launch_raid_missiles(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    launcher: u32,
    def: &RaidType,
) -> Result<MissileFlight, String> {
    let i =
        w.strategic.missile_launchers.iter().position(|l| l.id == launcher && l.owner == owner).ok_or("missile launcher unavailable")?;
    let l = w.strategic.missile_launchers.get(i).ok_or("missile launcher unavailable")?;
    let amount = def
        .unit_requirements
        .iter()
        .filter(|r| missile_requirement(w, host, l, r))
        .map(|r| aoww_types::cast::f64_to_u32(r.amount.min.ceil().max(1.0)))
        .min()
        .ok_or("missile requirements unmet")?;
    if amount > l.count {
        return Err("insufficient loaded missiles".into());
    }
    let design = l.model;
    let position = missile_launcher_location(w, host, launcher).ok_or("missile origin unavailable")?.position;
    let equipment = host.equipment_design_any(w, design).map(|d| d.plan.equipment.clone()).ok_or("unknown missile design")?;
    let mut flight = MissileFlight { design, equipment, amount, origin_x: position.0, origin_y: position.1, ..Default::default() };
    let l = w.strategic.missile_launchers.get_mut(i).ok_or("missile launcher unavailable")?;
    flight.origins = host.draw_launcher_origins(l, amount);
    l.count -= amount;
    if l.count == 0 {
        l.model = 0;
    }
    Ok(flight)
}

pub fn missile_flight_valid(w: &World, host: &dyn NavalAirHost, r: &ActiveRaid) -> bool {
    if r.unit.kind != RaidUnit::MISSILE_LAUNCHER {
        return r.missile.is_none();
    }
    if r.return_enabled || r.returning || w.st.raids.types.get(r.raid_type as usize).is_none_or(|t| t.arrow != "ballistic") {
        return false;
    }
    match (&r.missile, r.launched) {
        (None, None) => w.strategic.missile_launchers.iter().any(|l| l.id == r.unit.id && l.owner == r.actor && l.ship == r.origin_ship),
        (Some(f), Some(_)) => {
            f.amount > 0
                && f.amount <= w.st.defines.missile_launcher_capacity
                && missile_model_valid(w, host, f.design)
                && w.st.equipment.missile_missions(&f.equipment).iter().any(|m| m == "drop_nuke")
                && f.origin_x.is_finite()
                && f.origin_y.is_finite()
                && f.origin_x >= 0.0
                && f.origin_x < w.st.map.width as f32
                && f.origin_y >= 0.0
                && f.origin_y <= w.st.map.height as f32
                && host.equipment_design_any(w, f.design).is_some_and(|d| d.plan.equipment == f.equipment)
                && r.unit.id > 0
                && r.unit.id < w.strategic.next_missile_launcher_id
                && host.missile_lots_valid(&f.origins, CountryId(r.actor), f.amount as u64, w.st.n_countries)
        }
        _ => false,
    }
}

/// Invalid platforms lose loaded ordnance. Already fired missiles remain in
/// their independent flight records and never return to national inventory.
pub fn reconcile_missile_launchers(w: &mut World, host: &dyn NavalAirHost) {
    let invalid: BTreeSet<_> = w
        .strategic
        .missile_launchers
        .iter()
        .filter(|l| {
            l.state.is_some_and(|s| state_holder(w, s as usize) != l.owner)
                || l.slot >= missile_platform_slots(w, host, CountryId(l.owner), l.state, l.ship)
                || l.count > 0 && !missile_launcher_accepts(w, host, l, l.model)
        })
        .map(|l| l.id)
        .collect();
    if invalid.is_empty() {
        return;
    }
    let cancelled: Vec<_> = w
        .war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| r.unit.kind == RaidUnit::MISSILE_LAUNCHER && r.launched.is_none() && invalid.contains(&r.unit.id))
        .map(|r| (r.actor, r.id))
        .collect();
    for (owner, id) in cancelled {
        host.cancel_raid(w, CountryId(owner), id);
    }
    w.strategic.missile_launchers.retain(|l| !invalid.contains(&l.id));
}

pub fn reset_missiles_of(w: &mut World, host: &dyn NavalAirHost, country: CountryId) {
    if let Some(stock) = w.strategic.missile_stock.get_mut(country.index()) {
        stock.clear();
    }
    w.strategic.missile_launchers.retain(|l| l.owner != country);
    w.strategic.missile_strikes.retain(|s| s.owner != country);
    w.strategic.missile_history.retain(|r| r.strike.owner != country && r.victim != country);
    w.strategic.missile_lend_lease_origins.retain(|p| p.owner != country);
    for p in &mut w.strategic.missile_lend_lease_origins {
        host.remove_missile_origin_ancestor(&mut p.lots, country);
    }
    w.strategic.missile_lend_lease_origins.retain(|p| !p.lots.is_empty());
    for l in &mut w.strategic.missile_launchers {
        host.remove_missile_origin_ancestor(&mut l.origins, country);
    }
    for s in &mut w.strategic.missile_strikes {
        host.remove_missile_origin_ancestor(&mut s.flight.origins, country);
    }
    for s in &mut w.strategic.missile_history {
        host.remove_missile_origin_ancestor(&mut s.strike.flight.origins, country);
    }
    w.war.for_each_raid_missile_origins(|origins| host.remove_missile_origin_ancestor(origins, country));
    // In-transit chains always keep their current sender and receiver, so
    // pruning an older ancestor retains complete physical cargo coverage.
    w.commerce.for_each_passing_missile_origins(country, |lots| host.remove_missile_origin_ancestor(lots, country));
}

fn missile_state_valid(w: &World, host: &dyn NavalAirHost) -> bool {
    w.strategic.missile_stock.len() == w.st.n_countries
        && w.strategic.next_missile_launcher_id > 0
        && w.strategic.missile_stock.iter().all(|s| s.iter().all(|(&id, &n)| n > 0 && missile_model_valid(w, host, id)))
        && w.strategic.missile_launchers.iter().enumerate().all(|(i, l)| {
            l.id > 0
                && l.id < w.strategic.next_missile_launcher_id
                && (i == 0 || i.checked_sub(1).and_then(|p| w.strategic.missile_launchers.get(p)).is_some_and(|p| p.id < l.id))
                && (l.owner as usize) < w.st.n_countries
                && l.state.is_some() != l.ship.is_some()
                && l.state.is_none_or(|s| (s as usize) < w.st.states.len())
                && l.slot < missile_platform_slots(w, host, CountryId(l.owner), l.state, l.ship)
                && l.count <= w.st.defines.missile_launcher_capacity
                && host.missile_lots_valid(&l.origins, CountryId(l.owner), l.count as u64, w.st.n_countries)
                && if l.count == 0 { l.model == 0 } else { l.model > 0 && missile_launcher_accepts(w, host, l, l.model) }
        })
        && {
            let mut slots = BTreeSet::new();
            w.strategic.missile_launchers.iter().all(|l| slots.insert((l.state, l.ship, l.slot)))
        }
        && crate::missiles_strikes::missile_strikes_valid(w, host)
}

pub fn state_missiles(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.num(&mut w.strategic.next_missile_launcher_id);
    b.list_len(&mut w.strategic.missile_stock, w.st.n_countries, BTreeMap::new, |b, stock| missile_stock(stock, b));
    b.vec(&mut w.strategic.missile_launchers);
    b.num(&mut w.strategic.next_missile_strike_id);
    b.vec(&mut w.strategic.missile_strikes);
    b.vec(&mut w.strategic.missile_history);
    if !b.is_err() && !missile_state_valid(w, host) {
        b.fail("invalid missile stock, physical launcher or loaded model");
    }
}
