use crate::sim::EquipmentType;
use crate::sim::ProductionLine;
use crate::sim::WarMode;
use crate::testkit::script;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_focus_offsite_reward_adds_the_declared_factory_count() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let item =
        w.st.focus
            .trees
            .iter()
            .flat_map(|t| &t.focuses)
            .filter_map(|f| f.reward.as_ref())
            .flat_map(|r| &r.items)
            .find(|i| {
                i.key.as_deref() == Some("add_offsite_building")
                    && i.value.as_block().is_some_and(|b| {
                        b.get_str("type") == Some("industrial_complex") && b.get("level").and_then(|v| v.as_f64()).is_some_and(|n| n > 0.0)
                    })
            })
            .unwrap()
            .clone();
    let amount = item.value.as_block().unwrap().get("level").unwrap().as_f64().unwrap() as i32;
    let ger = data.tag("GER").unwrap();
    let before = aoww_core::testkit::scenarios::economy_for_imports(&w)[ger as usize].1;
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script { items: vec![item] }, ger);
    assert_eq!(w.buildings.offsite_buildings[ger as usize][0], amount);
    assert_eq!(aoww_core::testkit::scenarios::economy_for_imports(&w)[ger as usize].1, before + amount as i64);
}
#[test]
fn offsite_rewards_change_economy_without_using_state_slots() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let before = aoww_core::testkit::scenarios::economy_for_imports(&w)[0];
    let slots = (w.buildings.state_civ.clone(), w.buildings.state_mil.clone(), w.buildings.state_dock.clone());
    let checksum = crate::sim::world_day::checksum(&w);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { reward = 3 } add_offsite_building = { type = industrial_complex level = reward } add_offsite_building = { type = arms_factory level = 2 } POL = { add_offsite_building = { type = dockyard level = 1 } }",
        ),
        0,
    );
    assert_eq!(w.buildings.offsite_buildings, vec![[3, 2, 0], [0, 0, 1]]);
    assert_eq!(aoww_core::testkit::scenarios::economy_for_imports(&w)[0], (before.0 + 2, before.1 + 3, before.2));
    assert_eq!(crate::sim::trade::economy(&w)[0].0, before.0 + 2);
    assert_eq!(crate::sim::trade::economy(&w)[0].1, before.1 + 3);
    assert_eq!((w.buildings.state_civ.clone(), w.buildings.state_mil.clone(), w.buildings.state_dock.clone()), slots);
    assert_ne!(checksum, crate::sim::world_day::checksum(&w));
    let civ: i32 = w.buildings.state_civ.iter().enumerate().filter(|(i, _)| w.state_owner[*i] == 0).map(|(_, &n)| n).sum();
    assert_eq!(
        crate::script::conditions::trigger(
            &w,
            &script(&format!("industrial_complex = {} num_of_civilian_factories = {}", civ + 3, civ + 3)),
            0
        ),
        Some(true)
    );
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_offsite_building = { type = industrial_complex level = -20 } add_offsite_building = { type = radar_station level = 1 } add_offsite_building = { type = arms_factory level = unknown } add_offsite_building = { type = arms_factory level = 0.5 }",
        ),
        0,
    );
    assert_eq!(w.buildings.offsite_buildings[0], [0, 2, 0]);
    w.controller.fill(aoww_types::CountryId(1));
    w.state_owner.fill(aoww_types::CountryId(1));
    assert_eq!(aoww_core::testkit::scenarios::economy_for_imports(&w)[0].0, 2);
}
#[test]
fn offsite_factories_and_dockyards_produce_equipment_and_convoys() {
    let (mut base, _) = crate::testkit::production_world(WarMode::None);
    base.buildings.state_mil.fill(0);
    base.buildings.state_dock.fill(0);
    base.production.production_lines.iter_mut().for_each(Vec::clear);
    // A capacity grant does not place an order. Both worlds receive the
    // same line for an explicitly loaded and unlocked concrete rifle.
    assert_eq!(
        crate::sim::equipment_designs::selected_anonymous_production_model(&base, aoww_types::CountryId(0), EquipmentType::InfantryWeapons)
            .unwrap()
            .equipment,
        "infantry_equipment_1"
    );
    let id = base.production.next_line_id;
    base.production.next_line_id += 1;
    base.production.production_lines[0].push(ProductionLine {
        id,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 10,
        efficiency: 500,
        ..Default::default()
    });
    let mut grant = base.clone();
    crate::script::effect_dispatch::run_effects(
        &mut grant,
        &script("add_offsite_building = { type = arms_factory level = 10 } add_offsite_building = { type = dockyard level = 10 }"),
        0,
    );
    for _ in 0..20 {
        aoww_core::testkit::scenarios::production(&mut base);
        aoww_core::testkit::scenarios::production(&mut grant);
    }
    assert!(grant.equipment.stockpiles[0][0] > base.equipment.stockpiles[0][0]);
    assert!(grant.pools.convoys[0] > base.pools.convoys[0]);
}
