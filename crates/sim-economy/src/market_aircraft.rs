//! Exact aircraft market adapters use physical reserve batches and AIR cargo.
use crate::EconomyHost;
use crate::lend_lease::lend_lease_convoy_points;
use crate::lend_lease::{Cargo, LendLeaseShipment};
use crate::lend_lease_aircraft::receive_cargo_aircraft;
use crate::market::purchase_landed;
use crate::{AirWingType, CountryId, EquipmentType, MarketError, World};

/// The same inventory budget serves category and named offers. Grounded
/// raid wings and deployed/carrier wings remain outside the reserve pool.
pub fn market_stock_total(world: &World, seller: CountryId, kind: EquipmentType) -> Option<i64> {
    let c = seller.index();
    if c >= world.st.n_countries {
        return None;
    }
    if let Some(slot) = kind.stock_slot() {
        return Some(world.equipment.stockpiles.get(c).and_then(|s| s.get(slot)).copied().unwrap_or(0).max(0));
    }
    let index = super::super::lend_lease::plane_index(kind)?;
    let pool = [&world.pools.fighters, &world.pools.cas, &world.pools.bombers, &world.pools.transports, &world.pools.scouts]
        .get(index)
        .copied()?;
    let total = i64::from(pool.get(c).copied().unwrap_or(0));
    let role = match index {
        0 => AirWingType::Fighter,
        1 => AirWingType::CAS,
        2 => AirWingType::StrategicBomber,
        4 => AirWingType::Scout,
        _ => AirWingType::Transport,
    };
    let deployed = world.air.wings.iter().filter(|w| w.owner == seller.raw() && w.wing_type == role).map(|w| w.count as i64).sum::<i64>();
    Some(total.saturating_sub(deployed).max(0))
}
pub fn market_air_model_reserve_stock(world: &World, seller: CountryId, kind: EquipmentType, model: u32) -> Result<i64, MarketError> {
    let total = market_stock_total(world, seller, kind).ok_or(MarketError::Invalid)?;
    let Some(stock) = world.air.air_service.aircraft_service.country_stock(seller.raw()) else {
        return Ok(0);
    };
    let mut named = 0i64;
    for (&id, &count) in &stock.named {
        let actual = crate::equipment_inventory::equipment_design_any(world, id).and_then(|d| d.kind).ok_or(MarketError::Invalid)?;
        if super::super::lend_lease::plane_index(actual).is_none() {
            return Err(MarketError::Invalid);
        }
        if actual == kind {
            named = named.checked_add(count as i64).ok_or(MarketError::Invalid)?;
        }
    }
    if named > total {
        return Err(MarketError::Invalid);
    }
    Ok(stock.named.get(&model).copied().unwrap_or(0) as i64)
}
pub fn market_air_model_resolves(world: &World, host: &dyn crate::EconomyEquipmentHost, model: u32) -> bool {
    host.aircraft_inventory(world).resolve_model(model).is_ok_and(|value| value.is_some())
}
pub fn market_model_transport_points(world: &World, kind: EquipmentType, model: u32) -> Result<f64, MarketError> {
    let design = crate::equipment_inventory::equipment_design_any(world, model).ok_or(MarketError::Invalid)?;
    let declared = world.st.equipment.checked_equipment_lend_lease_cost(&design.plan.equipment).map_err(|_| MarketError::Invalid)?;
    let weight = match declared {
        Some(weight) => weight,
        // Engine rule: one base equipment cargo point per physical plane;
        // the loaded global factor already includes the native base weight.
        None if super::super::lend_lease::plane_index(kind).is_some() => 1.0,
        // Engine rule: a train or named-model land family without its own
        // cost ships at its category's convoy cost.
        None if kind == EquipmentType::Train || kind.requires_native_land_model() => return Ok(lend_lease_convoy_points(world, kind, 1)),
        None => return Err(MarketError::Invalid),
    };
    let points = weight * world.st.defines.convoys_per_lend_lease_point as f64;
    if !points.is_finite() || points < 0.0 {
        return Err(MarketError::Invalid);
    }
    Ok(points)
}
/// Select unpromised exact models plus genuine anonymous reserve. The
/// existing cargo draw consumes exactly this budget without substitutions.
pub fn market_generic_aircraft_cargo(world: &World, seller: CountryId, kind: EquipmentType, wanted: i64) -> Cargo {
    let mut cargo = Cargo::default();
    let Some(index) = super::super::lend_lease::plane_index(kind) else {
        return cargo;
    };
    let Some(total) = market_stock_total(world, seller, kind) else {
        return cargo;
    };
    let mut named = 0i64;
    let mut available = Vec::new();
    if let Some(stock) = world.air.air_service.aircraft_service.country_stock(seller.raw()) {
        for (&id, &count) in &stock.named {
            let Some(actual) = crate::equipment_inventory::equipment_design_any(world, id).and_then(|d| d.kind) else {
                return Cargo::default();
            };
            if actual != kind {
                continue;
            }
            let Some(next) = named.checked_add(count as i64) else {
                return Cargo::default();
            };
            named = next;
            let promised = aoww_types::cast::to_i64(
                super::market_committed(&world.commerce.equipment_market, seller, kind as u8, Some(id), None, false).min(count as u64),
            );
            available.push((id, count as i64 - promised));
        }
    }
    if named > total {
        return cargo;
    }
    let anonymous = total - named;
    let free = available.iter().fold(anonymous, |sum, (_, count)| sum.saturating_add(*count));
    let amount = wanted.max(0).min(free);
    if let Some(slot) = cargo.planes.get_mut(index) {
        *slot = amount;
    }
    let mut remaining = (amount - anonymous).max(0);
    for (id, count) in available {
        let taken = count.min(remaining);
        if taken > 0 {
            cargo.aircraft_models.0.insert(id, taken);
            remaining -= taken;
        }
    }
    cargo
}
pub fn receive_exact_market_aircraft(world: &mut World, host: &dyn EconomyHost, mut shipment: LendLeaseShipment, kind: EquipmentType) {
    let Some(index) = super::super::lend_lease::plane_index(kind) else {
        return;
    };
    let before = shipment.aircraft_models.count(shipment.market_model);
    let (accepted, _) = receive_cargo_aircraft(world, host, CountryId(shipment.receiver), &shipment.planes, &shipment.aircraft_models);
    let accepted = accepted.get(index).copied().unwrap_or(0);
    if accepted > 0 {
        shipment.aircraft_models.take_model_subset(shipment.market_model, accepted, before);
        let remaining = before - accepted;
        if remaining == 0 {
            shipment.aircraft_models.0.remove(&shipment.market_model);
        } else {
            shipment.aircraft_models.0.insert(shipment.market_model, remaining);
        }
        if let Some(slot) = shipment.planes.get_mut(index) {
            *slot -= accepted;
        }
        purchase_landed(world, shipment.contract, aoww_types::cast::to_u64(accepted));
    }
    if shipment.planes.get(index).copied().unwrap_or(0) > 0 {
        shipment.market_arrived = true;
        shipment.convoys = 0;
        shipment.sailed = 0;
        shipment.route = Default::default();
        shipment.arrives = world.day;
        world.commerce.lend_lease.lend_lease_shipments.push(shipment);
    }
}
