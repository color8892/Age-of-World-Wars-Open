use aoww_core::sim::test_planners::train_queued_divisions;
use aoww_core::sim::{BASIC_KINDS, Command, CountryId, DivisionKind, FULL, KINDS, Training, WarMode, World, kit_from_basic};
use aoww_core::testkit::scenarios::capture_from_fallen;
use aoww_core::testkit::scenarios::reinforce_divisions;
use aoww_core::testkit::steps::cancel_training_at;
use aoww_core::testkit::steps::declare_war;
use aoww_logistics::lots::{BatchModel, EquipmentBatchKey, EquipmentLots, split_named_lots};
use aoww_sim_economy::equipment_inventory::draw_equipment_named;
use std::collections::BTreeMap;
#[test]
fn anonymous_zero_delta_origin_survives_actual_civil_split_and_scalar_losses() {
    let key = EquipmentBatchKey { model: BatchModel::Anonymous(0), origin: Some(2), reliability_delta_ppm: 0 };
    let mut source = EquipmentLots::default();
    source.2.insert(key, 10);
    let mut destination = EquipmentLots::default();
    let mut remaining = [0; KINDS];
    remaining[0] = 7;
    let mut total = [0; KINDS];
    total[0] = 11;
    let mut moved = [0; KINDS];
    moved[0] = 3;
    split_named_lots(&mut source, &mut destination, &Default::default(), 0.3, &remaining, &total, &moved);
    assert_eq!(source.2[&key], 7);
    assert_eq!(destination.2[&key], 3, "existing destination stock is not mistaken for transferred cargo");
    assert!(source.properties_valid_for_totals(3, &Default::default(), &remaining));
    let before = source.clone();
    source.retain_scalar_property_counts(&before, 7, 4);
    assert_eq!(source.2[&key], 4);
    assert_eq!(source.reliability_batches(BatchModel::Anonymous(0), 6), vec![(0, 6)]);
    assert_eq!(source.discard_reliability_batch(BatchModel::Anonymous(0), 0, 3, 6), 3);
    assert_eq!(source.2[&key], 3);
    source.clear_origin_sender(2);
    assert!(source.2.is_empty());
}
#[test]
fn named_inventory_civil_split_rounding_stays_within_aggregate_slots() {
    let mut source = EquipmentLots(BTreeMap::from([(11, 1), (12, 1), (13, 1)]), Default::default(), Default::default());
    let mut destination = EquipmentLots::default();
    let kinds = BTreeMap::from([(11, 3), (12, 3), (13, 3)]);
    let mut remaining = [0; aoww_core::sim::KINDS];
    let mut moved = [0; aoww_core::sim::KINDS];
    remaining[3] = 1;
    moved[3] = 2;
    split_named_lots(&mut source, &mut destination, &kinds, 0.5, &remaining, &moved, &moved);
    assert_eq!(source.0, BTreeMap::from([(13, 1)]));
    assert_eq!(destination.0, BTreeMap::from([(11, 1), (12, 1)]));
}
use aoww_core::testkit::script;
fn setup() -> Option<(World, u16, u32)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"create_equipment_variant = {
        name = "Tracked tank" type = light_tank_chassis_1 allow_without_tech = yes
        modules = { main_armament_slot = tank_small_cannon }
    }"#,
        ),
        owner,
    );
    let id = w.equipment.equipment_designs[owner as usize].last().unwrap().id;
    Some((w, owner, id))
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_full_stock_saturation_does_not_duplicate_models() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let c = owner as usize;
    w.equipment.stockpiles[c][3] = i64::MAX - 2;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Tracked tank",
        10,
    )
    .unwrap();
    assert_eq!(w.equipment.stockpiles[c][3], i64::MAX);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 2);
    w.production.production_lines[c].clear();
    w.state_grid.state_eff.fill(FULL);
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), id, 4, 1.0, Some(3), true).unwrap();
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 2);
    let mut lots = EquipmentLots::default();
    lots.0.insert(id, 3);
    w.training_state.training[c].push(Training { equipment: kit_from_basic([0, 0, 0, 3, 0]), named_equipment: lots, ..Default::default() });
    cancel_training_at(&mut w, c, 0);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 2);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_production_counts_are_a_subset_not_extra_equipment() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let c = owner as usize;
    w.production.production_lines[c].clear();
    w.state_grid.state_eff.fill(FULL);
    let before = w.equipment.stockpiles[c][3];
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), id, 4, 1.0, Some(3), true).unwrap();
    for _ in 0..40 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    assert_eq!(w.equipment.stockpiles[c][3] - before, 3);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 3);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final acceptance")]
fn actual_model_equipment_efficiency_cap_affects_only_its_manufacturing_line() {
    let Some((mut w, owner, id)) = setup() else { return };
    let c = owner as usize;
    w.production.production_lines[c].clear();
    w.research.tech_factory_output[c] = 0.0;
    w.state_grid.state_eff.fill(FULL);
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), id, 1, 1.0, None, true).unwrap();
    let mut baseline = w.clone();
    w.equipment.equipment_designs[c]
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .mio_equipment_bonus
        .insert("production_efficiency_cap_factor".into(), 0.05);
    for world in [&mut w, &mut baseline] {
        world.production.production_lines[c][0].efficiency = 800;
        // No manufacturer is assigned: this is a physical model bonus.
        let line_id = world.production.production_lines[c][0].id;
        world.production.mio.mios.iter_mut().for_each(|m| m.lines.retain(|&line| line != line_id));
        aoww_core::testkit::scenarios::production(world);
    }
    assert_eq!(baseline.production.production_lines[c][0].efficiency, 800);
    assert_eq!(w.production.production_lines[c][0].efficiency, 810);
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&baseline, id)
            .unwrap()
            .mio_equipment_bonus
            .get("production_efficiency_cap_factor"),
        None
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_script_rewards_classify_tank_types_and_reject_unknown_names() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let c = owner as usize;
    let before = w.equipment.stockpiles[c];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"add_equipment_to_stockpile = {
        type = light_tank_chassis_1 version_name = "Tracked tank" amount = 25 producer = GER
    }"#,
        ),
        owner,
    );
    assert_eq!(w.equipment.stockpiles[c][3], before[3] + 25);
    assert_eq!(w.equipment.stockpiles[c][0], before[0]);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 25);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_to_stockpile = { type = light_tank_chassis_1 amount = 10 }"),
        owner,
    );
    assert_eq!(w.equipment.stockpiles[c][3], before[3] + 35);
    let after = w.equipment.stockpiles[c];
    for reward in [
        r#"type = light_tank_chassis_1 version_name = missing amount = 100"#,
        "type = missing_equipment amount = 100",
        r#"type = light_tank_chassis_1 version_name = "Tracked tank" producer = XXX amount = 100"#,
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_equipment_to_stockpile = {{ {reward} }}")), owner);
    }
    assert_eq!(w.equipment.stockpiles[c], after);
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Tracked tank",
        -100,
    )
    .unwrap();
    assert_eq!(w.equipment.stockpiles[c][3], before[3] + 10, "named removal never deletes anonymous tanks");
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_draws_anonymous_first_and_gates_captured_equipment() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let c = owner as usize;
    w.equipment.stockpiles[c][3] = 10;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Tracked tank",
        20,
    )
    .unwrap();
    let (taken, lots) = draw_equipment_named(&mut w, c, 3, 15, false);
    assert_eq!(taken, 15);
    assert_eq!(lots.count(id), 5);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 15);
    w.equipment.captured[c][3] = 30;
    w.equipment.named_inventory.captured[c].0.insert(id, 30);
    let (taken, lots) = draw_equipment_named(&mut w, c, 3, 100, false);
    assert_eq!(taken, 15);
    assert_eq!(lots.count(id), 15);
    assert_eq!(w.equipment.named_inventory.captured[c].count(id), 30);
    let (taken, lots) = draw_equipment_named(&mut w, c, 3, 100, true);
    assert_eq!(taken, 30);
    assert_eq!(lots.count(id), 30);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
fn training_fixture(w: &mut World, owner: u16, days: u16) -> i64 {
    let c = owner as usize;
    let need = w.training_state.templates[c][2].equipment_costs_from(&w.st.unit_data);
    assert!(need[3] > 0);
    w.equipment.stockpiles[c] = kit_from_basic([100_000; BASIC_KINDS]);
    w.equipment.stockpiles[c][3] = 0;
    w.pools.manpower[c] = 10_000_000;
    aoww_core::sim::equipment_inventory::change_named_stock(
        w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Tracked tank",
        need[3],
    )
    .unwrap();
    w.training_state.training[c] = vec![Training { template_id: 2, days_left: days, deploy_state: u32::MAX, ..Default::default() }];
    need[3]
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_training_cancel_and_resize_preserve_model_identity() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let c = owner as usize;
    let need = training_fixture(&mut w, owner, 10);
    let st = w.st.clone();
    let mut spare = vec![100_000; w.controller.len()];
    train_queued_divisions(&mut w, &st, &mut spare);
    assert_eq!(w.training_state.training[c][0].named_equipment.count(id), need);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::ResizeTrainingRun {
            owner: CountryId(owner),
            index: 0,
            count: 1,
            increase: true,
        })],
    );
    assert_eq!(w.training_state.training[c][0].named_equipment.count(id), need);
    assert!(w.training_state.training[c][1].named_equipment.0.is_empty());
    cancel_training_at(&mut w, c, 0);
    assert_eq!(w.equipment.stockpiles[c][3], need);
    assert_eq!(w.equipment.named_inventory.stock[c].count(id), need);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_deployment_reinforcement_and_losses_keep_assignments() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let need = training_fixture(&mut w, owner, 1);
    let st = w.st.clone();
    let mut spare = vec![100_000; w.controller.len()];
    // Other countries' starting divisions can already carry named equipment, so the
    // division under test is the one training adds.
    let before: std::collections::BTreeSet<_> = w.equipment.named_inventory.divisions.keys().copied().collect();
    train_queued_divisions(&mut w, &st, &mut spare);
    let new: Vec<_> = w.equipment.named_inventory.divisions.keys().filter(|d| !before.contains(d)).copied().collect();
    assert_eq!(new.len(), 1, "training deploys one division with named equipment");
    let division = new[0];
    assert_eq!(w.equipment.named_inventory.divisions[&division].lots.count(id), need);
    w.divisions.iter_mut().find(|d| d.id == division).unwrap().strength = FULL / 2;
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    let kept = need / 2;
    assert_eq!(w.equipment.named_inventory.divisions[&division].lots.count(id), kept);
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Tracked tank",
        need,
    )
    .unwrap();
    reinforce_divisions(&mut w, &st);
    assert!(w.equipment.named_inventory.divisions[&division].lots.count(id) > kept);
    let c = owner as usize;
    assert_eq!(
        w.equipment.named_inventory.divisions[&division].lots.count(id) + w.equipment.named_inventory.stock[c].count(id),
        kept + need
    );
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_inventory_capture_preserves_design_and_removes_fallen_assignment() {
    let Some((mut w, owner, id)) = setup() else {
        return;
    };
    let captor = w.st.tags.iter().position(|tag| tag == "POL").unwrap() as u16;
    w.training_state.templates[owner as usize][2].tank_battalions = 255;
    let st = w.st.clone();
    let full = w.training_state.templates[owner as usize][2].equipment_costs_from(&st.unit_data)[3];
    let loc = w.capital[owner as usize];
    let mut division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), loc.raw(), DivisionKind::Armor, 2);
    division.strength = 50;
    let division_id = division.id;
    let mut lots = EquipmentLots::default();
    lots.0.insert(id, full * 50 / FULL as i64);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, division.id, 50, lots);
    w.divisions.push(division);
    declare_war(&mut w, CountryId(owner), CountryId(captor));
    w.controller[loc.index()] = aoww_types::CountryId(captor);
    // Vanilla has no unconditional capture. Give the captor an actual maintenance
    // company so this inventory test exercises a positive, data-driven capture share.
    w.training_state.templates[captor as usize][0].support_extra |= 1 << 4;
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(captor));
    let holder = aoww_core::testkit::equipment::new_division(&mut w, CountryId(captor), loc.raw(), DivisionKind::Infantry, 0);
    w.divisions.push(holder);
    capture_from_fallen(&mut w, &st);
    assert!(w.equipment.named_inventory.captured[captor as usize].count(id) > 0);
    assert!(!w.equipment.named_inventory.divisions.contains_key(&division_id));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn named_inventory_parallel_simulation_is_deterministic_with_actual_models() {
    let Some((mut one, owner, _)) = setup() else {
        return;
    };
    let Some((mut eight, _, _)) = setup() else {
        return;
    };
    training_fixture(&mut one, owner, 2);
    training_fixture(&mut eight, owner, 2);
    for (threads, w) in [(1, &mut one), (8, &mut eight)] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            for _ in 0..20 {
                aoww_core::sim::world_day::step_day(w);
            }
        });
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert!(!one.equipment.named_inventory.divisions.is_empty());
    assert!(
        aoww_core::sim::equipment_inventory::named_inventory_valid(&one)
            && aoww_core::sim::equipment_inventory::named_inventory_valid(&eight)
    );
}
