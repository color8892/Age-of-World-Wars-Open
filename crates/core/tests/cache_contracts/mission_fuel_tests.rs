//! Compare both scheduling paths with full per-fleet consumption. The synthetic
//! roster contains real hulls in multiple chunks plus unassigned/empty fleets.
use aoww_core::sim::{CountryId, World, land_rules};
use aoww_core::testkit::fleet_fuel;
use aoww_core::testkit::logistics::fleet_base_fuel_hour_with;
use aoww_sim_land::unit_fuel::ratios::{fleet_fuel_ratio_memo, fleet_mission_fuel_ratios, unit_fuel_ratio};
use aoww_sim_land::unit_fuel::{DesignFuel, NavalDesignStampMemo, UnitFuelBuffer};
use aoww_world::types::Fleet;
use std::sync::Arc;

fn fixture() -> World {
    let (mut w, _, _, port, _, _) = fleet_fuel::fixture();
    let routing = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing;
    routing.navy_fuel_cost_mult = 1.0;
    routing.fuel_penalty_start_ratio = 1.0;
    // One parsed effect initializes the game's modifier-audit mode.
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_political_power = 1").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    if std::env::var_os("AOWW_SCRIPT_AUDIT").is_none() {
        assert!(land_rules().independent_modifier_reads());
    }
    for _ in 1..9 {
        fleet_fuel::add_ship(&mut w, 0, port);
    }
    let named = std::mem::take(&mut w.naval.fleet_registry.fleets);
    let mut named = named.into_iter();
    for i in 0..257 {
        let f = if i % 32 == 0 {
            named.next().unwrap()
        } else {
            Fleet { id: 1000 + i, owner: (i % 2) as u16, screens: u32::from(i % 7 != 0), ..Default::default() }
        };
        if i % 5 != 0 {
            let stored = u64::from(i % 4) * 100;
            w.logistics.unit_fuel_buffers.push(UnitFuelBuffer {
                branch: 1,
                owner: f.owner,
                id: f.id,
                capacity_micro: 300,
                stored_micro: stored,
                transferred_micro: stored,
                ..Default::default()
            });
        }
        w.naval.fleet_registry.fleets.push(f);
    }
    w.logistics.unit_fuel_buffers.sort_by_key(|b| (b.branch, b.owner, b.id));
    w
}

fn full(w: &World, f: &Fleet) -> u16 {
    if fleet_base_fuel_hour_with(w, f, &mut DesignFuel::default()) <= 0.0 { 1000 } else { unit_fuel_ratio(w, 1, CountryId(f.owner), f.id) }
}

#[test]
fn mission_fuel_is_in_registry_order_for_cold_warm_and_disabled_design_consumption() {
    let mut seed = fixture();
    for mult in [1.0, 0.0] {
        Arc::make_mut(&mut Arc::make_mut(&mut seed.st).defines).supply_routing.navy_fuel_cost_mult = mult;
        let expected: Vec<_> = seed
            .naval
            .fleet_registry
            .fleets
            .iter()
            .map(|f| if f.capitals == 0 && f.screens == 0 && f.submarines == 0 { 0 } else { full(&seed, f) })
            .collect();
        assert!(expected.contains(&0) && expected.contains(&1000));
        assert_eq!(expected.iter().any(|&ratio| ratio > 0 && ratio < 1000), mult > 0.0);
        for threads in [1, 8] {
            let w = seed.clone();
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                for _ in 0..2 {
                    assert_eq!(fleet_mission_fuel_ratios(&w, land_rules(), &w.naval.fleet_registry.fleets), expected);
                }
            });
            assert_eq!(w.logistics.unit_fuel_buffers, seed.logistics.unit_fuel_buffers);
        }
    }
}

#[test]
fn fleet_lookup_retains_the_first_alias_and_missing_fleet_fallback_in_both_orders() {
    let mut w = fixture();
    let fleets = &mut w.naval.fleet_registry.fleets;
    let id = 1005;
    fleets.push(Fleet { id, owner: 0, ..Default::default() });
    fleets.sort_by_key(|f| f.id);
    for sorted in [true, false] {
        if !sorted {
            w.naval.fleet_registry.fleets.rotate_left(4);
        }
        let mut memo = NavalDesignStampMemo::for_fuel_pass();
        let mut aliases = w.naval.fleet_registry.fleets.iter().filter(|f| f.id == id);
        let first = full(&w, aliases.next().unwrap());
        assert_ne!(first, full(&w, aliases.next().unwrap()));
        for query in [id, u32::MAX, 1042, 1255, 1256, id] {
            let expected = w.naval.fleet_registry.fleets.iter().find(|f| f.id == query).map_or(0, |f| full(&w, f));
            assert_eq!(fleet_fuel_ratio_memo(&w, land_rules(), query, &mut memo), expected);
        }
    }
}

#[test]
fn same_world_catalog_replacement_refreshes_shared_designs_and_warm_daily_requests() {
    use aoww_sim_land::unit_fuel::{UnitFuelDayCache, requests::unit_fuel_requests_with_ports_mode};
    let (mut w, fleet, _, _, _, _) = fleet_fuel::fixture();
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing;
    rules.navy_fuel_cost_mult = 1.0;
    let capacity = |w: &World, day: &mut UnitFuelDayCache| {
        unit_fuel_requests_with_ports_mode(w, land_rules(), true, &[], false, |_| None, None, day)
            .into_iter()
            .find(|r| r.key.2 == fleet)
            .map(|r| r.capacity)
    };
    let mut day = UnitFuelDayCache::default();
    let first = capacity(&w, &mut day).unwrap();
    assert!(first > 0);
    let base = Arc::as_ptr(&w.st);
    for (rate, expected) in [(0.0, None), (20.0, Some(first * 2)), (10.0, Some(first))] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
            .hulls
            .get_mut("activity_hull")
            .unwrap()
            .stats
            .insert("fuel_consumption".into(), rate);
        assert_eq!(Arc::as_ptr(&w.st), base);
        assert_eq!(capacity(&w, &mut day), expected);
        assert_eq!(capacity(&w, &mut day), capacity(&w.clone(), &mut UnitFuelDayCache::default()));
    }
}
