//! Invocation-local fuel memo: each memoized ratio equals the uncached
//! `naval_ship_fuel_ratio`, real callers share it, and fresh invocations refresh.
//! Component-invalid witnesses are never serialized.
use aoww_core::naval_ship_runtime::ShipId;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::{Command, CountryId, NavalMission, WarMode};
use aoww_core::sim::{World, naval_air_rules};
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::refuel::advance_sea_refuel_navigation;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::refuel::settle_sea_refuel_deliveries;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::advance_naval_navigation;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::named_naval_combat_hour;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::refresh_airport_ground_supply;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::tick_naval_search;
#[cfg(feature = "real-data-tests")]
use aoww_sim_naval_air::naval_navigation::naval_fleet_province;
#[cfg(feature = "real-data-tests")]
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use aoww_sim_naval_air::repair_ship_fuel::NavalFuelRatioMemo;
use std::sync::Arc;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    lookups: u64,
    evaluations: u64,
}
fn take() -> Counts {
    let (lookups, evaluations) = NavalFuelRatioMemo::take_test_counts();
    Counts { lookups, evaluations }
}
fn pair(w: &World, ids: &[u64]) -> Counts {
    let mut cached = NavalFuelRatioMemo::new(naval_air_rules());
    let mut from_fit = NavalFuelRatioMemo::new(naval_air_rules());
    for &id in ids {
        let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
        let design = aoww_sim_naval_air::naval_construction::designs::shared_service_design_with_host(w, None, ship).unwrap();
        assert_eq!(
            from_fit.ship_with_design(w, naval_air_rules(), ship, &design),
            aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(w, naval_air_rules(), id)
        );
    }
    take();
    for &id in ids {
        assert_eq!(
            cached.ship(w, naval_air_rules(), id),
            aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(w, naval_air_rules(), id)
        );
    }
    take()
}
#[test]
fn naval_fuel_ratio_memo_zero_none_and_design_mutations_are_exact_components() {
    let (mut w, fleet, ship, _, _, _) = aoww_core::testkit::fleet_fuel::fixture();
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_political_power = 1").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    let mut memo = NavalFuelRatioMemo::new(naval_air_rules());
    take();
    let expected = aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&w, naval_air_rules(), ship);
    for _ in 0..3 {
        assert_eq!(memo.ship(&w, naval_air_rules(), ship), expected);
    }
    assert_eq!(take(), Counts { lookups: 3, evaluations: 1 });
    let _ = pair(&w, &[ship, ship]);
    // Missing aggregate mapping is a component witness, not a save-valid World.
    w.naval.fleets.remove(&fleet);
    let mut memo = NavalFuelRatioMemo::new(naval_air_rules());
    take();
    assert_eq!(memo.ship(&w, naval_air_rules(), ship), None);
    assert_eq!(memo.ship(&w, naval_air_rules(), ship), None);
    assert_eq!(take(), Counts { lookups: 2, evaluations: 1 });
    // The real per-hull zero-fuel gate precedes the missing mapping and memo.
    let hull = w.naval.runtime.ship(ShipId(ship)).unwrap().hull.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats.insert("fuel_consumption".into(), 0.0);
    let mut memo = NavalFuelRatioMemo::new(naval_air_rules());
    take();
    assert_eq!(memo.ship(&w, naval_air_rules(), ship), Some(1000));
    assert_eq!(take(), Counts::default());
    let _ = pair(&w, &[ship, ship]);
    // Fresh invocations see in-place catalog and equipment changes. No Arc key.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats.insert("fuel_consumption".into(), 17.0);
    let _ = pair(&w, &[ship, ship]);
    w.naval.equipment_snapshots.entry(ship).or_default().equipment_bonus.insert("fuel_consumption".into(), -1.0);
    let _ = pair(&w, &[ship, ship]);
    assert_eq!(aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&w, naval_air_rules(), ship), Some(1000));
    assert_eq!(NavalFuelRatioMemo::new(naval_air_rules()).ship(&w, naval_air_rules(), u64::MAX), None);
}
#[cfg(feature = "real-data-tests")]
fn full(w: &World) -> Vec<u8> {
    let _nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = aoww_core::testkit::TempSave::new("ratio");
    aoww_core::sim::save_state::save_to(w, &path).expect("complete current Header writer");
    aoww_core::save::read(&path).unwrap()
}
#[cfg(feature = "real-data-tests")]
fn reload(w: &World) -> World {
    let bytes = full(w);
    let mut out = w.clone();
    aoww_core::testkit::load_complete(&mut out, bytes.clone()).expect("complete Header reader");
    assert_eq!(full(&out), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&out), aoww_core::sim::world_day::checksum(w));
    out
}
#[cfg(feature = "real-data-tests")]
fn same(a: &World, b: &World) {
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(full(a), full(b));
    assert_eq!(a.logistics.unit_fuel_buffers, b.logistics.unit_fuel_buffers);
    assert_eq!(a.logistics.repair_ship_fuel, b.logistics.repair_ship_fuel);
    assert_eq!(a.naval.navigation_runtime, b.naval.navigation_runtime);
}
/// Puts a real enemy named fleet (country 1, at war with country 0) in the same sea zone as `fleet`.
/// The release combat hour skips the ship scan unless two owners at war share a zone, so a
/// fixture that wants the zone snapshot to run needs a genuine opponent there.
#[cfg(feature = "real-data-tests")]
fn add_war_peer(w: &mut World, fleet: u32) {
    let id = w.naval.fleets[&fleet];
    let sea = naval_fleet_province(w, id).expect("fixture fleet has a physical position");
    let port = (0..w.controller.len()).find(|&p| w.controller[p] == 1 && w.st.map.defs[p].coastal).unwrap() as u32;
    {
        let st = Arc::make_mut(&mut w.st);
        st.naval_bases[port as usize] = 2;
        if !st.naval_base_provinces.contains(&port) {
            st.naval_base_provinces.push(port);
            st.naval_base_provinces.sort_unstable();
        }
    }
    let enemy = w
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: 1,
            class: "refuel_fixture_screen".into(),
            role: aoww_core::naval_ship_catalog::ShipRole::Screen,
            hull: "refuel_fixture_screen".into(),
            variant: None,
            name: "zone peer enemy".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[1] += 1;
    let enemy_fleet = aoww_sim_naval_air::naval_ships::create_named_fleet(w, naval_air_rules(), CountryId(1), port, &[enemy]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(1),
            fleet_id: enemy_fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(w.st.prov_sea_zone[sea as usize]),
        })],
    );
    let enemy_id = w.naval.fleets[&enemy_fleet].0;
    let nav = w.naval.navigation_runtime.fleets.iter_mut().find(|f| f.fleet == enemy_id).expect("enemy fleet has a navigation row");
    nav.route = vec![sea];
    nav.leg = 0;
    nav.progress_mm = 0;
    w.wars.declare(0, 1);
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_fuel_ratio_memo_real_navigation_and_combat_entries_full_header_continue() {
    let (mut seed, fleet, ship, _, far) = aoww_core::testkit::sea_refuel_world();
    let real = seed.naval.runtime.ship(ShipId(ship)).unwrap().clone();
    let other = seed
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: real.owner,
            class: real.class,
            role: real.role,
            hull: real.hull,
            variant: real.variant,
            name: "ratio peer".into(),
            fleet: real.fleet,
            home_port: real.home_port,
            hp: real.hp,
            hp_max: real.hp_max,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    seed.pools.ships[0] += 1;
    seed.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().screens += 1;
    seed = reload(&seed);
    let mut combat = seed.clone();
    add_war_peer(&mut combat, fleet);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut seed,
        &[
            Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseFleet { owner: CountryId(0), fleet_id: fleet, new_base_prov: far }),
            Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: false }),
        ],
    );
    let mut cached = seed.clone();
    cached.day = 73 / 24;
    cached.event_queue.script_military_hour = Some(73);
    refresh_airport_ground_supply(&mut cached);
    let reach = aoww_sim_naval_air::airport_fuel::airport_fuel_reach(&cached, naval_air_rules());
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut cached, 73, &reach);
    take();
    advance_naval_navigation(&mut cached, 73);
    let hit = take();
    assert!(hit.lookups >= 2, "two real moving hulls must consume the memo: {hit:?}");
    assert!(hit.evaluations < hit.lookups, "the two hulls share one fleet ratio: {hit:?}");
    assert!(cached.naval.fuel_activity.iter().any(|r| r.hour == 73 && r.requested_micro > 0), "real caller retains physical payment");
    let mut cached = combat;
    cached.day = 73 / 24;
    cached.event_queue.script_military_hour = Some(73);
    refresh_airport_ground_supply(&mut cached);
    take();
    let _ = named_naval_combat_hour(&mut cached, 73);
    let hit = take();
    assert!(hit.lookups >= 2, "actual zone snapshots must query both hulls: {hit:?}");
    assert!(hit.evaluations < hit.lookups, "the two hulls share one fleet ratio: {hit:?}");
    assert_eq!(
        aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&cached, naval_air_rules(), ship),
        aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&cached, naval_air_rules(), other)
    );
    let mut resumed = reload(&cached);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| {
        aoww_core::sim::world_day::step_day(&mut cached);
    });
    eight.install(|| {
        aoww_core::sim::world_day::step_day(&mut resumed);
    });
    same(&cached, &resumed);
    armed_cross_pool_continuation();
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_fuel_ratio_memo_native_distribution_research_and_fresh_queries() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::Historical).expect("native World required");
    let ids = w.naval.runtime.active_ships().filter(|s| s.fleet.is_some()).map(|s| s.id.0).collect::<Vec<_>>();
    assert!(!ids.is_empty());
    let before = aoww_core::testkit::world_bytes(&w);
    let _ = pair(&w, &ids);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "ratio queries are readonly");
    let mut memo = NavalFuelRatioMemo::new(naval_air_rules());
    take();
    for &id in &ids {
        assert_eq!(
            memo.ship(&w, naval_air_rules(), id),
            aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&w, naval_air_rules(), id)
        );
    }
    let c = take();
    assert!(c.lookups > c.evaluations, "native repeated real fleet ratios must show actual hits: {c:?}");
    let owner = w.naval.runtime.ship(ShipId(ids[0])).unwrap().owner as usize;
    assert!(!w.research.researched[owner].is_empty());
    w.research.researched[owner][0] = !w.research.researched[owner][0];
    let _ = pair(&w, &ids);
    eprintln!(
        "NAVAL_RATIO_NATIVE ship_queries={} fleet_evaluations={} saved_evaluations={}",
        c.lookups,
        c.evaluations,
        c.lookups - c.evaluations
    );
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_fuel_ratio_memo_fresh_after_actual_sea_refuel_delivery() {
    let (mut w, fleet, ship, port, far) = aoww_core::testkit::sea_refuel_world();
    w = reload(&w);
    let mut memo = NavalFuelRatioMemo::new(naval_air_rules());
    let before = memo.ship(&w, naval_air_rules(), ship);
    assert!(before.is_some_and(|ratio| ratio < 1000), "existing physical fixture must need oil");
    drop(memo);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 40,
            expected: None,
        })],
    );
    for hour in 73..=200 {
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        advance_sea_refuel_navigation(&mut w, hour);
        settle_sea_refuel_deliveries(&mut w, hour);
        if w.naval.sea_refuel_runtime.voyages[0].delivered_micro > 0 {
            break;
        }
    }
    assert!(w.naval.sea_refuel_runtime.voyages[0].delivered_micro > 0, "actual physical transport must deliver");
    let mut fresh = NavalFuelRatioMemo::new(naval_air_rules());
    assert_eq!(
        fresh.ship(&w, naval_air_rules(), ship),
        aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&w, naval_air_rules(), ship)
    );
    assert!(fresh.ship(&w, naval_air_rules(), ship) > before, "actual delivered oil must change a fresh ratio");
    let loaded = reload(&w);
    assert_eq!(
        NavalFuelRatioMemo::new(naval_air_rules()).ship(&loaded, naval_air_rules(), ship),
        aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&w, naval_air_rules(), ship)
    );
    same(&w, &loaded);
    // Delivery changes the real ledger; fresh production consumers must read it.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseFleet { owner: CountryId(0), fleet_id: fleet, new_base_prov: far }),
            Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: false }),
        ],
    );
    let h = aoww_world::helpers::military_hour(&w) + 1;
    w.day = (h / 24) as u32;
    w.event_queue.script_military_hour = Some(h);
    refresh_airport_ground_supply(&mut w);
    let reach = aoww_sim_naval_air::airport_fuel::airport_fuel_reach(&w, naval_air_rules());
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, h, &reach);
    take();
    advance_naval_navigation(&mut w, h);
    assert!(take().lookups > 0, "post-delivery actual navigation must read fresh ratios");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(0),
        })],
    );
    add_war_peer(&mut w, fleet);
    take();
    let _ = named_naval_combat_hour(&mut w, h as u32);
    assert!(take().lookups > 0, "post-delivery actual zone snapshot must read fresh ratios");
    take();
    same(&w, &reload(&w));
}

// Explicit grid combat fixture: real named enemy hull, funded enemy capital
// rail, real patrol command/navigation, then normal war/contact producer.
#[cfg(feature = "real-data-tests")]
fn armed_cross_pool_continuation() {
    let (mut seed, _, _, _, _) = aoww_core::testkit::sea_refuel_world();
    let port = (0..seed.controller.len()).find(|&p| seed.controller[p] == 1 && seed.st.map.defs[p].coastal).unwrap() as u32;
    assert_eq!((seed.capital[1].raw(), port), (4, 64));
    {
        let st = Arc::make_mut(&mut seed.st);
        st.naval_bases[port as usize] = 2;
        if !st.naval_base_provinces.contains(&port) {
            st.naval_base_provinces.push(port);
            st.naval_base_provinces.sort_unstable();
        }
        let hull = Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("refuel_fixture_screen").unwrap();
        hull.stats.insert("lg_attack".into(), 1.0);
        hull.stats.insert("surface_visibility".into(), 10.0);
        let d = Arc::make_mut(&mut st.defines);
        d.naval_all_activate_hours = 0;
        d.naval_search.base = 10_000.0;
    }
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut seed, &[4, 16, 28, 40, 52, 64], 1));
    refresh_airport_ground_supply(&mut seed);
    assert!(aoww_sim_naval_air::airport_fuel::airport_fuel_reach(&seed, naval_air_rules())[port as usize]);
    assert!(aoww_sim_land::unit_fuel::buffers::supply_fuel_ratio(&seed, port as usize) > 0.0);
    let enemy = seed
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: 1,
            class: "refuel_fixture_screen".into(),
            role: aoww_core::naval_ship_catalog::ShipRole::Screen,
            hull: "refuel_fixture_screen".into(),
            variant: None,
            name: "armed ratio enemy".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    seed.pools.ships[1] += 1;
    let fleet = aoww_sim_naval_air::naval_ships::create_named_fleet(&mut seed, naval_air_rules(), CountryId(1), port, &[enemy]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut seed,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(1),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(0),
        })],
    );
    let mut start = None;
    for h in 73..=200 {
        seed.day = (h / 24) as u32;
        seed.event_queue.script_military_hour = Some(h);
        refresh_airport_ground_supply(&mut seed);
        let reach = aoww_sim_naval_air::airport_fuel::airport_fuel_reach(&seed, naval_air_rules());
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut seed, h, &reach);
        advance_naval_navigation(&mut seed, h);
        if naval_order_zone(&seed, seed.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()) == Some(0) {
            start = Some(h + 1);
            break;
        }
    }
    let start = start.expect("funded real enemy must physically reach the combat sea zone");
    seed.wars.declare(0, 1);
    seed = reload(&seed);
    let mut cached = seed.clone();
    let mut replica = seed;
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut gun_commit = false;
    for phase in 0..2 {
        // Swap execution widths after a full current-Header save/read boundary.
        cached = reload(&cached);
        replica = reload(&replica);
        same(&cached, &replica);
        for h in start + phase * 12..start + (phase + 1) * 12 {
            let tick = |w: &mut World| {
                w.day = (h / 24) as u32;
                w.event_queue.script_military_hour = Some(h);
                refresh_airport_ground_supply(w);
                tick_naval_search(w, h);
                named_naval_combat_hour(w, h as u32)
            };
            let (a, b) = if phase == 0 {
                (one.install(|| tick(&mut cached)), eight.install(|| tick(&mut replica)))
            } else {
                (eight.install(|| tick(&mut cached)), one.install(|| tick(&mut replica)))
            };
            assert_eq!(a, b);
            same(&cached, &replica);
            gun_commit |= cached.naval.engagements.values().any(|e| {
                e.last_hour == Some(h as u32)
                    && e.participants.iter().all(|side| !side.is_empty())
                    && e.ships.iter().any(|s| s.next_fire_hour[1] > h as u32)
            });
        }
    }
    assert!(gun_commit, "normal two-country contact must commit an actual light-gun combat hour");
    same(&reload(&cached), &reload(&replica));
}
#[test]
fn naval_design_stamp_memo_equals_a_fresh_read_and_rereads_when_the_counts_or_static_data_move() {
    use aoww_sim_land::unit_fuel::types::NavalDesignStampMemo;
    let fresh = |w: &World| NavalDesignStampMemo::default().stamp(w);
    let (mut w, _, ship, _, _, _) = aoww_core::testkit::fleet_fuel::fixture();
    let mut memo = NavalDesignStampMemo::default();
    let first = memo.stamp(&w);
    assert_eq!(first, fresh(&w));
    assert_eq!(memo.stamp(&w), first, "an unchanged world keeps the stamp");
    w.naval.history_start_day = Some(first.1.0.map_or(1, |day| day + 1));
    let second = memo.stamp(&w);
    assert_ne!(second, first);
    assert_eq!(second, fresh(&w));
    w.st = Arc::new((*w.st).clone());
    let third = memo.stamp(&w);
    assert_ne!(third.0, second.0, "new static data is a new address");
    assert_eq!(third, fresh(&w));
    assert_eq!(
        NavalFuelRatioMemo::new(naval_air_rules()).ship(&w, naval_air_rules(), ship),
        aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(&w, naval_air_rules(), ship)
    );
}
