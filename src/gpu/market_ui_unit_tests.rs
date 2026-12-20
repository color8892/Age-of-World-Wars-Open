use super::*;

#[test]
fn equipment_market_ui_orders_use_receipts_and_stale_projection_rejects() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    w.session.human_country = Some(0);
    let mut runtime = crate::player::Runtime::from_world(&w);
    let mut state = MarketUi::default();
    let panel = crate::query::market_ui::panel(&crate::query::RULES, &w, 0, state.amount, state.factories);
    click(&mut state, &panel, "market_sell").unwrap();
    click(&mut state, &panel, "market_stock_0").unwrap();
    click(&mut state, &panel, "market_more10").unwrap();
    let request = click(&mut state, &panel, "market_publish").unwrap().unwrap();
    let retry = click(&mut state, &panel, "market_publish").unwrap().unwrap();
    assert_eq!(request.command_id, retry.command_id);
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let bytes = crate::testkit::world_bytes(&w);
    assert_eq!(runtime.execute(&mut w, 0, &retry).unwrap(), receipt);
    assert_eq!(bytes, crate::testkit::world_bytes(&w));
    click(&mut state, &panel, "market_more1").unwrap();
    let stale = click(&mut state, &panel, "market_publish").unwrap().unwrap();
    assert!(runtime.execute(&mut w, 0, &stale).is_err());
    assert_eq!(bytes, crate::testkit::world_bytes(&w));
    let fresh = crate::query::market_ui::panel(&crate::query::RULES, &w, 0, state.amount, state.factories);
    state.amount = 0;
    let remove = click(&mut state, &fresh, "market_publish").unwrap().unwrap();
    runtime.execute(&mut w, 0, &remove).unwrap();
    assert!(w.commerce.equipment_market.equipment_offers.iter().all(|o| o.seller != 0));
    state.pending = true;
    assert!(click(&mut state, &fresh, "market_publish").is_err());
}

#[test]
fn equipment_market_ui_purchase_and_cancellation_are_owner_scoped() {
    let mut panel = EquipmentMarketPanel { owner: 0, revision: 4, open: true, max_factories: 15, ..Default::default() };
    panel.offers.push(crate::view::economy_ui::EquipmentOfferView {
        seller: 1,
        seller_tag: "POL".into(),
        kind: EquipmentType::InfantryWeapons,
        model: 0,
        model_name: None,
        equipment: None,
        amount: 100,
        price: 1,
        unit_price: 50,
        blocked: None,
        captured: false,
    });
    panel.contracts.push(crate::view::economy_ui::EquipmentContractView {
        id: 8,
        seller: "GER".into(),
        buyer: "POL".into(),
        kind: EquipmentType::InfantryWeapons,
        model: 0,
        model_name: None,
        equipment: None,
        unit_price: 50,
        remaining: 10,
        delivered: 0,
        sunk: 0,
        factories: 1,
        next_delivery: 30,
        cancellable: false,
    });
    let mut state = MarketUi::default();
    click(&mut state, &panel, "market_offer_1_0").unwrap();
    let request = click(&mut state, &panel, "market_purchase").unwrap().unwrap();
    assert!(matches!(request.action, Action::MarketBuy { seller, amount: 1, factories: 1, .. } if seller == "POL"));
    assert!(click(&mut state, &panel, "market_cancel_8").is_err());
    panel.contracts[0].cancellable = true;
    assert!(matches!(click(&mut state, &panel, "market_cancel_8").unwrap().unwrap().action, Action::MarketCancel { contract: 8 }));
    panel.offers[0].blocked = Some("ENGINE_MARKET_QUANTITY".into());
    assert!(click(&mut state, &panel, "market_purchase").is_err());
    assert!(click(&mut state, &panel, "market_offer_9_0").is_err());
}
