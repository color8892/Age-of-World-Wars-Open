use crate::sim::{EquipmentType, ProductionLine, WarMode, World, res};
pub fn market() -> World {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut data = crate::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    data.states.iter_mut().find(|s| s.owner == Some(2)).unwrap().resources[res::TUNGSTEN] = 32;
    data.autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().extra_trade_to_overlord = 0.5;
    // AI import demand must originate from an authorized concrete model,
    // not a resource-only archetype with no producible equipment behind it.
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root = temp.join(format!("aoww-trade-model-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(
        root.join("equipment.txt"),
        r#"equipments = {
        artillery_equipment = { is_archetype = yes build_cost_ic = 1.0 resources = { tungsten = 1 } }
        artillery_equipment_1 = { archetype = artillery_equipment year = 1936 }
    }"#,
    )
    .unwrap();
    data.equipment = crate::equipment::load(&root).unwrap();
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(root).unwrap();
    data.tech.id_to_index.insert("fixture_market_artillery".into(), 0);
    data.tech.techs.push(crate::tech::Technology {
        id: "fixture_market_artillery".into(),
        enables: vec!["artillery_equipment_1".into()],
        ..Default::default()
    });
    data.history[1].technologies.push("fixture_market_artillery".into());
    let mut w = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    for lines in &mut w.production.production_lines {
        lines.clear();
    }
    w.production.production_lines[1].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::Artillery,
        factories: 10,
        efficiency: 1000,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    });
    assert_eq!(
        crate::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
            .unwrap()
            .equipment,
        "artillery_equipment_1"
    );
    assert!(aoww_sim_economy::trade::resource_need(&w, crate::sim::economy_rules())[1][res::TUNGSTEN] >= 8);
    w
}
