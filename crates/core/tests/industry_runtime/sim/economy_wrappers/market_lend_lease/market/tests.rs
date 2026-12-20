//! Installed-data market scenarios. Synthetic cases run in equipment_contracts.
use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::EquipmentType;
use crate::sim::WarMode;
use crate::sim::market::buy_from_market;
use crate::sim::market::cancel_purchase;
use crate::sim::market::check_purchase;
use crate::sim::market::set_market_offer;
use crate::sim::market::subsidy_applies;
use crate::sim::market::tick_market;
use crate::testkit::script;

const INF: u8 = EquipmentType::InfantryWeapons as u8;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_batch_789_market_real_cancelled_atlantic_delivery() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (usa, eng) = (data.tag("USA").unwrap(), data.tag("ENG").unwrap());
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    w.equipment.stockpiles[eng as usize][slot] = 50_000;
    set_market_offer(&mut w, CountryId(eng), INF, 5_000, 1);
    let old = buy_from_market(&mut w, CountryId(usa), CountryId(eng), INF, 300, 1).unwrap();
    w.commerce.equipment_market.purchase_contracts[0].paid = 300 * w.commerce.equipment_market.purchase_contracts[0].unit_price as i64;
    w.commerce.equipment_market.purchase_contracts[0].next_delivery = w.day;
    tick_market(&mut w);
    let shipment = w.commerce.lend_lease.lend_lease_shipments.iter().find(|s| s.contract == old).unwrap().clone();
    assert_eq!(shipment.land[slot], 300);
    assert_eq!(shipment.convoy_owner(), usa);
    cancel_purchase(&mut w, old);
    let new = buy_from_market(&mut w, CountryId(usa), CountryId(eng), INF, 100, 1).unwrap();
    assert!(new > old);
    let before = w.equipment.stockpiles[usa as usize][slot];
    w.day = shipment.arrives;
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.equipment.stockpiles[usa as usize][slot], before + 300);
    assert_eq!(
        (w.commerce.equipment_market.purchase_contracts[0].id, w.commerce.equipment_market.purchase_contracts[0].delivered),
        (new, 0)
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_market_defines_subsidy_triggers_and_a_sea_delivery() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (d.market_delivery_days, d.market_ic_to_cic, d.market_max_factories, d.market_low_price, d.market_high_price),
        (30, 2.0, 15, 0.75, 1.25)
    );
    assert_eq!((d.market_subsidy_speed, d.base_civ_factory_speed, d.embargo_cost), (1.0, 4.0, 100.0));
    assert_eq!(
        (d.market_accept_same_ideology, d.market_accept_nap, d.market_accept_competing_factions, d.market_accept_embargo),
        (15.0, 25.0, -30.0, -200.0)
    );
    assert_eq!(
        (d.ai_market_every, d.ai_market_civ_ratio, d.ai_market_sale_ratio, d.ai_market_chunk_cic, d.ai_market_deliveries),
        (11, 0.1, 0.2, 150.0, 10)
    );
    let (usa, eng, ger) = (data.tag("USA").unwrap(), data.tag("ENG").unwrap(), data.tag("GER").unwrap());
    // A vanilla seller trigger: Britain is no fascist seller, Germany is.
    if w.st.decision_data.scripted_triggers.contains_key("is_fascist_seller_trigger") {
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script("add_equipment_subsidy = { cic = 100 equipment_type = infantry_equipment seller_trigger = is_fascist_seller_trigger }"),
            usa,
        );
        let s = w.commerce.equipment_market.equipment_subsidies.last().unwrap().clone();
        assert!(subsidy_applies(&w, &s, INF, CountryId(ger)));
        assert!(!subsidy_applies(&w, &s, INF, CountryId(eng)));
    }
    // America buys British rifles: over the Atlantic in American convoys.
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    w.equipment.stockpiles[eng as usize][slot] = 50_000;
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(crate::sim::EconomyCommand::SetMarketOffer { owner: CountryId(eng), kind: INF, amount: 5_000, price: 1 }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::SetMarketOffer { owner: CountryId(eng), kind: INF, amount: 5_000, price: 1 })],
    );
    assert_eq!(check_purchase(&w, CountryId(usa), CountryId(eng), INF, 300, 15), Ok(()));
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Economy(crate::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(usa),
            seller: CountryId(eng),
            kind: INF,
            amount: 300,
            factories: 15,
        }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(usa),
            seller: CountryId(eng),
            kind: INF,
            amount: 300,
            factories: 15,
        })],
    );
    let before = w.equipment.stockpiles[usa as usize][slot];
    let every = w.st.defines.market_delivery_days;
    for _ in 0..every + 1 {
        tick_market(&mut w);
        w.day += 1;
    }
    let ship = w.commerce.lend_lease.lend_lease_shipments.iter().find(|s| s.contract != 0).cloned().expect("at sea");
    assert_eq!((ship.sender, ship.receiver, ship.land[slot]), (eng, usa, 300));
    assert_eq!(ship.convoy_owner(), usa, "the buyer's convoys");
    while w.commerce.lend_lease.lend_lease_shipments.iter().any(|s| s.contract != 0) {
        crate::sim::lend_lease::tick_lend_lease(&mut w);
        tick_market(&mut w);
        w.day += 1;
    }
    assert_eq!(w.equipment.stockpiles[usa as usize][slot], before + 300);
    assert!(w.commerce.equipment_market.purchase_contracts.is_empty(), "fully delivered");
}
