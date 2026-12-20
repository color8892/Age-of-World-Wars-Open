//! The international equipment market (Arms Against Tyranny): countries put equipment up for
//! sale, buyers sign purchase contracts paid by civilian factories (and equipment subsidies) and
//! delivered every `NMarket.PURCHASE_CONTRACT_DELIVERY_TOTAL_DAYS`, over land or in the buyer's
//! convoys; embargoes and market access decide who may trade. See docs/economy-supply.md#market.
use super::lend_lease::{Cargo, plane_index};
use super::{Bin, CommandError, Commerce, EquipmentType, World, lend_lease_kind};
use crate::EconomyHost;
use crate::lend_lease::convoys_for_lend_lease;
use crate::lend_lease::lend_lease_convoy_points;
use crate::lend_lease::ship_cargo;
use aoww_types::{CountryId, Pairs};
use aoww_world::is_in_faction;

// Missiles trade only by model (`market_model_kind`): their lots carry a
// provenance chain that a category count would lose.
pub fn market_kind(kind: u8) -> Option<EquipmentType> {
    lend_lease_kind(kind).filter(|k| !k.is_missile() && !k.requires_native_land_model())
}

/// Engine rule (docs/economy-supply.md#market): an exact physical model may
/// also be a train, a named-model land family or a missile; their counts alone
/// would lose the model, so category trade stays limited to `market_kind`.
pub fn market_model_kind(kind: u8) -> Option<EquipmentType> {
    EquipmentType::from_u8(kind).filter(|k| *k == EquipmentType::Train || lend_lease_kind(kind).is_some())
}

/// Engine rule: captured stock sells at this share of its quote, as only
/// templates allowing foreign equipment can use it.
pub const MARKET_CAPTURED_PRICE_FACTOR: f64 = 0.5;

pub use aoww_economy::equipment_market::{EquipmentSubsidy, MarketOffer, PurchaseContract};

/// Why a purchase cannot be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketError {
    Invalid,
    NoAccess,
    NothingForSale,
    Factories,
    Refused,
}

impl From<MarketError> for CommandError {
    fn from(error: MarketError) -> Self {
        let reason = error.message();
        match error {
            MarketError::Invalid | MarketError::Factories => CommandError::invalid(reason),
            MarketError::NoAccess | MarketError::Refused => CommandError::forbidden(reason),
            MarketError::NothingForSale => CommandError::insufficient("equipment offered by the seller"),
        }
    }
}

impl MarketError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Invalid => "not a valid purchase",
            Self::NoAccess => "no market access with the seller (embargo, war or a closed market)",
            Self::NothingForSale => "the seller offers none of that",
            Self::Factories => "civilian factories must be 1..=MAX_CIV_FACTORIES_PER_CONTRACT and free",
            Self::Refused => "the seller refuses to sell to us",
        }
    }
}

/// The `EquipmentType`s an archetype name stands for on the market: the engine's categories
/// (small airframes are fighters and close support, medium airframes close support, an
/// engine estimate).
pub fn market_kinds(archetype: &str) -> Vec<u8> {
    let k = |t: EquipmentType| t as u8;
    match archetype {
        "small_plane_airframe" => vec![k(EquipmentType::Fighter), k(EquipmentType::Cas)],
        "small_plane_cas_airframe" | "medium_plane_airframe" | "cv_small_plane_airframe" => vec![k(EquipmentType::Cas)],
        "large_plane_airframe" => vec![k(EquipmentType::Bomber)],
        "medium_plane_scout_plane_airframe" | "scout_plane_equipment" => vec![k(EquipmentType::Scout)],
        a => EquipmentType::from_id(a)
            .or_else(|| EquipmentType::from_id(a.trim_end_matches("_chassis")))
            .filter(|t| market_kind(*t as u8).is_some())
            .map(|t| vec![k(t)])
            .unwrap_or_default(),
    }
}

/// World tension (of 1000) needed to impose an embargo before `embargo_threshold_factor`.
pub const EMBARGO_TENSION: i32 = 100;

/// A cancelled contract's ID remains reserved while its cargo is at sea. Derive the next
/// ID from both persisted lists, including orphan shipments restored from older saves.
pub fn next_purchase_id(commerce: &Commerce) -> Option<u32> {
    commerce
        .equipment_market
        .purchase_contracts
        .iter()
        .map(|p| p.id)
        .chain(commerce.lend_lease.lend_lease_shipments.iter().map(|s| s.contract))
        .max()
        .unwrap_or(0)
        .checked_add(1)
}

/// `is_embargoed_by = TAG`: `c` is under an embargo from `by`.
pub fn is_embargoed_by(w: &World, c: u16, by: u16) -> bool {
    w.diplomacy.embargoes.binary_search(&(by, c)).is_ok()
}

/// The existing player-command embargo checks, shared with semantic UI previews.
/// Political power (hundredths) an embargo costs `owner`: the define, times
/// `1 + embargo_cost_factor` of the country (never below zero).
pub fn embargo_cost_hundredths(w: &World, owner: aoww_types::CountryId) -> i32 {
    let factor = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.embargo_cost));
    aoww_types::cast::f64_to_i32((f64::from(w.st.defines.embargo_cost) * 100.0 * (1.0 + factor).max(0.0)).round())
}

pub fn can_change_embargo(w: &World, from: u16, to: u16, on: bool) -> Result<(), CommandError> {
    if from == to || from as usize >= w.st.n_countries || to as usize >= w.st.n_countries {
        return Err(CommandError::invalid("Invalid embargo countries"));
    }
    if is_embargoed_by(w, to, from) == on {
        return Err(CommandError::conflict("Embargo already in that state"));
    }
    // The world tension must reach `EMBARGO_TENSION`, scaled by `1 + embargo_threshold_factor`.
    let threshold = aoww_types::cast::f64_to_i32(
        (f64::from(EMBARGO_TENSION)
            * (1.0 + w.countries.country_mods.get(from as usize).map_or(0.0, |m| f64::from(m.embargo_threshold_factor))).max(0.0))
        .round(),
    );
    if on && w.statecraft.world_tension.tension < threshold {
        return Err(CommandError::forbidden("World tension is too low for an embargo"));
    }
    let cost = embargo_cost_hundredths(w, aoww_types::CountryId(from));
    if on && w.politics.political_power.get(from as usize).copied().unwrap_or(0) < cost {
        return Err(CommandError::insufficient("Not enough political power for embargo"));
    }
    Ok(())
}

/// Whether `c` may trade on the market: alive and without the `can_access_market = no` rule.
pub fn market_open(w: &World, c: u16) -> bool {
    w.alive.get(c as usize) == Some(&true) && aoww_world::country_rule(w, c, "can_access_market") != Some(false)
}

/// `has_market_access_with = TAG`: both may use the market, are not at war, and neither has
/// embargoed the other. Requests are accepted and sent automatically
/// (`NMarket.REQUEST_AUTOMATION_AUTO_ACCEPT/SEND_MARKET_ACCESS_DEFAULT`), so any such pair has
/// access; `give_market_access` also opens it to a closed market.
pub fn has_market_access_with(w: &World, _host: &dyn EconomyHost, a: u16, b: u16) -> bool {
    if a == b
        || w.alive.get(a as usize) != Some(&true)
        || w.alive.get(b as usize) != Some(&true)
        || w.wars.at_war(a, b)
        || embargo_between(w, a, b)
    {
        return false;
    }
    w.diplomacy.market_access.binary_search(&(a.min(b), a.max(b))).is_ok()
        || (crate::market::market_open(w, a) && crate::market::market_open(w, b))
}

/// A unit's price in hundredths of CIC: its IC x `NMarket.IC_TO_CIC_FACTOR` x the price level's
/// factor (`LOW_PRICE_LEVEL_FACTOR`, 1, `HIGH_PRICE_LEVEL_FACTOR`).
pub fn market_unit_price(w: &World, kind: u8, price: u8) -> u32 {
    if market_kind(kind).is_none() {
        return 0;
    } // No category quote for unknown actual native-model cost.
    let d = &w.st.defines;
    let level = match price {
        0 => d.market_low_price as f64,
        2 => d.market_high_price as f64,
        _ => 1.0,
    };
    let ic = EquipmentType::from_u8(kind).map_or(0, |k| k.ic_cost()) as f64;
    aoww_types::cast::f64_to_u32((ic * f64::from(d.market_ic_to_cic) * level).round().max(1.0))
}

/// Civilian factories `c` pays for its purchase contracts (its sellers earn them in
/// `economy`).
pub fn market_civs_paid(w: &World, c: u16) -> i64 {
    w.commerce.equipment_market.purchase_contracts.iter().filter(|p| p.buyer == c).map(|p| p.factories as i64).sum()
}

/// Whether `buyer` may sign a contract for `amount` of `kind` from `seller` with `factories`.
pub fn check_purchase(
    w: &World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    kind: u8,
    amount: u32,
    factories: u8,
) -> Result<(), MarketError> {
    let n = w.st.n_countries;
    if buyer == seller || buyer.index() >= n || seller.index() >= n || amount == 0 || market_kind(kind).is_none() {
        return Err(MarketError::Invalid);
    }
    if !has_market_access_with(w, host, buyer.raw(), seller.raw()) {
        return Err(MarketError::NoAccess);
    }
    let offered = w
        .commerce
        .equipment_market
        .equipment_offers
        .iter()
        .find(|o| o.seller == seller && o.kind == kind && o.model == 0 && !o.captured)
        .map_or(0, |o| o.amount);
    if offered < amount || !super::market_models::exact_market_generic_purchase_fits(w, seller, kind) {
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
    if next_purchase_id(&w.commerce).is_none() {
        return Err(MarketError::Invalid);
    }
    Ok(())
}

fn embargo_between(w: &World, a: u16, b: u16) -> bool {
    crate::market::is_embargoed_by(w, a, b) || crate::market::is_embargoed_by(w, b, a)
}

/// `send_embargo = TAG` / `break_embargo = TAG` (and the player's command).
pub fn set_embargo(w: &mut World, from: u16, to: u16, on: bool) -> bool {
    let n = w.st.n_countries;
    if from == to || from as usize >= n || to as usize >= n {
        return false;
    }
    w.diplomacy.set_embargo(from, to, on)
}

/// `give_market_access = TAG`.
pub fn give_market_access(w: &mut World, a: u16, b: u16) -> bool {
    if a == b || a as usize >= w.st.n_countries || b as usize >= w.st.n_countries {
        return false;
    }
    w.diplomacy.open_market_access(a, b);
    true
}

/// Sets what `seller` offers of `kind` (0 removes the offer).
pub fn set_market_offer(w: &mut World, _host: &dyn EconomyHost, seller: CountryId, kind: u8, amount: u32, price: u8) -> bool {
    if seller.index() >= w.st.n_countries || market_kind(kind).is_none() || price > 2 {
        return false;
    }
    if amount != 0 && !super::market_models::exact_market_generic_offer_fits(w, seller, kind, amount) {
        return false;
    }
    let at = w.commerce.equipment_market.equipment_offers.binary_search_by_key(&(seller.raw(), kind, 0, false), MarketOffer::key);
    match (at, amount) {
        (Ok(i), 0) => {
            w.commerce.equipment_market.equipment_offers.remove(i);
        }
        (Ok(i), _) => {
            if let Some(offer) = w.commerce.equipment_market.equipment_offers.get_mut(i) {
                *offer = MarketOffer { seller: seller.raw(), kind, model: 0, amount, price, captured: false };
            }
        }
        (Err(_), 0) => {}
        (Err(i), _) => w
            .commerce
            .equipment_market
            .equipment_offers
            .insert(i, MarketOffer { seller: seller.raw(), kind, model: 0, amount, price, captured: false }),
    }
    true
}

/// An AI seller's answer: `NDiplomacy.EQUIPMENT_PURCHASE_ACCEPTANCE_*` (same ideology +15,
/// a non-aggression pact +25, competing factions −30, an embargo −200). Opinion and trade
/// influence are not modelled, so the AI accepts above the competing-factions penalty alone:
/// rival blocs of another ideology and embargoes are refused (engine estimate). A player's
/// offer is accepted, as the player put it up for sale.
pub fn seller_accepts(w: &World, host: &dyn EconomyHost, seller: CountryId, buyer: CountryId) -> bool {
    if w.session.human_country == Some(seller.raw()) {
        return true;
    }
    let d = &w.st.defines;
    let mut score = 0.0f32;
    if w.politics.ideology.get(seller.index()) == w.politics.ideology.get(buyer.index()) {
        score += d.market_accept_same_ideology;
    }
    if aoww_world::inspection::non_aggression_until(w, seller.raw(), buyer.raw()).is_some() {
        score += d.market_accept_nap;
    }
    if is_in_faction(w, seller.raw()) && is_in_faction(w, buyer.raw()) && !aoww_world::same_faction(w, seller.raw(), buyer.raw()) {
        score += d.market_accept_competing_factions;
    }
    if embargo_between(w, seller.raw(), buyer.raw()) {
        score += d.market_accept_embargo;
    }
    let Some(opinion) = host
        .diplomatic_opinion_milli(w, seller.raw(), buyer.raw())
        .or_else(|| host.checked_script_opinion_milli(w, seller.raw(), buyer.raw(), false))
    else {
        return false;
    };
    score += d.market_accept_opinion * opinion as f32 / 1000.0;
    score > 0.0
}

/// Signs a contract: the units leave the seller's offer at its price level.
pub fn buy_from_market(
    w: &mut World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    kind: u8,
    amount: u32,
    factories: u8,
) -> Result<u32, MarketError> {
    check_purchase(w, host, buyer, seller, kind, amount, factories)?;
    let id = next_purchase_id(&w.commerce).ok_or(MarketError::Invalid)?;
    let i = w
        .commerce
        .equipment_market
        .equipment_offers
        .iter()
        .position(|o| o.seller == seller && o.kind == kind && o.model == 0 && !o.captured)
        .ok_or(MarketError::NothingForSale)?;
    let offer = w.commerce.equipment_market.equipment_offers.get_mut(i).ok_or(MarketError::NothingForSale)?;
    let price = offer.price;
    offer.amount -= amount;
    if offer.amount == 0 {
        w.commerce.equipment_market.equipment_offers.remove(i);
    }
    let unit_price = market_unit_price(w, kind, price);
    let next = w.day + w.st.defines.market_delivery_days.max(1);
    w.commerce.equipment_market.purchase_contracts.push(PurchaseContract {
        id,
        seller: seller.raw(),
        buyer: buyer.raw(),
        kind,
        model: 0,
        remaining: amount,
        unit_price,
        factories,
        paid: 0,
        next_delivery: next,
        delivered: 0,
        since: w.day,
        tracked_shipped: 0,
        tracked_sunk: 0,
        captured: false,
    });
    Ok(id)
}

/// Ends a contract; what it had not yet delivered goes back on the seller's offer.
pub fn cancel_purchase(w: &mut World, host: &dyn EconomyHost, id: u32) -> bool {
    let Some(i) = w.commerce.equipment_market.purchase_contracts.iter().position(|p| p.id == id) else { return false };
    let p = w.commerce.equipment_market.purchase_contracts.remove(i);
    if p.model != 0 || p.captured {
        super::market_models::restore_exact_market_offer_on_cancel(w, host, &p);
        return true;
    }
    if p.remaining > 0 && w.alive.get(p.seller as usize) == Some(&true) {
        let price = w
            .commerce
            .equipment_market
            .equipment_offers
            .iter()
            .find(|o| o.seller == p.seller && o.kind == p.kind && o.model == 0 && !o.captured)
            .map_or(1, |o| o.price);
        let now = w
            .commerce
            .equipment_market
            .equipment_offers
            .iter()
            .find(|o| o.seller == p.seller && o.kind == p.kind && o.model == 0 && !o.captured)
            .map_or(0, |o| o.amount);
        set_market_offer(w, host, CountryId(p.seller), p.kind, now.saturating_add(p.remaining), price);
    }
    true
}

/// `add_equipment_subsidy`.
pub fn add_equipment_subsidy(w: &mut World, s: EquipmentSubsidy) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    add_equipment_subsidy_in(&mut econ, &read, s)
}

pub fn add_equipment_subsidy_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    s: EquipmentSubsidy,
) -> bool {
    if s.country as usize >= read.st.n_countries || s.kinds.is_empty() || s.cic <= 0 {
        return false;
    }
    econ.commerce.equipment_market.equipment_subsidies.push(s);
    true
}

/// Whether subsidy `s` pays for a purchase of `kind` from `seller`.
pub fn subsidy_applies(w: &World, host: &dyn EconomyHost, s: &EquipmentSubsidy, kind: u8, seller: CountryId) -> bool {
    if !s.kinds.contains(&kind) || s.cic <= 0 {
        return false;
    }
    if !s.trigger.is_empty() {
        let Some(t) = w.st.decision_data.scripted_triggers.get(&s.trigger.to_ascii_lowercase()) else { return false };
        // The seller is THIS, the subsidised buyer ROOT.
        return host.trigger_in_country(w, t, CountryId(s.country), seller);
    }
    s.sellers.contains(&seller.raw())
}

/// Daily: contracts whose sides can no longer trade end (the rest returns to the offer);
/// each contract is paid its factories' output (`NProduction.BASE_FACTORY_SPEED` CIC each)
/// plus as much again from a matching subsidy (`PURCHASE_CONTRACT_SUBSIDY_BONUS_SPEED_FACTOR`),
/// never more than the contract still costs; a due one delivers what is paid for and the
/// seller holds.
pub fn tick_market(w: &mut World, host: &dyn EconomyHost) {
    if w.commerce.equipment_market.purchase_contracts.is_empty() {
        return;
    }
    let ended: Vec<u32> = w
        .commerce
        .equipment_market
        .purchase_contracts
        .iter()
        .filter(|p| !has_market_access_with(w, host, p.buyer, p.seller))
        .map(|p| p.id)
        .collect();
    for id in ended {
        cancel_purchase(w, host, id);
    }
    let d = &w.st.defines;
    let (speed, bonus, every) = (d.base_civ_factory_speed as f64, d.market_subsidy_speed as f64, d.market_delivery_days.max(1));
    for i in 0..w.commerce.equipment_market.purchase_contracts.len() {
        let Some(p) = w.commerce.equipment_market.purchase_contracts.get(i).cloned() else {
            continue;
        };
        let owed = (i64::from(p.remaining) * i64::from(p.unit_price) - p.paid).max(0);
        let mut pay = aoww_types::cast::f64_to_i64((f64::from(p.factories) * speed * 100.0).round()).min(owed);
        if bonus > 0.0
            && pay < owed
            && let Some(si) = w
                .commerce
                .equipment_market
                .equipment_subsidies
                .iter()
                .position(|s| s.country == p.buyer && subsidy_applies(w, host, s, p.kind, CountryId(p.seller)))
            && let Some(sub) = w.commerce.equipment_market.equipment_subsidies.get_mut(si)
        {
            let extra = aoww_types::cast::f64_to_i64((f64::from(p.factories) * speed * bonus * 100.0).round()).min(owed - pay).min(sub.cic);
            sub.cic -= extra;
            pay += extra;
        }
        if let Some(c) = w.commerce.equipment_market.purchase_contracts.get_mut(i) {
            c.paid += pay;
        }
        if w.day >= p.next_delivery {
            deliver_purchase(w, host, i);
            if let Some(c) = w.commerce.equipment_market.purchase_contracts.get_mut(i) {
                c.next_delivery = if p.model == 0 { w.day + every } else { w.day.saturating_add(every) };
            }
        }
    }
    w.commerce.equipment_market.equipment_subsidies.retain(|s| s.cic > 0);
    let alive = &w.alive;
    let at_sea: Vec<u32> = w.commerce.lend_lease.lend_lease_shipments.iter().map(|s| s.contract).filter(|&c| c != 0).collect();
    w.commerce.equipment_market.purchase_contracts.retain(|p| {
        (p.remaining > 0 || at_sea.contains(&p.id))
            && alive.get(p.buyer as usize) == Some(&true)
            && alive.get(p.seller as usize) == Some(&true)
    });
}

/// One delivery: the units paid for that the seller holds (spare planes for aircraft) leave
/// it; over land they arrive at once, otherwise they sail in the buyer's free convoys along
/// the buyer-to-seller route (as lend-lease does, too few convoys carry fewer units).
fn deliver_purchase(w: &mut World, host: &dyn EconomyHost, i: usize) {
    let Some(p) = w.commerce.equipment_market.purchase_contracts.get(i).cloned() else {
        return;
    };
    if p.model != 0 || p.captured {
        super::market_models::deliver_exact_market_purchase(w, host, i);
        return;
    }
    let Some(kind) = market_kind(p.kind) else { return };
    let protect_exact =
        super::market_models::has_exact_market_commitments(&w.commerce.equipment_market, super::CountryId(p.seller), p.kind);
    let have = match (kind.stock_slot(), plane_index(kind)) {
        (Some(slot), _) => {
            if protect_exact {
                super::market_models::market_generic_land_cargo(w, super::CountryId(p.seller), kind, i64::MAX)
                    .land
                    .get(slot)
                    .copied()
                    .unwrap_or(0)
            } else {
                w.equipment.stockpiles.get(p.seller as usize).and_then(|row| row.get(slot).copied()).unwrap_or(0)
            }
        }
        (None, Some(pi)) => {
            if protect_exact {
                super::market_models::aircraft::market_generic_aircraft_cargo(w, super::CountryId(p.seller), kind, i64::MAX)
                    .planes
                    .get(pi)
                    .copied()
                    .unwrap_or(0)
            } else {
                aoww_world::shared_reads::reserves(w)
                    .get(p.seller as usize)
                    .and_then(|r| [r.fighters, r.cas, r.bombers, r.transports, r.scouts].get(pi).copied())
                    .map_or(0, i64::from)
            }
        }
        _ => 0,
    };
    let mut n = (p.paid / i64::from(p.unit_price.max(1))).min(i64::from(p.remaining)).min(have.max(0));
    if n <= 0 {
        return;
    }
    let sea = if crate::trade::land_connected(w, p.buyer, p.seller) {
        None
    } else {
        let Some(route) = crate::trade::sea_trade_route(w, host, CountryId(p.buyer), CountryId(p.seller)) else { return };
        let need = lend_lease_convoy_points(w, kind, n).ceil();
        let free = convoys_for_lend_lease(w, host, CountryId(p.buyer)).floor();
        if need > free && need > 0.0 {
            n = aoww_types::cast::f64_to_i64((n as f64 * free / need).floor());
        }
        if n <= 0 {
            return;
        }
        Some((route, aoww_types::cast::f64_to_u32(lend_lease_convoy_points(w, kind, n).ceil().min(free))))
    };
    let mut cargo = if protect_exact {
        if kind.stock_slot().is_some() {
            super::market_models::market_generic_land_cargo(w, super::CountryId(p.seller), kind, n)
        } else {
            super::market_models::aircraft::market_generic_aircraft_cargo(w, super::CountryId(p.seller), kind, n)
        }
    } else {
        Cargo::default()
    };
    match (kind.stock_slot(), plane_index(kind)) {
        (Some(slot), _) => {
            if !protect_exact && let Some(s) = cargo.land.get_mut(slot) {
                *s = n;
            }
        }
        (None, Some(pi)) => {
            if !protect_exact && let Some(s) = cargo.planes.get_mut(pi) {
                *s = n;
            }
        }
        _ => return,
    }
    if let Some(c) = w.commerce.equipment_market.purchase_contracts.get_mut(i) {
        c.paid -= n * i64::from(c.unit_price);
        c.remaining -= aoww_types::cast::to_u32(n);
        c.tracked_shipped = c.tracked_shipped.saturating_add(aoww_types::cast::to_u64(n));
    }
    ship_cargo(w, host, p.seller, p.buyer, cargo, sea, p.id);
}

/// A market delivery reached its buyer.
pub fn purchase_landed(w: &mut World, contract: u32, units: u64) {
    let (mut econ, _) = crate::world_view::split(w);
    purchase_landed_in(&mut econ, contract, units)
}

pub fn purchase_landed_in(econ: &mut crate::world_view::EconomyMut<'_>, contract: u32, units: u64) {
    if let Some(p) = econ.commerce.equipment_market.purchase_contracts.iter_mut().find(|p| p.id == contract) {
        p.delivered = p.delivered.saturating_add(units);
    }
}

pub fn note_market_cargo_lost(w: &mut World, contract: u32, units: u64) {
    let (mut econ, _) = crate::world_view::split(w);
    note_market_cargo_lost_in(&mut econ, contract, units)
}

pub fn note_market_cargo_lost_in(econ: &mut crate::world_view::EconomyMut<'_>, contract: u32, units: u64) {
    if let Some(p) = econ.commerce.equipment_market.purchase_contracts.iter_mut().find(|p| p.id == contract) {
        p.tracked_sunk = p.tracked_sunk.saturating_add(units).min(p.tracked_shipped);
    }
}

/// Offers, contracts, subsidies, embargoes and market access.
pub fn state_market(w: &mut World, host: &dyn EconomyHost, b: &mut Bin) {
    if b.writing() && !super::market_models::exact_market_state_valid(w, host) {
        b.fail("invalid exact market state");
        return;
    }
    b.vec(&mut w.commerce.equipment_market.equipment_offers);
    b.vec(&mut w.commerce.equipment_market.purchase_contracts);
    b.vec(&mut w.commerce.equipment_market.equipment_subsidies);
    b.vec(&mut w.diplomacy.embargoes);
    b.vec(&mut w.diplomacy.market_access);
    if !b.writing() && !b.is_err() {
        let n = w.st.n_countries;
        let c = |x: u16| (x as usize) < n;
        let traded = |kind: u8, model: u32| if model == 0 { market_kind(kind) } else { market_model_kind(kind) };
        let bad = w.commerce.equipment_market.equipment_offers.pairs().any(|[a, b]| a.key() >= b.key())
            || w.commerce
                .equipment_market
                .equipment_offers
                .iter()
                .any(|o| !c(o.seller) || traded(o.kind, o.model).is_none() || o.price > 2 || o.amount == 0)
            || w.commerce.equipment_market.purchase_contracts.iter().any(|p| {
                !c(p.buyer)
                    || !c(p.seller)
                    || p.buyer == p.seller
                    || traded(p.kind, p.model).is_none()
                    || p.id == 0
                    || p.tracked_sunk > p.tracked_shipped
            })
            || w.commerce.equipment_market.equipment_subsidies.iter().any(|s| !c(s.country) || s.sellers.iter().any(|&x| !c(x)))
            || w.diplomacy.embargoes.pairs().any(|[a, b]| a >= b)
            || w.diplomacy.embargoes.iter().any(|&(a, x)| !c(a) || !c(x) || a == x)
            || w.diplomacy.market_access.pairs().any(|[a, b]| a >= b)
            || w.diplomacy.market_access.iter().any(|&(a, x)| !c(a) || !c(x) || a >= x);
        if bad || !super::market_models::exact_market_state_valid(w, host) {
            b.fail("invalid market state");
        }
    }
}
