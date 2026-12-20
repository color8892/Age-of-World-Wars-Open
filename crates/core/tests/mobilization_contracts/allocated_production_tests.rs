//! Actual production needs an equipment order; spare capacity cannot create stock.
use aoww_core::save::Bin;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::energy_reports_checked;
use aoww_core::testkit::scenarios::rebalance_production;
use aoww_core::testkit::scenarios::resource_need;

use aoww_core::testkit::scenarios::state_aircraft_service;
use aoww_core::testkit::script;

fn material(w: &World) -> Vec<u8> {
    let mut b = Bin::writer();
    b.item(&mut w.equipment.stockpiles.clone());
    b.item(&mut w.equipment.captured.clone());
    b.item(&mut w.equipment.named_inventory.clone());
    state_aircraft_service(&mut w.clone(), &mut b);
    b.written().unwrap()
}

#[test]
fn spare_military_capacity_without_lines_never_creates_stock_or_model_identity() {
    let (mut w, _, _, _, _) = crate::technology_levels_tests::named_fixture();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.buildings.offsite_buildings[0][1] = 100;
    let before = material(&w);
    let ids = (w.production.next_line_id, w.equipment.next_design_id);
    let energy = energy_reports_checked(&w).unwrap();
    for _ in 0..3 {
        assert_eq!(resource_need(&w)[0][..res::LEGACY_N], [0; res::LEGACY_N]);
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(material(&w), before);
        assert_eq!((w.production.next_line_id, w.equipment.next_design_id), ids);
        assert_eq!(energy_reports_checked(&w).unwrap(), energy, "idle electricity policy is independent of equipment orders");
    }
}

#[test]
fn spare_capacity_adds_no_anonymous_stock_to_a_real_named_line() {
    let (mut w, _, _, models, lines) = crate::technology_levels_tests::named_fixture();
    w.production.production_lines[0].retain(|line| line.id == lines[0]);
    let mut spare = w.clone();
    w.buildings.offsite_buildings[0][1] = w.production.production_lines[0][0].factories as i32;
    spare.buildings.offsite_buildings[0][1] = 100;
    let before = material(&w);
    let named_before = w.equipment.named_inventory.stock[0].count(models[0]);
    assert!(resource_need(&w)[0][res::STEEL] > 0);
    assert_eq!(resource_need(&w)[0][..res::LEGACY_N], resource_need(&spare)[0][..res::LEGACY_N]);
    for _ in 0..3 {
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
        aoww_core::testkit::scenarios::try_production(&mut spare).unwrap();
        assert_eq!(material(&w), material(&spare));
        assert_eq!(w.production.production_lines[0], spare.production.production_lines[0]);
    }
    assert_ne!(material(&w), before, "the actual funded line must deliver");
    assert!(w.equipment.named_inventory.stock[0].count(models[0]) > named_before);
}

#[test]
fn revoked_named_orders_with_spare_capacity_pause_then_resume() {
    let (mut w, _, techs, models, _) = crate::technology_levels_tests::named_fixture();
    w.buildings.offsite_buildings[0][1] = 100;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_technology = {{ {} = 0 {} = 0 }}", techs[0], techs[1])),
        0,
    );
    let before = material(&w);
    let orders = w.production.production_lines.clone();
    for _ in 0..2 {
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(material(&w), before);
        assert_eq!(w.production.production_lines, orders);
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_technology = {{ {} = 1 {} = 1 }}", techs[0], techs[1])),
        0,
    );
    let land = w.equipment.named_inventory.stock[0].count(models[0]);
    let air = w.air.air_service.aircraft_service.named_stock(0, models[1]);
    for _ in 0..3 {
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    }
    assert!(w.equipment.named_inventory.stock[0].count(models[0]) > land);
    assert!(w.air.air_service.aircraft_service.named_stock(0, models[1]) > air);
}

#[test]
fn actual_named_lines_share_zero_half_and_overallocated_capacity_without_fallback() {
    let (source, _, _, models, _) = crate::technology_levels_tests::named_fixture();
    let line_factories: u32 = source.production.production_lines[0].iter().map(|line| line.factories).sum();
    assert_eq!(line_factories, 14, "two seven-factory named orders");
    for capacity in [0, line_factories / 2, line_factories, 100] {
        let mut w = source.clone();
        w.buildings.offsite_buildings[0][1] = capacity as i32;
        let before = material(&w);
        let before_counts =
            [w.equipment.named_inventory.stock[0].count(models[0]), w.air.air_service.aircraft_service.named_stock(0, models[1]) as i64];
        let before_progress: Vec<_> = w.production.production_lines[0].iter().map(|line| line.progress).collect();
        let mut reference = w.clone();
        // Removing only spare capacity leaves the assigned output unchanged.
        reference.buildings.offsite_buildings[0][1] = capacity.min(line_factories) as i32;
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
        aoww_core::testkit::scenarios::try_production(&mut reference).unwrap();
        assert_eq!(material(&w), material(&reference));
        assert_eq!(w.production.production_lines, reference.production.production_lines);
        let after_counts =
            [w.equipment.named_inventory.stock[0].count(models[0]), w.air.air_service.aircraft_service.named_stock(0, models[1]) as i64];
        // Full power, 80% efficiency and equal orders: each receives exactly
        // half the usable country's IC, including unfinished fractional output.
        let expected_each = capacity.min(line_factories) as i64 * w.st.defines.mil_ic_per_factory_day() * 800 / 1000 / 2;
        for i in 0..2 {
            let line = &w.production.production_lines[0][i];
            let cost = aoww_core::sim::equipment_designs::line_profile(&w, 0, line).0;
            assert_eq!(
                (after_counts[i] - before_counts[i]) * cost + line.progress - before_progress[i],
                expected_each,
                "capacity={capacity}, line={i}"
            );
        }
        if capacity == 0 {
            assert_eq!(material(&w), before);
        } else {
            assert_ne!(material(&w), before, "positive assigned capacity must produce");
        }
    }
}

#[test]
fn ai_must_allocate_real_lines_before_idle_capacity_can_deliver_equipment() {
    let (mut w, _) = aoww_core::testkit::production_world(WarMode::None);
    w.state_grid.state_eff.fill(FULL);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    w.commerce.trade.res_imported[0].fill(1_000_000);
    let before = w.equipment.stockpiles[0];
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    assert_eq!(w.equipment.stockpiles[0], before, "idle is not an implicit AI order");
    w.production.production_manual[0] = false;
    rebalance_production(&mut w);
    assert!(w.production.production_lines[0].iter().any(|line| line.factories > 0
        && aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(0), line)));
    assert!(w.production.production_lines[1].is_empty(), "manual country remains unallocated");
    let orders = w.production.production_lines[0].clone();
    for _ in 0..3 {
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    }
    assert!(
        w.equipment.stockpiles[0].iter().zip(before).any(|(&after, before)| after > before),
        "admitted AI lines must deliver actual equipment"
    );
    assert_eq!(
        w.production.production_lines[0].iter().map(|line| (line.id, line.factories)).collect::<Vec<_>>(),
        orders.iter().map(|line| (line.id, line.factories)).collect::<Vec<_>>()
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_factory_allocation_contract_and_unassigned_inventory_are_consistent() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    for (file, key, contract) in [
        ("tutorial_l_english.yml", "HINT_PRODUCTION_LINES_TEXT_1:", "factories are assigned"),
        ("production_l_english.yml", "PRODUCTION_FACTORY_ASSIGN_DESC:", "to this Production Line"),
        ("production_l_english.yml", "PRODUCTION_PRODUCING_NO_FACTORIES:", "No factories assigned"),
        ("alerts_l_english.yml", "alert_free_military_factories_delayed:", "free Military Factories to use"),
    ] {
        let text = std::fs::read_to_string(dir.join("localisation/english").join(file)).unwrap();
        let line = text.lines().find(|line| line.trim_start().starts_with(key)).unwrap();
        assert!(line.contains(contract), "native allocation contract changed: {key}");
    }
    // Localisation establishes the allocation contract, not an executable
    // algorithm. This is a separate engine witness using native model data.
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap() as usize;
    assert!(aoww_core::sim::trade::economy(&w)[ger].0 > 0);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    let stock = w.equipment.stockpiles[ger];
    let named = w.equipment.named_inventory.stock[ger].clone();
    let mut before = Bin::writer();
    before.item(&mut named.clone());
    for _ in 0..2 {
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    }
    let mut after = Bin::writer();
    after.item(&mut w.equipment.named_inventory.stock[ger].clone());
    assert_eq!(w.equipment.stockpiles[ger], stock);
    assert_eq!(before.written().unwrap(), after.written().unwrap());
}
