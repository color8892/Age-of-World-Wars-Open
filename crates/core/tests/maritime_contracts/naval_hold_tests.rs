//! Native Hold/Control-Hold intent with real cursors. Distance ranking and
//! finishing an entered edge before turning remain documented engine policies.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ModuleDef;
use aoww_core::naval_ship_catalog::NamedVariant;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::SlotDef;
use aoww_core::naval_ship_catalog::VariantCondition;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_transfer_voyages;
use aoww_core::sim::naval_transfer_voyages::naval_transfer_positions_equal;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::fleet_transfer_position;
use aoww_core::testkit::scenarios::move_named_fleet_to;
use aoww_core::testkit::scenarios::naval_effective_ship_speed;
use aoww_core::testkit::scenarios::set_fleet_hold;
use aoww_core::testkit::scenarios::state_naval_hold_orders;
use aoww_core::testkit::scenarios::validate_naval_hold_orders;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture() -> (World, u32, u64, u32, u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.repair_returns.clear();
    w.naval.refit_voyages.clear();
    w.naval.transfer_voyages.clear();
    w.naval.fleet_repair_policies.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.naval.fuel_activity.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.air.fuel_carry.fill(0);
    w.pools.fuel.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][2] = 4;
    let ports: Vec<_> = w.st.naval_base_provinces.iter().copied().filter(|&p| w.controller[p as usize] == 0).take(2).collect();
    assert_eq!(ports.len(), 2);
    let (base, near) = (ports[0], ports[1]);
    let sea = *w.st.map.neighbors(base as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "hold_hull".into(),
        HullDef {
            name: "hold_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("fuel_consumption".into(), 10.0),
            ]),
            default_modules: BTreeMap::from([("gun".into(), "hold_gun1".into())]),
            slots: Some(BTreeMap::from([("gun".into(), SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() })])),
            ..Default::default()
        },
    );
    for (name, cost) in [("hold_gun1", 1.0), ("hold_gun2", 4.0)] {
        catalog.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some("gun".into()),
                add_stats: BTreeMap::from([("build_cost_ic".into(), cost), ("lg_attack".into(), 1.0)]),
                ..Default::default()
            },
        );
    }
    let tag = w.st.tags[0].clone();
    catalog.variants.insert(
        (tag.clone(), "hold_hull".into(), "Refit guns".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "hold_hull".into(),
            name: "Refit guns".into(),
            modules: BTreeMap::from([("gun".into(), "hold_gun2".into())]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[base as usize] = 2;
    st.naval_bases[near as usize] = 2;
    Arc::make_mut(&mut st.map).adj_len_m.fill(250_000);
    w.capital[0] = aoww_types::ProvinceId(base);
    w.pools.fuel[0] = 100_000;
    w.pools.max_fuel[0] = 200_000;
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), base) > 0);
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(&w)[base as usize]);
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "hold_hull".into(),
            variant: None,
            name: "Hold witness".into(),
            fleet: None,
            home_port: Some(base),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), base, &[ship]).unwrap();
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, NONE);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(zone),
        }),
    );
    // Fill the physical store at the actual dock before sailing. Ordinary
    // refill flow only supplies two hours at first, so assuming 10 knots for
    // a 250 km leg otherwise accidentally tests the fuel-shortage slowdown.
    let rules = &w.st.defines.supply_routing;
    let (flow, capacity) = (rules.navy_max_fuel_flow_mult, rules.unit_fuel_capacity_hours);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = capacity;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = flow;
    hour(&mut w, 0);
    hour(&mut w, 6);
    let pos = fleet_transfer_position(&w, fleet).unwrap();
    assert!(pos.progress_mm > 0);
    assert_eq!(pos.province(), Some(base));
    assert_eq!(pos.route.get(pos.leg as usize + 1), Some(&sea));
    (w, fleet, ship, base, near, sea)
}
fn hour(w: &mut World, h: u64) {
    w.day = (h / 24) as u32;
    w.event_queue.script_military_hour = Some(h);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, h);
    advance_naval_navigation(w, h);
}
fn consumed(w: &World) -> u64 {
    w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).map(|b| b.consumed_micro).sum()
}
fn same_point(w: &World, fleet: u32, before: &naval_transfer_voyages::NavalTransferPosition) {
    let after = fleet_transfer_position(w, fleet).unwrap();
    assert!(naval_transfer_positions_equal(w, before, &after));
    assert_eq!(before.progress_mm, after.progress_mm);
}
fn set_edge(w: &mut World, a: u32, b: u32, metres: u32) {
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    for (from, to) in [(a, b), (b, a)] {
        let i = map.neighbors(from as usize).iter().position(|&p| p == to).unwrap();
        map.adj_len_m[map.adj_start[from as usize] as usize + i] = metres;
    }
}
fn nearby_port(w: &mut World, near: u32, sea: u32) {
    let near_sea = *w.st.map.neighbors(near as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    assert!(w.st.map.neighbors(sea as usize).contains(&near_sea));
    set_edge(w, sea, near_sea, 1_000);
    set_edge(w, near_sea, near, 1_000);
}
#[test]
fn naval_hold_stay_preserves_entered_edge_and_resume_does_not_spend_paused_hours() {
    let (mut w, fleet, ship, _, _, _) = fixture();
    let before = fleet_transfer_position(&w, fleet).unwrap();
    let check = aoww_core::sim::world_day::checksum(&w);
    aoww_core::sim::naval_hold::fleet_hold_order_check(&w, CountryId(0), fleet, true).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), check);
    let command = Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true });
    aoww_core::testkit::diplomacy::apply(&mut w, &command);
    same_point(&w, fleet, &before);
    assert!(w.naval.hold_orders[&fleet].stay);
    assert_eq!(w.naval.hold_orders[&fleet].port, None);
    assert_eq!(
        aoww_core::sim::unit_fuel::activity::fleet_fuel_activity(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()),
        0.0,
        "the player's requested fuel estimate respects stationary intent too"
    );
    let paid = consumed(&w);
    let nation = w.pools.fuel[0];
    let stock = w.pools.ships.clone();
    for h in [7, 12, 24, 30] {
        hour(&mut w, h);
        same_point(&w, fleet, &before);
        assert_eq!(fleet_transfer_position(&w, fleet).unwrap().last_hour, h);
    }
    assert_eq!(consumed(&w), paid, "stationary Hold has no movement demand");
    assert_eq!(w.pools.ships, stock);
    assert!(w.pools.fuel[0] <= nation, "no oil is created by a stationary order");
    let retry = aoww_core::testkit::world_bytes(&w);
    hour(&mut w, 30);
    assert_eq!(aoww_core::testkit::world_bytes(&w), retry);
    let zone = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().target_zone;
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: zone,
        }),
    );
    assert!(!w.naval.hold_orders.contains_key(&fleet));
    let expected = (naval_effective_ship_speed(&w, ship, before.province().unwrap()) * 1_852_000.0).round() as u64;
    hour(&mut w, 31);
    let after = fleet_transfer_position(&w, fleet).unwrap();
    assert_eq!(after.province(), before.province());
    assert_eq!(after.progress_mm, before.progress_mm + expected, "resuming Patrol receives one hour, not the entire stationary interval");
}

#[test]
fn naval_hold_stay_at_sea_vertex_neither_snaps_to_base_nor_loses_intent_on_rebase() {
    let (mut w, fleet, ship, base, near, sea) = fixture();
    hour(&mut w, 14);
    let before = fleet_transfer_position(&w, fleet).unwrap();
    assert_eq!(before.province(), Some(sea));
    assert_eq!(before.progress_mm, 0);
    set_fleet_hold(&mut w, CountryId(0), fleet, true).unwrap();
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseFleet { owner: CountryId(0), fleet_id: fleet, new_base_prov: near }),
    );
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().base_prov, near);
    assert_ne!(base, near);
    for h in [15, 24, 48] {
        hour(&mut w, h);
        same_point(&w, fleet, &before);
        assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    }
    assert!(w.naval.hold_orders[&fleet].stay);
    assert_eq!(w.naval.hold_orders[&fleet].port, None);
}

#[test]
fn naval_hold_return_selects_reachable_nonbase_port_and_arrives_only_after_real_distance() {
    let (mut w, fleet, ship, base, near, sea) = fixture();
    nearby_port(&mut w, near, sea);
    let before = fleet_transfer_position(&w, fleet).unwrap();
    let command = Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: false });
    aoww_core::testkit::diplomacy::apply(&mut w, &command);
    assert_eq!(w.naval.hold_orders[&fleet].port, Some(near));
    assert_ne!(base, near);
    same_point(&w, fleet, &before);
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    aoww_core::testkit::assert_world_unchanged!(w, aoww_core::testkit::diplomacy::apply(&mut w, &command));
    hour(&mut w, 7);
    assert!(fleet_transfer_position(&w, fleet).unwrap().progress_mm > before.progress_mm);
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None, "choosing a port does not teleport there");
    for h in 8..=40 {
        hour(&mut w, h);
        if aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship) == Some(near) {
            break;
        }
    }
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(near));
    assert_eq!(
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().base_prov,
        base,
        "configured home is not the selected physical destination"
    );
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().home_port, Some(base));
    assert!(validate_naval_hold_orders(&w));
}

#[test]
fn naval_hold_no_usable_port_waits_at_real_partial_cursor_without_inventing_a_base() {
    let (mut w, fleet, ship, _, _, _) = fixture();
    let before = fleet_transfer_position(&w, fleet).unwrap();
    Arc::make_mut(&mut w.st).naval_bases.fill(0);
    set_fleet_hold(&mut w, CountryId(0), fleet, false).unwrap();
    assert_eq!(w.naval.hold_orders[&fleet].port, None);
    assert_eq!(
        aoww_core::sim::unit_fuel::activity::fleet_fuel_activity(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()),
        0.0,
        "a blocked return does not quote movement fuel from its retained edge"
    );
    let paid = consumed(&w);
    for h in [7, 14, 24, 48] {
        hour(&mut w, h);
        same_point(&w, fleet, &before);
        assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    }
    let last = fleet_transfer_position(&w, fleet).unwrap();
    assert_eq!(consumed(&w), paid);
    assert_eq!(last.last_hour, 48);
    assert_eq!(w.naval.hold_orders[&fleet].port, None);
}

#[test]
fn naval_hold_unknown_future_foreign_and_refit_busy_preflight_are_atomic() {
    let (w, fleet, ship, base, _, _) = fixture();
    for mode in 0..3 {
        let mut candidate = w.clone();
        let owner = if mode == 0 { 1 } else { 0 };
        if mode == 1 {
            let runtime = candidate.naval.fleets[&fleet];
            candidate.naval.navigation_runtime.fleets.retain(|r| r.fleet != runtime.0);
        }
        if mode == 2 {
            candidate.event_queue.script_military_hour = Some(5);
        }
        let before = aoww_core::sim::world_day::checksum(&candidate);
        let nav = candidate.naval.navigation_runtime.clone();
        let orders = candidate.naval.hold_orders.clone();
        assert!(aoww_core::sim::naval_hold::fleet_hold_order_check(&candidate, CountryId(owner), fleet, true).is_err());
        assert!(set_fleet_hold(&mut candidate, CountryId(owner), fleet, true).is_err());
        aoww_core::testkit::diplomacy::apply(
            &mut candidate,
            &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(owner), fleet_id: fleet, stay: true }),
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&candidate), before);
        assert_eq!(candidate.naval.navigation_runtime, nav);
        assert_eq!(candidate.naval.hold_orders, orders);
    }
    let mut busy = w;
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut busy,
        CountryId(0),
        ship,
        "hold_hull",
        Some("Refit guns"),
        1,
    )
    .unwrap();
    let temp = busy.naval.refit_voyages[&ship].fleet;
    let before = aoww_core::testkit::world_bytes(&busy);
    assert!(aoww_core::sim::naval_hold::fleet_hold_order_check(&busy, CountryId(0), temp, true).is_err());
    assert!(set_fleet_hold(&mut busy, CountryId(0), temp, false).is_err());
    aoww_core::testkit::diplomacy::apply(
        &mut busy,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: temp, stay: true }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&busy), before);
    assert_eq!(busy.naval.work.iter().find(|w| w.id == work).unwrap().port, base);
}

#[test]
fn naval_hold_manual_intent_is_removed_on_disband_and_dynamic_country_reset() {
    let (mut w, fleet, ship, _, _, _) = fixture();
    set_fleet_hold(&mut w, CountryId(0), fleet, true).unwrap();
    let cursor = aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ship).unwrap();
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: fleet }),
    );
    assert!(!w.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet));
    assert!(!w.naval.hold_orders.contains_key(&fleet));
    assert!(w.naval.transfer_voyages.contains_key(&ship));
    let after = aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ship).unwrap();
    assert!(naval_transfer_positions_equal(&w, &cursor, &after));
    let (mut reset, fleet, _, _, _, _) = fixture();
    set_fleet_hold(&mut reset, CountryId(0), fleet, false).unwrap();
    clear_dynamic_country_state(&mut reset, 0);
    assert!(reset.naval.hold_orders.is_empty());
    let (mut captured, fleet, ship, _, _, _) = fixture();
    set_fleet_hold(&mut captured, CountryId(0), fleet, true).unwrap();
    let cursor = fleet_transfer_position(&captured, fleet).unwrap();
    // The inheritance wrapper's documented contract requires its engine mirror
    // to change owner along with the actual named runtime fleet.
    captured.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().owner = 1;
    move_named_fleet_to(&mut captured, fleet, 1);
    assert_eq!(captured.naval.runtime.ship(ShipId(ship)).unwrap().owner, 1);
    assert!(!captured.naval.hold_orders.contains_key(&fleet));
    same_point(&captured, fleet, &cursor);
}

#[test]
fn naval_hold_return_replans_port_loss_and_blocked_access_without_relocating_the_cursor() {
    let (mut w, fleet, ship, base, near, sea) = fixture();
    nearby_port(&mut w, near, sea);
    set_fleet_hold(&mut w, CountryId(0), fleet, false).unwrap();
    assert_eq!(w.naval.hold_orders[&fleet].port, Some(near));
    Arc::make_mut(&mut w.st).naval_bases[near as usize] = 0;
    hour(&mut w, 7);
    assert_eq!(w.naval.hold_orders[&fleet].port, Some(base));
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    let before = fleet_transfer_position(&w, fleet).unwrap();
    let paid = consumed(&w);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert((base.min(sea), base.max(sea)), aoww_core::sea_passage::Passage { name: "Hold blocked entered edge".into(), rule: None });
    hour(&mut w, 8);
    assert_eq!(w.naval.hold_orders[&fleet].port, None);
    same_point(&w, fleet, &before);
    assert_eq!(consumed(&w), paid);
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).sea_passages.remove(&(base.min(sea), base.max(sea)));
    Arc::make_mut(&mut w.st).naval_bases[near as usize] = 2;
    hour(&mut w, 9);
    assert_eq!(w.naval.hold_orders[&fleet].port, Some(near));
    let after = fleet_transfer_position(&w, fleet).unwrap();
    let work = (naval_effective_ship_speed(&w, ship, before.province().unwrap()) * 1_852_000.0).round() as u64;
    assert_eq!(after.province(), before.province());
    assert_eq!(after.progress_mm, before.progress_mm + work);
    for h in 10..=40 {
        hour(&mut w, h);
        if aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship) == Some(near) {
            break;
        }
    }
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(near));
}

#[test]
fn naval_hold_map_target_preserves_stay_and_rebase_preserves_explicit_return_mode() {
    let (mut w, fleet, _, _, near, sea) = fixture();
    nearby_port(&mut w, near, sea);
    set_fleet_hold(&mut w, CountryId(0), fleet, true).unwrap();
    let before = fleet_transfer_position(&w, fleet).unwrap();
    let mission = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().mission;
    let command = Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
        owner: CountryId(0),
        fleet_id: fleet,
        mission,
        target_zone: Some(w.st.prov_sea_zone[sea as usize]),
    });
    aoww_core::testkit::diplomacy::apply(&mut w, &command);
    assert!(w.naval.hold_orders[&fleet].stay);
    same_point(&w, fleet, &before);
    hour(&mut w, 7);
    same_point(&w, fleet, &before);
    set_fleet_hold(&mut w, CountryId(0), fleet, false).unwrap();
    assert_eq!(w.naval.hold_orders[&fleet].port, Some(near));
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseFleet { owner: CountryId(0), fleet_id: fleet, new_base_prov: near }),
    );
    assert!(!w.naval.hold_orders[&fleet].stay);
    assert_eq!(w.naval.hold_orders[&fleet].port, Some(near));
    same_point(&w, fleet, &before);
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().base_prov, near);
    hour(&mut w, 8);
    assert!(fleet_transfer_position(&w, fleet).unwrap().progress_mm > before.progress_mm);
}

#[test]
fn naval_hold_codec_rejects_nonbinary_flags_duplicate_order_and_port_route_mismatch() {
    let (mut w, fleet, _, _, near, sea) = fixture();
    nearby_port(&mut w, near, sea);
    set_fleet_hold(&mut w, CountryId(0), fleet, false).unwrap();
    let live = w.naval.hold_orders.clone();
    let header = aoww_core::testkit::steps::save_header(&w);
    for (stay, present) in [(2u8, 0u8), (0, 2)] {
        let mut writer = aoww_core::save::Bin::writer();
        writer.header(&mut header.clone());
        writer.num(&mut 1u32);
        writer.num(&mut fleet.clone());
        writer.num(&mut 0u16);
        writer.num(&mut stay.clone());
        writer.num(&mut present.clone());
        let mut reader = aoww_core::save::Bin::reader(writer.written().unwrap());
        reader.header(&mut aoww_core::save::Header::default());
        state_naval_hold_orders(&mut w, &mut reader);
        assert!(reader.done().is_err());
        assert_eq!(w.naval.hold_orders, live);
    }
    let mut writer = aoww_core::save::Bin::writer();
    writer.header(&mut header.clone());
    writer.vec(&mut vec![(fleet, live[&fleet].clone()), (fleet, live[&fleet].clone())]);
    let mut reader = aoww_core::save::Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    state_naval_hold_orders(&mut w, &mut reader);
    assert!(reader.done().is_err());
    assert_eq!(w.naval.hold_orders, live);
    let mut bad = w.clone();
    let runtime = bad.naval.fleets[&fleet].0;
    let row = bad.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
    row.route.truncate(2);
    assert_ne!(row.route.last().copied(), Some(near));
    assert!(!validate_naval_hold_orders(&bad));
    let mut bad = w;
    set_fleet_hold(&mut bad, CountryId(0), fleet, true).unwrap();
    let row = bad.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
    row.route.push(near);
    assert!(!validate_naval_hold_orders(&bad), "Stay cannot smuggle a future unentered route");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native Hold tooltip and defines")]
fn native_naval_hold_tooltip_and_movement_cost_drive_actual_stay_and_return() {
    let dir = aoww_core::testkit::game_dir().expect("native source required");
    let text = aoww_core::pdx::read_text(&dir.join("localisation/english/core_l_english.yml")).unwrap();
    let line = text.lines().find(|line| line.trim_start().starts_with("NAVAL_MISSION_NAME_HOLD_DESC:")).unwrap();
    assert!(line.contains("§GClick§! or £h"));
    assert!(line.contains("move to the closest port"));
    assert!(line.contains("Ctrl+Click"));
    assert!(line.contains("£ctrl  +£h"));
    assert!(line.contains("stay put"));
    assert!(line.contains("Shore Bombardment"));
    assert!(line.contains("Carriers placed on Hold while at sea"));
    assert!(line.contains("standard air missions"));
    let native = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(native.supply_routing.navy_hold_mission_movement_cost, 1.0);
    assert_eq!(native.supply_routing.navy_on_base_fuel_cost, 0.0);
    assert_eq!(native.supply_routing.navy_combat_fuel_cost, 2.0);
    let (mut moving, fleet, _, _, _, _) = fixture();
    Arc::make_mut(&mut moving.st).defines = Arc::new(native);
    let mut stationary = moving.clone();
    set_fleet_hold(&mut moving, CountryId(0), fleet, false).unwrap();
    set_fleet_hold(&mut stationary, CountryId(0), fleet, true).unwrap();
    let before = fleet_transfer_position(&moving, fleet).unwrap();
    let paid = consumed(&moving);
    let order = moving.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap();
    let expected = (aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(&moving, order)
        * moving.st.defines.supply_routing.navy_hold_mission_movement_cost as f64
        * 1e6)
        .round() as u64;
    assert!(expected > 0);
    hour(&mut moving, 7);
    hour(&mut stationary, 7);
    assert_eq!(consumed(&moving) - paid, expected);
    assert_eq!(consumed(&stationary), paid);
    same_point(&stationary, fleet, &before);
    assert!(fleet_transfer_position(&moving, fleet).unwrap().progress_mm > before.progress_mm);
}
