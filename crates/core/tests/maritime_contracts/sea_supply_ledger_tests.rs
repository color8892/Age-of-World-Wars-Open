//! Deferred actual multi-port supply, shared land/export rails and sea-ledger fixtures.
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::FlowReach;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::allied_port_allowances;
use aoww_core::testkit::scenarios::domestic_supply_plan;
use aoww_core::testkit::scenarios::funded_sea_supply;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::rail_capacity_land;
use aoww_core::testkit::scenarios::refresh_supply_demand;
use aoww_core::testkit::scenarios::sea_supply_deliveries;
use aoww_core::testkit::scenarios::spread_flow;
use aoww_core::testkit::scenarios::state_sea_supply;
use aoww_core::testkit::scenarios::supply_seeds;
use aoww_sim_naval_air::sea_supply::port_capacity100;
use aoww_world::RAIL_LAND;
use aoww_world::RAIL_NAVAL;
use std::sync::Arc;

fn fixture(two_destinations: bool) -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    w.buildings.local_supply.fill(0);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.pools.convoys[0] = 100;
    w.equipment.train_stockpiles.fill(10000);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = if two_destinations { vec![61, 62, 63, 64] } else { vec![61, 62, 63] };
    st.naval_bases[61] = 1;
    st.naval_bases[62] = 1;
    st.naval_bases[63] = 5;
    if two_destinations {
        st.naval_bases[64] = 5;
    }
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 20.0;
    d.railway_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61, 62], 1));
    w
}
fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_sea_supply(w, &mut b);
    b.written().map_err(String::from)
}
#[test]
fn convoy_handover_retires_only_departed_owners_and_preserves_the_validator() {
    use aoww_core::sim::naval_invasion::SeaShipment;
    use aoww_core::testkit::scenarios::reconcile_forces;
    let mut w = fixture(false);
    prepare_sea_supply(&mut w);
    let mut survivor = w.naval.sea_supply_shipments[0].clone();
    survivor.owner = 1;
    w.naval.sea_supply_shipments.push(survivor.clone());
    w.naval.sea_supply_funded = vec![(0, 63, 100), (1, 63, 200)];
    w.naval.sea_shipments.push(SeaShipment { owner: 0, seller: 1, convoys: 1, route: survivor.route.clone(), ..Default::default() });
    w.pools.convoys[1] = 100;
    assert!(encode(&mut w).is_ok());

    w.pools.convoys[0] = 0;
    reconcile_forces(&mut w);
    assert!(encode(&mut w).is_err(), "a live owner's overbooking must still be rejected");
    assert_eq!(w.naval.sea_supply_shipments.len(), 3);

    w.alive[0] = false;
    let stock = w.pools.convoys.clone();
    reconcile_forces(&mut w);
    assert_eq!(w.pools.convoys, stock, "the convoy transfer has already settled");
    assert!(w.naval.sea_shipments.is_empty());
    assert_eq!(w.naval.sea_supply_shipments, vec![survivor]);
    assert_eq!(w.naval.sea_supply_funded, vec![(1, 63, 200)]);
    assert_eq!(w.naval.sea_supply_day, w.day);
    assert!(encode(&mut w).is_ok());

    w.alive[1] = false;
    reconcile_forces(&mut w);
    assert!(w.naval.sea_supply_shipments.is_empty());
    assert!(w.naval.sea_supply_funded.is_empty());
    assert_eq!(w.naval.sea_supply_day, u32::MAX);
    assert!(encode(&mut w).is_ok());
}

#[test]
fn sea_supply_v158_two_export_ports_jointly_fund_one_receiving_port() {
    let mut w = fixture(false);
    prepare_sea_supply(&mut w);
    assert_eq!(w.naval.sea_supply_shipments.len(), 2);
    assert_eq!(w.naval.sea_supply_shipments.iter().map(|s| s.route.provinces[0]).collect::<Vec<_>>(), vec![61, 62]);
    assert!(w.naval.sea_supply_shipments.iter().all(|s| s.route.provinces.last() == Some(&63)));
    assert_eq!(sea_supply_deliveries(&w).iter().map(|d| d.2).sum::<u32>(), 1600);
    // Live unloading damage applies once to the destination shared by both voyages.
    w.logistics.supply_disruption[63] = 5000;
    let live = sea_supply_deliveries(&w).iter().map(|d| d.2).sum::<u32>();
    assert!(live <= port_capacity100(&w, 63));
}
#[test]
fn sea_supply_v158_import_ports_combine_last_mile_in_one_demand_province() {
    let mut w = fixture(true);
    for id in 0..6 {
        w.divisions.push(Division {
            id,
            owner: aoww_types::CountryId(0),
            loc: 64,
            strength: 1000,
            template_id: u8::MAX,
            ..Default::default()
        });
    }
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.supply_demand[64], 600);
    let mut largest = 0;
    let mut reach = FlowReach::default();
    for (p, seed) in supply_seeds(&w) {
        spread_flow(&w.st, &w.buildings.supply_drop, &w.controller, p, seed, &mut reach);
        for &(q, f) in reach.iter() {
            if q == 64 {
                largest = largest.max(f.value());
            }
        }
    }
    assert!(w.supply[64] > largest, "actual demand can combine ports rather than keeping only the best source");
    assert_eq!(w.supply[64], 600);
    assert_eq!(w.logistics.supply_ratio[64], 1000);
}
#[test]
fn sea_supply_v158_domestic_and_exports_share_the_same_rail_receipt() {
    let mut w = fixture(false);
    // The native minimum railway flow (5.0) would otherwise lift this 3.0 bottleneck.
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.railway_base_flow = 3.0;
    d.railway_min_flow = 0.0;
    w.divisions.push(Division {
        id: 100,
        owner: aoww_types::CountryId(0),
        loc: 61,
        strength: 1000,
        template_id: u8::MAX,
        ..Default::default()
    });
    prepare_sea_supply(&mut w);
    let plan = domestic_supply_plan(&w);
    let sea = funded_sea_supply(&w, &plan);
    assert!(plan.allocation.delivered[61] > 0);
    assert!(!sea.deliveries.is_empty());
    for (i, e) in plan.graph.edges.iter().enumerate() {
        assert!(plan.allocation.edge_used[i] + sea.edge_used[i] <= e.capacity, "shared physical rail {:?}", (e.a, e.b));
    }
    assert_eq!(sea.deliveries.iter().map(|d| d.2).sum::<u32>(), 200);
}
#[test]
fn sea_supply_v158_multiple_sources_roundtrip_and_refuse_lossy_v157() {
    let mut w = fixture(false);
    prepare_sea_supply(&mut w);
    let bytes = encode(&mut w).unwrap();
    let mut restored = fixture(false);
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_sea_supply(&mut restored, &mut b);
    // A full load rebuilds the live rail network after its sections; this section-only read does it explicitly.
    rail_capacity_land(&mut restored);
    assert!(!b.is_err());
    assert_eq!(restored.naval.sea_supply_shipments, w.naval.sea_supply_shipments);
    assert_eq!(sea_supply_deliveries(&restored), sea_supply_deliveries(&w));
    // Duplicating the same source/destination pair is never a second capacity budget.
    w.naval.sea_supply_shipments.push(w.naval.sea_supply_shipments[0].clone());
    w.naval.sea_supply_shipments.sort_by_key(|s| (s.owner, *s.route.provinces.last().unwrap(), s.route.provinces[0]));
    assert!(encode(&mut w).is_err());
}

/// The shared-ledger combination around allies: rail relay through allied land
/// is legal, allied-held ports are never export sources or receiving targets,
/// and every voyage still pays the one physical rail/port budget.
#[test]
fn sea_supply_allied_land_relays_exports_but_allied_ports_are_not_endpoints() {
    // An ally on the mid-rail province relays the export path.
    let mut w = fixture(false);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.controller[37] = aoww_types::CountryId(1);
    prepare_sea_supply(&mut w);
    assert_eq!(w.naval.sea_supply_shipments.len(), 2, "allied land keeps both export ports funded");
    assert_eq!(sea_supply_deliveries(&w).iter().map(|d| d.2).sum::<u32>(), 1600);
    let plan = domestic_supply_plan(&w);
    let sea = funded_sea_supply(&w, &plan);
    for (i, e) in plan.graph.edges.iter().enumerate() {
        assert!(plan.allocation.edge_used[i] + sea.edge_used[i] <= e.capacity, "shared physical rail {:?}", (e.a, e.b));
    }
    // The same handover to a non-ally cuts the relay instead.
    let mut w = fixture(false);
    w.controller[37] = aoww_types::CountryId(1);
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.is_empty(), "enemy land blocks the export relay");
    // An ally-held port is not an export source: only the owner's port funds,
    // while the ally-held relay province still carries the owner's railway.
    let mut w = fixture(false);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.controller[61] = aoww_types::CountryId(1);
    prepare_sea_supply(&mut w);
    assert_eq!(w.naval.sea_supply_shipments.len(), 1, "the allied port is not an export source");
    assert_eq!(w.naval.sea_supply_shipments[0].route.provinces[0], 62);
    assert_eq!(sea_supply_deliveries(&w).iter().map(|d| d.2).sum::<u32>(), 800);
    // An ally-held port is not a receiving target either.
    let mut w = fixture(false);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.controller[63] = aoww_types::CountryId(1);
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.is_empty(), "the allied port is not a receiving target");
}

#[test]
fn sea_supply_current_load_preserves_the_saved_daily_connection_projection() {
    let mut w = fixture(false);
    // Let the capital's local distributor use all 20.0 source points, rather
    // than leaving 15.0 available for exports behind its default 5.0 last mile.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).capital_initial_supply_flow = 20.0;
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.rail_connected[63], RAIL_NAVAL);
    assert!(w.supply[63] > 0);
    // Units arriving after the daily supply calculation consume the next
    // domestic budget. The saved map is still the preceding supply projection,
    // as in a day-boundary save after recruitment or movement.
    // As in the neighbouring fixtures, an unset template uses the synthetic
    // fallback demand of 1.0; the empty catalog's default template costs zero.
    for _ in 0..40 {
        let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, u8::MAX);
        w.divisions.push(d);
    }
    w.day += 1;
    assert!(sea_supply_deliveries(&w).is_empty(), "the new domestic demand leaves no export budget");
    let connections = w.logistics.rail_connected.clone();
    let supply = w.supply.clone();
    let stocks = w.equipment.stockpiles.clone();
    let fuel = w.pools.fuel.clone();
    let convoys = w.pools.convoys.clone();
    let shipments = w.naval.sea_supply_shipments.clone();
    let path = aoww_core::testkit::TempSave::new("sea-projection");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut resumed = fixture(false);
    resumed.st = w.st.clone();
    resumed.logistics.hub_supply.fill(-1.0);
    resumed.logistics.train_need.fill(-1.0);
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    assert_eq!(resumed.logistics.rail_connected, connections);
    assert_eq!(resumed.supply, supply);
    assert_eq!(resumed.equipment.stockpiles, stocks);
    assert_eq!(resumed.pools.fuel, fuel);
    assert_eq!(resumed.pools.convoys, convoys);
    assert_eq!(resumed.naval.sea_supply_shipments, shipments);
    assert!(resumed.logistics.hub_supply.iter().all(|&n| n >= 0.0));
    assert!(resumed.logistics.train_need.iter().all(|&n| n >= 0.0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
        aoww_core::sim::world_day::step_day(&mut w);
    });
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| {
        aoww_core::sim::world_day::step_day(&mut resumed);
    });
    assert_eq!(
        aoww_core::testkit::world_bytes(&w),
        aoww_core::testkit::world_bytes(&resumed),
        "the next supply tick must match uninterrupted execution without charging at load"
    );
}

#[test]
fn land_route_cache_tracks_both_capitals_for_queries_and_settlement() {
    use aoww_sim_economy::trade::{land_connected, land_connected_cached};
    use aoww_types::ProvinceId;
    let mut w = fixture(false);
    w.capital[1] = ProvinceId(63);
    assert!(land_connected(&mut w, 1, 0));
    let original = w.commerce.trade.routes[&(0, 1)];
    assert_eq!(original.capitals, [w.capital[0], w.capital[1]]);
    for owner in [0, 1] {
        let old = w.capital[owner];
        w.capital[owner] = ProvinceId(u32::MAX);
        assert!(!land_connected_cached(&w, 0, 1));
        assert!(!land_connected_cached(&w, 1, 0));
        assert!(w.commerce.trade.routes[&(0, 1)].connected, "a query must not rewrite the cache");
        assert!(!land_connected(&mut w, 1, 0));
        w.capital[owner] = ProvinceId(2);
        assert!(land_connected_cached(&w, 1, 0));
        assert!(land_connected(&mut w, 0, 1));
        w.capital[owner] = old;
        assert!(land_connected(&mut w, 1, 0));
    }
    assert_eq!(w.commerce.trade.routes[&(0, 1)], original);
    w.day += 44;
    assert!(land_connected(&mut w, 0, 1));
    assert_eq!(w.commerce.trade.routes[&(0, 1)], original);
    w.day += 1;
    assert!(land_connected(&mut w, 0, 1));
    assert_eq!(w.commerce.trade.routes[&(0, 1)].checked_day, w.day);
    assert!(!land_connected(&mut w, u16::MAX, 1));
    assert!(!land_connected_cached(&w, 0, u16::MAX));
}

#[test]
fn allied_port_shares_unloading_after_its_controller_and_takes_reinforcements() {
    let mut w = fixture(false);
    // POL holds the receiving port with its capital there. The grid joins every
    // province by land, so the 45-day connectivity cache states the sea-only link.
    w.controller[63] = aoww_types::CountryId(1);
    w.capital[1] = aoww_types::ProvinceId(63);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    assert!(aoww_core::sim::world_autonomy::is_ally(&w, 0, 1));
    w.commerce.trade.routes.insert(
        (0, 1),
        aoww_economy::trade::CachedLandRoute { checked_day: w.day, capitals: [w.capital[0], w.capital[1]], connected: false },
    );
    w.divisions.push(Division {
        id: 7,
        owner: aoww_types::CountryId(0),
        loc: 63,
        strength: 1000,
        template_id: u8::MAX,
        ..Default::default()
    });
    refresh_supply_demand(&mut w);
    rail_capacity_land(&mut w);
    assert_eq!(w.logistics.rail_connected[63], RAIL_LAND, "the controller supplies its own port by land");
    let cap = port_capacity100(&w, 63);
    let share = allied_port_allowances(&w).get(&(0, 63)).copied().expect("allied share");
    assert!(share > 0 && share <= cap);
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.iter().any(|s| s.owner == 0 && s.route.provinces.last() == Some(&63)));
    let delivered: u32 = sea_supply_deliveries(&w).iter().filter(|d| d.1 == 63).map(|d| d.2).sum();
    assert!(delivered > 0 && delivered <= share, "never more than the allied share");
    // Once POL supplies the port by sea itself, the port is no longer shared.
    w.logistics.rail_connected[63] = RAIL_NAVAL;
    assert!(!allied_port_allowances(&w).contains_key(&(0, 63)));
    assert!(
        aoww_core::sim::naval_invasion::naval_invasion_target_eligibility(&w, CountryId(0), 63).is_ok(),
        "an ally's coast takes a sea transfer"
    );
    w.diplomacy.factions.leader[1] = None;
    assert!(aoww_core::sim::naval_invasion::naval_invasion_target_eligibility(&w, CountryId(0), 63).is_err());
}

#[test]
fn parallel_source_search_preserves_partial_funding_route_order_and_replanning() {
    let mut seed = fixture(true);
    {
        let st = Arc::make_mut(&mut seed.st);
        st.naval_base_provinces = (61..=66).collect();
        st.naval_bases[61..=64].fill(1);
        st.naval_bases[65..=66].fill(5);
    }
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut seed, &[62, 63, 64], 1));
    let run = |workers| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        pool.install(|| {
            let mut w = seed.clone();
            let mut results = Vec::new();
            for (convoys, damage) in [(100, 0), (2, 5000), (0, 0), (100, 0)] {
                w.pools.convoys[0] = convoys;
                w.logistics.supply_disruption[65] = damage;
                w.naval.sea_supply_day = u32::MAX;
                prepare_sea_supply(&mut w);
                let shipments = w.naval.sea_supply_shipments.clone();
                let funded = sea_supply_deliveries(&w);
                assert!(shipments.iter().map(|s| i64::from(s.convoys)).sum::<i64>() <= i64::from(convoys));
                assert!(shipments.windows(2).all(|pair| {
                    let key =
                        |s: &aoww_sim_naval_air::sea_supply::SeaSupplyShipment| (*s.route.provinces.last().unwrap(), s.route.provinces[0]);
                    key(&pair[0]) < key(&pair[1])
                }));
                results.push((shipments, funded, encode(&mut w).unwrap()));
            }
            results
        })
    };
    let serial = run(1);
    assert!(serial[0].0.len() >= 4);
    assert!(!serial[1].0.is_empty() && serial[1].0.len() < serial[0].0.len());
    assert!(serial[2].0.is_empty());
    assert_eq!(serial[0], serial[3]);
    assert_eq!(run(8), serial);
}

#[test]
fn replay_slots_follow_busy_exporters_and_keep_every_payment_in_order() {
    let tags = ["AAA", "BBB", "CCC", "DDD", "EEE", "FFF", "GGG", "HHH", "III", "JJJ", "KKK"];
    let cols = tags.len() * 6;
    let data = aoww_core::testkit::grid_data(cols, 6, &tags, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(cols, 7, 1)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    w.buildings.local_supply.fill(0);
    w.pools.convoys.fill(200);
    w.equipment.train_stockpiles.fill(10000);
    {
        let st = Arc::make_mut(&mut w.st);
        st.naval_bases.fill(0);
        st.naval_base_provinces.clear();
        st.hub.fill(false);
        assert_eq!(w.capital.len(), tags.len());
        for (i, capital) in w.capital.iter_mut().enumerate() {
            let cap = i * 6 + 1;
            *capital = aoww_types::ProvinceId(cap as u32);
            for p in [cap + 5 * cols, cap + 5 * cols + 2] {
                st.naval_base_provinces.push(p as u32);
                st.naval_bases[p] = 3;
            }
        }
        let d = Arc::make_mut(&mut st.defines);
        d.capital_supply_base = 20.0;
        d.railway_base_flow = 20.0;
        d.supply_convoy_factor = 0.25;
    }
    for i in 0..tags.len() {
        let path: Vec<_> = (0..6).map(|j| (i * 6 + 1 + j * cols) as u32).collect();
        assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &path, 1));
    }
    prepare_sea_supply(&mut w);
    assert_eq!(w.naval.sea_supply_shipments.len(), tags.len());
    // Split each receipt into small requests to stress the internal funding
    // pass. The final owner has most traffic even though its ID is last.
    let original = std::mem::take(&mut w.naval.sea_supply_shipments);
    for mut shipment in original {
        shipment.initial_convoys = 1;
        shipment.convoys = 1;
        shipment.capacity100 = 10;
        let count = if shipment.owner == 10 { 64 } else { 16 };
        w.naval.sea_supply_shipments.extend(std::iter::repeat_n(shipment, count));
    }
    let check = |w: &World| {
        let plan = domestic_supply_plan(w);
        let direct = funded_sea_supply(w, &plan);
        let cached = aoww_core::sim::economy_rules().funded_sea_supply(w, &plan);
        assert_eq!(cached, (direct.deliveries, direct.edge_used));
        assert!(cached.0.len() > 200);
        w.logistics.supply_network_cache.export_rails.lock().unwrap().keys().copied().collect::<Vec<_>>()
    };
    let active = vec![0, 1, 2, 3, 4, 5, 6, 10];
    assert_eq!(check(&w), active);
    w.naval.sea_supply_shipments.last_mut().unwrap().capacity100 = 2;
    assert_eq!(check(&w), active);
    w.naval.sea_supply_shipments.reverse();
    assert!(check(&w).is_empty());
}
