//! Pure own-country logistics projection; foreign stores are never exposed.
use crate::view::logistics::*;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeMap;

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16) -> LogisticsPanel {
    if owner as usize >= w.st.n_countries {
        return LogisticsPanel { owner, ..Default::default() };
    }
    let mut buildings = Vec::new();
    for p in 0..w.controller.len() {
        if w.controller.get(p).copied() != Some(aoww_types::CountryId(owner)) {
            continue;
        }
        let naval = aoww_world::built_naval_base_level(w, aoww_types::cast::to_u32(p));
        let hub = aoww_world::built_supply_hub_level(w, aoww_types::cast::to_u32(p));
        if naval == 0 && hub == 0 {
            continue;
        }
        let extra = w.logistics.logistics_buildings.iter().find(|b| b.province == aoww_types::cast::to_u32(p));
        let Some(state) = aoww_world::state_of_province(w, aoww_types::cast::to_u32(p)).and_then(|s| w.st.states.get(s)).map(|s| s.id)
        else {
            continue;
        };
        buildings.push(LogisticsBuildingView {
            province: aoww_types::cast::to_u32(p),
            state,
            naval_base_built: naval,
            naval_base_working: aoww_world::naval_base_level(w, aoww_types::cast::to_u32(p)),
            hub_built: hub,
            hub_working: aoww_world::supply_hub_level(w, aoww_types::cast::to_u32(p)),
            added_port_levels: extra.map_or(0, |b| b.naval_extra),
            added_hub_levels: extra.map_or(0, |b| b.hub_extra),
        });
    }
    let mut rows = BTreeMap::new();
    for b in w.logistics.unit_fuel_buffers.iter().filter(|b| b.owner == owner) {
        rows.insert(
            (b.branch, b.id),
            UnitFuelView {
                branch: b.branch,
                id: b.id,
                capacity_micro: b.capacity_micro,
                stored_micro: b.stored_micro,
                transferred_micro: b.transferred_micro,
                consumed_micro: b.consumed_micro,
                lost_micro: b.lost_micro,
                transferred_in_micro: b.transferred_in_micro,
                transferred_out_micro: b.transferred_out_micro,
                returned_micro: b.returned_micro,
                last_refill_hour: b.last_refill_hour,
                last_consume_hour: b.last_consume_hour,
                ..Default::default()
            },
        );
    }
    let reach = aoww_sim_naval_air::airport_fuel::airport_fuel_reach(w, bindings.naval_air);
    let alive = w.alive.get(owner as usize).copied().unwrap_or(false);
    for d in w.divisions.iter().filter(|d| d.owner == owner && d.strength > 0 && alive) {
        let base = aoww_sim_land::unit_fuel::base_fuel::division_base_fuel_hour(w, bindings.land, d);
        if base <= 0.0 {
            continue;
        }
        let row = rows.entry((0, d.id)).or_insert_with(|| UnitFuelView { branch: 0, id: d.id, ..Default::default() });
        row.active = true;
        row.province = Some(d.loc);
        row.fuel_per_mille = aoww_sim_land::unit_fuel::ratios::division_fuel_ratio(w, bindings.land, d.id);
        row.requested_hourly_micro = aoww_types::cast::f64_to_u64(
            (base * aoww_sim_land::unit_fuel::activity::division_fuel_activity(w, bindings.land, d) * 1e6)
                .round()
                .clamp(0.0, u64::MAX as f64),
        );
        let holder = w.controller.get(d.loc as usize).copied().unwrap_or(aoww_types::CountryId(aoww_types::NONE));
        row.route_available = reach.get(d.loc as usize).copied().unwrap_or(false)
            && !aoww_sim_naval_air::naval_invasion::division_at_sea(w, d.id)
            && (holder == owner || holder != aoww_types::NONE && aoww_world::is_ally(w, holder.raw(), owner));
        row.supply_per_mille = w.logistics.supply_ratio.get(d.loc as usize).copied().unwrap_or(0);
    }
    for f in w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == owner && alive) {
        let base = aoww_sim_land::unit_fuel::base_fuel::fleet_base_fuel_hour(w, bindings.land, f);
        if base <= 0.0 {
            continue;
        }
        let row = rows.entry((1, f.id)).or_insert_with(|| UnitFuelView { branch: 1, id: f.id, ..Default::default() });
        let dock = aoww_sim_land::unit_fuel::buffers::fleet_physical_fuel_port(w, bindings.land, f);
        row.active = true;
        row.province = w
            .naval
            .fleets
            .get(&f.id)
            .and_then(|id| w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id.0).and_then(|r| r.province()))
            .or(dock);
        row.fuel_per_mille = aoww_sim_land::unit_fuel::ratios::fleet_fuel_ratio(w, bindings.land, f.id);
        row.requested_hourly_micro = aoww_types::cast::f64_to_u64(
            (base * aoww_sim_land::unit_fuel::activity::fleet_fuel_activity(w, bindings.land, f) * 1e6).round().clamp(0.0, u64::MAX as f64),
        );
        row.route_available = dock.is_some_and(|p| {
            reach.get(p as usize).copied().unwrap_or(false)
                && aoww_sim_naval_air::naval_construction::work_orders::naval_port_capacity(w, bindings.naval_air, CountryId(owner), p) > 0
        });
        row.supply_per_mille =
            if row.route_available { dock.and_then(|p| w.logistics.supply_ratio.get(p as usize)).copied().unwrap_or(0) } else { 0 };
    }
    let ship_fuel = w
        .logistics
        .repair_ship_fuel
        .iter()
        .filter(|b| b.owner == owner)
        .map(|b| {
            // A captured hull may retain the old payer's historical counters. Its
            // current location, phase and tank belong only to its present owner.
            let active = w.alive.get(owner as usize) == Some(&true)
                && w.naval.runtime.ship(aoww_navy::naval_ship_runtime::ShipId(b.ship)).is_some_and(|s| {
                    s.owner == owner && s.hp > 0.0 && s.status != aoww_navy::naval_ship_runtime::ShipStatus::Sunk && s.fleet.is_none()
                });
            let voyage = active.then(|| w.naval.repair_returns.get(&b.ship)).flatten().filter(|r| r.owner == owner);
            let dock = active.then(|| aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port(w, b.ship)).flatten();
            let province = active
                .then(|| aoww_sim_naval_air::naval_transfer_voyages::naval_transfer_position(w, b.ship))
                .flatten()
                .and_then(|cursor| cursor.province())
                .or(dock);
            let route_available = dock.is_some_and(|p| {
                reach.get(p as usize).copied().unwrap_or(false)
                    && aoww_sim_naval_air::air_navy::is_port_of(w, bindings.naval_air, p as usize, CountryId(owner))
            });
            ShipFuelView {
                ship: b.ship,
                province,
                phase: voyage.map(|r| r.phase),
                capacity_micro: b.capacity_micro,
                stored_micro: b.stored_micro,
                transferred_micro: b.transferred_micro,
                consumed_micro: b.consumed_micro,
                lost_micro: b.lost_micro,
                transferred_in_micro: b.transferred_in_micro,
                transferred_out_micro: b.transferred_out_micro,
                returned_micro: b.returned_micro,
                last_refill_hour: b.last_refill_hour,
                last_consume_hour: b.last_consume_hour,
                fuel_per_mille: if active {
                    aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(w, bindings.naval_air, b.ship)
                } else {
                    None
                },
                active,
                route_available,
                supply_per_mille: if route_available {
                    dock.and_then(|p| w.logistics.supply_ratio.get(p as usize)).copied().unwrap_or(0)
                } else {
                    0
                },
            }
        })
        .collect();
    LogisticsPanel {
        owner,
        national_available_micro: aoww_types::cast::to_u64(w.pools.fuel.get(owner as usize).copied().unwrap_or(0).max(0))
            .saturating_mul(1_000_000)
            .saturating_sub(w.air.fuel_carry.get(owner as usize).copied().unwrap_or(0) as u64),
        buildings,
        fuel: rows.into_values().collect(),
        ship_fuel,
    }
}
