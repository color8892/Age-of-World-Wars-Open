//! Homogeneous armour families against the installed unit and equipment data.
use aoww_core::save::Header;
use aoww_core::save::{Bin, Saveable};
use aoww_core::sim::equipment_refit::upgrade_equipment;
use aoww_core::sim::test_planners::train_queued_divisions;
use aoww_core::sim::{Command, CountryId, DivisionKind, DivisionTemplate, FULL, TankClass, Training, WarMode, World, equipment_inventory};
use aoww_core::testkit::equipment::division_combat;
use aoww_sim_land::division_template::template_from_oob;
use aoww_sim_land::scripted_army::grant_script_template;
use aoww_world::helpers::template_combat_with_mods;
use equipment_inventory::EquipmentLots;

fn fixture() -> Option<(World, u16, u32, u32, u32, u32)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    let before: std::collections::BTreeSet<_> = w.equipment.equipment_designs[c as usize].iter().map(|d| d.id).collect();
    let block = aoww_core::pdx::parse(r#"
        create_equipment_variant = { name = "Class light" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }
        create_equipment_variant = { name = "Class medium" type = medium_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }
        create_equipment_variant = { name = "Class heavy" type = heavy_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }
    "#).0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&block, &Default::default()), c);
    let models = &w.equipment.equipment_designs[c as usize];
    assert_eq!(models.len(), before.len() + 3, "the fixture adds three designs without discarding historical models");
    assert!(before.iter().all(|id| models.iter().any(|design| design.id == *id)));
    let created = |name: &str, chassis: &str| {
        let matches: Vec<_> = models.iter().filter(|d| !before.contains(&d.id) && d.name == name).collect();
        assert_eq!(matches.len(), 1, "one new design named {name}");
        let design = matches[0];
        assert_eq!(design.plan.equipment, chassis);
        assert!(design.plan.complete);
        design.id
    };
    let (light, medium, heavy) = (
        created("Class light", "light_tank_chassis_1"),
        created("Class medium", "medium_tank_chassis_1"),
        created("Class heavy", "heavy_tank_chassis_1"),
    );
    w.training_state.templates[c as usize][2] =
        DivisionTemplate { id: 2, name: "Class fixture".into(), kind: DivisionKind::Armor, tank_battalions: 4, ..Default::default() };
    let __cap = w.capital[c as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
    let id = d.id;
    w.divisions.push(d);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    Some((w, c, light, medium, heavy, id))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_classes_use_original_requirements_and_combat_subunits() {
    let Some((w, c, light, medium, heavy, _)) = fixture() else { return };
    let mut t = w.training_state.templates[c as usize][2].clone();
    for (class, count, model, wrong) in
        [(TankClass::Light, 240, light, medium), (TankClass::Medium, 200, medium, heavy), (TankClass::Heavy, 160, heavy, light)]
    {
        t.tank_class = class;
        assert_eq!(t.equipment_costs_from(&w.st.unit_data)[3], count);
        assert_eq!(t.manpower_cost_from(&w.st.unit_data), 2000);
        assert_eq!(t.training_days(&w.st.unit_data), 180);
        assert!(aoww_core::sim::equipment_refit::model_fits(&w, &t, model, 3));
        assert!(!aoww_core::sim::equipment_refit::model_fits(&w, &t, wrong, 3));
        let model_stats = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.combat_stats();
        let stats = t.stats(&w.st.unit_data, |_| model_stats).unwrap();
        let unit = w.st.unit_data.get(class.unit()).unwrap();
        assert!((stats.soft_attack - model_stats.soft_attack * (1.0 + unit.stat_mult.soft_attack) * 4.0).abs() < 0.001);
        assert!((stats.armor - model_stats.armor).abs() < 0.001);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_classes_changed_family_checks_unlock_and_charges_xp() {
    let Some((mut w, c, _, _, _, _)) = fixture() else { return };
    let old = w.training_state.templates[c as usize][2].clone();
    let mut medium = old.clone();
    medium.tank_class = TankClass::Medium;
    w.research.researched[c as usize].fill(false);
    assert_eq!(
        medium.newly_locked_subunit(&w.training_state.templates[c as usize], Some(2), &w.st.tech, &w.research.researched[c as usize]),
        Some("medium_armor")
    );
    w.experience.army_experience[c as usize] = 50_000;
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index: 2, template: medium.clone() })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "locked family changes nothing");
    w.research.researched[c as usize].fill(true);
    assert_eq!(
        medium.newly_locked_subunit(&w.training_state.templates[c as usize], Some(2), &w.st.tech, &w.research.researched[c as usize]),
        None
    );
    assert_eq!(old.change_xp_cost(&medium, &w.st.defines), 8 * w.st.defines.division_change_cost_xp + w.st.defines.division_group_cost_xp);
    let empty = DivisionTemplate { tank_class: TankClass::Heavy, ..Default::default() };
    assert_eq!(empty.change_xp_cost(&DivisionTemplate::default(), &w.st.defines), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_classes_retool_returns_light_models_and_waits_for_medium_stock() {
    let Some((mut w, c, light, medium, _, id)) = fixture() else { return };
    let mut lots = EquipmentLots::default();
    lots.0.insert(light, 240);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    w.equipment.stockpiles[c as usize][3] = 0;
    w.experience.army_experience[c as usize] = 50_000;
    w.research.researched[c as usize].fill(true);
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, light, true, true).unwrap();
    let mut new = w.training_state.templates[c as usize][2].clone();
    new.tank_class = TankClass::Medium;
    let mp = w.pools.manpower[c as usize];
    // v157 progressive refit: without medium stock the retool still applies. The
    // incompatible light models return to stock and the medium gap waits for supply.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index: 2, template: new })],
    );
    assert_eq!(w.training_state.templates[c as usize][2].tank_class, TankClass::Medium);
    assert_eq!(w.equipment.named_inventory.divisions.get(&id).map_or(0, |a| a.lots.count(light)), 0);
    assert_eq!(w.equipment.named_inventory.divisions.get(&id).map_or(0, |a| a.lots.count(medium)), 0);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d)[3], 200, "the whole medium load is an open gap");
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(c),
        CountryId(c),
        "medium_tank_chassis_1",
        "Class medium",
        200,
    )
    .unwrap();
    for _ in 0..200 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(medium), 200);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(light), 240);
    assert_eq!(w.equipment.stockpiles[c as usize][3], 240);
    assert_eq!(w.pools.manpower[c as usize], mp);
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(c), 2, 3).is_none());
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    // A full medium load must derive stats from medium units and this actual model.
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    let actual = division_combat(&w, d).unwrap().profile;
    let stats = aoww_core::sim::equipment_inventory::equipment_design_any(&w, medium).unwrap().plan.combat_stats();
    let base = DivisionTemplate::standard_infantry().stats(&w.st.unit_data, |a| w.st.equipment.best(a, 1936)).unwrap();
    let expected = template_combat_with_mods(
        &w.training_state.templates[c as usize][2],
        &base,
        &w.st.unit_data,
        |_| stats,
        &aoww_core::sim::land_rules().country_sub_unit_modifiers(&w, CountryId(c)),
    )
    .unwrap()
    .profile;
    assert!((actual.soft_attack - expected.soft_attack).abs() < 0.001);
    assert!((actual.armor - expected.armor).abs() < 0.001);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_classes_edit_returns_training_models_and_restarts_training() {
    let Some((mut w, c, light, _, _, id)) = fixture() else { return };
    w.divisions.retain(|d| d.id != id);
    w.equipment.stockpiles[c as usize][3] = 0;
    w.experience.army_experience[c as usize] = 50_000;
    w.research.researched[c as usize].fill(true);
    let mut lots = EquipmentLots::default();
    lots.0.insert(light, 240);
    let mut equipment = [0; aoww_core::sim::KINDS];
    equipment[3] = 240;
    w.training_state.training[c as usize].push(Training {
        template_id: 2,
        started: true,
        days_left: 1,
        equipment,
        named_equipment: lots,
        ..Default::default()
    });
    let mut new = w.training_state.templates[c as usize][2].clone();
    new.tank_class = TankClass::Heavy;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index: 2, template: new })],
    );
    assert_eq!(w.training_state.templates[c as usize][2].tank_class, TankClass::Heavy);
    assert_eq!(w.training_state.training[c as usize][0].equipment[3], 0);
    assert!(w.training_state.training[c as usize][0].named_equipment.0.is_empty());
    assert_eq!(w.training_state.training[c as usize][0].days_left, 180);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(light), 240);
    let st = w.st.clone();
    let mut spent = vec![0; w.st.n_countries];
    train_queued_divisions(&mut w, &st, &mut spent);
    assert_eq!(w.training_state.training[c as usize][0].equipment[3], 0, "returned light tanks cannot fill heavy battalions");
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_classes_oob_and_script_rewards_preserve_homogeneous_tank_type() {
    let Some((mut w, c, _, _, _, _)) = fixture() else { return };
    for (name, class) in [("medium_armor", TankClass::Medium), ("heavy_armor", TankClass::Heavy)] {
        let source = aoww_core::history_oob::OobTemplate {
            name: format!("Reward {name}"),
            battalions: [(name.to_owned(), 3), ("motorized".to_owned(), 2)].into(),
            ..Default::default()
        };
        let t = template_from_oob(&source, 88);
        assert_eq!(t.tank_class, class);
        assert_eq!(t.tank_battalions, 3);
        grant_script_template(&mut w, aoww_core::sim::land_rules(), CountryId(c), &source, 1).unwrap();
        assert_eq!(w.training_state.templates[c as usize].last().unwrap().tank_class, class);
    }
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn armor_classes_heavy_training_and_upgrade_match_one_and_eight_threads() {
    let Some((mut one, c, _, _, heavy, id)) = fixture() else { return };
    let (mut eight, _, _, _, second, other) = fixture().unwrap();
    assert_eq!((heavy, id), (second, other));
    for (threads, w) in [(1, &mut one), (8, &mut eight)] {
        w.training_state.templates[c as usize][2].tank_class = TankClass::Heavy;
        aoww_core::testkit::equipment::refresh_template_combat_of(w, CountryId(c));
        aoww_core::sim::equipment_inventory::change_named_stock(w, CountryId(c), CountryId(c), "heavy_tank_chassis_1", "Class heavy", 400)
            .unwrap();
        aoww_core::sim::equipment_refit::set_equipment_policy_mode(w, CountryId(c), 2, 3, heavy, true, true).unwrap();
        let _ = aoww_core::sim::world_commands::apply_commands(
            w,
            &[Command::Economy(aoww_core::sim::EconomyCommand::Recruit { owner: CountryId(c), template: 2, count: 1 })],
        );
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..20 {
                aoww_core::sim::world_day::step_day(w);
            }
        });
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(w));
        assert!(w.equipment.named_inventory.divisions[&id].lots.count(heavy) > 0);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
}

#[test]
fn armor_classes_invalid_save_discriminant_is_rejected() {
    let header = || Header { provinces: 0, states: 0, countries: 0, techs: 0, events: 0 };
    let mut t = DivisionTemplate { tank_class: TankClass::Heavy, tank_battalions: 3, ..Default::default() };
    let mut b = Bin::writer();
    b.header(&mut header());
    t.state(&mut b);
    let mut bytes = b.written().unwrap();
    let mut light = t.clone();
    light.tank_class = TankClass::Light;
    let mut other = Bin::writer();
    other.header(&mut header());
    light.state(&mut other);
    let other_bytes = other.written().unwrap();
    assert_eq!(bytes.len(), other_bytes.len());
    let offsets: Vec<_> = bytes.iter().zip(&other_bytes).enumerate().filter_map(|(i, (a, b))| (a != b).then_some(i)).collect();
    assert_eq!(offsets.len(), 1, "only the armor discriminant differs");
    let class_offset = offsets[0];
    bytes[class_offset] = 255;
    let mut b = Bin::reader(bytes);
    b.header(&mut header());
    DivisionTemplate::default().state(&mut b);
    assert!(b.done().unwrap_err().to_string().contains("invalid template tank class"));
}

fn role_model(w: &mut World, c: u16, class: TankClass) -> (u32, String, String) {
    let unit = w.st.unit_data.get(class.unit()).unwrap();
    let archetype = unit.need.keys().find(|n| n.contains("tank")).unwrap();
    let equipment = format!("{archetype}_1");
    let name = format!("Role {}", class.label());
    let gun = if matches!(class, TankClass::LightSpg | TankClass::MediumSpg | TankClass::HeavySpg) {
        "tank_close_support_gun"
    } else {
        "tank_small_cannon"
    };
    let text = format!(
        r#"create_equipment_variant = {{ name = "{name}" type = {equipment} allow_without_tech = yes modules = {{ main_armament_slot = {gun} }} }}"#
    );
    let script = aoww_core::pdx::parse(&text).0;
    let before = w.equipment.equipment_designs[c as usize].len();
    aoww_core::script::effect_dispatch::run_effects(w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    assert_eq!(w.equipment.equipment_designs[c as usize].len(), before + 1, "{equipment}");
    let d = w.equipment.equipment_designs[c as usize].last().unwrap();
    assert!(d.ready && d.plan.complete, "{equipment}");
    (d.id, equipment, name)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_roles_six_families_resolve_duplicated_designs_requirements_and_stats() {
    let Some((mut w, c, light, medium, _, _)) = fixture() else { return };
    for class in
        [TankClass::LightSpg, TankClass::MediumSpg, TankClass::HeavySpg, TankClass::LightTd, TankClass::MediumTd, TankClass::HeavyTd]
    {
        let (model, equipment, _) = role_model(&mut w, c, class);
        let t = DivisionTemplate { tank_class: class, tank_battalions: 4, ..Default::default() };
        assert_eq!(t.equipment_costs_from(&w.st.unit_data)[3], 160);
        assert!(aoww_core::sim::equipment_refit::model_fits(&w, &t, model, 3));
        assert!(
            !aoww_core::sim::equipment_refit::model_fits(&w, &t, light, 3)
                && !aoww_core::sim::equipment_refit::model_fits(&w, &t, medium, 3)
        );
        assert!(w.st.equipment.stats(&equipment).armor > 0.0);
        let stats = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.combat_stats();
        let profile = t.stats(&w.st.unit_data, |_| stats).unwrap();
        let u = w.st.unit_data.get(class.unit()).unwrap();
        assert!((profile.soft_attack - stats.soft_attack * (1.0 + u.stat_mult.soft_attack) * 4.0).abs() < 0.001);
        assert!((profile.ap_attack - stats.ap_attack * (1.0 + u.stat_mult.ap_attack)).abs() < 0.001);
        if matches!(class, TankClass::LightTd | TankClass::MediumTd | TankClass::HeavyTd) {
            assert!((u.stat_mult.ap_attack - 0.15).abs() < 0.001);
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_roles_same_category_conversion_waits_for_correct_role() {
    let Some((mut w, c, _, medium, _, id)) = fixture() else { return };
    let (spg, equipment, name) = role_model(&mut w, c, TankClass::MediumSpg);
    w.training_state.templates[c as usize][2].tank_class = TankClass::Medium;
    let mut lots = EquipmentLots::default();
    lots.0.insert(medium, 200);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    w.equipment.stockpiles[c as usize][3] = 0;
    let mut target = w.training_state.templates[c as usize][2].clone();
    target.tank_class = TankClass::MediumSpg;
    target.id = 88;
    let index = w.training_state.templates[c as usize].len() as u8;
    w.training_state.templates[c as usize].push(target);
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), index, 3, spg, true, true).unwrap();
    aoww_core::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id]).unwrap();
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    let need = aoww_core::sim::equipment_readiness::division_equipment_required(&w, d)[3];
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d)[3], need);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(medium), 200);
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), &equipment, &name, need).unwrap();
    for _ in 0..100 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(spg), need);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(medium), 200);
    assert_eq!(w.equipment.stockpiles[c as usize][3], 200);
    assert!(!w.equipment.equipment_deficits.contains_key(&id));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_roles_script_oob_and_xp_preserve_exact_role() {
    let Some((mut w, c, _, _, _, _)) = fixture() else { return };
    for class in
        [TankClass::LightSpg, TankClass::MediumSpg, TankClass::HeavySpg, TankClass::LightTd, TankClass::MediumTd, TankClass::HeavyTd]
    {
        let source = aoww_core::history_oob::OobTemplate {
            name: class.label().into(),
            battalions: [(class.unit().into(), 3), ("infantry".into(), 4)].into(),
            ..Default::default()
        };
        let t = template_from_oob(&source, 22);
        assert_eq!(t.tank_class, class);
        assert_eq!(t.tank_battalions, 3);
        assert_eq!(t.artillery_battalions, 0);
        grant_script_template(&mut w, aoww_core::sim::land_rules(), CountryId(c), &source, 1).unwrap();
        assert_eq!(w.training_state.templates[c as usize].last().unwrap().tank_class, class);
        let mut basic = t.clone();
        basic.tank_class = TankClass::Medium;
        assert!(basic.change_xp_cost(&t, &w.st.defines) > 0);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_roles_training_waits_for_role_specific_models() {
    let Some((mut w, c, _, medium, _, id)) = fixture() else { return };
    let (td, equipment, name) = role_model(&mut w, c, TankClass::MediumTd);
    w.training_state.templates[c as usize][2].tank_class = TankClass::MediumTd;
    w.equipment.stockpiles[c as usize][3] = 0;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(c),
        CountryId(c),
        "medium_tank_chassis_1",
        "Class medium",
        500,
    )
    .unwrap();
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, td, false, true).unwrap();
    w.training_state.training[c as usize].push(Training { template_id: 2, days_left: 180, ..Default::default() });
    let st = w.st.clone();
    let mut spent = vec![0; w.st.n_countries];
    train_queued_divisions(&mut w, &st, &mut spent);
    assert_eq!(w.training_state.training[c as usize][0].equipment[3], 0);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(medium), 500);
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), &equipment, &name, 160).unwrap();
    let mut spent = vec![0; w.st.n_countries];
    train_queued_divisions(&mut w, &st, &mut spent);
    assert_eq!(w.training_state.training[c as usize][0].named_equipment.count(td), 160);
    w.training_state.training[c as usize][0].days_left = 0;
    let mut spent = vec![0; w.st.n_countries];
    train_queued_divisions(&mut w, &st, &mut spent);
    assert!(w.training_state.training[c as usize].is_empty());
    let deployed = w.divisions.iter().find(|d| d.owner == c && d.id > id && d.template_id == 2).unwrap();
    assert_eq!(w.equipment.named_inventory.divisions[&deployed.id].lots.count(td), 160);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_roles_current_save_roundtrip_preserves_exact_role() {
    let Some((mut w, c, _, _, _, _)) = fixture() else { return };
    let (spg, _, _) = role_model(&mut w, c, TankClass::MediumSpg);
    role_model(&mut w, c, TankClass::MediumTd);
    w.training_state.templates[c as usize][2].tank_class = TankClass::MediumSpg;
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, spg, true, true).unwrap();
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    let path = std::env::temp_dir().join(format!("aoww-role-current-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _, _, _) = fixture().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.training_state.templates[c as usize][2].tank_class, TankClass::MediumSpg);
    if let Some(file) = std::env::var_os("AOWW_TEST_ROLE_SAVE") {
        loaded.experience.army_experience[c as usize] = 50_000;
        loaded.research.researched[c as usize].fill(true);
        aoww_core::testkit::equipment::refresh_template_combat_of(&mut loaded, CountryId(c));
        aoww_core::sim::save_state::save_to(&loaded, std::path::Path::new(&file)).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn armor_roles_auto_exchange_matches_one_and_eight_threads() {
    let Some((mut one, c, _, _, _, id)) = fixture() else { return };
    let (mut eight, _, _, _, _, _) = fixture().unwrap();
    for (threads, w) in [(1, &mut one), (8, &mut eight)] {
        let (spg, equipment, name) = role_model(w, c, TankClass::MediumSpg);
        w.training_state.templates[c as usize][2].tank_class = TankClass::MediumSpg;
        aoww_core::testkit::equipment::refresh_template_combat_of(w, CountryId(c));
        aoww_core::sim::equipment_inventory::change_named_stock(w, CountryId(c), CountryId(c), &equipment, &name, 160).unwrap();
        aoww_core::sim::equipment_refit::set_equipment_policy_mode(w, CountryId(c), 2, 3, spg, true, true).unwrap();
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..20 {
                aoww_core::sim::world_day::step_day(w);
            }
        });
        assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(spg), 160);
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(w));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn armor_roles_locked_subunit_is_rejected() {
    let Some((mut w, c, _, _, _, _)) = fixture() else { return };
    w.research.researched[c as usize].fill(false);
    let mut t = w.training_state.templates[c as usize][2].clone();
    t.tank_class = TankClass::MediumSpg;
    assert_eq!(
        t.newly_locked_subunit(&w.training_state.templates[c as usize], Some(2), &w.st.tech, &w.research.researched[c as usize]),
        Some("medium_sp_artillery_brigade")
    );
    w.research.researched[c as usize].fill(true);
    assert_eq!(
        t.newly_locked_subunit(&w.training_state.templates[c as usize], Some(2), &w.st.tech, &w.research.researched[c as usize]),
        None
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn design_slot_rules_script_production_combat_and_save_roundtrip() {
    let Some((mut w, c, _, _, _, id)) = fixture() else { return };
    let before: std::collections::BTreeSet<_> = w.equipment.equipment_designs[c as usize].iter().map(|d| d.id).collect();
    let block = aoww_core::pdx::parse(r#"
        create_equipment_variant = { name = "Howitzer SPG" type = medium_tank_artillery_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_medium_howitzer turret_type_slot = tank_medium_two_man_tank_turret } }
        create_equipment_variant = { name = "Velocity TD" type = medium_tank_destroyer_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_high_velocity_cannon_2 turret_type_slot = tank_medium_two_man_tank_turret } }
    "#).0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&block, &Default::default()), c);
    let designs = &w.equipment.equipment_designs[c as usize];
    assert_eq!(designs.len(), before.len() + 2);
    let model = [("Howitzer SPG", "medium_tank_artillery_chassis_1"), ("Velocity TD", "medium_tank_destroyer_chassis_1")].map(
        |(name, equipment)| {
            let matches: Vec<_> = designs.iter().filter(|d| !before.contains(&d.id) && d.name == name).collect();
            assert_eq!(matches.len(), 1, "one new design named {name}");
            assert_eq!(matches[0].plan.equipment, equipment);
            assert!(matches[0].plan.complete);
            matches[0].id
        },
    )[0];
    w.training_state.templates[c as usize][2].tank_class = TankClass::MediumSpg;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(c),
        CountryId(c),
        "medium_tank_artillery_chassis_1",
        "Howitzer SPG",
        160,
    )
    .unwrap();
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), 2, 3, model, true, true).unwrap();
    upgrade_equipment(&mut w);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    assert!(w.equipment.named_inventory.divisions[&id].lots.count(model) > 0);
    let stats = w.training_state.templates[c as usize][2]
        .stats(&w.st.unit_data, |_| aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.combat_stats())
        .unwrap();
    assert!(stats.soft_attack > 140.0);
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), model, 3, 0.5, Some(12), true).unwrap();
    let path = std::env::temp_dir().join(format!("aoww-slot-rules-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _, _, _) = fixture().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    if let Some(file) = std::env::var_os("AOWW_TEST_SLOT_SAVE") {
        loaded.experience.army_experience[c as usize] = 50_000;
        loaded.research.researched[c as usize].fill(true);
        aoww_core::sim::save_state::save_to(&loaded, std::path::Path::new(&file)).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}
