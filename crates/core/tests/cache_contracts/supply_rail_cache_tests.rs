//! Cold/oracle comparisons and same-hour cache invalidation tests.
use aoww_core::country_ai::BuildingKind;
use aoww_core::sim::CountryId;
use aoww_core::sim::{FULL, NONE, RAIL_NAVAL, WarMode};
use aoww_core::sim::{World, economy_rules, naval_air_rules};
use aoww_core::testkit::scenarios::loss_hub_trucks;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::raidable_convoys;
use aoww_core::testkit::scenarios::refresh_nuclear_supply_at;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::steps::normalize_for_save;
use aoww_save::Bin;
use aoww_sim_economy::supply::seeds::rail_capacity_land_with_capacities;
use aoww_sim_economy::supply_rail_cache::{RailInputs, RailInputsWorldExt, RailOutputs, RailOutputsWorldExt, solve};
use aoww_sim_naval_air::sea_supply::sea_supply_convoys;
use std::sync::Arc;
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let p = w.capital[0];
    let q = *w.st.map.neighbors(p.index()).iter().find(|&&q| w.controller[q as usize] == 0 && w.st.is_land(q as usize)).unwrap();
    Arc::make_mut(&mut w.st).hub[q as usize] = true;
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[p.raw(), q], 2));
    w
}
fn oracle(w: &World, caps: &[u32]) -> RailOutputs {
    static ONE: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    let input = RailInputs::capture(w, caps);
    ONE.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap()).install(|| solve(&input))
}
fn check(w: &mut World) {
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(w);
    let cold = oracle(w, &caps);
    rail_capacity_land_with_capacities(w, economy_rules(), &caps);
    cold.assert_world(w);
}
#[test]
fn rail_exact_cache_restores_all_land_outputs_after_sea_projection_pollution() {
    let mut w = fixture();
    check(&mut w);
    let misses = w.logistics.supply_rail_cache.counts.misses;
    let hits = w.logistics.supply_rail_cache.counts.hits;
    // Sea projection legitimately changes the live arrays. They are outputs,
    // never part of this raw solve key. A hit must restore rather than return.
    w.logistics.hub_supply.fill(123.5);
    w.logistics.rail_connected.fill(RAIL_NAVAL);
    w.logistics.train_need.fill(42.25);
    check(&mut w);
    assert_eq!(w.logistics.supply_rail_cache.counts.misses, misses);
    assert_eq!(w.logistics.supply_rail_cache.counts.hits, hits + 1);
    assert!(w.logistics.rail_connected.iter().any(|&k| k != RAIL_NAVAL));
}
#[test]
fn rail_exact_cache_same_hour_inputs_and_rules_invalidate_without_date_gate() {
    let mut w = fixture();
    w.event_queue.script_military_hour = Some(7);
    check(&mut w);
    macro_rules! changed{($body:block)=>{{let misses=w.logistics.supply_rail_cache.counts.misses;$body check(&mut w);assert_eq!(w.logistics.supply_rail_cache.counts.misses,misses+1);assert_eq!(aoww_world::military_hour(&w),7);}};}
    changed!({
        w.equipment.train_stockpiles[0] += 1;
    });
    changed!({
        w.logistics.railway_damage[0] = w.logistics.railway_damage[0].wrapping_add(1);
    });
    changed!({
        w.logistics.railway_levels[0] = w.logistics.railway_levels[0].wrapping_add(1);
    });
    let p = w.capital[0].index();
    changed!({
        w.logistics.railway_conversion_cooldown[p] = 1;
    });
    changed!({
        w.logistics.railway_conversion_cooldown[p] = 0;
    });
    changed!({
        w.logistics.hub_motorization_owner[p] = if w.logistics.hub_motorization_owner[p] == NONE { 0 } else { NONE };
    });
    changed!({
        w.diplomacy.factions.leader[0] = Some(0);
    });
    changed!({
        w.diplomacy.subjects.overlord[1] = Some(0);
    });
    changed!({
        w.alive[1] = !w.alive[1];
    });
    changed!({
        w.controller[p] = aoww_types::CountryId(1);
    });
    changed!({
        w.controller[p] = aoww_types::CountryId(0);
    });
    macro_rules! rule {
        ($field:ident) => {
            changed!({
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).$field += 0.125;
            });
        };
    }
    rule!(railway_base_flow);
    rule!(railway_flow_per_level);
    rule!(railway_flow_penalty_per_damaged);
    rule!(railway_min_flow);
    rule!(node_initial_supply_flow);
    rule!(node_flow_bonus_per_rail_level);
    rule!(supply_points_per_train);
    rule!(num_railways_train_factor);
    rule!(min_train_requirement);
    rule!(min_train_supply_factor);
    changed!({
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).max_railway_level += 1;
    });
    // Base capacity is a separate actual input, not a factory/day epoch.
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let mut other = caps.clone();
    other[0] = other[0].saturating_add(1);
    let cold = oracle(&w, &other);
    let misses = w.logistics.supply_rail_cache.counts.misses;
    rail_capacity_land_with_capacities(&mut w, economy_rules(), &other);
    cold.assert_world(&w);
    assert_eq!(w.logistics.supply_rail_cache.counts.misses, misses + 1);
}
#[test]
fn rail_exact_cache_in_place_capital_neighbors_working_buildings_and_trucks() {
    let mut w = fixture();
    check(&mut w);
    let p = w.capital[0].index();
    let misses = w.logistics.supply_rail_cache.counts.misses;
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    let a = map.adj_start[p] as usize;
    let b = map.adj_start[p + 1] as usize;
    assert!(b - a > 1);
    map.adj[a..b].reverse();
    check(&mut w);
    assert_eq!(w.logistics.supply_rail_cache.counts.misses, misses + 1);
    let misses = w.logistics.supply_rail_cache.counts.misses;
    Arc::make_mut(&mut w.st).naval_bases[p] = 3;
    check(&mut w);
    assert_eq!(w.logistics.supply_rail_cache.counts.misses, misses + 1);
    let misses = w.logistics.supply_rail_cache.counts.misses;
    let old = w.st.hub[p];
    Arc::make_mut(&mut w.st).hub[p] = !old;
    check(&mut w);
    assert_eq!(w.logistics.supply_rail_cache.counts.misses, misses + 1);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.supply_hub_full_motorization_truck_cost = 100.0;
    d.supply_hub_full_motorization_bonus = 2.0;
    w.logistics.hub_motorization[p] = 2;
    w.logistics.hub_motorization_owner[p] = 0;
    w.logistics.hub_truck_allocations.push(aoww_logistics::trucks::HubTruckAllocation {
        province: p as u32,
        owner: 0,
        held: 100,
        ..Default::default()
    });
    w.logistics.hub_truck_allocations.sort_by_key(|v| v.province);
    check(&mut w);
    let misses = w.logistics.supply_rail_cache.counts.misses;
    assert_eq!(loss_hub_trucks(&mut w, p as u32, 1), 1);
    check(&mut w);
    assert_eq!(w.logistics.supply_rail_cache.counts.misses, misses + 1);
    // Same number of underlying records, different computed working port level.
    let state = w.st.states.iter().position(|s| s.provinces.contains(&(p as u32))).unwrap() as u32;
    w.strategic.nuclear_building_damage.push(aoww_core::sim::nuclear_strikes::NuclearBuildingDamage {
        state,
        province: p as u32,
        kind: BuildingKind::NavalBase,
        levels: 1,
    });
    check(&mut w);
}
#[test]
fn rail_exact_cache_single_thread_oracle_matches_parallel_cold_solver() {
    let w = fixture();
    let input = RailInputs::capture(&w, &aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w));
    let one = oracle(&w, &input.capital_capacity);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let many = pool.install(|| solve(&input));
    assert_eq!(
        one.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        many.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(
        one.train_need.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        many.train_need.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(one.rail_connected, many.rail_connected);
}
fn assert_whole(a: &World, b: &World) {
    assert_eq!(a.supply, b.supply);
    assert_eq!(a.logistics.supply_demand, b.logistics.supply_demand);
    assert_eq!(a.logistics.supply_ratio, b.logistics.supply_ratio);
    assert_eq!(a.logistics.rail_connected, b.logistics.rail_connected);
    assert_eq!(
        a.logistics.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        b.logistics.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(
        a.logistics.train_need.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        b.logistics.train_need.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
}
#[test]
fn rail_exact_cache_full_refresh_keeps_epoch_fairness_air_drop_and_live_demand() {
    let mut warm = fixture();
    let mut cold = warm.clone();
    let p = warm.capital[0];
    let unit = warm.divisions.iter().find(|d| d.owner == 0).unwrap().id;
    for w in [&mut warm, &mut cold] {
        let d = w.divisions.iter_mut().find(|d| d.id == unit).unwrap();
        d.loc = p.raw();
        d.strength = FULL;
        w.air.supply_drops.push(aoww_world::state::air_transport::AirSupplyDrop {
            wing: 999,
            owner: 0,
            province: p.raw(),
            dropped_hour: 0,
            expires_hour: 8,
            supply: 7,
        });
    }
    for hour in [7, 7, 8, 9] {
        if hour == 9 {
            for w in [&mut warm, &mut cold] {
                w.divisions.iter_mut().find(|d| d.id == unit).unwrap().strength = 0;
            }
        }
        let epoch = warm.logistics.fuel_reach_epoch;
        cold.logistics.supply_rail_cache = Default::default();
        refresh_nuclear_supply_at(&mut warm, hour);
        refresh_nuclear_supply_at(&mut cold, hour);
        assert_eq!(warm.logistics.fuel_reach_epoch, epoch.wrapping_add(1));
        assert_whole(&warm, &cold);
    }
    assert!(warm.logistics.supply_rail_cache.counts.hits > 0, "demand/air expiry do not invalidate pure rail input");
}
#[test]
fn rail_exact_cache_clone_save_load_and_direct_reader_have_no_persistent_cache() {
    let mut w = fixture();
    check(&mut w);
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(!w.logistics.supply_rail_cache.is_empty());
    assert!(w.clone().logistics.supply_rail_cache.is_empty());
    check(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    let path = aoww_core::testkit::TempSave::new("rail-cache");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let complete = aoww_core::save::read(&path).unwrap();
    assert!(aoww_core::testkit::load_complete(&mut w, Vec::new()).is_err());
    assert!(!w.logistics.supply_rail_cache.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    aoww_core::testkit::load_complete(&mut w, complete).unwrap();
    // Complete load rebuilds rail-derived arrays and may warm the cache in that
    // rebuild. The load contract below explicitly clears it after rebuilding.
    assert!(w.logistics.supply_rail_cache.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    check(&mut w);
    let mut reader = Bin::reader(before);
    aoww_core::testkit::steps::state_all(&mut w, &mut reader);
    reader.done().unwrap();
    assert!(w.logistics.supply_rail_cache.is_empty());
}
#[test]
fn rail_exact_cache_keeps_funded_sea_live_after_convoys_change_same_hour() {
    fn add_convoys(w: &mut World, amount: i32) {
        let text = format!("add_convoys = {amount}");
        let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&text).0, &Default::default());
        aoww_core::script::effect_dispatch::run_effects(w, &script, 0);
    }
    fn complete_bytes(w: &World) -> Vec<u8> {
        let mut copy = w.clone();
        normalize_for_save(&mut copy);
        let mut bin = Bin::writer();
        bin.header(&mut aoww_core::testkit::steps::save_header(&copy));
        aoww_core::testkit::steps::state_all(&mut copy, &mut bin);
        bin.written().expect("complete sea fixture serializes")
    }
    fn assert_complete(a: &World, b: &World) {
        assert_whole(a, b);
        assert_eq!(complete_bytes(a), complete_bytes(b));
    }
    // Same bounded coastal topology as existing the sea-supply ledger test fixture;
    // no new production fixture helper or anonymous shipment bytes are forged.
    let (mut warm, _) = aoww_core::testkit::coastal_world(WarMode::None);
    warm.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut warm);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut warm);
    warm.naval.fleet_registry.fleets.clear();
    warm.air.wings.clear();
    warm.buildings.local_supply.fill(0);
    warm.capital[0] = aoww_types::ProvinceId(1);
    warm.pools.convoys[0] = 100;
    warm.equipment.train_stockpiles.fill(10000);
    warm.event_queue.script_military_hour = Some(7);
    let st = Arc::make_mut(&mut warm.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = vec![61, 62, 63];
    st.naval_bases[61] = 1;
    st.naval_bases[62] = 1;
    st.naval_bases[63] = 5;
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 20.0;
    d.railway_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut warm, &[1, 13, 25, 37, 49, 61, 62], 1));
    prepare_sea_supply(&mut warm);
    assert!(!warm.naval.sea_supply_shipments.is_empty());
    let mut cold = warm.clone();
    refresh_nuclear_supply_at(&mut warm, 7);
    refresh_nuclear_supply_at(&mut cold, 7);
    assert_complete(&warm, &cold);
    let first = warm.naval.sea_supply_funded.clone();
    assert!(!first.is_empty());
    // Repeat the exact same hour with funded voyages. A warm reuse must
    // match rebuilding both ground and sea allocations from scratch.
    cold.logistics.supply_network_cache = Default::default();
    refresh_nuclear_supply_at(&mut warm, 7);
    refresh_nuclear_supply_at(&mut cold, 7);
    assert_eq!(warm.naval.sea_supply_funded, first);
    assert_complete(&warm, &cold);
    let misses = warm.logistics.supply_rail_cache.counts.misses;
    let shipment_count = warm.naval.sea_supply_shipments.len();
    let reserved = i32::try_from(sea_supply_convoys(&warm, CountryId(0))).unwrap();
    assert!((1..=100).contains(&reserved));
    for w in [&mut warm, &mut cold] {
        // Remove only unallocated national reserves. Directly setting stock to
        // zero would leave the daily voyage reservations illegally overbooked.
        assert_eq!(raidable_convoys(w, CountryId(0), None), reserved);
        assert_eq!(aoww_sim_naval_air::naval_invasion::free_convoys(w, naval_air_rules(), CountryId(0)), i64::from(100 - reserved));
        add_convoys(w, -(100 - reserved));
        assert_eq!(w.pools.convoys[0], reserved);
    }
    assert_complete(&warm, &cold);
    for w in [&mut warm, &mut cold] {
        // The real loss transaction reduces both physical stock and each
        // allocated shipment, retaining the original nonempty voyage ledger.
        assert_eq!(sink_convoys(w, CountryId(0), reserved, None), reserved);
        assert_eq!(w.pools.convoys[0], 0);
        assert_eq!(w.naval.sea_supply_shipments.len(), shipment_count);
        assert!(w.naval.sea_supply_shipments.iter().filter(|s| s.owner == 0).all(|s| s.convoys == 0));
        assert_eq!(aoww_world::military_hour(w), 7);
    }
    assert_complete(&warm, &cold);
    cold.logistics.supply_rail_cache = Default::default();
    refresh_nuclear_supply_at(&mut warm, 7);
    refresh_nuclear_supply_at(&mut cold, 7);
    assert_complete(&warm, &cold);
    assert!(warm.naval.sea_supply_funded.is_empty());
    assert_eq!(warm.logistics.supply_rail_cache.counts.misses, misses, "convoys are downstream live inputs, not pure rail inputs");
    let sunk_shipments = warm.naval.sea_supply_shipments.clone();
    for w in [&mut warm, &mut cold] {
        add_convoys(w, 100);
        assert_eq!(w.pools.convoys[0], 100);
        assert_eq!(aoww_world::military_hour(w), 7);
        assert_eq!(w.naval.sea_supply_shipments, sunk_shipments);
        // A same-day preparation must not replace physically sunk convoys.
        assert_eq!(w.naval.sea_supply_day, w.day);
        prepare_sea_supply(w);
        assert_eq!(w.naval.sea_supply_shipments, sunk_shipments);
    }
    assert_complete(&warm, &cold);
    cold.logistics.supply_rail_cache = Default::default();
    refresh_nuclear_supply_at(&mut warm, 7);
    refresh_nuclear_supply_at(&mut cold, 7);
    assert_complete(&warm, &cold);
    assert!(warm.naval.sea_supply_funded.is_empty(), "restocking does not resurrect sunk daily voyages");
    assert_eq!(warm.logistics.supply_rail_cache.counts.misses, misses, "convoy loss and replacement stock do not change pure rail inputs");
}
