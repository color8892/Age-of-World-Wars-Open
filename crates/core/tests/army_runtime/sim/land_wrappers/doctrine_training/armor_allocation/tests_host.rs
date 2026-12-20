#[cfg(test)]
mod tests {
    use crate::sim::Command;
    use crate::sim::CountryId;
    use crate::sim::DivisionKind;
    use crate::sim::DivisionTemplate;
    use crate::sim::FULL;
    use crate::sim::TankClass;
    use crate::sim::WarMode;
    use crate::sim::World;
    use crate::sim::equipment_inventory::EquipmentLots;
    use crate::sim::equipment_slot;
    use crate::sim::kit_from_basic;
    use aoww_core::sim::test_planners::train_queued_divisions;
    use aoww_core::sim::test_runtime::division_combat;
    use aoww_core::testkit::scenarios::reinforce_divisions;
    use aoww_core::testkit::steps::cancel_training_at;
    type Fixture = (World, u16, u8, Vec<(u32, String, String)>);
    fn fixture() -> Option<Fixture> {
        let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
        let c = data.tag("GER").unwrap();
        w.research.researched[c as usize].fill(true);
        w.experience.army_experience[c as usize] = 50_000;
        w.equipment.stockpiles[c as usize] = kit_from_basic([100_000, 100_000, 100_000, 0, 100_000]);
        w.pools.manpower[c as usize] = 10_000_000;
        w.training_state.recruit_manual[c as usize] = true;
        let mut models = Vec::new();
        for class in TankClass::ALL {
            let family = w.st.unit_data.get(class.unit()).unwrap().need.keys().find(|a| equipment_slot(a) == Some(3)).unwrap();
            let equipment = format!("{family}_1");
            let name = format!("Mixed {}", class.label());
            let gun = if matches!(class, TankClass::LightSpg | TankClass::MediumSpg | TankClass::HeavySpg) {
                "tank_close_support_gun"
            } else {
                "tank_small_cannon"
            };
            let text = format!(
                r#"create_equipment_variant = {{ name = "{name}" type = {equipment} allow_without_tech = yes modules = {{ main_armament_slot = {gun} }} }}"#
            );
            let block = crate::pdx::parse(&text).0;
            crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&block, &Default::default()), c);
            let model = w.equipment.equipment_designs[c as usize].last().unwrap();
            assert!(model.plan.complete);
            models.push((model.id, equipment, name));
        }
        let mut t = DivisionTemplate { name: "Mixed armor".into(), ..Default::default() };
        t.set_layout_cells(
            &[(0, 0, "light_armor"), (0, 1, "medium_armor"), (0, 2, "heavy_sp_artillery_brigade"), (0, 3, "medium_tank_destroyer_brigade")],
            &w.st.unit_data,
        )
        .unwrap();
        let index = w.training_state.templates[c as usize].len() as u8;
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: t }),
        );
        assert_eq!(w.training_state.templates[c as usize].len(), index as usize + 1);
        Some((w, c, index, models))
    }
    fn stock(w: &mut World, c: u16, model: &(u32, String, String), n: i64) {
        crate::sim::equipment_inventory::change_named_stock(w, CountryId(c), CountryId(c), &model.1, &model.2, n).unwrap();
    }
    fn train(w: &mut World) {
        let st = w.st.clone();
        let mut spare = vec![100_000; w.controller.len()];
        train_queued_divisions(w, &st, &mut spare);
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn mixed_armor_original_family_requirements_and_technology_are_independent() {
        let Some((mut w, c, i, _)) = fixture() else {
            return;
        };
        let t = &w.training_state.templates[c as usize][i as usize];
        assert!(t.mixed_armor() && t.layout_valid(&w.st.unit_data));
        assert_eq!(t.tank_battalions, 4);
        let needs = t.armor_needs(&w.st.unit_data, FULL);
        assert_eq!(needs.values().sum::<i64>(), 190);
        assert_eq!(needs["light_tank_chassis"], 60);
        assert_eq!(needs["medium_tank_chassis"], 50);
        assert_eq!(needs["heavy_tank_artillery_chassis"], 40);
        assert_eq!(needs["medium_tank_destroyer_chassis"], 40);
        assert_eq!(t.equipment_costs_from(&w.st.unit_data)[3], 190);
        let mut changed = t.clone();
        changed.set_layout_cells(&[(0, 4, "heavy_armor")], &w.st.unit_data).unwrap();
        w.research.researched[c as usize].fill(false);
        assert_eq!(
            changed.newly_locked_subunit(
                &w.training_state.templates[c as usize],
                Some(i as usize),
                &w.st.tech,
                &w.research.researched[c as usize]
            ),
            Some("heavy_armor")
        );
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn mixed_armor_training_waits_for_each_family_and_never_uses_anonymous_or_wrong_models() {
        let Some((mut w, c, i, m)) = fixture() else {
            return;
        };
        stock(&mut w, c, &m[0], 60);
        stock(&mut w, c, &m[2], 1000); // Wrong heavy tanks do not supply heavy SPG.
        w.equipment.stockpiles[c as usize][3] += 10_000; // No family identity.
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: i, count: 1 }),
        );
        w.training_state.training[c as usize].last_mut().unwrap().days_left = 1;
        train(&mut w);
        let q = &w.training_state.training[c as usize][0];
        assert_eq!(q.equipment[3], 60);
        assert_eq!(q.named_equipment.count(m[0].0), 60);
        assert_eq!(q.named_equipment.count(m[2].0), 0);
        train(&mut w);
        assert_eq!(w.training_state.training[c as usize][0].equipment[3], 60);
        for (model, n) in [(1, 50), (5, 40), (7, 40)] {
            stock(&mut w, c, &m[model], n);
        }
        train(&mut w);
        assert!(w.training_state.training[c as usize].is_empty());
        let d = w.divisions.iter().find(|d| d.owner == c && d.template_id == i).unwrap();
        let lots = &w.equipment.named_inventory.divisions[&d.id].lots;
        for (model, n) in [(0, 60), (1, 50), (5, 40), (7, 40)] {
            assert_eq!(lots.count(m[model].0), n);
        }
        assert_eq!(w.equipment.named_inventory.stock[c as usize].count(m[2].0), 1000);
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn mixed_armor_conversion_keeps_compatible_models_and_waits_for_shortages() {
        let Some((mut w, c, i, m)) = fixture() else {
            return;
        };
        let old = w.training_state.templates[c as usize][2].clone();
        let __cap = w.capital[c as usize].raw();
        let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
        let id = d.id;
        w.divisions.push(d);
        let mut lots = EquipmentLots::default();
        lots.0.insert(m[0].0, old.equipment_costs_from(&w.st.unit_data)[3]);
        crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
        let old_count = old.equipment_costs_from(&w.st.unit_data)[3];
        crate::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), i, &[id]).unwrap();
        let d = w.divisions.iter().find(|d| d.id == id).unwrap();
        let needs = w.training_state.templates[c as usize][i as usize].armor_needs(&w.st.unit_data, d.strength);
        let light_need = needs["light_tank_chassis"];
        assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(m[0].0), light_need);
        assert_eq!(w.equipment.named_inventory.stock[c as usize].count(m[0].0), old_count - light_need);
        assert!(w.equipment.equipment_deficits.contains_key(&id));
        for model in [1, 5, 7] {
            let family = w.st.equipment.archetype_of(&m[model].1).unwrap();
            let n = needs[family];
            stock(&mut w, c, &m[model], n);
        }
        for _ in 0..100 {
            crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
        }
        assert!(!w.equipment.equipment_deficits.contains_key(&id));
        for model in [0, 1, 5, 7] {
            let family = w.st.equipment.archetype_of(&m[model].1).unwrap();
            assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(m[model].0), needs[family]);
        }
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
        let old_garrison = w.occupation.garrison_template[c as usize];
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(crate::sim::ArmyCommand::SetGarrisonTemplate { owner: CountryId(c), template: i }),
        );
        assert_eq!(w.occupation.garrison_template[c as usize], old_garrison);
        assert!(crate::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(c), i, 3, m[0].0, true, true).is_err());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn mixed_armor_combat_uses_each_issued_family_instead_of_category_average() {
        let Some((mut w, c, i, m)) = fixture() else {
            return;
        };
        let __cap = w.capital[c as usize].raw();
        let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, i);
        let id = d.id;
        w.divisions.push(d);
        let mut lots = EquipmentLots::default();
        for (model, n) in [(0, 60), (1, 50), (5, 40), (7, 40)] {
            lots.0.insert(m[model].0, n);
        }
        crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
        aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, c);
        let needs = w.training_state.templates[c as usize][i as usize].armor_needs(&w.st.unit_data, FULL);
        let expected = w.training_state.templates[c as usize][i as usize]
            .stats_with_mods(
                &w.st.unit_data,
                |a| {
                    assert!(needs.contains_key(a));
                    let design = w.equipment.equipment_designs[c as usize]
                        .iter()
                        .find(|d| w.st.equipment.archetype_of(&d.plan.equipment) == Some(a))
                        .unwrap();
                    design.plan.combat_stats()
                },
                &aoww_core::sim::test_runtime::country_sub_unit_modifiers(&w, c),
            )
            .unwrap();
        let actual = division_combat(&w, &d).unwrap().profile;
        assert!((actual.soft_attack - expected.soft_attack).abs() < 0.001);
        assert!((actual.hard_attack - expected.hard_attack).abs() < 0.001);
        assert!((actual.armor - expected.armor).abs() < 0.001);
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn mixed_armor_capture_permissions_cancel_and_save_preserve_families() {
        let Some((mut w, c, i, m)) = fixture() else {
            return;
        };
        let other = (0..w.st.n_countries).find(|&n| n != c as usize).unwrap() as u16;
        // A foreign-owned design is captured, not domestic stock.
        let model_index = w.equipment.equipment_designs[c as usize].iter().position(|d| d.id == m[1].0).unwrap();
        let mut design = w.equipment.equipment_designs[c as usize].remove(model_index);
        // The other country has none of this country's design teams.
        design.design_team = None;
        design.mio_equipment_bonus.clear();
        w.equipment.equipment_designs[other as usize].push(design);
        assert!(!w.equipment.equipment_designs[c as usize].iter().any(|d| d.id == m[1].0));
        assert!(w.equipment.equipment_designs[other as usize].iter().any(|d| d.id == m[1].0));
        stock(&mut w, c, &m[0], 60);
        w.equipment.captured[c as usize][3] = 50;
        w.equipment.named_inventory.captured[c as usize].0.insert(m[1].0, 50);
        w.equipment.named_inventory.captured[c as usize].1.insert((m[1].0, other), 50);
        let pools_before = (w.equipment.stockpiles[c as usize][3], w.equipment.captured[c as usize][3]);
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: i, count: 1 }),
        );
        train(&mut w);
        assert_eq!(w.training_state.training[c as usize][0].named_equipment.count(m[1].0), 0);
        w.training_state.templates[c as usize][i as usize].foreign_equipment = true;
        train(&mut w);
        assert_eq!(w.training_state.training[c as usize][0].named_equipment.count(m[1].0), 50);
        assert_eq!(w.training_state.training[c as usize][0].named_equipment.1.get(&(m[1].0, other)), Some(&50));
        let path = crate::testkit::TempSave::new("mixed-armor");
        crate::sim::save_state::save_to(&w, &path).unwrap();
        let (mut loaded, _, _, _) = fixture().unwrap();
        crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
        cancel_training_at(&mut w, c as usize, 0);
        assert_eq!(w.equipment.named_inventory.stock[c as usize].count(m[0].0), 60);
        assert_eq!(w.equipment.named_inventory.captured[c as usize].count(m[1].0), 50);
        assert_eq!(w.equipment.named_inventory.stock[c as usize].count(m[1].0), 0);
        assert_eq!(w.equipment.named_inventory.captured[c as usize].1.get(&(m[1].0, other)), Some(&50));
        assert_eq!((w.equipment.stockpiles[c as usize][3], w.equipment.captured[c as usize][3]), pools_before);
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
    #[test]
    #[cfg_attr(
        any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
        ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
    )]
    fn mixed_armor_actual_daily_reinforcement_and_training_match_thread_counts() {
        let run = |threads| {
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                let (mut w, c, i, m) = fixture()?;
                for (model, n) in [(0, 600), (1, 500), (5, 400), (7, 400)] {
                    stock(&mut w, c, &m[model], n);
                }
                if let Some(file) = std::env::var_os("AOWW_TEST_MIXED_SAVE")
                    && threads == 1
                {
                    crate::sim::save_state::save_to(&w, std::path::Path::new(&file)).unwrap();
                }
                aoww_core::testkit::scenarios::apply(
                    &mut w,
                    &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: i, count: 1 }),
                );
                w.training_state.training[c as usize][0].days_left = 1;
                crate::sim::world_day::step_day(&mut w);
                let id = w.divisions.iter().find(|d| d.owner == c && d.template_id == i).unwrap().id;
                w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL / 2;
                crate::sim::equipment_inventory::reconcile_named_divisions(&mut w);
                for _ in 0..20 {
                    crate::sim::world_day::step_day(&mut w);
                }
                assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
                let lots = &w.equipment.named_inventory.divisions[&id].lots;
                assert!(lots.count(m[0].0) > 30 && lots.count(m[1].0) > 25);
                assert_eq!(lots.count(m[2].0), 0);
                Some(crate::sim::world_day::checksum(&w))
            })
        };
        assert_eq!(run(1), run(8));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn mixed_armor_partial_strength_conversion_and_reinforcement_charge_family_deltas() {
        let Some((mut w, c, i, m)) = fixture() else {
            return;
        };
        let __cap = w.capital[c as usize].raw();
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
        d.strength = 501;
        let id = d.id;
        w.divisions.push(d);
        let mut lots = EquipmentLots::default();
        lots.0.insert(m[0].0, 120);
        crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, 501, lots);
        for (model, n) in [(1, 25), (5, 20), (7, 20)] {
            stock(&mut w, c, &m[model], n);
        }
        crate::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), i, &[id]).unwrap();
        // Progressive refit: the division keeps its actual men (here a full load of
        // the new template) and compatible tanks up to that load; the surplus light models
        // return to stock and each other family takes what stock holds, leaving a gap.
        let assignment = &w.equipment.named_inventory.divisions[&id];
        for (model, n) in [(0, 60), (1, 25), (5, 20), (7, 20)] {
            assert_eq!(assignment.lots.count(m[model].0), n);
        }
        assert_eq!(w.equipment.named_inventory.stock[c as usize].count(m[0].0), 60, "surplus light models return");
        let d = w.divisions.iter().find(|d| d.id == id).unwrap();
        assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, d)[3], 25 + 20 + 20);
        stock(&mut w, c, &m[0], 1000);
        let st = w.st.clone();
        for _ in 0..30 {
            reinforce_divisions(&mut w, &st);
        }
        // Light stock cannot fill the medium/SPG/TD gap.
        let assigned = &w.equipment.named_inventory.divisions[&id].lots;
        for (model, n) in [(0, 60), (1, 25), (5, 20), (7, 20)] {
            assert_eq!(assigned.count(m[model].0), n, "family deltas only");
        }
        for (model, n) in [(1, 50), (5, 40), (7, 40)] {
            stock(&mut w, c, &m[model], n);
        }
        // A full-strength division fills its equipment gap through the daily deficit refill.
        for _ in 0..30 {
            reinforce_divisions(&mut w, &st);
            crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
        }
        let d = w.divisions.iter().find(|d| d.id == id).unwrap();
        assert_eq!(d.strength, FULL);
        let assigned = &w.equipment.named_inventory.divisions[&id].lots;
        for (model, n) in [(0, 60), (1, 50), (5, 40), (7, 40)] {
            assert_eq!(assigned.count(m[model].0), n);
        }
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
}
