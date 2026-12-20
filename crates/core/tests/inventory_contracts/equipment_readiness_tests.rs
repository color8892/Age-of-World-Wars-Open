use aoww_core::sim::equipment_inventory::EquipmentLots;
use aoww_core::sim::equipment_readiness::equipment_deficits_valid;
use aoww_core::sim::equipment_readiness::lose_division_equipment;
use aoww_core::sim::equipment_readiness::settle_volunteer_return_equipment;
use aoww_core::sim::equipment_refit::upgrade_equipment;
use aoww_core::sim::{CountryId, DivisionKind, DivisionTemplate, FULL, KINDS, WarMode, World};
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::equipment::division_combat;
use aoww_core::testkit::equipment::num_equipment_in_armies_k;
use aoww_core::testkit::scenarios::capture_from_fallen;
use aoww_core::testkit::scenarios::equipment_delivery_ratio;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn volunteer_cargo_keeps_named_shortages_and_fuel_through_fresh_restore_and_return() {
    let Some((mut w, c, id, model)) = fixture() else { return };
    lose_division_equipment(&mut w, id, 3, 23, Some(model)).unwrap();
    let receiver = (0..w.st.n_countries as u16).find(|&v| v != c && w.alive[v as usize]).unwrap();
    let d = w.divisions.remove(0);
    w.army_command.volunteer_deployments.push(aoww_core::sim::volunteers::VolunteerDeployment {
        sender: c,
        receiver,
        phase: 0,
        due_hour: 480,
        ids: vec![id],
        cargo: vec![d],
        home: vec![(id, d.loc)],
    });
    w.logistics.unit_fuel_buffers.push(aoww_core::sim::unit_fuel::UnitFuelBuffer {
        owner: c,
        id,
        capacity_micro: 100,
        stored_micro: 100,
        transferred_micro: 100,
        last_refill_hour: Some(0),
        ..Default::default()
    });
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    assert!(
        equipment_deficits_valid(&w)
            && aoww_core::sim::equipment_inventory::named_inventory_valid(&w)
            && aoww_core::testkit::scenarios::unit_fuel_valid(&w)
    );
    let bytes = aoww_core::testkit::encode_world(&w).unwrap();
    let mut resumed = w.clone();
    resumed.army_command.volunteer_deployments.clear();
    resumed.equipment.equipment_deficits.clear();
    resumed.logistics.unit_fuel_buffers.clear();
    aoww_core::testkit::decode_world(&mut resumed, bytes).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
    let held = aoww_core::sim::equipment_readiness::division_equipment_held(&w, &d);
    let strength = d.strength;
    settle_volunteer_return_equipment(&mut w, &d, 0.95);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &d), held.map(|n| (n as f64 * 0.95).floor() as i64));
    assert_eq!(w.army_command.volunteer_deployments[0].cargo[0].strength, strength);
    let saved = w.logistics.unit_fuel_buffers.clone();
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    assert_eq!(w.logistics.unit_fuel_buffers, saved);
}

fn fixture() -> Option<(World, u16, u32, u32)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    let script = aoww_core::pdx::parse(
        r#"create_equipment_variant = {
        name = "Readiness tank" type = light_tank_chassis_1 allow_without_tech = yes
        modules = { main_armament_slot = tank_small_cannon }
    }"#,
    )
    .0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let model = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    let __cap = w.capital[c as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
    let id = d.id;
    w.divisions = vec![d];
    w.equipment.named_inventory.divisions.clear();
    let n = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &d)[3];
    assert!(n > 0);
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, n);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    w.equipment.stockpiles[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.captured[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.named_inventory.stock[c as usize].0.clear();
    w.equipment.named_inventory.captured[c as usize].0.clear();
    w.pools.manpower[c as usize] = 0;
    w.training_state.recruit_manual.fill(true);
    w.divisions[0].supply_lack = 0;
    // Replacing the initial armies changes current demand. Repairs now use
    // actual rail/last-mile coverage rather than that army's cached congestion.
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(equipment_delivery_ratio(&w, &w.divisions[0]), 1000);
    Some((w, c, id, model))
}

fn stock(w: &mut World, c: u16, model: u32, n: i64) {
    let design = aoww_core::sim::equipment_inventory::equipment_design_any(w, model).unwrap().clone();
    aoww_core::sim::equipment_inventory::change_named_stock(w, CountryId(c), CountryId(c), &design.plan.equipment, &design.name, n)
        .unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_named_loss_and_repair_do_not_consume_men() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    let before = w.divisions[0];
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &before)[3];
    let demand = aoww_sim_economy::trade::equipment_need(&w, CountryId(c));
    assert_eq!(lose_division_equipment(&mut w, id, 3, 23, Some(model)).unwrap(), 23);
    assert_eq!(w.divisions[0].strength, FULL);
    assert_eq!(
        aoww_sim_economy::trade::equipment_need(&w, CountryId(c))[3],
        demand[3] + 23,
        "production demand includes equipment-only shortages at full personnel strength"
    );
    assert_eq!(w.divisions[0].exp, before.exp);
    assert_eq!(w.pools.manpower[c as usize], 0);
    assert_eq!(w.equipment.stockpiles[c as usize], [0; aoww_core::sim::KINDS]);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &w.divisions[0])[3], full - 23);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), full - 23);
    aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3], 23);
    stock(&mut w, c, model, 23);
    for _ in 0..100 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert!(w.equipment.equipment_deficits.is_empty());
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), full);
    assert_eq!(aoww_sim_economy::trade::equipment_need(&w, CountryId(c))[3], demand[3]);
    assert_eq!(w.pools.manpower[c as usize], 0);
    assert_eq!(w.equipment.stockpiles[c as usize][3], 0);
    assert_eq!(w.divisions[0].strength, FULL);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_anonymous_loss_is_capped_and_replenishes_at_full_strength() {
    let Some((mut w, c, id, _)) = fixture() else {
        return;
    };
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[0];
    let script_count = num_equipment_in_armies_k(&w, c, "infantry_equipment");
    assert!(full > 0);
    assert_eq!(lose_division_equipment(&mut w, id, 0, i64::MAX, None).unwrap(), full);
    assert_eq!(lose_division_equipment(&mut w, id, 0, 10, None).unwrap(), 0);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &w.divisions[0])[0], 0);
    assert!((script_count - num_equipment_in_armies_k(&w, c, "infantry_equipment") - full as f64 / 1000.0).abs() < 1e-9);
    assert!(lose_division_equipment(&mut w, id, KINDS, 1, None).is_err());
    assert!(lose_division_equipment(&mut w, id, 0, -1, None).is_err());
    w.equipment.stockpiles[c as usize][0] = full;
    for _ in 0..100 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &w.divisions[0])[0], full);
    assert_eq!(w.equipment.stockpiles[c as usize][0], 0);
    assert_eq!(w.pools.manpower[c as usize], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_casualties_scale_shortages_without_double_named_losses() {
    let Some((mut w, _, id, model)) = fixture() else {
        return;
    };
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[3];
    lose_division_equipment(&mut w, id, 3, 20, Some(model)).unwrap();
    w.divisions[0].strength = FULL / 2;
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3], 10);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), (full - 20) / 2);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    for _ in 0..10 {
        aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
        aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    w.divisions.clear();
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    assert!(w.equipment.equipment_deficits.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_missing_model_changes_combat_and_repair_restores_it() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    let original = division_combat(&w, &w.divisions[0]).unwrap();
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[3];
    lose_division_equipment(&mut w, id, 3, full, Some(model)).unwrap();
    assert!(!w.equipment.named_inventory.divisions.contains_key(&id));
    let empty = division_combat(&w, &w.divisions[0]).unwrap();
    assert!(empty.profile.soft_attack < original.profile.soft_attack);
    assert!(empty.profile.breakthrough < original.profile.breakthrough);
    assert_eq!(w.divisions[0].strength, FULL);
    assert!(aoww_core::testkit::equipment::named_division_combat(&w).contains_key(&id));
    stock(&mut w, c, model, full);
    for _ in 0..100 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    let restored = division_combat(&w, &w.divisions[0]).unwrap();
    assert_eq!(restored.profile.soft_attack, original.profile.soft_attack);
    assert_eq!(restored.profile.breakthrough, original.profile.breakthrough);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_conversion_refunds_only_remaining_equipment_and_fills_shortages() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[3];
    lose_division_equipment(&mut w, id, 3, 23, Some(model)).unwrap();
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id]).unwrap();
    assert!(w.equipment.equipment_deficits.contains_key(&id));
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), full - 23);
    w.equipment.stockpiles[c as usize][0] = 1_000_000;
    w.equipment.stockpiles[c as usize][1] = 1_000_000;
    w.equipment.stockpiles[c as usize][2] = 1_000_000;
    w.equipment.stockpiles[c as usize][4] = 1_000_000;
    for _ in 0..100 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert!(w.equipment.equipment_deficits.is_empty());
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), full - 23);
    assert_eq!(w.equipment.stockpiles[c as usize][3], full - 23);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_upgrade_does_not_refund_destroyed_equipment() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[3];
    lose_division_equipment(&mut w, id, 3, 20, Some(model)).unwrap();
    // Replacing anonymous rifles must not count the missing rifles as issued.
    let script = aoww_core::pdx::parse(
        r#"create_equipment_variant = {
        name = "Readiness rifle" type = infantry_equipment_1 allow_without_tech = yes
    }"#,
    )
    .0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let rifle = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    let weapons = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[0];
    lose_division_equipment(&mut w, id, 0, weapons, None).unwrap();
    stock(&mut w, c, rifle, weapons);
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 0, rifle, true, false).unwrap();
    upgrade_equipment(&mut w);
    assert_eq!(w.equipment.stockpiles[c as usize][0], weapons);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(rifle), weapons);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), full - 20);
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn equipment_readiness_real_daily_loop_is_identical_with_one_and_eight_threads() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    lose_division_equipment(&mut w, id, 3, 19, Some(model)).unwrap();
    stock(&mut w, c, model, 19);
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut world = w.clone();
            for _ in 0..12 {
                aoww_core::sim::world_day::step_day(&mut world);
            }
            assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&world, &world.divisions[0])[3], 0);
            (
                aoww_core::sim::world_day::checksum(&world),
                world.equipment.named_inventory.divisions[&id].lots.clone(),
                world.pools.manpower[c as usize],
            )
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_mixed_armor_repairs_the_missing_family_only() {
    let Some((mut w, c, id, light)) = fixture() else {
        return;
    };
    let script = aoww_core::pdx::parse(
        r#"create_equipment_variant = {
        name = "Readiness medium" type = medium_tank_chassis_1 allow_without_tech = yes
        modules = { main_armament_slot = tank_small_cannon }
    }"#,
    )
    .0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let medium = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    w.training_state.templates[c as usize][2]
        .replace_layout_cells(&[(0, 0, "light_armor"), (0, 1, "medium_armor")], &w.st.unit_data)
        .unwrap();
    let need = w.training_state.templates[c as usize][2].armor_needs(&w.st.unit_data, FULL);
    let mut lots = EquipmentLots::default();
    lots.0.insert(light, need["light_tank_chassis"]);
    lots.0.insert(medium, need["medium_tank_chassis"]);
    w.equipment.named_inventory.divisions.remove(&id);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    let profile = division_combat(&w, &w.divisions[0]).unwrap().profile;
    lose_division_equipment(&mut w, id, 3, 20, Some(light)).unwrap();
    assert!(division_combat(&w, &w.divisions[0]).unwrap().profile.soft_attack < profile.soft_attack);
    stock(&mut w, c, medium, 20);
    for _ in 0..10 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3], 20);
    stock(&mut w, c, light, 20);
    for _ in 0..30 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3], 0);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(light), need["light_tank_chassis"]);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(medium), need["medium_tank_chassis"]);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(medium), 20);
    assert_eq!(division_combat(&w, &w.divisions[0]).unwrap().profile.soft_attack, profile.soft_attack);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_repairs_obey_strict_model_and_foreign_stock_permissions() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    lose_division_equipment(&mut w, id, 3, 10, Some(model)).unwrap();
    w.training_state.templates[c as usize][2].foreign_equipment = false;
    w.equipment.captured[c as usize][3] = 10;
    w.equipment.named_inventory.captured[c as usize].0.insert(model, 10);
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, false, true).unwrap();
    w.equipment.stockpiles[c as usize][3] = 100;
    aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    assert_eq!(
        aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3],
        10,
        "anonymous tanks and forbidden captures cannot satisfy a strict model policy"
    );
    w.training_state.templates[c as usize][2].foreign_equipment = true;
    for _ in 0..10 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3], 0);
    assert_eq!(w.equipment.captured[c as usize][3], 0);
    assert_eq!(w.equipment.stockpiles[c as usize][3], 100);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_repairs_use_template_priority_then_division_id() {
    let Some((initial, c, id, model)) = fixture() else {
        return;
    };
    for higher_priority in [false, true] {
        let mut w = initial.clone();
        let __cap = w.capital[c as usize].raw();
        let mut second = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
        let other = second.id;
        if higher_priority {
            let mut t = w.training_state.templates[c as usize][2].clone();
            let index = w.training_state.templates[c as usize].len() as u8;
            t.id = index as u32;
            t.priority = DivisionTemplate::PRIORITY_HIGH;
            w.training_state.templates[c as usize].push(t);
            second.template_id = index;
            w.training_state.templates[c as usize][2].priority = DivisionTemplate::PRIORITY_LOW;
        }
        w.divisions = std::iter::once(second).chain(w.divisions.iter().copied()).collect();
        let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &second)[3];
        let mut lots = EquipmentLots::default();
        lots.0.insert(model, full);
        aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, other, FULL, lots);
        lose_division_equipment(&mut w, id, 3, 3, Some(model)).unwrap();
        lose_division_equipment(&mut w, other, 3, 3, Some(model)).unwrap();
        stock(&mut w, c, model, 3);
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
        let first = if higher_priority { other } else { id };
        let last = if higher_priority { id } else { other };
        assert!(!w.equipment.equipment_deficits.contains_key(&first));
        assert_eq!(w.equipment.equipment_deficits[&last].missing[3], 3);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_readiness_destroyed_equipment_is_not_captured_from_fallen_units() {
    let Some((mut w, c, id, model)) = fixture() else {
        return;
    };
    let captor = w.st.tags.iter().position(|tag| tag == "POL").unwrap() as u16;
    let full = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0])[3];
    lose_division_equipment(&mut w, id, 3, full, Some(model)).unwrap();
    let mut defeated = w.clone();
    defeated.wars.declare(c, captor);
    for p in 0..defeated.controller.len() {
        if defeated.controller[p] == c {
            defeated.controller[p] = aoww_types::CountryId(captor);
        }
    }
    let captured = defeated.equipment.captured[captor as usize][3];
    check_capitulations(&mut defeated);
    assert!(!defeated.alive[c as usize]);
    assert_eq!(defeated.equipment.captured[captor as usize][3], captured, "capitulation must not distribute destroyed tanks");
    w.divisions[0].strength = 0;
    w.wars.declare(c, captor);
    w.controller[w.divisions[0].loc as usize] = aoww_types::CountryId(captor);
    let stock = w.equipment.captured[captor as usize][3];
    let st = w.st.clone();
    capture_from_fallen(&mut w, &st);
    assert_eq!(w.equipment.captured[captor as usize][3], stock);
    assert_eq!(w.equipment.named_inventory.captured[captor as usize].count(model), 0);
    assert!(w.equipment.equipment_deficits.is_empty());
}
