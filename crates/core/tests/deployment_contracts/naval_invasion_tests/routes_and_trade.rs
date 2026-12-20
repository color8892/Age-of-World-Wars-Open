//! Naval invasion routes, sea trade shipments and closed passages.

use super::{FULL, NONE, Sailing, WarMode, World};
use aoww_core::sim::CountryId;
use aoww_core::sim::{Fleet, NO_HOP, NavalMission, Trade};
use aoww_core::testkit::logistics::create_naval_invasion;
use aoww_core::testkit::logistics::execute_naval_invasion;
use aoww_core::testkit::route::seed_route_control;
use aoww_core::testkit::scenarios::convoy_route;
use aoww_core::testkit::scenarios::division_upkeep;
use aoww_core::testkit::scenarios::naval_operations_hour;
use aoww_core::testkit::scenarios::raidable_convoys;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::scenarios::step_navy;
use aoww_core::testkit::scenarios::trade;
use aoww_core::testkit::steps::sailing_route;
use aoww_core::testkit::steps::sea_trade_route;
use aoww_core::testkit::steps::tick_naval_invasions;
use aoww_sim_naval_air::naval_invasion::convoy_engagement_roles;
use aoww_sim_naval_air::naval_invasion::naval_plan_target_planning_bonus;
use aoww_sim_naval_air::naval_invasion::refresh_sea_shipments;
use aoww_types::res;
use std::sync::Arc;

/// Synthetic routes exercise deployment and conservation without proprietary data.
pub(super) fn routed_fixture() -> (World, u16, u32, u32) {
    let (mut w, data) = aoww_core::testkit::coastal_world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let coasts: Vec<_> =
        (0..w.controller.len()).filter(|&p| w.controller[p] == ger && w.st.map.defs[p].coastal).map(|p| p as u32).collect();
    let source = coasts[0];
    let target = coasts[coasts.len() - 1];
    let d = w.divisions.iter_mut().find(|d| d.owner == ger).unwrap();
    d.loc = source;
    d.strength = FULL;
    d.org = FULL;
    let id = d.id;
    w.pools.convoys[ger as usize] = 100;
    seed_route_control(&mut w, ger, &[source], target);
    (w, ger, id, target)
}

#[test]
fn naval_invasion_real_target_state_changes_prep_days_and_checked_planning_only() {
    let (mut w, owner, id, target) = routed_fixture();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    let initial = aoww_core::sim::naval_invasion::naval_invasion_prepare_days_at_target(&w, CountryId(owner), &[id], target);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("target_naval".into(), script("enable={always=yes} naval_invasion_prep_days=10 naval_invasion_planning_bonus_speed=0.5"));
    w.state_grid.state_dynamic_mods[state].insert("target_naval".into());
    assert_eq!(aoww_core::sim::naval_invasion::naval_invasion_prepare_days_at_target(&w, CountryId(owner), &[id], target), initial + 10);
    let plan = create_naval_invasion(&mut w, CountryId(owner), target, &[id]).unwrap();
    let index = w.divisions.iter().position(|d| d.id == id).unwrap();
    w.divisions[index].army = NONE;
    w.divisions[index].front = aoww_types::CountryId(NONE);
    w.divisions[index].next = NO_HOP;
    w.divisions[index].order = NO_HOP;
    w.divisions[index].planning = 0;
    let division = *w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(naval_plan_target_planning_bonus(&w, aoww_core::sim::naval_air_rules(), &division), Some(0.5));
    let mut baseline = w.clone();
    baseline.state_grid.state_dynamic_mods[state].clear();
    division_upkeep(&mut baseline);
    division_upkeep(&mut w);
    assert!(w.divisions[index].planning > baseline.divisions[index].planning, "real planning production consumes target-state bonus");
    let planning = w.divisions[index].planning;
    let completed = w.naval.invasions.iter().find(|p| p.id == plan).unwrap().preparation_work;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(
        "target_naval".into(),
        script("enable={unknown_naval_gate=yes} naval_invasion_prep_days=10 naval_invasion_planning_bonus_speed=0.5"),
    );
    assert_eq!(naval_plan_target_planning_bonus(&w, aoww_core::sim::naval_air_rules(), &division), None);
    division_upkeep(&mut w);
    assert_eq!(w.divisions[index].planning, planning, "unknown expression freezes only this plan's new planning gain");
    tick_naval_invasions(&mut w);
    assert_eq!(
        w.naval.invasions.iter().find(|p| p.id == plan).unwrap().preparation_work,
        completed,
        "unknown target expression cannot extrapolate new work"
    );
}

#[test]
fn physical_voyage_path_limits_exposure_and_preserves_idle_stock() {
    let (mut w, ger, id, target) = routed_fixture();
    let s = Sailing { division: id, owner: ger, target, arrive_day: 100, convoys: 12 };
    let route = sailing_route(&w, &s).unwrap();
    assert!(aoww_core::sea_route::valid(&w.st.map, &route));
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.num_sea_zones = 2;
    st.prov_sea_zone.iter_mut().for_each(|z| *z = 1);
    for &p in route.provinces.iter().skip(1).take(route.provinces.len() - 2) {
        st.prov_sea_zone[p as usize] = 0;
    }
    w.logistics.transit.sailings.push(s);
    w.naval.sailing_routes.insert(id, route);
    assert_eq!(raidable_convoys(&w, CountryId(ger), Some(1)), 0);
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 20, Some(1)), 0);
    assert_eq!(raidable_convoys(&w, CountryId(ger), Some(0)), 12);
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 20, Some(0)), 12);
    assert_eq!(w.pools.convoys[ger as usize], 88);
    assert_eq!(w.logistics.transit.sailings[0].convoys, 0);
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().strength, 0);
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 20, None), 0);
}

#[test]
fn launch_requires_navigable_water_and_uses_graph_distance() {
    let (mut w, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
    w.naval.invasions[0].days_left = 0;
    let route = aoww_core::sea_route::find(&w.st.map, &[w.divisions.iter().find(|d| d.id == id).unwrap().loc], &[target]).unwrap();
    let days = execute_naval_invasion(&mut w, CountryId(ger), plan).unwrap();
    assert_eq!(days, ((route.distance_m as f32 / 1000.0 / (12.0 * 1.852 * 24.0)).ceil() as u32).max(1));
    assert_eq!(w.naval.sailing_routes[&id], route);
    let (mut blocked, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut blocked, CountryId(ger), target, &[id]).unwrap();
    blocked.naval.invasions[0].days_left = 0;
    let st = std::sync::Arc::get_mut(&mut blocked.st).unwrap();
    let map = std::sync::Arc::get_mut(&mut st.map).unwrap();
    for def in &mut map.defs {
        if def.kind == aoww_core::map::ProvKind::Sea {
            def.kind = aoww_core::map::ProvKind::Lake;
        }
    }
    let before = aoww_core::sim::world_day::checksum(&blocked);
    assert!(execute_naval_invasion(&mut blocked, CountryId(ger), plan).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&blocked), before, "route refusal must leave the plan and force untouched");
}

#[test]
fn saved_voyage_routes_resume_identically_with_one_and_eight_threads() {
    let (mut w, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
    w.naval.invasions[0].days_left = 0;
    execute_naval_invasion(&mut w, CountryId(ger), plan).unwrap();
    let path = aoww_core::testkit::TempSave::new("route");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _) = routed_fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.naval.sailing_routes, w.naval.sailing_routes);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let run = |mut world: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..8 {
                aoww_core::sim::world_day::step_day(&mut world);
            }
            aoww_core::sim::world_day::checksum(&world)
        })
    };
    assert_eq!(run(w, 1), run(loaded, 8));
}

#[test]
fn sea_trade_requires_ports_and_exposes_only_allocated_shipments() {
    let (mut w, ger, _, _) = routed_fixture();
    let pol = 1 - ger;
    assert!(sea_trade_route(&w, CountryId(ger), CountryId(pol)).is_none());
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    for p in 0..w.controller.len() {
        if st.map.defs[p].coastal {
            st.naval_bases[p] = 1;
        }
    }
    assert!(sea_trade_route(&w, CountryId(ger), CountryId(pol)).is_some());
    w.commerce.trade.trades[ger as usize] = vec![Trade { seller: pol, res: 0, factories: 3, manual: true, sea: true }];
    let expected = (aoww_core::sim::trade::deal_convoy_need(&w, aoww_types::CountryId(ger), &w.commerce.trade.trades[ger as usize][0])
        * 3.0)
        .ceil() as i32;
    assert!(expected > 0 && expected < 100);
    refresh_sea_shipments(&mut w, aoww_core::sim::naval_air_rules());
    assert_eq!(raidable_convoys(&w, CountryId(ger), None), expected);
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 100, None), expected);
    assert_eq!(w.pools.convoys[ger as usize], 100 - expected);
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 100, None), 0, "idle hulls cannot refill today's destroyed shipment");
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    for p in 0..w.controller.len() {
        if w.controller[p] == pol {
            st.naval_bases[p] = 0;
        }
    }
    assert!(sea_trade_route(&w, CountryId(ger), CountryId(pol)).is_none());
    refresh_sea_shipments(&mut w, aoww_core::sim::naval_air_rules());
    assert_eq!(raidable_convoys(&w, CountryId(ger), None), 0);
}

fn shipped_fixture() -> (World, [u16; 3]) {
    let (cols, rows) = (12, 6);
    let mut data = aoww_core::testkit::grid_data(cols, rows, &["GER", "POL", "ENG"], 2, 20);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let eng = data.tag("ENG").unwrap();
    for st in &mut data.states {
        if st.owner == Some(pol) || st.owner == Some(eng) {
            st.resources[res::TUNGSTEN] = 1000;
        }
    }
    let mut map = aoww_core::testkit::grid_map(cols, rows + 1, 1);
    for y in 0..rows {
        for x in [3, 7] {
            map.defs[1 + y * cols + x].kind = aoww_core::map::ProvKind::Sea;
        }
    }
    let mut w = aoww_core::sim::new_world(std::sync::Arc::new(map), &data, WarMode::None, 1.0);
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.num_sea_zones = 2;
    for p in 0..w.controller.len() {
        if st.map.defs[p].coastal {
            st.naval_bases[p] = 1;
        }
        if st.map.defs[p].kind == aoww_core::map::ProvKind::Sea {
            st.prov_sea_zone[p] = if p % 2 == 0 { 0 } else { 1 };
        }
    }
    assert!(!aoww_sim_economy::trade::land_connected(&mut w, ger, pol) && !aoww_sim_economy::trade::land_connected(&mut w, ger, eng));
    w.commerce.trade.trade_manual.fill(true);
    w.pools.convoys[ger as usize] = 8;
    for seller in [pol, eng] {
        w.commerce.trade.trades[ger as usize].push(Trade { seller, res: res::TUNGSTEN as u8, factories: 10, manual: true, sea: true });
    }
    trade(&mut w);
    (w, [ger, pol, eng])
}

#[test]
fn reopened_shortcut_replaces_a_still_open_trade_detour_on_both_query_and_tick() {
    let (mut w, [buyer, seller, _]) = shipped_fixture();
    let key = (buyer, seller);
    let shortest = w.naval.sea_trade_routes[&key].route.clone().unwrap();
    let [a, b, ..] = shortest.provinces[..] else { panic!("ports must be distinct") };
    let edge = (a.min(b), a.max(b));
    // Temporarily close the shortest coastal exit. Other departure ports
    // remain available and still produce a valid route after reopening.
    let map = Arc::get_mut(&mut Arc::get_mut(&mut w.st).unwrap().map).unwrap();
    map.sea_passages.insert(edge, aoww_core::sea_passage::Passage { name: "blocked".into(), rule: None });
    trade(&mut w);
    let detour = w.naval.sea_trade_routes[&key].route.clone().unwrap();
    assert!(detour.distance_m > shortest.distance_m);
    assert!(w.naval.sea_trade_routes[&key].blocked.contains(&edge));

    Arc::get_mut(&mut Arc::get_mut(&mut w.st).unwrap().map).unwrap().sea_passages.remove(&edge);
    assert!(aoww_core::testkit::scenarios::convoy_route_open(&w, CountryId(buyer), &detour, false));
    assert_eq!(sea_trade_route(&w, CountryId(buyer), CountryId(seller)).as_ref(), Some(&shortest));
    assert_eq!(w.naval.sea_trade_routes[&key].route.as_ref(), Some(&detour));
    trade(&mut w);
    assert_eq!(w.naval.sea_trade_routes[&key].route.as_ref(), Some(&shortest));
    assert!(w.naval.sea_trade_routes[&key].blocked.is_empty());
}

#[test]
fn scarce_trade_convoys_share_delivery_and_exposure_and_loss_is_bounded() {
    let (mut w, [ger, pol, eng]) = shipped_fixture();
    assert_eq!(w.naval.sea_shipments.len(), 2);
    assert!(w.naval.sea_shipments.iter().all(|s| s.convoys == 4));
    assert_eq!(w.commerce.trade.res_exported[pol as usize][res::TUNGSTEN], 40);
    assert_eq!(w.commerce.trade.res_exported[eng as usize][res::TUNGSTEN], 40);
    assert_eq!(w.commerce.trade.res_imported[ger as usize][res::TUNGSTEN], 80);
    // Surplus hulls remain idle for this day; neither another zone nor another
    // enemy's raid may allocate them again after the ledger loses its ships.
    w.pools.convoys[ger as usize] += 100;
    let initial = w.naval.sea_shipments.iter().map(|s| s.convoys).sum::<u32>();
    let mut sunk = 0;
    for _enemy in [pol, eng] {
        for zone in [0, 1] {
            sunk += sink_convoys(&mut w, CountryId(ger), 100, Some(zone));
        }
    }
    assert_eq!(sunk, initial as i32);
    assert_eq!(w.pools.convoys[ger as usize], 100);
    assert_eq!(raidable_convoys(&w, CountryId(ger), None), 0);
}

#[test]
fn two_enemies_raid_multiple_zones_without_refilling_the_daily_shipments() {
    let (mut w, [ger, pol, eng]) = shipped_fixture();
    let initial = w.naval.sea_shipments.iter().map(|s| s.convoys).sum::<u32>();
    w.pools.convoys[ger as usize] += 100;
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.pools.fuel.fill(1_000_000);
    let mut next = 1000;
    for owner in [pol, eng] {
        w.wars.declare(owner, ger);
        w.pools.submarines[owner as usize] = 80;
        let port = w.controller.iter().enumerate().find(|&(p, &c)| c == owner && w.st.map.defs[p].coastal).unwrap().0 as u32;
        for zone in [0, 1] {
            w.naval.fleet_registry.fleets.push(Fleet {
                id: next,
                owner,
                base_prov: port,
                target_zone: Some(zone),
                mission: NavalMission::ConvoyRaiding,
                capitals: 0,
                screens: 0,
                submarines: 40,
                mission_efficiency: 100,
            });
            next += 1;
        }
    }
    step_navy(&mut w);
    // v165's public projection does not settle combat. Resolve the actual
    // hourly raids, retaining the same daily shipment ledger throughout.
    for hour in 0..24 {
        naval_operations_hour(&mut w, hour);
    }
    for owner in [pol, eng] {
        for zone in [0, 1] {
            assert!(w.war.zones.raiders[zone][owner as usize] > 0);
        }
    }
    assert_eq!(108 - w.pools.convoys[ger as usize], initial as i32);
    assert_eq!(w.pools.convoys[ger as usize], 100);
    assert_eq!(raidable_convoys(&w, CountryId(ger), None), 0);
    assert!(w.naval.sea_shipments.iter().all(|s| s.convoys == 0));
    // A repeated accepted hour and the following hour cannot allocate reserves.
    naval_operations_hour(&mut w, 23);
    naval_operations_hour(&mut w, 24);
    assert_eq!(w.pools.convoys[ger as usize], 100);
}

#[test]
fn actual_convoy_engagement_intel_counts_deployed_trade_before_losses_not_reserves() {
    let (mut w, [owner, raider, _]) = shipped_fixture();
    let zone = 0;
    let deployed = convoy_engagement_roles(&w, aoww_core::sim::naval_air_rules(), CountryId(owner), Some(zone)).0;
    assert!(deployed > 0);
    w.pools.convoys[owner as usize] += 100;
    assert_eq!(convoy_engagement_roles(&w, aoww_core::sim::naval_air_rules(), CountryId(owner), Some(zone)), (deployed, 0));
    let sources = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.sources;
    sources.coefficients.insert("NAVAL_COMBAT_CIVILIAN_INTEL_OVER_OPPONENT_PER_TRADE_CONVOY".into(), 1.0);
    sources.coefficients.insert("NAVAL_COMBAT_CIVILIAN_INTEL_FACTOR".into(), 1.0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = Default::default();
    w.pools.fuel.fill(1_000_000);
    w.wars.declare(raider, owner);
    w.pools.submarines[raider as usize] = 40;
    let port = w.controller.iter().enumerate().find(|&(p, &c)| c == raider && w.st.map.defs[p].coastal).unwrap().0 as u32;
    w.naval.fleet_registry.fleets.push(Fleet {
        id: 1000,
        owner: raider,
        base_prov: port,
        target_zone: Some(zone),
        mission: NavalMission::ConvoyRaiding,
        capitals: 0,
        screens: 0,
        submarines: 40,
        mission_efficiency: 100,
    });
    naval_operations_hour(&mut w, 0);
    let receipt = w.intel.source_pools.iter().find(|p| p.observer == raider && p.target == owner).unwrap();
    assert_eq!(receipt.pending_micro[0], deployed as u64 * 1_000_000);
    let before = w.intel.source_pools.clone();
    naval_operations_hour(&mut w, 0);
    assert_eq!(w.intel.source_pools, before, "same accepted hourly convoy event cannot issue another intel receipt");
}

#[test]
fn damaged_shipments_save_and_resume_losses_without_exposing_idle_hulls() {
    let (mut w, [ger, _, _]) = shipped_fixture();
    w.pools.convoys[ger as usize] += 100;
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 2, Some(0)), 2);
    assert!(w.naval.sea_shipments.iter().all(|s| s.convoys == 3));
    let path = aoww_core::testkit::TempSave::new("shipment-resume");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = shipped_fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.naval.sea_shipments, w.naval.sea_shipments);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 100, Some(1)), 6);
    assert_eq!(sink_convoys(&mut loaded, CountryId(ger), 100, Some(1)), 6);
    assert_eq!(loaded.pools.convoys[ger as usize], 100);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(sink_convoys(&mut loaded, CountryId(ger), 100, None), 0);
}

#[test]
fn missing_sea_control_and_convoys_reject_launch_atomically() {
    let (mut w, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
    w.naval.invasions[0].days_left = 0;
    let fleets = w.naval.fleet_registry.fleets.clone();
    w.naval.fleet_registry.fleets.clear();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(execute_naval_invasion(&mut w, CountryId(ger), plan).map_err(|e| e.to_string()), Err("沿途海域制海權不足".to_owned()));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(w.naval.sailing_routes.is_empty());
    w.naval.fleet_registry.fleets = fleets;
    w.pools.convoys[ger as usize] = 0;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(execute_naval_invasion(&mut w, CountryId(ger), plan).map_err(|e| e.to_string()), Err("运输船不足".to_owned()));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn a_closed_political_passage_stops_an_existing_voyage() {
    let (mut w, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
    w.naval.invasions[0].days_left = 0;
    execute_naval_invasion(&mut w, CountryId(ger), plan).unwrap();
    let route = w.naval.sailing_routes[&id].clone();
    let origin = route.provinces[0];
    let a = route.provinces[1];
    let b = route.provinces[2];
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::get_mut(&mut st.map)
        .unwrap()
        .sea_passages
        .insert((a.min(b), a.max(b)), aoww_core::sea_passage::Passage { name: "unknown-closed".into(), rule: None });
    w.day = w.logistics.transit.sailings[0].arrive_day;
    let stock = w.pools.convoys[ger as usize];
    tick_naval_invasions(&mut w);
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(w.naval.sailing_routes.is_empty());
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().loc, origin);
    assert_eq!(w.pools.convoys[ger as usize], stock);
}

#[test]
fn enemy_controlled_strait_rejects_a_prepared_command_without_side_effects() {
    let (mut w, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
    w.naval.invasions[0].days_left = 0;
    let from = w.divisions.iter().find(|d| d.id == id).unwrap().loc;
    let route = convoy_route(&w, CountryId(ger), &[from], &[target], true).unwrap();
    let pol = 1 - ger;
    w.wars.declare(ger, pol);
    w.controller[1] = aoww_types::CountryId(pol);
    let (rule, _) = aoww_core::pdx::parse(
        "required_provinces = { 1 } enemy = { army = no trade = no } friend = { army = yes trade = yes } neutral = { army = yes trade = yes }",
    );
    let a = route.provinces[1];
    let b = route.provinces[2];
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::get_mut(&mut st.map).unwrap().sea_passages.insert(
        (a.min(b), a.max(b)),
        aoww_core::sea_passage::Passage {
            name: "enemy-strait".into(),
            rule: Some(aoww_core::pdx::Script::from_block(&rule, &Default::default())),
        },
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(execute_naval_invasion(&mut w, CountryId(ger), plan).map_err(|e| e.to_string()), Err("沒有可通航的海上路徑".to_owned()));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(w.naval.sailing_routes.is_empty());
}

#[test]
fn a_closed_passage_cannot_capture_a_beach_before_the_daily_return_check() {
    for closed in [false, true] {
        let (mut w, ger, id, target) = routed_fixture();
        w.divisions.retain(|d| d.id == id);
        aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
        aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
        let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
        w.naval.invasions[0].days_left = 0;
        execute_naval_invasion(&mut w, CountryId(ger), plan).unwrap();
        let enemy = 1 - ger;
        w.wars.declare(ger, enemy);
        w.controller[target as usize] = aoww_types::CountryId(enemy);
        if closed {
            let route = &w.naval.sailing_routes[&id];
            let (a, b) = (route.provinces[1], route.provinces[2]);
            let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
            std::sync::Arc::get_mut(&mut st.map)
                .unwrap()
                .sea_passages
                .insert((a.min(b), a.max(b)), aoww_core::sea_passage::Passage { name: "closed-before-combat".into(), rule: None });
        }
        w.day = w.logistics.transit.sailings[0].arrive_day;
        aoww_core::testkit::scenarios::supply(&mut w);
        aoww_core::testkit::steps::rebuild_front(&mut w);
        aoww_core::testkit::steps::hours(&mut w);
        assert_eq!(w.controller[target as usize], if closed { enemy } else { ger });
    }
}

#[test]
fn a_return_voyage_cannot_use_a_friendly_port_beyond_a_closed_passage() {
    let (mut w, ger, id, target) = routed_fixture();
    let plan = create_naval_invasion(&mut w, CountryId(ger), target, &[id]).unwrap();
    w.naval.invasions[0].days_left = 0;
    execute_naval_invasion(&mut w, CountryId(ger), plan).unwrap();
    let route = &w.naval.sailing_routes[&id];
    let (a, b) = (route.provinces[1], route.provinces[2]);
    let enemy = 1 - ger;
    w.wars.declare(ger, enemy);
    for (p, controller) in w.controller.iter_mut().enumerate() {
        if w.st.map.defs[p].coastal {
            *controller = aoww_types::CountryId(enemy);
        }
    }
    w.controller[target as usize] = aoww_types::CountryId(ger);
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_bases[target as usize] = 1;
    st.naval_base_provinces = vec![target];
    std::sync::Arc::get_mut(&mut st.map)
        .unwrap()
        .sea_passages
        .insert((a.min(b), a.max(b)), aoww_core::sea_passage::Passage { name: "closed-return".into(), rule: None });
    let stock = w.pools.convoys[ger as usize];
    tick_naval_invasions(&mut w);
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(w.naval.sailing_routes.is_empty());
    assert!(!w.divisions.iter().any(|d| d.id == id));
    assert_eq!(w.pools.convoys[ger as usize], stock);
}
