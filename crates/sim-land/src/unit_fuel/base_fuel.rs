//! Base fuel use per hour for divisions, fleets and ships.
use super::{
    BorrowedDesignFuelKey, DesignFuel, DesignFuelKey, FleetShips, FuelModelKey, FuelRepresentatives, NavalDesignStampMemo,
    OwnedDesignFuelKey, division, naval_design_fuel_with, naval_design_fuel_with_memo, ship_role_class,
};
use crate::LandHost;
use aoww_navy::naval_ship_runtime::{ShipInstance, ShipStatus};
use aoww_world::World;
use aoww_world::types::{Division, Fleet};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Fuel is inferred from actually issued equipment shares. Anonymous legacy
/// equipment uses the current representative's properties without acquiring IDs.
pub fn division_base_fuel_hour(w: &World, host: &dyn LandHost, d: &Division) -> f64 {
    division_base_fuel_hour_with_models(w, host, d, &mut HashMap::new(), &mut BTreeMap::new(), None)
}

pub fn fleet_base_fuel_hour(w: &World, host: &dyn LandHost, f: &Fleet) -> f64 {
    naval_design_fuel_with(w, host, |designs| fleet_base_fuel_hour_with(w, host, f, designs))
}

pub fn naval_ship_base_fuel_hour(w: &World, host: &dyn LandHost, ship: &ShipInstance) -> f64 {
    naval_ship_raw_fuel_hour(w, host, ship) * w.st.defines.supply_routing.navy_fuel_cost_mult as f64
}

/// `naval_ship_base_fuel_hour`, reading the design stamp through the pass's `stamp`.
pub fn naval_ship_base_fuel_hour_memo(w: &World, host: &dyn LandHost, ship: &ShipInstance, stamp: &mut NavalDesignStampMemo) -> f64 {
    naval_design_fuel_with_memo(w, host, stamp, |designs| naval_ship_raw_fuel_hour_with(w, host, ship, designs))
        * w.st.defines.supply_routing.navy_fuel_cost_mult as f64
}

/// Active ships by (runtime fleet, owner) in ship-ID order: (id, role class, live and available).
pub fn fleet_ships(w: &World) -> FleetShips {
    let mut index = FleetShips::new();
    for s in w.naval.runtime.active_ships() {
        let Some(fleet) = s.fleet else {
            continue;
        };
        index.entry((fleet.0, s.owner)).or_default().push((s.id.0, ship_role_class(s), s.hp > 0.0 && s.status == ShipStatus::Available));
    }
    index
}

pub fn division_base_fuel_hour_with_models<'a>(
    w: &'a World,
    host: &dyn LandHost,
    d: &Division,
    models: &mut HashMap<FuelModelKey<'a>, f64>,
    enabled_by_owner: &mut BTreeMap<u16, HashSet<&'a str>>,
    representatives: Option<&mut FuelRepresentatives<'a>>,
) -> f64 {
    division_base_fuel_hour_with_representatives(w, host, d, models, enabled_by_owner, representatives)
}

pub fn division_base_fuel_hour_with_representatives<'a>(
    w: &'a World,
    host: &dyn LandHost,
    d: &Division,
    models: &mut HashMap<FuelModelKey<'a>, f64>,
    enabled_by_owner: &mut BTreeMap<u16, HashSet<&'a str>>,
    representatives: Option<&mut FuelRepresentatives<'a>>,
) -> f64 {
    let fuel = division::division_base_fuel_hour(w, host, d, models, enabled_by_owner, representatives);
    // The `army_fuel_consumption_factor` of the country.
    match w.countries.country_mods.get(d.owner.index()) {
        Some(m) if m.army_fuel_consumption != 0.0 => fuel * (1.0 + f64::from(m.army_fuel_consumption)).max(0.0),
        _ => fuel,
    }
}

/// `designs` memoizes design fuel use within one unchanged world.
pub fn fleet_base_fuel_hour_with(w: &World, host: &dyn LandHost, f: &Fleet, designs: &mut DesignFuel) -> f64 {
    fleet_consumption(w, host, f, designs, None, false)
}

/// Reference ratios only distinguish zero from positive consumption. Every
/// hull, anonymous estimate and applicable multiplier contributes nonnegative
/// fuel, so the first positive cost is enough for that read-only query.
pub(super) fn fleet_consumption(
    w: &World,
    host: &dyn LandHost,
    f: &Fleet,
    designs: &mut DesignFuel,
    shared: Option<&DesignFuel>,
    positive_only: bool,
) -> f64 {
    let mult = w.st.defines.supply_routing.navy_fuel_cost_mult as f64;
    let mut sum = 0.0;
    let mut counts = [0u32; 3];
    if let Some(&id) = w.naval.fleets.get(&f.id) {
        for ship in w.naval.runtime.fleet_active_ships(id).filter(|s| s.owner == f.owner) {
            let k = ship_role_class(ship);
            if let Some(slot) = counts.get_mut(k) {
                *slot += 1;
            }
            if ship.status != ShipStatus::Available {
                continue;
            }
            sum += naval_ship_raw_fuel_hour_cached(w, host, ship, designs, shared);
            if positive_only && sum * mult > 0.0 {
                return sum * mult;
            }
        }
    }
    // Unknown old ships retain explicit anonymous category estimates.
    sum += f.capitals.saturating_sub(counts[0]) as f64 * 2.0
        + f.screens.saturating_sub(counts[1]) as f64
        + f.submarines.saturating_sub(counts[2]) as f64;
    sum * mult
}

pub fn fleet_anonymous_base_fuel_hour(w: &World, f: &Fleet) -> f64 {
    let mut counts = [0u32; 3];
    if let Some(&fleet) = w.naval.fleets.get(&f.id) {
        for s in w.naval.runtime.fleet_active_ships(fleet).filter(|s| s.owner == f.owner) {
            if let Some(slot) = counts.get_mut(ship_role_class(s)) {
                *slot += 1;
            }
        }
    }
    anonymous_fleet_fuel(w, f, counts)
}

pub fn anonymous_fleet_fuel(w: &World, f: &Fleet, counts: [u32; 3]) -> f64 {
    anonymous_fleet_fuel_counts(w, f.capitals, f.screens, f.submarines, counts)
}

pub fn anonymous_fleet_fuel_counts(w: &World, capitals: u32, screens: u32, submarines: u32, counts: [u32; 3]) -> f64 {
    (capitals.saturating_sub(counts[0]) as f64 * 2.0
        + screens.saturating_sub(counts[1]) as f64
        + submarines.saturating_sub(counts[2]) as f64)
        * w.st.defines.supply_routing.navy_fuel_cost_mult as f64
}

pub fn naval_ship_raw_fuel_hour(w: &World, host: &dyn LandHost, ship: &ShipInstance) -> f64 {
    naval_design_fuel_with(w, host, |designs| naval_ship_raw_fuel_hour_with(w, host, ship, designs))
}

pub fn naval_ship_raw_fuel_hour_with(w: &World, host: &dyn LandHost, ship: &ShipInstance, designs: &mut DesignFuel) -> f64 {
    naval_ship_raw_fuel_hour_cached(w, host, ship, designs, None)
}

pub(super) fn naval_ship_raw_fuel_hour_cached(
    w: &World,
    host: &dyn LandHost,
    ship: &ShipInstance,
    designs: &mut DesignFuel,
    shared: Option<&DesignFuel>,
) -> f64 {
    let borrowed = BorrowedDesignFuelKey(
        ship.variant.as_ref().map(|v| v.0.as_str()),
        ship.owner,
        ship.hull.as_str(),
        ship.variant.as_ref().map(|v| v.1.as_str()),
    );
    let key = &borrowed as &dyn DesignFuelKey;
    let base = if let Some(&cached) = shared.and_then(|d| d.0.get(key)).or_else(|| designs.0.get(key)) {
        cached
    } else {
        let resolved = host.resolve_naval_service_design_fuel(w, ship);
        designs.0.insert(
            OwnedDesignFuelKey(borrowed.0.map(str::to_owned), borrowed.1, borrowed.2.to_owned(), borrowed.3.map(str::to_owned)),
            resolved,
        );
        resolved
    };
    base.map_or(0.0, |fuel| aoww_world::state::repair_ship_fuel::ship_fuel_with_modifiers(w, ship, fuel))
}
