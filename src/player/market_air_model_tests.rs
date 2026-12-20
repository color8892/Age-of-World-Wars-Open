//! AIR market semantic identities, private stock and persisted receipts.
use crate::player::{Action, ActionRequest, Query, Runtime, query};
use crate::sim::CountryId;
use crate::sim::{EquipmentType, World};
use serde_json::Value;

fn fixture() -> (World, u32, u32) {
    let (mut w, source, target, _) = crate::testkit::aircraft_conversion_world();
    for state in 0..crate::testkit::state_count(&w) {
        crate::testkit::set_state_factories(&mut w, state, 20, 0, 0);
    }
    (w, source, target)
}
fn run(w: &mut World, runtime: &mut Runtime, owner: u16, id: &str, action: Action) -> (ActionRequest, Value) {
    let request = ActionRequest { command_id: id.into(), player_revision: runtime.revision, action };
    let result = runtime.execute(w, owner, &request).unwrap();
    (request, result)
}
fn offer(model: u32, amount: u32) -> Action {
    Action::MarketOffer {
        equipment: EquipmentType::Fighter.id().into(),
        model: Some(model),
        amount,
        price: "normal".into(),
        captured: false,
    }
}
fn rows(w: &World, owner: u16, topic: &str) -> Value {
    query(w, owner, w.session.player_command_journal.revision, &Query { topic: topic.into(), ..Default::default() }, None).unwrap()["items"]
        .clone()
}

#[test]
fn air_model_market_json_projects_actual_inventory_buys_exact_model_and_replays_after_save() {
    let (mut w, source, _) = fixture();
    let mut seller = Runtime::from_world(&w);
    let inventory = rows(&w, 0, "market_inventory");
    assert!(inventory.as_array().unwrap().iter().any(|r| r["model"] == source && r["stock"] == 10));
    assert!(rows(&w, 1, "market_inventory").as_array().unwrap().iter().all(|r| r["model"] == 0));
    run(&mut w, &mut seller, 0, "list-air-model", offer(source, 5));
    let public = rows(&w, 1, "market_offers");
    let listing = public.as_array().unwrap().iter().find(|r| r["model"] == source).unwrap();
    assert_eq!(listing["equipment"], EquipmentType::Fighter.id());
    assert_eq!(listing["model_name"], "Refit source");
    assert!(listing.get("stock").is_none());
    w.session.human_country = Some(1);
    let mut buyer = Runtime::from_world(&w);
    let (request, receipt) = run(
        &mut w,
        &mut buyer,
        1,
        "buy-air-model",
        Action::MarketBuy {
            seller: "GER".into(),
            equipment: EquipmentType::Fighter.id().into(),
            model: Some(source),
            amount: 2,
            factories: 1,
            captured: false,
        },
    );
    let id = w.commerce.equipment_market.purchase_contracts[0].id;
    assert_eq!(w.commerce.equipment_market.purchase_contracts[0].model, source);
    let contracts = rows(&w, 1, "market_contracts");
    assert_eq!(contracts[0]["model"], source);
    assert!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), source).is_none());
    let path = crate::testkit::TempSave::new("air-market-player");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut restarted = Runtime::from_world(&loaded);
    aoww_core::assert_world_unchanged!(loaded, {
        assert_eq!(restarted.execute(&mut loaded, 1, &request).unwrap(), receipt);
    });
    assert_eq!(rows(&loaded, 1, "market_contracts"), contracts);
    run(&mut loaded, &mut restarted, 1, "cancel-air-model", Action::MarketCancel { contract: id });
    assert!(loaded.commerce.equipment_market.purchase_contracts.is_empty());
}

#[test]
fn air_model_market_json_cannot_publish_unheld_foreign_models_or_bad_quantities() {
    let (mut w, source, target) = fixture();
    let mut runtime = Runtime::from_world(&w);
    let config = std::collections::BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "refit_gun".into()),
        ("engine_type_slot".into(), "refit_engine_1".into()),
    ]);
    let (foreign, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(1), "refit_plane_1", "Private foreign plane", &config)
            .unwrap();
    let before = crate::testkit::world_bytes(&w);
    assert!(!rows(&w, 0, "market_inventory").to_string().contains("Private foreign plane"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    for (index, action) in [
        offer(source, 11),
        offer(target, 1),
        offer(foreign, 1),
        offer(u32::MAX, 1),
        Action::MarketOffer {
            equipment: EquipmentType::Cas.id().into(),
            model: Some(source),
            amount: 1,
            price: "normal".into(),
            captured: false,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let before = crate::testkit::world_bytes(&w);
        let revision = runtime.revision;
        let request = ActionRequest { command_id: format!("invalid-air-model-{index}"), player_revision: revision, action };
        assert!(runtime.execute(&mut w, 0, &request).is_err());
        assert_eq!(runtime.revision, revision);
        assert_eq!(crate::testkit::world_bytes(&w), before);
    }
}
