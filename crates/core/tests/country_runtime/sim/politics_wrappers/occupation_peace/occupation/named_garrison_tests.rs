#[cfg(test)]
#[allow(clippy::module_inception)]
mod named_garrison_tests {
    use crate::sim::DivisionTemplate;
    use crate::sim::EquipmentType;
    use crate::sim::KINDS;
    use crate::sim::equipment_designs;
    use crate::sim::equipment_inventory;
    use crate::sim::res;
    use aoww_core::testkit::scenarios::refresh_garrisons;
    use aoww_save::Bin;
    use aoww_save::Header;
    use aoww_save::Saveable;
    use std::sync::Arc;
    #[test]
    fn actual_named_garrison_assignment_losses_release_and_save_preserve_physical_source() {
        let (mut w, scope, _, _) = aoww_core::testkit::hq::fixture();
        let _ = scope;
        let c = 0usize;
        let state = (0..w.st.states.len())
            .find(|&s| w.state_owner[s] != 0 && !crate::sim::world_map_state::state_has_core(&w, aoww_types::CountryId(0), s))
            .unwrap();
        let province = w.st.states[state].capital;
        w.controller[province as usize] = aoww_types::CountryId(0);
        w.occupation.state_resistance_target[state] = 4000;
        let template = w.occupation.garrison_template[c];
        let mut units = Arc::make_mut(&mut w.st).unit_data.as_ref().clone();
        #[expect(clippy::iter_over_hash_type, reason = "sets the same value on matching units")]
        for unit in units.sub_units.values_mut() {
            if unit.name == "infantry" || unit.name == "cavalry" {
                unit.suppression = 2.0;
            }
        }
        Arc::make_mut(&mut w.st).unit_data = Arc::new(units);
        w.training_state.templates[c][template as usize] = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
        let defaults = crate::equipment::DesignPlan::default();
        let plan = crate::equipment::DesignPlan { equipment: "infantry_equipment".into(), complete: true, ..defaults };
        let st = Arc::make_mut(&mut w.st);
        let equipment = Arc::make_mut(&mut st.equipment);
        equipment.archetypes.insert("infantry_equipment".into(), [0; res::N]);
        w.equipment.equipment_designs[c].push(equipment_designs::EquipmentDesign {
            id: 900,
            kind: Some(EquipmentType::InfantryWeapons),
            plan,
            ..Default::default()
        });
        // The garrison deliberately only has this model to draw.
        w.equipment.stockpiles[c] = [0; KINDS];
        w.equipment.stockpiles[c][0] = 100000;
        w.equipment.named_inventory.stock[c].0.insert(900, 100000);
        w.equipment.named_inventory.stock[c].1.insert((900, 1), 100000);
        aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, c as u16);
        refresh_garrisons(&mut w);
        let assigned = w.equipment.named_inventory.garrisons[c].count(900);
        assert!(assigned > 0, "actual garrison template #{template} draws named equipment");
        assert_eq!(w.equipment.named_inventory.garrisons[c].1[&(900, 1)], assigned);
        assert_eq!(assigned + w.equipment.named_inventory.stock[c].count(900), 100000);
        let mut encoded = Bin::writer();
        encoded.header(&mut Header::default());
        w.equipment.named_inventory.state(&mut encoded);
        let bytes = encoded.written().unwrap();
        let mut restored = equipment_inventory::NamedInventory::new(w.st.n_countries);
        let mut read = Bin::reader(bytes);
        read.header(&mut Header::default());
        restored.state(&mut read);
        read.done().unwrap();
        assert_eq!(restored.garrisons, w.equipment.named_inventory.garrisons);
        w.day = 30;
        w.occupation.state_resistance[state] = 8000;
        let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        defines.garrison_manpower_lost_by_attack = 0.0;
        defines.garrison_equipment_lost_by_attack = 0.1;
        refresh_garrisons(&mut w);
        let remaining = w.equipment.named_inventory.stock[c].count(900) + w.equipment.named_inventory.garrisons[c].count(900);
        assert!(remaining < 100000, "monthly physical casualty removes a named piece rather than only aggregate stock");
        let settled = crate::sim::world_day::checksum(&w);
        refresh_garrisons(&mut w);
        assert_eq!(crate::sim::world_day::checksum(&w), settled, "same day refresh cannot repeat actual casualties");
        // No occupied state means real garrison resources are refunded once.
        w.controller[province as usize] = aoww_types::CountryId(w.state_owner[state].raw());
        refresh_garrisons(&mut w);
        assert!(w.equipment.named_inventory.garrisons[c].0.is_empty());
        assert_eq!(w.equipment.named_inventory.stock[c].count(900), remaining);
        assert_eq!(w.equipment.named_inventory.stock[c].1[&(900, 1)], remaining);
        let before = crate::sim::world_day::checksum(&w);
        refresh_garrisons(&mut w);
        assert_eq!(crate::sim::world_day::checksum(&w), before);
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
}

#[cfg(test)]
mod engine_rule_tests {
    use crate::sim::WarMode;
    use crate::sim::World;
    use std::sync::Arc;
    fn hold(w: &mut World, state: usize, country: u16) {
        for &p in &w.st.states[state].provinces.clone() {
            w.controller[p as usize] = aoww_types::CountryId(country);
        }
    }
    #[test]
    fn occupier_changes_keep_part_of_compliance_and_lost_states_are_remembered() {
        let data = crate::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
        let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
        w.alive.fill(true);
        let keep = 1.0 + w.st.defines.compliance_factor_on_controller_change;
        let decay = (w.st.defines.compliance_decay_lost_states * 100.0).round() as u16;
        hold(&mut w, 0, 1);
        crate::sim::occupation::tick_occupation(&mut w);
        assert_eq!(w.occupation.state_compliance_owner[0], 1);
        w.occupation.state_compliance[0] = 6000;
        hold(&mut w, 0, 2);
        crate::sim::occupation::tick_occupation(&mut w);
        assert_eq!(w.occupation.state_compliance[0], (6000.0 * keep).round() as u16);
        assert_eq!(w.occupation.compliance_memory, vec![(0, 1, 6000)]);
        hold(&mut w, 0, 1);
        crate::sim::occupation::tick_occupation(&mut w);
        assert_eq!(w.occupation.state_compliance[0], 6000 - decay, "the former occupier recovers its decayed memory");
        assert!(w.occupation.compliance_memory.iter().all(|r| r.1 != 1));
        // The legal owner taking it back starts from zero and remembers nothing for itself.
        hold(&mut w, 0, 0);
        crate::sim::occupation::tick_occupation(&mut w);
        assert_eq!(w.occupation.state_compliance[0], 10_000, "a core holder is fully compliant");
        assert!(w.occupation.compliance_memory.iter().all(|r| r.1 != 0));
    }
}

#[cfg(test)]
mod static_vp_cache_tests {
    use crate::sim::WarMode;
    use aoww_core::sim::test_runtime::state_static_vp_cache;
    use aoww_core::testkit::cache_mode::with_caches;
    use aoww_core::testkit::cache_mode::without_caches;

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn state_static_vp_cache_matches_a_fresh_table() {
        let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
        let fresh = without_caches(|| state_static_vp_cache(&w.st));
        for _ in 0..2 {
            assert_eq!(with_caches(|| state_static_vp_cache(&w.st)).vp, fresh.vp);
        }
        assert!(fresh.vp.iter().any(|&v| v > 0), "the fixture has victory points to compare");
    }
}
