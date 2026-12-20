//! Focused energy output tests: synthetic accounting plus installed-data endpoints and trade.
use aoww_core::country_ai::BuildingKind;
use aoww_core::country_ai::Project;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::ProductionLine;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::equipment_designs::line_resource_cost;
use aoww_core::sim::res;
#[cfg(test)]
use aoww_core::testkit::scenarios::construction_budget;
use aoww_core::testkit::scenarios::energy_class_weights_checked;
use aoww_core::testkit::scenarios::energy_demands_checked;
use aoww_core::testkit::scenarios::energy_factories;
#[cfg(test)]
use aoww_core::testkit::scenarios::energy_report;
use aoww_core::testkit::scenarios::energy_reports;
use aoww_core::testkit::scenarios::energy_reports_checked;
use aoww_core::testkit::scenarios::factory_handovers;
use aoww_core::testkit::scenarios::resource_need;
use aoww_core::testkit::scenarios::trade;
#[cfg(test)]
use aoww_core::testkit::steps::country_ai;
use aoww_sim_economy::energy::energy_coverage;
use aoww_sim_economy::lend_lease_experience::note_lend_lease_origins;

fn producer() -> World {
    let (mut w, _) = aoww_core::testkit::production_world(WarMode::None);
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.state_dock.fill(0);
    w.resources.state_resources.fill([0; res::N]);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0] = [10, 10, 0];
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.equipment.stockpiles.fill([0; KINDS]);
    w.countries.country_mods.fill(Default::default());
    w.research.tech_factory_output.fill(0.0);
    w.research.tech_civ_speed.fill(0.0);
    w.countries.line_costs[0][EquipmentType::InfantryWeapons as usize][res::STEEL] = 1;
    let st = std::sync::Arc::get_mut(&mut w.st).expect("unique synthetic static");
    let d = std::sync::Arc::make_mut(&mut st.defines);
    d.base_country_energy = 0.0;
    d.base_energy_cost = 1.0;
    d.energy_scaling_cost = 0.0;
    d.energy_per_coal = 1.0;
    w.production.production_lines[0].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 5,
        efficiency: 800,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    });
    assert!(
        aoww_core::sim::equipment_designs::production_line_technology_ready(
            &w,
            aoww_types::CountryId(0),
            &w.production.production_lines[0][0]
        ),
        "energy accounting needs an actual unlocked model"
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::line_profile(&w, 0, &w.production.production_lines[0][0]).0,
        EquipmentType::InfantryWeapons.ic_cost()
    );
    w
}

fn accounted_ic(w: &World, c: usize) -> i64 {
    w.equipment.stockpiles[c][0] * EquipmentType::InfantryWeapons.ic_cost()
        + w.production.production_lines[c].iter().map(|l| l.progress).sum::<i64>()
}

fn state_energy_modifier(w: &mut World, state: usize, text: &str) {
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    w.state_grid.state_dynamic_mods[state].insert("round3_energy".into());
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("round3_energy".into(), script);
}

#[test]
fn batch_energy_unknown_state_inputs_reject_with_country_and_state_context() {
    for priorities in [None, Some([0, 1, 2])] {
        let mut w = producer();
        let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
        w.buildings.state_mil[state] = 1;
        w.countries.energy_priorities[0] = priorities;
        state_energy_modifier(&mut w, state, "enable = { unsupported_energy_gate = yes } local_factory_energy_consumption = -0.5");
        let before = aoww_core::testkit::world_bytes(&w);
        let error = energy_reports_checked(&w).unwrap_err();
        assert!(error.contains(&format!("country={}", w.st.tags[0])), "{error}");
        assert!(error.contains(&format!("state={}", w.st.states[state].id)), "{error}");
        assert!(error.contains("round3_energy"), "{error}");
        assert_eq!(energy_demands_checked(&w, &energy_factories(&w)).unwrap_err(), error);
        assert!(aoww_core::sim::energy::energy_report_checked(&w, 1).is_ok(), "checked country query excludes unrelated consumers");
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        w.buildings.state_mil[state] = 0;
        assert!(energy_reports_checked(&w).is_ok(), "no physical consumer means no energy condition to resolve");
    }
}

#[test]
fn try_production_unknown_energy_preserves_inventory_origins_and_retry_output() {
    let mut w = producer();
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_mil[state] = 1;
    // Reconciliation would dilute the donor's share before the old energy panic.
    w.equipment.stockpiles[0][0] = 10;
    note_lend_lease_origins(&mut w, CountryId(1), CountryId(0), &[(EquipmentType::InfantryWeapons as u8, 10)]);
    w.equipment.stockpiles[0][0] += 5;
    let origins = w.commerce.lend_lease.lend_lease_origins.clone();
    state_energy_modifier(&mut w, state, "enable = { always = yes } local_factory_energy_consumption = missing_energy_value");
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    for _ in 0..2 {
        assert!(aoww_core::testkit::scenarios::try_production(&mut w).unwrap_err().contains("round3_energy"));
        assert_eq!(w.commerce.lend_lease.lend_lease_origins, origins);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    // Reaching a known false enable resolves this modifier to zero; retry should
    // produce the same books as a world where the modifier was never applied.
    state_energy_modifier(&mut w, state, "enable = { always = no } local_factory_energy_consumption = missing_energy_value");
    let mut expected = w.clone();
    expected.state_grid.state_dynamic_mods[state].remove("round3_energy");
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    aoww_core::testkit::scenarios::try_production(&mut expected).unwrap();
    w.state_grid.state_dynamic_mods[state].remove("round3_energy");
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&expected));
    assert!(accounted_ic(&w, 0) > 15 * EquipmentType::InfantryWeapons.ic_cost());
    assert_ne!(w.commerce.lend_lease.lend_lease_origins, origins, "successful production now reconciles the diluted pool");
}

#[test]
fn checked_state_energy_reduction_reaches_military_output_and_priority_once() {
    for (priorities, coal, coverage, expected_ic) in
        [(None, 1, [0.5, 0.5, 0.5], 704), (None, 2, [1.0, 1.0, 1.0], 864), (Some([1, 0, 2]), 1, [0.0, 1.0, 1.0], 864)]
    {
        let mut w = producer();
        w.buildings.offsite_buildings.fill([0; 3]);
        let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
        w.buildings.state_civ[state] = 2;
        w.buildings.state_mil[state] = 2;
        w.state_grid.state_eff[state] = FULL;
        aoww_core::testkit::diplomacy::set_state_core(&mut w, state, CountryId(0), true);
        w.production.production_lines[0][0].factories = 2;
        w.countries.country_mods[0].factory_output = 0.10;
        w.countries.country_mods[0].factory_powered_output = 0.10;
        w.countries.energy_priorities[0] = priorities;
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        state_energy_modifier(&mut w, state, "enable = { always = yes } local_factory_energy_consumption = -0.5");
        let reports = energy_reports_checked(&w).unwrap();
        assert_eq!(reports[0].demand, 2.0, "four physical factories consume half once");
        assert_eq!(reports[0].class_coverage, coverage);
        assert_eq!(reports[0], aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap());
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(accounted_ic(&w, 0), expected_ic, "coal={coal}, priorities={priorities:?}");
        assert_eq!(w.commerce.trade.res_imported[0][res::COAL], coal, "IC does not pay the settled coal book twice");
    }
}

#[test]
fn state_energy_factor_adds_country_and_local_then_floors_at_zero() {
    // Engine rule: factor = max(0, 1 + country + local), for these exact quarter/half inputs.
    for (country, local, factor) in
        [(0.0, 0.0, 1.0), (0.5, -0.5, 1.0), (0.5, -1.25, 0.25), (-1.5, 0.75, 0.25), (0.25, 0.5, 1.75), (-0.5, 2.0, 2.5), (-0.75, -0.5, 0.0)]
    {
        let mut w = producer();
        w.buildings.offsite_buildings.fill([0; 3]);
        let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
        w.buildings.state_civ[state] = 2;
        w.buildings.state_mil[state] = 3;
        w.buildings.state_dock[state] = 1;
        w.countries.country_mods[0].factory_energy_consumption = country;
        w.countries.energy_priorities[0] = Some([0, 1, 2]);
        state_energy_modifier(&mut w, state, &format!("enable = {{ always = yes }} local_factory_energy_consumption = {local}"));
        let before = aoww_core::testkit::world_bytes(&w);
        let checksum = aoww_core::sim::world_day::checksum(&w);
        let single = aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap();
        assert_eq!(single.demand, 6.0 * factor, "country={country}, local={local}");
        assert_eq!(energy_reports_checked(&w).unwrap()[0], single);
        assert_eq!(energy_demands_checked(&w, &energy_factories(&w)).unwrap()[0].1, single.demand);
        assert_eq!(energy_class_weights_checked(&w).unwrap()[0], [2.0 * factor as f64, 3.0 * factor as f64, factor as f64]);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "checked queries are read-only");
    }
}

#[test]
fn offsite_energy_uses_unit_factor_without_country_state_modifiers() {
    for country in [-2.0, 0.0, 0.5, 2.0] {
        let mut w = producer();
        w.buildings.offsite_buildings.fill([0; 3]);
        w.buildings.offsite_buildings[0] = [2, 3, 1];
        w.countries.country_mods[0].factory_energy_consumption = country;
        w.countries.energy_priorities[0] = Some([0, 1, 2]);
        let before = aoww_core::testkit::world_bytes(&w);
        let single = aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap();
        assert_eq!(single.demand, 6.0, "offsite factor is one, country={country}");
        assert_eq!(energy_reports_checked(&w).unwrap()[0], single);
        assert_eq!(energy_class_weights_checked(&w).unwrap()[0], [2.0, 3.0, 1.0]);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
}

#[test]
fn additive_energy_reaches_actual_ic_and_project_priority_on_one_and_eight_threads() {
    let pools: Vec<_> = [1, 8].into_iter().map(|n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
    for (priorities, coverage, expected_ic) in [(None, [0.5; 3], 704), (Some([1, 0, 2]), [0.0, 1.0, 1.0], 864)] {
        let mut seed = producer();
        seed.buildings.offsite_buildings.fill([0; 3]);
        let state = (0..seed.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&seed, s) == 0).unwrap();
        seed.buildings.state_civ[state] = 2;
        seed.buildings.state_mil[state] = 2;
        seed.state_grid.state_eff[state] = FULL;
        aoww_core::testkit::diplomacy::set_state_core(&mut seed, state, CountryId(0), true);
        seed.production.production_lines[0][0].factories = 2;
        seed.countries.country_mods[0].factory_output = 0.10;
        seed.countries.country_mods[0].factory_powered_output = 0.10;
        seed.countries.country_mods[0].factory_energy_consumption = 0.5;
        seed.countries.energy_priorities[0] = priorities;
        seed.commerce.trade.res_imported[0][res::COAL] = 2;
        state_energy_modifier(&mut seed, state, "enable = { always = yes } local_factory_energy_consumption = -0.5");
        let report = aoww_core::sim::energy::energy_report_checked(&seed, 0).unwrap();
        assert_eq!(report.demand, 4.0, "+0.5 and -0.5 cancel before clamping; not 3.0");
        assert_eq!(report.class_coverage, coverage);
        let mut results = Vec::new();
        for pool in &pools {
            let mut w = seed.clone();
            pool.install(|| aoww_core::testkit::scenarios::try_production(&mut w)).unwrap();
            assert_eq!(accounted_ic(&w, 0), expected_ic);
            assert_eq!(w.commerce.trade.res_imported[0][res::COAL], 2, "production cannot pay coal twice");
            results.push((aoww_core::sim::world_day::checksum(&w), aoww_core::testkit::world_bytes(&w)));
        }
        assert_eq!(results[0], results[1]);
    }
}

fn project(w: &World) -> Project {
    Project {
        state: (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == 0).unwrap() as u32,
        province: 0,
        target_province: 0,
        rail_level: 0,
        kind: BuildingKind::CivilFactory,
        repair: false,
        progress: 0,
    }
}

#[test]
fn coverage_and_output_endpoints_are_bounded_without_zero_division() {
    let d = aoww_core::defines::Defines::default();
    for (supply, demand, coverage) in
        [(0.0, 20.0, 0.0), (10.0, 20.0, 0.5), (20.0, 20.0, 1.0), (40.0, 20.0, 1.0), (0.0, 0.0, 1.0), (-1.0, 20.0, 0.0)]
    {
        assert_eq!(energy_coverage(supply, demand), coverage);
    }
    assert_eq!(d.factory_speeds_at_energy(f32::NAN), [4.0, 3.5, 2.0]);
    assert_eq!(d.mil_ic_per_factory_at_energy(f32::NAN), 350.0);
    assert_eq!(d.factory_speeds_at_energy(0.0), [4.0, 3.5, 2.0]);
    assert_eq!(d.factory_speeds_at_energy(0.5), [4.5, 4.0, 2.25]);
    assert_eq!(d.factory_speeds_at_energy(1.0), [5.0, 4.5, 2.5]);
    assert_eq!(d.factory_speeds_at_energy(-1.0), d.factory_speeds_at_energy(0.0));
    assert_eq!(d.factory_speeds_at_energy(2.0), d.factory_speeds_at_energy(1.0));
}

#[test]
fn non_default_military_endpoints_preserve_actual_items_and_residual_ic() {
    for (coal, rate) in [(0, 360), (1, 410), (2, 460)] {
        let mut w = producer();
        w.buildings.offsite_buildings[0] = [1, 1, 0];
        let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
        let d = std::sync::Arc::make_mut(&mut st.defines);
        d.factory_speed[1] = 3.6;
        d.powered_factory_speed[1] = 4.6;
        assert_eq!(d.mil_ic_per_factory_day(), 460);
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        let cost = EquipmentType::InfantryWeapons.ic_cost();
        w.production.production_lines[0][0].factories = 1;
        w.production.production_lines[0][0].progress = cost - 1;
        aoww_core::testkit::scenarios::production(&mut w);
        let total = cost - 1 + rate * 800 / 1000;
        assert_eq!(w.equipment.stockpiles[0][0], total / cost);
        assert_eq!(w.production.production_lines[0][0].progress, total % cost);
        assert_eq!(accounted_ic(&w, 0) - (cost - 1), rate * 800 / 1000);
    }
}

#[test]
fn assigned_line_ic_obeys_energy_once_and_conserves_finished_and_unfinished_ic() {
    for (coal, rate) in [(0, 350), (10, 400), (20, 450), (40, 450)] {
        let mut w = producer();
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        let books = (w.commerce.trade.res_imported.clone(), w.commerce.trade.res_exported.clone());
        aoww_core::testkit::scenarios::production(&mut w);
        // Five assigned factories at 80%; spare capacity produces nothing. Coal
        // never enters the line penalty; all spent IC is equipment or line carry.
        assert_eq!(w.production.production_lines[0][0].penalty, 0);
        assert_eq!(accounted_ic(&w, 0), 5 * rate * 800 / 1000);
        assert_eq!((w.commerce.trade.res_imported, w.commerce.trade.res_exported), books, "output must not burn the trade ledger twice");
    }
}

#[test]
fn powered_factory_bonus_scales_positive_sum_and_keeps_negative_penalty() {
    for (coal, expected) in [(0, 1400), (10, 1760), (20, 2160)] {
        let mut w = producer();
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        w.countries.country_mods[0].factory_output = 0.10;
        w.countries.country_mods[0].factory_powered_output = 0.10;
        aoww_core::testkit::scenarios::production(&mut w);
        assert_eq!(accounted_ic(&w, 0), expected, "coal={coal}");
    }
    for (coal, expected) in [(0, 1225), (20, 1575)] {
        let mut w = producer();
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        w.countries.country_mods[0].factory_output = -0.25;
        w.countries.country_mods[0].factory_powered_output = 0.125;
        aoww_core::testkit::scenarios::production(&mut w);
        assert_eq!(accounted_ic(&w, 0), expected, "coal={coal}");
    }
    // The powered-specific key can be negative. Its sign alone does not
    // decide scaling; the ordinary and powered modifiers form one sum.
    for (coal, expected) in [(0, 1400), (20, 2250)] {
        let mut w = producer();
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        w.countries.country_mods[0].factory_output = 0.375;
        w.countries.country_mods[0].factory_powered_output = -0.125;
        aoww_core::testkit::scenarios::production(&mut w);
        assert_eq!(accounted_ic(&w, 0), expected, "negative powered key, coal={coal}");
    }
}

#[test]
fn resource_need_counts_assigned_factories_not_output() {
    let mut w = producer();
    let line = &w.production.production_lines[0][0];
    let cost = line_resource_cost(&w, 0, line, 0.0);
    let expected = (f64::from(line.factories) * cost[res::STEEL]).round() as i32;
    assert!(expected > 0);
    assert_eq!(resource_need(&w)[0][res::STEEL], expected);
    // Neither energy nor output modifiers change what an assigned factory uses.
    w.commerce.trade.res_imported[0][res::COAL] = 20;
    w.countries.country_mods[0].factory_powered_output = 0.25;
    w.countries.country_mods[0].factory_output = 0.5;
    w.production.production_lines[0][0].efficiency /= 2;
    assert_eq!(resource_need(&w)[0][res::STEEL], expected);
}

#[test]
fn researched_powered_keys_survive_refresh_and_reach_full_rate_snapshot() {
    let mut w = producer();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    let tech = std::sync::Arc::make_mut(&mut st.tech);
    let index = tech.techs.len() as u16;
    tech.id_to_index.insert("test_powered_industry".into(), index);
    let defaults = aoww_core::modifiers::CountryMods::default();
    let modifiers = aoww_core::modifiers::CountryMods { factory_powered_output: 0.125, construction_powered_speed: 0.25, ..defaults };
    tech.techs.push(aoww_core::tech::Technology { id: "test_powered_industry".into(), country_modifiers: modifiers, ..Default::default() });
    for (country, researched) in w.research.researched.iter_mut().enumerate() {
        researched.push(country == 0);
    }
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    assert_eq!(w.countries.country_mods[0].factory_powered_output, 0.125);
    assert_eq!(w.countries.country_mods[0].construction_powered_speed, 0.25);
    assert_eq!(construction_budget(&w, 0, aoww_core::testkit::scenarios::economy(&w)[0].1).1, 1.0);
    w.commerce.trade.res_imported[0][res::COAL] = 20;
    assert_eq!(construction_budget(&w, 0, aoww_core::testkit::scenarios::economy(&w)[0].1).1, 1.25);
}

#[test]
fn energy_recovers_immediately_and_resource_penalty_remains_independent() {
    let mut w = producer();
    w.commerce.trade.res_shortage[0][res::COAL] = 1.0;
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(accounted_ic(&w, 0), 1400);
    assert_eq!(w.production.production_lines[0][0].penalty, 0);
    w.commerce.trade.res_imported[0][res::COAL] = 20;
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(accounted_ic(&w, 0), 1400 + 1800);
    assert_eq!(w.production.production_lines[0][0].penalty, 0);
    w.commerce.trade.res_shortage[0][res::STEEL] = 1.0;
    let before = accounted_ic(&w, 0);
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.production.production_lines[0][0].penalty, 50);
    assert_eq!(accounted_ic(&w, 0) - before, 1710);
}

#[test]
fn zero_consumption_is_powered_and_negative_output_modifiers_cannot_subtract_ic() {
    let mut w = producer();
    // National consumption reductions apply to physical states; native offsite
    // buildings retain factor one and cannot witness zero state consumption.
    w.buildings.offsite_buildings.fill([0; 3]);
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_mil[state] = 20;
    w.state_grid.state_eff[state] = FULL;
    aoww_core::testkit::diplomacy::set_state_core(&mut w, state, CountryId(0), true);
    w.countries.country_mods[0].factory_energy_consumption = -1.0;
    assert_eq!(energy_report(&w, 0).demand, 0.0);
    assert_eq!(energy_report(&w, 0).coverage, 1.0);
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(accounted_ic(&w, 0), 1800);
    let before = accounted_ic(&w, 0);
    w.countries.country_mods[0].factory_output = -2.0;
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(accounted_ic(&w, 0), before);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.state_mil.fill(0);
    assert_eq!(energy_report(&w, 0).coverage, 1.0);
}

#[test]
fn ai_and_manual_construction_use_the_same_energy_cp_and_recover() {
    for manual in [false, true] {
        let mut w = producer();
        w.production.build_manual[0] = manual;
        w.production.build_queue[0] = vec![project(&w)];
        let civ = aoww_core::testkit::scenarios::economy(&w)[0].1;
        let (free, speed) = construction_budget(&w, 0, civ);
        assert!(free > 0);
        country_ai(&mut w);
        let first = (free as f64 * 4.0 * speed) as i64;
        assert_eq!(w.production.build_queue[0][0].progress, first);
        w.commerce.trade.res_imported[0][res::COAL] = 10;
        country_ai(&mut w);
        assert_eq!(w.production.build_queue[0][0].progress, first + (free as f64 * 4.5 * speed) as i64);
        w.commerce.trade.res_imported[0][res::COAL] = 20;
        country_ai(&mut w);
        assert_eq!(
            w.production.build_queue[0][0].progress,
            first + (free as f64 * 4.5 * speed) as i64 + (free as f64 * 5.0 * speed) as i64
        );
    }
}

#[test]
fn powered_construction_bonus_reaches_manual_and_ai_queues() {
    for manual in [false, true] {
        for (coal, cp, multiplier) in [(0, 4.0, 1.0), (10, 4.5, 1.1), (20, 5.0, 1.2)] {
            let mut w = producer();
            w.production.build_manual[0] = manual;
            w.production.build_queue[0] = vec![project(&w)];
            w.commerce.trade.res_imported[0][res::COAL] = coal;
            w.countries.country_mods[0].construction_speed = 0.10;
            w.countries.country_mods[0].construction_powered_speed = 0.10;
            let free = construction_budget(&w, 0, aoww_core::testkit::scenarios::economy(&w)[0].1).0;
            assert!(free > 0);
            country_ai(&mut w);
            assert_eq!(w.production.build_queue[0][0].progress, (free as f64 * cp * multiplier) as i64, "manual={manual} coal={coal}");
        }
        let mut w = producer();
        w.production.build_manual[0] = manual;
        w.production.build_queue[0] = vec![project(&w)];
        w.countries.country_mods[0].construction_speed = -0.25;
        w.countries.country_mods[0].construction_powered_speed = 0.125;
        let free = construction_budget(&w, 0, aoww_core::testkit::scenarios::economy(&w)[0].1).0;
        country_ai(&mut w);
        assert_eq!(w.production.build_queue[0][0].progress, (free as f64 * 4.0 * 0.875) as i64);
        let mut w = producer();
        w.production.build_manual[0] = manual;
        w.production.build_queue[0] = vec![project(&w)];
        w.countries.country_mods[0].construction_speed = 0.375;
        w.countries.country_mods[0].construction_powered_speed = -0.125;
        let free = construction_budget(&w, 0, aoww_core::testkit::scenarios::economy(&w)[0].1).0;
        country_ai(&mut w);
        assert_eq!(w.production.build_queue[0][0].progress, free * 4);
    }
}

#[test]
fn handed_over_military_capacity_keeps_source_energy_and_conserves_total_ic() {
    let mut w = producer();
    w.buildings.offsite_buildings[1] = [0, 10, 0];
    w.commerce.trade.res_imported[0][res::COAL] = 20;
    for (owner, lines) in w.production.production_lines[..2].iter_mut().enumerate() {
        *lines = vec![ProductionLine {
            id: owner as u32 + 1,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: 100,
            efficiency: 800,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        }];
    }
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    let tier = std::sync::Arc::get_mut(&mut w.st)
        .expect("unique synthetic static")
        .autonomy_states
        .iter_mut()
        .find(|t| t.id == "autonomy_puppet")
        .unwrap();
    tier.mil_to_overlord = 0.5;
    let (reports, checksum) = (energy_reports(&w), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(reports, (0..2).map(|c| energy_report(&w, c)).collect::<Vec<_>>());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!((reports[0].coverage, reports[1].coverage), (1.0, 0.0));
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(accounted_ic(&w, 0), (10 * 450 + 5 * 350) * 800 / 1000);
    assert_eq!(accounted_ic(&w, 1), 5 * 350 * 800 / 1000);
    assert_eq!(accounted_ic(&w, 0) + accounted_ic(&w, 1), (10 * 450 + 10 * 350) * 800 / 1000);
}

#[test]
fn mixed_source_powered_bonus_uses_source_ic_weights_after_handover() {
    let mut w = producer();
    w.buildings.offsite_buildings[0] = [0, 10, 0];
    w.buildings.offsite_buildings[1] = [0, 10, 0];
    w.commerce.trade.res_imported[0][res::COAL] = 10;
    for (owner, lines) in w.production.production_lines[..2].iter_mut().enumerate() {
        *lines = vec![ProductionLine {
            id: owner as u32 + 1,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: 100,
            efficiency: 800,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        }];
    }
    w.countries.country_mods[0].factory_output = 0.10;
    w.countries.country_mods[0].factory_powered_output = 0.10;
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    std::sync::Arc::get_mut(&mut w.st).unwrap().autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().mil_to_overlord =
        0.5;
    assert_eq!((energy_report(&w, 0).coverage, energy_report(&w, 1).coverage), (1.0, 0.0));
    aoww_core::testkit::scenarios::production(&mut w);
    // Receiver owns ten full-power factories and five unpowered subject factories.
    // Its +20% sum contributes 10*450*.2 IC before line efficiency; the
    // subject's five remaining factories retain their own unpowered base rate.
    assert_eq!(accounted_ic(&w, 0), ((10 * 450 + 5 * 350) as f64 * 0.8 + (10 * 450) as f64 * 0.20 * 0.8) as i64);
    assert_eq!(accounted_ic(&w, 0), 5720);
    assert_eq!(accounted_ic(&w, 1), 1400);
}

#[test]
fn partially_efficient_subject_factories_transfer_capacity_and_energy_loss_together() {
    let mut w = producer();
    w.buildings.offsite_buildings[0] = [0, 10, 0];
    w.commerce.trade.res_imported[0][res::COAL] = 10;
    for (owner, lines) in w.production.production_lines[..2].iter_mut().enumerate() {
        *lines = vec![ProductionLine {
            id: owner as u32 + 1,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: 100,
            efficiency: 800,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        }];
    }
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.buildings.state_mil[state] = 10;
    w.state_grid.state_eff[state] = 390;
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().mil_to_overlord = 0.5;
    let mut separate = w.clone();
    separate.diplomacy.subjects.overlord[1] = None;
    assert_eq!((energy_report(&w, 0).coverage, energy_report(&w, 1).coverage), (1.0, 0.0));
    aoww_core::testkit::scenarios::production(&mut w);
    aoww_core::testkit::scenarios::production(&mut separate);
    assert_eq!(w.state_grid.state_eff[state], 400);
    // Ten physical subject factories yield four effective ones: two move, two stay.
    assert_eq!(accounted_ic(&w, 0), (10 * 450 + 2 * 350) * 800 / 1000);
    assert_eq!(accounted_ic(&w, 1), 2 * 350 * 800 / 1000);
    assert_eq!(accounted_ic(&w, 0) + accounted_ic(&w, 1), 4720);
    assert_eq!(accounted_ic(&w, 0) + accounted_ic(&w, 1), accounted_ic(&separate, 0) + accounted_ic(&separate, 1));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn real_coal_trade_restores_italian_output_without_creating_coal() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ita = data.tag("ITA").unwrap() as usize;
    let before = energy_report(&w, ita);
    let speeds = w.st.defines.factory_speeds_at_energy(before.coverage);
    assert!(before.coverage > 0.0 && before.coverage < 1.0);
    assert!(speeds[0] > 4.0 && speeds[0] < 5.0 && speeds[1] > 3.5 && speeds[1] < 4.5);
    let factories = w.buildings.offsite_buildings[ita][1]
        + (0..w.st.states.len())
            .filter(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) as usize == ita)
            .map(|s| {
                if w.buildings.state_mil[s] > 0 {
                    assert!(aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ita as u16), s));
                    assert_eq!(w.state_grid.state_eff[s], FULL);
                }
                w.buildings.state_mil[s]
            })
            .sum::<i32>();
    assert!(factories > 0);
    assert!(factory_handovers(&w).iter().all(|&(s, m, _, _)| s as usize != ita && m as usize != ita));
    let produce = |mut state: World| {
        state.research.tech_factory_output[ita] = 0.0;
        state.countries.country_mods[ita].factory_output = 0.0;
        state.countries.country_mods[ita].factory_powered_output = 0.0;
        state.commerce.trade.res_shortage[ita] = [0.0; res::N];
        state.equipment.stockpiles[ita][0] = 0;
        state.production.production_lines[ita] = vec![ProductionLine {
            id: 1,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: factories as u32,
            efficiency: 800,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        }];
        aoww_core::testkit::scenarios::production(&mut state);
        state
    };
    let starved = produce(w.clone());
    let expected_low = (factories as f64 * (350.0 + 100.0 * before.coverage as f64) * 0.8) as i64;
    let cost = EquipmentType::InfantryWeapons.ic_cost();
    assert_eq!(starved.equipment.stockpiles[ita][0], expected_low / cost);
    assert_eq!(starved.production.production_lines[ita][0].progress, expected_low % cost);
    assert_eq!(accounted_ic(&starved, ita), expected_low);
    trade(&mut w);
    let after = energy_report(&w, ita);
    assert_eq!(after.coverage, 1.0);
    assert_eq!(w.st.defines.factory_speeds_at_energy(after.coverage), [5.0, 4.5, 2.5]);
    let powered = produce(w.clone());
    let expected_powered = factories as i64 * 450 * 800 / 1000;
    assert_eq!(powered.equipment.stockpiles[ita][0], expected_powered / cost);
    assert_eq!(powered.production.production_lines[ita][0].progress, expected_powered % cost);
    assert_eq!(accounted_ic(&powered, ita), expected_powered);
    assert!(accounted_ic(&powered, ita) > accounted_ic(&starved, ita));
    println!(
        "Italy military production: factories={factories}, coverage={} -> {}, IC={expected_low} -> {expected_powered}, cost={cost}",
        before.coverage, after.coverage
    );
    assert_eq!(
        w.commerce.trade.res_imported.iter().map(|r| r[res::COAL]).sum::<i32>(),
        w.commerce.trade.res_exported.iter().map(|r| r[res::COAL]).sum::<i32>()
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn real_powered_idea_save_continues_byte_identically_on_one_and_eight_threads() {
    let Some((mut direct, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let c = data.tag("CZE").unwrap() as usize;
    let idea = "CZE_powerhouse_of_europe_idea";
    assert!(direct.st.idea_data.ideas.contains_key(idea));
    direct.politics.ideas[c].retain(|id| id != idea);
    direct.politics.ideas[c].push(idea.into());
    aoww_core::testkit::steps::refresh_country_mods_of(&mut direct, c as u16);
    assert_eq!(direct.countries.country_mods[c].factory_powered_output, 0.10);
    assert_eq!(direct.countries.country_mods[c].dockyard_powered_output, 0.10);

    // Use the installed idea, and ensure its country has powered factories.
    let state = (0..direct.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&direct, s) as usize == c).unwrap();
    direct.resources.state_resources[state][res::COAL] = 1000;
    direct.buildings.offsite_buildings[c][1] += 10;
    assert_eq!(energy_report(&direct, c).coverage, 1.0);
    direct.production.production_lines[c].clear();
    let plan = aoww_core::sim::equipment_designs::selected_anonymous_production_model(
        &direct,
        aoww_types::CountryId(c as u16),
        EquipmentType::InfantryWeapons,
    )
    .expect("Czech history unlocks an actual native rifle model");
    let model = grant_equipment_design(
        &mut direct,
        CountryId(c as u16),
        equipment_designs::EquipmentDesign { name: "Native powered industry witness".into(), plan, ..Default::default() },
        &Default::default(),
        &Default::default(),
        0,
    )
    .unwrap();
    let line_id =
        aoww_core::sim::equipment_designs::add_design_production(&mut direct, CountryId(c as u16), model, 10, 0.0, None, true).unwrap();
    direct.production.production_lines[c].iter_mut().find(|line| line.id == line_id).unwrap().efficiency = 800;
    direct.commerce.trade.res_shortage[c].fill(0.0);
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &direct,
        aoww_types::CountryId(c as u16),
        direct.production.production_lines[c].iter().find(|line| line.id == line_id).unwrap()
    ));
    let before = direct.equipment.named_inventory.stock[c].count(model);
    let produced_ic = |world: &World| {
        let line = world.production.production_lines[c].iter().find(|line| line.id == line_id).unwrap();
        (world.equipment.named_inventory.stock[c].count(model) - before) * aoww_core::sim::equipment_designs::line_profile(world, c, line).0
            + line.progress
    };
    let mut without_powered_key = direct.clone();
    without_powered_key.countries.country_mods[c].factory_powered_output = 0.0;
    let mut with_powered_key = direct.clone();
    aoww_core::testkit::scenarios::production(&mut without_powered_key);
    aoww_core::testkit::scenarios::production(&mut with_powered_key);
    assert!(
        without_powered_key.equipment.named_inventory.stock[c].count(model) > before,
        "baseline actual line must deliver physical native rifles"
    );
    assert!(produced_ic(&with_powered_key) > produced_ic(&without_powered_key));

    let path = aoww_core::testkit::TempSave::new("b12-powered");
    aoww_core::sim::save_state::save_to(&direct, &path).unwrap();
    let mut resumed = aoww_core::sim::new_world(direct.st.map.clone(), data, WarMode::None, 1.0);
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    assert_eq!(resumed.countries.country_mods[c].factory_powered_output, 0.10);
    assert_eq!(resumed.countries.country_mods[c].dockyard_powered_output, 0.10);
    assert_eq!(aoww_core::sim::world_day::checksum(&direct), aoww_core::sim::world_day::checksum(&resumed));
    assert!(
        aoww_core::testkit::world_bytes(&direct) == aoww_core::testkit::world_bytes(&resumed),
        "fresh-world full save restores the canonical state"
    );
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut direct));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut resumed));
    assert_eq!(aoww_core::sim::world_day::checksum(&direct), aoww_core::sim::world_day::checksum(&resumed));
    assert!(
        aoww_core::testkit::world_bytes(&direct) == aoww_core::testkit::world_bytes(&resumed),
        "native powered idea continuation matches on one and eight threads"
    );
}

/// Engine rule (docs/economy-supply.md#energy-rule): every state's factories draw energy with the
/// share its controller can use, the same in the batch used by production and in the one-country
/// report, for cores (`local_factories`) and occupied states alike.
#[test]
fn energy_counts_each_state_with_its_usable_share_in_batch_and_single_reports() {
    for core in [true, false] {
        let mut w = producer();
        w.buildings.offsite_buildings.fill([0; 3]);
        let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
        w.buildings.state_civ[state] = 4;
        aoww_core::testkit::diplomacy::set_state_core(&mut w, state, CountryId(0), core);
        let id = w.st.states[state].id;
        let modifier = if core { "local_factories=-0.5" } else { "local_factory_energy_consumption=-0.5" };
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &aoww_core::testkit::script(&format!("{id}={{add_state_modifier={{modifier={{{modifier}}}}}}}")),
            0,
        );
        let share = aoww_core::testkit::scenarios::controlled_factory_cap(&w, state) as f64 / FULL as f64;
        assert!(share > 0.0 && share < 1.0, "core={core}: the state's usable share is partial ({share})");
        let factories = (4.0 * share).round();
        let reduction = if core { 0.0 } else { 4.0 * share * -0.5 };
        let expected = (factories + reduction).max(0.0) as f32;
        let single = aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap();
        assert_eq!(single.factories, factories as i32, "core={core}");
        assert_eq!(single.demand, expected, "core={core}: demand counts the usable share once");
        assert_eq!(energy_reports_checked(&w).unwrap()[0], single, "core={core}: production's batch equals the report");
    }
}
