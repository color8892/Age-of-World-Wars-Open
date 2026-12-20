//! The computer on the equipment market: every `NAI.EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS` an AI
//! country offers part of its surplus for sale and buys what it lacks. A routine beside the
//! existing AI; it leaves the existing AI's decisions alone. See docs/economy-supply.md#market.
use super::{EquipmentType, MarketOffer, World};
use crate::EconomyHost;
use crate::market::buy_from_market;
use crate::market::has_market_access_with;
use crate::market::market_civs_paid;
use crate::market::market_unit_price;
use crate::market::seller_accepts;
use crate::market::set_market_offer;
use crate::market::subsidy_applies;
use aoww_types::CountryId;

/// Units of `kind` that make up `NAI.EQUIPMENT_MARKET_DEFAULT_CIC_CHUNK_FOR_SALE` CIC.
fn market_chunk(world: &World, kind: u8) -> u32 {
    let price = market_unit_price(world, kind, 1).max(1) as f64 / 100.0;
    aoww_types::cast::f64_to_u32((f64::from(world.st.defines.ai_market_chunk_cic) / price).ceil().clamp(1.0, f64::from(u32::MAX)))
}

/// The AI's turn on the market.
/// - Sells: of each land equipment it holds beyond its divisions' and training's needs,
///   `EQUIPMENT_MARKET_BASE_MARKET_RATIO`, at normal price, when that is at least a chunk;
///   otherwise it withdraws the offer.
/// - Buys: for each land equipment it is short of, the offer of a seller it has access to and
///   that accepts, cheapest first (a matching subsidy first), as much as it lacks; with
///   civilian factories up to `EQUIPMENT_MARKET_MAX_CIVS_FOR_PURCHASES_RATIO` of its free
///   ones across its contracts, enough to pay within `EQUIPMENT_MARKET_NR_DELIVERIES_SOFT_MAX`
///   deliveries (at most `MAX_CIV_FACTORIES_PER_CONTRACT`). One contract per kind at a time.
pub fn tick_market_ai(world: &mut World, host: &dyn EconomyHost) {
    let every = world.st.defines.ai_market_every.max(1);
    if !world.day.is_multiple_of(every) {
        return;
    }
    let n = aoww_types::cast::to_u16(world.st.n_countries);
    for c in 0..n {
        if world.alive.get(c as usize) != Some(&true)
            || world.session.human_country == Some(c)
            || !crate::market::market_open(world, c)
            || host.exile_host(world, c).is_some()
        {
            continue;
        }
        let surplus = super::lend_lease_ai::lend_lease_surplus(world, super::CountryId(c));
        let ratio = world.st.defines.ai_market_sale_ratio as f64;
        for (slot, kind) in EquipmentType::LAND.iter().enumerate() {
            let k = *kind as u8;
            let amount = aoww_types::cast::f64_to_u32(
                (surplus.get(slot).copied().unwrap_or(0) as f64 * ratio).floor().clamp(0.0, f64::from(u32::MAX)),
            );
            let amount = if amount >= market_chunk(world, k) { amount } else { 0 };
            set_market_offer(world, host, CountryId(c), k, amount, 1);
        }
    }
    for c in 0..n {
        if world.alive.get(c as usize) != Some(&true)
            || world.session.human_country == Some(c)
            || !crate::market::market_open(world, c)
            || host.exile_host(world, c).is_some()
        {
            continue;
        }
        let balance = super::lend_lease_ai::lend_lease_balance(world, super::CountryId(c));
        let d = &world.st.defines;
        let budget = (aoww_types::cast::f64_to_i64(
            (crate::trade::free_civ_factories(world, host, c).max(0) as f64 * f64::from(d.ai_market_civ_ratio)).floor(),
        ) - market_civs_paid(world, c))
        .max(0);
        if budget == 0 {
            continue;
        }
        let (max_f, deliveries, every_days, speed) =
            (d.market_max_factories as i64, d.ai_market_deliveries as f64, d.market_delivery_days as f64, d.base_civ_factory_speed as f64);
        let mut budget = budget;
        for (slot, kind) in EquipmentType::LAND.iter().enumerate() {
            let k = *kind as u8;
            let bal = balance.get(slot).copied().unwrap_or(0);
            if bal >= 0 || budget == 0 || world.commerce.equipment_market.purchase_contracts.iter().any(|p| p.buyer == c && p.kind == k) {
                continue;
            }
            let want = aoww_types::cast::to_u32((-bal).min(i64::from(u32::MAX)));
            let subsidised = |w: &World, seller: u16| {
                w.commerce
                    .equipment_market
                    .equipment_subsidies
                    .iter()
                    .any(|s| s.country == c && subsidy_applies(w, host, s, k, CountryId(seller)))
            };
            let mut offers: Vec<MarketOffer> = world
                .commerce
                .equipment_market
                .equipment_offers
                .iter()
                .copied()
                .filter(|o| {
                    o.model == 0
                        && !o.captured
                        && o.kind == k
                        && o.seller != c
                        && has_market_access_with(world, host, c, o.seller)
                        && seller_accepts(world, host, CountryId(o.seller), CountryId(c))
                })
                .collect();
            offers.sort_by_key(|o| (!subsidised(world, o.seller), o.price, std::cmp::Reverse(o.amount), o.seller));
            let Some(o) = offers.first().copied() else { continue };
            let amount = want.min(o.amount);
            let cost = amount as f64 * market_unit_price(world, k, o.price) as f64 / 100.0;
            let factories = aoww_types::cast::f64_to_i64((cost / (deliveries * every_days * speed)).ceil().clamp(1.0, max_f as f64));
            let factories = aoww_types::cast::to_u8(factories.min(budget).clamp(0, i64::from(u8::MAX)));
            if buy_from_market(world, host, CountryId(c), CountryId(o.seller), k, amount, factories).is_ok() {
                budget -= factories as i64;
            }
        }
    }
}
