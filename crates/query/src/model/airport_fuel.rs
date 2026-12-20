//! Read-only airport fuel projection; pending transfers never appear as stored fuel.
use crate::view::airport_fuel::{AirportFuelPanel, AirportFuelView};
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeMap;

pub struct Rules {
    pub air_fuel_budget_key: fn(&World, &aoww_world::types::AirWing) -> (u16, Option<u32>),
    pub airport_planned_fuel_micro: fn(&World, &aoww_world::types::AirWing) -> u64,
    pub airport_fuel_reach: fn(&World) -> Vec<bool>,
    pub airport_fuel_base_valid: fn(&World, CountryId, u32) -> bool,
}

pub fn assemble(w: &World, owner: u16, rules: &Rules) -> AirportFuelPanel {
    if owner as usize >= w.st.n_countries {
        return AirportFuelPanel { owner, ..Default::default() };
    }
    let mut bases = BTreeMap::<u32, AirportFuelView>::new();
    for r in w.logistics.airport_fuel_buffers.iter().filter(|r| r.owner == owner) {
        bases.insert(
            r.province,
            AirportFuelView {
                province: r.province,
                capacity_micro: r.capacity_micro,
                stored_micro: r.stored_micro,
                transferred_micro: r.transferred_micro,
                consumed_micro: r.consumed_micro,
                lost_micro: r.lost_micro,
                last_refill_day: r.last_refill_day,
                ..Default::default()
            },
        );
    }
    let mut wings: Vec<_> =
        w.air.wings.iter().filter(|a| a.owner == owner && !aoww_sim_naval_air::carrier_aircraft::is_carrier_air_wing(w, a.id)).collect();
    wings.sort_by_key(|a| a.id);
    for wing in wings {
        let (_, Some(province)) = (rules.air_fuel_budget_key)(w, wing) else {
            continue;
        };
        let row = bases.entry(province).or_insert_with(|| AirportFuelView { province, ..Default::default() });
        row.planned_fuel_micro = row.planned_fuel_micro.saturating_add((rules.airport_planned_fuel_micro)(w, wing));
    }
    let reachable = (rules.airport_fuel_reach)(w);
    for row in bases.values_mut() {
        row.base_available = (rules.airport_fuel_base_valid)(w, CountryId(owner), row.province);
        row.route_available = reachable.get(row.province as usize).copied().unwrap_or(false);
        row.supply_per_mille = w.logistics.supply_ratio.get(row.province as usize).copied().unwrap_or(0);
        row.refill_pending = row.base_available && row.planned_fuel_micro > row.stored_micro && row.last_refill_day != Some(w.day);
    }
    AirportFuelPanel {
        owner,
        national_available_micro: aoww_types::cast::to_u64(w.pools.fuel.get(owner as usize).copied().unwrap_or(0).max(0))
            .saturating_mul(1_000_000)
            .saturating_sub(w.air.fuel_carry.get(owner as usize).copied().unwrap_or(0) as u64),
        bases: bases.into_values().collect(),
    }
}
