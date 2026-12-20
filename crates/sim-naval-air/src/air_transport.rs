//! Airborne mission costs and persistent province supply drops (v137).
//! The defines expose costs, lifetime and a per-unit need priority coefficient;
//! they do not expose the original province-picking algorithm. Public Air_combat
//! describes paradrop country XP per actual needed plane; version limits and
//! physical takeoff accounting are explicit in docs/air.md.
use crate::world_view::{AirSupplyMut, split_air_supply, split_fuel};
use crate::{Bin, NavalAirHost};
use aoww_logistics::fuel::{MICRO, UnitFuelBuffer, debit_national};
use aoww_types::CountryId;
use aoww_world::types::{AirMission, AirWing, AirWingType};
use aoww_world::{NO_HOP, World};
use std::collections::BTreeMap;

pub use aoww_world::state::air_transport::AirSupplyDrop;

pub const PARADROP_MISSION_INDEX: usize = 6;
pub const AIR_SUPPLY_MISSION_INDEX: usize = 10;

pub fn transport_command_power_cost(w: &World, planes: u32, mission: usize) -> i32 {
    let per_plane = w.st.defines.air_mission_command_power_costs.get(mission).copied().unwrap_or(0.0);
    aoww_types::cast::f64_to_i32((planes as f64 * per_plane as f64 * 100.0).round().clamp(0.0, i32::MAX as f64))
}

/// One committed flight's per-plane fuel, using the transport equipment and
/// the mission/global factors. The sortie-duration multiplier is currently
/// one: the closed-source hourly aircraft fuel-flow rule is unavailable.
pub fn transport_fuel_cost(w: &World, planes: u32, mission: usize) -> i64 {
    let d = &w.st.defines;
    let factor = d.air_mission_fuel_costs.get(mission).copied().unwrap_or(0.0);
    aoww_types::cast::f64_to_i64(
        (planes as f64 * d.transport_plane_fuel as f64 * factor as f64 * d.air_fuel_cost_mult as f64).ceil().clamp(0.0, i64::MAX as f64),
    )
}

/// Existing anonymous transports retain their researched representative;
/// equipment rewards and the country's aviation fuel modifier apply to
/// this actual flight as they do to other aircraft. No model ID is invented.
pub fn transport_fuel_cost_for(w: &World, host: &dyn NavalAirHost, owner: CountryId, planes: u32, mission: usize) -> i64 {
    let wing = AirWing { owner: owner.raw(), wing_type: AirWingType::Transport, ..Default::default() };
    let fuel = crate::aircraft_designs::aircraft_batch_property(w, host, &wing, None, "fuel_consumption")
        .unwrap_or(w.st.defines.transport_plane_fuel as f64)
        .max(0.0);
    let country = (1.0 + w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.air_fuel_consumption_factor) as f64).max(0.0);
    let mission = w.st.defines.air_mission_fuel_costs.get(mission).copied().unwrap_or(0.0).max(0.0);
    aoww_types::cast::f64_to_i64(
        (planes as f64 * fuel * country * mission as f64 * w.st.defines.air_fuel_cost_mult as f64).ceil().clamp(0.0, i64::MAX as f64),
    )
}

pub fn air_supply_activation_cost(world: &World, owner: CountryId, wing: u32, mission: AirMission) -> i32 {
    world
        .air
        .wings
        .iter()
        .find(|w| w.id == wing && w.owner == owner)
        .filter(|w| mission == AirMission::AirSupply && w.mission != mission)
        .map_or(0, |w| transport_command_power_cost(world, w.count, AIR_SUPPLY_MISSION_INDEX))
}

/// Both sides of a contested air landing are indexed in its province.
/// Ensure even a landing far behind the ground front gets an hourly battle.
pub fn ensure_airborne_battle_front(w: &mut World) {
    for drop in &w.logistics.transit.paradrops {
        if drop.target == NO_HOP {
            continue;
        }
        let Some(d) = w.divisions.iter().find(|d| d.id == drop.division && d.strength > 0 && d.loc == drop.target) else { continue };
        let p = drop.target as usize;
        if let Some(&ctrl) = w.controller.get(p)
            && w.wars.at_war(d.owner.raw(), ctrl.raw())
        {
            w.combat.add_front_province(drop.target);
        }
    }
}

pub fn air_supply_recipient(w: &World, host: &dyn NavalAirHost, provider: CountryId, owner: CountryId, province: usize) -> bool {
    host.is_ally(w, provider, owner)
        && w.alive.get(owner.index()) == Some(&true)
        && w.controller.get(province).is_some_and(|&controller| host.is_ally(w, provider, controller))
}

/// Add already delivered, still active drops to a freshly rebuilt ground
/// supply. Never launches, intercepts or debits a flight; the caller must
/// have rebuilt `supply` first, or the same capacity is counted twice.
pub fn reapply_air_supply_drops(w: &mut World, host: &dyn NavalAirHost, hour: u32, demand: impl Fn(usize) -> i32) {
    apply_drops(w, host, hour, |_, p| demand(p));
}

/// Read only the affected provinces. The application loop mutates supply, never demand.
pub fn reapply_ground_supply_drops(w: &mut World, host: &dyn NavalAirHost, hour: u32) {
    apply_drops(w, host, hour, |world, p| world.logistics.supply_demand.get(p).copied().unwrap_or(0));
}

fn apply_drops(w: &mut World, host: &dyn NavalAirHost, hour: u32, demand: impl Fn(&World, usize) -> i32) {
    if w.air.supply_drops.is_empty() {
        return;
    }
    let mut capacity = BTreeMap::<u32, i32>::new();
    for drop in &w.air.supply_drops {
        if drop.active(hour)
            && w.controller.get(drop.province as usize).is_some_and(|&holder| host.is_ally(w, CountryId(drop.owner), holder))
        {
            let value = capacity.entry(drop.province).or_default();
            *value = value.saturating_add(drop.supply);
        }
    }
    // Each province appears once and `demand` never reads `supply`, so the caps can all be read
    // before the first write.
    let caps: Vec<_> = capacity
        .into_iter()
        .map(|(p, amount)| {
            let p = p as usize;
            (p, amount, w.supply.get(p).copied().unwrap_or(0).max(demand(w, p)))
        })
        .collect();
    add_capped_supply_in(&mut split_air_supply(w), &caps);
}

/// Add each `(province, amount, cap)` to the province's supply, saturating, then no higher than `cap`.
fn add_capped_supply_in(m: &mut AirSupplyMut, caps: &[(usize, i32, i32)]) {
    for &(p, amount, max_cap) in caps {
        if let Some(slot) = m.supply.get_mut(p) {
            *slot = slot.saturating_add(amount).min(max_cap);
        }
    }
}

/// Save a new drop and add what it carries to its province's supply, saturating.
fn deliver_in(m: &mut AirSupplyMut, drop: AirSupplyDrop) {
    let (p, give) = (drop.province as usize, drop.supply);
    m.supply_drops.push(drop);
    if let Some(slot) = m.supply.get_mut(p) {
        *slot = slot.saturating_add(give);
    }
}

/// Reapply surviving capacities to today's fresh ground-supply calculation,
/// then make at most one new delivery per source wing/day.
pub fn deliver_persistent_air_supply(w: &mut World, host: &dyn NavalAirHost) {
    let hour = w.day.saturating_mul(24);
    w.air.supply_drops.retain(|drop| drop.expires_hour > hour);
    let consumption = host.province_modifier_values(w, "supply_consumption_factor");
    let mut demand = BTreeMap::<u32, i32>::new();
    for d in &w.divisions {
        if d.strength > 0
            && !crate::naval_invasion::division_at_sea(w, d.id)
            && !crate::airborne_flight::division_in_airborne_transit(w, d.id)
        {
            let need = host.division_supply_need(w, d, &consumption, hour as u64);
            let value = demand.entry(d.loc).or_default();
            *value = value.saturating_add(need);
        }
    }
    reapply_air_supply_drops(w, host, hour, |p| demand.get(&aoww_types::cast::to_u32(p)).copied().unwrap_or(0));
    launch_air_supply_flights(w, host, hour, &consumption);
}

/// Fuel one surviving transport sortie carries, in units of fuel. Engine rule
/// (docs/ai.md#air-fuel-lift): five units a plane a day, about one division's buffer (379 units on
/// average) for a wing of 75; the original game gives no figure.
const AIR_FUEL_UNITS_PER_SORTIE: f64 = 5.0;

/// Engine rule (docs/ai.md#air-fuel-lift): an air supply flight carries up to
/// [`AIR_FUEL_UNITS_PER_SORTIE`] a sortie into the fuel buffers of the divisions in the target zone
/// that the wing reaches and whose owner it may supply, the emptiest buffer (stored over capacity)
/// first and the lowest id on a tie, each up to its room and all of it from the wing owner's fuel
/// stock. Returns the share of the flight's cargo that was fuel, and the province of the first
/// division served.
fn deliver_air_fuel(world: &mut World, host: &dyn NavalAirHost, wing: &AirWing, zone: u16, sorties: f64) -> (f64, Option<u32>) {
    let provider = CountryId(wing.owner);
    let mut takers: Vec<(u32, u16)> = Vec::new();
    for d in &world.divisions {
        let p = d.loc as usize;
        if d.strength > 0
            && !crate::naval_invasion::division_at_sea(world, d.id)
            && !crate::airborne_flight::division_in_airborne_transit(world, d.id)
            && world.st.prov_air_zone.get(p) == Some(&zone)
            && air_supply_recipient(world, host, provider, d.owner, p)
            && crate::transport_planes::transport_planes_in_range(world, host, wing, p) > 0
        {
            takers.push((d.id, d.owner.raw()));
        }
    }
    let capacity = aoww_types::cast::f64_to_u64((sorties.max(0.0) * AIR_FUEL_UNITS_PER_SORTIE * MICRO as f64).floor());
    if takers.is_empty() || capacity == 0 {
        return (0.0, None);
    }
    let fill = |buffer: &UnitFuelBuffer| u128::from(buffer.stored_micro) * 1_000_000 / u128::from(buffer.capacity_micro.max(1));
    let at_province: BTreeMap<u32, u32> = world.divisions.iter().map(|d| (d.id, d.loc)).collect();
    let mut order: Vec<(u128, u32, usize)> = takers
        .iter()
        .filter_map(|&(id, owner)| {
            let at = world.logistics.unit_fuel_buffers.iter().position(|r| r.branch == 0 && r.id == id && r.owner == owner)?;
            let buffer = world.logistics.unit_fuel_buffers.get(at)?;
            (buffer.stored_micro < buffer.capacity_micro).then_some((fill(buffer), id, at))
        })
        .collect();
    order.sort_unstable();
    let mut left = capacity;
    let mut first_province = None;
    for (_, id, at) in order {
        if left == 0 {
            break;
        }
        let Some(room) = world.logistics.unit_fuel_buffers.get(at).map(|r| r.capacity_micro.saturating_sub(r.stored_micro)) else {
            continue;
        };
        let (Some(stock), Some(carry)) = (world.pools.fuel_mut(wing.owner as usize), world.air.fuel_carry.get_mut(wing.owner as usize))
        else {
            break;
        };
        let taken = debit_national(stock, carry, room.min(left));
        if taken == 0 {
            break;
        }
        if let Some(r) = split_fuel(world).0.unit_fuel_buffers.get_mut(at) {
            r.stored_micro += taken;
            r.transferred_micro += taken;
        }
        first_province = first_province.or(at_province.get(&id).copied());
        left -= taken;
    }
    (((capacity - left) as f64 / capacity as f64).clamp(0.0, 1.0), first_province)
}

/// Today's new sorties only: interception, one saved delivery per wing/day,
/// fuel/sortie receipts and the immediate province capacity of the new drop.
fn launch_air_supply_flights(world: &mut World, host: &dyn NavalAirHost, hour: u32, consumption: &[(u32, f32)]) {
    crate::transport_planes::intercept_air_supply_transports(world, host);
    let mut wings: Vec<_> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.wing_type == AirWingType::Transport
                && w.mission == AirMission::AirSupply
                && w.count > 0
                && world.alive.get(w.owner as usize) == Some(&true)
        })
        .copied()
        .collect();
    wings.sort_by_key(|w| w.id);
    for wing in wings {
        let Some(zone) = wing.target_zone else { continue };
        // Saved delivery records are authoritative even if readiness, the
        // target or the mission changed since this flight.
        if world.air.supply_drops.iter().any(|drop| drop.wing == wing.id && drop.dropped_hour / 24 == world.day) {
            continue;
        }
        let sorties = crate::transport_planes::air_supply_transport_sorties(world, host, &wing);
        let mut budget =
            aoww_types::cast::f64_to_i32((sorties * world.st.defines.air_supply_scale as f64 * 100.0).round().clamp(0.0, i32::MAX as f64));
        if budget == 0 {
            continue;
        }
        // The cargo first tops up the fuel buffers of the zone's divisions, lowest first.
        let (fuel_share, _) = deliver_air_fuel(world, host, &wing, zone, sorties);
        budget -= aoww_types::cast::f64_to_i32((f64::from(budget) * fuel_share).ceil()).min(budget);
        // Per-unit unmet need is the only documented target score. Equal
        // scores use province ids; wings use id order, never HashMap order.
        let mut candidates = BTreeMap::<u32, (i32, u32)>::new();
        for d in &world.divisions {
            let p = d.loc as usize;
            if d.strength > 0
                && !crate::naval_invasion::division_at_sea(world, d.id)
                && !crate::airborne_flight::division_in_airborne_transit(world, d.id)
                && world.st.prov_air_zone.get(p) == Some(&zone)
                && air_supply_recipient(world, host, CountryId(wing.owner), d.owner, p)
                && crate::transport_planes::transport_planes_in_range(world, host, &wing, p) > 0
            {
                let value = candidates.entry(d.loc).or_default();
                value.0 = value.0.saturating_add(host.division_supply_need(world, d, consumption, hour as u64));
                value.1 += 1;
            }
        }
        let mut targets: Vec<_> = candidates
            .into_iter()
            .filter_map(|(p, (need, units))| {
                let lack = need.saturating_sub(world.supply.get(p as usize).copied().unwrap_or(0)).max(0);
                (lack > 0).then_some((p, lack, lack as f64 / units.max(1) as f64 * world.st.defines.air_supply_priority_factor as f64))
            })
            .collect();
        targets.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        let primary = targets.first().map(|t| t.0);
        for (p, lack, _) in targets {
            let give = budget.min(lack);
            if give == 0 {
                break;
            }
            let expires_hour = hour.saturating_add(world.st.defines.air_supply_expiration_hours);
            deliver_in(
                &mut split_air_supply(world),
                AirSupplyDrop { wing: wing.id, owner: wing.owner, province: p, dropped_hour: hour, expires_hour, supply: give },
            );
            budget -= give;
        }
        // Once a destination was picked the remainder is still cargo in
        // that province. More units can use it during the lifetime; the
        // current day's supply ratio is merely capped by today's demand.
        if budget > 0
            && let Some(p) = primary
            && let Some(drop) =
                world.air.supply_drops.iter_mut().find(|drop| drop.wing == wing.id && drop.dropped_hour == hour && drop.province == p)
        {
            drop.supply = drop.supply.saturating_add(budget);
        }
    }
    world.air.supply_drops.sort_by_key(AirSupplyDrop::key);
}

pub fn state_air_transport(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.air.supply_drops);
    if w.air.supply_drops.windows(2).any(|drops| matches!(drops, [a, b] if a.key() >= b.key()))
        || w.air.supply_drops.iter().any(|drop| {
            drop.owner as usize >= w.st.n_countries
                || drop.province as usize >= w.controller.len()
                || !w.st.is_land(drop.province as usize)
                || drop.supply <= 0
                || drop.dropped_hour > w.day.saturating_mul(24)
                || drop.expires_hour <= drop.dropped_hour
        })
    {
        b.fail("invalid persistent air supply drops");
    }
}
