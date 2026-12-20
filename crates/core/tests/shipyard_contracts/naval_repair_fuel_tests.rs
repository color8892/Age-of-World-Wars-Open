//! Per-hull fuel remains physical while a ship is detached for repair.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalForce;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_repair_return::naval_repair_transit_zone;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::unit_fuel::UnitFuelBuffer;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_repair_returns;
use aoww_core::testkit::scenarios::join_repair_ship_fuel;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_work_day;
use aoww_core::testkit::scenarios::reconcile_repair_ship_fuel;
use aoww_core::testkit::scenarios::sink;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeMap;

const MICRO: u64 = 1_000_000;

#[test]
fn repair_fuel_all_named_hulls_leave_no_aggregate_rounding_residue_in_empty_origin() {
    let (mut w, fleet, first, port) = fixture();
    // The design cache keys immutable catalogs by the address of Static.
    w.st = std::sync::Arc::new((*w.st).clone());
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut("repair_fuel_hull")
        .unwrap()
        .stats
        .insert("fuel_consumption".into(), 10.000005);
    let second = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "repair_fuel_hull".into(),
            variant: None,
            name: "Rounded second hull".into(),
            fleet: Some(w.naval.fleets[&fleet]),
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    // Co-located fixture membership, before installing any oil; this test pins
    // per-hull rounding rather than a manual remote deployment.
    let counts = named_counts(&w);
    synchronize_naval_counts(&mut w, &counts);
    w.event_queue.script_military_hour = Some(6);
    assert_eq!(w.naval.runtime.ship(ShipId(second)).unwrap().fleet, Some(w.naval.fleets[&fleet]));
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap();
    let aggregate = aoww_core::sim::unit_fuel::micro(aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(&w, f));
    let components = aoww_core::testkit::scenarios::fleet_detach_base_micro(&w, f);
    assert_ne!(aggregate, components, "fixture exercises real aggregate-versus-hull quantization");
    install_fleet_oil(&mut w, fleet, 100 * MICRO);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[first, second], None).unwrap();
    let old = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == fleet).unwrap();
    assert_eq!(old.stored_micro, 0, "every represented micro-unit follows the departing physical hulls");
    assert_eq!(w.logistics.repair_ship_fuel.iter().map(|b| b.stored_micro).sum::<u64>(), 100 * MICRO);
    assert_conserved(&w);
}

#[test]
fn repair_fuel_full_reader_rejects_future_identity_and_nonconserving_counters_atomically() {
    let (mut w, fleet, ship, _) = fixture();
    install_fleet_oil(&mut w, fleet, 96 * MICRO);
    start_repair(&mut w, fleet, 7);
    let row = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().clone();
    let path = aoww_core::testkit::TempSave::new("repair-fuel-bad-record");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let original = std::fs::read(&path).unwrap();
    let mut encoded = Bin::writer();
    encoded.item(&mut row.clone());
    let needle = encoded.written().unwrap();
    let offsets: Vec<_> = original.windows(needle.len()).enumerate().filter_map(|(i, b)| (b == needle.as_slice()).then_some(i)).collect();
    assert_eq!(offsets.len(), 1, "identify the complete saved independent hull record");
    let (mut target, _, _, _) = fixture();
    let before = aoww_core::testkit::world_bytes(&target);
    for fault in 0..4 {
        let mut bad = row.clone();
        match fault {
            0 => bad.ship = w.naval.runtime.next_ship_id(),
            1 => bad.stored_micro += 1,
            2 => bad.capacity_micro = bad.stored_micro.saturating_sub(1),
            _ => bad.last_consume_hour = Some((w.day as u64 + 1) * 24),
        }
        let mut b = Bin::writer();
        b.item(&mut bad);
        let replacement = b.written().unwrap();
        assert_eq!(replacement.len(), needle.len());
        let mut bytes = original.clone();
        bytes[offsets[0]..offsets[0] + needle.len()].copy_from_slice(&replacement);
        std::fs::write(&path, aoww_core::testkit::scenarios::reseal(bytes)).unwrap();
        assert!(aoww_core::sim::save_state::load_from(&mut target, &path).is_err(), "corruption {fault}");
        assert_eq!(aoww_core::testkit::world_bytes(&target), before, "rejected full restore must leave caller unchanged");
    }
}

#[test]
fn repair_fuel_movement_and_guns_keep_the_same_hour_maximum_across_rejoin() {
    let (mut w, fleet, ship, _) = fixture();
    install_fleet_oil(&mut w, fleet, 96 * MICRO);
    start_repair(&mut w, fleet, 7);
    tick(&mut w, 8);
    let attempted = w.naval.fuel_activity.iter().find(|r| r.kind == 1 && r.owner == 0 && r.id == ship).unwrap().requested_micro;
    let before = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().consumed_micro;
    let base = aoww_core::testkit::scenarios::naval_ship_base_fuel_hour(&w, w.naval.runtime.ship(ShipId(ship)).unwrap());
    let combat = (base * w.st.defines.supply_routing.navy_combat_fuel_cost as f64 * 1e6).round() as u64;
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 8, true);
    let paid = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().consumed_micro;
    assert_eq!(paid - before, combat.saturating_sub(attempted));
    // Exercise payment continuity across a real runtime identity transfer;
    // physical rendezvous admission is covered by the full voyage witness.
    let runtime = w.naval.fleets[&fleet];
    let counts = named_counts(&w);
    w.naval
        .runtime
        .apply_transfer(&aoww_core::naval_ship_runtime::TransferPlan {
            owner: 0,
            steps: vec![aoww_core::naval_ship_runtime::TransferStep::ToFleet { ship: ShipId(ship), fleet: runtime }],
        })
        .unwrap();
    w.naval.repair_returns.remove(&ship);
    synchronize_naval_counts(&mut w, &counts);
    join_repair_ship_fuel(&mut w, ship, Some(fleet));
    let before_fleet = w.logistics.unit_fuel_buffers.clone();
    let before_ship = w.logistics.repair_ship_fuel.clone();
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship, ship], 8, true);
    assert_eq!(w.logistics.unit_fuel_buffers, before_fleet);
    assert_eq!(w.logistics.repair_ship_fuel, before_ship);
    assert_conserved(&w);
}

fn fixture() -> (World, u32, u64, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.repair_returns.clear();
    w.naval.fleet_repair_policies.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.naval.fuel_activity.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][2] = 4;
    w.naval.repair_limits.fill(4);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "repair_fuel_hull".into(),
        HullDef {
            name: "repair_fuel_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("fuel_consumption".into(), 10.0),
                ("lg_attack".into(), 1.0),
                ("surface_visibility".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    let st = std::sync::Arc::make_mut(&mut w.st);
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[port as usize] = 2;
    // This witness verifies fuel/physical admission, not native repair duration.
    std::sync::Arc::make_mut(&mut st.defines).naval_repair_strength = 0.5;
    std::sync::Arc::make_mut(&mut st.map).adj_len_m.fill(100_000);
    // Make the built coastal port the actual capital supply source so reserve
    // refill tests exercise a reachable, supplied port rather than a hand-set
    // reach bitmap.
    w.capital[0] = aoww_types::ProvinceId(port);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), port) > 0);
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(&w)[port as usize], "capital supply reaches its own real coastal port");
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "repair_fuel_hull".into(),
            variant: None,
            name: "Repair fuel witness".into(),
            fleet: None,
            home_port: Some(port),
            hp: 40.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] = 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[id]).unwrap();
    let zone =
        w.st.map
            .neighbors(port as usize)
            .iter()
            .filter(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea)
            .map(|&p| w.st.prov_sea_zone[p as usize])
            .find(|&z| z != NONE)
            .unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(zone);
    // Build an actual named fleet voyage before beginning the reserve voyage.
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 6);
    (w, fleet, id, port)
}

fn install_fleet_oil(w: &mut World, fleet: u32, stored: u64) {
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap();
    let base = (aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(w, f) * MICRO as f64).round() as u64;
    let capacity = (base as f64 * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64).round() as u64;
    let key = (1, f.owner, fleet);
    let i = match w.logistics.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, b.owner, b.id)) {
        Ok(i) => i,
        Err(i) => {
            w.logistics.unit_fuel_buffers.insert(i, UnitFuelBuffer { branch: 1, owner: f.owner, id: fleet, ..Default::default() });
            i
        }
    };
    let row = &mut w.logistics.unit_fuel_buffers[i];
    // Seed the measured stock as a fixture-time refill at hour six while
    // retaining navigation's same-hour activity/consumption history.
    if stored >= row.stored_micro {
        row.transferred_micro = row.transferred_micro.saturating_add(stored - row.stored_micro);
    } else {
        row.lost_micro = row.lost_micro.saturating_add(row.stored_micro - stored);
    }
    row.stored_micro = stored;
    row.capacity_micro = capacity.max(stored);
    row.last_refill_hour = Some(6);
}

fn start_repair(w: &mut World, fleet: u32, hour: u32) {
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(w, CountryId(0), fleet, 2, true).unwrap();
    advance_naval_navigation(w, hour as u64);
    advance_naval_repair_returns(w, hour);
}

fn tick(w: &mut World, hour: u32) {
    w.day = hour / 24;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, hour as u64);
    advance_naval_navigation(w, hour as u64);
    advance_naval_repair_returns(w, hour);
    tick_naval_search(w, hour as u64);
    named_naval_combat_hour(w, hour);
}

fn stored_oil(w: &World) -> u128 {
    w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).map(|b| b.stored_micro as u128).sum::<u128>()
        + w.logistics.repair_ship_fuel.iter().map(|b| b.stored_micro as u128).sum::<u128>()
}
fn assert_conserved(w: &World) {
    for b in w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1) {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
                + b.lost_micro as u128,
            "fleet fuel ledger for {}",
            b.id
        );
    }
    for b in &w.logistics.repair_ship_fuel {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
                + b.lost_micro as u128,
            "reserve ship fuel ledger for {}",
            b.ship
        );
    }
}

fn save_reload(w: &mut World) -> World {
    let path = aoww_core::testkit::TempSave::new("repair-fuel");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let (mut fresh, _, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut fresh, &path).unwrap();
    fresh
}

#[test]
fn repair_fuel_detachment_is_known_and_conserves_the_real_fleet_store() {
    let (mut w, fleet, ship, _) = fixture();
    let fleet_view = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap();
    let starting = (aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(&w, fleet_view)
        * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64
        * MICRO as f64)
        .round() as u64;
    assert!(starting > 0);
    install_fleet_oil(&mut w, fleet, starting);
    let before = stored_oil(&w);
    let paid_before_departure =
        w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == 0 && b.id == fleet).unwrap().consumed_micro;
    start_repair(&mut w, fleet, 7);
    assert_eq!(aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&w, ship), Some(1000));
    let detached = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap();
    let source = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == 0 && b.id == fleet).unwrap();
    let expected_remaining = starting.saturating_sub(source.consumed_micro);
    assert_eq!(
        detached.stored_micro, expected_remaining,
        "the hull receives all remaining represented fuel after this hour's actual sailing payment"
    );
    assert_eq!(source.stored_micro, 0, "the old fleet store is debited exactly once");
    assert_eq!(source.transferred_out_micro, expected_remaining);
    assert_eq!(
        stored_oil(&w),
        before - (source.consumed_micro - paid_before_departure) as u128,
        "detachment preserves all oil except the actual navigation payment before the detach"
    );
    assert_conserved(&w);
}

#[test]
fn repair_fuel_capture_moves_carried_oil_to_the_new_ship_owner_without_rewriting_history() {
    use aoww_core::naval_ship_runtime::ShipId;

    let (mut w, _fleet, _, port) = fixture();
    w.pools.fuel[0] = 10_000;
    let reserve = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "repair_fuel_hull".into(),
            variant: None,
            name: "Captured reserve witness".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 7);
    let old = w
        .logistics
        .repair_ship_fuel
        .iter()
        .find(|b| b.owner == 0 && b.ship == reserve)
        .expect("a real reserve hull receives a physical fuel ledger")
        .clone();
    assert!(old.stored_micro > 0);
    let ratio_before_capture = aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&w, reserve);
    assert!(
        ratio_before_capture.is_some_and(|ratio| ratio < 1000),
        "the two-hour port refill is a partial tank, not an invented full tank"
    );

    w.wars.declare(0, 1);
    w.controller[port as usize] = aoww_types::CountryId(1);
    let before = named_counts(&w);
    w.naval.runtime.capture_ship(ShipId(reserve), 1).unwrap();
    synchronize_naval_counts(&mut w, &before);
    reconcile_repair_ship_fuel(&mut w);

    let payer_history = w.logistics.repair_ship_fuel.iter().find(|b| b.owner == 0 && b.ship == reserve).unwrap();
    let captor = w.logistics.repair_ship_fuel.iter().find(|b| b.owner == 1 && b.ship == reserve).unwrap();
    assert_eq!(payer_history.stored_micro, 0);
    assert_eq!(payer_history.transferred_out_micro, old.stored_micro);
    assert_eq!(payer_history.consumed_micro, old.consumed_micro);
    assert_eq!(captor.stored_micro, old.stored_micro);
    assert_eq!(captor.transferred_in_micro, old.stored_micro);
    assert_eq!(w.naval.runtime.ship(ShipId(reserve)).unwrap().owner, 1);
    assert_eq!(
        aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&w, reserve),
        ratio_before_capture,
        "capture transfers the measured amount without filling or draining the tank"
    );
    assert_conserved(&w);

    let bytes = aoww_core::testkit::world_bytes(&w);
    let resumed = save_reload(&mut w);
    assert_eq!(
        aoww_core::testkit::world_bytes(&resumed),
        bytes,
        "a fresh full save keeps both the original payer's history and the captor's physical store"
    );
    assert_eq!(aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&resumed, reserve), ratio_before_capture);
}

#[test]
fn repair_fuel_sunk_transit_ship_loses_its_remaining_oil_before_full_save() {
    let (mut w, fleet, ship, _) = fixture();
    let fuelled = (aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
    ) * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64
        * MICRO as f64)
        .round() as u64;
    install_fleet_oil(&mut w, fleet, fuelled);
    start_repair(&mut w, fleet, 7);
    tick(&mut w, 8);
    let zone = naval_repair_transit_zone(&w, ship).expect("reserve ship is in a real sea zone");
    let prior = w.logistics.repair_ship_fuel.iter().find(|b| b.ship == ship).unwrap().clone();
    assert!(prior.stored_micro > 0 && prior.consumed_micro > 0);

    sink(&mut w, CountryId(0), zone, NavalForce { screens: 1, ..Default::default() });
    let sunk = w.logistics.repair_ship_fuel.iter().find(|b| b.owner == 0 && b.ship == ship).unwrap();
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().status, ShipStatus::Sunk);
    assert_eq!(sunk.stored_micro, 0);
    assert_eq!(
        sunk.lost_micro,
        prior.lost_micro + prior.stored_micro,
        "the real sink path accounts for the remaining per-hull fuel as lost"
    );
    assert!(!w.naval.repair_returns.contains_key(&ship));
    assert_conserved(&w);
    let bytes = aoww_core::testkit::world_bytes(&w);
    let resumed = save_reload(&mut w);
    assert_eq!(
        aoww_core::testkit::world_bytes(&resumed),
        bytes,
        "the saved loss receipt remains valid immediately after sinking the detached hull"
    );
}

#[test]
fn repair_fuel_moves_pay_once_and_resume_from_fresh_full_save() {
    let (mut w, fleet, ship, _) = fixture();
    install_fleet_oil(&mut w, fleet, 80 * MICRO);
    start_repair(&mut w, fleet, 7);
    let detached = stored_oil(&w);
    let start = w.naval.repair_returns[&ship].progress_mm;
    let before = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().clone();
    tick(&mut w, 8);
    let after = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().clone();
    assert!(w.naval.repair_returns[&ship].progress_mm > start, "the reserve ship traverses an actual sea edge");
    assert!(after.consumed_micro > before.consumed_micro, "positive reserve-voyage movement consumes the ship's own oil");
    naval_work_day(&mut w, &[4, 0]);
    assert_eq!(w.naval.dockyards_used[0], 0, "a ship physically at sea cannot use repair dockyards");
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 40.0, "no repair work occurs before port arrival");
    assert_conserved(&w);
    let bytes = aoww_core::testkit::world_bytes(&w);
    let mut resumed = save_reload(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), bytes, "save/load uses a new fixture World, not only clone continuation");
    assert_eq!(
        aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&resumed, ship),
        aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&w, ship)
    );
    let duplicate = aoww_core::testkit::world_bytes(&resumed);
    tick(&mut resumed, 8);
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), duplicate, "same-hour retry neither moves nor charges twice");
    assert_eq!(stored_oil(&resumed), stored_oil(&w));
    assert!(detached >= stored_oil(&resumed));
    for h in 9..16 {
        tick(&mut resumed, h);
        tick(&mut w, h);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), aoww_core::testkit::world_bytes(&w));
}

#[test]
fn repair_fuel_shortage_changes_the_next_real_reserve_travel_distance() {
    let (mut fueled, fleet, ship, _) = fixture();
    install_fleet_oil(&mut fueled, fleet, 2_000 * MICRO);
    start_repair(&mut fueled, fleet, 7);
    let (mut empty, empty_fleet, empty_ship, _) = fixture();
    install_fleet_oil(&mut empty, empty_fleet, 2_000 * MICRO);
    start_repair(&mut empty, empty_fleet, 7);
    let depleted = empty.logistics.repair_ship_fuel.iter_mut().find(|b| b.ship == empty_ship).unwrap();
    depleted.lost_micro += depleted.stored_micro;
    depleted.stored_micro = 0;
    assert_eq!(aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&fueled, ship), Some(1000));
    assert_eq!(aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio(&empty, empty_ship), Some(0));
    let full_start = fueled.naval.repair_returns[&ship].progress_mm;
    let empty_start = empty.naval.repair_returns[&empty_ship].progress_mm;
    tick(&mut fueled, 8);
    tick(&mut empty, 8);
    let full_distance = fueled.naval.repair_returns[&ship].progress_mm - full_start;
    let empty_distance = empty.naval.repair_returns[&empty_ship].progress_mm - empty_start;
    assert!(full_distance > empty_distance, "fuel ratio is consumed by the real movement-speed path, not just exposed as a query");
    assert_conserved(&fueled);
    assert_conserved(&empty);
}

#[test]
fn repair_fuel_refills_only_after_physical_port_arrival_and_rejoins_without_duplication() {
    let (mut w, fleet, ship, port) = fixture();
    w.pools.fuel[0] = 10_000;
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(&w)[port as usize]);
    assert!(w.supply[port as usize] > 0, "fixture port has actual capital-sourced supply");
    // Begin with one hour of observed ship fuel so the actual sea voyage can
    // exhaust it; refilling is tested only after physical arrival in port.
    let base = (aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
    ) * MICRO as f64)
        .round() as u64;
    install_fleet_oil(&mut w, fleet, base.max(1));
    // Keep the origin at a known physical point so the returning hull can
    // rendezvous; a moving patrol is not expected to be caught by the reserve.
    start_repair(&mut w, fleet, 7);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Hold;
    let mut arrival = None;
    for h in 8..240 {
        let transferred = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().transferred_micro;
        tick(&mut w, h);
        if w.naval.repair_returns.get(&ship).is_some_and(|r| r.phase == VoyagePhase::Docked) {
            arrival = Some(h);
            break;
        }
        assert_eq!(
            w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap().transferred_micro,
            transferred,
            "fuel is not refilled while the vessel is physically at sea"
        );
    }
    let arrived = arrival.expect("a fueled, positive-speed reserve vessel must reach its open physical repair port");
    let row = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap();
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().home_port, Some(w.naval.repair_returns[&ship].position()));
    let depleted = row.stored_micro;
    tick(&mut w, arrived + 1);
    let refilled = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).unwrap();
    assert!(refilled.stored_micro > depleted, "port access transfers national fuel into the physically docked ship store");
    assert!(refilled.last_refill_hour.is_some_and(|h| h > arrived as u64));
    assert_conserved(&w);
    let docked = aoww_core::testkit::world_bytes(&w);
    let resumed = save_reload(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), docked, "full save restores a real docked reserve ship and its fuel ledger");
    w = resumed;
    // Repair it through the actual work allocation until its original fleet is
    // rejoined, then verify the separate ship store has merged exactly once.
    for h in arrived + 2..arrived + 240 {
        if h % 24 == 0 {
            naval_work_day(&mut w, &[4, 0]);
        }
        tick(&mut w, h);
        if !w.naval.repair_returns.contains_key(&ship) {
            break;
        }
    }
    assert!(!w.naval.repair_returns.contains_key(&ship), "repaired ship returns to its original task force");
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().fleet, w.naval.fleets.get(&fleet).copied());
    let joined = w.logistics.repair_ship_fuel.iter().find(|r| r.ship == ship).expect("ledger history remains after merge");
    assert_eq!(joined.stored_micro, 0, "join transfers carried oil out of the reserve account exactly once");
    assert!(joined.transferred_out_micro > 0);
    assert_conserved(&w);
    let joined_bytes = aoww_core::testkit::world_bytes(&w);
    let resumed = save_reload(&mut w);
    assert_eq!(
        aoww_core::testkit::world_bytes(&resumed),
        joined_bytes,
        "full save also restores the joined fleet's merged oil and tombstone ledger"
    );
}

#[test]
fn repair_fuel_full_save_rejects_trailing_corruption_atomically() {
    let (mut source, fleet, _, _) = fixture();
    install_fleet_oil(&mut source, fleet, 2_000 * MICRO);
    start_repair(&mut source, fleet, 7);
    let path = aoww_core::testkit::TempSave::new("repair-fuel-corrupt");
    aoww_core::sim::save_state::save_to(&source, &path).unwrap();
    let mut bytes = aoww_core::testkit::scenarios::unseal(std::fs::read(&path).unwrap());
    bytes.push(0xA5);
    std::fs::write(&path, aoww_core::testkit::scenarios::seal(bytes)).unwrap();
    let (mut target, _, _, _) = fixture();
    let before = aoww_core::testkit::world_bytes(&target);
    assert!(aoww_core::sim::save_state::load_from(&mut target, &path).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&target), before, "late file-integrity error does not partially replace the caller");
}
