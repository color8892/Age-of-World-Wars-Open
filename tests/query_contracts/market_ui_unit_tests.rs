use crate::query::market_ui::panel;
use aoww_core::sim::EquipmentType;
#[test]
fn equipment_market_projection_has_public_offers_but_only_own_stock_and_contracts() {
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    w.equipment.stockpiles[0][0] = 30;
    w.equipment.stockpiles[1][0] = 987_654;
    w.commerce.equipment_market.equipment_offers =
        vec![aoww_core::sim::MarketOffer { seller: 1, kind: 0, model: 0, amount: 10, price: 1, captured: false }];
    w.commerce.equipment_market.purchase_contracts =
        vec![aoww_core::sim::PurchaseContract { id: 1, seller: 1, buyer: 0, kind: 0, ..Default::default() }];
    let before = aoww_core::testkit::world_bytes(&w);
    let projected = panel(&aoww::query::RULES, &w, 0, 11, 1);
    assert_eq!(projected.inventory.iter().find(|r| r.kind == EquipmentType::InfantryWeapons && r.model == 0).unwrap().stock, 30);
    assert_eq!(projected.offers.len(), 1);
    assert_eq!(projected.offers[0].amount, 10);
    assert_eq!(projected.contracts.len(), 1);
    assert!(projected.contracts[0].cancellable);
    assert!(projected.offers[0].blocked.is_some());
    assert!(projected.inventory.iter().filter(|r| r.model == 0).all(|r| !r.kind.is_missile() && !r.kind.requires_native_land_model()));
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    let foreign = panel(&aoww::query::RULES, &w, 1, 1, 1);
    assert!(!foreign.contracts.iter().find(|c| c.id == 1).unwrap().cancellable);
    assert!(panel(&aoww::query::RULES, &w, u16::MAX, 1, 1).inventory.is_empty());
}
