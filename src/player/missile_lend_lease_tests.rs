//! App-only JSON coverage consuming public core commands and query DTOs.
use super::*;
use crate::player::{ActionRequest, Query, Runtime};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
static SERIAL: AtomicU32 = AtomicU32::new(1);
#[test]
fn v160_missile_ll_player_json_actual_stock_origins_and_duplicate_receipt() {
    let mut data = crate::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "POL"], 10, 10);
    let p = std::path::Path::new("target/validation/v160-tests/tmp").join(format!(
        "missile-ll-app-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("equipment.txt"),r#"equipments={
       guided_missile_equipment={is_archetype=yes is_buildable=yes type=missile build_cost_ic=36 lend_lease_cost=1.5 allow_mission_type={strategic_bomber} can_be_produced={always=yes}}
       guided_missile_equipment_1={archetype=guided_missile_equipment one_use_only=yes air_range=4000 maximum_speed=640 air_bombing=450}
    }"#).unwrap();
    data.equipment = crate::equipment::load(&p).unwrap();
    std::fs::remove_file(p.join("equipment.txt")).unwrap();
    std::fs::remove_dir(p).unwrap();
    data.tech.techs.push(crate::tech::Technology {
        id: "missile_ll_app_fixture".into(),
        enables: vec!["guided_missile_equipment_1".into()],
        ..Default::default()
    });
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, crate::sim::WarMode::None, 1.0);
    w.session.human_country = Some(0);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.research.researched[0].fill(true);
    crate::testkit::declare_fixture_war(&mut w, 0, 3);
    crate::testkit::declare_fixture_war(&mut w, 1, 3);
    let (model, _) =
        aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), "guided_missile_equipment_1", 1).unwrap();
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(0),
        CountryId(0),
        "guided_missile_equipment_1",
        "guided_missile_equipment_1",
        5,
    )
    .unwrap();
    let mut runtime = Runtime::default();
    let request:ActionRequest=serde_json::from_value(json!({"command_id":"missile-ll-json","player_revision":0,
        "action":{"kind":"lend_lease","target":"FRA","lines":[{"equipment":"guided_missile_equipment","model":model,"quantity":4,"frequency":"once"}]}})).unwrap();
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), model), 4);
    assert_eq!(runtime.execute(&mut w, 0, &request).unwrap(), receipt, "repeated command cannot re-create a fulfilled missile obligation");
    let result = crate::player::query(&w, 1, 0, &Query { topic: "lend_lease".into(), ..Default::default() }, None).unwrap();
    let own = result["items"].as_array().unwrap().iter().find(|r| r["kind"] == "missile_stock").unwrap();
    assert_eq!(own["model"], model);
    assert_eq!(own["count"], 4);
    assert_eq!(own["origins"][0]["chain"], json!(["GER", "FRA"]));
    let bad: ActionRequest = serde_json::from_value(json!({"command_id":"missile-ll-wrong-kind","player_revision":runtime.revision,
        "action":{"kind":"lend_lease","target":"FRA","lines":[{"equipment":"fighter","model":model,"quantity":4,"frequency":"once"}]}}))
    .unwrap();
    assert!(runtime.execute(&mut w, 0, &bad).is_err());
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), model), 4);
}
