//! Exact physical LAND/AIR/train models; model zero keeps category behavior.
//! Quotes and cargo retain their immutable physical model across trade and saving.
//! Engine rule (docs/economy-supply.md#market): an offer either draws on the
//! seller's own stock or, flagged `captured`, on its captured land stock.
use super::equipment_inventory::{BatchModel, EquipmentLots};
use super::lend_lease::{Cargo, LendLeaseShipment};
use super::market::{MARKET_CAPTURED_PRICE_FACTOR, MarketError, MarketOffer, PurchaseContract, market_kind, market_model_kind};
use super::{CountryId, EquipmentMarketState, EquipmentType, World, equipment_designs};
use crate::EconomyHost;
use crate::lend_lease::convoys_for_lend_lease;
use crate::lend_lease::dispatch_shipment;
use crate::lend_lease::ship_cargo;
use crate::lend_lease_aircraft::cargo_aircraft_batch_properties_valid;
use crate::market::buy_from_market;
use crate::market::check_purchase;
use crate::market::has_market_access_with;
use crate::market::market_unit_price;
use crate::market::purchase_landed;
use crate::market::seller_accepts;
use crate::market::set_market_offer;
#[path = "market_aircraft.rs"]
pub mod aircraft;

pub fn market_committed(
    market: &EquipmentMarketState,
    seller: CountryId,
    kind: u8,
    model: Option<u32>,
    except_offer: Option<u32>,
    captured: bool,
) -> u64 {
    market
        .equipment_offers
        .iter()
        .filter(|o| {
            o.seller == seller.raw()
                && o.kind == kind
                && o.captured == captured
                && model.is_none_or(|m| m == o.model)
                && except_offer != Some(o.model)
        })
        .map(|o| o.amount as u64)
        .chain(
            market
                .purchase_contracts
                .iter()
                .filter(|p| p.seller == seller.raw() && p.kind == kind && p.captured == captured && model.is_none_or(|m| m == p.model))
                .map(|p| p.remaining as u64),
        )
        .sum()
}

pub fn has_exact_market_commitments(market: &EquipmentMarketState, seller: CountryId, kind: u8) -> bool {
    market.equipment_offers.iter().any(|o| o.seller == seller.raw() && o.kind == kind && o.model > 0 && !o.captured)
        || market
            .purchase_contracts
            .iter()
            .any(|p| p.seller == seller.raw() && p.kind == kind && p.model > 0 && !p.captured && p.remaining > 0)
}

fn market_physical_model<'w>(
    world: &'w World,
    host: &dyn EconomyHost,
    kind: u8,
    model: u32,
    captured: bool,
) -> Result<&'w equipment_designs::EquipmentDesign, MarketError> {
    // Captured stock exists only for land slots.
    let category = market_model_kind(kind)
        .filter(|k| {
            k.stock_slot().is_some()
                || (!captured && (super::lend_lease::plane_index(*k).is_some() || *k == EquipmentType::Train || k.is_missile()))
        })
        .ok_or(MarketError::Invalid)?;
    let design = crate::equipment_inventory::equipment_design_any(world, model).ok_or(MarketError::Invalid)?;
    if model == 0
        || design.kind != Some(category)
        || !design.plan.complete
        || design.plan.ic_cost <= 0
        || design.mio_equipment_bonus.values().any(|n| !n.is_finite())
    {
        return Err(MarketError::Invalid);
    }
    if super::lend_lease::plane_index(category).is_some()
        && (!aircraft::market_air_model_resolves(world, host, model)
            || aircraft::market_model_transport_points(world, category, model).is_err())
    {
        return Err(MarketError::Invalid);
    }
    // A missile ships as its declared lend-lease cargo; one that declares none cannot sail.
    if category.is_missile()
        && (!aoww_world::shared_reads::missile_model_valid_of(&world.st, &world.equipment, model)
            || crate::lend_lease_missiles::missile_lend_lease_convoy_points(world, model, 1).is_none())
    {
        return Err(MarketError::Invalid);
    }
    Ok(design)
}

/// Missiles of `kind` a country holds, over all its models.
fn missile_pool_total(world: &World, seller: CountryId, kind: EquipmentType) -> Option<i64> {
    let stock = world.strategic.missile_stock.get(seller.index())?;
    Some(
        stock
            .iter()
            .filter(|&(&id, _)| crate::equipment_inventory::equipment_design_any(world, id).and_then(|d| d.kind) == Some(kind))
            .map(|(_, &n)| i64::from(n))
            .sum(),
    )
}

/// Missile pieces in a shipment.
fn missile_count(s: &LendLeaseShipment) -> i64 {
    s.missile_models.0.values().map(|&n| n.max(0)).sum()
}

/// Engine rule (docs/economy-supply.md#market): captured army stock with no
/// model (model 0, captured) trades as its category, in the kinds the
/// category market already carries; it stays anonymous on both sides.
pub fn anonymous_captured_kind(kind: u8) -> Option<EquipmentType> {
    market_kind(kind).filter(|k| k.stock_slot().is_some())
}

/// Captured pieces of `kind` that no named lot accounts for.
fn anonymous_captured_stock(w: &World, seller: CountryId, kind: EquipmentType) -> Result<i64, MarketError> {
    let slot = kind.stock_slot().ok_or(MarketError::Invalid)?;
    let c = seller.index();
    let total = *w.equipment.captured.get(c).and_then(|v| v.get(slot)).ok_or(MarketError::Invalid)?;
    let lots = w.equipment.named_inventory.captured.get(c).ok_or(MarketError::Invalid)?;
    let named = lots.0.iter().try_fold(0i64, |sum, (&id, &n)| {
        let same =
            crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind).and_then(EquipmentType::stock_slot) == Some(slot);
        if same { sum.checked_add(n.max(0)) } else { Some(sum) }
    });
    let anonymous = total.checked_sub(named.ok_or(MarketError::Invalid)?).ok_or(MarketError::Invalid)?;
    if anonymous < 0 {
        return Err(MarketError::Invalid);
    }
    Ok(anonymous)
}

/// An offer or contract names a pool the market can carry.
fn pool_valid(world: &World, host: &dyn EconomyHost, kind: u8, model: u32, captured: bool) -> bool {
    if model == 0 {
        return captured && anonymous_captured_kind(kind).is_some();
    }
    market_physical_model(world, host, kind, model, captured).is_ok()
}

/// The pool an offer draws on: own stock (land, spare aircraft, trains)
/// or captured land stock.
pub fn market_pool_total(world: &World, seller: CountryId, kind: EquipmentType, captured: bool) -> Option<i64> {
    let c = seller.index();
    if c >= world.st.n_countries {
        return None;
    }
    if captured {
        return kind.stock_slot().and_then(|slot| world.equipment.captured.get(c)?.get(slot).map(|&v| v.max(0)));
    }
    if kind == EquipmentType::Train {
        return world.equipment.train_stockpiles.get(c).map(|&v| v.max(0));
    }
    if kind.is_missile() {
        return missile_pool_total(world, seller, kind);
    }
    aircraft::market_stock_total(world, seller, kind)
}

/// An existing foreign/retired physical design is resolved globally. No
/// domestic design, license, MIO assignment or manufacturing permission is created.
pub fn market_pool_stock(
    w: &World,
    host: &dyn EconomyHost,
    seller: CountryId,
    kind: u8,
    model: u32,
    captured: bool,
) -> Result<i64, MarketError> {
    if model == 0 {
        let kind = anonymous_captured_kind(kind).filter(|_| captured).ok_or(MarketError::Invalid)?;
        return anonymous_captured_stock(w, seller, kind);
    }
    let design = market_physical_model(w, host, kind, model, captured)?;
    let c = seller.index();
    let design_kind = design.kind.ok_or(MarketError::Invalid)?;
    if super::lend_lease::plane_index(design_kind).is_some() {
        return aircraft::market_air_model_reserve_stock(w, seller, design_kind, model);
    }
    if design_kind.is_missile() {
        return Ok(i64::from(aoww_world::shared_reads::missile_stock_count(&w.strategic.missile_stock, seller, model)));
    }
    if design.kind == Some(EquipmentType::Train) {
        let lots = w.logistics.train_inventory.get(c).ok_or(MarketError::Invalid)?;
        let total = *w.equipment.train_stockpiles.get(c).ok_or(MarketError::Invalid)?;
        let count = lots.count(model);
        if count < 0 || count > total {
            return Err(MarketError::Invalid);
        }
        return Ok(count);
    }
    let slot = design.kind.and_then(EquipmentType::stock_slot).ok_or(MarketError::Invalid)?;
    let (lots, totals) = if captured {
        (w.equipment.named_inventory.captured.get(c), w.equipment.captured.get(c))
    } else {
        (w.equipment.named_inventory.stock.get(c), w.equipment.stockpiles.get(c))
    };
    let lots = lots.ok_or(MarketError::Invalid)?;
    let total = *totals.ok_or(MarketError::Invalid)?.get(slot).ok_or(MarketError::Invalid)?;
    let count = lots.count(model);
    if count < 0 || count > total || !lots.origins_valid(Some(w.st.n_countries)) {
        return Err(MarketError::Invalid);
    }
    // A panel asks once per own model. Validate the selected stock pool,
    // rather than scanning every country's units and cargo for each row.
    let named = lots
        .0
        .iter()
        .try_fold(0i64, |sum, (&id, &n)| {
            if n < 0 {
                return None;
            }
            let physical = crate::equipment_inventory::equipment_design_any(w, id)?;
            if physical.kind.and_then(EquipmentType::stock_slot) == Some(slot) { sum.checked_add(n) } else { Some(sum) }
        })
        .ok_or(MarketError::Invalid)?;
    if named > total {
        return Err(MarketError::Invalid);
    }
    Ok(count)
}

#[cfg(any(test, feature = "test-support"))]
pub fn market_model_unit_price(w: &World, host: &dyn EconomyHost, kind: u8, model: u32, price: u8) -> Result<u32, MarketError> {
    market_pool_unit_price(w, host, kind, model, price, false)
}

pub fn market_pool_unit_price(
    w: &World,
    host: &dyn EconomyHost,
    kind: u8,
    model: u32,
    price: u8,
    captured: bool,
) -> Result<u32, MarketError> {
    if price > 2 {
        return Err(MarketError::Invalid);
    }
    if model == 0 {
        if !captured {
            return market_kind(kind).is_some().then(|| market_unit_price(w, kind, price)).ok_or(MarketError::Invalid);
        }
        anonymous_captured_kind(kind).ok_or(MarketError::Invalid)?;
        let quote = (f64::from(market_unit_price(w, kind, price)) * MARKET_CAPTURED_PRICE_FACTOR).round().max(1.0);
        return Ok(aoww_types::cast::f64_to_u32(quote.min(u32::MAX as f64)));
    }
    let design = market_physical_model(w, host, kind, model, captured)?;
    let d = &w.st.defines;
    let level = [d.market_low_price as f64, 1.0, d.market_high_price as f64].get(price as usize).copied().ok_or(MarketError::Invalid)?;
    // Engine rule: captured stock fits only foreign-equipment templates.
    let factor = if captured { MARKET_CAPTURED_PRICE_FACTOR } else { 1.0 };
    // effective_ic_cost is already hundredths of IC and includes the
    // design's immutable equipment bonuses exactly once, not a live buyer MIO.
    let quote = (design.effective_ic_cost() as f64 * d.market_ic_to_cic as f64 * level * factor).round();
    if !quote.is_finite() || quote < 1.0 || quote > u32::MAX as f64 {
        return Err(MarketError::Invalid);
    }
    Ok(aoww_types::cast::f64_to_u32(quote))
}

pub fn check_market_pool_offer(
    w: &World,
    host: &dyn EconomyHost,
    seller: CountryId,
    kind: u8,
    model: u32,
    amount: u32,
    price: u8,
    captured: bool,
) -> Result<(), MarketError> {
    if model == 0 && !captured {
        return Err(MarketError::Invalid);
    }
    let category = market_model_kind(kind).ok_or(MarketError::Invalid)?;
    if w.alive.get(seller.index()) != Some(&true) || price > 2 {
        return Err(MarketError::Invalid);
    }
    if amount == 0 {
        return Ok(());
    }
    market_pool_unit_price(w, host, kind, model, price, captured)?;
    let have = u64::try_from(market_pool_stock(w, host, seller, kind, model, captured)?).unwrap_or(0);
    let model_committed = market_committed(&w.commerce.equipment_market, seller, kind, Some(model), Some(model), captured);
    let total_committed = market_committed(&w.commerce.equipment_market, seller, kind, None, Some(model), captured);
    let total = u64::try_from(market_pool_total(w, seller, category, captured).ok_or(MarketError::Invalid)?).unwrap_or(0);
    if model_committed.saturating_add(amount as u64) > have || total_committed.saturating_add(amount as u64) > total {
        return Err(MarketError::NothingForSale);
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_market_model_offer(
    w: &mut World,
    host: &dyn EconomyHost,
    seller: CountryId,
    kind: u8,
    model: u32,
    amount: u32,
    price: u8,
) -> Result<(), MarketError> {
    set_market_pool_offer(w, host, seller, kind, model, amount, price, false)
}

#[allow(clippy::too_many_arguments)]
pub fn check_pool_purchase(
    w: &World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    kind: u8,
    model: u32,
    amount: u32,
    factories: u8,
    captured: bool,
) -> Result<(), MarketError> {
    if model == 0 && !captured {
        return check_purchase(w, host, buyer, seller, kind, amount, factories);
    }
    let n = w.st.n_countries;
    if buyer == seller || buyer.index() >= n || seller.index() >= n || amount == 0 {
        return Err(MarketError::Invalid);
    }
    if !has_market_access_with(w, host, buyer.raw(), seller.raw()) {
        return Err(MarketError::NoAccess);
    }
    let offer = w
        .commerce
        .equipment_market
        .equipment_offers
        .iter()
        .find(|o| o.key() == (seller.raw(), kind, model, captured))
        .ok_or(MarketError::NothingForSale)?;
    market_pool_unit_price(w, host, kind, model, offer.price, captured)?;
    let have = u64::try_from(market_pool_stock(w, host, seller, kind, model, captured)?).unwrap_or(0);
    let total = u64::try_from(
        market_pool_total(w, seller, market_model_kind(kind).ok_or(MarketError::Invalid)?, captured).ok_or(MarketError::Invalid)?,
    )
    .unwrap_or(0);
    let promised: u64 = w
        .commerce
        .equipment_market
        .purchase_contracts
        .iter()
        .filter(|p| (p.seller, p.kind, p.model, p.captured) == (seller.raw(), kind, model, captured))
        .map(|p| p.remaining as u64)
        .sum();
    if amount > offer.amount
        || promised.saturating_add(amount as u64) > have
        || market_committed(&w.commerce.equipment_market, seller, kind, None, None, captured) > total
    {
        return Err(MarketError::NothingForSale);
    }
    if factories == 0
        || factories as u32 > w.st.defines.market_max_factories
        || crate::trade::free_civ_factories(w, host, buyer.raw()) < factories as i64
    {
        return Err(MarketError::Factories);
    }
    if !seller_accepts(w, host, seller, buyer) {
        return Err(MarketError::Refused);
    }
    if super::market::next_purchase_id(&w.commerce).is_none()
        || w.day.checked_add(w.st.defines.market_delivery_days.max(1)).is_none()
        || (amount as u64 * market_pool_unit_price(w, host, kind, model, offer.price, captured)? as u64) > i64::MAX as u64
    {
        return Err(MarketError::Invalid);
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
pub fn market_model_stock(w: &World, host: &dyn EconomyHost, seller: CountryId, kind: u8, model: u32) -> Result<i64, MarketError> {
    market_pool_stock(w, host, seller, kind, model, false)
}

pub fn set_market_pool_offer(
    w: &mut World,
    host: &dyn EconomyHost,
    seller: CountryId,
    kind: u8,
    model: u32,
    amount: u32,
    price: u8,
    captured: bool,
) -> Result<(), MarketError> {
    if model == 0 && !captured {
        return set_market_offer(w, host, seller, kind, amount, price).then_some(()).ok_or(MarketError::Invalid);
    }
    crate::market_models::check_market_pool_offer(w, host, seller, kind, model, amount, price, captured)?;
    let key = (seller.raw(), kind, model, captured);
    let offer = MarketOffer { seller: seller.raw(), kind, model, amount, price, captured };
    match (w.commerce.equipment_market.equipment_offers.binary_search_by_key(&key, MarketOffer::key), amount) {
        (Ok(i), 0) => {
            w.commerce.equipment_market.equipment_offers.remove(i);
        }
        (Ok(i), _) => {
            if let Some(slot) = w.commerce.equipment_market.equipment_offers.get_mut(i) {
                *slot = offer;
            }
        }
        (Err(_), 0) => {}
        (Err(i), _) => w.commerce.equipment_market.equipment_offers.insert(i, offer),
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
pub fn buy_model_from_market(
    w: &mut World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    kind: u8,
    model: u32,
    amount: u32,
    factories: u8,
) -> Result<u32, MarketError> {
    buy_pool_from_market(w, host, buyer, seller, kind, model, amount, factories, false)
}

#[allow(clippy::too_many_arguments)]
pub fn buy_pool_from_market(
    w: &mut World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    kind: u8,
    model: u32,
    amount: u32,
    factories: u8,
    captured: bool,
) -> Result<u32, MarketError> {
    if model == 0 && !captured {
        return buy_from_market(w, host, buyer, seller, kind, amount, factories);
    }
    crate::market_models::check_pool_purchase(w, host, buyer, seller, kind, model, amount, factories, captured)?;
    let id = super::market::next_purchase_id(&w.commerce).ok_or(MarketError::Invalid)?;
    let index = w
        .commerce
        .equipment_market
        .equipment_offers
        .iter()
        .position(|o| o.key() == (seller.raw(), kind, model, captured))
        .ok_or(MarketError::NothingForSale)?;
    let offer_price = w.commerce.equipment_market.equipment_offers.get(index).ok_or(MarketError::NothingForSale)?.price;
    let unit_price = crate::market_models::market_pool_unit_price(w, host, kind, model, offer_price, captured)?;
    let next_delivery = w.day.checked_add(w.st.defines.market_delivery_days.max(1)).ok_or(MarketError::Invalid)?;
    let remove_offer = {
        let offer = w.commerce.equipment_market.equipment_offers.get_mut(index).ok_or(MarketError::NothingForSale)?;
        offer.amount -= amount;
        offer.amount == 0
    };
    if remove_offer {
        w.commerce.equipment_market.equipment_offers.remove(index);
    }
    w.commerce.equipment_market.purchase_contracts.push(PurchaseContract {
        id,
        seller: seller.raw(),
        buyer: buyer.raw(),
        kind,
        model,
        remaining: amount,
        unit_price,
        factories,
        paid: 0,
        next_delivery,
        delivered: 0,
        since: w.day,
        tracked_shipped: 0,
        tracked_sunk: 0,
        captured,
    });
    Ok(id)
}

pub fn exact_market_generic_offer_fits(world: &World, seller: CountryId, kind: u8, amount: u32) -> bool {
    if !has_exact_market_commitments(&world.commerce.equipment_market, seller, kind) {
        return true;
    }
    let Some(total) = market_kind(kind).and_then(|kind| aircraft::market_stock_total(world, seller, kind)) else {
        return false;
    };
    market_committed(&world.commerce.equipment_market, seller, kind, None, Some(0), false).saturating_add(u64::from(amount))
        <= u64::try_from(total).unwrap_or(0)
}

pub fn exact_market_generic_purchase_fits(world: &World, seller: CountryId, kind: u8) -> bool {
    !has_exact_market_commitments(&world.commerce.equipment_market, seller, kind)
        || market_kind(kind).and_then(|k| aircraft::market_stock_total(world, seller, k)).is_some_and(|total| {
            market_committed(&world.commerce.equipment_market, seller, kind, None, None, false) <= u64::try_from(total).unwrap_or(0)
        })
}

/// Protect exact commitments when the old category delivery draws stock.
/// Choose only unreserved named pieces; residual generic draw is bounded
/// by anonymous stock, so ship_cargo cannot substitute a reserved model.
pub fn market_generic_land_cargo(world: &World, seller: CountryId, kind: EquipmentType, wanted: i64) -> Cargo {
    let mut cargo = Cargo::default();
    let Some(slot) = kind.stock_slot() else { return cargo };
    let Some(source) = world.equipment.named_inventory.stock.get(seller.index()) else { return cargo };
    let mut named_total = 0i64;
    let mut available = Vec::new();
    for (&id, &count) in &source.0 {
        if crate::equipment_inventory::equipment_design_any(world, id).and_then(|d| d.kind) != Some(kind) {
            continue;
        }
        named_total += count;
        let reserved = aoww_types::cast::to_i64(
            market_committed(&world.commerce.equipment_market, seller, kind as u8, Some(id), None, false)
                .min(aoww_types::cast::to_u64(count.max(0))),
        );
        available.push((id, count.saturating_sub(reserved).max(0)));
    }
    let stockpile = world.equipment.stockpiles.get(seller.index()).and_then(|s| s.get(slot)).copied().unwrap_or(0);
    let anonymous = (stockpile - named_total).max(0);
    let have = available.iter().fold(anonymous, |n, (_, count)| n.saturating_add(*count));
    let n = wanted.max(0).min(have);
    if let Some(dst) = cargo.land.get_mut(slot) {
        *dst = n;
    }
    let mut needed_named = (n - anonymous).max(0);
    for (id, count) in available {
        let take = count.min(needed_named);
        if take > 0 {
            cargo.models.0.insert(id, take);
            needed_named -= take;
        }
    }
    cargo
}

pub fn deliver_exact_market_purchase(world: &mut World, host: &dyn EconomyHost, index: usize) {
    let Some(p) = world.commerce.equipment_market.purchase_contracts.get(index).cloned() else { return };
    let Ok(have) = crate::market_models::market_pool_stock(world, host, CountryId(p.seller), p.kind, p.model, p.captured) else {
        return;
    };
    let Some(kind) = market_model_kind(p.kind) else { return };
    if p.unit_price == 0 {
        return;
    }
    let mut amount = (p.paid / p.unit_price as i64).min(p.remaining as i64).min(have);
    if amount <= 0 {
        return;
    }
    let points = if p.model == 0 {
        Ok(crate::lend_lease::lend_lease_convoy_points(world, kind, 1))
    } else if kind.is_missile() {
        crate::lend_lease_missiles::missile_lend_lease_convoy_points(world, p.model, 1).ok_or(MarketError::Invalid)
    } else {
        aircraft::market_model_transport_points(world, kind, p.model)
    };
    let Ok(points) = points else {
        return;
    };
    let sea = if crate::trade::land_connected(world, p.buyer, p.seller) {
        None
    } else {
        let Some(route) = crate::trade::sea_trade_route(world, host, CountryId(p.buyer), CountryId(p.seller)) else { return };
        let free = convoys_for_lend_lease(world, host, CountryId(p.buyer)).floor().max(0.0);
        if points > 0.0 {
            amount = amount.min(aoww_types::cast::f64_to_i64((free / points).floor().min(i64::MAX as f64)));
        }
        if amount <= 0 {
            return;
        }
        Some((route, aoww_types::cast::f64_to_u32((amount as f64 * points).ceil().min(free))))
    };
    let Some(shipped) = u64::try_from(amount).ok().and_then(|n| p.tracked_shipped.checked_add(n)) else { return };
    if p.captured || kind == EquipmentType::Train || kind.is_missile() {
        let Some(shipment) = take_special_market_cargo(world, host, &p, kind, amount) else { return };
        let Some(c) = world.commerce.equipment_market.purchase_contracts.get_mut(index) else { return };
        c.paid -= amount * p.unit_price as i64;
        c.remaining -= aoww_types::cast::to_u32(amount);
        c.tracked_shipped = shipped;
        dispatch_shipment(world, host, shipment, sea);
        return;
    }
    let mut cargo = Cargo::default();
    if let Some(slot) = kind.stock_slot() {
        if let Some(dst) = cargo.land.get_mut(slot) {
            *dst = amount;
        }
        cargo.models.0.insert(p.model, amount);
    } else if let Some(slot) = super::lend_lease::plane_index(kind) {
        if let Some(dst) = cargo.planes.get_mut(slot) {
            *dst = amount;
        }
        cargo.aircraft_models.0.insert(p.model, amount);
    } else {
        return;
    }
    cargo.market_model = p.model;
    if let Some(c) = world.commerce.equipment_market.purchase_contracts.get_mut(index) {
        c.paid -= amount * p.unit_price as i64;
        c.remaining -= aoww_types::cast::to_u32(amount);
        c.tracked_shipped = shipped;
    }
    ship_cargo(world, host, p.seller, p.buyer, cargo, sea, p.id);
}

/// Trains, missiles and captured land stock leave the seller's own pools here;
/// the ordinary cargo draw only knows its own land stock and spare aircraft.
fn take_special_market_cargo(
    world: &mut World,
    host: &dyn EconomyHost,
    p: &PurchaseContract,
    kind: EquipmentType,
    amount: i64,
) -> Option<LendLeaseShipment> {
    let mut shipment = LendLeaseShipment {
        sender: p.seller,
        receiver: p.buyer,
        contract: p.id,
        market_tracking: true,
        market_model: p.model,
        market_captured: p.captured,
        autonomy_days: world.st.defines.lend_lease_delivery_days,
        ..Default::default()
    };
    let s = p.seller as usize;
    if kind == EquipmentType::Train {
        let (n, lots) = host.take_train_model_stock(world, CountryId(p.seller), p.model, amount).ok()?;
        if n != amount {
            host.put_train_stock(world, CountryId(p.seller), n, lots).ok()?;
            return None;
        }
        shipment.trains = n;
        shipment.train_models = lots;
    } else if kind.is_missile() {
        // The lend-lease missile draw: the lots keep their provenance chain, now ending at the buyer.
        let mut wanted = EquipmentLots::default();
        wanted.0.insert(p.model, amount);
        let (models, origins) = crate::lend_lease_missiles::draw_cargo_missiles(world, CountryId(p.seller), CountryId(p.buyer), &wanted);
        if models.count(p.model) != amount {
            return None; // market_pool_stock was checked first, so the draw is whole.
        }
        shipment.missile_models = models;
        shipment.missile_origins = origins;
    } else if p.model == 0 {
        let slot = kind.stock_slot()?;
        if anonymous_captured_stock(world, CountryId(p.seller), kind).ok()? < amount {
            return None;
        }
        *world.equipment.captured.get_mut(s)?.get_mut(slot)? -= amount;
        *shipment.land.get_mut(slot)? = amount;
    } else {
        let slot = kind.stock_slot()?;
        let before = world.equipment.named_inventory.captured.get(s)?.count(p.model);
        let cap_val = world.equipment.captured.get(s)?.get(slot).copied()?;
        if before < amount || cap_val < amount {
            return None;
        }
        let inv = world.equipment.named_inventory.captured.get_mut(s)?;
        let moved = inv.take_model_subset(p.model, amount, before);
        if before == amount {
            inv.0.remove(&p.model);
        } else {
            inv.0.insert(p.model, before - amount);
        }
        *world.equipment.captured.get_mut(s)?.get_mut(slot)? -= amount;
        *shipment.land.get_mut(slot)? = amount;
        shipment.models = moved;
    }
    Some(shipment)
}

/// Bought anonymous captured stock stays anonymous captured stock; what the
/// warehouse cannot count waits on shore.
fn receive_anonymous_captured(world: &mut World, s: LendLeaseShipment) {
    let (mut econ, read) = crate::world_view::split(world);
    receive_anonymous_captured_in(&mut econ, &read, s)
}

fn receive_anonymous_captured_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    mut s: LendLeaseShipment,
) {
    let Some(held) = econ.equipment.captured.get_mut(s.receiver as usize) else { return };
    let mut landed = 0u64;
    for (have, cargo) in held.iter_mut().zip(s.land.iter_mut()) {
        let accepted = (*cargo).max(0).min(i64::MAX - *have);
        *have += accepted;
        *cargo -= accepted;
        landed += aoww_types::cast::to_u64(accepted);
    }
    crate::market::purchase_landed_in(econ, s.contract, landed);
    if s.land.iter().any(|&n| n > 0) {
        hold_market_shipment_in(econ, read, s);
    }
}

/// Exact market cargo that cannot be stored yet waits on shore.
fn hold_market_shipment(world: &mut World, s: LendLeaseShipment) {
    let (mut econ, read) = crate::world_view::split(world);
    hold_market_shipment_in(&mut econ, &read, s)
}

fn hold_market_shipment_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    mut s: LendLeaseShipment,
) {
    s.market_arrived = true;
    s.convoys = 0;
    s.sailed = 0;
    s.route = Default::default();
    s.arrives = read.day;
    econ.commerce.lend_lease.lend_lease_shipments.push(s);
}

/// Called after the existing sea-survival calculation, or directly for
/// land delivery. Leftovers become shore-pending cargo, independent of a
/// still-existing contract. The cleared convoy counters prevent repeated
/// sinking and release the buyer's real convoys while warehouse space is full.
pub fn receive_exact_market_shipment(world: &mut World, host: &dyn EconomyHost, mut s: LendLeaseShipment) {
    if !exact_market_shipment_valid(world, host, &s) {
        return;
    }
    let receiver = s.receiver as usize;
    if s.market_model == 0 {
        if !world.alive.get(receiver).copied().unwrap_or(false) || world.wars.at_war(s.sender, s.receiver) {
            return;
        }
        receive_anonymous_captured(world, s);
        return;
    }
    let Some(kind) = crate::equipment_inventory::equipment_design_any(world, s.market_model).and_then(|d| d.kind) else { return };
    if !world.alive.get(receiver).copied().unwrap_or(false) || world.wars.at_war(s.sender, s.receiver) {
        return;
    }
    if super::lend_lease::plane_index(kind).is_some() {
        aircraft::receive_exact_market_aircraft(world, host, s, kind);
        return;
    }
    if kind.is_missile() {
        let (landed, _) =
            crate::lend_lease_missiles::receive_cargo_missiles(world, host, CountryId(s.receiver), &s.missile_models, &s.missile_origins);
        purchase_landed(world, s.contract, landed.iter().map(|&(_, n)| n).sum());
        return;
    }
    if kind == EquipmentType::Train {
        let n = s.trains;
        if n > 0 && host.put_train_stock(world, CountryId(s.receiver), n, s.train_models.clone()).is_err() {
            hold_market_shipment(world, s);
            return;
        }
        purchase_landed(world, s.contract, aoww_types::cast::to_u64(n.max(0)));
        return;
    }
    let Some(slot) = kind.stock_slot() else { return };
    let before = s.models.count(s.market_model);
    // Engine rule: bought captured stock stays captured stock.
    let held = if s.market_captured {
        world.equipment.captured.get(receiver).and_then(|v| v.get(slot)).copied().unwrap_or(0)
    } else {
        world.equipment.stockpiles.get(receiver).and_then(|v| v.get(slot)).copied().unwrap_or(0)
    };
    let accepted = before.min(i64::MAX - held);
    if accepted > 0 {
        let moved = s.models.take_model_subset(s.market_model, accepted, before);
        let left = before - accepted;
        if left == 0 {
            s.models.0.remove(&s.market_model);
        } else {
            s.models.0.insert(s.market_model, left);
        }
        if let Some(dst) = s.land.get_mut(slot) {
            *dst -= accepted;
        }
        if s.market_captured {
            if let Some(dst) = world.equipment.captured.get_mut(receiver).and_then(|v| v.get_mut(slot)) {
                *dst += accepted;
            }
            if let Some(inv) = world.equipment.named_inventory.captured.get_mut(receiver) {
                inv.merge(moved);
            }
        } else {
            if let Some(dst) = world.equipment.stockpiles.get_mut(receiver).and_then(|v| v.get_mut(slot)) {
                *dst += accepted;
            }
            if let Some(inv) = world.equipment.named_inventory.stock.get_mut(receiver) {
                inv.merge(moved);
            }
        }
        // An orphan after cancellation still lands physically; it cannot
        // credit a later contract because next_purchase_id reserves its ID.
        purchase_landed(world, s.contract, aoww_types::cast::to_u64(accepted.max(0)));
    }
    if s.land.get(slot).copied().unwrap_or(0) > 0 {
        hold_market_shipment(world, s);
    }
}

pub fn exact_market_shipment_payload_valid(world: &World, host: &dyn EconomyHost, s: &LendLeaseShipment) -> bool {
    let lots_empty = |lots: &EquipmentLots| lots.0.is_empty() && lots.1.is_empty() && lots.2.is_empty();
    if s.market_model == 0 && !s.market_captured {
        return !s.market_arrived && s.trains == 0 && lots_empty(&s.train_models);
    }
    if s.market_model == 0 {
        // Anonymous captured stock: one land slot, no lots of any kind.
        return s.contract != 0
            && s.market_tracking
            && s.sender != s.receiver
            && (s.sender as usize) < world.st.n_countries
            && (s.receiver as usize) < world.st.n_countries
            && s.fuel == 0
            && s.trains == 0
            && s.planes.iter().all(|&n| n == 0)
            && s.land.iter().all(|&n| n >= 0)
            && s.land.iter().filter(|&&n| n != 0).count() <= 1
            && [&s.models, &s.aircraft_models, &s.train_models, &s.missile_models].into_iter().all(lots_empty)
            && s.missile_origins.is_empty()
            && (!s.market_arrived
                || (s.convoys == 0 && s.sailed == 0 && s.route.provinces.is_empty() && s.route.distance_m == 0 && s.arrives <= world.day));
    }
    let Some(kind) = crate::equipment_inventory::equipment_design_any(world, s.market_model).and_then(|d| d.kind) else {
        return false;
    };
    if market_physical_model(world, host, kind as u8, s.market_model, s.market_captured).is_err()
        || s.contract == 0
        || !s.market_tracking
        || s.sender == s.receiver
        || s.sender as usize >= world.st.n_countries
        || s.receiver as usize >= world.st.n_countries
        || s.fuel != 0
        || (!kind.is_missile() && (!lots_empty(&s.missile_models) || !s.missile_origins.is_empty()))
        || !s.models.origins_valid(Some(world.st.n_countries))
    {
        return false;
    }
    if s.market_arrived
        && (s.convoys != 0 || s.sailed != 0 || !s.route.provinces.is_empty() || s.route.distance_m != 0 || s.arrives > world.day)
    {
        return false;
    }
    if kind.is_missile() {
        return s.land.iter().all(|&n| n == 0)
            && s.planes.iter().all(|&n| n == 0)
            && s.trains == 0
            && lots_empty(&s.models)
            && lots_empty(&s.aircraft_models)
            && lots_empty(&s.train_models)
            && !s.market_captured
            && s.missile_models.0.iter().all(|(&id, &n)| id == s.market_model && n > 0)
            && s.missile_models.1.is_empty()
            && s.missile_models.2.is_empty()
            && crate::lend_lease_missiles::missile_cargo_valid(world, s);
    }
    if kind == EquipmentType::Train {
        return s.land.iter().all(|&n| n == 0)
            && s.planes.iter().all(|&n| n == 0)
            && lots_empty(&s.models)
            && lots_empty(&s.aircraft_models)
            && s.trains >= 0
            && s.train_models.count(s.market_model) == s.trains
            && s.train_models.0.iter().all(|(&id, &n)| id == s.market_model && n > 0)
            && s.train_models.2.keys().all(|key| key.model == BatchModel::Named(s.market_model))
            && s.train_models.origins_valid(Some(world.st.n_countries));
    }
    if s.trains != 0 || !lots_empty(&s.train_models) {
        return false;
    }
    if let Some(index) = super::lend_lease::plane_index(kind) {
        return s.land.iter().all(|&n| n == 0)
            && lots_empty(&s.models)
            && s.planes.iter().enumerate().all(|(p, &n)| n >= 0 && (p == index || n == 0))
            && s.planes.get(index).is_some_and(|&p| s.aircraft_models.count(s.market_model) == p)
            && s.aircraft_models.0.iter().all(|(&id, &n)| id == s.market_model && n > 0)
            && s.aircraft_models.2.keys().all(|key| key.model == BatchModel::Named(s.market_model))
            && cargo_aircraft_batch_properties_valid(world, &s.aircraft_models, &s.planes);
    }
    if s.planes.iter().any(|&n| n != 0) || !lots_empty(&s.aircraft_models) {
        return false;
    }
    let Some(slot) = kind.stock_slot() else { return false };
    !(s.land.iter().enumerate().any(|(k, &n)| n < 0 || (k != slot && n != 0))
        || s.models.0.iter().any(|(&id, &n)| id != s.market_model || n <= 0)
        || s.land.get(slot).is_none_or(|&v| s.models.count(s.market_model) != v)
        || s.models.2.keys().any(|key| key.model != BatchModel::Named(s.market_model)))
}

pub fn exact_market_shipment_valid(world: &World, host: &dyn EconomyHost, s: &LendLeaseShipment) -> bool {
    if s.market_model == 0 && !s.market_captured {
        return !s.market_arrived;
    }
    if !exact_market_shipment_payload_valid(world, host, s) {
        return false;
    }
    if s.market_model == 0 {
        return world.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == s.contract).is_none_or(|p| {
            let slot = anonymous_captured_kind(p.kind).and_then(EquipmentType::stock_slot);
            p.model == 0
                && p.captured
                && p.seller == s.sender
                && p.buyer == s.receiver
                && slot.is_some()
                && s.land.iter().enumerate().all(|(k, &n)| n == 0 || Some(k) == slot)
        });
    }
    let Some(kind) = crate::equipment_inventory::equipment_design_any(world, s.market_model).and_then(|d| d.kind) else {
        return false;
    };
    world.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == s.contract).is_none_or(|p| {
        p.model == s.market_model
            && p.seller == s.sender
            && p.buyer == s.receiver
            && p.kind == kind as u8
            && p.captured == s.market_captured
    })
}

/// Commitments may outlive stock: production/army draws can create a
/// stockout. Structural validation must not erase or reject that waiting state.
pub fn exact_market_state_valid(world: &World, host: &dyn EconomyHost) -> bool {
    let has_exact = world.commerce.equipment_market.equipment_offers.iter().any(|o| o.model != 0 || o.captured)
        || world.commerce.equipment_market.purchase_contracts.iter().any(|p| p.model != 0 || p.captured);
    if has_exact
        && (world.commerce.equipment_market.equipment_offers.windows(2).any(|w| matches!(w, [a, b] if a.key() >= b.key()))
            || world.commerce.equipment_market.purchase_contracts.iter().map(|p| p.id).collect::<std::collections::BTreeSet<_>>().len()
                != world.commerce.equipment_market.purchase_contracts.len())
    {
        return false;
    }
    world.commerce.equipment_market.equipment_offers.iter().all(|o| {
        (o.model == 0 && !o.captured)
            || ((o.seller as usize) < world.st.n_countries
                && o.amount > 0
                && o.price <= 2
                && pool_valid(world, host, o.kind, o.model, o.captured))
    }) && world.commerce.equipment_market.purchase_contracts.iter().all(|p| {
        (p.model == 0 && !p.captured)
            || (p.id > 0
                && p.seller != p.buyer
                && (p.seller as usize) < world.st.n_countries
                && (p.buyer as usize) < world.st.n_countries
                && pool_valid(world, host, p.kind, p.model, p.captured)
                && p.unit_price > 0
                && p.paid >= 0
                && p.remaining as u64 * p.unit_price as u64 <= i64::MAX as u64
                && u64::try_from(p.paid).is_ok_and(|paid| paid <= u64::from(p.remaining) * u64::from(p.unit_price))
                && p.delivered as u128
                    + p.tracked_sunk as u128
                    + world
                        .commerce
                        .lend_lease
                        .lend_lease_shipments
                        .iter()
                        .filter(|s| s.contract == p.id)
                        .map(|s| {
                            s.land
                                .iter()
                                .chain(&s.planes)
                                .chain(std::iter::once(&s.trains))
                                .chain(std::iter::once(&missile_count(s)))
                                .map(|&n| u128::try_from(n.max(0)).unwrap_or(0))
                                .sum::<u128>()
                        })
                        .sum::<u128>()
                    <= p.tracked_shipped as u128)
    }) && world.commerce.lend_lease.lend_lease_shipments.iter().all(|s| exact_market_shipment_valid(world, host, s))
}

pub fn restore_exact_market_offer_on_cancel(world: &mut World, host: &dyn EconomyHost, p: &PurchaseContract) {
    if (p.model == 0 && !p.captured) || p.remaining == 0 || world.alive.get(p.seller as usize) != Some(&true) {
        return;
    }
    let Some(total) = market_model_kind(p.kind).and_then(|kind| market_pool_total(world, CountryId(p.seller), kind, p.captured)) else {
        return;
    };
    let Ok(have) = crate::market_models::market_pool_stock(world, host, CountryId(p.seller), p.kind, p.model, p.captured) else {
        return;
    };
    let (now, price) = world
        .commerce
        .equipment_market
        .equipment_offers
        .iter()
        .find(|o| o.key() == (p.seller, p.kind, p.model, p.captured))
        .map_or((0, 1), |o| (o.amount, o.price));
    let model_other =
        market_committed(&world.commerce.equipment_market, CountryId(p.seller), p.kind, Some(p.model), Some(p.model), p.captured);
    let total_other = market_committed(&world.commerce.equipment_market, CountryId(p.seller), p.kind, None, Some(p.model), p.captured);
    let model_free = u64::try_from(have.max(0)).unwrap_or(0).saturating_sub(model_other);
    let total_free = u64::try_from(total.max(0)).unwrap_or(0).saturating_sub(total_other);
    let amount = aoww_types::cast::to_u32((now as u64 + p.remaining as u64).min(model_free).min(total_free).min(u32::MAX as u64));
    let _ = set_market_pool_offer(world, host, CountryId(p.seller), p.kind, p.model, amount, price, p.captured);
}
