//! Funded overseas replacement routes, live failures and checkpoint continuation.
use aoww_core::map::ProvKind;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::Fleet;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::damage_railway_edge;
use aoww_core::testkit::scenarios::equipment_delivery_ratios;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::reinforcement_route_days;
use aoww_core::testkit::scenarios::reinforcement_route_days_with_sea;
use aoww_core::testkit::scenarios::reinforcement_sea_routes;
use aoww_core::testkit::scenarios::reinforcement_speed;
use aoww_sim_economy::logistics_runtime::reinforcement_leg;
use aoww_sim_naval_air::sea_supply::port_capacity100;
use aoww_sim_naval_air::sea_supply::supply_edge_capacity100;
use std::sync::Arc;

fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    w.buildings.local_supply.fill(0);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.training_state.recruit_manual.fill(true);
    w.pools.convoys[0] = 100;
    w.equipment.train_stockpiles.fill(10000);
    w.wars.declare(0, 1);
    // A hostile land strip cuts the land route; the southern sea stays open.
    for y in 0..6 {
        w.controller[3 + y * 12] = aoww_types::CountryId(1);
    }
    for y in 0..6 {
        for x in 3..6 {
            w.controller[1 + y * 12 + x] = aoww_types::CountryId(0);
        }
    }
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    assert!(st.num_sea_zones > 0);
    for (p, def) in st.map.defs.iter().enumerate() {
        if def.kind == ProvKind::Sea {
            st.prov_sea_zone[p] = 0;
        }
    }
    st.naval_base_provinces = vec![61, 64];
    st.naval_bases[61] = 5;
    st.naval_bases[64] = 5;
    st.hub[40] = true;
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_initial_supply_flow = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 20.0;
    d.railway_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[64, 52, 40], 1));
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    w
}

fn close_strait(w: &mut World) {
    let route = &w.naval.sea_supply_shipments[0].route;
    let a = route.provinces[1];
    let b = route.provinces[2];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert((a.min(b), a.max(b)), aoww_core::sea_passage::Passage { name: "replacement-test-strait".into(), rule: None });
}

#[test]
fn overseas_reinforcement_includes_export_sea_receiving_rail_and_last_mile() {
    let mut w = fixture();
    assert_eq!(w.naval.sea_supply_shipments.len(), 1);
    let funding = reinforcement_sea_routes(&w);
    assert_eq!(funding.len(), 1);
    let route = funding[0];
    assert_eq!((route.owner, route.source, route.target), (0, 61, 64));
    assert!(route.capacity100 > 0 && route.distance_m > 0);
    assert!(w.naval.sea_supply_shipments[0].route.provinces.len() > 3);
    assert_eq!(route.sea_zones, 1, "several consecutive sea provinces in one region cost one naval leg");
    let d = &w.st.defines;
    let base = 5.0 * d.reinforce_rail_days + route.sea_zones as f32 * d.reinforce_naval_days;
    let days = reinforcement_route_days(&w, CountryId(0));
    assert!((days[64] - base).abs() < 1e-5);
    assert!((days[40] - (base + 2.0 * d.reinforce_rail_days)).abs() < 1e-5);
    assert!((days[41] - (base + 2.0 * d.reinforce_rail_days + d.reinforce_truck_days)).abs() < 1e-5);
    assert!(days[41] < d.reinforce_max_days);
    assert_eq!(days[1], 0.0);
    // The real daily replacement projection consumes the same route time.
    let mut unit = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 41, DivisionKind::Infantry, 0);
    unit.strength = 500;
    w.divisions.push(unit);
    aoww_core::testkit::scenarios::supply(&mut w);
    let days = reinforcement_route_days(&w, CountryId(0));
    let ratio = equipment_delivery_ratios(&w)[&unit.id];
    let expected = (w.logistics.supply_ratio[41].min(1000) as f64 * reinforcement_speed(days[41], &w.st.defines)).floor() as u16;
    assert!(expected > 0 && expected < 1000);
    assert_eq!(ratio, expected);
}

#[test]
fn overseas_reinforcement_built_fully_damaged_rail_keeps_its_live_minimum_flow() {
    let mut w = fixture();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.railway_base_flow = 0.0;
    d.railway_min_flow = 5.0;
    for (a, b) in [(13, 25), (52, 40)] {
        assert!(damage_railway_edge(&mut w, a, b));
        assert_eq!(aoww_core::sim::supply::railway::railway_edge_level(&w, a, b), 0);
        assert_eq!(aoww_core::sim::supply::railway::railway_edge_damage(&w, a, b), 1);
        assert_eq!(supply_edge_capacity100(&w, a, b), 500, "built damaged track retains the same minimum supply flow");
    }
    let funding = reinforcement_sea_routes(&w);
    assert_eq!(funding.len(), 1);
    assert_eq!(funding[0].capacity100, 500);
    let d = &w.st.defines;
    let expected = 7.0 * d.reinforce_rail_days + funding[0].sea_zones as f32 * d.reinforce_naval_days + d.reinforce_truck_days;
    assert!(
        (reinforcement_route_days(&w, CountryId(0))[41] - expected).abs() < 1e-5,
        "both the funded export railway and the receiving railway must count their damaged-but-live segments"
    );
}

#[test]
fn overseas_reinforcement_absent_track_does_not_gain_minimum_flow() {
    let mut w = fixture();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.railway_base_flow = 0.0;
    d.railway_min_flow = 5.0;
    // Retain an adjacency slot with no built or damaged track at all. The
    // positive minimum applies to constructed railways, never bare adjacency.
    for (a, b) in [(52, 40), (40, 52)] {
        let i = w.logistics.railway_edge_index(a, b).unwrap();
        w.logistics.railway_levels[i] = 0;
        w.logistics.railway_damage[i] = 0;
    }
    assert_eq!(supply_edge_capacity100(&w, 52, 40), 0);
    let funding = reinforcement_sea_routes(&w);
    assert_eq!(funding.len(), 1);
    let d = &w.st.defines;
    let expected = 5.0 * d.reinforce_rail_days + funding[0].sea_zones as f32 * d.reinforce_naval_days + 3.0 * d.reinforce_truck_days;
    assert!(
        (reinforcement_route_days(&w, CountryId(0))[41] - expected).abs() < 1e-5,
        "an unfed receiving hub is not a railway endpoint; the landing port supplies the real truck leg"
    );
    for (a, b) in [(13, 25), (25, 13)] {
        let i = w.logistics.railway_edge_index(a, b).unwrap();
        w.logistics.railway_levels[i] = 0;
        w.logistics.railway_damage[i] = 0;
    }
    assert_eq!(supply_edge_capacity100(&w, 13, 25), 0);
    assert!(reinforcement_sea_routes(&w).is_empty(), "no export railway means no funded sea voyage");
    assert_eq!(reinforcement_route_days(&w, CountryId(0))[41], w.st.defines.reinforce_max_days);
}

#[test]
fn overseas_reinforcement_revalidates_convoys_port_capacity_straits_and_blockades() {
    let original = fixture();
    assert!(reinforcement_route_days(&original, CountryId(0))[41] < original.st.defines.reinforce_max_days);
    for fault in 0..6 {
        let mut w = original.clone();
        match fault {
            0 => w.pools.convoys[0] = 0,
            1 => {
                let state = w.st.state_for_province[64].index();
                aoww_core::sim::nuclear_strikes::damage_nuclear_building(
                    &mut w,
                    state,
                    64,
                    aoww_core::country_ai::BuildingKind::NavalBase,
                    5,
                );
            }
            2 => close_strait(&mut w),
            3 => {
                let sea = w.naval.sea_supply_shipments[0].route.provinces[1];
                let zone = w.st.prov_sea_zone[sea as usize];
                w.pools.fuel[1] = 1000;
                w.naval.fleet_registry.fleets.push(Fleet {
                    id: 880,
                    owner: 1,
                    base_prov: 72,
                    target_zone: Some(zone),
                    mission: NavalMission::Patrol,
                    screens: 10,
                    mission_efficiency: 100,
                    ..Default::default()
                });
            }
            4 => {
                w.logistics.supply_disruption[64] = 10_000;
            }
            _ => {
                let st = Arc::make_mut(&mut w.st);
                for (p, def) in st.map.defs.iter().enumerate() {
                    if def.kind == ProvKind::Sea {
                        st.prov_sea_zone[p] = u16::MAX;
                    }
                }
            }
        }
        assert!(reinforcement_sea_routes(&w).is_empty(), "fault {fault} must exhaust the real funded voyage");
        assert_eq!(reinforcement_route_days(&w, CountryId(0))[41], w.st.defines.reinforce_max_days, "fault {fault}");
        assert_eq!(reinforcement_route_days(&w, CountryId(0))[1], 0.0, "overseas failure does not change domestic routes");
    }
}

#[test]
fn overseas_reinforcement_route_selection_is_stable_and_requires_current_funding() {
    let mut w = fixture();
    // Neither small export port can fill the larger receiving port by itself,
    // so both funded voyages exist independently of allocator ordering.
    Arc::make_mut(&mut w.st).naval_base_provinces.insert(1, 62);
    Arc::make_mut(&mut w.st).naval_bases[61] = 1;
    Arc::make_mut(&mut w.st).naval_bases[62] = 1;
    assert!(port_capacity100(&w, 61) < port_capacity100(&w, 64));
    assert!(port_capacity100(&w, 62) < port_capacity100(&w, 64));
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[61, 62], 1));
    w.naval.sea_supply_day = u32::MAX;
    prepare_sea_supply(&mut w);
    let routes = reinforcement_sea_routes(&w);
    assert_eq!(routes.len(), 2);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).reinforce_rail_days = 0.0;
    let source_61 = routes.iter().find(|r| r.source == 61).unwrap();
    let source_62 = routes.iter().find(|r| r.source == 62).unwrap();
    let d = &w.st.defines;
    assert_eq!(
        reinforcement_leg(5, source_61.sea_zones, source_61.distance_m, 61, 64, d).0,
        reinforcement_leg(6, source_62.sea_zones, source_62.distance_m, 62, 64, d).0,
        "equal total travel time exercises stable ties"
    );
    let mut reversed = routes.clone();
    reversed.reverse();
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(
        reinforcement_route_days_with_sea(&w, CountryId(0), &routes),
        reinforcement_route_days_with_sea(&w, CountryId(0), &reversed)
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "route queries never spend hulls or change supply state");
    // Domestic exhaustion can invalidate saved voyages without changing their routes.
    for _ in 0..40 {
        let unit = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, u8::MAX);
        w.divisions.push(unit);
    }
    assert!(reinforcement_sea_routes(&w).is_empty());
    assert_eq!(reinforcement_route_days(&w, CountryId(0))[41], w.st.defines.reinforce_max_days);
}

#[test]
fn overseas_reinforcement_full_save_and_threaded_continuation_recompute_the_same_time() {
    let mut w = fixture();
    let unit = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 41, DivisionKind::Infantry, 0);
    w.divisions.push(unit);
    aoww_core::testkit::scenarios::supply(&mut w);
    let before = aoww_core::testkit::world_bytes(&w);
    let days = reinforcement_route_days(&w, CountryId(0));
    let path = aoww_core::testkit::TempSave::new("overseas-reinforcement");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(reinforcement_route_days(&loaded, CountryId(0)), days);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::sim::world_day::try_step_day(&mut w).unwrap());
    rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build()
        .unwrap()
        .install(|| aoww_core::sim::world_day::try_step_day(&mut loaded).unwrap());
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_eq!(reinforcement_route_days(&loaded, CountryId(0)), reinforcement_route_days(&w, CountryId(0)));
    assert!(loaded.st.map.defs.iter().any(|p| p.kind == ProvKind::Sea));
}
