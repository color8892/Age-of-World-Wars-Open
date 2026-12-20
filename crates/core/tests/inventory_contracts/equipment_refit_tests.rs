use aoww_core::sim::equipment_readiness::equipment_deficits_valid;
use aoww_core::sim::equipment_refit::draw_template_equipment;
use aoww_core::sim::equipment_refit::replenish_training_armor;
use aoww_core::sim::equipment_refit::retool;
use aoww_core::sim::equipment_refit::set_equipment_policy;
use aoww_core::sim::equipment_refit::template_equipment_available;
use aoww_core::sim::equipment_refit::upgrade_equipment;
use aoww_core::sim::test_planners::train_queued_divisions;
use aoww_core::sim::{Command, CountryId, DivisionKind, TankClass, WarMode};
use aoww_core::sim::{Division, DivisionTemplate, FULL, KINDS, Training, World};
use aoww_core::testkit::scenarios::reinforce_divisions;
use aoww_core::testkit::steps::cancel_training_at;
use aoww_logistics::lots::EquipmentLots;
use aoww_sim_economy::equipment_refit::{dilute_reinforcement_experience, refit_experience_retention};
#[test]
fn equipment_refit_xp_penalties_distinguish_retained_replaced_and_new_battalions() {
    let units = aoww_core::units_data::UnitData::default();
    let defines = aoww_core::defines::Defines::default();
    let old = DivisionTemplate { infantry_battalions: 2, ..Default::default() };
    assert_eq!(refit_experience_retention(&old, &old, &units, &defines), 1.0);
    let changed = DivisionTemplate { tank_battalions: 2, ..Default::default() };
    assert_eq!(refit_experience_retention(&old, &changed, &units, &defines), 0.5);
    let partial = DivisionTemplate { infantry_battalions: 1, tank_battalions: 1, ..Default::default() };
    assert_eq!(refit_experience_retention(&old, &partial, &units, &defines), 0.75);
    let expanded = DivisionTemplate { infantry_battalions: 4, ..Default::default() };
    assert_eq!(refit_experience_retention(&old, &expanded, &units, &defines), 1.0);
}
#[test]
fn equipment_refit_recruit_experience_changes_only_on_actual_personnel_delivery() {
    let mut d = Division { exp: 8000, ..Default::default() };
    dilute_reinforcement_experience(&mut d, 1000, 0);
    assert_eq!(d.exp, 8000);
    dilute_reinforcement_experience(&mut d, 1000, 1000);
    assert_eq!(d.exp, 4000);
    dilute_reinforcement_experience(&mut d, 0, 5);
    assert_eq!(d.exp, 0);
}
fn setup() -> Option<(World, u16, u32, u32)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    let script = aoww_core::pdx::parse(r#"create_equipment_variant = { name = "Refit tank" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_close_support_gun } }"#).0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let model = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    w.training_state.templates[c as usize][2] = DivisionTemplate {
        id: w.training_state.templates[c as usize][2].id,
        kind: DivisionKind::Armor,
        name: "Refit fixture".into(),
        tank_battalions: 4,
        ..Default::default()
    };
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    let __cap = w.capital[c as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
    let id = d.id;
    w.divisions.push(d);
    Some((w, c, model, id))
}
fn issue(w: &mut World, c: u16, model: u32, id: u32) -> i64 {
    let need = w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data)[3];
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, need);
    aoww_core::sim::equipment_inventory::assign_named_equipment(w, id, FULL, lots);
    need
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_refit_conversion_conserves_equipment_manpower_and_preserves_model_returns() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    let need = issue(&mut w, c, model, id);
    let stock = w.equipment.stockpiles[c as usize];
    let captured = w.equipment.captured[c as usize];
    let manpower = w.pools.manpower[c as usize];
    let old_mp = w.training_state.templates[c as usize][2].manpower_cost_from(&w.st.unit_data);
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id, id]).unwrap();
    assert!(!w.equipment.named_inventory.divisions.contains_key(&id));
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), need);
    let d = *w.divisions.iter().find(|d| d.id == id).unwrap();
    let infantry_mp = w.training_state.templates[c as usize][0].manpower_cost_from(&w.st.unit_data);
    assert_eq!(w.pools.manpower[c as usize] + infantry_mp * d.strength as i64 / FULL as i64, manpower + old_mp);
    let infantry = aoww_core::sim::equipment_readiness::division_equipment_held(&w, &d);
    for k in 0..KINDS {
        assert_eq!(
            w.equipment.stockpiles[c as usize][k] + w.equipment.captured[c as usize][k] + infantry[k],
            stock[k] + captured[k] + if k == 3 { need } else { 0 }
        );
    }
    set_equipment_policy(&mut w, CountryId(c), 2, 3, model, true).unwrap();
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 2, &[id]).unwrap();
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(w.pools.manpower[c as usize] + old_mp * d.strength as i64 / FULL as i64, manpower + old_mp);
    let held = aoww_core::sim::equipment_readiness::division_equipment_held(&w, d);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), held[3]);
    for k in 0..KINDS {
        assert_eq!(
            w.equipment.stockpiles[c as usize][k] + w.equipment.captured[c as usize][k] + held[k],
            stock[k] + captured[k] + if k == 3 { need } else { 0 }
        );
    }
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_refit_shortages_wait_but_foreign_division_rolls_back_whole_batch() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    issue(&mut w, c, model, id);
    w.equipment.stockpiles[c as usize] = [0; KINDS];
    w.equipment.captured[c as usize] = [0; KINDS];
    w.equipment.named_inventory.stock[c as usize].0.clear();
    w.equipment.named_inventory.captured[c as usize].0.clear();
    let before = aoww_core::sim::world_day::checksum(&w);
    let foreign = w.divisions.iter().find(|d| d.owner != c).unwrap().id;
    assert!(aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id, foreign]).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id, u32::MAX]).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id]).unwrap();
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert!(d.strength < FULL);
    assert_eq!(
        aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d),
        aoww_core::sim::equipment_readiness::division_equipment_required(&w, d)
    );
    assert!(equipment_deficits_valid(&w));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_refit_auto_replacement_is_chunked_and_returns_old_named_models() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    let need = w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data)[3];
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", need)
        .unwrap();
    set_equipment_policy(&mut w, CountryId(c), 2, 3, model, true).unwrap();
    w.supply.fill(1000);
    let total = w.equipment.stockpiles[c as usize][3];
    upgrade_equipment(&mut w);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), w.st.defines.equipment_upgrade_chunk as i64);
    for _ in 0..100 {
        upgrade_equipment(&mut w);
    }
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), need);
    assert_eq!(w.equipment.stockpiles[c as usize][3], total);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), 0);
    let old = w.equipment.named_inventory.divisions[&id].lots.clone();
    upgrade_equipment(&mut w);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots, old);
    let script = aoww_core::pdx::parse(r#"create_equipment_variant = { name = "Second tank" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }"#).0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let replacement = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(c),
        CountryId(c),
        "light_tank_chassis_1",
        "Second tank",
        need,
    )
    .unwrap();
    set_equipment_policy(&mut w, CountryId(c), 2, 3, replacement, true).unwrap();
    for _ in 0..100 {
        upgrade_equipment(&mut w);
    }
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(replacement), need);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), need);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_refit_policy_prefers_models_over_anonymous_training_stock_and_can_clear() {
    let Some((mut w, c, model, _)) = setup() else {
        return;
    };
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", 100)
        .unwrap();
    set_equipment_policy(&mut w, CountryId(c), 2, 3, model, false).unwrap();
    let (n, lots) = draw_template_equipment(&mut w, c as usize, 2, 3, 120, false);
    assert_eq!(n, 120);
    assert_eq!(lots.count(model), 100);
    set_equipment_policy(&mut w, CountryId(c), 2, 3, 0, false).unwrap();
    assert!(w.equipment.equipment_policies.is_empty());
    assert!(set_equipment_policy(&mut w, CountryId(c), 0, 0, model, true).is_err());
    assert!(w.equipment.equipment_policies.is_empty());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_refit_template_edit_returns_training_excess_and_adjusts_paid_manpower() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    let need = issue(&mut w, c, model, id);
    let old = w.training_state.templates[c as usize][2].clone();
    let old_mp = old.manpower_cost_from(&w.st.unit_data);
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, need);
    w.training_state.training[c as usize].push(Training {
        template_id: 2,
        started: true,
        equipment: old.equipment_costs_from(&w.st.unit_data),
        named_equipment: lots,
        days_left: 1,
        ..Default::default()
    });
    w.experience.army_experience[c as usize] = 1_000_000;
    let mp = w.pools.manpower[c as usize];
    let stock = w.equipment.stockpiles[c as usize][3];
    let mut new = old.clone();
    new.tank_battalions = 2;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index: 2, template: new.clone() })],
    );
    assert_eq!(w.training_state.templates[c as usize][2], new);
    assert_eq!(w.equipment.stockpiles[c as usize][3], stock + need);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), need);
    assert_eq!(w.training_state.training[c as usize][0].equipment[3], need / 2);
    assert_eq!(w.training_state.training[c as usize][0].named_equipment.count(model), need / 2);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), need / 2);
    assert_eq!(w.pools.manpower[c as usize], mp + (old_mp - new.manpower_cost_from(&w.st.unit_data)) + old_mp);
    assert!(!w.training_state.training[c as usize][0].started);
    assert_eq!(w.training_state.training[c as usize][0].subject_manpower, 0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_refit_foreign_model_refund_and_cancel_keep_captured_pool() {
    let Some((mut w, c, model, _)) = setup() else {
        return;
    };
    let foreign = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    let need = w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data)[3];
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, need);
    let mut equipment = [0; aoww_core::sim::KINDS];
    equipment[3] = need;
    w.training_state.training[foreign as usize].push(Training {
        template_id: 2,
        started: false,
        equipment,
        named_equipment: lots,
        ..Default::default()
    });
    let stock = w.equipment.stockpiles[foreign as usize][3];
    let captured = w.equipment.captured[foreign as usize][3];
    cancel_training_at(&mut w, foreign as usize, 0);
    assert!(w.training_state.training[foreign as usize].is_empty());
    assert_eq!(w.equipment.stockpiles[foreign as usize][3], stock);
    assert_eq!(w.equipment.captured[foreign as usize][3], captured + need);
    assert_eq!(w.equipment.named_inventory.captured[foreign as usize].count(model), need);
    assert!(set_equipment_policy(&mut w, CountryId(foreign), 2, 3, model, true).is_err());
    w.training_state.templates[foreign as usize][2].foreign_equipment = true;
    set_equipment_policy(&mut w, CountryId(foreign), 2, 3, model, true).unwrap();
    let (_, drawn) = draw_template_equipment(&mut w, foreign as usize, 2, 3, need, false);
    assert_eq!(drawn.count(model), 0);
    let (_, drawn) = draw_template_equipment(&mut w, foreign as usize, 2, 3, need, true);
    assert_eq!(drawn.count(model), need);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn equipment_refit_automatic_upgrades_are_deterministic_across_thread_counts() {
    let Some((mut one, c, model, id)) = setup() else {
        return;
    };
    let (mut eight, _, second, other) = setup().unwrap();
    assert_eq!(id, other);
    for (threads, w, design) in [(1, &mut one, model), (8, &mut eight, second)] {
        aoww_core::sim::equipment_inventory::change_named_stock(w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", 240)
            .unwrap();
        aoww_core::sim::equipment_refit::set_equipment_policy_mode(w, CountryId(c), 2, 3, design, true, true).unwrap();
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..20 {
                aoww_core::sim::world_day::step_day(w);
            }
        });
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert!(one.equipment.named_inventory.divisions[&id].lots.count(model) > 0);
    assert!(
        aoww_core::sim::equipment_inventory::named_inventory_valid(&one)
            && aoww_core::sim::equipment_inventory::named_inventory_valid(&eight)
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_eligibility_rejects_heavy_designs_and_never_draws_them_for_light_units() {
    let Some((mut w, c, light, _)) = setup() else {
        return;
    };
    let script=aoww_core::pdx::parse(r#"create_equipment_variant = { name = "Heavy fixture" type = heavy_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }"#).0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let heavy = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    assert_ne!(light, heavy);
    w.equipment.stockpiles[c as usize][3] = 0;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(c),
        CountryId(c),
        "heavy_tank_chassis_1",
        "Heavy fixture",
        100,
    )
    .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(set_equipment_policy(&mut w, CountryId(c), 2, 3, heavy, true).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let (n, lots) = draw_template_equipment(&mut w, c as usize, 2, 3, 100, false);
    assert_eq!(n, 0);
    assert!(lots.0.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", 30)
        .unwrap();
    assert_eq!(template_equipment_available(&w, c as usize, 2, 3, false), 30);
    let (n, lots) = draw_template_equipment(&mut w, c as usize, 2, 3, 100, false);
    assert_eq!(n, 30);
    assert_eq!(lots.count(light), 30);
    assert_eq!(lots.count(heavy), 0);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(heavy), 100);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_eligibility_only_mode_waits_instead_of_using_anonymous_equipment() {
    let Some((mut w, c, model, _)) = setup() else {
        return;
    };
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, false, true).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(template_equipment_available(&w, c as usize, 2, 3, false), 0);
    assert_eq!(draw_template_equipment(&mut w, c as usize, 2, 3, 10, false).0, 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, false, false).unwrap();
    assert_eq!(draw_template_equipment(&mut w, c as usize, 2, 3, 10, false).0, 10);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_eligibility_training_waits_then_replaces_existing_equipment_before_deployment() {
    let Some((mut w, c, model, _)) = setup() else {
        return;
    };
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, false, true).unwrap();
    let need = w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data);
    w.training_state.training[c as usize].push(Training {
        template_id: 2,
        started: true,
        days_left: 0,
        equipment: need,
        ..Default::default()
    });
    let st = w.st.clone();
    let mut spare = vec![100_000; w.controller.len()];
    let count = w.divisions.len();
    train_queued_divisions(&mut w, &st, &mut spare);
    assert_eq!(w.divisions.len(), count);
    assert_eq!(w.training_state.training[c as usize].len(), 1);
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(c),
        CountryId(c),
        "light_tank_chassis_1",
        "Refit tank",
        need[3],
    )
    .unwrap();
    for _ in 0..30 {
        train_queued_divisions(&mut w, &st, &mut spare);
    }
    assert!(w.training_state.training[c as usize].is_empty());
    assert_eq!(w.divisions.len(), count + 1);
    let deployed = w.divisions.last().unwrap();
    assert_eq!(w.equipment.named_inventory.divisions[&deployed.id].lots.count(model), need[3]);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_eligibility_reinforcement_waits_for_selected_model() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, false, true).unwrap();
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL / 2;
    let st = w.st.clone();
    let manpower = w.pools.manpower[c as usize];
    let stock = w.equipment.named_inventory.stock[c as usize].count(model);
    reinforce_divisions(&mut w, &st);
    // No selected model in stock: no tank is drawn. Integer equipment platforms may
    // still let a few men rejoin the equipment the division already holds.
    let strength = w.divisions.iter().find(|d| d.id == id).unwrap().strength;
    assert!((FULL / 2..=FULL / 2 + FULL / 100).contains(&strength), "{strength}");
    assert_eq!(w.equipment.named_inventory.divisions.get(&id).map_or(0, |a| a.lots.count(model)), 0);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), stock);
    let men = w.training_state.templates[c as usize][2].manpower_cost_from(&w.st.unit_data);
    let paid = manpower - w.pools.manpower[c as usize];
    assert!(paid >= 0 && paid <= men * (strength - FULL / 2) as i64 / FULL as i64 + 1, "{paid}");
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", 20)
        .unwrap();
    reinforce_divisions(&mut w, &st);
    assert!(w.divisions.iter().find(|d| d.id == id).unwrap().strength > FULL / 2);
    assert_eq!(
        w.equipment.named_inventory.divisions[&id].lots.count(model) + w.equipment.named_inventory.stock[c as usize].count(model),
        20
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_eligibility_conversion_waits_for_selected_model_even_when_categories_match() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    let mut t = w.training_state.templates[c as usize][2].clone();
    t.id = w.training_state.next_template_id;
    w.training_state.next_template_id += 1;
    let index = w.training_state.templates[c as usize].len() as u8;
    w.training_state.templates[c as usize].push(t);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), index, 3, model, false, true).unwrap();
    let need = w.training_state.templates[c as usize][index as usize].equipment_costs_from(&w.st.unit_data)[3];
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id]).unwrap();
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d)[3], need);
    assert!(!w.equipment.named_inventory.divisions.contains_key(&id));
    let xp = d.exp;
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", need)
        .unwrap();
    let total = w.equipment.stockpiles[c as usize][3];
    for _ in 0..100 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), need);
    assert_eq!(w.equipment.stockpiles[c as usize][3], total - need);
    assert!(!w.equipment.equipment_deficits.contains_key(&id));
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().exp, xp);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_eligibility_edit_removes_unused_only_policy_and_save_stays_readable() {
    let Some((mut w, c, model, _)) = setup() else {
        return;
    };
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, true, true).unwrap();
    let mut t = w.training_state.templates[c as usize][2].clone();
    t.tank_battalions = 0;
    t.infantry_battalions = 4;
    t.kind = DivisionKind::Infantry;
    w.experience.army_experience[c as usize] = 1_000_000;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index: 2, template: t.clone() })],
    );
    assert_eq!(w.training_state.templates[c as usize][2], t);
    assert!(w.equipment.equipment_policies.is_empty());
    set_equipment_policy(&mut w, CountryId(c), 2, 3, 0, false).unwrap();
    let path = aoww_core::testkit::TempSave::new("eligibility-edit");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _) = setup().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}
fn empty_pools(w: &mut World, c: u16) {
    w.equipment.stockpiles[c as usize] = [0; KINDS];
    w.equipment.captured[c as usize] = [0; KINDS];
    w.equipment.named_inventory.stock[c as usize].0.clear();
    w.equipment.named_inventory.captured[c as usize].0.clear();
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_expansion_retains_real_people_and_equipment_then_delivers_recruits() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    let need = issue(&mut w, c, model, id);
    w.divisions.retain(|d| d.id == id);
    w.equipment.named_inventory.divisions.retain(|&key, _| key == id);
    empty_pools(&mut w, c);
    let old = w.training_state.templates[c as usize][2].clone();
    let mut new = old.clone();
    new.id = 77;
    new.tank_battalions *= 2;
    let index = w.training_state.templates[c as usize].len() as u8;
    w.training_state.templates[c as usize].push(new.clone());
    w.divisions[0].exp = 8000;
    w.divisions[0].supply_lack = 0;
    w.pools.manpower[c as usize] = 0;
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id, id]).unwrap();
    assert_eq!(w.divisions[0].strength, FULL / 2);
    assert_eq!(w.divisions[0].exp, 8000);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), need);
    assert!(!w.equipment.equipment_deficits.contains_key(&id));
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id]).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let st = w.st.clone();
    reinforce_divisions(&mut w, &st);
    assert_eq!(w.divisions[0].strength, FULL / 2);
    assert_eq!(w.divisions[0].exp, 8000);
    w.pools.manpower[c as usize] = old.manpower_cost_from(&w.st.unit_data);
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", need)
        .unwrap();
    for _ in 0..100 {
        let before = w.divisions[0];
        let mp = w.pools.manpower[c as usize];
        let full_mp = new.manpower_cost_from(&w.st.unit_data);
        reinforce_divisions(&mut w, &st);
        let after = w.divisions[0];
        let old_men = full_mp * before.strength as i64 / FULL as i64;
        let new_men = full_mp * after.strength as i64 / FULL as i64;
        assert_eq!(mp - w.pools.manpower[c as usize], new_men - old_men);
        let expected = if new_men > old_men { (before.exp as i128 * old_men as i128 / new_men as i128) as u16 } else { before.exp };
        assert_eq!(after.exp, expected);
        if after.strength == FULL {
            break;
        }
    }
    assert_eq!(w.divisions[0].strength, FULL);
    assert_eq!(w.pools.manpower[c as usize], 0);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), need * 2);
    assert!(w.divisions[0].exp <= 4000 && w.divisions[0].exp > 3800);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_family_change_returns_named_models_and_rejects_anonymous_substitution() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    let need = issue(&mut w, c, model, id);
    empty_pools(&mut w, c);
    w.equipment.stockpiles[c as usize][3] = 10_000;
    let mut new = w.training_state.templates[c as usize][2].clone();
    new.id = 78;
    new.tank_class = TankClass::Medium;
    let index = w.training_state.templates[c as usize].len() as u8;
    w.training_state.templates[c as usize].push(new);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().exp = 8000;
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id]).unwrap();
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), need);
    assert!(!w.equipment.named_inventory.divisions.contains_key(&id));
    assert_eq!(
        aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d)[3],
        aoww_core::sim::equipment_readiness::division_equipment_required(&w, d)[3]
    );
    assert_eq!(d.exp, 4000);
    let before = w.equipment.stockpiles[c as usize][3];
    for _ in 0..10 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(w.equipment.stockpiles[c as usize][3], before);
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().exp, 4000);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_unchanged_personnel_requirement_does_not_repeat_rounding_or_xp_loss() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    issue(&mut w, c, model, id);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 337;
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().exp = 8000;
    let old = w.training_state.templates[c as usize][2].clone();
    let mut new = old.clone();
    new.name = "Renamed".into();
    let mp = w.pools.manpower[c as usize];
    for _ in 0..3 {
        retool(&mut w, CountryId(c), &[(id, old.clone(), new.clone())], None).unwrap();
    }
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(d.strength, 337);
    assert_eq!(d.exp, 8000);
    assert_eq!(w.pools.manpower[c as usize], mp);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_overflow_rejects_all_resources_strength_and_experience_atomically() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    issue(&mut w, c, model, id);
    w.equipment.stockpiles[c as usize][3] = i64::MAX;
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().exp = 8000;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id]).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_training_reservation_refunds_both_sources_and_cancellation_is_not_double_paid() {
    let Some((mut w, c, _, _)) = setup() else {
        return;
    };
    let subject = (0..w.st.n_countries).find(|&i| i != c as usize).unwrap() as u16;
    let old = w.training_state.templates[c as usize][2].clone();
    let old_mp = old.manpower_cost_from(&w.st.unit_data);
    w.training_state.training[c as usize].clear();
    w.training_state.training[c as usize].push(Training {
        template_id: 2,
        started: true,
        colonial_from: Some(subject),
        subject_manpower: old_mp / 2,
        ..Default::default()
    });
    let mut new = old.clone();
    new.tank_battalions *= 2;
    let owner_mp = w.pools.manpower[c as usize];
    let subject_mp = w.pools.manpower[subject as usize];
    retool(&mut w, CountryId(c), &[], Some((2, &old, &new))).unwrap();
    w.training_state.templates[c as usize][2] = new;
    assert!(!w.training_state.training[c as usize][0].started);
    assert_eq!(w.pools.manpower[c as usize], owner_mp + old_mp - old_mp / 2);
    assert_eq!(w.pools.manpower[subject as usize], subject_mp + old_mp / 2);
    let paid = w.pools.manpower.clone();
    cancel_training_at(&mut w, c as usize, 0);
    assert_eq!(w.pools.manpower, paid);
    assert!(w.training_state.training[c as usize].is_empty());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn training_refunds_frozen_veteran_source_after_reinstatement_and_ordinary_source_after_exile() {
    let Some((mut w, c, _, _)) = setup() else {
        return;
    };
    let owner = c as usize;
    let host = (0..w.st.n_countries)
        .find(|&i| i != owner && w.alive[i] && aoww_core::sim::exile::exile_host(&w, i as u16).is_none())
        .unwrap() as u16;
    let old = w.training_state.templates[owner][2].clone();
    let paid = old.manpower_cost_from(&w.st.unit_data);
    assert!(aoww_core::testkit::contracts::become_exiled_in(&mut w, c, host, Some(80.0)));
    w.training_state.training[owner] = vec![Training { template_id: 2, started: true, veteran_manpower: true, ..Default::default() }];
    let ordinary = w.pools.manpower[owner];
    let veterans = w.people.exile.veteran_manpower[owner];
    assert!(aoww_sim_politics::exile::end_exile(&mut w, aoww_core::sim::politics_rules(), c));
    let mut new = old.clone();
    new.tank_battalions *= 2;
    retool(&mut w, CountryId(c), &[], Some((2, &old, &new))).unwrap();
    w.training_state.templates[owner][2] = new;
    assert_eq!(w.pools.manpower[owner], ordinary);
    assert_eq!(w.people.exile.veteran_manpower[owner], veterans + paid);
    assert!(w.training_state.training[owner][0].veteran_manpower);
    assert!(!w.training_state.training[owner][0].started);
    cancel_training_at(&mut w, owner, 0);
    assert_eq!(w.people.exile.veteran_manpower[owner], veterans + paid);
    w.training_state.templates[owner][2] = old;
    w.training_state.training[owner] = vec![Training { template_id: 2, started: true, ..Default::default() }];
    assert!(aoww_core::testkit::contracts::become_exiled_in(&mut w, c, host, Some(80.0)));
    cancel_training_at(&mut w, owner, 0);
    assert_eq!(w.pools.manpower[owner], ordinary + paid);
    assert_eq!(w.people.exile.veteran_manpower[owner], veterans + paid);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_personnel_rounding_returns_residual_and_keeps_low_strength_divisions() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    issue(&mut w, c, model, id);
    let mut new = DivisionTemplate::standard_infantry();
    new.id = 79;
    new.infantry_battalions = 25;
    let index = w.training_state.templates[c as usize].len() as u8;
    w.training_state.templates[c as usize].push(new.clone());
    let old = w.training_state.templates[c as usize][2].clone();
    let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    d.strength = 137;
    let before = w.pools.manpower[c as usize] + old.manpower_cost_from(&w.st.unit_data) * 137 / FULL as i64;
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id]).unwrap();
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert!(d.strength > 0 && d.strength <= 50);
    assert_eq!(w.pools.manpower[c as usize] + new.manpower_cost_from(&w.st.unit_data) * d.strength as i64 / FULL as i64, before);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    assert!(equipment_deficits_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_shortage_and_experience_roundtrip_existing_save_sections() {
    let Some((mut w, c, model, id)) = setup() else {
        return;
    };
    issue(&mut w, c, model, id);
    empty_pools(&mut w, c);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().exp = 8000;
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), 0, &[id]).unwrap();
    assert!(w.equipment.equipment_deficits.contains_key(&id));
    let path = aoww_core::testkit::TempSave::new("progressive-refit");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _) = setup().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    let d = loaded.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(
        aoww_core::sim::equipment_readiness::division_equipment_missing(&w, w.divisions.iter().find(|d| d.id == id).unwrap()),
        aoww_core::sim::equipment_readiness::division_equipment_missing(&loaded, d)
    );
    assert_eq!(d.exp, 4000);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_training_armor_reconciliation_does_not_double_aggregate_equipment() {
    let Some((mut w, c, model, _)) = setup() else {
        return;
    };
    empty_pools(&mut w, c);
    let need = w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data)[3];
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Refit tank", need)
        .unwrap();
    let mut q = Training {
        template_id: 2,
        started: true,
        equipment: w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data),
        ..Default::default()
    };
    replenish_training_armor(&mut w, c as usize, &mut q).unwrap();
    assert_eq!(q.equipment[3], need);
    assert_eq!(q.named_equipment.count(model), need);
    assert_eq!(w.equipment.stockpiles[c as usize][3], need);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(model), 0);
    let before = aoww_core::sim::world_day::checksum(&w);
    replenish_training_armor(&mut w, c as usize, &mut q).unwrap();
    assert_eq!(q.equipment[3], need);
    assert_eq!(q.named_equipment.count(model), need);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
