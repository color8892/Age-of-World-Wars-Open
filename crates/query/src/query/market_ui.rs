//! Public equipment listings and the observer's own physical stock/contracts.
use crate::view::economy_ui::*;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_sim_economy::MarketError;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeSet;

fn supported(kind: EquipmentType) -> bool {
    aoww_sim_economy::market::market_kinds(kind.id()).contains(&(kind as u8))
}
fn error_key(error: MarketError) -> String {
    match error {
        MarketError::Invalid => "ENGINE_MARKET_INVALID",
        MarketError::NoAccess => "ENGINE_MARKET_ACCESS",
        MarketError::NothingForSale => "ENGINE_MARKET_QUANTITY",
        MarketError::Factories => "ENGINE_MARKET_FACTORIES",
        MarketError::Refused => "ENGINE_MARKET_REFUSED",
    }
    .into()
}
fn identity(w: &World, model: u32) -> (Option<String>, Option<String>) {
    aoww_sim_economy::equipment_inventory::equipment_design_any(w, model)
        .filter(|_| model != 0)
        .map(|d| (Some(d.name.clone()), Some(d.plan.equipment.clone())))
        .unwrap_or_default()
}

/// The own stock list never enumerates a foreign country's design catalog or stock.
/// Foreign/retired identities are resolved only for our actual pieces or our own
/// public listings/contracts. Public offer identity comes from the offer itself.
pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16, amount: u32, factories: u8) -> EquipmentMarketPanel {
    let mut panel = EquipmentMarketPanel { owner, revision: w.session.player_command_journal.revision, ..Default::default() };
    if owner as usize >= w.st.n_countries {
        return panel;
    }
    panel.open = aoww_sim_economy::market::market_open(w, owner);
    panel.free_factories = aoww_sim_economy::trade::free_civ_factories(w, bindings.economy, owner);
    panel.max_factories = aoww_types::cast::to_u8(w.st.defines.market_max_factories.min(u8::MAX as u32));
    let reserves = aoww_sim_naval_air::air_navy::reserves(w);
    let reserve = reserves.get(owner as usize).copied().unwrap_or_default();
    panel.inventory = EquipmentType::ALL
        .into_iter()
        .filter(|&kind| supported(kind))
        .map(|kind| {
            let stock = kind
                .stock_slot()
                .and_then(|slot| w.equipment.stockpiles.get(owner as usize).and_then(|s| s.get(slot)).copied())
                .unwrap_or(match kind {
                    EquipmentType::Fighter => reserve.fighters as i64,
                    EquipmentType::Cas => reserve.cas as i64,
                    EquipmentType::Bomber => reserve.bombers as i64,
                    EquipmentType::Transport => reserve.transports as i64,
                    EquipmentType::Scout => reserve.scouts as i64,
                    _ => 0,
                })
                .max(0);
            let offer = w
                .commerce
                .equipment_market
                .equipment_offers
                .iter()
                .find(|o| o.seller == owner && o.kind == kind as u8 && o.model == 0 && !o.captured);
            MarketInventoryView {
                kind,
                model: 0,
                model_name: None,
                equipment: None,
                stock,
                offered: offer.map_or(0, |o| o.amount),
                price: offer.map_or(1, |o| o.price),
                captured: false,
            }
        })
        .collect();
    let mut models: BTreeSet<u32> = w
        .equipment
        .named_inventory
        .stock
        .get(owner as usize)
        .into_iter()
        .flat_map(|s| s.0.iter())
        .filter_map(|(&model, &n)| (n > 0).then_some(model))
        .collect();
    if let Some(stock) = w.air.air_service.aircraft_service.country_stock(owner) {
        models.extend(stock.named.iter().filter_map(|(&id, &n)| (n > 0).then_some(id)));
    }
    if let Some(trains) = w.logistics.train_inventory.get(owner as usize) {
        models.extend(trains.0.iter().filter_map(|(&id, &n)| (n > 0).then_some(id)));
    }
    if let Some(missiles) = w.strategic.missile_stock.get(owner as usize) {
        models.extend(missiles.iter().filter_map(|(&id, &n)| (n > 0).then_some(id)));
    }
    models.extend(
        w.commerce.equipment_market.equipment_offers.iter().filter(|o| o.seller == owner && o.model != 0 && !o.captured).map(|o| o.model),
    );
    models.extend(
        w.commerce
            .equipment_market
            .purchase_contracts
            .iter()
            .filter(|c| (c.seller == owner || c.buyer == owner) && c.model != 0 && !c.captured)
            .map(|c| c.model),
    );
    let mut captured: BTreeSet<u32> = w
        .equipment
        .named_inventory
        .captured
        .get(owner as usize)
        .map(|lots| lots.0.iter().filter_map(|(&model, &n)| (n > 0).then_some(model)).collect())
        .unwrap_or_default();
    captured.extend(w.commerce.equipment_market.equipment_offers.iter().filter(|o| o.seller == owner && o.captured).map(|o| o.model));
    for (model, pool) in models.into_iter().map(|m| (m, false)).chain(captured.into_iter().map(|m| (m, true))) {
        let Some(kind) = aoww_sim_economy::equipment_inventory::equipment_design_any(w, model).and_then(|d| d.kind) else {
            continue;
        };
        let Ok(stock) = aoww_sim_economy::market_models::market_pool_stock(w, bindings.economy, CountryId(owner), kind as u8, model, pool)
        else {
            continue;
        };
        let offer = w.commerce.equipment_market.equipment_offers.iter().find(|o| o.key() == (owner, kind as u8, model, pool));
        let (model_name, equipment) = identity(w, model);
        panel.inventory.push(MarketInventoryView {
            kind,
            model,
            model_name,
            equipment,
            stock,
            offered: offer.map_or(0, |o| o.amount),
            price: offer.map_or(1, |o| o.price),
            captured: pool,
        });
    }
    // Captured stock with no model sells as its category.
    for kind in EquipmentType::ALL {
        let Ok(stock) = aoww_sim_economy::market_models::market_pool_stock(w, bindings.economy, CountryId(owner), kind as u8, 0, true)
        else {
            continue;
        };
        let offer = w.commerce.equipment_market.equipment_offers.iter().find(|o| o.key() == (owner, kind as u8, 0, true));
        if stock > 0 || offer.is_some() {
            panel.inventory.push(MarketInventoryView {
                kind,
                model: 0,
                model_name: None,
                equipment: None,
                stock,
                offered: offer.map_or(0, |o| o.amount),
                price: offer.map_or(1, |o| o.price),
                captured: true,
            });
        }
    }
    panel.inventory.sort_by_key(|r| (r.kind as u8, r.model, r.captured));
    panel.offers = w
        .commerce
        .equipment_market
        .equipment_offers
        .iter()
        .filter(|o| o.seller != owner && o.amount > 0)
        .filter_map(|o| {
            let kind = EquipmentType::from_u8(o.kind)?;
            if o.model == 0 && !supported(kind) {
                return None;
            }
            let seller_tag = w.st.tags.get(o.seller as usize)?.clone();
            let unit_price =
                aoww_sim_economy::market_models::market_pool_unit_price(w, bindings.economy, o.kind, o.model, o.price, o.captured).ok()?;
            let (model_name, equipment) = identity(w, o.model);
            Some(EquipmentOfferView {
                seller: o.seller,
                seller_tag,
                kind,
                model: o.model,
                model_name,
                equipment,
                amount: o.amount,
                price: o.price,
                unit_price,
                captured: o.captured,
                blocked: aoww_sim_economy::market_models::check_pool_purchase(
                    w,
                    bindings.economy,
                    CountryId(owner),
                    CountryId(o.seller),
                    o.kind,
                    o.model,
                    amount,
                    factories,
                    o.captured,
                )
                .err()
                .map(error_key),
            })
        })
        .collect();
    panel.contracts = w
        .commerce
        .equipment_market
        .purchase_contracts
        .iter()
        .filter(|c| c.buyer == owner || c.seller == owner)
        .filter_map(|c| {
            let (model_name, equipment) = identity(w, c.model);
            Some(EquipmentContractView {
                id: c.id,
                seller: w.st.tags.get(c.seller as usize)?.clone(),
                buyer: w.st.tags.get(c.buyer as usize)?.clone(),
                kind: EquipmentType::from_u8(c.kind)?,
                model: c.model,
                model_name,
                equipment,
                unit_price: c.unit_price,
                remaining: c.remaining,
                delivered: c.delivered,
                sunk: c.tracked_sunk,
                factories: c.factories,
                next_delivery: c.next_delivery,
                cancellable: c.buyer == owner,
            })
        })
        .collect();
    panel
}
