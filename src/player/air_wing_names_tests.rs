use super::*;
#[test]
fn player_air_unit_identity_and_capacity_are_owned_read_only_and_unknown_is_explicit() {
    use std::sync::Arc;
    let (mut w, unit, _, _) = crate::testkit::carrier_raid_world();
    let wing = unit.id;
    let source = "type=fighter need={test_plane=1} land_air_wing_size=100 carrier_air_wing_size=10";
    let block = crate::pdx::parse(source).0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_cv_fighter", &block);
    let before = aoww_core::sim::world_day::checksum(&w);
    let own = query(&w, 0, "air");
    let row = own.iter().find(|r| r["kind"] == "wing" && r["id"] == wing).unwrap();
    assert_eq!(row["unit_identity"]["unit"], "fixture_cv_fighter");
    assert_eq!(row["unit_identity"]["capacity"], 10);
    assert_eq!(row["unit_identity"]["absolute_max"], 1000);
    assert_eq!(row["unit_identity"]["status"], "known");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(!query(&w, 1, "air").iter().any(|r| r["kind"] == "wing" && r["id"] == wing));
    assert!(crate::query::client::air_wing_identity(&crate::query::RULES, &w, 1, wing).is_none());
    let (w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let row = query(&w, 0, "air").into_iter().find(|r| r["kind"] == "wing").unwrap();
    assert_eq!(row["unit_identity"]["status"], "unknown");
    assert!(row["unit_identity"]["unit"].is_null() && row["unit_identity"]["capacity"].is_null());
}
#[test]
fn player_air_names_use_owned_wing_identity_and_omit_unknown_fields() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let own = w.air.wings.iter().find(|a| a.owner == 0).unwrap().id;
    let foreign = w.air.wings.iter().find(|a| a.owner == 1).unwrap().id;
    crate::testkit::set_fixture_air_wing_name(&mut w, own, "Jagdgeschwader 232").unwrap();
    crate::testkit::set_fixture_air_wing_name(&mut w, foreign, "Foreign identity").unwrap();
    let rows = query(&w, 0, "air");
    let rows: Vec<_> = rows.iter().filter(|r| r["kind"] == "wing").collect();
    assert_eq!(rows.iter().find(|r| r["id"] == own).unwrap()["name"], "Jagdgeschwader 232");
    assert!(!rows.iter().any(|r| r["id"] == foreign));
    assert!(rows.iter().filter(|r| r["id"] != own).all(|r| r.get("name").is_none()));
    let view = crate::query::presentation::navy_air_panel(&w, 0);
    assert_eq!(view.wings.iter().find(|r| r.id == own).unwrap().name.as_deref(), Some("Jagdgeschwader 232"));
    assert!(!view.wings.iter().any(|r| r.id == foreign));
    assert_eq!(
        crate::query::presentation::air_wing_orders(&crate::query::RULES, &w, 0, own).unwrap().name.as_deref(),
        Some("Jagdgeschwader 232")
    );
    assert!(crate::query::presentation::air_wing_orders(&crate::query::RULES, &w, 0, foreign).is_none());
}

#[test]
fn player_air_split_owns_source_and_replays_once_after_reload() {
    let (mut w, unit, _, _) = crate::testkit::carrier_raid_world();
    let wing = unit.id;
    let model = crate::query::client::AirBatchQueries::new(&crate::query::RULES, &w, 0, wing)
        .view()
        .unwrap()
        .rows
        .into_iter()
        .find(|r| r.held > 0)
        .unwrap()
        .model;
    let mut rt = crate::player::Runtime::default();
    let request:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"air-split-once","player_revision":0,"action":{"kind":"air_split","wing_id":wing,"batches":[{"model":model,"count":2}],"name":"分遣"}})).unwrap();
    w.session.human_country = Some(1);
    let foreign:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"air-split-foreign","player_revision":0,"action":{"kind":"air_split","wing_id":wing,"batches":[{"model":model,"count":2}],"name":"分遣"}})).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let error = rt.execute(&mut w, 1, &foreign).unwrap_err();
    assert!(error.contains("owned source"), "{error}");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.session.human_country = Some(0);
    let receipt = rt.execute(&mut w, 0, &request).unwrap();
    let after = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(rt.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), after);
    assert_eq!(
        w.air.wings.iter().filter(|a| a.owner == 0 && aoww_core::sim::air_wing_names::air_wing_name(&w, a.id) == Some("分遣")).count(),
        1
    );
    let mut restored = w.clone();
    let file = crate::testkit::TempSave::new("player-air-split");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &file).unwrap();
    let mut fresh = crate::player::Runtime::default();
    assert_eq!(fresh.execute(&mut restored, 0, &request).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), after);
}

#[test]
fn player_typed_air_deployment_reads_owned_stock_and_is_atomic() {
    use std::sync::Arc;
    let (mut w, unit, _, _) = crate::testkit::carrier_raid_world();
    let model = crate::query::client::AirBatchQueries::new(&crate::query::RULES, &w, 0, unit.id)
        .view()
        .unwrap()
        .rows
        .into_iter()
        .find(|r| r.held > 0)
        .unwrap()
        .model
        .unwrap();
    w.session.human_country = Some(0);
    let d = w.equipment.equipment_designs[0].iter().find(|d| d.id == model).unwrap();
    let (equipment, name) = (d.plan.equipment.clone(), d.name.clone());
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), &equipment, &name, 5).unwrap();
    let block = crate::pdx::parse("type=fighter need={test_plane=1} land_air_wing_size=100 carrier_air_wing_size=10").0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_fighter", &block);
    let before = aoww_core::sim::world_day::checksum(&w);
    let rows = query(&w, 0, "air");
    assert!(rows.iter().any(|r| r["kind"] == "reserve_batch"
        && r["model"] == model
        && r["available"] == 5
        && r["unit_identity"]["unit"] == "fixture_fighter"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(!query(&w, 1, "air").iter().any(|r| r["kind"] == "reserve_batch" && r["model"] == model));
    let base = (0..w.buildings.state_air_base.len()).find(|&s| crate::query::app::state_held_by(&w, s, 0)).unwrap();
    w.buildings.state_air_base[base] = 10;
    let state = crate::query::client::player_air_bases(&crate::query::RULES, &w, 0)[0].0;
    let mut rt = crate::player::Runtime::default();
    let before = aoww_core::sim::world_day::checksum(&w);
    let bad:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"typed-bad","player_revision":0,"action":{"kind":"air_deploy_models","state":state,"wing_type":"fighter","batches":[{"model":model,"count":6}],"name":"New wing"}})).unwrap();
    assert!(rt.execute(&mut w, 0, &bad).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let good:crate::player::ActionRequest=serde_json::from_value(json!({"command_id":"typed-good","player_revision":0,"action":{"kind":"air_deploy_models","state":state,"wing_type":"fighter","batches":[{"model":model,"count":5}],"name":"New wing"}})).unwrap();
    let receipt = rt.execute(&mut w, 0, &good).unwrap();
    let after = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(rt.execute(&mut w, 0, &good).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), after);
    assert_eq!(
        w.air.wings.iter().filter(|a| a.owner == 0 && aoww_core::sim::air_wing_names::air_wing_name(&w, a.id) == Some("New wing")).count(),
        1
    );
}
