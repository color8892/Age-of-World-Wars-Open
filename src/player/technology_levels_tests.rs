//! Public query contract for already-created models after binary technology changes.
//! Minimal hand-built query models are not native design-assembler/save validation evidence.
use super::*;
use crate::sim::{EquipmentType, WarMode};
use std::sync::Arc;

use crate::testkit::strict_script as script;

fn fixture(aircraft: bool) -> World {
    let mut data = crate::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    data.tech = crate::tech::TechData {
        techs: vec![crate::tech::Technology {
            id: "fixture_model_tech".into(),
            enables: vec!["fixture_model".into()],
            ..Default::default()
        }],
        id_to_index: [("fixture_model_tech".into(), 0)].into(),
    };
    for history in &mut data.history {
        history.technologies.clear();
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    if aircraft {
        let mut catalog = crate::aircraft_catalog::AircraftCatalog::default();
        catalog.airframes.insert(
            "fixture_model".into(),
            crate::aircraft_catalog::AirframeDef {
                id: "fixture_model".into(),
                source: "synthetic/query-model".into(),
                parent: None,
                archetype: None,
                year: Some(1936),
                types: vec!["fighter".into()],
                is_archetype: Some(false),
                stats: Default::default(),
                module_slots: crate::aircraft_catalog::SlotsSpec::Missing,
                default_modules: crate::aircraft_catalog::DefaultsSpec::Missing,
                gates: Vec::new(),
                scalar_gates: Default::default(),
                restrictions: Vec::new(),
                quoted: Default::default(),
            },
        );
        Arc::make_mut(&mut w.st).aircraft_catalog = Arc::new(Some(catalog));
    }
    w.equipment.equipment_designs[0].push(Default::default());
    let design = w.equipment.equipment_designs[0].last_mut().unwrap();
    design.id = 1;
    design.version = 1;
    design.name = "Created query model".into();
    design.plan = crate::equipment::DesignPlan { equipment: "fixture_model".into(), complete: true, ic_cost: 100, ..Default::default() };
    design.kind = Some(if aircraft { EquipmentType::Fighter } else { EquipmentType::InfantryWeapons });
    // Pending until the actual script grant activates it; no invented creation callback.
    design.ready = false;
    w.equipment.next_design_id = 2;
    if aircraft {
        w.pools.fighters[0] = 7;
    }
    w
}

fn row(w: &World, topic: &str) -> Value {
    let before = aoww_core::sim::world_day::checksum(w);
    let designs = format!("{:?}", w.equipment.equipment_designs);
    let response = crate::player::query(w, 0, 17, &Query { topic: topic.into(), ..Default::default() }, None).unwrap();
    assert_eq!(response["player_revision"], 17);
    assert_eq!(response["total"], 1);
    assert_eq!(aoww_core::sim::world_day::checksum(w), before, "query must not activate or reconcile models");
    assert_eq!(format!("{:?}", w.equipment.equipment_designs), designs);
    response["items"][0].clone()
}

#[test]
fn player_template_models_binary_revoke_reports_live_readiness_and_preserves_created_stock() {
    let mut w = fixture(false);
    let initial = row(&w, "template_models");
    assert_eq!(initial["ready"], false);
    assert_eq!(initial["created"], false);
    let plan = w.equipment.equipment_designs[0][0].plan.clone();
    for (level, ready) in [(1, true), (0, false), (1, true)] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("set_technology = {{ fixture_model_tech = {level} popup = no }}")),
            0,
        );
        if w.equipment.named_inventory.stock[0].count(1) == 0 && level == 1 {
            // Existing physical pieces enter only once the pending identity is established.
            w.equipment.named_inventory.stock[0].0.insert(1, 5);
            w.equipment.named_inventory.stock[0].1.insert((1, 0), 5);
            w.equipment.stockpiles[0][EquipmentType::InfantryWeapons.kit_slot().unwrap()] = 5;
        }
        let result = row(&w, "template_models");
        assert_eq!(result["model"], 1);
        assert_eq!(result["ready"], ready);
        assert_eq!(result["created"], true);
        assert_eq!(result["stock"], 5);
        assert_eq!(w.equipment.named_inventory.stock[0].count(1), 5);
        assert_eq!(w.equipment.stockpiles[0][EquipmentType::InfantryWeapons.kit_slot().unwrap()], 5);
        assert_eq!(w.equipment.equipment_designs[0][0].plan, plan);
    }
}

#[test]
fn player_aircraft_designs_binary_revoke_reports_live_readiness_without_uncreating_hardware() {
    let mut w = fixture(true);
    let plan = w.equipment.equipment_designs[0][0].plan.clone();
    for (level, ready) in [(1, true), (0, false), (1, true)] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("set_technology = {{ fixture_model_tech = {level} }}")),
            0,
        );
        let result = row(&w, "aircraft_designs");
        assert_eq!(result["id"], 1);
        assert_eq!(result["ready"], ready);
        assert_eq!(result["created"], true);
        assert_eq!(result["airframe"], "fixture_model");
        assert_eq!(w.pools.fighters[0], 7);
        assert_eq!(w.equipment.equipment_designs[0][0].plan, plan);
        assert_eq!(w.equipment.next_design_id, 2);
    }
}

#[test]
fn player_production_query_does_not_invent_orders_for_unassigned_factories() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_offsite_building = { type = arms_factory level = 100 }"), 0);
    assert!(crate::query::client::military_factory_capacity(&crate::query::RULES, &w, 0) >= 100);
    let before = aoww_core::sim::world_day::checksum(&w);
    for _ in 0..3 {
        let response = crate::player::query(&w, 0, 17, &Query { topic: "production".into(), ..Default::default() }, None).unwrap();
        assert_eq!(response["total"], 0);
        assert_eq!(response["items"], json!([]));
        let snapshot = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(0));
        assert_eq!(snapshot.land_production_weekly[0], [0.0; crate::sim::KINDS]);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
}
