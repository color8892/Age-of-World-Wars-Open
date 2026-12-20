use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::KINDS;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_families;
use aoww_core::sim::test_planners::train_queued_divisions;
use aoww_save::Bin;
use aoww_save::Saveable;
use aoww_sim_economy::equipment_types::TankClass;
use aoww_sim_land::division_template::equipment_slot;
use aoww_sim_land::division_template::template_combat;
use aoww_sim_land::division_template::template_from_oob_with_units;
fn fixture() -> Option<(World, u16)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    aoww_core::sim::test_runtime::refresh_technology_aggregates(&mut w, CountryId(c));
    w.experience.army_experience[c as usize] = 50_000;
    w.equipment.stockpiles[c as usize] = [100_000; crate::sim::KINDS];
    w.pools.manpower[c as usize] = 10_000_000;
    Some((w, c))
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn family_line_battalions_preserve_real_equipment_and_mobile_groups() {
    let Some((w, _)) = fixture() else { return };
    let units = &w.st.unit_data;
    for &name in &DivisionTemplate::LINE_NAMES[23..32] {
        let mut t = DivisionTemplate { name: name.into(), ..Default::default() };
        t.set_layout_cells(&[(0, 0, name)], units).unwrap();
        assert_eq!(t.sub_units().iter().filter(|(_, n)| *n > 0).collect::<Vec<_>>(), vec![&(name, 1)]);
        let unit = units.get(name).unwrap();
        assert_eq!(t.manpower_cost_from(units), (unit.manpower as i64).max(1000));
        assert_eq!(t.training_days(units), unit.training_time as u16);
        let mut expected = [0; KINDS];
        for (equipment, &n) in &unit.need {
            expected[equipment_slot(equipment).unwrap()] += n as i64;
        }
        assert_eq!(t.equipment_costs_from(units), expected, "{name}");
        if unit.group == "mobile" || unit.group == "mobile_combat_support" {
            assert_eq!(t.kind, DivisionKind::Motorized);
        }
    }
    let mut t = DivisionTemplate::default();
    t.set_layout_cells(
        &[
            (0, 0, "infantry"),
            (0, 1, "anti_tank_brigade"),
            (0, 2, "anti_air_brigade"),
            (0, 3, "rocket_artillery_brigade"),
            (1, 0, "mechanized"),
        ],
        units,
    )
    .unwrap();
    assert_eq!(t.equipment_costs_from(units), equipment_families::kit_from_first_nine([200, 0, 0, 0, 0, 36, 36, 24, 40]));
    let before = t.line_layout.clone();
    assert!(t.set_layout_cells(&[(0, 4, "mechanized")], units).is_err());
    assert_eq!(t.line_layout, before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn extended_line_battalions_use_native_units_and_equipment() {
    let Some((w, _)) = fixture() else { return };
    let units = &w.st.unit_data;
    for (code, &name) in DivisionTemplate::LINE_NAMES.iter().enumerate().take(45).skip(33) {
        let mut t = DivisionTemplate { name: name.into(), ..Default::default() };
        t.set_layout_cells(&[(0, 0, name)], units).unwrap();
        assert_eq!(t.line_layout[0], code as u8);
        assert_eq!(t.sub_units().iter().filter(|(_, n)| *n > 0).collect::<Vec<_>>(), vec![&(name, 1)]);
        let unit = units.get(name).unwrap();
        let mut expected = [0; KINDS];
        for (equipment, &amount) in &unit.need {
            expected[equipment_slot(equipment).expect("mapped native equipment family")] += amount as i64;
        }
        assert_eq!(t.equipment_costs_from(units), expected, "{name}");
        assert_eq!(t.manpower_cost_from(units), (unit.manpower as i64).max(1000), "{name}");
        assert_eq!(t.training_days(units), unit.training_time as u16, "{name}");
        assert_eq!(t.kind, if name == "amphibious_mechanized" { DivisionKind::Motorized } else { DivisionKind::Armor });
        let combat = template_combat(&t, &Default::default(), units, |a| w.st.equipment.best(a, 1936)).unwrap();
        assert!((combat.profile.supply - unit.supply_consumption).abs() < 1e-5, "{name}");
        assert!((combat.profile.width - unit.combat_width).abs() < 1e-5, "{name}");
        assert!(t.layout_valid(units) && t.unit_requirements_error(units).is_none(), "{name}");
    }
    let mut mech = DivisionTemplate::default();
    mech.set_layout_cells(&[(0, 0, "amphibious_mechanized")], units).unwrap();
    assert_eq!(mech.equipment_costs_from(units), equipment_families::kit_from_first_nine([100, 0, 0, 0, 0, 0, 0, 0, 50]));
    assert!(units.get("amphibious_mechanized").unwrap().special_forces);
    let mut modern = DivisionTemplate::default();
    modern.set_layout_cells(&[(0, 0, "modern_armor")], units).unwrap();
    assert_eq!(modern.equipment_costs_from(units), equipment_families::kit_from_first_nine([0, 0, 0, 50, 0, 0, 0, 0, 0]));
    assert!(modern.mixed_armor(), "new tank families require a named matching chassis");
    assert_eq!(units.get("modern_armor").unwrap().terrain_movement.get("forest"), Some(&-0.4));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn extended_line_battalions_preserve_oob_positions_and_save_identity() {
    let Some((w, _)) = fixture() else { return };
    let oob = crate::history_oob::OobTemplate {
        name: "Extended armor OOB".into(),
        battalions: [("modern_armor".into(), 1), ("modern_sp_anti_air_brigade".into(), 1)].into(),
        cells: vec![(0, 0, "modern_armor".into()), (0, 1, "modern_sp_anti_air_brigade".into())],
        ..Default::default()
    };
    let mut t = template_from_oob_with_units(&oob, 77, &w.st.unit_data);
    assert_eq!(&t.line_layout[..2], &[34, 42]);
    assert_eq!(t.equipment_costs_from(&w.st.unit_data)[3], 90);
    let mut bin = Bin::writer();
    bin.header(&mut Default::default());
    t.state(&mut bin);
    let mut reader = Bin::reader(bin.written().unwrap());
    reader.header(&mut Default::default());
    let mut loaded = DivisionTemplate::default();
    loaded.state(&mut reader);
    reader.done().unwrap();
    assert_eq!(loaded, t);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn family_line_battalions_require_technology_and_train_with_their_own_stock() {
    let Some((mut w, owner)) = fixture() else { return };
    let c = owner as usize;
    let mut t = DivisionTemplate { name: "Mechanized family test".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "mechanized"), (0, 1, "mot_anti_tank_brigade")], &w.st.unit_data).unwrap();
    let needs = t.equipment_costs_from(&w.st.unit_data);
    w.research.researched[c].fill(false);
    assert_eq!(t.newly_locked_subunit(&[], None, &w.st.tech, &w.research.researched[c]), Some("mechanized"));
    let count = w.training_state.templates[c].len();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t.clone() }),
    );
    assert_eq!(w.training_state.templates[c].len(), count);
    w.research.researched[c].fill(true);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t }),
    );
    assert_eq!(w.training_state.templates[c].len(), count + 1);
    w.equipment.stockpiles[c] = needs;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(owner), template: count as u8, count: 1 }),
    );
    let st = w.st.clone();
    let mut spare = vec![100_000; w.controller.len()];
    w.training_state.training[c].last_mut().unwrap().days_left = 1;
    train_queued_divisions(&mut w, &st, &mut spare);
    assert!(w.divisions.iter().any(|d| d.owner == owner && d.template_id == count as u8 && d.kind == DivisionKind::Motorized));
    assert_eq!(w.equipment.stockpiles[c], [0; KINDS], "the new battalions consume their actual equipment, including trucks");
    if let Some(dir) = std::env::var_os("AOWW_FAMILY_LINE_FIXTURE") {
        crate::sim::save_state::save_to(&w, &std::path::PathBuf::from(dir).join("ready.aoww")).unwrap();
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_layout_positions_preserve_aggregate_equipment_and_battle_profile() {
    let Some((w, _)) = fixture() else { return };
    let mut t = DivisionTemplate::standard_infantry();
    let original = t.clone();
    t.materialize_layout(&w.st.unit_data).unwrap();
    assert!(t.layout_valid(&w.st.unit_data));
    assert_eq!(t.line_layout.len(), 25);
    assert_eq!(t.equipment_costs_from(&w.st.unit_data), original.equipment_costs_from(&w.st.unit_data));
    assert_eq!(t.manpower_cost_from(&w.st.unit_data), original.manpower_cost_from(&w.st.unit_data));
    assert_eq!(
        t.stats(&w.st.unit_data, |a| w.st.equipment.best(a, 1936)),
        original.stats(&w.st.unit_data, |a| w.st.equipment.best(a, 1936))
    );
    assert_eq!(t.training_days(&w.st.unit_data), original.training_days(&w.st.unit_data));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_layout_mixes_supported_units_and_rejects_invalid_edits_atomically() {
    let Some((w, _)) = fixture() else { return };
    let mut t = DivisionTemplate::default();
    t.set_layout_cells(
        &[(0, 0, "infantry"), (0, 1, "artillery_brigade"), (1, 0, "motorized"), (1, 1, "cavalry"), (2, 0, "medium_armor")],
        &w.st.unit_data,
    )
    .unwrap();
    assert_eq!(
        (t.infantry_battalions, t.artillery_battalions, t.motorized_battalions, t.cavalry_battalions, t.tank_battalions),
        (1, 1, 1, 1, 1)
    );
    assert_eq!(t.tank_class, TankClass::Medium);
    let before = t.line_layout.clone();
    for edits in
        [vec![(5, 0, "infantry")], vec![(0, 0, "infantry"), (0, 0, "empty")], vec![(0, 2, "medium_armor")], vec![(0, 1, "engineer")]]
    {
        assert!(t.set_layout_cells(&edits, &w.st.unit_data).is_err());
        assert_eq!(t.line_layout, before);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_layout_xp_charges_changed_cells_and_new_columns_without_double_counting() {
    let Some((w, _)) = fixture() else { return };
    let mut t = DivisionTemplate::default();
    t.set_layout_cells(&[(0, 0, "infantry")], &w.st.unit_data).unwrap();
    let mut next = t.clone();
    next.set_layout_cells(&[(0, 1, "infantry")], &w.st.unit_data).unwrap();
    assert_eq!(t.change_xp_cost(&next, &w.st.defines), 5);
    next.set_layout_cells(&[(1, 0, "infantry")], &w.st.unit_data).unwrap();
    assert_eq!(t.change_xp_cost(&next, &w.st.defines), 30);
    let mut moved = t.clone();
    moved.set_layout_cells(&[(0, 0, "empty"), (1, 0, "infantry")], &w.st.unit_data).unwrap();
    assert_eq!(t.change_xp_cost(&moved, &w.st.defines), 30);
    next.engineer = true;
    assert_eq!(t.change_xp_cost(&next, &w.st.defines), 40);
    assert_eq!(t.change_xp_cost(&t, &w.st.defines), 0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_layout_command_rejections_and_training_use_derived_counts() {
    let Some((mut w, c)) = fixture() else { return };
    if let Some(file) = std::env::var_os("AOWW_TEST_LAYOUT_SAVE") {
        crate::sim::save_state::save_to(&w, std::path::Path::new(&file)).unwrap();
    }
    let mut t = DivisionTemplate { name: "Grid test".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "infantry"), (0, 1, "artillery_brigade"), (1, 0, "light_armor")], &w.st.unit_data).unwrap();
    let index = w.training_state.templates[c as usize].len() as u8;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: t }),
    );
    assert_eq!(w.training_state.templates[c as usize].len(), index as usize + 1);
    let mut changed = w.training_state.templates[c as usize][index as usize].clone();
    changed.set_layout_cells(&[(0, 2, "infantry")], &w.st.unit_data).unwrap();
    w.experience.army_experience[c as usize] = 0;
    let before = crate::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index, template: changed.clone() }),
    );
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    w.experience.army_experience[c as usize] = 50_000;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index, template: changed }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: index, count: 1 }),
    );
    // The light-armour battalion deploys only with a real fitting tank model in stock.
    let block = crate::pdx::parse(r#"create_equipment_variant = { name = "Layout light" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }"#).0;
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&block, &Default::default()), c);
    let tanks = w.training_state.templates[c as usize][index as usize].equipment_costs_from(&w.st.unit_data)[3];
    crate::sim::equipment_inventory::change_named_stock(&mut w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Layout light", tanks)
        .unwrap();
    let days = w.training_state.templates[c as usize][index as usize].training_days(&w.st.unit_data);
    let st = w.st.clone();
    let mut spare = vec![100_000; w.controller.len()];
    for _ in 0..=days {
        train_queued_divisions(&mut w, &st, &mut spare);
    }
    let d = w.divisions.iter().find(|d| d.owner == c && d.template_id == index).unwrap();
    assert_eq!(d.kind, DivisionKind::Armor);
    assert_eq!(w.training_state.templates[c as usize][index as usize].infantry_battalions, 2);
    let path = crate::testkit::TempSave::new("layout");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = fixture().unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_layout_grid_training_is_deterministic_across_thread_counts() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let (mut w, c) = fixture()?;
            let mut t = DivisionTemplate { name: "Thread grid".into(), ..Default::default() };
            t.set_layout_cells(&[(0, 0, "infantry"), (0, 1, "artillery_brigade")], &w.st.unit_data).unwrap();
            let index = w.training_state.templates[c as usize].len() as u8;
            aoww_core::testkit::scenarios::apply(
                &mut w,
                &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: t }),
            );
            aoww_core::testkit::scenarios::apply(
                &mut w,
                &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: index, count: 1 }),
            );
            w.training_state.training[c as usize].last_mut().unwrap().days_left = 1;
            crate::sim::world_day::step_day(&mut w);
            assert!(w.divisions.iter().any(|d| d.owner == c && d.template_id == index));
            Some(crate::sim::world_day::checksum(&w))
        })
    };
    assert_eq!(run(1), run(8));
}
