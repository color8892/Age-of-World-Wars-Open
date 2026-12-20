//! Physical refit detachments: commands, real navigation rows, docked work,
//! return to a partial-edge task force, and independent save restoration.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ModuleDef;
use aoww_core::naval_ship_catalog::NamedVariant;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_catalog::SlotDef;
use aoww_core::naval_ship_catalog::VariantCondition;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_refit_voyages;
use aoww_core::testkit::scenarios::naval_effective_ship_speed;
use aoww_core::testkit::scenarios::naval_refit_docked;
use aoww_core::testkit::scenarios::naval_resource_need;
use aoww_core::testkit::scenarios::naval_work_day;
use aoww_core::testkit::scenarios::port_strike;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::steps::new_wing;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeMap;
use std::sync::Arc;

fn refit_world() -> (World, u32, u32, u64, u64, u32) {
    refit_world_with_fuel(false)
}
fn refit_world_with_fuel(fuelled: bool) -> (World, u32, u32, u64, u64, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.refit_voyages.clear();
    w.pools.ships.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][2] = 4;

    let own_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let other_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    // The second endpoint is an owned fallback after capture of the selected port.
    w.controller[other_port as usize] = aoww_types::CountryId(0);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[own_port as usize] = 2;
    st.naval_bases[other_port as usize] = 2;
    // Six hours at this hull's 10-knot speed covers about 111 km. Keep each
    // physical sea edge longer than that so the initial ordinary patrol pass
    // leaves the task force genuinely part way through its first edge.
    Arc::make_mut(&mut st.map).adj_len_m.fill(250_000);

    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "voyage_hull".into(),
        HullDef {
            name: "voyage_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("fuel_consumption".into(), if fuelled { 10.0 } else { 0.0 }),
            ]),
            default_modules: BTreeMap::from([("gun".into(), "gun1".into())]),
            slots: Some(BTreeMap::from([("gun".into(), SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() })])),
            ..Default::default()
        },
    );
    for (name, cost, attack) in [("gun1", 1.0, 1.0), ("gun2", 4.0, 2.0)] {
        catalog.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some("gun".into()),
                add_stats: BTreeMap::from([("build_cost_ic".into(), cost), ("lg_attack".into(), attack)]),
                ..Default::default()
            },
        );
    }
    let tag = w.st.tags[0].clone();
    catalog.variants.insert(
        (tag.clone(), "voyage_hull".into(), "New guns".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "voyage_hull".into(),
            name: "New guns".into(),
            modules: BTreeMap::from([("gun".into(), "gun2".into())]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);

    let add_ship = |w: &mut World, name: &str| {
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "voyage_hull".into(),
                variant: None,
                name: name.into(),
                fleet: None,
                home_port: Some(own_port),
                hp: 80.0,
                hp_max: 100.0,
                experience: 0.4,
                pride: false,
            })
            .unwrap();
        w.pools.ships[0] += 1;
        id.0
    };
    let selected = add_ship(&mut w, "Selected refit");
    let sibling = add_ship(&mut w, "Unselected sibling");
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), own_port, &[selected, sibling]).unwrap();
    if fuelled {
        // Initialize a measured tank while the hulls are physically docked.
        // Only this fixture's first delivery is accelerated; normal native
        // flow is restored before departure and never paid remotely at sea.
        w.pools.fuel.fill(100_000);
        w.pools.max_fuel.fill(200_000);
        w.supply.fill(1000);
        w.logistics.supply_demand.fill(0);
        w.logistics.supply_ratio.fill(1000);
        let original = w.st.defines.supply_routing.navy_max_fuel_flow_mult;
        let capacity = w.st.defines.supply_routing.unit_fuel_capacity_hours;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = capacity;
        let reach = vec![true; w.controller.len()];
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 0, &reach);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = original;
    }
    let zone =
        w.st.map
            .neighbors(own_port as usize)
            .iter()
            .filter(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea)
            .map(|&p| w.st.prov_sea_zone[p as usize])
            .find(|&z| z != NONE)
            .unwrap();
    let order = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    order.mission = NavalMission::Patrol;
    order.target_zone = Some(zone);
    order.mission_efficiency = 100;
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 6);
    let origin = w.naval.fleets[&fleet].0;
    let origin_row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == origin).unwrap();
    let from = origin_row.province().unwrap();
    let to = *origin_row.route.get(origin_row.leg as usize + 1).unwrap();
    let edge_slot = w.st.map.neighbors(from as usize).iter().position(|&p| p == to).unwrap();
    let edge_mm = w.st.map.adj_len_m[w.st.map.adj_start[from as usize] as usize + edge_slot].max(1) as u64 * 1_000;
    let travelled_mm = (naval_effective_ship_speed(&w, selected, from) * 1_852_000.0 * 6.0).round() as u64;
    assert_eq!(origin_row.last_hour, 6);
    assert_eq!(origin_row.progress_mm, travelled_mm);
    assert!(travelled_mm < edge_mm, "fixture remains on its first sea edge");
    assert!(origin_row.progress_mm > 0, "fixture starts part way along a real map edge with a distance-conserving position");
    (w, own_port, other_port, selected, sibling, fleet)
}

fn voyage_hour(w: &mut World, hour: u64) {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    // The production hourly driver uses this same order. Refit travel has its
    // own budget, so ordinary fleet navigation must run only once.
    advance_naval_navigation(w, hour);
    advance_naval_refit_voyages(w, hour);
}

fn run_until_phase(w: &mut World, ship: u64, phase: VoyagePhase, start: u64, limit: u64) -> u64 {
    for hour in start..limit {
        voyage_hour(w, hour);
        if w.naval.refit_voyages.get(&ship).is_some_and(|v| v.phase == phase) {
            return hour;
        }
    }
    panic!("refit voyage {ship} did not reach phase {phase:?}");
}

fn header_state(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    b.written().map_err(String::from)
}

#[test]
fn cancelled_refit_at_moving_origin_pays_real_rendezvous_before_merge_once() {
    let (mut w, _, _, selected, _, origin) = refit_world_with_fuel(true);
    w.event_queue.script_military_hour = Some(6);
    w.pools.fuel.fill(1000);
    w.pools.max_fuel.fill(10000);
    w.logistics.supply_ratio.fill(1000);
    let reachable = vec![true; w.controller.len()];
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 6, &reachable);
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut w,
        CountryId(0),
        selected,
        "voyage_hull",
        Some("New guns"),
        1,
    )
    .unwrap();
    let temp = w.naval.refit_voyages[&selected].fleet;
    aoww_core::sim::naval_construction::work_orders::cancel_naval_work(&mut w, CountryId(0), work).unwrap();
    assert_eq!(w.naval.refit_voyages[&selected].phase, VoyagePhase::Returning);
    let origin_row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == w.naval.fleets[&origin].0).unwrap().clone();
    let temp_row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == w.naval.fleets[&temp].0).unwrap();
    assert_eq!((temp_row.province(), temp_row.progress_mm), (origin_row.province(), origin_row.progress_mm));
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 7, &reachable);
    voyage_hour(&mut w, 7);
    assert!(!w.naval.refit_voyages.contains_key(&selected), "actual rendezvous rejoins the moving original fleet");
    assert_eq!(w.naval.runtime.ship(ShipId(selected)).unwrap().fleet, w.naval.fleets.get(&origin).copied());
    let receipt = w.naval.fuel_activity.iter().find(|r| r.kind == 1 && r.id == selected).unwrap();
    assert_eq!((receipt.hour, receipt.requested_micro), (7, 1_000_000));
    assert_eq!(
        w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == temp).unwrap().consumed_micro,
        1_000_000,
        "last actual return edge pays from its own store before merge"
    );
    let consumed = w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).map(|b| b.consumed_micro).sum::<u64>();
    voyage_hour(&mut w, 7);
    assert_eq!(w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).map(|b| b.consumed_micro).sum::<u64>(), consumed);
    assert!(aoww_core::testkit::scenarios::unit_fuel_valid(&w));
}

#[test]
fn active_fuelled_refit_day_preserves_prearrival_resources_and_threaded_continuation() {
    let (mut one, _, _, ship, _, _) = refit_world_with_fuel(true);
    // Keep real nonzero oil and steel requirements, and a physical voyage
    // that cannot arrive during this day's 24 navigation hours.
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut one.st).naval_catalog);
    catalog.hulls.get_mut("voyage_hull").unwrap().stats.insert("fuel_consumption".into(), 10.0);
    catalog.modules.get_mut("gun2").unwrap().resources.insert("steel".into(), 2);
    Arc::make_mut(&mut Arc::make_mut(&mut one.st).map).adj_len_m.fill(1_000_000);
    one.day = 1;
    one.event_queue.script_military_hour = None;
    for row in &mut one.naval.navigation_runtime.fleets {
        row.last_hour = 24;
    }
    one.pools.fuel.fill(100_000);
    one.pools.max_fuel.fill(200_000);
    one.supply.fill(1000);
    one.logistics.supply_ratio.fill(1000);
    one.commerce.trade.res_shortage.fill([0.0; res::N]);
    // Seed a real national-to-fleet transfer before detaching. This fixture's
    // port is not necessarily connected to its capital after the daily supply
    // refresh; a positive country oil pool alone is not local oil delivery.
    let reach = vec![true; one.controller.len()];
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut one, 24, &reach);
    let work =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut one, CountryId(0), ship, "voyage_hull", Some("New guns"), 1)
            .unwrap();
    let temp = one.naval.refit_voyages[&ship].fleet;
    let before = one.naval.work.iter().find(|w| w.id == work).unwrap().progress;
    assert_eq!(naval_resource_need(&one)[0][res::STEEL], 0, "at-sea refit cannot reserve steel");
    let mut many = one.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut one));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut many));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&many));
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&many));
    assert_eq!(one.naval.refit_voyages[&ship].phase, VoyagePhase::Outbound);
    let order = one.naval.work.iter().find(|w| w.id == work).unwrap();
    assert_eq!((order.allocated, order.progress), (0, before));
    assert_eq!(naval_resource_need(&one)[0][res::STEEL], 0);
    assert!(one.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == temp).unwrap().consumed_micro > 0);
    let path = aoww_core::testkit::TempSave::new("active-fuel-refit");
    aoww_core::sim::save_state::save_to(&one, &path).unwrap();
    aoww_core::sim::save_state::load_from(&mut many, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&many));
    // Speed up this synthetic hull only to bring the already-paid voyage to
    // its real port; no native speed, price or arrival curve is asserted.
    Arc::make_mut(&mut Arc::make_mut(&mut one.st).naval_catalog)
        .hulls
        .get_mut("voyage_hull")
        .unwrap()
        .stats
        .insert("naval_speed".into(), 10_000.0);
    for hour in 48..54 {
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut one, hour);
        voyage_hour(&mut one, hour);
        if one.naval.refit_voyages[&ship].phase == VoyagePhase::Docked {
            break;
        }
    }
    assert_eq!(one.naval.refit_voyages[&ship].phase, VoyagePhase::Docked);
    assert!(naval_resource_need(&one)[0][res::STEEL] > 0, "only physical docking admits resources");
    naval_work_day(&mut one, &[4, 0]);
    let order = one.naval.work.iter().find(|w| w.id == work).unwrap();
    assert!(order.allocated > 0 && order.progress > before, "real arrival releases positive dockyard work");
}

#[test]
fn command_detaches_one_mid_edge_ship_saves_docks_works_and_rejoins_original_fleet() {
    let (mut w, port, _, selected, sibling, origin) = refit_world();
    let selected_before = w.naval.runtime.ship(ShipId(selected)).unwrap().clone();
    let sibling_before = w.naval.runtime.ship(ShipId(sibling)).unwrap().clone();
    let origin_runtime = w.naval.fleets[&origin].0;
    let origin_row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == origin_runtime).unwrap().clone();
    assert!(!naval_refit_docked(&w, selected, port));

    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RefitNamedShip {
            owner: CountryId(0),
            ship: selected,
            hull: "voyage_hull".into(),
            variant: Some("New guns".into()),
            dockyards: 1,
        }),
    );
    let voyage = &w.naval.refit_voyages[&selected];
    assert_eq!(
        (voyage.owner, voyage.origin, voyage.origin_runtime, voyage.phase),
        (0, Some(origin), Some(origin_runtime), VoyagePhase::Outbound)
    );
    assert_eq!(w.naval.runtime.ship(ShipId(selected)).unwrap().fleet, Some(w.naval.fleets[&voyage.fleet]));
    assert_eq!(w.naval.runtime.ship(ShipId(sibling)).unwrap().fleet, sibling_before.fleet);
    let temp_runtime = w.naval.fleets[&voyage.fleet].0;
    let temp_row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == temp_runtime).unwrap();
    assert_eq!(
        (temp_row.province(), temp_row.progress_mm),
        (origin_row.province(), origin_row.progress_mm),
        "detaching for refit copies the actual partial edge rather than restarting at base"
    );
    assert_eq!(
        w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == origin_runtime).unwrap().progress_mm,
        origin_row.progress_mm,
        "the healthy sibling's task-force position is not advanced by detachment"
    );
    assert_eq!(w.naval.work.len(), 1);
    let work_id = w.naval.work[0].id;
    let source_variant = w.naval.runtime.ship(ShipId(selected)).unwrap().variant.clone();
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, selected), None);

    // A repeated same-hour pass cannot award a second movement budget.
    aoww_core::testkit::assert_world_unchanged!(w, voyage_hour(&mut w, 6));

    // Pending mid-voyage data must restore into a fresh world, not just a clone.
    let path = std::env::temp_dir().join(format!("aoww-refit-voyage-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    // Keep the same immutable synthetic catalogue in an independently-created
    // world; the save carries dynamic state, not static game-data catalogs.
    let (mut loaded, _, _, _, _, _) = refit_world();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));

    let arrived = run_until_phase(&mut w, selected, VoyagePhase::Docked, 7, 80);
    let loaded_arrived = run_until_phase(&mut loaded, selected, VoyagePhase::Docked, 7, 80);
    assert_eq!(arrived, loaded_arrived);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, selected), Some(port));
    assert!(naval_refit_docked(&w, selected, port));
    let before = w.naval.work.iter().find(|x| x.id == work_id).unwrap().progress;
    naval_work_day(&mut w, &[4, 0]);
    naval_work_day(&mut loaded, &[4, 0]);
    assert_eq!(
        aoww_core::testkit::world_bytes(&loaded),
        aoww_core::testkit::world_bytes(&w),
        "freshly restored voyage continues docked work identically"
    );
    assert!(w.naval.work.iter().find(|x| x.id == work_id).unwrap().progress > before, "work advances only after actual physical arrival");
    let cost = w.naval.work.iter().find(|x| x.id == work_id).unwrap().cost;
    w.naval.work.iter_mut().find(|x| x.id == work_id).unwrap().progress = cost - 0.001;
    loaded.naval.work.iter_mut().find(|x| x.id == work_id).unwrap().progress = cost - 0.001;
    naval_work_day(&mut w, &[4, 0]);
    naval_work_day(&mut loaded, &[4, 0]);
    assert_eq!(
        aoww_core::testkit::world_bytes(&loaded),
        aoww_core::testkit::world_bytes(&w),
        "freshly restored voyage completes the same refit"
    );
    assert_eq!(w.naval.work.iter().find(|x| x.id == work_id).unwrap().status, "completed");
    assert_eq!(w.naval.refit_voyages[&selected].phase, VoyagePhase::Returning);
    let phase2_path = aoww_core::testkit::TempSave::new("refit-phase2");
    aoww_core::sim::save_state::save_to(&w, &phase2_path).unwrap();
    let (mut phase2_restored, _, _, _, _, _) = refit_world();
    aoww_core::sim::save_state::load_from(&mut phase2_restored, &phase2_path).unwrap();
    assert_eq!(
        aoww_core::testkit::world_bytes(&phase2_restored),
        aoww_core::testkit::world_bytes(&w),
        "completed-but-not-yet-rejoined return state survives a full Header save"
    );
    let finished = w.naval.runtime.ship(ShipId(selected)).unwrap();
    assert_eq!((finished.id.0, finished.name.as_str(), finished.experience), (selected, "Selected refit", selected_before.experience));
    assert!((finished.hp / finished.hp_max - selected_before.hp / selected_before.hp_max).abs() < 0.0001);
    assert_eq!(source_variant, None);
    let after_service = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, finished).unwrap();
    assert_eq!(after_service.variant.as_ref().unwrap().1, "New guns");
    assert_eq!(w.naval.runtime.active_ships().filter(|s| s.id.0 == selected).count(), 1);
    for hour in arrived + 1..120 {
        voyage_hour(&mut w, hour);
        voyage_hour(&mut loaded, hour);
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
        if !w.naval.refit_voyages.contains_key(&selected) {
            break;
        }
    }
    assert!(!w.naval.refit_voyages.contains_key(&selected), "completed ship rejoins the original physical rendezvous");
    assert_eq!(w.naval.runtime.ship(ShipId(selected)).unwrap().fleet, Some(aoww_core::naval_ship_runtime::FleetId(origin_runtime)));
    assert_eq!(w.naval.runtime.ship(ShipId(sibling)).unwrap().fleet, sibling_before.fleet);
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == origin).unwrap().mission, NavalMission::Patrol);
}

#[test]
fn cancelled_at_sea_refit_returns_without_changing_hull_or_ship_identity() {
    let (mut w, _, _, ship, sibling, origin) = refit_world();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RefitNamedShip {
            owner: CountryId(0),
            ship,
            hull: "voyage_hull".into(),
            variant: Some("New guns".into()),
            dockyards: 1,
        }),
    );
    let work = w.naval.work.iter().find(|o| o.ship == Some(ship)).unwrap().id;
    let fleet = w.naval.refit_voyages[&ship].fleet;
    let temp_runtime = w.naval.fleets[&fleet];
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::CancelNavalWork { owner: CountryId(0), id: work }),
    );
    assert_eq!(w.naval.refit_voyages[&ship].phase, VoyagePhase::Returning);
    assert!(w.naval.refit_voyages[&ship].cancelled);
    assert!(w.naval.work.iter().all(|o| o.id != work));
    for hour in 7..120 {
        voyage_hour(&mut w, hour);
        if !w.naval.refit_voyages.contains_key(&ship) {
            break;
        }
    }
    let returned = w.naval.runtime.ship(ShipId(ship)).unwrap();
    assert_eq!(returned.variant, None);
    assert_eq!(returned.fleet, Some(aoww_core::naval_ship_runtime::FleetId(w.naval.fleets[&origin].0)));
    assert_ne!(returned.fleet, Some(temp_runtime));
    assert_eq!(
        w.naval.runtime.ship(ShipId(sibling)).unwrap().fleet,
        Some(aoww_core::naval_ship_runtime::FleetId(w.naval.fleets[&origin].0))
    );
    assert!(!w.naval.refit_voyages.contains_key(&ship));
}

#[test]
fn disbanded_origin_returns_the_completed_ship_to_port_reserve() {
    let (mut w, port, _, ship, _, origin) = refit_world();
    // The fixture has already navigated to hour 6. Commands must observe that
    // same hour; a future physical cursor correctly blocks manual disbanding.
    w.event_queue.script_military_hour = Some(6);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RefitNamedShip {
            owner: CountryId(0),
            ship,
            hull: "voyage_hull".into(),
            variant: Some("New guns".into()),
            dockyards: 1,
        }),
    );
    let work = w.naval.refit_voyages[&ship].work;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::CancelNavalWork { owner: CountryId(0), id: work }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: origin }),
    );
    assert!(!w.naval.fleet_registry.fleets.iter().any(|f| f.id == origin), "the actual disband command succeeds");
    assert!(!w.naval.fleets.contains_key(&origin));
    assert!(w.naval.refit_voyages.contains_key(&ship), "disbanding the origin does not teleport the refit ship to port");
    voyage_hour(&mut w, 7);
    assert!(w.naval.refit_voyages[&ship].origin.is_none(), "the vanished rendezvous is forgotten on reconciliation");
    for hour in 8..120 {
        voyage_hour(&mut w, hour);
        if !w.naval.refit_voyages.contains_key(&ship) {
            break;
        }
    }
    let returned = w.naval.runtime.ship(ShipId(ship)).unwrap();
    assert_eq!(returned.fleet, None, "without the original fleet, the ship returns to reserve");
    assert_eq!(returned.home_port, Some(port));
    assert_eq!(returned.variant, None);
    assert!(!w.naval.refit_voyages.contains_key(&ship));
}

#[test]
fn an_observed_hold_reserve_can_depart_but_an_unknown_patrol_cannot_be_teleported() {
    let (mut held, port, _, ship, _, origin) = refit_world();
    held.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == origin).unwrap().mission = NavalMission::Hold;
    held.naval.navigation_runtime.fleets.clear();
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&held, ship), Some(port));
    assert!(
        !aoww_core::sim::naval_refit_voyages::refit_fleet_locked(&held, origin),
        "the original task force remains independently operable"
    );
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut held,
        CountryId(0),
        ship,
        "voyage_hull",
        Some("New guns"),
        1,
    )
    .unwrap();
    let voyage = &held.naval.refit_voyages[&ship];
    assert_eq!(voyage.phase, VoyagePhase::Docked, "a reserve physically in port can start work locally");
    assert!(aoww_core::sim::naval_refit_voyages::refit_fleet_locked(&held, voyage.fleet), "only the temporary voyage fleet is locked");
    assert_eq!(held.naval.work.iter().find(|o| o.id == work).unwrap().status, "queued");
    assert!(held.naval.navigation_runtime.fleets.iter().any(|r| r.fleet == held.naval.fleets[&origin].0));

    let (mut unknown, _, _, ship, _, origin) = refit_world();
    unknown.naval.navigation_runtime.fleets.clear();
    assert_eq!(unknown.naval.fleet_registry.fleets.iter().find(|f| f.id == origin).unwrap().mission, NavalMission::Patrol);
    assert_eq!(
        aoww_core::sim::naval_physical_ports::named_ship_physical_port(&unknown, ship),
        None,
        "a stale home_port cannot establish the physical location of a patrol fleet with no nav observation"
    );
    let before = aoww_core::testkit::world_bytes(&unknown);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
            &mut unknown,
            CountryId(0),
            ship,
            "voyage_hull",
            Some("New guns"),
            1
        )
        .is_err()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&unknown), before, "unknown fleet position rejects atomically");
}

#[test]
fn foreign_ships_invalid_targets_and_active_engagements_reject_refits_atomically() {
    let (mut foreign, _, _, _, _, _) = refit_world();
    let foreign_port =
        foreign.st.naval_base_provinces.iter().copied().find(|&p| foreign.controller[p as usize] == 1).unwrap_or_else(|| {
            let p = *foreign.st.naval_base_provinces.first().unwrap();
            foreign.controller[p as usize] = aoww_types::CountryId(1);
            p
        });
    Arc::make_mut(&mut foreign.st).naval_bases[foreign_port as usize] = 2;
    let foreign_ship = foreign
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "voyage_hull".into(),
            variant: None,
            name: "Foreign refit target".into(),
            fleet: None,
            home_port: Some(foreign_port),
            hp: 80.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    foreign.pools.ships[1] += 1;
    let before = aoww_core::testkit::world_bytes(&foreign);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
            &mut foreign,
            CountryId(0),
            foreign_ship,
            "voyage_hull",
            Some("New guns"),
            1
        )
        .is_err()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&foreign), before, "another country's ship cannot be mutated by the requester");

    let (mut invalid_target, _, _, ship, _, _) = refit_world();
    let before = aoww_core::testkit::world_bytes(&invalid_target);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
            &mut invalid_target,
            CountryId(0),
            ship,
            "missing_native_hull",
            None,
            1
        )
        .is_err()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&invalid_target), before, "unknown destination model rejects atomically");

    let (mut engaged, _, _, ship, _, _) = refit_world();
    let now = engaged.naval.navigation_runtime.fleets.iter().map(|r| r.last_hour).max().unwrap();
    let enemy_ship = engaged
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "voyage_hull".into(),
            variant: None,
            name: "Engagement opponent".into(),
            fleet: None,
            home_port: Some(engaged.st.naval_base_provinces[0]),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    engaged.pools.ships[1] += 1;
    engaged.naval.engagements.insert(
        0,
        aoww_core::naval_ship_combat::NavalEngagement {
            zone: 0,
            started_hour: now.min(u32::MAX as u64) as u32,
            last_hour: Some(now.min(u32::MAX as u64) as u32),
            participants: [vec![ship], vec![enemy_ship]],
            ships: vec![
                aoww_core::naval_ship_combat::ShipEngagementState { ship, ..Default::default() },
                aoww_core::naval_ship_combat::ShipEngagementState { ship: enemy_ship, ..Default::default() },
            ],
            ..Default::default()
        },
    );
    let before = aoww_core::testkit::world_bytes(&engaged);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
            &mut engaged,
            CountryId(0),
            ship,
            "voyage_hull",
            Some("New guns"),
            1
        )
        .is_err()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&engaged), before, "a ship in the active naval engagement window cannot refit");
}

#[test]
fn captured_port_redirects_the_traveler_and_captures_only_after_physical_docking() {
    let (mut w, selected_port, fallback_port, ship, _, _) = refit_world();
    w.wars.declare(0, 1);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RefitNamedShip {
            owner: CountryId(0),
            ship,
            hull: "voyage_hull".into(),
            variant: Some("New guns".into()),
            dockyards: 1,
        }),
    );
    let work = w.naval.refit_voyages[&ship].work;
    let start_row = w
        .naval
        .navigation_runtime
        .fleets
        .iter()
        .find(|r| r.fleet == w.naval.fleets[&w.naval.refit_voyages[&ship].fleet].0)
        .unwrap()
        .clone();

    // A lost port does not teleport a ship whose real position is still on a
    // partially traversed sea edge. The route is redirected to the reachable
    // owned fallback on the next navigation pass.
    w.controller[selected_port as usize] = aoww_types::CountryId(1);
    voyage_hour(&mut w, 7);
    let voyage = &w.naval.refit_voyages[&ship];
    assert_eq!(voyage.port, fallback_port);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().owner, 0);
    let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == w.naval.fleets[&voyage.fleet].0).unwrap();
    assert_ne!(row.province(), Some(fallback_port), "fallback selection does not relocate the vessel");
    assert!(row.province() != start_row.province() || row.progress_mm != start_row.progress_mm);

    let arrival = run_until_phase(&mut w, ship, VoyagePhase::Docked, 8, 120);
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(fallback_port));
    assert_eq!(w.naval.work.iter().find(|o| o.id == work).unwrap().port, fallback_port);
    w.controller[fallback_port as usize] = aoww_types::CountryId(1);
    naval_work_day(&mut w, &[4, 0]);
    assert!(!w.naval.work.iter().any(|o| o.id == work), "capture removes the old owner's refit order");
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().owner, 1);
    assert_eq!(w.naval.refit_voyages.get(&ship), None, "captured ship is not left in an orphan voyage");
    assert!(arrival < 120);
    // Capture can happen before the next mine hour consumes the just-arrived
    // ship's voyage receipt. The actual capture wrapper must remove old-owner
    // physical actors before exposing an immediately saveable World.
    let bytes = header_state(&mut w).unwrap();
    let (mut restored, _, _, _, _, _) = refit_world();
    let path = aoww_core::testkit::TempSave::new("captured-refit");
    aoww_core::save::write(&path, bytes.to_vec()).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
}

#[test]
fn port_strike_ignores_the_ship_in_transit_and_hits_it_only_after_arrival() {
    let (mut w, port, _, ship, _, _) = refit_world();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, port).unwrap();
    let zone = w.st.state_air_zone[state];
    w.wars.declare(0, 1);
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.buildings.state_air_base[base] = 10;
    w.pools.cas[1] = 100;
    w.pools.fuel[1] = 100_000;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let mut wing = new_wing(&mut w, CountryId(1), base as u16, AirWingType::CAS, 100);
    wing.target_zone = Some(zone);
    wing.mission = AirMission::PortStrike;
    wing.days_in_zone = 90;
    w.air.wings.push(wing);
    prepare_air_flights_day(&mut w);

    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RefitNamedShip {
            owner: CountryId(0),
            ship,
            hull: "voyage_hull".into(),
            variant: Some("New guns".into()),
            dockyards: 1,
        }),
    );
    let work = w.naval.refit_voyages[&ship].work;
    let before_hp = w.naval.runtime.ship(ShipId(ship)).unwrap().hp;
    port_strike(&mut w, zone as usize, CountryId(1), 100, &[state]);
    assert_eq!(
        w.naval.runtime.ship(ShipId(ship)).unwrap().hp,
        before_hp,
        "a port strike cannot use home_port as evidence that an outbound ship is docked"
    );
    assert_eq!(w.naval.work.iter().find(|o| o.id == work).unwrap().progress, 0.0);

    let arrival = run_until_phase(&mut w, ship, VoyagePhase::Docked, 7, 100);
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(port));
    let cost = w.naval.work.iter().find(|o| o.id == work).unwrap().cost;
    w.naval.work.iter_mut().find(|o| o.id == work).unwrap().progress = cost * 0.5;
    w.day = (arrival / 24) as u32 + 1;
    w.event_queue.script_military_hour = Some(w.day as u64 * 24);
    prepare_air_flights_day(&mut w);
    let before_hp = w.naval.runtime.ship(ShipId(ship)).unwrap().hp;
    let before_progress = w.naval.work.iter().find(|o| o.id == work).unwrap().progress;
    port_strike(&mut w, zone as usize, CountryId(1), 100, &[state]);
    assert!(
        (w.naval.runtime.ship(ShipId(ship)).unwrap().hp - before_hp).abs() < 0.0001,
        "the refit strike channel reduces engineering progress without applying hull loss"
    );
    assert!(
        w.naval.work.iter().find(|o| o.id == work).unwrap().progress < before_progress,
        "port damage is charged to work only while physically docked"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native naval conversion catalog and OOB")]
fn native_oob_ship_uses_native_carrier_conversion_target_without_formula_oracle() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let candidates = [
        ("ship_hull_cruiser_1", "ship_hull_carrier_conversion_ca"),
        ("ship_hull_cruiser_2", "ship_hull_carrier_conversion_ca"),
        ("ship_hull_cruiser_3", "ship_hull_carrier_conversion_ca"),
        ("ship_hull_cruiser_4", "ship_hull_carrier_conversion_ca"),
        ("ship_hull_heavy_1", "ship_hull_carrier_conversion_bb"),
        ("ship_hull_heavy_2", "ship_hull_carrier_conversion_bb"),
        ("ship_hull_heavy_3", "ship_hull_carrier_conversion_bb"),
        ("ship_hull_heavy_4", "ship_hull_carrier_conversion_bb"),
    ];
    let (source_hull, target_hull, ship) = candidates
        .iter()
        .find_map(|(source, target)| {
            w.st.naval_catalog
                .hulls
                .contains_key(*target)
                .then(|| {
                    w.naval
                        .runtime
                        .active_ships()
                        .find(|s| {
                            s.hull == *source
                                && s.home_port.is_some_and(|p| {
                                    aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(s.owner), p) > 0
                                })
                        })
                        .map(|s| (*source, *target, s.clone()))
                })
                .flatten()
        })
        .expect("native OOB must include a cruiser or capital hull with a declared carrier conversion path");
    assert!(w.st.naval_catalog.can_convert_hull(source_hull, target_hull));
    let owner = ship.owner;
    let target_modules: Vec<String> = w.st.naval_catalog.hulls[target_hull]
        .default_modules
        .values()
        .cloned()
        .chain(std::iter::once("ship_deck_space".to_owned()))
        .collect();
    let mut unlockers = std::collections::BTreeSet::new();
    if !aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), target_hull) {
        let provider =
            w.st.tech
                .techs
                .iter()
                .filter(|tech| tech.enables.iter().any(|equipment| equipment == target_hull))
                .map(|tech| tech.id.clone())
                .next();
        unlockers.insert(provider.expect("native target hull has an explicit equipment unlock source"));
    }
    for module in &target_modules {
        if !w.st.tech.module_unlocked(&w.research.researched[owner as usize], module) {
            let provider =
                w.st.tech
                    .techs
                    .iter()
                    .filter(|tech| tech.enables_modules.iter().any(|candidate| candidate == module))
                    .map(|tech| tech.id.clone())
                    .next();
            unlockers.insert(provider.expect("native target module has an explicit technology unlock source"));
        }
    }
    if !unlockers.is_empty() {
        let entries = unlockers.iter().map(|id| format!("{id} = 1")).collect::<Vec<_>>().join(" ");
        let text = format!("set_technology = {{ {entries} }}");
        let (block, errors) = aoww_core::pdx::parse(&text);
        assert!(errors.is_empty(), "native technology grants parse: {errors:?}");
        aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&block, &Default::default()), owner);
    }
    assert!(
        aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), target_hull),
        "carrier conversion target must be researched, not implicitly admitted"
    );
    assert!(target_modules.iter().all(|module| { w.st.tech.module_unlocked(&w.research.researched[owner as usize], module) }));
    // Native conversion hull defaults intentionally leave the required first
    // flight deck empty. Use the actual designer admission and native module,
    // rather than weakening the production fit check for this witness.
    let variant = "Native carrier conversion witness";
    w.experience.navy_experience[owner as usize] = 50_000;
    aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(owner),
        target_hull,
        variant,
        None,
        &BTreeMap::from([("fixed_ship_deck_slot_1".into(), "ship_deck_space".into())]),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    let port = ship.home_port.unwrap();
    // Rebase through the real runtime APIs so the native OOB identity remains authoritative.
    if let Some(runtime) = ship.fleet
        && let Some(engine) = w.naval.fleets.iter().find(|(_, id)| **id == runtime).map(|(id, _)| *id)
    {
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(owner), fleet_id: engine }),
        );
    }
    let engine = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[ship.id.0]).unwrap();
    let order = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == engine).unwrap();
    order.mission = NavalMission::Hold;
    order.target_zone = None;
    let hoisted = w.day as u64 * 24;
    advance_naval_navigation(&mut w, hoisted);
    let original = w.naval.runtime.ship(ship.id).unwrap().clone();
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut w,
        CountryId(owner),
        ship.id.0,
        target_hull,
        Some(variant),
        1,
    )
    .unwrap();
    assert!(naval_refit_docked(&w, ship.id.0, port), "a reserve/docked native OOB ship can begin work locally");
    let cost = w.naval.work.iter().find(|o| o.id == work).unwrap().cost;
    assert!(cost.is_finite() && cost > 0.0, "native target resolves to a real positive order; no cost formula is asserted");
    w.naval.work.iter_mut().find(|o| o.id == work).unwrap().progress = cost - 0.001;
    w.commerce.trade.res_shortage[owner as usize].fill(0.0);
    let yards =
        aoww_core::sim::naval_construction::work_orders::naval_dockyard_counts(&w).into_iter().map(|n| n as i32).collect::<Vec<_>>();
    naval_work_day(&mut w, &yards);
    let converted = w.naval.runtime.ship(ship.id).unwrap();
    assert_eq!(
        (converted.id, converted.owner, converted.name.as_str(), converted.hull.as_str()),
        (original.id, original.owner, original.name.as_str(), target_hull)
    );
    assert!((converted.hp / converted.hp_max - original.hp / original.hp_max).abs() < 0.0001);
    assert_eq!(converted.role, ShipRole::Capital);
}
