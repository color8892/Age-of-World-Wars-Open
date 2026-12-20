use super::{DesignFuel, UnitFuelBuffer, conserved, fixture, named_fixture};
use aoww_core::sim::World;
use aoww_core::testkit::logistics::fleet_base_fuel_hour_with;
use aoww_sim_land::unit_fuel::ratios::unit_fuel_ratio;
use std::sync::Arc;

use aoww_types::CountryId;

// Exact old evaluation order, independent of the shortcut under test.
fn original_ratio(w: &World, id: u32, designs: &mut DesignFuel) -> u16 {
    let Some(f) = w.naval.fleet_registry.fleets.iter().find(|f| f.id == id) else {
        return 0;
    };
    if fleet_base_fuel_hour_with(w, f, designs) <= 0.0 {
        return 1000;
    }
    unit_fuel_ratio(w, 1, CountryId(f.owner), id)
}

fn buffer(owner: u16, id: u32, capacity: u64, stored: u64) -> UnitFuelBuffer {
    UnitFuelBuffer {
        branch: 1,
        owner,
        id,
        capacity_micro: capacity,
        stored_micro: stored,
        transferred_micro: stored,
        last_refill_hour: Some(0),
        ..Default::default()
    }
}

fn assert_queries(w: &World, cases: &[(u32, u16)]) {
    let before = (w.logistics.unit_fuel_buffers.clone(), w.pools.fuel.clone(), w.air.fuel_carry.clone());
    let mut old_designs = DesignFuel::new();
    let mut new_designs = DesignFuel::new();
    for &(id, expected) in cases {
        let old = original_ratio(w, id, &mut old_designs);
        assert_eq!(old, expected, "hand oracle for fleet {id}");
        assert_eq!(aoww_core::testkit::logistics::fleet_fuel_ratio_with(w, id, &mut new_designs), old, "fleet {id}");
    }
    assert_eq!((w.logistics.unit_fuel_buffers.clone(), w.pools.fuel.clone(), w.air.fuel_carry.clone()), before);
    conserved(w);
}

#[test]
fn fleet_ratio_shortcut_matches_original_threshold_rounding_and_missing_buffers() {
    let (mut w, _, id) = fixture();
    for (threshold, capacity, stored, expected) in [
        (1.0, 1000, 1000, 1000),
        (0.5, 1000, 500, 1000),
        (1.0, 10000, 9995, 1000), // Rounding, not physically full.
        (1.0, 1000, 375, 375),
        (1.0, 1000, 0, 0),
        (1.0, 0, 0, 1000),
        (0.0, 1000, 0, 1000),
        (-1.0, 1000, 0, 1000),
        (f32::NAN, 1000, 500, 0), // Query robustness, not a valid saved define.
    ] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.fuel_penalty_start_ratio = threshold;
        w.logistics.unit_fuel_buffers = vec![buffer(0, id, capacity, stored)];
        assert_queries(&w, &[(id, expected), (u32::MAX, 0)]);
    }
    w.logistics.unit_fuel_buffers.clear();
    for threshold in [-1.0, 0.0, 1.0, f32::NAN] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.fuel_penalty_start_ratio = threshold;
        assert_queries(&w, &[(id, 0)]);
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.fuel_penalty_start_ratio = 1.0;
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap().screens = 0;
    assert_queries(&w, &[(id, 1000)]);
    w.logistics.unit_fuel_buffers = vec![buffer(0, id, 1000, 250)];
    assert_queries(&w, &[(id, 1000)]);
    // NaN base must retain the old comparison result (not become a zero base).
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_fuel_cost_mult = f32::NAN;
    assert_queries(&w, &[(id, 250)]);
    w.logistics.unit_fuel_buffers[0] = buffer(0, id, 1000, 1000);
    assert_queries(&w, &[(id, 1000)]);
}

#[test]
fn fleet_ratio_shortcut_preserves_first_owner_alias_and_failed_design_zero_base() {
    let (mut w, _, id) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.fuel_penalty_start_ratio = 1.0;
    let mut alias = w.naval.fleet_registry.fleets.iter().find(|f| f.id == id).unwrap().clone();
    alias.owner = 1;
    w.naval.fleet_registry.fleets.push(alias);
    w.logistics.unit_fuel_buffers = vec![buffer(0, id, 1000, 250), buffer(1, id, 1000, 1000)];
    assert_queries(&w, &[(id, 250)]);
    w.naval.fleet_registry.fleets.reverse();
    assert_queries(&w, &[(id, 1000)]);
    w.logistics.unit_fuel_buffers.remove(1);
    assert_queries(&w, &[(id, 0)]);

    let (mut named, fleet, _) = named_fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut named.st).naval_catalog).hulls.clear();
    named.logistics.unit_fuel_buffers = vec![buffer(0, fleet, 1000, 250)];
    assert_queries(&named, &[(fleet, 1000)]);
    named.logistics.unit_fuel_buffers[0] = buffer(0, fleet, 1000, 1000);
    assert_queries(&named, &[(fleet, 1000)]);
    named.logistics.unit_fuel_buffers.clear();
    assert_queries(&named, &[(fleet, 1000)]);
}

#[test]
fn fleet_ratio_shortcut_shared_design_memo_keeps_sibling_ratios_and_ledgers() {
    let (mut w, first, ships) = named_fixture();
    let second = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), 61, &ships[..1]).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.fuel_penalty_start_ratio = 1.0;
    w.logistics.unit_fuel_buffers = vec![buffer(0, first, 1000, 1000), buffer(0, second, 1000, 250)];
    w.logistics.unit_fuel_buffers.sort_by_key(|b| (b.branch, b.owner, b.id));
    assert_queries(&w, &[(first, 1000), (second, 250), (first, 1000), (second, 250)]);
    assert_queries(&w, &[(second, 250), (first, 1000), (second, 250)]);
    // The next invocation must read current buffers, not retain a previous result.
    *w.logistics.unit_fuel_buffers.iter_mut().find(|b| b.id == first).unwrap() = buffer(0, first, 1000, 500);
    assert_queries(&w, &[(first, 500), (second, 250)]);
}
