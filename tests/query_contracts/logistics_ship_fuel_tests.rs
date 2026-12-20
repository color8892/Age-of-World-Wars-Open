use crate::query::logistics::panel;
use aoww_core::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use aoww_core::naval_ship_runtime::{ShipDraft, ShipId, ShipRuntime};
use aoww_core::sim::CountryId;
use aoww_core::sim::repair_ship_fuel::NavalShipFuelBuffer;
use aoww_world::World;
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture() -> (World, u64, u64, u64, u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(aoww_core::sim::WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let sea =
        *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == aoww_core::map::ProvKind::Sea).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "projection_hull".into(),
        HullDef {
            name: "projection_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 100.0),
                ("build_cost_ic".into(), 10.0),
                ("naval_speed".into(), 10.0),
                ("fuel_consumption".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 1;
    let mut ids = Vec::new();
    for owner in [0, 0, 1] {
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "projection_hull".into(),
                variant: None,
                name: format!("Projection {}", ids.len()),
                fleet: None,
                home_port: Some(port),
                hp: 100.0,
                hp_max: 100.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap()
            .0;
        ids.push(id);
        w.pools.ships[owner as usize] += 1;
    }
    w.logistics.repair_ship_fuel = vec![
        NavalShipFuelBuffer {
            owner: 0,
            ship: ids[0],
            capacity_micro: 4_000_000,
            stored_micro: 500_000,
            transferred_micro: 1_000_000,
            consumed_micro: 100_000,
            lost_micro: 50_000,
            transferred_out_micro: 200_000,
            returned_micro: 150_000,
            last_refill_hour: Some(1),
            last_consume_hour: Some(1),
            ..Default::default()
        },
        NavalShipFuelBuffer { owner: 0, ship: ids[1], capacity_micro: 4_000_000, ..Default::default() },
        NavalShipFuelBuffer {
            owner: 1,
            ship: ids[2],
            capacity_micro: 4_000_000,
            stored_micro: 2_000_000,
            transferred_micro: 2_000_000,
            ..Default::default()
        },
    ];
    w.naval.runtime.set_ship_port(0, ShipId(ids[1]), None).unwrap();
    w.naval.repair_returns.insert(ids[1], Default::default());
    let r = w.naval.repair_returns.get_mut(&ids[1]).unwrap();
    r.ship = ids[1];
    r.owner = 0;
    r.group = ids[1];
    r.route = vec![sea, port];
    r.progress_mm = 1;
    r.observed_hp = 100.0;
    (w, ids[0], ids[1], ids[2], port, sea)
}

#[test]
fn reserve_ship_fuel_projection_preserves_unknown_owner_isolation_and_u64_identity_purely() {
    let (mut w, known, at_sea, foreign, port, sea) = fixture();
    // Historical zero-oil rows can retain a full-width ID without a live hull.
    let wide = u32::MAX as u64 + 37;
    w.logistics.repair_ship_fuel.insert(2, NavalShipFuelBuffer { owner: 0, ship: wide, ..Default::default() });
    let before = aoww_core::sim::world_day::checksum(&w);
    let tanks = w.logistics.repair_ship_fuel.clone();
    let voyages = w.naval.repair_returns.clone();
    let view = panel(&aoww::query::RULES, &w, 0);
    assert_eq!(view.ship_fuel.len(), 3);
    assert!(view.ship_fuel.iter().all(|r| r.ship != foreign));
    let row = view.ship_fuel.iter().find(|r| r.ship == known).unwrap();
    assert!(row.active);
    assert_eq!(row.province, Some(port));
    assert_eq!(row.fuel_per_mille, Some(500));
    assert_eq!(
        (row.capacity_micro, row.stored_micro, row.transferred_micro, row.consumed_micro, row.lost_micro),
        (4_000_000, 500_000, 1_000_000, 100_000, 50_000)
    );
    assert_eq!((row.transferred_in_micro, row.transferred_out_micro, row.returned_micro), (0, 200_000, 150_000));
    assert_eq!((row.last_refill_hour, row.last_consume_hour), (Some(1), Some(1)));
    let row = view.ship_fuel.iter().find(|r| r.ship == at_sea).unwrap();
    assert!(row.active);
    assert_eq!(row.fuel_per_mille, Some(0));
    assert_eq!(row.phase, Some(aoww_core::sim::VoyagePhase::Outbound));
    assert_eq!(row.province, Some(sea));
    assert!(!row.route_available);
    assert_eq!(row.supply_per_mille, 0);
    let row = view.ship_fuel.iter().find(|r| r.ship == wide).unwrap();
    assert!(!row.active);
    assert_eq!(row.ship, wide);
    assert_eq!(row.fuel_per_mille, None, "missing current identity remains unknown");
    assert_eq!(panel(&aoww::query::RULES, &w, 1).ship_fuel.iter().map(|r| r.ship).collect::<Vec<_>>(), vec![foreign]);
    assert!(panel(&aoww::query::RULES, &w, u16::MAX).ship_fuel.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(w.logistics.repair_ship_fuel, tanks);
    assert_eq!(w.naval.repair_returns, voyages);
}

#[test]
fn ordinary_reserve_ship_fuel_projection_uses_real_navigation_and_keeps_historical_payer_private() {
    let (mut w, ship, _, foreign, port, sea) = fixture();
    w.naval.repair_returns.clear(); // This case exercises only the ordinary return driver.
    // Existing measured fixture deliveries occurred at hour 1; issue all
    // commands later, without retroactively creating a fleet at hour 0.
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_commands::Command::Country(aoww_commands::CountryCommand::SetHumanCountry { owner: CountryId(0) })],
    );
    // Keep the first physical edge longer than a day at ten knots. The
    // public hourly driver, rather than an injected cursor, creates progress.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).adj_len_m.fill(10_000_000);
    w.pools.fuel[0] = 100_000;
    w.pools.max_fuel[0] = 200_000;
    w.supply.fill(1000);
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_ratio.fill(1000);
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, aoww_core::sim::NONE);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: aoww_world::types::NavalMission::Patrol,
            target_zone: Some(zone),
        })],
    );
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap().mission, aoww_world::types::NavalMission::Patrol);
    let departure = aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ship).expect("actual named fleet position");
    assert!(departure.progress_mm > 0, "ordinary hourly navigation entered a real edge");
    assert!(departure.route.get(departure.leg as usize + 1).is_some());
    let from = departure.province().unwrap();
    let to = departure.route[departure.leg as usize + 1];
    assert!(w.st.map.neighbors(from as usize).contains(&to));
    w.event_queue.script_military_hour = Some(w.day as u64 * 24);
    assert!(departure.last_hour <= w.event_queue.script_military_hour.unwrap());
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ship], None).unwrap();
    let cursor = aoww_core::sim::naval_transfer_voyages::naval_transfer_position(&w, ship).expect("independent ordinary return position");
    assert_eq!(cursor.province(), departure.province());
    assert_eq!(cursor.route.get(cursor.leg as usize + 1), departure.route.get(departure.leg as usize + 1));
    assert_eq!(cursor.progress_mm, departure.progress_mm);
    assert!(w.naval.transfer_voyages.contains_key(&ship));
    assert!(!w.naval.repair_returns.contains_key(&ship));
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let tanks = w.logistics.repair_ship_fuel.clone();
    let voyages = w.naval.transfer_voyages.clone();
    let view = panel(&aoww::query::RULES, &w, 0);
    let row = view.ship_fuel.iter().find(|r| r.ship == ship).unwrap();
    assert!(row.active);
    assert_eq!(row.province, cursor.province());
    assert!(row.province.is_some());
    assert_eq!(row.phase, None, "an ordinary return is not a repair phase");
    assert!(!row.route_available);
    assert_eq!(row.supply_per_mille, 0);
    assert!(view.ship_fuel.iter().all(|r| r.ship != foreign));
    assert!(panel(&aoww::query::RULES, &w, 1).ship_fuel.iter().all(|r| r.ship != ship));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(w.logistics.repair_ship_fuel, tanks);
    assert_eq!(w.naval.transfer_voyages, voyages);

    // Retained old-payer counters must not disclose the captor's current
    // cursor, phase, or tank, even while the prior ordinary book remains.
    w.naval.runtime.capture_ship(ShipId(ship), 1).unwrap();
    w.pools.ships[0] -= 1;
    w.pools.ships[1] += 1;
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let tanks = w.logistics.repair_ship_fuel.clone();
    let voyages = w.naval.transfer_voyages.clone();
    let row = panel(&aoww::query::RULES, &w, 0).ship_fuel.into_iter().find(|r| r.ship == ship).unwrap();
    assert!(!row.active);
    assert_eq!(row.province, None);
    assert_eq!(row.phase, None);
    assert_eq!(row.fuel_per_mille, None);
    assert!(!row.route_available);
    assert_eq!(row.supply_per_mille, 0);
    assert!(panel(&aoww::query::RULES, &w, 1).ship_fuel.iter().all(|r| r.ship != ship));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(w.logistics.repair_ship_fuel, tanks);
    assert_eq!(w.naval.transfer_voyages, voyages);
}

#[test]
fn historical_ship_fuel_payer_does_not_see_captors_position_or_tank_ratio() {
    let (mut w, ship, _, _, _, _) = fixture();
    w.naval.runtime.capture_ship(ShipId(ship), 1).unwrap();
    w.pools.ships[0] -= 1;
    w.pools.ships[1] += 1;
    let b = &mut w.logistics.repair_ship_fuel[0];
    b.transferred_out_micro += b.stored_micro;
    b.stored_micro = 0;
    let before = w.logistics.repair_ship_fuel.clone();
    let row = panel(&aoww::query::RULES, &w, 0).ship_fuel.into_iter().find(|r| r.ship == ship).unwrap();
    assert!(!row.active);
    assert_eq!(row.province, None);
    assert_eq!(row.phase, None);
    assert_eq!(row.fuel_per_mille, None);
    assert!(!row.route_available);
    assert_eq!(row.supply_per_mille, 0);
    assert_eq!(row.consumed_micro, 100_000);
    assert_eq!(w.logistics.repair_ship_fuel, before);
}
