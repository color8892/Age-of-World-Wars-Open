//! Data-free unit tests for `supply/hourly.rs` invariants.

use aoww_core::sim::World;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_sim_economy::supply::hourly::active_air_drop_capacities;
use aoww_world::state::air_transport::AirSupplyDrop;
fn can_skip_hourly_supply_with_sea(w: &mut World, hour: u64) -> bool {
    aoww_sim_economy::supply::hourly::can_skip_hourly_supply_with_sea(w, aoww_core::sim::economy_rules(), hour)
}
use aoww_core::sim::{DivisionKind, WarMode};
use aoww_core::testkit::steps::refresh_hourly_supply_demand;
use aoww_types::{CountryId, ProvinceId};
use std::sync::Arc;

fn sea_hourly_fixture() -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    w.buildings.local_supply.fill(0);
    w.capital[0] = ProvinceId(1);
    w.pools.convoys[0] = 100;
    w.equipment.train_stockpiles.fill(10_000);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = vec![61, 62, 63, 64];
    for (p, level) in [(61, 1), (62, 1), (63, 5), (64, 5)] {
        st.naval_bases[p] = level;
    }
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61, 62], 1));
    prepare_sea_supply(&mut w);
    assert!(!w.naval.sea_supply_shipments.is_empty());
    w
}

#[test]
fn active_air_drop_capacities_filters_by_window_ally_and_saturates() {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    // Country 0 controls province 1; country 1 controls province 6.
    w.controller[1] = CountryId(0);
    w.controller[6] = CountryId(1);

    w.air.supply_drops = vec![
        // Active on own province 1 at hour 10.
        AirSupplyDrop { wing: 1, owner: 0, province: 1, dropped_hour: 5, expires_hour: 15, supply: 200 },
        // Second active drop on province 1 -> sums with first.
        AirSupplyDrop { wing: 2, owner: 0, province: 1, dropped_hour: 10, expires_hour: 11, supply: 350 },
        // Expired at hour 10 (half-open [dropped_hour, expires_hour)).
        AirSupplyDrop { wing: 3, owner: 0, province: 1, dropped_hour: 2, expires_hour: 10, supply: 999 },
        // Future drop not yet active at hour 10.
        AirSupplyDrop { wing: 4, owner: 0, province: 1, dropped_hour: 11, expires_hour: 20, supply: 999 },
        // Enemy/non-allied province 6 excluded.
        AirSupplyDrop { wing: 5, owner: 0, province: 6, dropped_hour: 5, expires_hour: 15, supply: 500 },
        // Saturation check on province 13.
        AirSupplyDrop { wing: 6, owner: 0, province: 13, dropped_hour: 5, expires_hour: 15, supply: i32::MAX - 10 },
        AirSupplyDrop { wing: 7, owner: 0, province: 13, dropped_hour: 5, expires_hour: 15, supply: 100 },
    ];

    assert_eq!(active_air_drop_capacities(&w, 10), vec![(1, 550), (13, i32::MAX)]);
}

#[test]
fn can_skip_hourly_supply_with_sea_populates_cache_and_detects_invalidation() {
    let mut w = sea_hourly_fixture();
    assert!(!can_skip_hourly_supply_with_sea(&mut w, 1), "empty cache cannot skip");

    refresh_hourly_supply_demand(&mut w, 1);
    assert!(can_skip_hourly_supply_with_sea(&mut w, 1), "populated clean cache skips same hour");

    // Truck-wear source error forces recomputation.
    w.logistics.truck_wear.source_error = Some("invalid wear define".to_owned());
    assert!(!can_skip_hourly_supply_with_sea(&mut w, 1));
    w.logistics.truck_wear.source_error = None;
    assert!(can_skip_hourly_supply_with_sea(&mut w, 1));

    // Mutating supply invalidates the hourly clean check.
    let saved_supply = w.supply[1];
    w.supply[1] = saved_supply.wrapping_add(1);
    assert!(!can_skip_hourly_supply_with_sea(&mut w, 1));
    w.supply[1] = saved_supply;
    assert!(can_skip_hourly_supply_with_sea(&mut w, 1));

    // Adding a newly active air drop invalidates the hourly clean check.
    w.air.supply_drops.push(AirSupplyDrop { wing: 1, owner: 0, province: 1, dropped_hour: 1, expires_hour: 5, supply: 100 });
    assert!(!can_skip_hourly_supply_with_sea(&mut w, 1));
}

#[test]
fn refresh_hourly_supply_demand_recomputes_when_division_changes_demand() {
    let mut w = sea_hourly_fixture();
    refresh_hourly_supply_demand(&mut w, 0);
    assert_eq!(w.logistics.supply_demand[1], 0);

    // Adding a division at province 1 changes fill_supply_demand and triggers refresh.
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, 0);
    w.divisions.push(d);
    refresh_hourly_supply_demand(&mut w, 1);
    assert!(w.logistics.supply_demand[1] > 0, "new division demand is reflected after hourly refresh");
    assert!(can_skip_hourly_supply_with_sea(&mut w, 1), "cache is refreshed for the new demand");
}

#[test]
fn ground_drop_replay_matches_snapshot_at_each_boundary() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let host = aoww_core::sim::naval_air_rules();
    w.controller[1] = CountryId(0);
    w.logistics.supply_demand[1] = 75;
    let drop = AirSupplyDrop { wing: 1, owner: 0, province: 1, dropped_hour: 2, expires_hour: 5, supply: 40 };
    w.air.supply_drops = vec![drop.clone(), drop];
    for hour in [1, 2, 4, 5, 6] {
        w.supply[1] = 10;
        let previous = w.supply.clone();
        let demand = w.logistics.supply_demand.clone();
        aoww_sim_naval_air::air_transport::reapply_air_supply_drops(&mut w, host, hour, |i| demand[i]);
        let expected = std::mem::replace(&mut w.supply, previous);
        aoww_sim_naval_air::air_transport::reapply_ground_supply_drops(&mut w, host, hour);
        assert_eq!(w.supply, expected);
        assert_eq!(w.logistics.supply_demand, demand);
        if hour == 2 {
            assert_eq!(w.supply[1], 75);
        }
    }
}

#[test]
fn land_hourly_refresh_tracks_expired_drops_and_local_supply_even_when_demand_is_unchanged() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.divisions.clear();
    w.controller[1] = CountryId(0);
    w.capital.fill(ProvinceId(u32::MAX));
    w.buildings.local_supply.fill(0);
    Arc::make_mut(&mut w.st).hub.fill(false);
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, 0);
    w.divisions.push(d);
    w.logistics.supply_demand.fill(0);
    w.air.supply_drops = vec![AirSupplyDrop { wing: 1, owner: 0, province: 1, dropped_hour: 1, expires_hour: 2, supply: 10_000 }];
    let fuel = w.pools.fuel.clone();
    assert!(w.naval.sea_supply_shipments.is_empty());
    refresh_hourly_supply_demand(&mut w, 1);
    let demand = w.logistics.supply_demand[1];
    assert!(demand > 0);
    assert_eq!(w.supply[1], demand);
    assert_eq!(w.logistics.supply_ratio[1], 1000);
    refresh_hourly_supply_demand(&mut w, 2);
    assert_eq!(w.logistics.supply_demand[1], demand);
    assert_eq!(w.supply[1], 0, "expired air cargo cannot survive a clean demand hour");
    assert_eq!(w.logistics.supply_ratio[1], 0);
    w.buildings.local_supply[1] = demand;
    refresh_hourly_supply_demand(&mut w, 2);
    assert_eq!(w.supply[1], demand);
    assert_eq!(w.logistics.supply_ratio[1], 1000);
    w.buildings.local_supply[1] = 0;
    refresh_hourly_supply_demand(&mut w, 3);
    assert_eq!(w.supply[1], 0);
    assert_eq!(w.pools.fuel, fuel, "rebuilding supply must never debit a second sortie");
}

#[test]
fn last_shipment_removal_rebuilds_ground_projection_with_unchanged_demand() {
    let mut w = sea_hourly_fixture();
    refresh_hourly_supply_demand(&mut w, 1);
    assert!(!w.naval.sea_supply_funded.is_empty());
    w.naval.sea_supply_shipments.clear();
    w.naval.sea_supply_day = u32::MAX;
    let mut cold = w.clone();
    cold.logistics.supply_network_cache = Default::default();
    // A stale demand entry forces the reference through a full refresh.
    cold.logistics.supply_demand[1] = -1;
    refresh_hourly_supply_demand(&mut cold, 1);
    refresh_hourly_supply_demand(&mut w, 1);
    assert!(w.naval.sea_supply_funded.is_empty());
    assert_eq!(w.logistics.supply_demand, cold.logistics.supply_demand);
    assert_eq!(w.supply, cold.supply);
    assert_eq!(w.logistics.supply_ratio, cold.logistics.supply_ratio);
    assert_eq!(w.logistics.hub_supply, cold.logistics.hub_supply);
    assert_eq!(w.logistics.rail_connected, cold.logistics.rail_connected);
}

#[test]
fn hourly_against_cold_ground_after_airport_warmup_and_sea_changes() {
    let mut w = sea_hourly_fixture();
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 63, DivisionKind::Infantry, 0);
    d.strength = aoww_core::sim::FULL;
    w.divisions.push(d);
    let shipments = w.naval.sea_supply_shipments.clone();
    let day = w.naval.sea_supply_day;
    for tick in 0..24 {
        let hour = tick / 2;
        w.event_queue.script_military_hour = Some(hour);
        match tick {
            2 => w.air.supply_drops.push(AirSupplyDrop { wing: 1, owner: 0, province: 63, dropped_hour: 0, expires_hour: 4, supply: 50 }),
            3 => w.pools.convoys[0] = 101,
            4 => w.pools.convoys[0] = 100,
            6 => {
                w.naval.sea_supply_shipments.clear();
                w.naval.sea_supply_day = u32::MAX;
            }
            9 => w.buildings.local_supply[63] = 17,
            10 => w.divisions[0].loc = 64,
            11 => w.controller[63] = CountryId(1),
            12 => w.controller[63] = CountryId(0),
            13 => w.equipment.train_stockpiles.fill(0),
            14 => w.equipment.train_stockpiles.fill(10_000),
            15 => {
                w.naval.sea_supply_shipments.clone_from(&shipments);
                w.naval.sea_supply_day = day;
            }
            17 => w.logistics.supply_ratio[64] ^= 1,
            18 => w.logistics.supply_demand[64] = 0,
            19 => w.supply[64] = 0,
            20 => w.divisions[0].strength = 0,
            _ => {}
        }
        if tick % 3 == 0 {
            aoww_core::testkit::scenarios::refresh_airport_ground_supply(&mut w);
        }
        let mut cold = w.clone();
        cold.logistics.supply_network_cache = Default::default();
        cold.logistics.supply_rail_cache = Default::default();
        // The full reference rebuilds demand, land and sea, and reapplies existing drops.
        aoww_core::testkit::scenarios::refresh_nuclear_supply_at(&mut cold, hour);
        refresh_hourly_supply_demand(&mut w, hour);
        assert_eq!(w.supply, cold.supply, "supply at tick {tick}");
        assert_eq!(w.logistics.supply_demand, cold.logistics.supply_demand, "demand at tick {tick}");
        assert_eq!(w.logistics.supply_ratio, cold.logistics.supply_ratio, "ratio at tick {tick}");
        assert_eq!(w.naval.sea_supply_funded, cold.naval.sea_supply_funded, "sea deliveries at tick {tick}");
        assert_eq!(w.logistics.hub_supply, cold.logistics.hub_supply, "hub supply at tick {tick}");
        assert_eq!(w.logistics.rail_connected, cold.logistics.rail_connected, "rails at tick {tick}");
        assert!(aoww_core::testkit::world_bytes(&w) == aoww_core::testkit::world_bytes(&cold), "saved state at tick {tick}");
    }
}

#[test]
fn fuel_seeds_reuse_the_import_network_and_match_full_search_after_ledger_edits() {
    use aoww_core::testkit::scenarios::supply_seeds;
    use aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100;
    use aoww_sim_economy::supply::network::{sea_twin_network, supply_network};

    let mut w = sea_hourly_fixture();
    refresh_hourly_supply_demand(&mut w, 1);
    let host = aoww_core::sim::economy_rules();
    let caps = capital_supply_capacities100(&w);
    let base = w.logistics.supply_network_cache.ground_refresh.lock().unwrap().as_ref().unwrap().land_network.clone();
    assert_ne!(w.logistics.rail_connected, base.key.inputs.rail_connected);
    let projected = sea_twin_network(&w, host, &base, &caps);
    let mut cold = w.clone();
    cold.logistics.supply_network_cache = Default::default();
    assert_eq!(supply_seeds(&w), supply_seeds(&cold));
    assert!(Arc::ptr_eq(&projected, &supply_network(&w, host, &caps)), "the fuel pass must reuse the existing import graph");
    assert!(!w.naval.sea_supply_funded.is_empty());
    let (owner, port, amount) = w.naval.sea_supply_funded[0];
    // The caller can supply multiple roots for one port. The widest search
    // retains the first equal capacity and must not sum duplicates.
    w.naval.sea_supply_funded.reverse();
    for cap in [amount, amount.saturating_add(1), 1] {
        w.naval.sea_supply_funded.push((owner, port, cap));
        let mut cold = w.clone();
        cold.logistics.supply_network_cache = Default::default();
        assert_eq!(supply_seeds(&w), supply_seeds(&cold));
    }
    w.logistics.supply_disruption[port as usize] = 1;
    assert!(!Arc::ptr_eq(&projected, &supply_network(&w, host, &caps)), "same connectivity alone cannot prove a cache hit");
    let mut cold = w.clone();
    cold.logistics.supply_network_cache = Default::default();
    assert_eq!(supply_seeds(&w), supply_seeds(&cold));
}

#[test]
fn truck_presence_without_motorization_invalidates_on_arrival_and_removal() {
    use aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100;
    use aoww_sim_economy::supply::network::supply_network;
    use aoww_sim_economy::supply::network_cache::network_key_eq_world;
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let host = aoww_core::sim::economy_rules();
    let caps = capital_supply_capacities100(&w);
    let p = w.capital[0].index();
    w.logistics.hub_truck_allocations.clear();
    w.logistics.hub_motorization[p] = 0;
    let empty = supply_network(&w, host, &caps);
    let row = aoww_logistics::trucks::HubTruckAllocation { province: p as u32, owner: 0, held: 2, ..Default::default() };
    w.logistics.hub_truck_allocations.push(row);
    assert!(!network_key_eq_world(&empty.key, &w, &caps));
    let present = supply_network(&w, host, &caps);
    w.logistics.hub_truck_allocations[0].held = 1;
    assert!(network_key_eq_world(&present.key, &w, &caps));
    w.logistics.hub_truck_allocations.clear();
    assert!(!network_key_eq_world(&present.key, &w, &caps));
    assert!(network_key_eq_world(&empty.key, &w, &caps));
}

#[test]
fn supply_sites_track_held_capitals_construction_damage_and_rail_modes() {
    use aoww_country::ai::BuildingKind;
    use aoww_rules::supply::NoopProfiler;
    use aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100;
    use aoww_sim_economy::supply::network::supply_network;
    use aoww_sim_economy::supply::seeds::supply_seeds_for_land_owner;
    use aoww_world::state::logistics_runtime::LogisticsBuilding;
    use aoww_world::state::nuclear_strikes::NuclearBuildingDamage;
    use aoww_world::{RAIL_LAND, RAIL_NAVAL, RAIL_NONE, SOURCE_CAPITAL, SOURCE_HUB, SOURCE_NAVAL};

    let mut w = sea_hourly_fixture();
    let host = aoww_core::sim::economy_rules();
    let sites = |w: &World| {
        let network = supply_network(w, host, &capital_supply_capacities100(w));
        let expected: Vec<usize> = w
            .controller
            .iter()
            .enumerate()
            .filter_map(|(p, owner)| {
                let province = p as u32;
                let capital = w.capital.get(owner.index()) == Some(&ProvinceId(province));
                (owner != &CountryId::NONE
                    && (capital || aoww_world::supply_hub_level(w, province) > 0 || aoww_world::naval_base_level(w, province) > 0))
                    .then_some(p)
            })
            .collect();
        assert_eq!(&*network.source_provinces, &expected);
        network.source_provinces.clone()
    };
    let seeds = |w: &World, owner| {
        let rows = supply_seeds_for_land_owner::<NoopProfiler>(w, host, owner);
        assert!(rows.windows(2).all(|pair| pair[0].0 < pair[1].0));
        rows.into_iter().filter(|(p, _)| [1, 13, 25, 61].contains(p)).map(|(p, f)| (p, f.kind)).collect::<Vec<_>>()
    };
    for p in [1, 13, 25, 61] {
        w.controller[p] = CountryId(0);
        w.logistics.hub_supply[p] = 100.0;
        w.logistics.rail_connected[p] = RAIL_LAND;
    }
    w.logistics.rail_connected[1] = RAIL_NONE;
    w.logistics.rail_connected[61] = RAIL_NAVAL;
    let first = sites(&w);
    assert!(first.contains(&1) && first.contains(&61) && !first.contains(&13) && !first.contains(&25));
    w.logistics.logistics_buildings = vec![
        LogisticsBuilding { province: 13, hub_extra: 1, ..Default::default() },
        LogisticsBuilding { province: 25, naval_extra: 1, ..Default::default() },
    ];
    let built = sites(&w);
    assert!(built.contains(&13) && built.contains(&25));
    assert_eq!(seeds(&w, None), [(1, SOURCE_CAPITAL), (13, SOURCE_HUB), (25, SOURCE_NAVAL), (61, SOURCE_NAVAL)]);
    assert_eq!(seeds(&w, Some(0)), [(1, SOURCE_CAPITAL), (13, SOURCE_HUB), (25, SOURCE_NAVAL)]);
    w.strategic.nuclear_building_damage = vec![
        NuclearBuildingDamage { province: 13, kind: BuildingKind::SupplyHub, levels: 1, ..Default::default() },
        NuclearBuildingDamage { province: 25, kind: BuildingKind::NavalBase, levels: 1, ..Default::default() },
    ];
    assert_eq!(sites(&w), first);
    assert_eq!(seeds(&w, None), [(1, SOURCE_CAPITAL), (61, SOURCE_NAVAL)]);
    w.strategic.nuclear_building_damage.clear();
    assert_eq!(sites(&w), built);
    w.controller[1] = CountryId(1);
    assert!(!sites(&w).contains(&1));
    assert_eq!(seeds(&w, Some(0)), [(13, SOURCE_HUB), (25, SOURCE_NAVAL)]);
    w.controller[1] = CountryId(0);
    w.logistics.logistics_buildings.clear();
    assert_eq!(sites(&w), first);
}

#[test]
fn settled_supply_reuses_nonzero_credits_and_rejects_a_changed_ledger() {
    use aoww_logistics::fuel::SupplyFairnessCarry;
    use aoww_rules::supply::NoopProfiler;
    use aoww_sim_economy::supply::ground_refresh::try_refresh_ground_supply_at;
    let mut w = sea_hourly_fixture();
    w.naval.sea_supply_shipments.clear();
    w.naval.sea_supply_day = u32::MAX;
    w.naval.sea_supply_funded.clear();
    w.logistics.supply_network_cache = Default::default();
    w.logistics.supply_fairness_runtime = Default::default();
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_demand[1] = 1;
    w.controller[1] = CountryId(0);
    let credit = SupplyFairnessCarry { stage: 0, owner: 0, recipient: 1, source: 1, node: 1, micro: 320_000 };
    w.logistics.supply_fairness_runtime.0.carry = vec![credit.clone()];
    let project = |w: &mut World, hour| {
        w.event_queue.script_military_hour = Some(hour);
        try_refresh_ground_supply_at::<NoopProfiler>(w, aoww_core::sim::economy_rules(), hour).unwrap();
        w.logistics.supply_network_cache.ground_refresh.lock().unwrap().clone().unwrap()
    };
    let first = project(&mut w, 1);
    assert_eq!(first.domestic_allocation.delivered[1], 1);
    assert_eq!(w.logistics.supply_fairness_runtime.0.carry.as_slice(), std::slice::from_ref(&credit));
    let replay = |w: &mut World, hour| {
        let mut cold = w.clone();
        cold.logistics.supply_network_cache = Default::default();
        cold.logistics.supply_fairness_runtime.0.clear_cache();
        let a = project(w, hour);
        let b = project(&mut cold, hour);
        assert_eq!(a.domestic_allocation.delivered, b.domestic_allocation.delivered);
        assert_eq!(a.import_allocation, b.import_allocation);
        assert_eq!(w.logistics.supply_fairness_runtime.0.hour, Some(hour));
        assert_eq!(w.logistics.supply_fairness_runtime.0.baseline, cold.logistics.supply_fairness_runtime.0.baseline);
        assert_eq!(w.logistics.supply_fairness_runtime.0.carry, cold.logistics.supply_fairness_runtime.0.carry);
        assert!(aoww_core::testkit::world_bytes(w) == aoww_core::testkit::world_bytes(&cold), "hour {hour}");
        a
    };
    for h in [1, 2, 3, 3, 20] {
        assert!(Arc::ptr_eq(&first, &replay(&mut w, h)), "unchanged nonzero credit at hour {h}");
    }
    // Merely comparing empty/nonempty would retain the old fractional debt.
    w.logistics.supply_fairness_runtime.0.baseline[0].micro = -20_000;
    let changed = replay(&mut w, 20);
    assert!(!Arc::ptr_eq(&first, &changed));
    assert!(!Arc::ptr_eq(&first.domestic_allocation, &changed.domestic_allocation));
    assert_eq!(w.logistics.supply_fairness_runtime.0.carry[0].micro, -20_000);

    // An extra-stage entry is independent of domestic credit. A lost
    // import has no eligible source to keep it at the following settlement.
    w.logistics.supply_fairness_runtime.0.carry.push(SupplyFairnessCarry { stage: 1, ..credit });
    let extra = replay(&mut w, 21);
    assert!(!Arc::ptr_eq(&changed, &extra));
    assert!(Arc::ptr_eq(&changed.domestic_allocation, &extra.domestic_allocation));
    assert_eq!(w.logistics.supply_fairness_runtime.0.baseline.len(), 2);
    assert_eq!(w.logistics.supply_fairness_runtime.0.carry.len(), 1);
    assert!(Arc::ptr_eq(&extra, &replay(&mut w, 21)));
    let new = replay(&mut w, 22);
    assert!(!Arc::ptr_eq(&extra, &new));
    assert!(Arc::ptr_eq(&new, &replay(&mut w, 23)));
    w.logistics.supply_demand[1] += 1;
    assert!(!Arc::ptr_eq(&new, &replay(&mut w, 24)));
}

#[test]
fn network_shares_static_map_but_rechecks_controller_tracks_and_in_place_edits() {
    use aoww_sim_economy::supply::domestic_plan::{capital_supply_capacities100, supply_distribution_graph_with_capacities};
    use aoww_sim_economy::supply::network::supply_network;
    let mut w = sea_hourly_fixture();
    let host = aoww_core::sim::economy_rules();
    let caps = capital_supply_capacities100(&w);
    let initial = supply_network(&w, host, &caps);
    w.controller[1] = CountryId(if w.controller[1].raw() == 0 { 1 } else { 0 });
    let changed = supply_network(&w, host, &caps);
    assert!(Arc::ptr_eq(&initial.key.inputs.static_fields, &changed.key.inputs.static_fields));
    assert!(Arc::ptr_eq(&initial.source_candidates, &changed.source_candidates));
    assert!(initial.source_provinces.contains(&1));
    assert!(!changed.source_provinces.contains(&1), "an occupied capital without a hub cannot supply");
    assert_ne!(initial.graph.controller, changed.graph.controller);
    assert_eq!(*changed.graph, supply_distribution_graph_with_capacities(&w, host, &caps));
    w.logistics.railway_conversion_cooldown[1] = 2;
    let cooled = supply_network(&w, host, &caps);
    assert!(!Arc::ptr_eq(&changed.graph, &cooled.graph));
    let st = Arc::make_mut(&mut w.st);
    st.hub[1] = !st.hub[1];
    let rebuilt = supply_network(&w, host, &caps);
    assert!(!Arc::ptr_eq(&cooled.key.inputs.static_fields, &rebuilt.key.inputs.static_fields));
    assert!(!Arc::ptr_eq(&cooled.source_candidates, &rebuilt.source_candidates));
    assert!(rebuilt.source_provinces.contains(&1), "a new hub supplies the occupier");
    assert_eq!(*rebuilt.graph, supply_distribution_graph_with_capacities(&w, host, &caps));
}

#[test]
fn concurrent_hourly_validation_rejects_a_warm_projection_after_a_same_hour_move() {
    aoww_core::script::test_runtime::audit_count("test", "hourly_supply");
    let mut serial = sea_hourly_fixture();
    for _ in 0..1024 {
        let d = aoww_core::testkit::equipment::new_division(&mut serial, CountryId(0), 1, DivisionKind::Infantry, 0);
        serial.divisions.push(d);
    }
    let mut parallel = serial.clone();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for (hour, province) in [(0, 1), (0, 1), (0, 13), (1, 13), (1, 1)] {
        serial.divisions[0].loc = province;
        parallel.divisions[0].loc = province;
        one.install(|| refresh_hourly_supply_demand(&mut serial, hour));
        eight.install(|| refresh_hourly_supply_demand(&mut parallel, hour));
        assert_eq!(parallel.logistics.supply_demand, serial.logistics.supply_demand);
        assert_eq!(parallel.supply, serial.supply);
        assert_eq!(parallel.logistics.supply_ratio, serial.logistics.supply_ratio);
        assert_eq!(parallel.naval.sea_supply_funded, serial.naval.sea_supply_funded);
        assert_eq!(parallel.logistics.supply_demand[13] > 0, province == 13);
    }
}
