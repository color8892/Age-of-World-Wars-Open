//! The equipment market: offers and prices, contracts paid by factories and subsidies,
//! deliveries, embargoes, market access, the AI and saves.
use aoww_core::sim::lend_lease::ship_cargo;
use aoww_core::sim::market::buy_from_market;
use aoww_core::sim::market::cancel_purchase;
use aoww_core::sim::market::check_purchase;
use aoww_core::sim::market::has_market_access_with;
use aoww_core::sim::market::market_unit_price;
use aoww_core::sim::market::set_market_offer;
use aoww_core::sim::market::tick_market;
use aoww_core::sim::{Command, CountryId, EquipmentType, FULL, KINDS, MarketError, WarMode, World, lend_lease, market, market_kinds};
use aoww_core::testkit::equipment::tick_market_ai;
use std::sync::Arc;

const TAGS: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
const GER: u16 = 0;
const FRA: u16 = 1;
const ENG: u16 = 2;
const USA: u16 = 3;
const INF: u8 = EquipmentType::InfantryWeapons as u8;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &TAGS, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    for s in 0..w.st.states.len() {
        w.buildings.state_civ[s] = 20;
    }
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    w.equipment.stockpiles[USA as usize][slot] = 10_000;
    w
}

fn stock(w: &World, c: u16) -> i64 {
    w.equipment.stockpiles[c as usize][EquipmentType::InfantryWeapons.stock_slot().unwrap()]
}

use aoww_core::testkit::script;

use aoww_core::testkit::encode_world as encode;

use aoww_core::testkit::decode_world as decode;

/// Runs the market for `days` days.
fn days(w: &mut World, days: u32) {
    for _ in 0..days {
        tick_market(w);
        w.day += 1;
    }
}

fn orphan_market_cargo(w: &mut World, id: u32, seller: u16, buyer: u16, amount: i64) {
    let mut cargo = lend_lease::Cargo::default();
    cargo.land[EquipmentType::InfantryWeapons.stock_slot().unwrap()] = amount;
    ship_cargo(w, seller, buyer, cargo, Some((aoww_core::sea_route::SeaRoute::default(), 1)), id);
}

#[test]
fn market_physical_sunk_totals_survive_reload_and_settle_once() {
    let mut w = world();
    set_market_offer(&mut w, CountryId(USA), INF, 1000, 1);
    let id = buy_from_market(&mut w, CountryId(FRA), CountryId(USA), INF, 300, 1).unwrap();
    orphan_market_cargo(&mut w, id, USA, FRA, 100);
    w.commerce.equipment_market.purchase_contracts[0].tracked_shipped = 100;
    w.commerce.equipment_market.purchase_contracts[0].remaining -= 100;
    w.commerce.lend_lease.lend_lease_shipments[0].sailed = 2;
    w.commerce.lend_lease.lend_lease_shipments[0].convoys = 1;
    let bytes = encode(&w).unwrap();
    let mut loaded = world();
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let stock_before = stock(&loaded, FRA);
    loaded.day = loaded.commerce.lend_lease.lend_lease_shipments[0].arrives;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut loaded);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut loaded);
    let contract = &loaded.commerce.equipment_market.purchase_contracts[0];
    assert_eq!((contract.tracked_shipped, contract.tracked_sunk, contract.delivered), (100, 50, 50));
    assert_eq!(stock(&loaded, FRA), stock_before + 50);
    assert!(loaded.commerce.lend_lease.lend_lease_shipments.is_empty());
}

#[test]
fn backend_batch_789_market_cancelled_cargo_cannot_credit_a_new_contract() {
    for new_buyer in [FRA, GER] {
        let mut w = world();
        set_market_offer(&mut w, CountryId(USA), INF, 1_000, 1);
        let old = buy_from_market(&mut w, CountryId(FRA), CountryId(USA), INF, 300, 1).unwrap();
        orphan_market_cargo(&mut w, old, USA, FRA, 40);
        w.commerce.equipment_market.purchase_contracts[0].remaining -= 40;
        assert!(cancel_purchase(&mut w, old));
        let new = buy_from_market(&mut w, CountryId(new_buyer), CountryId(USA), INF, 100, 1).unwrap();
        assert_eq!((old, new), (1, 2));
        let before = stock(&w, FRA);
        w.day += 1;
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
        assert_eq!(stock(&w, FRA), before + 40, "old cargo keeps its original receiver");
        let contract = &w.commerce.equipment_market.purchase_contracts[0];
        assert_eq!((contract.id, contract.remaining, contract.delivered), (new, 100, 0));
    }
}

#[test]
fn backend_batch_789_market_id_overflow_rejects_before_mutation() {
    for in_flight in [false, true] {
        let mut w = world();
        set_market_offer(&mut w, CountryId(USA), INF, 1_000, 1);
        if in_flight {
            orphan_market_cargo(&mut w, u32::MAX, USA, FRA, 40);
        } else {
            buy_from_market(&mut w, CountryId(FRA), CountryId(USA), INF, 100, 1).unwrap();
            w.commerce.equipment_market.purchase_contracts[0].id = u32::MAX;
        }
        let before = aoww_core::sim::world_day::checksum(&w);
        let bytes_before = aoww_core::testkit::world_bytes(&w);
        assert_eq!(check_purchase(&w, CountryId(GER), CountryId(USA), INF, 100, 1), Err(MarketError::Invalid));
        assert_eq!(buy_from_market(&mut w, CountryId(GER), CountryId(USA), INF, 100, 1), Err(MarketError::Invalid));
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "offers, factories, contracts and cargo stay intact");
        assert_eq!(aoww_core::testkit::world_bytes(&w), bytes_before, "rejected purchase changed persisted state");
    }
}

#[test]
fn prices_follow_ic_and_the_price_level() {
    let w = world();
    let ic = EquipmentType::InfantryWeapons.ic_cost() as f64;
    let d = &w.st.defines;
    assert_eq!(market_unit_price(&w, INF, 1), (ic * d.market_ic_to_cic as f64).round() as u32, "IC_TO_CIC_FACTOR");
    assert_eq!(market_unit_price(&w, INF, 0), (ic * d.market_ic_to_cic as f64 * d.market_low_price as f64).round() as u32);
    assert_eq!(market_unit_price(&w, INF, 2), (ic * d.market_ic_to_cic as f64 * d.market_high_price as f64).round() as u32);
    assert_eq!(market_kinds("small_plane_airframe"), vec![EquipmentType::Fighter as u8, EquipmentType::Cas as u8]);
    assert_eq!(market_kinds("light_tank_chassis"), vec![EquipmentType::Tanks as u8]);
    assert_eq!(market_kinds("infantry_equipment"), vec![INF]);
    assert!(market_kinds("train_equipment").is_empty(), "trains are not traded");
}

#[test]
fn a_contract_is_paid_by_factories_and_delivers_every_period() {
    let mut w = world();
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 })],
    );
    assert_eq!(check_purchase(&w, CountryId(FRA), CountryId(USA), INF, 2_000, 2), Err(MarketError::NothingForSale));
    assert_eq!(check_purchase(&w, CountryId(FRA), CountryId(USA), INF, 500, 0), Err(MarketError::Factories));
    let civs = (aoww_core::sim::trade::free_civ_factories(&w, FRA), aoww_core::sim::trade::economy(&w)[USA as usize].1);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 500,
            factories: 2,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 500,
            factories: 2,
        })],
    );
    assert_eq!(w.commerce.equipment_market.purchase_contracts.len(), 1);
    assert_eq!(w.commerce.equipment_market.equipment_offers[0].amount, 500, "the bought units leave the offer");
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, FRA), civs.0 - 2, "the buyer assigns its factories");
    assert_eq!(aoww_core::sim::trade::economy(&w)[USA as usize].1, civs.1 + 2, "the seller earns them");
    let fra = stock(&w, FRA);
    let every = w.st.defines.market_delivery_days;
    days(&mut w, every);
    assert_eq!(stock(&w, FRA), fra, "nothing before the first delivery");
    days(&mut w, 1);
    // 2 factories x BASE_FACTORY_SPEED CIC a day for every + 1 days, at the unit price.
    let paid = 2.0 * w.st.defines.base_civ_factory_speed as f64 * 100.0 * (every + 1) as f64;
    let units = (paid / market_unit_price(&w, INF, 1) as f64).floor() as i64;
    assert_eq!(stock(&w, FRA), fra + units.min(500));
    assert_eq!(stock(&w, USA), 10_000 - units.min(500));
    // It finishes and frees the factories.
    days(&mut w, every * 10);
    assert!(w.commerce.equipment_market.purchase_contracts.is_empty());
    assert_eq!(stock(&w, FRA), fra + 500);
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, FRA), civs.0);
}

#[test]
fn a_subsidy_pays_on_top_of_the_factories() {
    let mut w = world();
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 })],
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_subsidy = { cic = 100 equipment_type = infantry_equipment seller_tags = { USA } }"),
        FRA,
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_subsidy = { cic = 100 equipment_type = artillery_equipment seller_tags = { USA } }"),
        FRA,
    );
    assert_eq!(w.commerce.equipment_market.equipment_subsidies.len(), 2);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 1_000,
            factories: 1,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 1_000,
            factories: 1,
        })],
    );
    days(&mut w, 1);
    let speed = w.st.defines.base_civ_factory_speed as i64 * 100;
    assert_eq!(
        w.commerce.equipment_market.purchase_contracts[0].paid,
        2 * speed,
        "PURCHASE_CONTRACT_SUBSIDY_BONUS_SPEED_FACTOR doubles it"
    );
    assert_eq!(w.commerce.equipment_market.equipment_subsidies[0].cic, 100 * 100 - speed);
    // A subsidy for other sellers does not pay.
    let mut other = world();
    aoww_core::testkit::assert_statecraft_matches_preview(
        &other,
        &Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut other,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 })],
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut other,
        &script("add_equipment_subsidy = { cic = 100 equipment_type = infantry_equipment seller_tags = { ENG } }"),
        FRA,
    );
    aoww_core::testkit::assert_statecraft_matches_preview(
        &other,
        &Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 1_000,
            factories: 1,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut other,
        &[Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 1_000,
            factories: 1,
        })],
    );
    days(&mut other, 1);
    assert_eq!(other.commerce.equipment_market.purchase_contracts[0].paid, speed);
}

#[test]
fn embargoes_and_closed_markets_stop_trade() {
    let mut w = world();
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetMarketOffer { owner: CountryId(USA), kind: INF, amount: 1_000, price: 1 })],
    );
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 400,
            factories: 1,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(FRA),
            seller: CountryId(USA),
            kind: INF,
            amount: 400,
            factories: 1,
        })],
    );
    assert!(has_market_access_with(&w, FRA, USA));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_market_access_with = USA"), FRA), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("send_embargo = FRA"), USA);
    assert!(aoww_core::sim::market::is_embargoed_by(&w, FRA, USA));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_embargoed_by = USA"), FRA), Some(true));
    assert!(!has_market_access_with(&w, FRA, USA));
    assert_eq!(check_purchase(&w, CountryId(FRA), CountryId(USA), INF, 10, 1), Err(MarketError::NoAccess));
    days(&mut w, 1);
    assert!(w.commerce.equipment_market.purchase_contracts.is_empty(), "the embargo ends the contract");
    assert_eq!(w.commerce.equipment_market.equipment_offers[0].amount, 1_000, "its units go back on offer");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("break_embargo = FRA"), USA);
    assert!(has_market_access_with(&w, FRA, USA));
    // The player's embargo costs EMBARGO_COST political power.
    w.politics.political_power[GER as usize] = 15_000;
    // An embargo needs some world tension.
    w.statecraft.world_tension.tension = aoww_core::sim::market::EMBARGO_TENSION;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::Embargo { owner: CountryId(GER), target: ENG, on: true }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::Embargo { owner: CountryId(GER), target: ENG, on: true })],
    );
    assert!(aoww_core::sim::market::is_embargoed_by(&w, ENG, GER));
    assert_eq!(w.politics.political_power[GER as usize], 15_000 - (w.st.defines.embargo_cost * 100.0) as i32);
    w.politics.political_power[GER as usize] = 0;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::Embargo { owner: CountryId(GER), target: FRA, on: true }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::Embargo { owner: CountryId(GER), target: FRA, on: true })],
    );
    assert!(!aoww_core::sim::market::is_embargoed_by(&w, FRA, GER), "not without the political power");
    // `can_access_market = no` closes a country's market; give_market_access opens one pair.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_access_market = no }"), FRA);
    assert!(!has_market_access_with(&w, FRA, USA));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("give_market_access = USA"), FRA);
    assert!(has_market_access_with(&w, FRA, USA));
    assert!(!has_market_access_with(&w, FRA, ENG));
}

#[test]
fn the_ai_sells_its_surplus_and_buys_what_it_lacks() {
    let mut w = world();
    // France is short of rifles: its divisions are at half strength and its store is empty.
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    w.equipment.stockpiles[FRA as usize] = [0; KINDS];
    for d in w.divisions.iter_mut().filter(|d| d.owner == FRA) {
        d.strength = FULL / 2;
    }
    w.equipment.stockpiles[USA as usize][slot] = 1_000_000;
    w.day = 0;
    tick_market_ai(&mut w);
    let offer = w.commerce.equipment_market.equipment_offers.iter().find(|o| o.seller == USA && o.kind == INF).copied();
    assert!(offer.is_some(), "America offers part of its surplus");
    let c = w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.buyer == FRA).cloned().expect("France buys");
    assert_eq!(c.kind, INF);
    assert!(c.factories >= 1 && c.factories as u32 <= w.st.defines.market_max_factories);
    // A small surplus is not worth a chunk: the offer goes.
    w.equipment.stockpiles[USA as usize][slot] = 0;
    w.day = w.st.defines.ai_market_every;
    tick_market_ai(&mut w);
    assert!(!w.commerce.equipment_market.equipment_offers.iter().any(|o| o.seller == USA && o.kind == INF));
}

#[test]
fn quick_completion_market_ai_uses_the_same_seller_trigger_as_payment() {
    for (condition, expected) in [
        (Some("original_tag = GER ROOT = { original_tag = FRA }"), GER),
        (Some("always = no"), USA),
        (Some("unknown_subsidy_condition = yes"), USA),
        (None, USA),
    ] {
        let mut w = world();
        let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
        for c in [GER, USA] {
            w.equipment.stockpiles[c as usize][slot] = 1_000_000;
        }
        w.equipment.stockpiles[FRA as usize].fill(0);
        for d in w.divisions.iter_mut().filter(|d| d.owner == FRA) {
            d.strength = FULL / 2;
        }
        w.session.human_country = Some(USA);
        set_market_offer(&mut w, CountryId(USA), INF, 100_000, 0);
        if let Some(condition) = condition {
            Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).scripted_triggers.insert("quick_seller".into(), script(condition));
        }
        // A tag listed beside a trigger must not bypass that trigger. The
        // subsidized, more expensive German offer wins only when it qualifies.
        w.commerce.equipment_market.equipment_subsidies.push(market::EquipmentSubsidy {
            country: FRA,
            cic: 100_000,
            kinds: vec![INF],
            sellers: vec![GER],
            trigger: "quick_seller".into(),
        });
        w.day = 0;
        tick_market_ai(&mut w);
        let purchase =
            w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.buyer == FRA && p.kind == INF).expect("France buys rifles");
        assert_eq!(purchase.seller, expected, "seller condition: {condition:?}");
        let before = w.commerce.equipment_market.equipment_subsidies[0].cic;
        tick_market(&mut w);
        assert_eq!(w.commerce.equipment_market.equipment_subsidies[0].cic < before, expected == GER, "selection and payment agree");
    }
}
