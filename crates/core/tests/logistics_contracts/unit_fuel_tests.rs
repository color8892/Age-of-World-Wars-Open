//! Fuel conservation, local disconnection, paused fleet mutations and saved clocks.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use aoww_core::naval_ship_runtime::{ShipDraft, ShipId, ShipRuntime};
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::RAIL_NONE;
use aoww_core::sim::Sailing;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::equipment_designs::grant_equipment_design;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::equipment_movement::division_movement_inputs;
use aoww_core::testkit::diplomacy::tick_civil_wars;
use aoww_core::testkit::logistics::current_domestic_supply_plan;
use aoww_core::testkit::logistics::unit_fuel_requests;
#[cfg(test)]
use aoww_core::testkit::logistics::unit_fuel_requests_with_ports;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::burn_fuel;
use aoww_core::testkit::scenarios::equipment_delivery_ratio;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::prepare_unit_fuel_at;
#[cfg(feature = "real-data-tests")]
use aoww_sim_land::support_companies::support_of;
use aoww_sim_land::unit_fuel::{DesignFuel, MICRO, UnitFuelBuffer, micro};
use aoww_sim_naval_air::naval_navigation::FleetNavigation;
use aoww_world::types::{Fleet, NavalMission};
use std::collections::BTreeMap;
use std::sync::Arc;

use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_inventory;

fn fixture() -> (World, u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.logistics.unit_fuel_buffers.clear();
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
    // Serve the one 2-point armoured consumer at the capital, but keep its
    // last-mile radius shorter than the five-hop isolation witness below.
    Arc::make_mut(&mut st.defines).capital_initial_supply_flow = 2.0;
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Armor, 2);
    d.order = 49;
    d.next = 49;
    d.manual = true;
    let id = d.id;
    w.divisions.push(d);
    let fleet = w.naval.fleet_registry.next_fleet_id;
    w.naval.fleet_registry.next_fleet_id += 1;
    w.pools.ships[0] = 10;
    w.naval.fleet_registry.fleets.push(Fleet {
        id: fleet,
        owner: 0,
        base_prov: 61,
        target_zone: Some(0),
        mission: NavalMission::Patrol,
        screens: 10,
        ..Default::default()
    });
    w.equipment.train_stockpiles.fill(10000);
    aoww_core::testkit::scenarios::supply(&mut w);
    (w, id, fleet)
}
fn national(w: &World) -> u64 {
    aoww_logistics::fuel::national_available(w.pools.fuel[0], w.air.fuel_carry[0])
}
fn ledger(w: &World, branch: u8, id: u32) -> &UnitFuelBuffer {
    w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == branch && b.owner == 0 && b.id == id).unwrap()
}
fn conserved(w: &World) {
    for b in &w.logistics.unit_fuel_buffers {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.lost_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
        );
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
    }
}
fn all_physical(w: &World) -> u128 {
    national(w) as u128
        + w.logistics
            .unit_fuel_buffers
            .iter()
            .map(|b| b.stored_micro as u128 + b.consumed_micro as u128 + b.lost_micro as u128)
            .sum::<u128>()
        + w.logistics
            .repair_ship_fuel
            .iter()
            .map(|b| b.stored_micro as u128 + b.consumed_micro as u128 + b.lost_micro as u128)
            .sum::<u128>()
}
fn global_physical(w: &World) -> u128 {
    (0..w.st.n_countries).map(|c| aoww_logistics::fuel::national_available(w.pools.fuel[c], w.air.fuel_carry[c]) as u128).sum::<u128>()
        + w.logistics
            .unit_fuel_buffers
            .iter()
            .map(|b| b.stored_micro as u128 + b.consumed_micro as u128 + b.lost_micro as u128)
            .sum::<u128>()
        + w.logistics
            .repair_ship_fuel
            .iter()
            .map(|b| b.stored_micro as u128 + b.consumed_micro as u128 + b.lost_micro as u128)
            .sum::<u128>()
}
fn effect(text: &str) -> aoww_core::pdx::Script {
    aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default())
}
fn round_trip(w: &World, name: &str) {
    let path = temporary(name);
    let saved = w.clone();
    aoww_core::sim::save_state::save_to(&saved, &path).unwrap();
    let mut loaded = w.clone();
    loaded.logistics.unit_fuel_buffers.clear();
    loaded.logistics.unit_fuel_last_hour = None;
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    assert_eq!(loaded.logistics.unit_fuel_buffers, w.logistics.unit_fuel_buffers);
    assert_eq!(global_physical(&loaded), global_physical(w));
    conserved(&loaded);
}
fn civil_fixture() -> (World, u32) {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "D01"], 2, 2);
    // Free D01 owns no states at a real start. Give its synthetic grid band
    // to GER before initialization, so the script borrows an unused country.
    for state in &mut data.states {
        if state.owner == Some(2) {
            state.owner = Some(0);
            state.cores = vec![0];
            state.undated_core_order = Some(vec![0]);
        }
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.army_command.armies.clear();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.pools.max_fuel.fill(10000);
    w.pools.fuel[0] = 1000;
    w.training_state.recruit_manual.fill(true);
    let __cap = w.capital[0].raw();
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), __cap, DivisionKind::Armor, 2);
    d.order = d.loc + 1;
    d.next = d.order;
    d.manual = true;
    let id = d.id;
    w.divisions.push(d);
    aoww_core::testkit::scenarios::supply(&mut w);
    let p = d.loc as usize;
    let plan = current_domestic_supply_plan(&w);
    let roots: Vec<_> = plan.roots.iter().filter(|r| r.owner == d.owner).collect();
    let nodes: Vec<_> = plan
        .nodes
        .iter()
        .filter(|n| n.owner == d.owner)
        .filter_map(|n| n.reach.iter().find(|r| r.0 == d.loc).map(|r| (n.province, n.capacity, r.1)))
        .collect();
    assert_eq!(
        equipment_delivery_ratio(&w, &w.divisions[0]),
        1000,
        "civil fixture: p={p}, owner={}, controller={}, alive={}, local={}, supply={}, demand={}, capital={}, capital_capacity={}, roots={roots:?}, matching_nodes(province,capacity,reach)={nodes:?}, allocated={}",
        d.owner,
        w.controller[p],
        w.alive[d.owner.index()],
        w.buildings.local_supply[p],
        w.supply[p],
        w.logistics.supply_demand[p],
        w.capital[d.owner.index()],
        aoww_sim_economy::supply::domestic_plan::capital_supply_capacity100(&w, d.owner),
        plan.allocation.delivered[p]
    );
    (w, id)
}
fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    aoww_core::testkit::logistics::state_unit_fuel(w, &mut b);
    b.written().map_err(String::from)
}
fn temporary(name: &str) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from("target/validation/v161-logistics/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("fuel-{name}-{}.bin", std::process::id()))
}
#[test]
fn unit_fuel_preflight_refills_navy_and_army_hours_preserve_global_conservation() {
    let (mut w, army, navy) = fixture();
    let initial = all_physical(&w);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    // Navy-only preflight must not create or refill an army ledger at all.
    assert!(!w.logistics.unit_fuel_buffers.iter().any(|b| b.branch == 0 && b.id == army));
    assert!(ledger(&w, 1, navy).transferred_micro > 0);
    assert_eq!(ledger(&w, 1, navy).consumed_micro, 0, "preflight fills a buffer but physical navigation owns Navy payment");
    advance_naval_navigation(&mut w, 0);
    assert!(ledger(&w, 1, navy).consumed_micro > 0, "anonymous Patrol demand settles after navigation");
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    assert!(ledger(&w, 0, army).consumed_micro > 0);
    assert_eq!(all_physical(&w), initial);
    conserved(&w);
    aoww_core::testkit::assert_world_unchanged!(w, aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0));
    let pool_before = national(&w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 1);
    assert!(national(&w) < pool_before);
    conserved(&w);
    assert_eq!(all_physical(&w), initial);
}
#[test]
fn unit_fuel_navy_preflight_does_not_refill_army_or_debit_it_twice() {
    let (mut preflight, army, navy) = fixture();
    let mut direct = preflight.clone();
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut preflight, 0);
    assert!(preflight.logistics.unit_fuel_buffers.iter().all(|b| b.branch == 1));
    assert!(ledger(&preflight, 1, navy).transferred_micro > 0);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut preflight, 0);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut direct, 0);
    assert_eq!(national(&preflight), national(&direct));
    assert_eq!(ledger(&preflight, 0, army), ledger(&direct, 0, army));
    assert_eq!(ledger(&preflight, 1, navy), ledger(&direct, 1, navy));
    conserved(&preflight);
}
#[test]
fn unit_fuel_hour_preserves_fleet_mission_efficiency_after_region_change() {
    let (mut w, _, fleet) = fixture();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission_efficiency = 47;
    f.target_zone = Some(1);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().mission_efficiency, 47);
}
#[test]
fn unit_fuel_local_buffer_runs_after_national_empty_and_stops_without_cross_unit_borrow() {
    let (mut w, army, navy) = fixture();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    assert!(ledger(&w, 0, army).stored_micro > 0);
    advance_naval_navigation(&mut w, 0);
    w.pools.fuel[0] = 0;
    w.air.fuel_carry[0] = 0;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 1);
    assert_eq!(national(&w), 0);
    advance_naval_navigation(&mut w, 1);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 2);
    advance_naval_navigation(&mut w, 2);
    assert_eq!(ledger(&w, 0, army).stored_micro, 0);
    assert_eq!(ledger(&w, 1, navy).stored_micro, 0);
    assert_eq!(aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(&w, army), 0);
    assert_eq!(aoww_core::sim::unit_fuel::ratios::fleet_fuel_ratio(&w, navy), 0);
    conserved(&w);
}
#[test]
fn unit_fuel_isolated_route_and_captured_base_block_refill_and_restore_live() {
    let (mut w, army, navy) = fixture();
    w.capital[0] = aoww_types::ProvinceId(1);
    aoww_core::testkit::scenarios::supply(&mut w);
    let pool = national(&w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    assert_eq!(national(&w), pool);
    assert_eq!(ledger(&w, 0, army).transferred_micro, 0);
    assert_eq!(ledger(&w, 1, navy).transferred_micro, 0);
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    aoww_core::testkit::scenarios::supply(&mut w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 1);
    assert!(ledger(&w, 0, army).transferred_micro > 0);
    assert!(ledger(&w, 1, navy).transferred_micro > 0);
    let before = ledger(&w, 1, navy).transferred_micro;
    w.controller[61] = aoww_types::CountryId(1);
    aoww_core::testkit::scenarios::supply(&mut w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 2);
    assert_eq!(ledger(&w, 1, navy).transferred_micro, before);
    conserved(&w);
}
#[test]
fn unit_fuel_scarcity_is_proportional_deterministic_and_respects_air_fractional_balance() {
    let (mut w, _, _) = fixture();
    w.pools.fuel[0] = 1;
    w.air.fuel_carry[0] = 250000;
    let initial = all_physical(&w);
    let mut reordered = w.clone();
    reordered.divisions.reverse();
    reordered.naval.fleet_registry.fleets.reverse();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut reordered, 0);
    assert_eq!(w.logistics.unit_fuel_buffers, reordered.logistics.unit_fuel_buffers);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (0, 0));
    assert_eq!(all_physical(&w), initial);
    assert!(w.logistics.unit_fuel_buffers.iter().all(|b| b.transferred_micro > 0));
    conserved(&w);
}
fn competing_owners_fixture() -> (World, [u32; 3], [u32; 2]) {
    let (mut w, army, navy) = fixture();
    let rules = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    rules.fuel_armor_war = 24;
    rules.supply_routing.army_idle_fuel_mult = 0.0;
    rules.supply_routing.navy_fuel_cost_mult = 0.1;
    rules.supply_routing.army_max_fuel_flow_mult = 2.0;
    rules.supply_routing.navy_max_fuel_flow_mult = 2.0;
    rules.supply_routing.unit_fuel_capacity_hours = 96.0;
    let mut second = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Armor, 2);
    second.order = NO_HOP;
    second.next = NO_HOP;
    let mut foreign = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), 67, DivisionKind::Armor, 2);
    foreign.order = NO_HOP;
    foreign.next = NO_HOP;
    w.divisions[0].order = NO_HOP;
    w.divisions[0].next = NO_HOP;
    let ids = [army, second.id, foreign.id];
    w.divisions.extend([second, foreign]);
    w.controller[67] = aoww_types::CountryId(1);
    w.capital[1] = aoww_types::ProvinceId(67);
    w.alive[1] = true;
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[67] = 1;
    st.naval_base_provinces.push(67);
    w.naval.fleet_registry.fleets[0].mission = NavalMission::Hold;
    w.naval.fleet_registry.fleets[0].target_zone = None;
    let other = w.naval.fleet_registry.next_fleet_id;
    w.naval.fleet_registry.next_fleet_id += 1;
    w.pools.ships[1] = 10;
    w.naval.fleet_registry.fleets.push(Fleet {
        id: other,
        owner: 1,
        base_prov: 67,
        mission: NavalMission::Hold,
        screens: 10,
        ..Default::default()
    });
    w.supply.fill(1000);
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_ratio.fill(1000);
    // Nation 0 has 1.000001 oil for three equal two-oil requests;
    // nation 1 has 5.000001 oil for two such requests and retains 1.000001.
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.pools.fuel[0] = 2;
    w.air.fuel_carry[0] = 999999;
    w.pools.fuel[1] = 6;
    w.air.fuel_carry[1] = 999999;
    (w, ids, [navy, other])
}
#[test]
fn unit_fuel_owner_grouping_preserves_competition_ties_and_fractional_surplus() {
    let (mut w, armies, fleets) = competing_owners_fixture();
    let initial = global_physical(&w);
    let reachable = vec![true; w.controller.len()];
    let mut reversed = w.clone();
    let mut preflight = w.clone();
    reversed.divisions.reverse();
    reversed.naval.fleet_registry.fleets.reverse();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 0, &reachable);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut reversed, 0, &reachable);
    // Hand-computed equal thirds: the two remaining micro-units go to
    // the lower-ID army requests, ahead of the navy request.
    assert_eq!(ledger(&w, 0, armies[0]).transferred_micro, 333334);
    assert_eq!(ledger(&w, 0, armies[1]).transferred_micro, 333334);
    assert_eq!(ledger(&w, 1, fleets[0]).transferred_micro, 333333);
    for (branch, id) in [(0, armies[2]), (1, fleets[1])] {
        let b = w.logistics.unit_fuel_buffers.iter().find(|b| (b.branch, b.owner, b.id) == (branch, 1, id)).unwrap();
        assert_eq!(b.transferred_micro, 2 * MICRO);
    }
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (0, 0));
    assert_eq!((w.pools.fuel[1], w.air.fuel_carry[1]), (2, 999999));
    assert_eq!(w.logistics.unit_fuel_buffers, reversed.logistics.unit_fuel_buffers);
    assert_eq!(w.pools.fuel, reversed.pools.fuel);
    assert_eq!(w.air.fuel_carry, reversed.air.fuel_carry);
    assert_eq!(global_physical(&w), initial);
    conserved(&w);
    // A same-hour navy preflight after the full hour cannot spend either
    // country's remainder or redistribute the equal-remainder award.
    let bytes = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 0, &reachable);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    // Under scarcity, the existing navy preflight owns the first transfer;
    // the full path must not replay it or pretend it was a joint allocation.
    prepare_unit_fuel_at(&mut preflight, 0, true, &reachable);
    assert!(preflight.logistics.unit_fuel_buffers.iter().all(|b| b.branch == 1));
    assert_eq!(ledger(&preflight, 1, fleets[0]).transferred_micro, 1000001);
    let navy_before: Vec<_> = preflight.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).cloned().collect();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut preflight, 0, &reachable);
    assert_eq!(ledger(&preflight, 0, armies[0]).transferred_micro, 0);
    assert_eq!(ledger(&preflight, 0, armies[1]).transferred_micro, 0);
    assert_eq!(preflight.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).cloned().collect::<Vec<_>>(), navy_before);
    assert_eq!((preflight.pools.fuel[1], preflight.air.fuel_carry[1]), (2, 999999));
    assert_eq!(global_physical(&preflight), initial);
    conserved(&preflight);
    aoww_core::testkit::assert_world_unchanged!(
        preflight,
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut preflight, 0, &reachable)
    );
}
#[test]
fn unit_fuel_sailing_index_preserves_identity_only_route_and_activity() {
    let (mut w, army, _) = fixture();
    let reachable = vec![true; w.controller.len()];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.army_naval_transfer_fuel_mult = 0.25;
    let land = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, 0, army)).unwrap();
    assert!(land.refill > 0);
    // division_at_sea does not qualify the sailing by owner, date or route;
    // duplicate and stale records must preserve that existing predicate.
    w.logistics.transit.sailings.push(Sailing { division: army, owner: 1, target: 67, arrive_day: 0, convoys: 1 });
    w.logistics.transit.sailings.push(w.logistics.transit.sailings[0]);
    let sea = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, 0, army)).unwrap();
    assert_eq!(sea.refill, 0);
    assert_eq!(sea.consume, micro(aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]) * 0.25));
    assert_eq!(aoww_core::sim::unit_fuel::activity::division_fuel_activity(&w, &w.divisions[0]), 0.25);
    w.logistics.transit.sailings.clear();
    let again = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, 0, army)).unwrap();
    assert_eq!((again.capacity, again.refill, again.consume), (land.capacity, land.refill, land.consume));
}
#[test]
fn unit_fuel_owner_competition_saved_continuation_is_identical_on_one_and_eight_threads() {
    let (mut one, _, _) = competing_owners_fixture();
    let reachable = vec![true; one.controller.len()];
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut one, 0, &reachable);
    let mut eight = one.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut one));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut eight));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    one.day = 1;
    let path = temporary("owner-competition-continuation");
    aoww_core::sim::save_state::save_to(&one, &path).unwrap();
    let mut resumed = one.clone();
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut one));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut resumed));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&resumed));
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&resumed));
    conserved(&one);
    conserved(&resumed);
}

#[test]
fn unit_fuel_surplus_supply_native_cutoff_and_motorized_speed_penalty_are_local() {
    let (mut w, army, _) = fixture();
    w.supply[61] = 100;
    w.logistics.supply_demand[61] = 151;
    w.logistics.supply_ratio[61] = 662;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    assert_eq!(ledger(&w, 0, army).transferred_micro, 0, "native 1.5 supply overload blocks fuel flow");
    w.logistics.supply_demand[61] = 150;
    w.logistics.supply_ratio[61] = 667;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 1);
    assert!(ledger(&w, 0, army).transferred_micro > 0);
    let mut infantry = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Infantry, 0);
    infantry.id = army + 1000;
    w.divisions.push(infantry);
    w.pools.fuel[0] = 0;
    assert_eq!(
        aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(&w, infantry.id),
        1000,
        "non-fuel units do not inherit national fuel shortage"
    );
}
#[test]
fn unit_fuel_newborn_and_split_unit_never_replay_already_finished_hours() {
    let (mut w, _, _) = fixture();
    for h in 0..24 {
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, h);
    }
    let before = national(&w);
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Armor, 2);
    d.order = 49;
    d.next = 49;
    let newborn = d.id;
    w.divisions.push(d);
    burn_fuel(&mut w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 23);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    assert_eq!(national(&w), before);
    assert!(!w.logistics.unit_fuel_buffers.iter().any(|b| b.branch == 0 && b.id == newborn));
    w.day = 1;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 24);
    assert!(ledger(&w, 0, newborn).transferred_micro > 0);
    assert_eq!(ledger(&w, 0, newborn).last_consume_hour, Some(24));
}
#[test]
fn unit_fuel_civil_war_script_transfers_store_and_fractional_pool_survive_immediate_save() {
    let (mut w, army) = civil_fixture();
    let initial = global_physical(&w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    let stored = ledger(&w, 0, army).stored_micro;
    assert!(stored > 0);
    assert!(w.air.fuel_carry[0] > 0);
    let state = w.st.states[aoww_core::sim::world_map_state::state_of_province(&w, w.capital[0].raw()).unwrap()].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &effect(&format!(
            "start_civil_war = {{ ideology = communism size = 0.5 army_ratio = 1 navy_ratio = 0 air_ratio = 0 states = {{ {state} }} }}"
        )),
        0,
    );
    let rebel = w.war.conflicts.civil_wars[0].revolter;
    assert_eq!(rebel, 2);
    assert_eq!(w.divisions[0].owner, rebel);
    assert_eq!(ledger(&w, 0, army).lost_micro, 0);
    assert_eq!(ledger(&w, 0, army).transferred_out_micro, stored);
    let rebel_store = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 0 && b.owner == rebel && b.id == army).unwrap();
    assert_eq!(rebel_store.stored_micro, stored);
    assert_eq!(rebel_store.transferred_in_micro, stored);
    assert_eq!(global_physical(&w), initial);
    conserved(&w);
    round_trip(&w, "civil-start");
    // A real post-split delivery gives both national pools fractional debits.
    aoww_core::testkit::scenarios::supply(&mut w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 1);
    assert!(w.air.fuel_carry[rebel as usize] > 0);
    assert_eq!(global_physical(&w), initial);
    let before = w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 0 && b.id == army).map(|b| b.stored_micro).sum::<u64>();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect("annex_country = { target = D01 }"), 0);
    assert_eq!(w.divisions[0].owner, 0);
    assert_eq!(ledger(&w, 0, army).stored_micro, before);
    assert_eq!(w.air.fuel_carry[rebel as usize], 0);
    assert_eq!(global_physical(&w), initial);
    conserved(&w);
    round_trip(&w, "civil-end");
    tick_civil_wars(&mut w);
    assert!(w.war.conflicts.civil_wars.is_empty());
    assert_eq!(global_physical(&w), initial);
    round_trip(&w, "civil-retired");
}
#[test]
fn unit_fuel_civil_war_last_national_integer_keeps_fractional_debit() {
    let (mut w, _) = civil_fixture();
    w.pools.fuel[0] = 1;
    w.air.fuel_carry[0] = 750000;
    let initial = global_physical(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &effect("start_civil_war = { ideology = communism size = 0.5 army_ratio = 1 navy_ratio = 0 air_ratio = 0 }"),
        0,
    );
    let rebel = w.war.conflicts.civil_wars[0].revolter as usize;
    assert_eq!(w.pools.fuel[0], 0);
    assert_eq!(w.air.fuel_carry[0], 0);
    assert_eq!(w.pools.fuel[rebel], 1);
    assert_eq!(w.air.fuel_carry[rebel], 750000);
    assert_eq!(global_physical(&w), initial);
    round_trip(&w, "civil-fraction");
}
#[test]
fn unit_fuel_annex_script_records_destroyed_army_and_fleet_stores_before_save() {
    let (mut w, army, navy) = fixture();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    let initial = global_physical(&w);
    let army_store = ledger(&w, 0, army).stored_micro;
    let fleet_store = ledger(&w, 1, navy).stored_micro;
    assert!(army_store > 0 && fleet_store > 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect("annex_country = { target = GER }"), 1);
    assert!(!w.alive[0]);
    assert_eq!(ledger(&w, 0, army).stored_micro, 0);
    assert_eq!(ledger(&w, 0, army).lost_micro, army_store);
    assert_eq!(ledger(&w, 1, navy).stored_micro, 0);
    assert_eq!(ledger(&w, 1, navy).lost_micro, fleet_store);
    assert_eq!(global_physical(&w), initial);
    conserved(&w);
    round_trip(&w, "annex");
}
#[test]
fn unit_fuel_peace_capitulation_and_waiting_conference_record_loss_before_save() {
    let (mut w, army) = civil_fixture();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    w.war.peace_conference = true;
    w.wars.declare(0, 1);
    let stored = ledger(&w, 0, army).stored_micro;
    let initial = global_physical(&w);
    assert!(stored > 0);
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 0));
    assert_eq!(w.divisions[0].strength, 0);
    assert_eq!(ledger(&w, 0, army).stored_micro, 0);
    assert_eq!(ledger(&w, 0, army).lost_micro, stored);
    assert_eq!(global_physical(&w), initial);
    conserved(&w);
    round_trip(&w, "peace");
    let before = w.logistics.unit_fuel_buffers.clone();
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 0));
    assert_eq!(w.logistics.unit_fuel_buffers, before);
    assert_eq!(global_physical(&w), initial);
    round_trip(&w, "peace-waiting");
}
#[test]
fn unit_fuel_mixed_armor_uses_each_issued_archetype_and_frozen_mio_bonus() {
    let (mut w, army, _) = fixture();
    let dir = temporary("mixed-models").with_extension("");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("models.txt");
    std::fs::write(
        &file,
        r#"equipments = {
        light_tank_chassis = { is_archetype = yes resources = {} fuel_consumption = 4 }
        medium_tank_chassis = { is_archetype = yes resources = {} fuel_consumption = 10 }
        light_tank_chassis_1 = { archetype = light_tank_chassis parent = light_tank_chassis year = 1934 }
        medium_tank_chassis_1 = { archetype = medium_tank_chassis parent = medium_tank_chassis year = 1934 }
    }"#,
    )
    .unwrap();
    let equipment = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(equipment);
    for (name, family, quantity) in [("light_armor", "light_tank_chassis", 60), ("medium_armor", "medium_tank_chassis", 50)] {
        Arc::make_mut(&mut st.unit_data).sub_units.insert(
            name.into(),
            aoww_core::units_data::SubUnit {
                name: name.into(),
                group: "armor".into(),
                need: BTreeMap::from([(family.into(), quantity)]),
                ..Default::default()
            },
        );
    }
    let mut template = DivisionTemplate::default();
    template.replace_layout_cells(&[(0, 0, "light_armor"), (0, 1, "medium_armor")], &w.st.unit_data).unwrap();
    let index = w.training_state.templates[0].len() as u8;
    w.training_state.templates[0].push(template);
    w.divisions[0].template_id = index;
    let mut ids = Vec::new();
    for (model, consumption, bonus) in [("light_tank_chassis_1", 4.0, -0.5), ("medium_tank_chassis_1", 10.0, 0.0)] {
        let id = w.equipment.next_design_id;
        w.equipment.next_design_id += 1;
        ids.push(id);
        w.equipment.equipment_designs[0].push(equipment_designs::EquipmentDesign {
            id,
            version: 1,
            ready: true,
            kind: Some(EquipmentType::Tanks),
            plan: aoww_core::equipment::DesignPlan {
                equipment: model.into(),
                stats: BTreeMap::from([("fuel_consumption".into(), consumption)]),
                complete: true,
                ..Default::default()
            },
            mio_equipment_bonus: BTreeMap::from([("fuel_consumption".into(), bonus)]),
            ..Default::default()
        });
    }
    w.equipment.named_inventory.divisions.insert(
        army,
        equipment_inventory::AssignedEquipment {
            division: army,
            strength: FULL,
            lots: equipment_inventory::EquipmentLots(BTreeMap::from([(ids[0], 60), (ids[1], 50)]), Default::default(), Default::default()),
        },
    );
    assert_eq!(
        aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]),
        6.0,
        "the light-tank MIO share is not diluted by medium tanks"
    );
    w.equipment.named_inventory.divisions.get_mut(&army).unwrap().lots.0.insert(ids[1], 25);
    assert_eq!(aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]), 3.5, "missing medium tanks burn no oil");
    w.equipment.named_inventory.divisions.get_mut(&army).unwrap().lots.0.remove(&ids[0]);
    assert_eq!(
        aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]),
        2.5,
        "anonymous total stock cannot replace a mixed template's missing family"
    );
}
fn named_fixture() -> (World, u32, Vec<u64>) {
    let (mut w, _, _) = fixture();
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.pools.ships.fill(0);
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "fuel_hull".into(),
        HullDef {
            name: "fuel_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 100.0),
                ("fuel_consumption".into(), 10.0),
                ("naval_speed".into(), 10.0),
                ("lg_attack".into(), 1.0),
            ]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    let mut ships = Vec::new();
    for i in 0..2 {
        let ship = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "fuel_hull".into(),
                variant: None,
                name: format!("Fuel ship {i}"),
                fleet: None,
                home_port: Some(61),
                hp: 100.0,
                hp_max: 100.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap();
        ships.push(ship.0);
        w.pools.ships[0] += 1;
    }
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), 61, &ships).unwrap();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Patrol;
    assert_eq!(w.naval.navigation_runtime.fleets.len(), 1);
    aoww_core::testkit::scenarios::supply(&mut w);
    (w, fleet, ships)
}
#[test]
fn unit_fuel_paused_named_split_merge_reserve_and_disband_preserve_oil_and_save() {
    let (mut w, old, ships) = named_fixture();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    let initial = all_physical(&w);
    let stored = ledger(&w, 1, old).stored_micro;
    let ratio = aoww_core::sim::unit_fuel::ratios::fleet_fuel_ratio(&w, old);
    let split = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), 61, &ships[..1]).unwrap();
    assert_eq!(ledger(&w, 1, old).stored_micro, stored / 2);
    assert_eq!(ledger(&w, 1, split).stored_micro, stored - stored / 2);
    assert_eq!(all_physical(&w), initial);
    conserved(&w);
    assert_eq!(aoww_core::sim::unit_fuel::ratios::fleet_fuel_ratio(&w, old), ratio);
    assert_eq!(aoww_core::sim::unit_fuel::ratios::fleet_fuel_ratio(&w, split), ratio);
    let path = temporary("split");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.logistics.unit_fuel_buffers, w.logistics.unit_fuel_buffers);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &ships[..1], Some(old)).unwrap();
    assert_eq!(ledger(&w, 1, old).stored_micro, stored);
    assert_eq!(ledger(&w, 1, split).stored_micro, 0);
    assert_eq!(all_physical(&w), initial);
    conserved(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let pool = national(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: old })],
    );
    assert_eq!(ledger(&w, 1, old).stored_micro, 0);
    assert_eq!(ledger(&w, 1, old).returned_micro, 0, "named hulls carry their oil into reserve");
    assert_eq!(national(&w), pool);
    assert_eq!(w.logistics.repair_ship_fuel.iter().map(|b| b.stored_micro).sum::<u64>(), stored);
    assert_eq!(all_physical(&w), initial);
    conserved(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    std::fs::remove_file(path).unwrap();
}
#[test]
fn unit_fuel_combat_activity_is_exact_named_fleet_membership() {
    let (mut w, fleet, ships) = named_fixture();
    let other = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), 61, &ships[..1]).unwrap();
    let port = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().base_prov;
    let sea = *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, NONE);
    for f in &mut w.naval.fleet_registry.fleets {
        f.target_zone = Some(zone);
        f.mission = NavalMission::Patrol;
    }
    for id in [fleet, other] {
        let runtime = w.naval.fleets[&id].0;
        w.naval.navigation_runtime.fleets.retain(|r| r.fleet != runtime);
        w.naval.navigation_runtime.fleets.push(FleetNavigation {
            fleet: runtime,
            owner: 0,
            last_hour: 0,
            route: vec![sea],
            ..Default::default()
        });
    }
    w.naval.navigation_runtime.fleets.sort_by_key(|r| r.fleet);
    w.naval.engagements.insert(
        zone,
        aoww_core::naval_ship_combat::NavalEngagement {
            zone,
            started_hour: 0,
            last_hour: Some(0),
            participants: [vec![ships[1]], vec![]],
            ships: vec![aoww_core::naval_ship_combat::ShipEngagementState { ship: ships[1], ..Default::default() }],
            ..Default::default()
        },
    );
    let own = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap();
    let idle = w.naval.fleet_registry.fleets.iter().find(|f| f.id == other).unwrap();
    assert!(aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(&w, own, 0));
    assert!(!aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(&w, idle, 0));
    assert_eq!(aoww_core::sim::unit_fuel::activity::fleet_fuel_activity(&w, own), 2.0);
    assert_eq!(aoww_core::sim::unit_fuel::activity::fleet_fuel_activity(&w, idle), 1.0);
    assert_eq!(w.naval.runtime.ship(ShipId(ships[1])).unwrap().fleet, w.naval.fleets.get(&fleet).copied());
}
#[test]
fn unit_fuel_native_army_movement_penalty_uses_local_store_with_empty_national_pool() {
    for kind in [DivisionKind::Armor, DivisionKind::Motorized] {
        let (mut w, army, _) = fixture();
        w.divisions[0].kind = kind;
        w.divisions[0].next = NO_HOP;
        w.divisions[0].order = NO_HOP;
        for h in 0..24 {
            aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, h);
        }
        w.pools.fuel[0] = 0;
        w.air.fuel_carry[0] = 0;
        assert_eq!(aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(&w, army), 1000);
        let mut empty = w.clone();
        let b = empty.logistics.unit_fuel_buffers.iter_mut().find(|b| b.branch == 0 && b.id == army).unwrap();
        b.lost_micro += b.stored_micro;
        b.stored_micro = 0;
        let move_hour = |world: &World| {
            let mut d = world.divisions[0];
            d.next = 49;
            d.order = 49;
            d.manual = true;
            d.org = FULL;
            let n = world.controller.len();
            let passage = vec![true; world.st.n_countries * world.st.n_countries];
            aoww_core::testkit::equipment::move_one_with_unit_fuel(
                &world.st,
                &world.buildings.infra_eff,
                &world.controller,
                &world.supply,
                &vec![0; n],
                &vec![1000; n],
                &world.combat.field,
                &[],
                &vec![RAIL_NONE; n],
                &world.wars,
                &world.pools.fighters,
                &world.pools.fuel,
                &vec![WeatherCondition::Clear; n],
                &world.training_state.templates,
                &passage,
                (0, 0),
                false,
                &mut d,
                None,
                &[],
                &[],
                24,
                aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(world, army),
            );
            d.progress_m
        };
        let full = move_hour(&w);
        let depleted = move_hour(&empty);
        assert!(full > 0 && depleted > 0);
        assert_eq!(depleted * 5, full * 2);
    }
}
#[test]
fn unit_fuel_native_naval_combat_penalties_use_only_own_fleet_store() {
    let (mut w, fleet, ships) = named_fixture();
    for h in 0..24 {
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, h);
    }
    w.pools.fuel[0] = 0;
    w.air.fuel_carry[0] = 0;
    assert_eq!(aoww_core::sim::unit_fuel::ratios::fleet_fuel_ratio(&w, fleet), 1000);
    let mut full = aoww_core::naval_ship_combat::CombatShip {
        id: ShipId(ships[0]),
        owner: 0,
        role: ShipRole::Screen,
        stats: aoww_core::naval_ship_catalog::ShipStats { lg_attack: 10.0, torpedo_attack: 10.0, naval_speed: 10.0, ..Default::default() },
        hp: 100.0,
        hit_profile_mult: 1.0,
        is_carrier: false,
        weather_hit_chance_factor: 0.0,
        damage_factor: 1.0,
        defense_factor: 1.0,
        carrier_planes: 0,
        critical_score_chance_factor: 0.0,
        screening_efficiency_factor: 0.0,
        positioning_bonus: 0.0,
        naval_coordination: 0.0,
        torpedo_screen_penetration: 0.0,
        screening_floor: 0.0,
        torpedo_cooldown_factor: 0.0,
        torpedo_reveal_factor: 0.0,
        fleet_ratio_penalty: 0.0,
        experience: 0.0,
        potf_attack: 0.0,
        potf_defense: 0.0,
        night_attack: 0.0,
        attack_vs_capital: 0.0,
        battle_start_share: 1.0,
    };
    let mut empty = full.clone();
    naval_country_modifiers(&w, &mut full);
    assert_eq!(full.stats.lg_attack, 10.0);
    assert_eq!(full.stats.naval_speed, 10.0);
    let b = w.logistics.unit_fuel_buffers.iter_mut().find(|b| b.branch == 1 && b.id == fleet).unwrap();
    b.lost_micro += b.stored_micro;
    b.stored_micro = 0;
    naval_country_modifiers(&w, &mut empty);
    assert_eq!(empty.stats.lg_attack, 5.0);
    assert_eq!(empty.stats.naval_speed, 2.5);
    assert!((empty.stats.torpedo_attack - 2.0).abs() < 1e-6);
    conserved(&w);
}
#[test]
fn unit_fuel_v161_roundtrip_v160_empty_migration_and_strict_refusal() {
    let (mut w, army, _) = fixture();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    let bytes = encode(&mut w).unwrap();
    let (mut restored, _, _) = fixture();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    aoww_core::testkit::logistics::state_unit_fuel(&mut restored, &mut b);
    assert!(!b.is_err());
    assert_eq!(restored.logistics.unit_fuel_buffers, w.logistics.unit_fuel_buffers);
    assert_eq!(restored.logistics.unit_fuel_last_hour, Some(0));
    restored.logistics.unit_fuel_buffers.clear();
    restored.logistics.unit_fuel_last_hour = None;
    restored.pools.fuel[0] = 1;
    restored.air.fuel_carry[0] = 900000;
    let available = national(&restored);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut restored, 0);
    assert!(ledger(&restored, 0, army).transferred_micro <= available);
    assert_eq!(national(&restored), 0);
    conserved(&restored);
}
#[test]
fn unit_fuel_corrupt_full_save_fails_atomically_and_projection_is_pure() {
    let (mut w, _, _) = fixture();
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, 0);
    let path = temporary("corrupt");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let mut b = Bin::writer();
    aoww_core::testkit::logistics::state_unit_fuel(&mut w, &mut b);
    let section = b.written().unwrap();
    let positions: Vec<_> = bytes.windows(section.len()).enumerate().filter_map(|(i, v)| (v == section.as_slice()).then_some(i)).collect();
    assert_eq!(positions.len(), 1);
    bytes[positions[0] + 27..positions[0] + 35].copy_from_slice(&0u64.to_le_bytes());
    std::fs::write(&path, aoww_core::save::reseal(bytes)).unwrap();
    let (mut victim, _, _) = fixture();
    aoww_core::testkit::assert_world_unchanged!(victim, assert!(aoww_core::sim::save_state::load_from(&mut victim, &path).is_err()));
    std::fs::remove_file(path).unwrap();
}
#[test]
fn unit_fuel_hourly_simulation_is_thread_count_independent() {
    let (mut one, _, _) = fixture();
    one.divisions[0].order = NO_HOP;
    one.divisions[0].next = NO_HOP;
    let mut eight = one.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut one));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut eight));
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
}
#[test]
fn unit_fuel_saved_day_continues_byte_identically_on_eight_threads() {
    let (mut direct, _, _) = fixture();
    direct.divisions[0].order = NO_HOP;
    direct.divisions[0].next = NO_HOP;
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut direct));
    let path = temporary("continuation");
    aoww_core::sim::save_state::save_to(&direct, &path).unwrap();
    let mut resumed = direct.clone();
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut direct));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut resumed));
    assert_eq!(aoww_core::sim::world_day::checksum(&direct), aoww_core::sim::world_day::checksum(&resumed));
    assert_eq!(aoww_core::testkit::world_bytes(&direct), aoww_core::testkit::world_bytes(&resumed));
}
#[cfg(feature = "real-data-tests")]
#[test]
fn unit_fuel_installed_native_flow_capacity_activity_and_equipment_are_loaded() {
    let dir = aoww_core::testkit::game_dir().expect("requires installed game data");
    let defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    let r = defines.supply_routing;
    assert_eq!(r.army_max_fuel_flow_mult, 2.0);
    assert_eq!(r.navy_max_fuel_flow_mult, 2.0);
    assert_eq!(r.unit_fuel_capacity_hours, 96.0);
    assert_eq!(r.army_fuel_cost_mult, 0.5);
    assert_eq!(r.navy_fuel_cost_mult, 0.1);
    assert_eq!(r.navy_mission_fuel_costs[7], 0.6);
    let units = aoww_core::units_data::load(&dir.join("common/units"));
    assert_eq!(units.get("logistics_company").unwrap().own_equipment_fuel_consumption_mult, 0.0);
    let equipment = aoww_core::equipment::load(&dir.join("common/units/equipment")).unwrap();
    let plan = equipment.resolve_design("motorized_equipment_1", None, &Default::default(), &Default::default()).unwrap();
    assert_eq!(plan.stats["fuel_consumption"], 1.2);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn unit_fuel_native_new_slots_and_movement_share_actual_issued_models_after_edits() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("requires installed game data");
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.army_idle_fuel_mult = 1.0;
    // The actual ASV variant freezes this reward. Neither the truck nor tank
    // representative is allowed to stand in for these three physical families.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &effect("add_equipment_bonus = { bonus = { armored_support_vehicle = { fuel_consumption = 0.5 } } }"),
        owner,
    );
    let mut template = DivisionTemplate { id: w.training_state.next_template_id, infantry_battalions: 1, ..Default::default() };
    w.training_state.next_template_id += 1;
    for name in ["armored_engineer", "helicopter_recon", "motorized_military_police"] {
        template.set_extra_support_named(name, true).unwrap();
    }
    let index = w.training_state.templates[c].len() as u8;
    w.training_state.templates[c].push(template);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(owner));
    let capital = w.capital[c].raw();
    let mut division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), capital, DivisionKind::Infantry, index);
    division.order = NO_HOP;
    division.next = NO_HOP;
    division.progress_m = 0;
    division.manual = true;
    let id = division.id;
    w.divisions.push(division);
    let mut models = Vec::new();
    let mut lots = aoww_core::sim::equipment_inventory::EquipmentLots::default();
    for (model, slot, count, speed, fuel) in [
        ("armored_support_vehicle_1", 10, 30, 8.0, 1.8),
        ("helicopter_equipment_1", 11, 20, 10.0, 1.8),
        ("motorbike_equipment_1", 13, 20, 12.0, 0.5),
    ] {
        let mut design = aoww_core::sim::equipment_designs::EquipmentDesign {
            name: format!("Fuel movement {model}"),
            allow_without_tech: true,
            ..Default::default()
        };
        design.plan.equipment = model.into();
        let model_id = grant_equipment_design(&mut w, CountryId(owner), design, &Default::default(), &Default::default(), 0).unwrap();
        let actual = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), model_id).unwrap();
        assert_eq!(actual.kind.and_then(EquipmentType::kit_slot), Some(slot));
        assert_eq!(actual.plan.stats.get("maximum_speed"), Some(&speed));
        assert_eq!(actual.plan.stats.get("fuel_consumption"), Some(&fuel));
        lots.0.insert(model_id, count);
        models.push(model_id);
    }
    assert!(
        (aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[0])
            .unwrap()
            .equipment_stat("fuel_consumption")
            .unwrap()
            - 2.7)
            .abs()
            < 1e-9
    );
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    let reachable = vec![true; w.controller.len()];
    let d = w.divisions.last().unwrap();
    let scale =
        w.st.defines.supply_routing.army_fuel_cost_mult as f64 * (1.0 + (support_of(&w, d).fuel as f64 * 1e6).round() / 1e6).max(0.0);
    let before = aoww_core::testkit::world_bytes(&w);
    let inputs = division_movement_inputs(&w, id).unwrap();
    for ((slot, count), model) in [(10, 30), (11, 20), (13, 20)].into_iter().zip(&models) {
        assert_eq!(inputs.required[slot], count);
        assert_eq!(inputs.held[slot], count);
        assert_eq!(inputs.anonymous[slot], Some(0));
        let batch = inputs.issued.iter().find(|v| v.design == *model).unwrap();
        assert_eq!((batch.slot, batch.count, batch.fits_template), (Some(slot), count, Some(true)));
    }
    for (name, model) in ["armored_engineer", "helicopter_recon", "motorized_military_police"].into_iter().zip(&models) {
        assert_eq!(inputs.sub_units.iter().find(|u| u.name == name).unwrap().matching_designs, vec![*model]);
    }
    let request = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, owner, id)).unwrap();
    assert_eq!(request.consume, micro(5.0 * scale), "2.7 actual ASV + 1.8 helicopter + 0.5 bike, with the existing fuel rule");
    assert_eq!(request.capacity, micro(5.0 * scale * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "movement and fuel request projections are read-only");
    let mut missing = [0; aoww_core::sim::KINDS];
    missing[11] = 10;
    w.equipment
        .equipment_deficits
        .insert(id, aoww_core::sim::equipment_readiness::EquipmentDeficit { division: id, strength: FULL, missing });
    w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots.0.insert(models[1], 10);
    let inputs = division_movement_inputs(&w, id).unwrap();
    assert_eq!((inputs.missing[11], inputs.held[11], inputs.anonymous[11]), (10, 10, Some(0)));
    assert_eq!(inputs.issued.iter().find(|v| v.design == models[1]).unwrap().count, 10);
    assert_eq!((inputs.held[10], inputs.held[13]), (30, 20), "helicopter shortage cannot consume ASVs or bikes");
    let request = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, owner, id)).unwrap();
    assert_eq!(request.consume, micro(4.1 * scale), "only half of the actual helicopter batch remains");
    w.training_state.templates[c][index as usize].set_extra_support_named("armored_engineer", false).unwrap();
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(owner));
    let inputs = division_movement_inputs(&w, id).unwrap();
    assert_eq!(inputs.required[10], 0);
    assert_eq!(inputs.named_excess[10], 30);
    assert_eq!(inputs.issued.iter().find(|v| v.design == models[0]).unwrap().fits_template, Some(false));
    assert!(!inputs.sub_units.iter().any(|u| u.name == "armored_engineer"));
    let d = w.divisions.last().unwrap();
    let scale =
        w.st.defines.supply_routing.army_fuel_cost_mult as f64 * (1.0 + (support_of(&w, d).fuel as f64 * 1e6).round() / 1e6).max(0.0);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let request = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, owner, id)).unwrap();
    assert_eq!(request.consume, micro(1.4 * scale), "removed extended ASV support does not burn its surplus batch");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    let snapshot = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[1])
        .unwrap()
        .equipment_stat("fuel_consumption")
        .unwrap();
    let raw_plan = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[1]).unwrap().plan.clone();
    let maker_bonus = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[1])
        .unwrap()
        .mio_equipment_bonus
        .clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &effect("add_equipment_bonus = { bonus = { helicopter_equipment = { fuel_consumption = 0.5 instant = yes } } }"),
        owner,
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[1]).unwrap().plan,
        raw_plan,
        "an instant reward preserves the physical model baseline"
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[1]).unwrap().mio_equipment_bonus,
        maker_bonus
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), models[1])
            .unwrap()
            .equipment_stat("fuel_consumption")
            .unwrap(),
        snapshot * 1.5,
        "the instant reward updates its own effective reward layer"
    );
    let request = unit_fuel_requests(&w, false, &reachable).into_iter().find(|r| r.key == (0, owner, id)).unwrap();
    assert_eq!(request.consume, micro(1.85 * scale), "actual half-issued helicopter fuel consumes the holder's instant reward");
}

#[test]
fn perf_repeat_work_fleet_port_index_preserves_complete_fuel_requests() {
    let (mut original, fleet, ships) = named_fixture();
    let anonymous = original.naval.fleet_registry.next_fleet_id;
    original.naval.fleet_registry.next_fleet_id += 1;
    original.naval.fleet_registry.fleets.push(Fleet {
        id: anonymous,
        owner: 1,
        base_prov: original.capital[1].raw(),
        mission: NavalMission::Hold,
        screens: 2,
        ..Default::default()
    });
    for fault in 0..8 {
        let mut w = original.clone();
        match fault {
            1 => {
                w.naval.runtime.set_ship_port(0, ShipId(ships[0]), Some(67)).unwrap();
                w.naval.runtime.set_dockyard_unavailable(0, ShipId(ships[0]), true).unwrap();
            }
            2 => {
                w.naval.runtime.apply_combat_outcomes(&[(ShipId(ships[0]), 0.0)], 0).unwrap();
            }
            3 => {
                w.naval.runtime.capture_ship(ShipId(ships[0]), 1).unwrap();
            }
            4 => w.naval.navigation_runtime.fleets.clear(),
            5 => w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().owner = 1,
            6 => {
                w.naval.fleets.insert(fleet, aoww_core::naval_ship_runtime::FleetId(u64::MAX));
            }
            7 => {
                for &id in &ships {
                    w.naval.runtime.set_dockyard_unavailable(0, ShipId(id), true).unwrap();
                }
            }
            _ => {}
        }
        let reachable = vec![true; w.controller.len()];
        for navy_only in [false, true] {
            let expected = unit_fuel_requests_with_ports(&w, navy_only, &reachable, |f| {
                aoww_core::sim::unit_fuel::buffers::fleet_physical_fuel_port(&w, f)
            });
            let actual = unit_fuel_requests(&w, navy_only, &reachable);
            assert_eq!(actual, expected, "fault {fault}, navy_only {navy_only}");
            if fault == 0 {
                assert!(actual.iter().any(|r| r.key == (1, 0, fleet) && r.refill > 0));
            }
        }
    }
}

#[cfg(test)]
#[path = "unit_fuel_tests/fleet_ratio_shortcut_tests.rs"]
mod fleet_ratio_shortcut_tests;

// Invocation-local representative selection, checked against the pre-change fuel body.
#[path = "unit_fuel_tests/representative_memo_tests.rs"]
mod representative_memo_tests;

#[test]
fn warm_fleet_requests_preserve_live_positions_and_mixed_cache_misses() {
    use aoww_sim_land::unit_fuel::{requests::unit_fuel_requests_with_ports_mode, types::UnitFuelDayCache};
    let (mut w, named, ships) = named_fixture();
    // Initialize the script audit switch as a running campaign would.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect("set_country_flag = fleet_cache_fixture"), 0);
    let host = aoww_core::sim::land_rules();
    if std::env::var_os("AOWW_SCRIPT_AUDIT").is_none() {
        assert!(host.independent_modifier_reads() && !host.cache_mode_bypassed());
    }
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for _ in 0..319 {
        let id = w.naval.fleet_registry.next_fleet_id;
        w.naval.fleet_registry.next_fleet_id += 1;
        w.naval.fleet_registry.fleets.push(Fleet {
            id,
            owner: 0,
            base_prov: 61,
            mission: NavalMission::Hold,
            screens: 2,
            ..Default::default()
        });
    }
    let mut cache = UnitFuelDayCache::default();
    let mut reachable = vec![true; w.controller.len()];
    for phase in 0..4 {
        match phase {
            1 => {
                w.naval.fleet_registry.fleets.reverse();
                w.naval.fleet_registry.fleets[80].screens += 1;
                w.naval.runtime.set_dockyard_unavailable(0, ShipId(ships[0]), true).unwrap();
            }
            2 => reachable.fill(false),
            3 => reachable.fill(true),
            _ => {}
        }
        let run = |parallel, cache: &mut UnitFuelDayCache| {
            unit_fuel_requests_with_ports_mode(
                &w,
                host,
                true,
                &reachable,
                parallel,
                |f| host.fleet_task_force_physical_port(&w, f),
                None,
                cache,
            )
        };
        let expected = run(false, &mut UnitFuelDayCache::default());
        let actual = pool.install(|| run(true, &mut cache));
        assert_eq!(actual, expected, "phase {phase}");
        assert_eq!(actual.len(), 320);
        if phase == 0 {
            assert!(actual.iter().any(|r| r.key == (1, 0, named) && r.refill > 0));
        }
        if phase == 2 {
            assert!(actual.iter().all(|r| r.refill == 0));
        }
    }
}
