//! Pure request batches and the unchanged serial fuel settlement contract.
use crate::naval_ship_catalog::HullDef;
use crate::naval_ship_catalog::ShipCatalog;
use crate::naval_ship_catalog::ShipRole;
use crate::naval_ship_runtime::ShipDraft;
use crate::naval_ship_runtime::ShipRuntime;
use crate::sim::CountryId;
use crate::sim::Division;
use crate::sim::DivisionKind;
use crate::sim::Sailing;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::sim::NavalMission;
use aoww_core::sim::test_runtime::division_base_fuel_hour_with_models;
#[cfg(test)]
use aoww_core::sim::test_runtime::division_fuel_ratio_batch;
use aoww_core::sim::test_runtime::division_fuel_request_batch;
use aoww_core::sim::test_runtime::division_fuel_requests;
use aoww_core::sim::test_runtime::prepare_unit_fuel_hour_with_reach_mode;
use aoww_core::sim::test_runtime::repair_ship_fuel_requests;
use aoww_core::sim::test_runtime::unit_fuel_requests_mode;
use aoww_core::testkit::logistics::unit_fuel_requests;
use aoww_sim_land::unit_fuel::DIVISION_FUEL_CHUNK;
use aoww_sim_land::unit_fuel::MICRO;
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;
use aoww_world::types::Fleet;
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture(count: usize) -> (World, u32, u64) {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    crate::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.logistics.unit_fuel_buffers.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.capital[0] = aoww_types::ProvinceId(61);
    w.pools.fuel.fill(1000);
    w.pools.max_fuel.fill(100000);
    w.air.fuel_carry.fill(0);
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.naval_bases[61] = 1;
    st.naval_base_provinces = vec![61];
    st.hub.fill(false);
    let rules = Arc::make_mut(&mut st.defines);
    rules.fuel_armor_war = 24;
    rules.supply_routing.unit_fuel_capacity_hours = 1.0;
    rules.supply_routing.army_max_fuel_flow_mult = 1.0;
    rules.supply_routing.navy_max_fuel_flow_mult = 1.0;
    rules.supply_routing.navy_fuel_cost_mult = 1.0;
    for _ in 0..count {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Armor, 2);
        d.order = 49;
        d.next = 49;
        d.manual = true;
        w.divisions.push(d);
    }
    let fleet = w.naval.fleet_registry.next_fleet_id;
    w.naval.fleet_registry.next_fleet_id += 1;
    w.pools.ships[0] = 2;
    w.naval.fleet_registry.fleets.push(Fleet {
        id: fleet,
        owner: 0,
        base_prov: 61,
        mission: NavalMission::Hold,
        screens: 1,
        ..Default::default()
    });
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "request_fuel_hull".into(),
        HullDef {
            name: "request_fuel_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("fuel_consumption".into(), 1.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "request_fuel_hull".into(),
            variant: None,
            name: "Independent fuel claimant".into(),
            fleet: None,
            home_port: Some(61),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.equipment.train_stockpiles.fill(10000);
    aoww_core::testkit::scenarios::supply(&mut w);
    // Explicit current local supply is a fuel-flow input, not a cached receipt.
    w.supply.fill(1000);
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_ratio.fill(1000);
    (w, fleet, ship)
}
fn bits_batch(w: &World, rows: &[Division]) -> Vec<(u32, u64, u64)> {
    let mut models = std::collections::HashMap::new();
    let mut enabled = BTreeMap::new();
    rows.iter()
        .filter(|d| d.strength > 0 && w.alive[d.owner.index()] && !division_in_airborne_transit(w, d.id))
        .map(|d| {
            (
                d.id,
                division_base_fuel_hour_with_models(w, d, &mut models, &mut enabled, None).to_bits(),
                crate::sim::unit_fuel::activity::division_fuel_activity(w, d).to_bits(),
            )
        })
        .collect()
}
fn assert_requests(w: &World, reachable: &[bool], pool: &rayon::ThreadPool) {
    let expected = unit_fuel_requests_mode(w, false, reachable, false);
    let actual = pool.install(|| unit_fuel_requests(w, false, reachable));
    assert_eq!(actual, expected, "all integer Request fields and sorted tie order");
    let at_sea = w.logistics.transit.sailings.iter().map(|s| s.division).collect();
    let serial = division_fuel_request_batch(w, &w.divisions, reachable, &at_sea);
    let parallel = pool.install(|| division_fuel_requests(w, reachable, &at_sea, true));
    assert_eq!(parallel, serial, "original division Vec order before global Request sort");
    use rayon::prelude::*;
    let chunks: Vec<Vec<_>> = pool.install(|| w.divisions.par_chunks(DIVISION_FUEL_CHUNK).map(|rows| bits_batch(w, rows)).collect());
    assert_eq!(
        chunks.into_iter().flatten().collect::<Vec<_>>(),
        bits_batch(w, &w.divisions),
        "full f64 base/activity bits across private-cache boundaries"
    );
}
#[test]
fn combined_land_and_fleet_requests_preserve_warm_hits_misses_and_reordered_rows() {
    use aoww_sim_land::unit_fuel::{requests::unit_fuel_requests_with_ports_mode, types::UnitFuelDayCache};
    let (mut w, _, _) = fixture(600);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for _ in 1..96 {
        let id = w.naval.fleet_registry.next_fleet_id;
        w.naval.fleet_registry.next_fleet_id += 1;
        w.naval.fleet_registry.fleets.push(Fleet { id, ..w.naval.fleet_registry.fleets[0].clone() });
    }
    let mut reach = vec![true; w.controller.len()];
    let mut cache = UnitFuelDayCache::default();
    for step in 0..3 {
        if step == 1 {
            w.naval.fleet_registry.fleets.reverse();
            w.naval.fleet_registry.fleets[3].screens += 2;
            w.divisions[7].strength /= 2;
            reach[61] = false;
        } else if step == 2 {
            reach[61] = true;
            w.divisions.reverse();
        }
        let build = |parallel, cache: &mut UnitFuelDayCache| {
            unit_fuel_requests_with_ports_mode(
                &w,
                aoww_core::sim::land_rules(),
                false,
                &reach,
                parallel,
                |f| Some(f.base_prov),
                None,
                cache,
            )
        };
        let expected = build(false, &mut UnitFuelDayCache::default());
        let actual = pool.install(|| build(true, &mut cache));
        assert_eq!(cache.fleet_bases.len(), 96);
        assert!(actual.iter().any(|r| r.key.0 == 1));
        assert_eq!(actual, expected);
    }
}

#[test]
fn unit_fuel_parallel_requests_order_bits_sailing_airborne_empty_and_navy_only() {
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let (mut w, _, _) = fixture(DIVISION_FUEL_CHUNK * 2 + 3);
    let mut reach = vec![true; w.controller.len()];
    // Unsorted IDs make raw Vec order a real pre-sort requirement.
    w.divisions.reverse();
    assert_requests(&w, &reach, &eight);
    assert_requests(&w, &reach, &one);
    reach[61] = false;
    assert_requests(&w, &reach, &eight);
    reach[61] = true;
    let id = w.divisions[0].id;
    // Query-only stale sailing witness, exactly the existing identity predicate.
    w.logistics.transit.sailings.push(Sailing { division: id, owner: 1, target: 67, arrive_day: 0, convoys: 1 });
    w.logistics.transit.sailings.push(w.logistics.transit.sailings[0]);
    assert_requests(&w, &reach, &eight);
    let row = unit_fuel_requests(&w, false, &reach).into_iter().find(|r| r.key == (0, 0, id)).unwrap();
    assert_eq!(row.refill, 0);
    w.logistics.transit.sailings.clear();
    assert_requests(&w, &reach, &eight);
    // Predicate-only off-map transit; this intentionally incomplete actor is
    // not serialized as if it were a valid complete airborne flight fixture.
    w.air.airborne_runtime.flights.push(aoww_sim_naval_air::airborne_flight::AirborneFlight {
        division: id,
        wings: vec![aoww_sim_naval_air::airborne_flight::AirborneWing { phase: 1, ..Default::default() }],
        ..Default::default()
    });
    assert_requests(&w, &reach, &eight);
    assert!(!unit_fuel_requests(&w, false, &reach).iter().any(|r| r.key == (0, 0, id)));
    w.air.airborne_runtime.flights.clear();
    w.divisions[0].strength = 0;
    assert_requests(&w, &reach, &eight);
    // A navy-only batch must not even evaluate malformed division owners.
    w.divisions[0].owner = aoww_types::CountryId(u16::MAX);
    let expected = unit_fuel_requests_mode(&w, true, &reach, false);
    assert_eq!(eight.install(|| unit_fuel_requests(&w, true, &reach)), expected);
    assert!(expected.iter().all(|r| r.key.0 == 1));
    w.divisions.clear();
    assert_requests(&w, &reach, &eight);
    w.naval.fleet_registry.fleets.clear();
    assert!(eight.install(|| unit_fuel_requests(&w, false, &reach)).is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn unit_fuel_parallel_requests_native_equipment_private_caches_exact_bits() {
    let (w, _) = crate::testkit::real_world(WarMode::None).expect("requires installed game data");
    assert!(w.divisions.len() > DIVISION_FUEL_CHUNK);
    assert!(!w.st.equipment.is_empty() && !w.st.unit_data.sub_units.is_empty());
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let reach = vec![true; w.controller.len()];
    let before = crate::sim::world_day::checksum(&w);
    assert_requests(&w, &reach, &eight);
    assert_requests(&w, &reach, &one);
    assert!(unit_fuel_requests_mode(&w, false, &reach, false).iter().any(|r| r.key.0 == 0 && r.capacity > 0));
    assert_eq!(crate::sim::world_day::checksum(&w), before, "request construction does not mutate native state");
}
fn full_save(w: &World) -> Vec<u8> {
    let path = crate::testkit::TempSave::new("fuel-request-parallel");
    crate::sim::save_state::save_to(w, &path).unwrap();
    crate::save::read(&path).unwrap()
}
fn actual_reload(w: &World) -> World {
    let bytes = full_save(w);
    let mut back = w.clone();
    crate::testkit::load_complete(&mut back, bytes.clone()).expect("complete current Header reader validates fuel fixture");
    assert_eq!(full_save(&back), bytes);
    assert_eq!(crate::sim::world_day::checksum(&back), crate::sim::world_day::checksum(w));
    back
}
fn assert_world(a: &World, b: &World) {
    assert_eq!(crate::sim::world_day::checksum(a), crate::sim::world_day::checksum(b));
    assert_eq!(crate::testkit::world_bytes(a), crate::testkit::world_bytes(b));
    assert_eq!(full_save(a), full_save(b));
    assert_eq!(a.logistics.unit_fuel_buffers, b.logistics.unit_fuel_buffers);
    assert_eq!(a.logistics.repair_ship_fuel, b.logistics.repair_ship_fuel);
    assert_eq!(a.logistics.unit_fuel_last_hour, b.logistics.unit_fuel_last_hour);
    assert_eq!(a.pools.fuel, b.pools.fuel);
    assert_eq!(a.air.fuel_carry, b.air.fuel_carry);
}
fn conserved(w: &World) -> u128 {
    let national =
        (0..w.st.n_countries).map(|c| aoww_logistics::fuel::national_available(w.pools.fuel[c], w.air.fuel_carry[c]) as u128).sum::<u128>();
    let mut physical = national;
    for b in &w.logistics.unit_fuel_buffers {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.lost_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
        );
        physical += b.stored_micro as u128 + b.consumed_micro as u128 + b.lost_micro as u128;
    }
    for b in &w.logistics.repair_ship_fuel {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.lost_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
        );
        physical += b.stored_micro as u128 + b.consumed_micro as u128 + b.lost_micro as u128;
    }
    physical
}
#[test]
fn unit_fuel_parallel_full_receipts_repair_append_ties_header_and_continuation() {
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let (original, fleet, ship) = fixture(DIVISION_FUEL_CHUNK + 1);
    for shortage in [true, false] {
        let mut w = original.clone();
        if shortage {
            w.pools.fuel.fill(0);
            w.pools.fuel[0] = 1;
            w.air.fuel_carry[0] = 999999;
        }
        let mut serial = actual_reload(&w);
        assert_world(&w, &serial);
        let initial = conserved(&serial);
        let reach = vec![true; serial.controller.len()];
        let ordinary = unit_fuel_requests_mode(&serial, false, &reach, false);
        assert_eq!(ordinary.len(), serial.divisions.len() + 1);
        assert!(ordinary.iter().all(|r| r.capacity == MICRO && r.refill == MICRO), "equal ordinary refill claim fixture");
        let mut repair_preview = serial.clone();
        let repair_claims = repair_ship_fuel_requests(&mut repair_preview, &reach);
        assert_eq!(repair_claims.len(), 1);
        assert_eq!(repair_claims[0].1, MICRO, "repair is the same equal refill claim");
        let mut a = serial.clone();
        let mut b = serial.clone();
        one.install(|| prepare_unit_fuel_hour_with_reach_mode(&mut serial, 0, &reach, false));
        one.install(|| aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut a, 0, &reach));
        eight.install(|| aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut b, 0, &reach));
        assert_world(&serial, &a);
        assert_world(&a, &b);
        assert_eq!(conserved(&a), initial);
        let first = a.divisions.iter().map(|d| d.id).min().unwrap();
        let army = a.logistics.unit_fuel_buffers.iter().find(|r| r.branch == 0 && r.id == first).unwrap();
        let navy = a.logistics.unit_fuel_buffers.iter().find(|r| r.branch == 1 && r.id == fleet).unwrap();
        let repair = a.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap();
        assert!(army.capacity_micro > 0 && navy.capacity_micro > 0 && repair.capacity_micro > 0);
        if shortage {
            // All equal 1-oil refill claims: ordinary sorted requests precede
            // repair append, even when the physical ship ID is numerically lower.
            assert_eq!(army.transferred_micro, 1);
            assert_eq!(army.consumed_micro, 1);
            assert_eq!(navy.transferred_micro, 0);
            assert_eq!(repair.transferred_micro, 0);
        } else {
            assert!(army.consumed_micro > 0 && navy.transferred_micro > 0 && repair.transferred_micro > 0);
        }
        let mut loaded = actual_reload(&a);
        let unchanged = full_save(&a);
        eight.install(|| aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut a, 0, &reach));
        assert_eq!(full_save(&a), unchanged);
        one.install(|| prepare_unit_fuel_hour_with_reach_mode(&mut serial, 1, &reach, false));
        one.install(|| aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut a, 1, &reach));
        eight.install(|| aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut b, 1, &reach));
        eight.install(|| aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut loaded, 1, &reach));
        assert_world(&serial, &a);
        assert_world(&a, &b);
        assert_world(&a, &loaded);
        assert_eq!(conserved(&a), initial);
        let _ = actual_reload(&loaded);
    }
}
#[test]
fn division_fuel_ratios_are_the_same_for_any_thread_count_and_chunk_boundary() {
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let (mut w, _, _) = fixture(DIVISION_FUEL_CHUNK * 2 + 3);
    // Unsorted ids and a dead division make both the order and the filter observable.
    w.divisions.reverse();
    w.divisions[5].strength = 0;
    let reference = |w: &World| {
        let mut rows = division_fuel_ratio_batch(w, &w.divisions);
        rows.sort_unstable();
        rows
    };
    // Divisions without a fuel buffer yet take the equipment-derived path.
    let unbuffered = reference(&w);
    assert_eq!(one.install(|| aoww_core::testkit::logistics::division_fuel_ratios(&w)), unbuffered);
    assert_eq!(eight.install(|| aoww_core::testkit::logistics::division_fuel_ratios(&w)), unbuffered);
    assert_eq!(unbuffered.len(), w.divisions.len() - 1, "the dead division is left out");
    // After an hourly preparation every division has a buffer and takes the recorded-ratio path.
    let reach = vec![true; w.controller.len()];
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 1, &reach);
    let buffered = reference(&w);
    assert_eq!(one.install(|| aoww_core::testkit::logistics::division_fuel_ratios(&w)), buffered);
    assert_eq!(eight.install(|| aoww_core::testkit::logistics::division_fuel_ratios(&w)), buffered);
    // Hints must survive a shifted fuel ledger and a reordered roster, without
    // treating the dead slot as a live row or inheriting another unit's fuel.
    let mut cache = crate::sim::unit_fuel::UnitFuelDayCache::default();
    for (i, b) in w.logistics.unit_fuel_buffers.iter_mut().enumerate() {
        b.capacity_micro = 10000;
        b.stored_micro = if i % 2 == 0 { 0 } else { 10000 };
    }
    for step in 0..4 {
        if step == 1 {
            w.divisions.rotate_left(1);
        }
        if step == 2 {
            w.logistics.unit_fuel_buffers.remove(0);
        }
        if step == 3 {
            w.divisions[0].owner = CountryId(1);
        }
        let expected = reference(&w);
        let actual = eight.install(|| aoww_core::sim::test_runtime::land_division_fuel_ratios_cached(&w, &mut cache));
        assert_eq!(actual.len(), w.divisions.len());
        for (d, row) in w.divisions.iter().zip(actual) {
            assert_eq!(row, expected.binary_search_by_key(&d.id, |r| r.0).ok().map(|i| expected[i].1));
        }
    }
}

#[test]
fn unbuffered_division_ratios_revalidate_the_request_cache_within_an_hour() {
    let (mut w, _, _) = fixture(DIVISION_FUEL_CHUNK + 3);
    let id = w.divisions[0].id;
    let mut cache = crate::sim::unit_fuel::UnitFuelDayCache::default();
    let reach = vec![true; w.controller.len()];
    let mut observed = Vec::new();
    for hour in 1..=5 {
        aoww_core::sim::test_runtime::prepare_unit_fuel_hour_with_reach_cached(&mut w, hour, &reach, &mut cache);
        assert!(cache.div_bases.contains_key(&id));
        w.logistics.unit_fuel_buffers.clear();
        let check = |w: &World, cache: &mut crate::sim::unit_fuel::UnitFuelDayCache| {
            let rows = aoww_core::sim::test_runtime::land_division_fuel_ratios_cached(w, cache);
            assert_eq!(rows.len(), w.divisions.len());
            let mut actual: Vec<_> = w.divisions.iter().zip(rows).filter_map(|(d, ratio)| ratio.map(|r| (d.id, r))).collect();
            actual.sort_unstable();
            assert_eq!(actual, aoww_core::testkit::logistics::division_fuel_ratios(w));
            actual.into_iter().find(|&(key, _)| key == id).unwrap().1
        };
        observed.push(check(&w, &mut cache));
        match hour {
            1 => {
                let deficit = w.equipment.equipment_deficits.entry(id).or_default();
                deficit.division = id;
                deficit.strength = w.divisions[0].strength;
                deficit.missing[3] = 32;
            }
            2 => w.countries.country_mods[0].army_fuel_consumption = -1.0,
            3 => {
                w.countries.country_mods[0].army_fuel_consumption = 0.0;
                w.equipment.equipment_deficits.remove(&id);
                w.divisions[0].strength /= 2;
            }
            4 => {
                w.divisions[0].kind = DivisionKind::Infantry;
                w.divisions[0].template_id = 0;
            }
            _ => w.divisions.reverse(),
        }
        observed.push(check(&w, &mut cache));
    }
    assert!(observed.contains(&0) && observed.contains(&1000), "expected both fuel outcomes, got {observed:?}");
}

#[test]
fn navigation_fuel_matches_ordered_single_fleet_payments_and_same_hour_upgrades() {
    use aoww_core::sim::test_runtime::settle_naval_fuel_hour;
    use aoww_core::sim::test_runtime::settle_navigation_fuel;
    use std::collections::BTreeSet;

    let (mut initial, _, _) = fixture(0);
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut initial.st).defines).supply_routing;
    rules.navy_hold_mission_movement_cost = 1.0;
    rules.navy_on_base_fuel_cost = 0.1;
    // Include the anonymous fleet from the fixture and several uneven
    // groups of real ships with gaps in the available lineup.
    for i in 0..137 {
        let id = initial.naval.fleet_registry.next_fleet_id;
        initial.naval.fleet_registry.next_fleet_id += 1;
        let runtime = initial.naval.runtime.create_fleet(0, format!("group {i}"), Some(61));
        initial.naval.fleets.insert(id, runtime);
        let screens = 1 + i % 5;
        initial.naval.fleet_registry.fleets.push(Fleet {
            id,
            owner: 0,
            base_prov: 61,
            mission: NavalMission::Hold,
            screens,
            ..Default::default()
        });
        for j in 0..screens {
            let ship = initial
                .naval
                .runtime
                .register(ShipDraft {
                    owner: 0,
                    class: "destroyer".into(),
                    role: ShipRole::Screen,
                    hull: "request_fuel_hull".into(),
                    variant: None,
                    name: format!("named {i} {j}"),
                    fleet: Some(runtime),
                    home_port: Some(61),
                    hp: 100.0,
                    hp_max: 100.0,
                    experience: 0.0,
                    pride: false,
                })
                .unwrap();
            if j == 1 && i % 7 == 0 {
                initial.naval.runtime.set_dockyard_unavailable(0, ship, true).unwrap();
            }
            initial.pools.ships[0] += 1;
        }
    }
    initial.naval.fleet_registry.fleets.reverse();
    let reach = vec![true; initial.controller.len()];
    prepare_unit_fuel_hour_with_reach_mode(&mut initial, 0, &reach, false);
    let total = conserved(&initial);
    // Include gaps in the activity ledger even when the current fleet
    // skips a docked ship. The scalar reference performs a fresh lookup
    // for every payment and never assumes adjacent IDs or indices.
    use crate::naval_ship_runtime::ShipStatus;
    use aoww_core::sim::test_runtime::CORE_LAND_HOST;
    use aoww_core::testkit::scenarios::naval_ship_base_fuel_hour;
    use aoww_sim_land::unit_fuel::activity::pay_naval_fuel_activity;
    let mut named = BTreeMap::new();
    for f in &initial.naval.fleet_registry.fleets {
        let Some(&runtime) = initial.naval.fleets.get(&f.id) else { continue };
        let members = initial
            .naval
            .runtime
            .fleet_active_ships(runtime)
            .map(|s| (s.id.0, s.status == ShipStatus::Available, naval_ship_base_fuel_hour(&initial, s)))
            .collect::<Vec<_>>();
        named.insert(f.id, members);
    }
    for (&fleet, ships) in &named {
        for &(id, available, base) in ships {
            if !available || id % 5 == 0 {
                pay_naval_fuel_activity(&mut initial, 1, CountryId(0), id, Some(fleet), 0, base, 0.0);
            }
        }
    }
    let mut scalar = initial.clone();
    let mut reference = initial.clone();
    let mut cases: Vec<_> = [1, 8].map(|n| (rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap(), initial.clone())).into();
    let fleets = initial.naval.fleet_registry.fleets.clone();
    let moved = fleets.iter().filter(|f| f.id % 2 == 0).map(|f| f.id).collect::<BTreeSet<_>>();
    for (hour, sailed) in [(1, &BTreeSet::new()), (1, &moved), (1, &moved), (2, &moved), (1, &moved)] {
        for row in &fleets {
            let sailed = sailed.contains(&row.id);
            settle_naval_fuel_hour(&mut reference, row, hour, sailed);
            if let Some(members) = named.get(&row.id) {
                let rate = aoww_sim_land::unit_fuel::activity::naval_fuel_activity_rate(&scalar, &CORE_LAND_HOST, row, hour, sailed, false);
                for &(id, available, base) in members {
                    if available {
                        pay_naval_fuel_activity(&mut scalar, 1, CountryId(row.owner), id, Some(row.id), hour, base, rate);
                    }
                }
            } else {
                settle_naval_fuel_hour(&mut scalar, row, hour, sailed);
            }
        }
        assert_world(&scalar, &reference);
        for (pool, w) in &mut cases {
            pool.install(|| settle_navigation_fuel(w, hour, sailed));
            assert_world(w, &reference);
            assert_eq!(conserved(w), total);
        }
    }
    assert!(reference.naval.fuel_activity.len() > 300);
    assert!(reference.logistics.unit_fuel_buffers.iter().any(|b| b.consumed_micro > 0));
}

#[test]
fn parallel_national_fuel_plans_keep_repair_priority_and_separate_balances() {
    aoww_core::script::test_runtime::audit_count("test", "national_fuel_plans");
    let (mut serial, _, _) = fixture(2048);
    serial.controller[6] = CountryId(1);
    for _ in 0..2048 {
        let mut d = aoww_core::testkit::equipment::new_division(&mut serial, CountryId(1), 6, DivisionKind::Armor, 2);
        d.order = 18;
        d.next = 18;
        d.manual = true;
        serial.divisions.push(d);
    }
    serial.pools.fuel[0] = 1;
    serial.air.fuel_carry[0] = 999999;
    serial.pools.fuel[1] = 5000;
    let reach = vec![true; serial.controller.len()];
    let before = conserved(&serial);
    let mut parallel = serial.clone();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| prepare_unit_fuel_hour_with_reach_mode(&mut serial, 0, &reach, false));
    eight.install(|| prepare_unit_fuel_hour_with_reach_mode(&mut parallel, 0, &reach, true));
    assert!(parallel.logistics.unit_fuel_buffers.len() >= 4096);
    assert_eq!(parallel.logistics.unit_fuel_buffers, serial.logistics.unit_fuel_buffers);
    assert_eq!(parallel.logistics.repair_ship_fuel, serial.logistics.repair_ship_fuel);
    assert_eq!(parallel.pools.fuel, serial.pools.fuel);
    assert_eq!(parallel.air.fuel_carry, serial.air.fuel_carry);
    assert_eq!(parallel.logistics.repair_ship_fuel[0].transferred_micro, 0);
    assert_eq!(parallel.pools.fuel[1], 5000 - 2048);
    assert_eq!(parallel.pools.fuel[0], 0);
    assert_eq!(conserved(&parallel), before);
}
