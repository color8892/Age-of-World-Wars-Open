//! Bounded invocation-local blockade witnesses.
use aoww_core::map::ProvKind;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NavalMission;
use aoww_core::sim::Wars;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::current_domestic_supply_plan;
use aoww_core::testkit::scenarios::funded_sea_supply;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::route_blockaded;
use aoww_core::testkit::scenarios::route_blockaded_memo;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use aoww_sim_naval_air::sea_access::SeaBalanceMemo;
use std::collections::BTreeSet;
use std::sync::Arc;

fn complete_bytes(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("sea-balance");
    aoww_core::sim::save_state::save_to(w, &path).expect("public complete sea balance save succeeds");
    aoww_core::save::read(&path).unwrap()
}
fn fixture() -> World {
    // Existing legally registered named ships and actual completed sea travel.
    let (mut w, _, _) = aoww_core::testkit::observation::navy();
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.buildings.local_supply.fill(0);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.pools.convoys.fill(100);
    w.equipment.train_stockpiles.fill(10000);
    let home_ports: Vec<_> = w.naval.runtime.active_ships().filter_map(|s| s.home_port).collect();
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = vec![61, 62, 63];
    st.naval_bases[61] = 1;
    st.naval_bases[62] = 1;
    st.naval_bases[63] = 5;
    for port in home_ports {
        st.naval_bases[port as usize] = st.naval_bases[port as usize].max(1);
        st.naval_base_provinces.push(port);
    }
    st.naval_base_provinces.sort_unstable();
    st.naval_base_provinces.dedup();
    st.sea_zone_air_zone = vec![0];
    w.war.zones.air_superiority.fill(None);
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 20.0;
    d.railway_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61, 62], 1));
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.iter().filter(|s| s.owner == 0).count() >= 2);
    assert!(w.naval.sea_supply_shipments.iter().filter(|s| s.owner == 0).any(|s| s.route.provinces.len() >= 4));
    assert!(w.naval.fleet_registry.fleets.len() >= 2);
    complete_bytes(&w);
    w
}
/// Production funding twice (fresh memo each time) plus, for every shipment, the memoized
/// blockade answer against the uncached `route_blockaded`. Returns whether any route was blockaded.
fn compare_funding(w: &World) -> usize {
    let plan = current_domestic_supply_plan(w);
    let bytes = complete_bytes(w);
    let payload = aoww_core::testkit::world_bytes(w);
    let checksum = aoww_core::sim::world_day::checksum(w);
    let first = funded_sea_supply(w, &plan);
    let second = funded_sea_supply(w, &plan);
    assert_eq!(first.deliveries, second.deliveries);
    assert_eq!(first.routes, second.routes);
    assert_eq!(first.edge_used, second.edge_used);
    let mut memo = SeaBalanceMemo::default();
    let mut blockaded = 0;
    for s in &w.naval.sea_supply_shipments {
        let cached = route_blockaded_memo(w, CountryId(s.owner), &s.route, &mut memo);
        assert_eq!(cached, route_blockaded(w, CountryId(s.owner), &s.route));
        blockaded += cached as usize;
    }
    assert_eq!(bytes, complete_bytes(w));
    assert_eq!(payload, aoww_core::testkit::world_bytes(w));
    assert_eq!(checksum, aoww_core::sim::world_day::checksum(w));
    blockaded
}
#[test]
fn sea_supply_balance_memo_full_funding_header_and_routes_match_the_uncached_reference() {
    let w = fixture();
    compare_funding(&w);
    assert!(!funded_sea_supply(&w, &current_domestic_supply_plan(&w)).deliveries.is_empty());
    let mut restored = w.clone();
    aoww_core::testkit::load_complete(&mut restored, complete_bytes(&w)).expect("baseline fixture passes complete public reader");
    // A formally accepted same-hour order also retains full-save equality.
    let mut ordered = w.clone();
    let fleet = ordered.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut ordered,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Hold,
            target_zone: None,
        }),
    );
    assert_eq!(ordered.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().mission, NavalMission::Hold);
    compare_funding(&ordered);
}
#[test]
fn sea_supply_balance_memo_same_zone_routes_owner_key_invalid_zone_and_short_circuit() {
    let w = fixture();
    let routes: Vec<_> = w.naval.sea_supply_shipments.iter().filter(|s| s.owner == 0).map(|s| s.route.clone()).collect();
    assert_ne!(routes[0].provinces, routes[1].provinces);
    let mut memo = SeaBalanceMemo::default();
    for route in &routes {
        // Twice: the second answer comes from the cache and must not differ.
        assert_eq!(route_blockaded_memo(&w, CountryId(0), route, &mut memo), route_blockaded(&w, CountryId(0), route));
        assert_eq!(route_blockaded_memo(&w, CountryId(0), route, &mut memo), route_blockaded(&w, CountryId(0), route));
    }
    assert!(
        aoww_core::testkit::scenarios::naval_balance(&w, aoww_types::ids::CountryId(0), 0).0 > 0,
        "the fixture really has active friendly fleets in the zone"
    );
    let mut other_owner = SeaBalanceMemo::default();
    for owner in [0, 1] {
        assert_eq!(
            route_blockaded_memo(&w, CountryId(owner), &routes[0], &mut other_owner),
            route_blockaded(&w, CountryId(owner), &routes[0])
        );
    }
    let p = routes[0].provinces[1];
    // This predicate does not validate physical routes: preserve its handling
    // of unknown provinces/zones and its any short circuit independently.
    let invalid = aoww_core::sea_route::SeaRoute { provinces: vec![61, u32::MAX, p, p, 63], distance_m: 0 };
    let mut short = SeaBalanceMemo::default();
    assert!(route_blockaded_memo(&w, CountryId(1), &invalid, &mut short));
    assert_eq!(route_blockaded_memo(&w, CountryId(1), &invalid, &mut short), route_blockaded(&w, CountryId(1), &invalid));
    assert_eq!(route_blockaded_memo(&w, CountryId(0), &invalid, &mut memo), route_blockaded(&w, CountryId(0), &invalid));
    // An extant sea province can also map beyond the zone table. It must not
    // query a balance, and the next valid sea province must still be visited.
    let occupied: BTreeSet<_> = w.naval.navigation_runtime.fleets.iter().filter_map(|row| row.province()).collect();
    let invalid_p =
        w.st.map
            .defs
            .iter()
            .enumerate()
            .find(|&(q, def)| def.kind == ProvKind::Sea && q as u32 != p && !occupied.contains(&(q as u32)))
            .map(|(q, _)| q as u32)
            .expect("fixture has a sea province outside the live fleet positions");
    let mut mapped = w.clone();
    let beyond = mapped.st.num_sea_zones as u16;
    Arc::make_mut(&mut mapped.st).prov_sea_zone[invalid_p as usize] = beyond;
    let only_invalid = aoww_core::sea_route::SeaRoute { provinces: vec![61, invalid_p, 63], distance_m: 0 };
    let then_valid = aoww_core::sea_route::SeaRoute { provinces: vec![61, invalid_p, p, 63], distance_m: 0 };
    let mut bounds = SeaBalanceMemo::default();
    assert!(!route_blockaded_memo(&mapped, CountryId(1), &only_invalid, &mut bounds));
    assert_eq!(
        route_blockaded_memo(&mapped, CountryId(1), &only_invalid, &mut bounds),
        route_blockaded(&mapped, CountryId(1), &only_invalid)
    );
    assert!(route_blockaded_memo(&mapped, CountryId(1), &then_valid, &mut bounds));
    assert_eq!(route_blockaded_memo(&mapped, CountryId(1), &then_valid, &mut bounds), route_blockaded(&mapped, CountryId(1), &then_valid));
    let empty = aoww_core::sea_route::SeaRoute::default();
    assert!(!route_blockaded_memo(&w, CountryId(0), &empty, &mut memo));
    assert_eq!(route_blockaded_memo(&w, CountryId(0), &empty, &mut memo), route_blockaded(&w, CountryId(0), &empty));
}
#[test]
fn sea_supply_balance_memo_fresh_invocation_reads_same_hour_fleet_and_political_changes() {
    let seed = fixture();
    compare_funding(&seed);
    let original = aoww_core::testkit::scenarios::naval_balance(&seed, aoww_types::ids::CountryId(0), 0);
    let hour = aoww_core::sim::nuclear_strikes::military_hour(&seed);
    let own = seed.naval.fleet_registry.fleets.iter().position(|f| f.owner == 0).unwrap();
    for change in 0..9 {
        let mut w = seed.clone();
        match change {
            0 => {
                let id = w.naval.fleets[&w.naval.fleet_registry.fleets[own].id];
                let row = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == id.0).unwrap();
                assert!(row.route.len() > 1);
                row.leg = 0;
                row.progress_mm = 0;
                assert_eq!(naval_order_zone(&w, &w.naval.fleet_registry.fleets[own]), None);
            }
            1 => w.naval.fleet_registry.fleets[own].mission = NavalMission::Hold,
            2 => w.pools.fuel[0] = 0,
            3 => w.alive[0] = false,
            4 => {
                let port = w.naval.fleet_registry.fleets[own].base_prov as usize;
                w.controller[port] = aoww_types::CountryId(1);
            }
            5 => w.wars = Wars::new(w.st.n_countries),
            6 => {
                w.wars = Wars::new(w.st.n_countries);
                w.diplomacy.factions.leader[0] = Some(0);
                w.diplomacy.factions.leader[1] = Some(0);
            }
            7 => w.war.zones.air_superiority[0] = Some((0, 100)),
            _ => w.war.zones.air_superiority[0] = Some((1, 100)),
        }
        assert_eq!(aoww_core::sim::nuclear_strikes::military_hour(&w), hour);
        assert_ne!(
            aoww_core::testkit::scenarios::naval_balance(&w, aoww_types::ids::CountryId(0), 0),
            original,
            "mutation {change} must exercise a read input"
        );
        // These direct input perturbations are predicate-only witnesses:
        // alive/ownership/cursor changes can be an unsettled World between
        // transactions. Do not claim their bytes pass the full save reader.
        // The valid baseline and formal-order funding scenario above cover
        // complete public Header/payload equality and actual funding output.
        let mut fresh = SeaBalanceMemo::default();
        for shipment in &seed.naval.sea_supply_shipments {
            assert_eq!(
                route_blockaded_memo(&w, CountryId(0), &shipment.route, &mut fresh),
                route_blockaded(&w, CountryId(0), &shipment.route)
            );
        }
    }
}

#[test]
fn sea_funding_cache_observes_blockade_changes_not_irrelevant_strength_changes() {
    use aoww_sim_economy::supply::sea_funding::{build_cached_sea_funding, sea_funding_matches};
    let mut w = fixture();
    w.naval.sea_supply_shipments.retain(|s| s.owner == 0);
    let host = aoww_core::sim::economy_rules();
    let plan = current_domestic_supply_plan(&w);
    let full = funded_sea_supply(&w, &plan);
    assert!(!full.deliveries.is_empty());
    let entry = build_cached_sea_funding(&w, host, &plan, &w.logistics.rail_connected, full.deliveries.clone(), full.edge_used.clone());
    assert_eq!(entry.shipment_zones, [(0, 0)]);
    assert_eq!(entry.blockades, [false]);
    let matches = |w: &World| {
        sea_funding_matches(w, host, &entry, &plan.graph, &plan.roots, &plan.nodes, &plan.allocation, &w.logistics.rail_connected)
    };
    assert!(matches(&w));
    let own = w.naval.fleet_registry.fleets.iter().position(|f| f.owner == 0).unwrap();
    w.naval.fleet_registry.fleets[own].screens += 1;
    assert!(matches(&w));
    let changed = funded_sea_supply(&w, &plan);
    assert_eq!(changed.deliveries, full.deliveries);
    assert_eq!(changed.edge_used, full.edge_used);
    w.naval.fleet_registry.fleets[own].mission = NavalMission::Hold;
    assert!(!matches(&w));
    assert!(funded_sea_supply(&w, &plan).deliveries.is_empty());
    w.wars = Wars::new(w.st.n_countries);
    assert!(matches(&w));
    assert_eq!(funded_sea_supply(&w, &plan).deliveries, full.deliveries);
}

#[test]
fn sea_funding_tracks_only_exporter_paths_and_live_port_budgets() {
    use aoww_sim_economy::supply::GroundSupplyPlan;
    use aoww_sim_economy::supply::sea_funding::{build_cached_sea_funding, sea_funding_matches};
    let mut w = fixture();
    w.naval.sea_supply_shipments.retain(|s| s.owner == 0);
    let host = aoww_core::sim::economy_rules();
    let mut plan = current_domestic_supply_plan(&w);
    let full = funded_sea_supply(&w, &plan);
    assert!(!full.deliveries.is_empty());
    let entry = build_cached_sea_funding(&w, host, &plan, &w.logistics.rail_connected, full.deliveries.clone(), full.edge_used.clone());
    let hit = |w: &World, plan: &GroundSupplyPlan| {
        sea_funding_matches(w, host, &entry, &plan.graph, &plan.roots, &plan.nodes, &plan.allocation, &w.logistics.rail_connected)
    };
    let (owner, port, _, _) = *entry.sources.iter().find(|r| r.2 && r.3 != 0).unwrap();
    assert_eq!(owner, 0);
    let target = full.deliveries[0].1 as usize;
    // A domestic rebuild can replace both Arcs. Unrelated train ratios
    // and last-mile reach do not change a shipment's export budget.
    plan.nodes = Arc::new((*plan.nodes).clone());
    Arc::make_mut(&mut plan.graph).train_scale[1] = 0;
    Arc::make_mut(&mut plan.nodes).iter_mut().find(|n| n.province == port).unwrap().reach.clear();
    assert!(hit(&w, &plan));
    let same = funded_sea_supply(&w, &plan);
    assert_eq!((same.deliveries, same.edge_used), (full.deliveries, full.edge_used));
    let scale = plan.graph.train_scale[0];
    Arc::make_mut(&mut plan.graph).train_scale[0] = 0;
    assert!(!hit(&w, &plan));
    Arc::make_mut(&mut plan.graph).train_scale[0] = scale;
    let origin = w.capital[0];
    w.capital[0] = aoww_types::ProvinceId(port);
    assert!(!hit(&w, &plan));
    w.capital[0] = origin;
    let domestic_slot = plan.nodes.iter().position(|n| n.province == port).unwrap();
    let original = plan.allocation.node_used[domestic_slot];
    Arc::make_mut(&mut plan.allocation).node_used[domestic_slot] = u32::MAX;
    assert!(!hit(&w, &plan));
    Arc::make_mut(&mut plan.allocation).node_used[domestic_slot] = original;
    assert!(hit(&w, &plan));
    w.logistics.supply_disruption[target] = u32::MAX;
    assert!(!hit(&w, &plan));
    assert!(funded_sea_supply(&w, &plan).deliveries.iter().all(|row| row.1 as usize != target));
}

#[test]
fn export_components_preserve_payment_order_and_capacity_across_cold_and_warm_passes() {
    use aoww_core::sim::naval_air_rules;
    use aoww_sim_naval_air::sea_supply::funding::delivery_allocation;
    let mut w = fixture();
    // Both exporters need unblocked shipments and independent domestic networks.
    w.wars = Wars::new(w.st.n_countries);
    w.capital[1] = aoww_types::ProvinceId(12);
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_political_power = 1").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    let st = Arc::make_mut(&mut w.st);
    for (port, level) in [(72, 1), (71, 1), (70, 5)] {
        st.naval_bases[port] = level;
        st.naval_base_provinces.push(port as u32);
    }
    st.naval_base_provinces.sort_unstable();
    st.naval_base_provinces.dedup();
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[12, 24, 36, 48, 60, 72, 71], 1));
    // fixture() already paid today's plan before we added the other coast.
    w.naval.sea_supply_day = u32::MAX;
    prepare_sea_supply(&mut w);
    let orders = std::mem::take(&mut w.naval.sea_supply_shipments);
    for owner in [0, 1] {
        let mut sources = orders.iter().filter(|s| s.owner == owner).cycle();
        for _ in 0..48 {
            let mut s = sources.next().expect("each exporter has a domestic route").clone();
            s.initial_convoys = 1;
            s.convoys = 1;
            s.capacity100 = 19;
            w.naval.sea_supply_shipments.push(s);
        }
    }
    // Shared reservations are deducted before distributing the remaining
    // hulls. Deliberately leave the second owner short.
    w.pools.convoys[1] = 31;
    for ordered in [true, false] {
        if !ordered {
            w.naval.sea_supply_shipments.rotate_left(17);
        }
        let plan = current_domestic_supply_plan(&w);
        let reference = funded_sea_supply(&w, &plan);
        for owner in [0, 1] {
            assert!(reference.deliveries.iter().filter(|row| row.0 == owner).count() > 1);
        }
        assert!(reference.edge_used.iter().any(|&n| n > 0));
        for threads in [1, 8] {
            let trial = w.clone();
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                for _ in 0..2 {
                    let (rows, used) = delivery_allocation(&trial, naval_air_rules(), &plan);
                    let parallel = ordered && threads > 1 && std::env::var_os("AOWW_SCRIPT_AUDIT").is_none();
                    assert_eq!(aoww_sim_naval_air::sea_supply::funding::last_export_batches(), if parallel { 2 } else { 0 });
                    assert_eq!(rows, reference.deliveries);
                    assert_eq!(used, reference.edge_used);
                }
            });
        }
    }
}
