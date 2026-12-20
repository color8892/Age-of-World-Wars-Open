//! Installed-data market scenarios. Synthetic cases run in equipment_contracts.
use crate::sim::CountryId;
use crate::sim::EquipmentType;
use crate::sim::WarMode;
use crate::sim::market::cancel_purchase;
use crate::sim::market::tick_market;
use crate::sim::market_models::buy_model_from_market;
use crate::testkit::script;

const KIND: u8 = EquipmentType::InfantryWeapons as u8;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native equipment and Atlantic sea routes")]
fn model_market_native_atlantic_dispatch_and_public_reload_keep_exact_model() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let seller = data.tag("ENG").unwrap();
    let buyer = data.tag("USA").unwrap();
    w.session.human_country = Some(seller);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=MarketNativeRifle type=infantry_equipment_1 allow_without_tech=yes}"),
        seller,
    );
    let model = w.equipment.equipment_designs[seller as usize].iter().find(|d| d.name == "MarketNativeRifle").unwrap().id;
    let design = crate::sim::equipment_inventory::equipment_design_any(&w, model).unwrap();
    let price = (design.effective_ic_cost() as f64 * w.st.defines.market_ic_to_cic as f64).round() as u32;
    assert_eq!(crate::sim::market_models::market_model_unit_price(&w, KIND, model, 1), Ok(price));
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(seller),
        CountryId(seller),
        "infantry_equipment_1",
        "MarketNativeRifle",
        100,
    )
    .unwrap();
    crate::sim::market_models::set_market_model_offer(&mut w, CountryId(seller), KIND, model, 100, 1).unwrap();
    let id = buy_model_from_market(&mut w, CountryId(buyer), CountryId(seller), KIND, model, 20, 1).unwrap();
    w.commerce.equipment_market.purchase_contracts.iter_mut().find(|p| p.id == id).unwrap().paid = 20 * price as i64;
    w.day = w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == id).unwrap().next_delivery;
    tick_market(&mut w);
    let packet = w.commerce.lend_lease.lend_lease_shipments.iter().find(|s| s.contract == id).unwrap();
    assert_eq!(packet.market_model, model);
    assert!(!packet.market_arrived);
    assert_eq!(packet.models.count(model), 20);
    assert!(packet.route.provinces.iter().any(|&p| w.st.map.defs[p as usize].kind == crate::map::ProvKind::Sea));
    let arrival = packet.arrives;
    let before = w.equipment.named_inventory.stock[buyer as usize].count(model);
    let path = crate::testkit::TempSave::new("native-market");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let Some((mut loaded, _)) = crate::testkit::real_world(WarMode::None) else { return };
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    cancel_purchase(&mut loaded, id);
    loaded.day = arrival;
    crate::sim::lend_lease::tick_lend_lease(&mut loaded);
    assert_eq!(loaded.equipment.named_inventory.stock[buyer as usize].count(model), before + 20);
    assert!(loaded.commerce.lend_lease.lend_lease_shipments.iter().all(|s| s.contract != id));
}
