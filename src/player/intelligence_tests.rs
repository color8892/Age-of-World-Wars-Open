//! JSON lifecycle integration, persisted receipts and foreign-information boundaries.
use super::*;
use crate::player::{ActionRequest, Runtime};
use crate::sim::{Agency, Operative, WarMode};
use std::sync::Arc;

use crate::testkit::script;
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(12, 3, &["AAA", "BBB", "CCC"], 0, 20);
    let mut intel = crate::intelligence::IntelData::default();
    intel.agencies.push(crate::intelligence::AgencyDef::default());
    intel.upgrades.push(crate::intelligence::UpgradeDef {
        id: "slots".into(),
        new_operative_slots: vec![2],
        factories_per_day: 1,
        ..Default::default()
    });
    intel.operations.push(crate::intelligence::OperationDef {
        id: "operation_infiltrate_civilian".into(),
        operatives: 1,
        days: 1,
        risk_chance: 0.8,
        extra_chance: 0.5,
        ..Default::default()
    });
    intel.operative_traits.insert(
        "operative_seducer".into(),
        crate::intelligence::OperativeTraitDef {
            modifiers: [("operation_infiltrate_risk".into(), -1.0), ("operation_infiltrate_outcome".into(), 1.0)].into(),
            ..Default::default()
        },
    );
    data.intel_data = Arc::new(intel);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).operative_recruitment_days = 1;
    w.session.human_country = Some(0);
    w.people.agency[0] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    w
}
fn run(w: &mut World, rt: &mut Runtime, action: Value) -> (ActionRequest, Value) {
    let request: ActionRequest =
        serde_json::from_value(json!({"command_id":format!("intel-{}",rt.revision),"player_revision":rt.revision,"action":action}))
            .unwrap();
    let receipt = rt.execute(w, 0, &request).unwrap();
    (request, receipt)
}
fn reject(w: &mut World, rt: &mut Runtime, action: Value) {
    let request: ActionRequest =
        serde_json::from_value(json!({"command_id":format!("reject-{}",rt.revision),"player_revision":rt.revision,"action":action}))
            .unwrap();
    let before = crate::testkit::world_bytes(w);
    let revision = rt.revision;
    assert!(rt.execute(w, 0, &request).is_err());
    assert_eq!(crate::testkit::world_bytes(w), before);
    assert_eq!(rt.revision, revision);
}
fn replay(w: &mut World, rt: &Runtime, request: &ActionRequest, receipt: &Value, name: &str) {
    let path = crate::testkit::TempSave::new(name);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let before = crate::testkit::world_bytes(w);
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut restarted = Runtime::from_world(&loaded);
    assert_eq!(restarted.revision, rt.revision);
    assert_eq!(restarted.execute(&mut loaded, 0, request).unwrap(), *receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
}
#[test]
fn intelligence_flow_json_hire_train_prepare_cancel_complete_retire_and_replay() {
    let mut w = fixture();
    let mut rt = Runtime::default();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "create_operative_leader = { name = Skilled traits = { operative_seducer } nationalities = { AAA BBB } bypass_recruitment = no }",
        ),
        0,
    );
    let candidate = w.intel.recruitment.pool().list_candidates(0)[0].id.0;
    let (request, receipt) = run(&mut w, &mut rt, json!({"kind":"operative_hire","candidate":candidate}));
    replay(&mut w, &rt, &request, &receipt, "hire");
    assert!(w.intel.recruitment.get_in_flight(0, crate::operative_recruitment_pool::CandidateId(candidate)).is_some());
    reject(&mut w, &mut rt, json!({"kind":"operative_hire","candidate":candidate}));
    reject(&mut w, &mut rt, json!({"kind":"operative_recruit","slot":0}));
    run(&mut w, &mut rt, json!({"kind":"operative_recruit","slot":1}));
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.people.agency[0].as_ref().unwrap().operatives.iter().all(|o| o.ready));
    let before = crate::testkit::world_bytes(&w);
    let rows = query(&w, 0, &Query { topic: "intel_operations".into(), target: Some(1), ..Default::default() }, None).unwrap();
    assert_eq!((rows[0]["risk_chance"].as_f64().unwrap(), rows[0]["extra_chance"].as_f64().unwrap()), (0.0, 1.0));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let prepare = json!({"kind":"intel_operation_prepare","operation":"operation_infiltrate_civilian","target":"BBB","operatives":[0]});
    let (request, receipt) = run(&mut w, &mut rt, prepare.clone());
    replay(&mut w, &rt, &request, &receipt, "prepare");
    reject(&mut w, &mut rt, prepare.clone());
    let (request, receipt) =
        run(&mut w, &mut rt, json!({"kind":"intel_operation_cancel","operation":"operation_infiltrate_civilian","target":"BBB"}));
    replay(&mut w, &rt, &request, &receipt, "cancel");
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    run(&mut w, &mut rt, prepare);
    let pp = w.politics.political_power[0];
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.politics.political_power[0] >= pp + 2500);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    let identity = w.people.agency[0].as_ref().unwrap().operatives.iter().find(|o| o.slot == 0).unwrap().identity.unwrap();
    let (request, receipt) = run(&mut w, &mut rt, json!({"kind":"operative_retire","slot":0}));
    replay(&mut w, &rt, &request, &receipt, "retire");
    assert!(w.people.agency[0].as_ref().unwrap().operatives.iter().all(|o| o.slot != 0));
    assert!(w.intel.recruitment.get_delivered(0, crate::operative_recruitment_runtime::OperativeId(identity)).is_some());
    reject(&mut w, &mut rt, json!({"kind":"operative_retire","slot":0}));
}
#[test]
fn intelligence_flow_json_refusals_are_atomic_and_foreign_candidates_stay_private() {
    let mut w = fixture();
    let mut rt = Runtime::default();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Foreign bypass_recruitment = no }"),
        1,
    );
    let foreign = w.intel.recruitment.pool().list_candidates(1)[0].id.0;
    assert!(query(&w, 0, &Query { topic: "operative_candidates".into(), ..Default::default() }, None).unwrap().is_empty());
    reject(&mut w, &mut rt, json!({"kind":"operative_hire","candidate":foreign}));
    reject(&mut w, &mut rt, json!({"kind":"operative_recruit","slot":255}));
    w.people.agency[0].as_mut().unwrap().operatives.push(Operative { slot: 0, ready: true, ..Default::default() });
    for (target, slots, operation) in [
        ("AAA", vec![0], "operation_infiltrate_civilian"),
        ("BBB", vec![0, 0], "operation_infiltrate_civilian"),
        ("BBB", vec![99], "operation_infiltrate_civilian"),
        ("missing", vec![0], "operation_infiltrate_civilian"),
        ("BBB", vec![0], "missing"),
    ] {
        reject(&mut w, &mut rt, json!({"kind":"intel_operation_prepare","operation":operation,"target":target,"operatives":slots}));
    }
    let o = &mut w.people.agency[0].as_mut().unwrap().operatives[0];
    o.ready = false;
    o.captured = Some(1);
    o.days_left = 10;
    reject(&mut w, &mut rt, json!({"kind":"operative_retire","slot":0}));
    reject(
        &mut w,
        &mut rt,
        json!({"kind":"intel_operation_prepare","operation":"operation_infiltrate_civilian","target":"BBB","operatives":[0]}),
    );
    reject(&mut w, &mut rt, json!({"kind":"intel_operation_cancel","operation":"operation_infiltrate_civilian","target":"BBB"}));
}
#[test]
fn intelligence_flow_json_queries_keep_fuzzy_counts_and_unknown_traits_explicit() {
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Unknown traits = { unknown_trait operative_seducer } bypass_recruitment = yes }"),
        0,
    );
    let before = crate::testkit::world_bytes(&w);
    let rows = query(&w, 0, &Query { topic: "operatives".into(), ..Default::default() }, None).unwrap();
    assert!(rows[0]["effects"].as_array().unwrap().iter().all(|e| e["supported"] == true));
    assert!(rows[0]["diagnostics"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().contains("unknown_trait")));
    let visibility = query(&w, 0, &Query { topic: "intel_visibility".into(), target: Some(1), ..Default::default() }, None).unwrap();
    assert_eq!(visibility.len(), 1);
    assert_eq!(visibility[0]["target"], "BBB");
    assert_ne!(visibility[0]["divisions"]["kind"], "exact");
    assert!(visibility[0]["divisions"].get("value").is_none());
    assert!(visibility[0].get("operatives").is_none());
    assert_eq!(crate::testkit::world_bytes(&w), before);
}
#[test]
fn intelligence_flow_json_projects_trade_aa_categories_and_raid_warning_without_mutation() {
    let mut w = fixture();
    let request = Query { topic: "intel_visibility".into(), target: Some(1), ..Default::default() };
    let keys = [
        "CIVILIAN_TRADE_SHOW_TRADE_AMOUNTS",
        "CIVILIAN_INTEL_NEEDED_TO_SHOW_ANTI_AIR_REDUCTION",
        "NAVY_MIN_INTEL_TO_SHOW_EXISTING_CATEGORY_TYPES",
        "RAID_MIN_INTEL_FOR_WARNING_ON_LAUNCH",
    ];
    for threshold in [1.0, 0.0] {
        let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility;
        for key in keys {
            rules.thresholds.insert(key.into(), threshold);
        }
        let before = crate::testkit::world_bytes(&w);
        let row = crate::query::government::country_intel_row(&crate::query::RULES, &w, 0, 1).unwrap();
        let result = query(&w, 0, &request, None).unwrap();
        let caps = &result[0]["capabilities"];
        assert_eq!(caps["trade_amounts"], row.capabilities.trade_amounts);
        assert_eq!(caps["anti_air_reduction"], row.capabilities.anti_air_reduction);
        assert_eq!(caps["navy_categories"], row.capabilities.navy_categories);
        assert_eq!(caps["raid_launch_warning"], json!(row.capabilities.raid_launch_warning));
        assert_eq!(caps["raid_launch_warning"].as_array().unwrap().len(), 4);
        assert_eq!(caps["trade_amounts"], threshold == 0.0);
        assert_eq!(caps["anti_air_reduction"], threshold == 0.0);
        assert_eq!(caps["navy_categories"], threshold == 0.0);
        assert_eq!(caps["raid_launch_warning"], json!(([threshold == 0.0; 4])));
        assert_eq!(result[0]["trade_amounts"].is_null(), threshold != 0.0);
        assert_eq!(result[0]["anti_air_reduction"].is_null(), threshold != 0.0);
        assert_eq!(result[0]["navy_categories"], json!(row.navy_categories));
        if threshold != 0.0 {
            assert!(result[0]["navy_categories"].is_null());
        }
        assert_eq!(result[0]["raid_in_flight_warning"], false);
        assert_eq!(crate::testkit::world_bytes(&w), before);
    }
}

#[test]
fn intelligence_flow_json_physical_ledger_totals_keep_hidden_values_and_type_names_private() {
    let mut w = fixture();
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(crate::country_ai::Ideology::Neutrality);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "closed_ledger_json".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [
                ("civilian_intel_to_others".into(), -100.0),
                ("army_intel_to_others".into(), -100.0),
                ("navy_intel_to_others".into(), -100.0),
                ("airforce_intel_to_others".into(), -100.0),
            ]
            .into(),
            ..Default::default()
        },
    );
    w.politics.ideas[1] = vec!["closed_ledger_json".into()];
    w.equipment.stockpiles[1][4] = 123;
    w.equipment.captured[1][4] = 7;
    w.equipment.train_stockpiles[1] = 31;
    w.pools.fighters[1] = 42;
    w.air.wings.clear();
    w.training_state.templates[1][0].name = "private-template-name".into();
    let request = Query { topic: "intel_visibility".into(), target: Some(1), ..Default::default() };
    let inspect = |w: &World| query(w, 0, &request, None).unwrap().remove(0);
    let before = crate::testkit::world_bytes(&w);
    let hidden = inspect(&w);
    assert_eq!(hidden["trucks"]["kind"], "unknown");
    assert!(hidden["trucks"].get("value").is_none());
    assert!(hidden["template_units"].is_null() && hidden["ship_types"].is_null());
    assert!(!hidden.to_string().contains("private-template-name"));
    assert!(hidden["airwing_types"].as_array().unwrap().iter().all(|r| r["count"]["kind"] == "unknown"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "open_ledger_json".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [
                ("civilian_intel_to_others".into(), 100.0),
                ("army_intel_to_others".into(), 100.0),
                ("navy_intel_to_others".into(), 100.0),
                ("airforce_intel_to_others".into(), 100.0),
            ]
            .into(),
            ..Default::default()
        },
    );
    w.politics.ideas[1] = vec!["open_ledger_json".into()];
    let before = crate::testkit::world_bytes(&w);
    let visible = inspect(&w);
    assert_eq!(visible["trucks"], json!({"kind":"exact","value":130}));
    assert_eq!(visible["trains"], json!({"kind":"exact","value":31}));
    assert_eq!(visible["airwing_types"][0]["count"], json!({"kind":"exact","value":42}));
    assert_eq!(visible["airwings"]["value"], 0, "legacy field counts deployed wings");
    assert_eq!(visible["supply_fulfillment"], json!({"kind":"unknown"}));
    assert_eq!(visible["fleets"], json!({"kind":"unknown"}));
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn intelligence_flow_json_foreign_research_respects_category_thresholds() {
    let mut w = fixture();
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    let folders = ["industry_folder", "infantry_folder", "industry_folder", "infantry_folder"];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech).techs = folders
        .into_iter()
        .enumerate()
        .map(|(i, folder)| crate::tech::Technology { id: format!("research_{i}"), folder: folder.into(), ..Default::default() })
        .collect();
    w.research.researched[1] = vec![true, true, false, false];
    w.research.current_research[1] = vec![Some((2, 25, 100)), Some((3, 75, 100)), None, None];
    let request = Query { topic: "intel_visibility".into(), target: Some(1), ..Default::default() };
    let inspect = |w: &World| crate::player::query(w, 0, 0, &request, None).unwrap()["items"][0].clone();
    let hidden = inspect(&w);
    assert_eq!(hidden["research"]["categories"], json!(["civilian", "army", "navy", "air"]));
    assert_eq!(hidden["research"]["completed_counts"][0], Value::Null);
    assert_eq!(hidden["research"]["completed"][1], Value::Null);
    assert_eq!(hidden["research"]["current"][0], Value::Null);
    let ideas = Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data);
    ideas.ideas.insert(
        "open_research_json".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [("civilian_intel_to_others".into(), 60.0), ("army_intel_to_others".into(), 60.0)].into(),
            ..Default::default()
        },
    );
    w.politics.ideas[1].push("open_research_json".into());
    let visible = inspect(&w);
    assert_eq!(visible["research"]["completed_counts"][0], 1);
    assert_eq!(visible["research"]["completed"][1], json!(["research_1"]));
    assert_eq!(visible["research"]["current"][0], json!(["research_2"]));
    assert_eq!(visible["research"]["current"][1], Value::Null);
    assert!(visible["research"].get("progress").is_none());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech).techs[0].folder = "unknown_folder".into();
    assert_eq!(inspect(&w)["research"], Value::Null);
}
#[test]
fn intelligence_flow_json_agency_cancellations_release_the_factory_reservations() {
    let mut w = fixture();
    let mut rt = Runtime::default();
    w.people.agency[0] = Some(Agency { created: false, ..Default::default() });
    let free = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &w,
        &crate::query::take_snapshot(&crate::query::RULES, &w),
        0,
        None,
    )
    .free_factories;
    let (request, receipt) = run(&mut w, &mut rt, json!({"kind":"agency_cancel_creation"}));
    assert!(w.people.agency[0].is_none());
    assert!(
        crate::query::government::intelligence_panel(
            &crate::query::RULES,
            &w,
            &crate::query::take_snapshot(&crate::query::RULES, &w),
            0,
            None
        )
        .free_factories
            > free
    );
    replay(&mut w, &rt, &request, &receipt, "creation-cancel");
    reject(&mut w, &mut rt, json!({"kind":"agency_cancel_creation"}));
    w.people.agency[0] = Some(Agency { created: true, building: Some((0, 0)), ..Default::default() });
    let free = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &w,
        &crate::query::take_snapshot(&crate::query::RULES, &w),
        0,
        None,
    )
    .free_factories;
    run(&mut w, &mut rt, json!({"kind":"agency_cancel_upgrade"}));
    assert!(w.people.agency[0].as_ref().unwrap().building.is_none());
    assert!(
        crate::query::government::intelligence_panel(
            &crate::query::RULES,
            &w,
            &crate::query::take_snapshot(&crate::query::RULES, &w),
            0,
            None
        )
        .free_factories
            > free
    );
    reject(&mut w, &mut rt, json!({"kind":"agency_cancel_upgrade"}));
}

#[test]
fn intelligence_flow_json_cost_preview_paused_preparation_refund_busy_retirement_and_receipt_replay() {
    let mut w = fixture();
    let mut rt = Runtime::default();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[0]
        .costs
        .equipment
        .equipment
        .insert("infantry_equipment".into(), 100);
    w.equipment.stockpiles[0][0] = 20;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Skilled traits = { operative_seducer } bypass_recruitment = yes }"),
        0,
    );
    let before = crate::testkit::world_bytes(&w);
    let query_ops = Query { topic: "intel_operations".into(), target: Some(1), ..Default::default() };
    let rows = query(&w, 0, &query_ops, None).unwrap();
    assert_eq!(rows[0]["preparation"]["equipment"][0]["required"], 100);
    assert_eq!(rows[0]["preparation"]["equipment"][0]["available"], 20);
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let prepare = json!({"kind":"intel_operation_prepare","operation":"operation_infiltrate_civilian","target":"BBB","operatives":[0]});
    let (request, receipt) = run(&mut w, &mut rt, prepare.clone());
    assert_eq!(w.equipment.stockpiles[0][0], 0);
    replay(&mut w, &rt, &request, &receipt, "cost-pending");
    aoww_core::sim::world_day::step_day(&mut w);
    let rows = query(&w, 0, &query_ops, None).unwrap();
    assert_eq!(rows[0]["days_left"], 1);
    assert_eq!(rows[0]["preparation"]["started"], false);
    let (request, receipt) =
        run(&mut w, &mut rt, json!({"kind":"intel_operation_cancel","operation":"operation_infiltrate_civilian","target":"BBB"}));
    assert_eq!(w.equipment.stockpiles[0][0], 20);
    replay(&mut w, &rt, &request, &receipt, "cost-refund");
    let (request, receipt) = run(&mut w, &mut rt, prepare);
    replay(&mut w, &rt, &request, &receipt, "cost-retire-preparing");
    let (request, receipt) = run(&mut w, &mut rt, json!({"kind":"operative_retire","slot":0}));
    assert_eq!(w.equipment.stockpiles[0][0], 20);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    replay(&mut w, &rt, &request, &receipt, "cost-busy-retire");
    reject(&mut w, &mut rt, json!({"kind":"intel_operation_cancel","operation":"operation_infiltrate_civilian","target":"BBB"}));
}
