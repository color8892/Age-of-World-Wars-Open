//! Engine-rule anonymous convoy fuel cargo, with physical out/return voyages.
use crate::NavalAirHost;
use crate::airport_fuel::{airport_fuel_reach, micro};
use crate::naval_navigation::naval_fleet_province;
use crate::nuclear_strikes::military_hour;
use crate::world_view::{NavalFuelMut, split_fuel};
use aoww_data::map::ProvKind;
use aoww_logistics::fuel::{UnitFuelBuffer, debit_national, national_available};
use aoww_navy::naval_ship_runtime::{FleetId, ShipStatus};
use aoww_types::{CountryId, NONE};
use aoww_world::equipment::EquipmentData;
use aoww_world::ledger::Asset;
use aoww_world::{Bin, World};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use aoww_world::state::sea_refuel::{SeaRefuelRuntime, SeaRefuelVoyage};

pub const MICRO: u64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeaRefuelError {
    Invalid(&'static str),
    Forbidden(&'static str),
    ForbiddenOwned(String),
    Conflict(&'static str),
    NotFound(&'static str),
    Insufficient(&'static str),
    InsufficientOwned(String),
    Stale(&'static str),
}

impl fmt::Display for SeaRefuelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) | Self::Forbidden(m) | Self::Conflict(m) | Self::NotFound(m) | Self::Insufficient(m) | Self::Stale(m) => {
                f.write_str(m)
            }
            Self::ForbiddenOwned(m) | Self::InsufficientOwned(m) => f.write_str(m),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeaRefuelQuote {
    pub fleet: u32,
    pub source_port: u32,
    pub fuel_micro: u64,
    pub convoys: u32,
    pub distance_m: u64,
    pub eta_hours: u64,
    pub range_m: u64,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SeaRefuelPort {
    pub province: u32,
    pub controller_tag: String,
    pub refusal: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SeaRefuelPanel {
    pub fleet: u32,
    pub capacity_resolved: bool,
    pub capacity_micro: u64,
    pub stored_micro: u64,
    pub suggested_fuel: u64,
    pub ports: Vec<SeaRefuelPort>,
    pub selected_port: Option<u32>,
    pub requested_fuel: u64,
    pub quote: Option<SeaRefuelQuote>,
    pub refusal: Option<String>,
    pub voyages: Vec<SeaRefuelVoyage>,
}

pub fn sea_refuel_speed(equipment: &EquipmentData) -> Result<u64, String> {
    if equipment.year_of("convoy_1").is_none() {
        return Err("convoy_1 catalog model is unavailable".into());
    }
    let plan = equipment.resolve_design("convoy_1", None, &BTreeMap::new(), &BTreeMap::new())?;
    if plan.stats.get("fuel_consumption").copied() != Some(0.0) {
        return Err("nonzero convoy propulsion fuel requires an explicit transport-fuel rule".into());
    }
    let speed = plan.stats.get("naval_speed").copied().ok_or("convoy speed is unspecified")? * 1_852_000.0;
    if !speed.is_finite() || speed < 1.0 || speed > u64::MAX as f64 {
        return Err("invalid convoy speed".into());
    }
    Ok(aoww_types::cast::f64_to_u64(speed.round()))
}

fn sea_refuel_route(world: &World, host: &dyn crate::NavalAirHost, owner: CountryId, from: u32, to: u32) -> Option<(Vec<u32>, u64)> {
    crate::sea_access::find_sea_navigation(world, host, owner, from, &[to], false)
}

fn sea_refuel_recipient(world: &World, owner: CountryId, fleet: u32, runtime: u64) -> Option<u32> {
    let owner_raw = owner.raw();
    let f = world.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet && f.owner == owner_raw)?;
    if world.alive.get(owner.index()) != Some(&true) || world.naval.fleets.get(&f.id) != Some(&FleetId(runtime)) {
        return None;
    }
    let counts = world.naval.runtime.fleet_counts(FleetId(runtime))?;
    if (f.capitals, f.screens, f.submarines) != (counts.capitals, counts.screens, counts.submarines) {
        return None;
    }
    if !world
        .naval
        .runtime
        .active_ships()
        .any(|s| s.owner == owner_raw && s.fleet == Some(FleetId(runtime)) && s.status == ShipStatus::Available && s.hp > 0.0)
    {
        return None;
    }
    naval_fleet_province(world, FleetId(runtime))
}

fn sea_refuel_return_route(world: &World, host: &dyn NavalAirHost, v: &SeaRefuelVoyage) -> Option<(Vec<u32>, u64)> {
    let from = v.province()?;
    let owner_id = CountryId(v.owner);
    if crate::air_navy::is_port_of(world, host, v.source_port as usize, CountryId(v.owner))
        && let Some(r) = sea_refuel_route(world, host, owner_id, from, v.source_port)
    {
        return Some(r);
    }
    (0..aoww_types::cast::to_u32(world.controller.len()))
        .filter(|&p| crate::air_navy::is_port_of(world, host, p as usize, CountryId(v.owner)))
        .filter_map(|p| sea_refuel_route(world, host, owner_id, from, p))
        .min_by_key(|(provinces, distance_m)| (*distance_m, provinces.last().copied().unwrap_or(u32::MAX)))
}

pub fn sea_refuel_zone(world: &World, v: &SeaRefuelVoyage) -> Option<u16> {
    let p = v.province()?;
    let p = if world.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea) {
        p
    } else if v.progress_mm > 0 {
        *v.route.get(v.leg as usize + 1)?
    } else {
        return None;
    };
    world.st.prov_sea_zone.get(p as usize).copied().filter(|&z| z != NONE)
}

fn destroy_sea_refuel_voyage(world: &mut World, index: usize, hour: u64, reason: &str) {
    let Some(v) = world.naval.sea_refuel_runtime.voyages.get_mut(index) else { return };
    if let Some(convoys) = world.pools.count_mut(Asset::Convoys, v.owner as usize) {
        *convoys = convoys.saturating_sub(aoww_types::cast::to_i32(v.convoys)).max(0);
    }
    v.lost_convoys += v.convoys;
    v.convoys = 0;
    v.lost_micro += v.cargo_micro;
    v.cargo_micro = 0;
    v.finished_hour = Some(hour);
    v.reason = reason.into();
}

/// Owned projection only. It never chooses a source port or mutates World.
pub fn sea_refuel_panel(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    fleet: u32,
    selected_port: Option<u32>,
    requested_fuel: u64,
) -> Result<SeaRefuelPanel, String> {
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet && f.owner == owner).ok_or("owned task force not found")?;
    if w.alive.get(owner.index()) != Some(&true) {
        return Err("supplier country is not alive".into());
    }
    let runtime = w.naval.fleets.get(&fleet).map(|f| f.0);
    let recipient = runtime.and_then(|r| sea_refuel_recipient(w, owner, fleet, r));
    let capacity_resolved = recipient.is_some();
    let capacity_micro = if capacity_resolved {
        micro(host.fleet_base_fuel_hour(w, f) * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64)
    } else {
        0
    };
    let target_refusal = if !capacity_resolved {
        Some("requires fully named live hulls, matching aggregate counts and an actual cursor; group fuel ledger alone cannot resolve physical range/source".to_owned())
    } else if recipient.is_some_and(|p| w.st.map.defs.get(p as usize).is_none_or(|d| d.kind != ProvKind::Sea)) {
        Some("recipient must be physically at sea".into())
    } else if w.naval.sea_refuel_runtime.voyages.iter().any(|v| v.active() && v.owner == owner && v.fleet == fleet) {
        Some("task force already has an active fuel voyage (including return)".into())
    } else {
        runtime.and_then(|r| sea_refuel_fleet_range(w, host, owner, r).err())
    };
    let stored_micro =
        w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == owner && b.id == fleet).map_or(0, |b| b.stored_micro);
    let suggested_fuel = capacity_micro.saturating_sub(stored_micro).div_ceil(MICRO);
    let reach = airport_fuel_reach(w, host);
    // Built bases can appear after construction; the start-date candidate
    // list is insufficient for a current player choice or emergency return.
    let ports = (0..aoww_types::cast::to_u32(w.controller.len()))
        .filter(|&p| crate::air_navy::is_port_of(w, host, p as usize, owner))
        .map(|province| {
            let controller = w.controller.get(province as usize).copied().unwrap_or(CountryId::NONE);
            let refusal = (reach.get(province as usize) != Some(&true) || host.supply_fuel_ratio(w, province as usize) <= 0.0)
                .then(|| "supplier port has no physical supply/fuel reach".into());
            let controller_tag = w.st.tags.get(controller.index()).cloned().unwrap_or_default();
            SeaRefuelPort { province, controller_tag, refusal }
        })
        .collect::<Vec<_>>();
    let result = selected_port.map(|port| sea_refuel_quote(w, host, owner, fleet, port, requested_fuel));
    let (quote, refusal) = match result {
        Some(Ok(q)) => (Some(q), None),
        Some(Err(e)) => (None, Some(e.to_string())),
        None => (
            None,
            Some(target_refusal.unwrap_or_else(|| {
                if ports.is_empty() { "no own/allied usable naval base" } else { "select a source port explicitly" }.into()
            })),
        ),
    };
    Ok(SeaRefuelPanel {
        fleet,
        capacity_resolved,
        capacity_micro,
        stored_micro,
        suggested_fuel,
        ports,
        selected_port,
        requested_fuel,
        quote,
        refusal,
        voyages: sea_refuel_voyages(w, owner).into_iter().filter(|v| v.fleet == fleet).collect(),
    })
}

pub fn sea_refuel_voyages(w: &World, owner: CountryId) -> Vec<SeaRefuelVoyage> {
    w.naval.sea_refuel_runtime.voyages.iter().filter(|v| v.owner == owner).cloned().collect()
}

pub fn sea_refuel_quote(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    fleet: u32,
    source_port: u32,
    fuel: u64,
) -> Result<SeaRefuelQuote, SeaRefuelError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(SeaRefuelError::Forbidden("supplier country is not alive"));
    }
    let f = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .find(|f| f.id == fleet && f.owner == owner)
        .ok_or(SeaRefuelError::NotFound("owned task force not found"))?;
    let runtime = w.naval.fleets.get(&fleet).ok_or(SeaRefuelError::Forbidden("sea refuel requires actual named hulls"))?.0;
    let position = sea_refuel_recipient(w, owner, fleet, runtime).ok_or(SeaRefuelError::Invalid(
        "no fully named, available physical recipient hull/cursor (mixed anonymous aggregates are unsupported)",
    ))?;
    if w.st.map.defs.get(position as usize).is_none_or(|d| d.kind != ProvKind::Sea) {
        return Err(SeaRefuelError::Forbidden("recipient must be physically at sea; dock refill is separate"));
    }
    if w.naval.sea_refuel_runtime.voyages.iter().any(|v| v.active() && v.owner == owner && v.fleet == fleet) {
        return Err(SeaRefuelError::Conflict("task force already has an active fuel voyage (including return)"));
    }
    if !crate::air_navy::is_port_of(w, host, source_port as usize, owner) {
        return Err(SeaRefuelError::Forbidden("supplier needs an own/allied usable naval base; military access alone is insufficient"));
    }
    let reach = airport_fuel_reach(w, host);
    if reach.get(source_port as usize) != Some(&true) || host.supply_fuel_ratio(w, source_port as usize) <= 0.0 {
        return Err(SeaRefuelError::Forbidden("supplier port has no physical supply/fuel reach"));
    }
    let base = host.fleet_base_fuel_hour(w, f);
    let capacity = micro(base * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64);
    let stored =
        w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == owner && b.id == fleet).map_or(0, |b| b.stored_micro);
    let wanted = fuel.checked_mul(MICRO).ok_or(SeaRefuelError::Invalid("fuel amount overflows micro ledger"))?;
    if wanted == 0 {
        return Err(SeaRefuelError::Invalid("fuel amount must be positive"));
    }
    let cargo = wanted.min(capacity.saturating_sub(stored));
    if cargo == 0 {
        return Err(SeaRefuelError::Forbidden("task force fuel capacity is full or unresolved"));
    }
    let fuel = w.pools.fuel.get(owner.index()).copied().unwrap_or(0);
    let carry = w.air.fuel_carry.get(owner.index()).copied().unwrap_or(0);
    if national_available(fuel, carry) < cargo {
        return Err(SeaRefuelError::Insufficient("supplier lacks requested available fuel"));
    }
    let rules = &w.st.defines.supply_routing;
    if !rules.fuel_lease_convoy_ratio.is_finite()
        || rules.fuel_lease_convoy_ratio <= 0.0
        || !rules.navy_max_fuel_flow_mult.is_finite()
        || rules.navy_max_fuel_flow_mult <= 0.0
    {
        return Err(SeaRefuelError::Forbidden("native fuel transport/flow coefficients do not permit replenishment"));
    }
    let rate = rules
        .navy_mission_fuel_costs
        .iter()
        .map(|&v| v as f64)
        .chain([
            rules.navy_combat_fuel_cost as f64,
            rules.navy_hold_mission_movement_cost as f64,
            rules.navy_on_base_fuel_cost as f64,
            (rules.navy_on_base_fuel_cost * rules.navy_strike_force_on_base_fuel_cost) as f64,
        ])
        .fold(0.0, f64::max);
    let service = (base * 24.0 * rate * rules.underway_replenishment_convoy_cost_per_fuel as f64).ceil();
    let transport = (cargo as f64 / MICRO as f64 * rules.fuel_lease_convoy_ratio as f64).ceil();
    // `underway_replenishment_convoy_cost` of the country scales the convoys the service needs.
    let service = (service
        * (1.0 + w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.underway_replenishment_convoy_cost))).max(0.0))
    .ceil();
    let count = service.max(transport);
    if !count.is_finite() || count < 1.0 || count > u32::MAX as f64 {
        return Err(SeaRefuelError::Invalid("invalid native convoy service/cargo capacity"));
    }
    let count = aoww_types::cast::f64_to_u32(count);
    let trade = w.naval.sea_shipments.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum::<i64>();
    if (crate::naval_invasion::free_convoys(w, host, owner) - trade).max(0) < count as i64 {
        return Err(SeaRefuelError::InsufficientOwned(format!("insufficient unreserved convoys: need {count}")));
    }
    let (_, distance_m) = sea_refuel_route(w, host, owner, source_port, position)
        .ok_or(SeaRefuelError::Forbidden("no legal supplier-to-recipient sea path"))?;
    let range = sea_refuel_fleet_range(w, host, owner, runtime).map_err(SeaRefuelError::ForbiddenOwned)?;
    if distance_m > range {
        return Err(SeaRefuelError::Forbidden("recipient is beyond the fleet's extended underway-service range"));
    }
    let speed = sea_refuel_speed(&w.st.equipment).map_err(SeaRefuelError::ForbiddenOwned)?;
    w.naval.sea_refuel_runtime.next_id.checked_add(1).ok_or(SeaRefuelError::Invalid("fuel voyage IDs exhausted"))?;
    Ok(SeaRefuelQuote {
        fleet,
        source_port,
        fuel_micro: cargo,
        convoys: count,
        distance_m,
        eta_hours: distance_m.saturating_mul(1000).div_ceil(speed),
        range_m: range,
    })
}

pub use aoww_world::shared_reads::sea_refuel_reserved_convoys;

pub fn sea_refuel_hourly_work(w: &World) -> bool {
    w.naval.sea_refuel_runtime.voyages.iter().any(SeaRefuelVoyage::active)
}

pub fn check_launch_sea_refuel(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    fleet: u32,
    source_port: u32,
    fuel: u64,
    expected: Option<&SeaRefuelQuote>,
) -> Result<(), SeaRefuelError> {
    let quote = sea_refuel_quote(w, host, owner, fleet, source_port, fuel)?;
    if expected.is_some_and(|old| old != &quote) {
        return Err(SeaRefuelError::Stale("fuel/convoy/travel quote changed; review and confirm again"));
    }
    Ok(())
}

pub fn check_cancel_sea_refuel(w: &World, owner: CountryId, id: u64) -> Result<(), SeaRefuelError> {
    w.naval
        .sea_refuel_runtime
        .voyages
        .iter()
        .any(|v| v.id == id && v.owner == owner && v.active())
        .then_some(())
        .ok_or(SeaRefuelError::NotFound("owned active fuel voyage not found"))
}

pub fn apply_launch_sea_refuel(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    fleet: u32,
    source_port: u32,
    fuel: u64,
) -> Result<(), SeaRefuelError> {
    let q = sea_refuel_quote(w, host, owner, fleet, source_port, fuel).map_err(|_| SeaRefuelError::Invalid("invalid sea refuel quote"))?;
    let runtime = w.naval.fleets.get(&fleet).ok_or(SeaRefuelError::NotFound("fleet"))?.0;
    let position = sea_refuel_recipient(w, owner, fleet, runtime).ok_or(SeaRefuelError::Invalid("missing sea refuel recipient"))?;
    let (provinces, _) = sea_refuel_route(w, host, owner, source_port, position).ok_or(SeaRefuelError::Invalid("no sea refuel route"))?;
    let speed = sea_refuel_speed(&w.st.equipment).map_err(|_| SeaRefuelError::Invalid("invalid sea refuel speed"))?;
    let hour = military_hour(w);
    let (Some(fuel_slot), Some(carry_slot)) = (w.pools.fuel_mut(owner.index()), w.air.fuel_carry.get_mut(owner.index())) else {
        return Err(SeaRefuelError::Invalid("invalid sea refuel owner"));
    };
    let paid = debit_national(fuel_slot, carry_slot, q.fuel_micro);
    assert_eq!(paid, q.fuel_micro);
    w.naval.sea_refuel_runtime.next_id += 1;
    let source_tag = w.st.tags.get(owner.index()).cloned().unwrap_or_default();
    w.naval.sea_refuel_runtime.voyages.push(SeaRefuelVoyage {
        id: w.naval.sea_refuel_runtime.next_id,
        owner: owner.raw(),
        source_owner: owner.raw(),
        source_tag,
        fleet,
        runtime_fleet: runtime,
        source_port,
        launched_hour: hour,
        last_nav_hour: hour,
        route: provinces,
        range_m: q.range_m,
        speed_mm_hour: speed,
        initial_convoys: q.convoys,
        convoys: q.convoys,
        loaded_micro: paid,
        cargo_micro: paid,
        ..Default::default()
    });
    Ok(())
}

pub fn apply_cancel_sea_refuel(w: &mut World, owner: CountryId, id: u64) -> Result<(), SeaRefuelError> {
    let v = w
        .naval
        .sea_refuel_runtime
        .voyages
        .iter_mut()
        .find(|v| v.id == id && v.owner == owner)
        .ok_or(SeaRefuelError::NotFound("sea refuel voyage"))?;
    v.cancelled = true;
    v.returning = true;
    v.reason = "cancelled; cargo and convoys physically returning".into();
    Ok(())
}

pub fn advance_sea_refuel_navigation(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    for index in 0..w.naval.sea_refuel_runtime.voyages.len() {
        let Some(mut v) = w.naval.sea_refuel_runtime.voyages.get(index).cloned() else { continue };
        if !v.active() || hour <= v.last_nav_hour {
            continue;
        }
        if w.alive.get(v.owner as usize) != Some(&true)
            || v.progress_mm == 0
                && v.province().is_some_and(|p| {
                    w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Land)
                        && !crate::air_navy::is_port_of(w, host, p as usize, CountryId(v.owner))
                })
        {
            destroy_sea_refuel_voyage(w, index, hour, "supplier retired or transport captured while physically docked");
            continue;
        }
        // The scheduler keeps every active transport on its true hourly boundary.
        let elapsed = hour - v.last_nav_hour;
        v.last_nav_hour = hour;
        let owner_id = CountryId(v.owner);
        let recipient = sea_refuel_recipient(w, owner_id, v.fleet, v.runtime_fleet);
        if recipient.is_none_or(|p| w.st.map.defs.get(p as usize).is_none_or(|d| d.kind != ProvKind::Sea)) {
            v.returning = true;
            v.reason = "recipient unavailable/docked/changed owner; returning".into();
        }
        let mut stalled = false;
        if v.at_end() || (v.returning && v.progress_mm == 0) {
            let next = if v.returning {
                sea_refuel_return_route(w, host, &v)
            } else if let Some(target) = recipient {
                let live_range = sea_refuel_fleet_range(w, host, owner_id, v.runtime_fleet).ok();
                let in_range = live_range
                    .is_some_and(|range| sea_refuel_route(w, host, owner_id, v.source_port, target).is_some_and(|(_, d)| d <= range));
                if let Some(range) = live_range {
                    v.range_m = range;
                }
                if !in_range {
                    v.returning = true;
                    v.reason = "recipient moved beyond service range; returning".into();
                    sea_refuel_return_route(w, host, &v)
                } else {
                    v.province().and_then(|from| sea_refuel_route(w, host, owner_id, from, target))
                }
            } else {
                None
            };
            if let Some((provinces, _)) = next {
                v.route = provinces;
                v.leg = 0;
                v.progress_mm = 0;
            } else {
                v.reason = "no open physical route; cargo/convoys remain reserved".into();
                stalled = true;
            }
        }
        let mut work = if stalled { 0 } else { v.speed_mm_hour.saturating_mul(elapsed) };
        while let Some(&to) = v.route.get(v.leg as usize + 1) {
            let Some(&from) = v.route.get(v.leg as usize) else { break };
            if !crate::sea_access::sea_edge_allowed(w, host, CountryId(v.owner), from, to, false) {
                v.reason = "passage blocked; cargo/convoys waiting at actual cursor".into();
                break;
            }
            let Some(offset) = w.st.map.neighbors(from as usize).iter().position(|&p| p == to) else {
                break;
            };
            let adj_start = w.st.map.adj_start.get(from as usize).copied().unwrap_or(0) as usize;
            let length = w.st.map.adj_len_m.get(adj_start + offset).copied().unwrap_or(0).max(1) as u64 * 1000;
            let left = length.saturating_sub(v.progress_mm);
            if work < left {
                v.progress_mm += work;
                break;
            }
            work -= left;
            v.progress_mm = 0;
            v.leg += 1;
        }
        if let Some(slot) = w.naval.sea_refuel_runtime.voyages.get_mut(index) {
            *slot = v;
        }
    }
}

pub fn settle_sea_refuel_deliveries(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    for index in 0..w.naval.sea_refuel_runtime.voyages.len() {
        let Some(mut v) = w.naval.sea_refuel_runtime.voyages.get(index).cloned() else { continue };
        if !v.active() || hour < v.last_nav_hour || v.last_settle_hour.is_some_and(|h| h >= hour) {
            continue;
        }
        v.last_settle_hour = Some(hour);
        if v.convoys == 0 {
            v.lost_micro += v.cargo_micro;
            v.cargo_micro = 0;
            v.finished_hour = Some(hour);
        } else if v.at_end()
            && v.returning
            && v.province().is_some_and(|p| crate::air_navy::is_port_of(w, host, p as usize, CountryId(v.owner)))
        {
            let c = v.owner as usize;
            let fuel = w.pools.fuel.get(c).copied().unwrap_or(0);
            let carry = w.air.fuel_carry.get(c).copied().unwrap_or(0);
            let available = national_available(fuel, carry);
            let capacity = aoww_types::cast::to_u64(w.pools.max_fuel.get(c).copied().unwrap_or(0).max(0)).saturating_mul(MICRO);
            let accepted = v.cargo_micro.min(capacity.saturating_sub(available));
            let total = available + accepted;
            if let Some(slot) = w.pools.fuel_mut(c) {
                *slot = aoww_types::cast::to_i64(total.div_ceil(MICRO));
            }
            if let Some(slot) = w.air.fuel_carry.get_mut(c) {
                *slot = ((MICRO - total % MICRO) % MICRO) as u32;
            }
            v.cargo_micro -= accepted;
            v.returned_micro += accepted;
            if v.cargo_micro == 0 {
                v.released_convoys += v.convoys;
                v.convoys = 0;
                v.finished_hour = Some(hour);
                v.reason = "returned to a usable port; convoy reservation released".into();
            } else {
                v.reason = "returned port reached; national fuel capacity full".into();
            }
        } else if !v.returning
            && v.at_end()
            && sea_refuel_recipient(w, CountryId(v.owner), v.fleet, v.runtime_fleet) == v.province()
            && let Some(fleet) = w.naval.fleet_registry.fleets.iter().find(|f| f.id == v.fleet && f.owner == v.owner)
        {
            let base_hour = host.fleet_base_fuel_hour(w, fleet);
            let capacity = micro(base_hour * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64);
            let flow = micro(base_hour * w.st.defines.supply_routing.navy_max_fuel_flow_mult as f64);
            unload_to_fleet_in(&mut split_fuel(w).0, &mut v, capacity, flow, hour);
        }
        if let Some(slot) = w.naval.sea_refuel_runtime.voyages.get_mut(index) {
            *slot = v;
        }
    }
}

/// A tanker voyage beside its fleet pumps oil into the fleet's buffer, up to the buffer's `capacity`
/// and the hourly `flow`, and turns back once it is empty or the fleet is full.
fn unload_to_fleet_in(m: &mut NavalFuelMut, v: &mut SeaRefuelVoyage, capacity: u64, flow: u64, hour: u64) {
    let key = (1, v.owner, v.fleet);
    let i = match m.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, b.owner, b.id)) {
        Ok(i) => i,
        Err(i) => {
            m.unit_fuel_buffers.insert(i, UnitFuelBuffer { branch: 1, owner: v.owner, id: v.fleet, ..Default::default() });
            i
        }
    };
    if let Some(b) = m.unit_fuel_buffers.get_mut(i) {
        b.capacity_micro = capacity.max(b.stored_micro);
        let accepted = v.cargo_micro.min(capacity.saturating_sub(b.stored_micro)).min(flow).min(u64::MAX - b.transferred_micro);
        b.stored_micro += accepted;
        b.transferred_micro += accepted;
        if accepted > 0 {
            b.last_refill_hour = Some(hour);
        }
        v.cargo_micro -= accepted;
        v.delivered_micro += accepted;
        v.returning = v.cargo_micro == 0 || b.stored_micro >= capacity;
        v.reason = if v.returning && v.cargo_micro > 0 {
            "capacity full; excess returning"
        } else if v.returning {
            "delivered; empty convoys returning"
        } else {
            "transferring at native hourly flow; remaining oil stays onboard"
        }
        .into();
    }
}

pub fn sea_refuel_convoys_in_zone(w: &World, owner: CountryId, zone: Option<u16>) -> i64 {
    w.naval
        .sea_refuel_runtime
        .voyages
        .iter()
        .filter(|v| v.active() && v.owner == owner && sea_refuel_zone(w, v).is_some_and(|z| zone.is_none_or(|wanted| z == wanted)))
        .map(|v| v.convoys as i64)
        .sum()
}

pub fn sink_sea_refuel_convoys(w: &mut World, owner: CountryId, zone: Option<u16>, pool: &mut u64, remaining: &mut u64) {
    let ids: Vec<_> = w
        .naval
        .sea_refuel_runtime
        .voyages
        .iter()
        .enumerate()
        .filter(|(_, v)| v.active() && v.owner == owner && sea_refuel_zone(w, v).is_some_and(|z| zone.is_none_or(|wanted| wanted == z)))
        .map(|(i, _)| i)
        .collect();
    for i in ids {
        let Some(v) = w.naval.sea_refuel_runtime.voyages.get_mut(i) else { continue };
        let count = v.convoys as u64;
        let loss = if *pool == 0 { 0 } else { aoww_types::cast::to_u64(*remaining as u128 * count as u128 / *pool as u128).min(count) };
        *pool = pool.saturating_sub(count);
        *remaining -= loss;
        v.lose_boats(aoww_types::cast::to_u32(loss));
    }
}

pub fn sea_refuel_reservations_valid(w: &World) -> bool {
    for owner in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        let active = sea_refuel_reserved_convoys(w, CountryId(owner));
        if active == 0 {
            continue;
        }
        // Legacy daily allocations can remain overcommitted after a loss.
        // Their live funding is bounded separately; never erase that debt.
        // The new physical pool is carved out before legacy loss/funding.
        if active > w.pools.convoys.get(owner as usize).copied().unwrap_or(0).max(0) as i64 {
            return false;
        }
    }
    let mut targets = BTreeSet::new();
    w.naval.sea_refuel_runtime.voyages.iter().filter(|v| v.active()).all(|v| targets.insert((v.owner, v.fleet)))
}

/// An explicit stock removal or bounded integer merge may lose dispatched
/// boats. The national counter already changed; attribute only unavoidable
/// missing new boats/cargo, never a second national debit or remote refund.
pub fn reconcile_sea_refuel_stock_loss(w: &mut World, owner: CountryId, reason: &str) {
    let hour = military_hour(w);
    let mut pool = aoww_types::cast::to_u64(sea_refuel_reserved_convoys(w, owner).max(0));
    let mut missing = pool.saturating_sub(aoww_types::cast::to_u64(w.pools.convoys.get(owner.index()).copied().unwrap_or(0).max(0)));
    if missing == 0 {
        return;
    }
    for v in w.naval.sea_refuel_runtime.voyages.iter_mut().filter(|v| v.active() && v.owner == owner) {
        let count = v.convoys as u64;
        let loss = if pool == 0 { 0 } else { aoww_types::cast::to_u64(missing as u128 * count as u128 / pool as u128) };
        pool -= count;
        missing -= loss;
        v.lose_boats(aoww_types::cast::to_u32(loss));
        if loss > 0 {
            v.reason = reason.into();
            if v.convoys == 0 {
                v.finished_hour = Some(hour.max(v.last_nav_hour));
            }
        }
    }
    debug_assert_eq!(missing, 0);
}

pub fn inherit_sea_refuel_country(w: &mut World, from: u16, to: u16) {
    for v in &mut w.naval.sea_refuel_runtime.voyages {
        if v.active() && v.owner == from {
            v.owner = to;
            v.returning = true;
            v.reason = "supplier assets inherited; cargo returning under new title".into();
        }
    }
}

pub fn clear_sea_refuel_country(w: &mut World, owner: CountryId) {
    let hour = military_hour(w);
    for v in &mut w.naval.sea_refuel_runtime.voyages {
        if v.active() && v.owner == owner {
            if let Some(convoys) = w.pools.count_mut(Asset::Convoys, owner.index()) {
                *convoys = convoys.saturating_sub(aoww_types::cast::to_i32(v.convoys)).max(0);
            }
            v.lost_convoys += v.convoys;
            v.convoys = 0;
            v.lost_micro += v.cargo_micro;
            v.cargo_micro = 0;
            v.finished_hour = Some(hour.max(v.last_nav_hour));
            v.reason = "country retired before dynamic identity reuse; physical property lost".into();
        }
    }
}

pub fn state_sea_refuel(w: &mut World, b: &mut Bin) {
    b.item(&mut w.naval.sea_refuel_runtime);
    let mut previous = 0;
    let now = w.day as u64 * 24 + 24;
    for v in &w.naval.sea_refuel_runtime.voyages {
        if v.initial_convoys == 0
            || v.initial_convoys > i32::MAX as u32
            || v.loaded_micro == 0
            || v.source_port as usize >= w.controller.len()
            || v.id <= previous
            || v.id > w.naval.sea_refuel_runtime.next_id
            || v.owner as usize >= w.st.n_countries
            || v.source_owner as usize >= w.st.n_countries
            || v.source_tag.is_empty()
            || !w.st.map.defs.get(v.source_port as usize).is_some_and(|d| d.coastal)
            || v.launched_hour > v.last_nav_hour
            || v.last_nav_hour > now
            || v.last_settle_hour.is_some_and(|h| h > now || h < v.launched_hour || h > v.last_nav_hour)
            || v.finished_hour.is_some_and(|h| h > now || h < v.launched_hour || h < v.last_nav_hour)
            || v.cancelled && !v.returning
            || !aoww_world::sea_paths::valid_navigation(&w.st.map, &v.route)
            || v.leg as usize >= v.route.len()
            || v.speed_mm_hour == 0
            || v.range_m == 0
            || v.loaded_micro as u128 != v.cargo_micro as u128 + v.delivered_micro as u128 + v.lost_micro as u128 + v.returned_micro as u128
            || v.initial_convoys as u64 != v.convoys as u64 + v.lost_convoys as u64 + v.released_convoys as u64
            || !v.active() && (v.convoys != 0 || v.cargo_micro != 0)
        {
            b.fail("invalid sea refuel cargo/clock/route/conservation");
            return;
        }
        if let Some(&to) = v.route.get(v.leg as usize + 1) {
            let Some(&from) = v.route.get(v.leg as usize) else {
                b.fail("invalid sea refuel edge");
                return;
            };
            let Some(offset) = w.st.map.neighbors(from as usize).iter().position(|&p| p == to) else {
                b.fail("invalid sea refuel edge");
                return;
            };
            let adj_start = w.st.map.adj_start.get(from as usize).copied().unwrap_or(0) as usize;
            let length = w.st.map.adj_len_m.get(adj_start + offset).copied().unwrap_or(0).max(1) as u64 * 1000;
            if v.progress_mm >= length {
                b.fail("invalid sea refuel edge progress");
                return;
            }
        } else if v.progress_mm != 0 {
            b.fail("sea refuel progress past route end");
            return;
        }
        previous = v.id;
    }
}

fn sea_refuel_fleet_range(world: &World, host: &dyn NavalAirHost, owner: CountryId, runtime: u64) -> Result<u64, String> {
    let owner_raw = owner.raw();
    let mut range = f64::INFINITY;
    let mut support = None;
    for ship in world.naval.runtime.active_ships().filter(|s| {
        s.owner == owner_raw
            && s.fleet == Some(aoww_navy::naval_ship_runtime::FleetId(runtime))
            && s.status == aoww_navy::naval_ship_runtime::ShipStatus::Available
            && s.hp > 0.0
    }) {
        let mut stats = crate::naval_construction::designs::resolve_naval_service_design(world, ship)
            .map_err(|e| format!("ship {} design: {e:?}", ship.id.0))?
            .stats;
        if let Some(snapshot) = world.naval.equipment_snapshots.get(&ship.id.0) {
            stats.apply_equipment_bonus(&snapshot.combined_bonus());
        }
        let effects = support
            .get_or_insert_with(|| crate::naval_support::NavalSupportBatchCache::new(world))
            .ship_id_effects_after(world, host, ship.id.0, None);
        let r = stats.naval_range as f64 * (1.0 + effects.range).max(0.0);
        if !r.is_finite() || r <= 0.0 {
            return Err(format!("ship {} has no valid naval range", ship.id.0));
        }
        range = range.min(r);
    }
    let factor = world.st.defines.supply_routing.underway_replenishment_range_factor as f64
        + world.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.underway_replenishment_range));
    let metres = range * (1.0 + factor).max(0.0) * 1000.0;
    if !metres.is_finite() || metres <= 0.0 || metres > u64::MAX as f64 {
        return Err("invalid underway service range".into());
    }
    Ok(aoww_types::cast::f64_to_u64(metres.floor()))
}
