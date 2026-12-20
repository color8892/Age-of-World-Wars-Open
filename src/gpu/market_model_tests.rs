//! Model-specific market selections keep row identities and action identities distinct.
use super::*;
use crate::view::economy_ui::{EquipmentOfferView, MarketInventoryView};

fn panel() -> EquipmentMarketPanel {
    let mut p = EquipmentMarketPanel { owner: 0, revision: 4, open: true, max_factories: 15, ..Default::default() };
    for (model, name) in [(0, None), (17, Some("Cheap")), (18, Some("Costly"))] {
        p.offers.push(EquipmentOfferView {
            seller: 1,
            seller_tag: "BBB".into(),
            kind: EquipmentType::InfantryWeapons,
            model,
            model_name: name.map(str::to_owned),
            equipment: name.map(|_| "infantry_equipment_1".into()),
            amount: 10,
            price: 1,
            unit_price: if model == 18 { 370 } else { 100 },
            blocked: None,
            captured: false,
        });
        p.inventory.push(MarketInventoryView {
            kind: EquipmentType::InfantryWeapons,
            model,
            model_name: name.map(str::to_owned),
            equipment: name.map(|_| "infantry_equipment_1".into()),
            stock: 10,
            offered: 2,
            price: 1,
            captured: false,
        });
    }
    p
}

#[test]
fn market_model_ui_same_seller_kind_distinct_models_select_the_exact_purchase() {
    let p = panel();
    let mut state = MarketUi::default();
    let mut ids = std::collections::BTreeSet::new();
    for model in [0, 17, 18] {
        click(&mut state, &p, &format!("market_offer_1_0_{model}")).unwrap();
        let action = click(&mut state, &p, "market_purchase").unwrap().unwrap();
        assert!(matches!(action.action, Action::MarketBuy {model: Some(id), ..} if id == model));
        assert!(ids.insert(action.command_id), "different exact models need distinct request fingerprints");
    }
    click(&mut state, &p, "market_offer_1_0").unwrap();
    assert!(
        matches!(click(&mut state, &p, "market_purchase").unwrap().unwrap().action, Action::MarketBuy { model: Some(0), .. }),
        "old row ID cannot ambiguously select a named model"
    );
    assert!(click(&mut state, &p, "market_offer_1_0_19").is_err());
    let mut changed = p.clone();
    changed.offers.retain(|r| r.model != 18);
    state.selected_offer = Some((1, EquipmentType::InfantryWeapons, 18, false));
    assert!(click(&mut state, &changed, "market_purchase").is_err(), "a vanished exact offer never falls back to another model");
}

#[test]
fn market_model_ui_exact_stock_selection_withdrawal_and_blocking_keep_model() {
    let mut p = panel();
    let mut state = MarketUi::default();
    click(&mut state, &p, "market_sell").unwrap();
    click(&mut state, &p, "market_stock_0_18").unwrap();
    assert_eq!(state.amount, 2);
    state.amount = 0;
    let request = click(&mut state, &p, "market_publish").unwrap().unwrap();
    assert!(matches!(request.action, Action::MarketOffer { model: Some(18), amount: 0, .. }));
    p.inventory.retain(|r| r.model != 18);
    assert!(click(&mut state, &p, "market_publish").is_err());
    assert!(click(&mut state, &p, "market_stock_0_999").is_err());
    click(&mut state, &p, "market_buy").unwrap();
    p.offers.iter_mut().find(|r| r.model == 17).unwrap().blocked = Some("ENGINE_MARKET_QUANTITY".into());
    click(&mut state, &p, "market_offer_1_0_17").unwrap();
    assert!(click(&mut state, &p, "market_purchase").is_err());
    state.pending = true;
    assert!(click(&mut state, &p, "market_offer_1_0_18").is_err());
}

#[test]
fn air_model_market_gui_uses_the_actual_air_inventory_and_keeps_model_in_both_orders() {
    let (mut world, source, _, _) = crate::testkit::aircraft_conversion_world();
    for s in 0..crate::testkit::state_count(&world) {
        crate::testkit::set_state_factories(&mut world, s, 20, 0, 0);
    }
    let mut runtime = crate::player::Runtime::from_world(&world);
    let mut state = MarketUi::default();
    let sell = crate::query::market_ui::panel(&crate::query::RULES, &world, 0, 3, 1);
    click(&mut state, &sell, "market_sell").unwrap();
    click(&mut state, &sell, &format!("market_stock_{}_{}", EquipmentType::Fighter as u8, source)).unwrap();
    state.amount = 3;
    let request = click(&mut state, &sell, "market_publish").unwrap().unwrap();
    assert!(matches!(&request.action,Action::MarketOffer {equipment,model:Some(model),amount:3,..}
        if equipment==EquipmentType::Fighter.id()&&*model==source));
    runtime.execute(&mut world, 0, &request).unwrap();
    let buy = crate::query::market_ui::panel(&crate::query::RULES, &world, 1, 2, 1);
    state.selected_offer = None;
    state.amount = 2;
    click(&mut state, &buy, "market_buy").unwrap();
    click(&mut state, &buy, &format!("market_offer_0_{}_{}", EquipmentType::Fighter as u8, source)).unwrap();
    assert!(matches!(click(&mut state,&buy,"market_purchase").unwrap().unwrap().action,
        Action::MarketBuy {model:Some(model),amount:2,..} if model==source));
}
