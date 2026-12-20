#[cfg(feature = "real-data-tests")]
use crate::sim::CountryId;
#[cfg(feature = "real-data-tests")]
use crate::sim::DivisionKind;
#[cfg(feature = "real-data-tests")]
use crate::sim::DivisionTemplate;
#[cfg(feature = "real-data-tests")]
use crate::sim::FULL;
#[cfg(feature = "real-data-tests")]
use crate::sim::KINDS;
#[cfg(feature = "real-data-tests")]
use crate::sim::WarMode;
#[cfg(feature = "real-data-tests")]
use crate::sim::World;
#[cfg(feature = "real-data-tests")]
use crate::sim::equipment_inventory;
#[cfg(feature = "real-data-tests")]
use crate::sim::equipment_readiness;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::test_runtime::division_movement_inputs;
use aoww_sim_economy::equipment_movement::IssuedMovementInput;
use aoww_sim_economy::equipment_movement::minimum_issued_model_speed;
#[cfg(feature = "real-data-tests")]
use std::collections::BTreeMap;

#[test]
fn minimum_model_speed_uses_actual_slowest_identity_without_count_weighting() {
    let lot = |design, count, speed, fits| IssuedMovementInput {
        design,
        count,
        equipment: None,
        archetype: None,
        slot: None,
        fits_template: fits,
        raw_speed: speed,
        mio_speed_bonus: None,
        reward_speed_bonus: None,
        effective_speed: speed,
    };
    let lots = [
        lot(1, 1000, Some(12.0), Some(true)),
        lot(2, 1, Some(7.0), Some(true)),
        lot(3, 20, Some(1.0), Some(false)),
        lot(4, 0, Some(2.0), Some(true)),
        lot(5, 2, None, Some(true)),
        lot(6, 2, Some(f64::NAN), Some(true)),
    ];
    assert_eq!(minimum_issued_model_speed(&lots), Some(7.0));
    assert_eq!(minimum_issued_model_speed(lots.iter().rev()), Some(7.0));
    assert_eq!(minimum_issued_model_speed(&lots[2..]), None);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn equipment_movement_native_transport_flags_and_truck_parent_chain_are_preserved() {
    let dir = crate::testkit::game_dir().expect("requires installed game data");
    let units = crate::units_data::load(&dir.join("common/units"));
    assert_eq!(units.get("motorized").unwrap().transport.as_deref(), Some("motorized_equipment"));
    assert_eq!(units.get("mechanized").unwrap().transport.as_deref(), Some("mechanized_equipment"));
    assert_eq!(units.get("mot_recon").unwrap().transport.as_deref(), Some("motorized_equipment"));
    assert_eq!(units.get("helicopter_recon").unwrap().affects_speed, Some(false));
    assert_eq!(units.get("super_heavy_artillery").unwrap().affects_speed, Some(true));
    assert_eq!(units.get("self_propelled_super_heavy_artillery").unwrap().affects_speed, Some(false));
    assert_eq!(units.get("artillery").unwrap().affects_speed, Some(false));
    assert_eq!(units.get("recon").unwrap().affects_speed, None);
    assert_eq!(units.get("motorized").unwrap().affects_speed, None);
    assert_eq!(units.get("engineer").unwrap().transport, None);
    let source = crate::pdx::read_text(&dir.join("common/units/equipment/motorized.txt")).unwrap();
    let (block, _) = crate::pdx::parse(&source);
    let equipment = block.get_block("equipments").unwrap();
    let trucks = equipment.get_block("motorized_equipment_1").unwrap();
    assert_eq!(trucks.get_str("parent"), Some("motorized_equipment_0"));
    assert_eq!(trucks.get_f64("maximum_speed"), None);
    assert_eq!(equipment.get_block("motorized_equipment").unwrap().get_f64("maximum_speed"), Some(12.0));
    assert_eq!(equipment.get_block("motorized_equipment_0").unwrap().get_f64("maximum_speed"), Some(10.0));
    let catalog = crate::equipment::load(&dir.join("common/units/equipment")).unwrap();
    let plan = catalog.resolve_design("motorized_equipment_1", None, &Default::default(), &Default::default()).unwrap();
    assert_eq!(plan.stats.get("maximum_speed"), Some(&10.0), "the issued model follows its parent, not the 12 km/h archetype");
    let support = catalog.resolve_design("support_equipment_1", None, &Default::default(), &Default::default()).unwrap();
    assert_eq!(support.stats.get("maximum_speed"), None, "missing speed has no invented zero or SLOWEST_SPEED");
}

#[cfg(feature = "real-data-tests")]
use crate::testkit::script;

#[cfg(feature = "real-data-tests")]
fn fixture() -> (World, u16, u32, [u32; 3]) {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("requires installed game data");
    let owner = data.tag("GER").unwrap();
    let foreign = data.tag("POL").unwrap();
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant = { name = \"Movement trucks\" type = motorized_equipment_0 allow_without_tech = yes }"),
        owner,
    );
    let own = w.equipment.equipment_designs[owner as usize].last().unwrap().id;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { motorized_equipment = { maximum_speed = 0.1 } } }"),
        foreign,
    );
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant = { name = \"Borrowed trucks\" type = motorized_equipment_1 allow_without_tech = yes }"),
        foreign,
    );
    let borrowed = w.equipment.equipment_designs[foreign as usize].last().unwrap().id;
    let org = w.production.mio.mios.iter().find(|m| m.country == foreign).expect("installed Polish MIO").org;
    let design = w.equipment.equipment_designs[foreign as usize].last_mut().unwrap();
    design.design_team = Some(org);
    design.mio_equipment_bonus.insert("maximum_speed".into(), 0.25);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant = { name = \"Movement support\" type = support_equipment_1 allow_without_tech = yes }"),
        owner,
    );
    let support = w.equipment.equipment_designs[owner as usize].last().unwrap().id;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { motorized_equipment = { maximum_speed = 0.2 instant = yes } } }"),
        owner,
    );
    // Future-only grants must not alter these existing issued identities.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { motorized_equipment = { maximum_speed = 0.9 } } }"),
        owner,
    );
    let t = DivisionTemplate {
        id: 2,
        name: "Movement inputs".into(),
        kind: DivisionKind::Motorized,
        motorized_battalions: 1,
        engineer: true,
        ..Default::default()
    };
    w.training_state.templates[owner as usize][2] = t;
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    let capital = w.capital[owner as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), capital, DivisionKind::Motorized, 2);
    let id = d.id;
    w.divisions.push(d);
    let lots = equipment_inventory::EquipmentLots(
        BTreeMap::from([(own, 20), (borrowed, 10), (support, 5)]),
        Default::default(),
        Default::default(),
    );
    crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    let mut missing = [0; KINDS];
    missing[0] = 10;
    missing[4] = 5;
    w.equipment.equipment_deficits.insert(id, equipment_readiness::EquipmentDeficit { division: id, strength: FULL, missing });
    (w, owner, id, [own, borrowed, support])
}

#[cfg(feature = "real-data-tests")]
#[test]
fn equipment_movement_reads_only_issued_foreign_batches_rewards_and_unknown_anonymous_speed() {
    let (mut w, owner, id, models) = fixture();
    // Unissued national stock has no effect on a division input query.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant = { name = \"Unissued trucks\" type = motorized_equipment_1 allow_without_tech = yes }"),
        owner,
    );
    let unissued = w.equipment.equipment_designs[owner as usize].last().unwrap().id;
    w.equipment.named_inventory.stock[owner as usize].0.insert(unissued, 100);
    w.equipment.stockpiles[owner as usize][4] += 100;
    let before = crate::testkit::world_bytes(&w);
    let checksum = crate::sim::world_day::checksum(&w);
    let inputs = division_movement_inputs(&w, id).unwrap();
    assert_eq!(inputs.issued.len(), 3);
    assert!(!inputs.issued.iter().any(|v| v.design == unissued));
    let own = inputs.issued.iter().find(|v| v.design == models[0]).unwrap();
    assert_eq!(
        (own.count, own.archetype.as_deref(), own.raw_speed, own.effective_speed),
        (20, Some("motorized_equipment"), Some(10.0), Some(12.0))
    );
    let foreign = inputs.issued.iter().find(|v| v.design == models[1]).unwrap();
    assert_eq!(foreign.count, 10);
    assert_eq!(foreign.equipment.as_deref(), Some("motorized_equipment_1"));
    assert_eq!(foreign.raw_speed, Some(10.0));
    assert_eq!(foreign.mio_speed_bonus, Some(0.25));
    assert!((foreign.reward_speed_bonus.unwrap() - 0.3).abs() < 1e-12);
    assert!((foreign.effective_speed.unwrap() - 15.5).abs() < 1e-12);
    let support = inputs.issued.iter().find(|v| v.design == models[2]).unwrap();
    assert_eq!((support.count, support.raw_speed, support.effective_speed), (5, None, None));
    assert_eq!(inputs.missing[4], 5);
    assert_eq!(inputs.held[4], 30);
    assert_eq!(inputs.anonymous[4], Some(0));
    assert_eq!(inputs.anonymous[0], Some(inputs.held[0]));
    assert!(inputs.held[0] > 0);
    assert_eq!(inputs.anonymous[1], Some(inputs.held[1] - 5));
    let motorized = inputs.sub_units.iter().find(|u| u.name == "motorized").unwrap();
    assert_eq!(motorized.transport.as_deref(), Some("motorized_equipment"));
    assert_eq!(motorized.affects_speed, None);
    assert_eq!(motorized.matching_designs, vec![models[0], models[1]]);
    let engineer = inputs.sub_units.iter().find(|u| u.name == "engineer").unwrap();
    assert_eq!(engineer.affects_speed, Some(false));
    assert_eq!(engineer.matching_designs, vec![models[2]]);
    assert_eq!(division_movement_inputs(&w, id), Some(inputs));
    assert_eq!(division_movement_inputs(&w, u32::MAX), None);
    assert_eq!(crate::sim::world_day::checksum(&w), checksum);
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn equipment_movement_retains_surplus_incompatible_and_unresolved_lots_without_guessing() {
    let (mut w, owner, id, models) = fixture();
    w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots.0.insert(models[0], 40);
    let inputs = division_movement_inputs(&w, id).unwrap();
    assert_eq!(inputs.issued.iter().find(|v| v.design == models[0]).unwrap().count, 40);
    assert_eq!(inputs.named_excess[4], 20);
    assert_eq!(inputs.anonymous[4], Some(0));
    w.training_state.templates[owner as usize][2].motorized_battalions = 0;
    w.training_state.templates[owner as usize][2].infantry_battalions = 1;
    let inputs = division_movement_inputs(&w, id).unwrap();
    for lot in inputs.issued.iter().filter(|v| models[..2].contains(&v.design)) {
        assert_eq!(lot.fits_template, Some(false));
        assert_eq!(lot.raw_speed, Some(10.0));
    }
    // A malformed/legacy unresolved identity remains an explicit unknown
    // row. This query does not reconcile, delete or replace physical lots.
    w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots.0.insert(u32::MAX, 2);
    let inputs = division_movement_inputs(&w, id).unwrap();
    let unknown = inputs.issued.last().unwrap();
    assert_eq!((unknown.design, unknown.count), (u32::MAX, 2));
    assert_eq!((unknown.equipment.as_deref(), unknown.raw_speed, unknown.effective_speed), (None, None, None));
    assert!(inputs.anonymous.iter().all(Option::is_none));
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(u32::MAX), 2);
    let design = w.equipment.equipment_designs.iter_mut().flatten().find(|v| v.id == models[0]).unwrap();
    design.plan.stats.insert("maximum_speed".into(), 0.0);
    let inputs = division_movement_inputs(&w, id).unwrap();
    let zero = inputs.issued.iter().find(|v| v.design == models[0]).unwrap();
    assert_eq!((zero.raw_speed, zero.effective_speed), (Some(0.0), Some(0.0)), "explicit zero is distinct from an absent speed field");
}
