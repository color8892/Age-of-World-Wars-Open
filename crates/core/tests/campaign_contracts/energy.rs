#[cfg(test)]
mod tests {
    use aoww_core::sim::CountryId;
    use aoww_core::sim::Trade;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::res;
    use aoww_core::testkit::scenarios::energy_demand;
    use aoww_core::testkit::scenarios::energy_inputs_checked;
    use aoww_core::testkit::scenarios::energy_report;
    use aoww_core::testkit::scenarios::state_energy_consumption_modifier;

    #[test]
    fn unknown_energy_reports_identify_context_without_fabricating_a_modifier() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        w.state_grid.state_dynamic_mods[0].insert("missing_energy_definition".into());
        w.buildings.state_civ[0] = 1;
        let owner = aoww_core::sim::world_map_state::state_holder(&w, 0) as usize;
        let error = aoww_core::sim::energy::energy_report_checked(&w, owner).unwrap_err();
        assert!(error.contains("missing_energy_definition"));
        assert!(error.contains("state="));
        let before = aoww_core::sim::world_day::checksum(&w);
        let before_day = w.day;
        assert!(aoww_core::sim::world_day::try_step_day(&mut w).unwrap_err().contains("missing_energy_definition"));
        assert_eq!(
            (w.day, aoww_core::sim::world_day::checksum(&w)),
            (before_day, before),
            "unresolved initial demand must reject before mutating the day"
        );
        let other = (owner + 1) % w.st.n_countries;
        w.countries.energy_priorities[owner] = Some([0, 1, 2]);
        w.countries.energy_priorities[other] = Some([0, 1, 2]);
        assert!(
            aoww_core::sim::energy::energy_report_checked(&w, other).is_ok(),
            "another country's unresolved demand must not crash this country's checked report"
        );
        w.buildings.state_civ[0] = 0;
        w.buildings.state_mil[0] = 0;
        w.buildings.state_dock[0] = 0;
        assert!(
            aoww_core::sim::energy::energy_report_checked(&w, owner).is_ok(),
            "no factories means the unresolved modifier has no energy consumer"
        );
    }

    #[test]
    fn export_trade_factories_scale_energy_cost_without_duplicate_physical_consumption() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        let (before, need) = energy_demand(&w, 0, 10);
        w.commerce.trade.trades[1].push(Trade { seller: 0, res: res::STEEL as u8, factories: 4, manual: true, sea: false });
        let (after, extra) = energy_demand(&w, 0, 10);
        assert!((after - before - w.st.defines.energy_scaling_cost * w.st.defines.energy_trade_export_scale * 4.0).abs() < 1e-6);
        assert!((extra / need - after / before).abs() < 1e-6, "the demand's physical count is unchanged");
        assert_eq!(energy_demand(&w, 1, 10).0, before, "paying import factories adds no export scaling to the buyer");
    }

    #[test]
    fn energy_report_follows_the_defines_and_changes_nothing() {
        let (mut w, _data) = aoww_core::testkit::world(WarMode::None);
        let before = aoww_core::sim::world_day::checksum(&w);
        let r = energy_report(&w, 0);
        let d = &w.st.defines;
        assert!(r.production >= d.base_country_energy);
        assert!(r.cost_per_factory <= d.energy_cost_cap);
        assert!((0.0..=1.0).contains(&r.coverage));
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "a readout must not touch the world");
        // More factories cost more each, never past the cap.
        w.buildings.offsite_buildings[0][1] += 100;
        let more = energy_report(&w, 0);
        assert!(more.cost_per_factory > r.cost_per_factory);
        assert!(more.demand > r.demand);
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn real_data_energy_defines_and_coal_are_read() {
        let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
            return;
        };
        let d = &w.st.defines;
        assert_eq!((d.energy_per_coal, d.base_country_energy, d.base_energy_cost), (9.0, 10.0, 0.25));
        assert_eq!((d.energy_scaling_cost, d.energy_cost_cap), (0.0225, 6.6));
        let total: i64 = w.st.states.iter().map(|s| s.coal as i64).sum();
        assert!(total > 0, "state histories carry coal");
        let r = energy_report(&w, data.tag("GER").unwrap() as usize);
        assert!(r.coal > 0.0 && r.factories > 0, "{r:?}");
    }

    /// Loaded endpoints feed the same interpolation used by military IC and civilian CP.
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn real_data_factory_speeds_are_read_for_energy_interpolation() {
        let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
            return;
        };
        let d = &w.st.defines;
        assert_eq!(d.factory_speed, [4.0, 3.5, 2.0]);
        assert_eq!(d.powered_factory_speed, [5.0, 4.5, 2.5]);
        assert_eq!(d.factory_speeds_at_energy(0.5), [4.5, 4.0, 2.25]);
        assert_eq!((d.mil_ic_per_factory_day(), d.powered_factory_speed[0] as f64), (450, 5.0));
        assert_eq!(aoww_core::sim::EQUIPMENT_PER_FACTORY_DAY, d.mil_ic_per_factory_day(), "the GUI's constant agrees");
    }

    /// A state dynamic modifier without energy or intelligence keys (applied
    /// to Japanese Korea in an ordinary dynamic start) is a known zero, not an
    /// unresolved input that stops the day.
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn real_data_non_energy_state_dynamic_modifier_keeps_the_day_running() {
        let Some((mut w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
            return;
        };
        let id = "KOR_resistance_against_colonial_rule_dm";
        assert!(w.st.intel_data.visibility.dynamic_modifiers.contains_key(id), "every dynamic modifier is loaded");
        let state = (0..w.st.states.len()).find(|&s| w.buildings.state_civ[s] + w.buildings.state_mil[s] > 0).unwrap();
        let owner = aoww_core::sim::world_map_state::state_holder(&w, state);
        let before = state_energy_consumption_modifier(&w, CountryId(owner), state);
        w.state_grid.state_dynamic_mods[state].insert(id.into());
        assert_eq!(state_energy_consumption_modifier(&w, CountryId(owner), state), before);
        energy_inputs_checked(&w).unwrap();
        aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    }
}

#[cfg(test)]
mod civilian_mixed_energy_tests {
    use aoww_core::sim::WarMode;
    use aoww_core::testkit::scenarios::civilian_construction_coverage;
    #[test]
    fn handed_over_civilian_factories_keep_their_subjects_coverage() {
        let (w, _) = aoww_core::testkit::world(WarMode::None);
        // 10 own factories at full power, 5 from a subject without power.
        let mixed = civilian_construction_coverage(&w, 1.0, 15, &[(1, 5)], |_| 0.0);
        assert!((mixed - 10.0 / 15.0).abs() < 1e-6);
        assert_eq!(civilian_construction_coverage(&w, 0.4, 15, &[], |_| 0.0), 0.4);
        assert_eq!(civilian_construction_coverage(&w, 0.4, 0, &[(1, 5)], |_| 1.0), 0.4);
        // More handed over than counted is capped at the total.
        assert!((civilian_construction_coverage(&w, 0.0, 4, &[(1, 8)], |_| 1.0) - 1.0).abs() < 1e-6);
    }
}
