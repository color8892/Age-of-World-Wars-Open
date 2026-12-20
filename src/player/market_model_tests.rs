//! Exact-model market JSON, public listing privacy and persistent receipt witnesses.
//! STAGED only; the physical payment/shipment/pending state machine has separate Core tests.
use super::*;
use crate::sim::CountryId;
use crate::sim::{Command, EquipmentType, WarMode};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::testkit::strict_script as script;
fn unique(label: &str) -> std::path::PathBuf {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("aoww-market-json-{label}-{}-{now}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)))
}
fn fixture() -> (World, u32, u32) {
    // The same real loader/variant path as the staged Core fixture; no hand-built invalid DesignPlan.
    let dir = unique("equipment");
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("equipment.txt");
    std::fs::write(&path, "equipments={ infantry_equipment={is_archetype=yes type=infantry build_cost_ic=1 lend_lease_cost=1} infantry_equipment_1={archetype=infantry_equipment build_cost_ic=1} infantry_equipment_2={archetype=infantry_equipment build_cost_ic=3.7} }").unwrap();
    let equipment = crate::equipment::load(&dir).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    let data = crate::testkit::grid_data(24, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
    w.alive.fill(true);
    w.session.human_country = Some(0);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.production.build_manual.fill(true);
    w.focus.manual.fill(true);
    for stock in &mut w.equipment.stockpiles {
        stock.fill(0);
    }
    for stock in &mut w.equipment.captured {
        stock.fill(0);
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=Cheap type=infantry_equipment_1 allow_without_tech=yes}"),
        0,
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=Costly type=infantry_equipment_2 allow_without_tech=yes}"),
        0,
    );
    let cheap = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Cheap").unwrap().id;
    let costly = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Costly").unwrap().id;
    w.equipment.stockpiles[0][0] = 20;
    w.equipment.named_inventory.stock[0].0.insert(cheap, 10);
    w.equipment.named_inventory.stock[0].0.insert(costly, 10);
    (w, cheap, costly)
}
fn request(runtime: &Runtime, id: &str, action: Value) -> ActionRequest {
    serde_json::from_value(json!({"command_id":id,"player_revision":runtime.revision,"action":action})).unwrap()
}
fn run(w: &mut World, runtime: &mut Runtime, owner: u16, id: &str, action: Value) -> (ActionRequest, Value) {
    let req = request(runtime, id, action);
    let receipt = runtime.execute(w, owner, &req).unwrap();
    (req, receipt)
}
fn offer(model: u32, amount: u32) -> Value {
    json!({"kind":"market_offer","equipment":EquipmentType::InfantryWeapons.id(),"model":model,"amount":amount,"price":"normal"})
}
fn buy(model: u32, amount: u32) -> Value {
    json!({"kind":"market_buy","seller":"AAA","equipment":EquipmentType::InfantryWeapons.id(),"model":model,"amount":amount,"factories":1})
}
fn rows(w: &World, owner: u16, topic: &str) -> Value {
    query(w, owner, w.session.player_command_journal.revision, &Query { topic: topic.into(), ..Default::default() }, None).unwrap()["items"]
        .clone()
}
fn refuse(w: &mut World, runtime: &mut Runtime, owner: u16, id: &str, action: Value) {
    let req = request(runtime, id, action);
    let bytes = crate::testkit::world_bytes(w);
    let revision = runtime.revision;
    assert!(runtime.execute(w, owner, &req).is_err());
    assert_eq!(runtime.revision, revision);
    assert_eq!(crate::testkit::world_bytes(w), bytes);
}
struct TempSave(std::path::PathBuf);
impl Drop for TempSave {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn fresh(w: &mut World) -> World {
    let bytes = crate::testkit::world_bytes(w);
    let checksum = aoww_core::sim::world_day::checksum(w);
    let path = TempSave(unique("public.aoww"));
    aoww_core::sim::save_state::save_to(w, &path.0).unwrap();
    let (mut loaded, _, _) = fixture(); // independently built source/static data, no clone reader
    aoww_core::sim::save_state::load_from(&mut loaded, &path.0).unwrap();
    assert_eq!(crate::testkit::world_bytes(&loaded), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    assert_eq!(crate::testkit::world_bytes(w), bytes, "writer is pure");
    loaded
}

#[test]
fn market_model_json_legacy_missing_field_preserves_serialized_receipt_fingerprint_and_zero_behavior() {
    #[derive(serde::Serialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum LegacyAction {
        MarketOffer { equipment: String, amount: u32, price: String },
    }
    #[derive(serde::Serialize)]
    struct LegacyRequest {
        command_id: String,
        player_revision: u64,
        action: LegacyAction,
    }
    let (mut w, _, _) = fixture();
    let mut runtime = Runtime::from_world(&w);
    let action = json!({"kind":"market_offer","equipment":EquipmentType::InfantryWeapons.id(),"amount":3,"price":"normal"});
    let req = request(&runtime, "legacy-market-offer", action);
    let legacy = LegacyRequest {
        command_id: req.command_id.clone(),
        player_revision: req.player_revision,
        action: LegacyAction::MarketOffer { equipment: EquipmentType::InfantryWeapons.id().into(), amount: 3, price: "normal".into() },
    };
    assert_eq!(
        serde_json::to_string(&(0u16, &req)).unwrap(),
        serde_json::to_string(&(0u16, &legacy)).unwrap(),
        "omitted model must stay omitted; serializing model:null would break persisted fingerprints"
    );
    let receipt = runtime.execute(&mut w, 0, &req).unwrap();
    assert_eq!(w.commerce.equipment_market.equipment_offers[0].model, 0);
    let mut loaded = fresh(&mut w);
    aoww_core::assert_world_unchanged!(loaded, {
        assert_eq!(Runtime::from_world(&loaded).execute(&mut loaded, 0, &req).unwrap(), receipt);
    });
    run(&mut w, &mut runtime, 0, "explicit-zero", offer(0, 4));
    assert_eq!(w.commerce.equipment_market.equipment_offers.len(), 1);
    assert_eq!(w.commerce.equipment_market.equipment_offers[0].model, 0);
    w.session.human_country = Some(1);
    let mut runtime = Runtime::from_world(&w);
    run(
        &mut w,
        &mut runtime,
        1,
        "legacy-buy",
        json!({"kind":"market_buy","seller":"AAA","equipment":EquipmentType::InfantryWeapons.id(),"amount":1,"factories":1}),
    );
    assert_eq!(w.commerce.equipment_market.purchase_contracts[0].model, 0);
}

#[test]
fn market_model_json_public_offers_identify_models_without_disclosing_other_stock() {
    let (mut w, cheap, costly) = fixture();
    let mut runtime = Runtime::from_world(&w);
    run(&mut w, &mut runtime, 0, "cheap-listing", offer(cheap, 3));
    run(&mut w, &mut runtime, 0, "costly-listing", offer(costly, 4));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=Secret type=infantry_equipment_1 allow_without_tech=yes}"),
        2,
    );
    let secret = w.equipment.equipment_designs[2].iter().find(|d| d.name == "Secret").unwrap().id;
    w.equipment.stockpiles[2][0] = 987_654;
    w.equipment.named_inventory.stock[2].0.insert(secret, 123);
    let before = crate::testkit::world_bytes(&w);
    let public = rows(&w, 1, "market_offers");
    assert_eq!(public.as_array().unwrap().len(), 2);
    let low = public.as_array().unwrap().iter().find(|r| r["model"] == cheap).unwrap();
    let high = public.as_array().unwrap().iter().find(|r| r["model"] == costly).unwrap();
    assert_eq!(low["model_name"], "Cheap");
    assert_eq!(high["model_name"], "Costly");
    assert_eq!(low["unit_price"], aoww_core::sim::market_models::market_model_unit_price(&w, 0, cheap, 1).unwrap());
    assert_eq!(high["unit_price"], aoww_core::sim::market_models::market_model_unit_price(&w, 0, costly, 1).unwrap());
    assert!(high["unit_price"].as_u64().unwrap() > low["unit_price"].as_u64().unwrap());
    for row in public.as_array().unwrap() {
        assert!(row.get("stock").is_none());
    }
    assert!(!public.to_string().contains("Secret"));
    assert!(!public.to_string().contains("987654"));
    let inventory = rows(&w, 1, "market_inventory");
    assert!(inventory.as_array().unwrap().iter().all(|r| r["model"] == 0), "no foreign catalog enumeration in our empty inventory");
    assert!(rows(&w, 2, "market_contracts").as_array().unwrap().is_empty());
    let misleading_target =
        query(&w, 1, 0, &Query { topic: "market_inventory".into(), target: Some(2), ..Default::default() }, None).unwrap();
    assert_eq!(misleading_target["items"], inventory, "target selector cannot switch a private stock owner");
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn market_model_json_exact_contract_fresh_save_replay_and_foreign_cancellation_are_atomic() {
    let (mut w, cheap, costly) = fixture();
    let mut runtime = Runtime::from_world(&w);
    run(&mut w, &mut runtime, 0, "cheap-listing", offer(cheap, 5));
    run(&mut w, &mut runtime, 0, "costly-listing", offer(costly, 4));
    run(&mut w, &mut runtime, 0, "withdraw-cheap-only", offer(cheap, 0));
    assert!(!w.commerce.equipment_market.equipment_offers.iter().any(|o| o.model == cheap));
    assert_eq!(w.commerce.equipment_market.equipment_offers.iter().find(|o| o.model == costly).unwrap().amount, 4);
    run(&mut w, &mut runtime, 0, "relist-cheap", offer(cheap, 5));
    w.session.human_country = Some(1);
    let mut runtime = Runtime::from_world(&w);
    let (req, receipt) = run(&mut w, &mut runtime, 1, "buy-costly", buy(costly, 2));
    let contract = &w.commerce.equipment_market.purchase_contracts[0];
    let id = contract.id;
    assert_eq!(contract.model, costly);
    assert_eq!(contract.remaining, 2);
    assert_eq!(contract.unit_price, aoww_core::sim::market_models::market_model_unit_price(&w, 0, costly, 1).unwrap());
    assert_eq!(w.commerce.equipment_market.equipment_offers.iter().find(|o| o.model == cheap).unwrap().amount, 5);
    assert!(w.equipment.equipment_designs[1].is_empty(), "a purchase grants no domestic manufacturing design");
    assert!(w.commerce.equipment_market.licenses.is_empty(), "a purchase grants no production license");
    let projection = rows(&w, 1, "market_contracts");
    assert_eq!(projection[0]["model"], costly);
    assert_eq!(projection[0]["model_name"], "Costly");
    assert_eq!(projection[0]["can_cancel"], true);
    assert_eq!(projection[0]["unit_price"], contract.unit_price);
    let mut loaded = fresh(&mut w);
    let before = crate::testkit::world_bytes(&loaded);
    let mut restored = Runtime::from_world(&loaded);
    assert_eq!(restored.execute(&mut loaded, 1, &req).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    loaded.session.human_country = Some(0);
    let mut seller_runtime = Runtime::from_world(&loaded);
    refuse(&mut loaded, &mut seller_runtime, 0, "foreign-cancel", json!({"kind":"market_cancel","contract":id}));
    let before = crate::testkit::world_bytes(&loaded);
    crate::testkit::assert_statecraft_matches_preview(
        &loaded,
        &Command::Economy(crate::sim::EconomyCommand::CancelPurchase { owner: CountryId(0), contract: id }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Economy(crate::sim::EconomyCommand::CancelPurchase { owner: CountryId(0), contract: id })],
    );
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    loaded.session.human_country = Some(1);
    let mut buyer_runtime = Runtime::from_world(&loaded);
    run(&mut loaded, &mut buyer_runtime, 1, "buyer-cancel", json!({"kind":"market_cancel","contract":id}));
    assert!(loaded.commerce.equipment_market.purchase_contracts.is_empty());
}

#[test]
fn market_model_json_invalid_or_captured_only_exact_stock_never_partially_mutates() {
    let (mut w, cheap, costly) = fixture();
    let mut runtime = Runtime::from_world(&w);
    for (id, action) in [
        ("unknown-model", offer(u32::MAX, 1)),
        ("wrong-kind", json!({"kind":"market_offer","equipment":EquipmentType::Artillery.id(),"model":cheap,"amount":1,"price":"normal"})),
        ("too-much", offer(cheap, 11)),
    ] {
        refuse(&mut w, &mut runtime, 0, id, action);
    }
    // Costly pieces exist only in captured inventory, which is excluded by the new market contract.
    w.equipment.named_inventory.stock[0].0.remove(&costly);
    w.equipment.stockpiles[0][0] -= 10;
    w.equipment.named_inventory.captured[0].0.insert(costly, 10);
    w.equipment.captured[0][0] += 10;
    refuse(&mut w, &mut runtime, 0, "captured-only", offer(costly, 1));
    run(&mut w, &mut runtime, 0, "legal-cheap", offer(cheap, 4));
    w.session.human_country = Some(1);
    let mut runtime = Runtime::from_world(&w);
    refuse(&mut w, &mut runtime, 1, "buy-wrong-model", buy(costly, 1));
    refuse(&mut w, &mut runtime, 1, "buy-overflow-model", buy(u32::MAX, 1));
    refuse(&mut w, &mut runtime, 1, "buy-too-many", buy(cheap, 5));
}
