//! Exact AIR stock, payment, physical shipments and complete-save witnesses.
use aoww_core::aircraft_service_runtime::{ServicePropertyEntry, ServiceRole};
use aoww_core::country_ai::Ideology;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::lend_lease::Cargo;
use aoww_core::sim::lend_lease::lend_lease_state_valid;
use aoww_core::sim::lend_lease::ship_cargo;
use aoww_core::sim::market::buy_from_market;
use aoww_core::sim::market::cancel_purchase;
use aoww_core::sim::market::set_market_offer;
use aoww_core::sim::market::tick_market;
use aoww_core::sim::market_models::buy_model_from_market;
#[cfg(test)]
use aoww_core::sim::market_models::market_model_stock;
use aoww_core::sim::{AirMission, EquipmentType, LendLeaseShipment, MarketError, PurchaseContract, WarMode, equipment_designs};
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::draw_cargo_aircraft;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
const SELLER: u16 = 0;
const BUYER: u16 = 1;
const FIGHTER: u8 = EquipmentType::Fighter as u8;

fn fixture() -> (World, u32, u32, u32) {
    let (mut w, source, target, cas) = aoww_core::testkit::aircraft_conversion_world();
    w.buildings.state_civ.fill(20);
    w.politics.ideology.fill(Ideology::Democratic);
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[ServicePropertyEntry {
            owner: SELLER,
            role: ServiceRole::Fighter,
            wing: None,
            model: Some(source),
            sender: Some(BUYER),
            reliability_delta_ppm: 120_000,
            count: 10,
        }])
        .unwrap();
    (w, source, target, cas)
}
fn dispatch(w: &mut World, id: u32) {
    let p = w.commerce.equipment_market.purchase_contracts.iter_mut().find(|p| p.id == id).unwrap();
    p.paid = p.remaining as i64 * p.unit_price as i64;
    w.day = p.next_delivery;
    tick_market(w);
}
fn restore(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("air-model-market");
    let before = aoww_core::testkit::world_bytes(w);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(w), before);
    let mut loaded = w.clone();
    loaded.air.air_service.aircraft_service = Default::default();
    loaded.commerce.equipment_market.equipment_offers.clear();
    loaded.commerce.equipment_market.purchase_contracts.clear();
    loaded.commerce.lend_lease.lend_lease_shipments.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    loaded
}
fn stock(w: &World, owner: u16, model: u32) -> u32 {
    w.air.air_service.aircraft_service.named_stock(owner, model)
}
fn assert_service(w: &World) {
    w.air.air_service.aircraft_service.check_invariants(&service_source(w)).unwrap();
    assert!(aoww_core::sim::market_models::exact_market_state_valid(w));
}
fn list_and_buy(w: &mut World, model: u32, amount: u32) -> u32 {
    aoww_core::sim::market_models::set_market_model_offer(w, CountryId(SELLER), FIGHTER, model, amount, 1).unwrap();
    buy_model_from_market(w, CountryId(BUYER), CountryId(SELLER), FIGHTER, model, amount, 3).unwrap()
}
fn equipment(text: &str) -> aoww_core::equipment::EquipmentData {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("air-market-equipment-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("cargo.txt");
    std::fs::write(&path, text).unwrap();
    let result = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    result
}
fn transport_equipment(weight: &str) -> aoww_core::equipment::EquipmentData {
    equipment(&format!(
        r#"equipments={{ transport_plane_equipment={{ is_archetype=yes type=air_transport
        build_cost_ic=38 air_defence=20 air_agility=10 maximum_speed=400 air_range=1000 reliability=0.8 {weight} }}
        transport_plane_equipment_1={{archetype=transport_plane_equipment}} }}"#
    ))
}
fn transport(weight: &str) -> (World, u32) {
    let mut data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB"], 0, 20);
    data.equipment = transport_equipment(weight);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.transports.fill(0);
    w.pools.scouts.fill(0);
    w.session.human_country = Some(SELLER);
    let plan = w.st.equipment.resolve_design("transport_plane_equipment_1", None, &Default::default(), &Default::default()).unwrap();
    assert!(plan.complete);
    let model = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    w.equipment.equipment_designs[SELLER as usize].push(equipment_designs::EquipmentDesign {
        id: model,
        version: model,
        name: "Physical freighter".into(),
        kind: Some(EquipmentType::Transport),
        ready: true,
        allow_without_tech: true,
        plan,
        ..Default::default()
    });
    change_named_aircraft_stock(&mut w, CountryId(SELLER), model, EquipmentType::Transport, 5).unwrap();
    (w, model)
}

#[test]
fn air_model_market_actual_price_and_daily_payment_deliver_only_the_signed_model() {
    let (mut w, source, target, _) = fixture();
    let actual = aoww_core::sim::equipment_inventory::equipment_design_any(&w, source).unwrap().effective_ic_cost() as f64;
    let expected = (actual * w.st.defines.market_ic_to_cic as f64).round() as u32;
    assert_eq!(aoww_core::sim::market_models::market_model_unit_price(&w, FIGHTER, source, 1), Ok(expected));
    assert!(aoww_core::sim::market_models::market_model_unit_price(&w, FIGHTER, target, 1).unwrap() > expected);
    let id = list_and_buy(&mut w, source, 5);
    let due = w.commerce.equipment_market.purchase_contracts[0].next_delivery;
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), FIGHTER, source, 5, 2).unwrap();
    assert_eq!(w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == id).unwrap().unit_price, expected);
    for day in 1..=due {
        w.day = day;
        tick_market(&mut w);
    }
    assert_eq!((stock(&w, SELLER, source), stock(&w, BUYER, source), stock(&w, BUYER, target)), (5, 5, 0));
    assert_eq!(w.pools.fighters[0] + w.pools.fighters[1], 10);
    assert!(w.commerce.equipment_market.purchase_contracts.is_empty());
    assert_service(&w);
}

#[test]
fn air_model_market_stockout_never_substitutes_anonymous_or_another_model() {
    let (mut w, source, target, _) = fixture();
    change_named_aircraft_stock(&mut w, CountryId(SELLER), target, EquipmentType::Fighter, 10).unwrap();
    let id = list_and_buy(&mut w, source, 5);
    change_named_aircraft_stock(&mut w, CountryId(SELLER), source, EquipmentType::Fighter, -10).unwrap();
    w.pools.fighters[0] += 100;
    synchronize_aircraft_service(&mut w).unwrap();
    w.day = w.commerce.equipment_market.purchase_contracts[0].next_delivery;
    tick_market(&mut w);
    assert!(w.commerce.equipment_market.purchase_contracts[0].paid > 0);
    assert_eq!(w.commerce.equipment_market.purchase_contracts[0].remaining, 5);
    assert_eq!((stock(&w, BUYER, source), stock(&w, SELLER, target)), (0, 10));
    assert!(aoww_core::sim::market_models::exact_market_state_valid(&w), "an out-of-stock signed contract must remain saveable");
    change_named_aircraft_stock(&mut w, CountryId(SELLER), source, EquipmentType::Fighter, 2).unwrap();
    dispatch(&mut w, id);
    assert_eq!(
        (stock(&w, BUYER, source), stock(&w, SELLER, target), w.commerce.equipment_market.purchase_contracts[0].remaining),
        (2, 10, 3)
    );
    assert_service(&w);
}

#[test]
fn air_model_market_shared_category_and_named_promises_cannot_oversell() {
    let (mut w, source, target, _) = fixture();
    change_named_aircraft_stock(&mut w, CountryId(SELLER), target, EquipmentType::Fighter, 5).unwrap();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), FIGHTER, source, 10, 1).unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(!set_market_offer(&mut w, CountryId(SELLER), FIGHTER, 6, 1));
    assert_eq!(
        aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), FIGHTER, target, 6, 1),
        Err(MarketError::NothingForSale)
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(set_market_offer(&mut w, CountryId(SELLER), FIGHTER, 5, 1));
    let generic = buy_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), FIGHTER, 5, 1).unwrap();
    dispatch(&mut w, generic);
    assert_eq!((stock(&w, SELLER, source), stock(&w, BUYER, source), stock(&w, BUYER, target)), (10, 0, 5));
    assert_service(&w);
}

#[test]
fn air_model_market_deployed_and_grounded_reserved_wings_are_excluded() {
    let (mut w, source, _, _) = fixture();
    let base = w.state_owner.iter().position(|&c| c == SELLER).unwrap() as u16;
    let mut wings = Vec::new();
    for (count, mission) in [(4, AirMission::AirSuperiority), (3, AirMission::None)] {
        let mut wing = new_wing(&mut w, CountryId(SELLER), base, AirWingType::Fighter, count);
        wing.mission = mission;
        let id = wing.id;
        w.air.wings.push(wing);
        assign_aircraft_models(&mut w, CountryId(SELLER), id, &[(Some(source), count)]).unwrap();
        wings.push((id, count));
    }
    assert_eq!(market_model_stock(&w, CountryId(SELLER), FIGHTER, source), Ok(3));
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(
            aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), FIGHTER, source, 4, 1),
            Err(MarketError::NothingForSale)
        );
    });
    let id = list_and_buy(&mut w, source, 3);
    dispatch(&mut w, id);
    for (wing, count) in wings {
        assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(source)), Some(count));
    }
    assert_eq!((w.pools.fighters[0], w.pools.fighters[1]), (7, 3));
    assert_service(&w);
}

#[test]
fn air_model_market_foreign_resale_retains_source_reliability_without_blueprints() {
    let (mut w, source, _, _) = fixture();
    let id = list_and_buy(&mut w, source, 5);
    let designs = w.equipment.equipment_designs[BUYER as usize].len();
    let imports = w.commerce.equipment_market.production_licensing.imports.len();
    let mios = w.production.mio.mios.len();
    dispatch(&mut w, id);
    assert!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(BUYER), source).is_none());
    assert_eq!(w.equipment.equipment_designs[BUYER as usize].len(), designs);
    assert!(aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(BUYER), source, 0, 0.0, None, true).is_err());
    w.session.human_country = Some(BUYER);
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(BUYER), FIGHTER, source, 3, 1).unwrap();
    let resale = buy_model_from_market(&mut w, CountryId(SELLER), CountryId(BUYER), FIGHTER, source, 3, 1).unwrap();
    dispatch(&mut w, resale);
    assert_eq!((stock(&w, SELLER, source), stock(&w, BUYER, source)), (8, 2));
    let rows = w.air.air_service.aircraft_service.snapshot().properties;
    for (owner, count) in [(SELLER, 8), (BUYER, 2)] {
        assert_eq!(
            rows.iter()
                .filter(|r| r.owner == owner
                    && r.wing.is_none()
                    && r.model == Some(source)
                    && r.sender == Some(BUYER)
                    && r.reliability_delta_ppm == 120_000)
                .map(|r| r.count)
                .sum::<u32>(),
            count
        );
    }
    assert_eq!((w.commerce.equipment_market.production_licensing.imports.len(), w.production.mio.mios.len()), (imports, mios));
    assert_service(&w);
}

#[test]
fn air_model_market_convoy_loss_capacity_pending_cancel_and_replay_are_once_only() {
    let (mut w, source, _, _) = fixture();
    let id = list_and_buy(&mut w, source, 6);
    let p = &mut w.commerce.equipment_market.purchase_contracts[0];
    p.remaining = 0;
    p.paid = 0;
    p.tracked_shipped = 6;
    let defaults = Cargo::default();
    let mut cargo = Cargo { market_model: source, ..defaults };
    cargo.planes[0] = 6;
    cargo.aircraft_models.0.insert(source, 6);
    ship_cargo(&mut w, SELLER, BUYER, cargo, Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1_000_000 }, 2)), id);
    let arrives = w.commerce.lend_lease.lend_lease_shipments[0].arrives;
    assert_eq!(stock(&w, SELLER, source), 4);
    assert_eq!(w.commerce.lend_lease.lend_lease_shipments[0].aircraft_models.count(source), 6);
    aoww_core::assert_world_unchanged!(w, {
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    });
    w.commerce.lend_lease.lend_lease_shipments[0].convoys = 1;
    w.pools.fighters[BUYER as usize] = i32::MAX - 2;
    synchronize_aircraft_service(&mut w).unwrap();
    w.day = arrives;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(
        (w.commerce.equipment_market.purchase_contracts[0].delivered, w.commerce.equipment_market.purchase_contracts[0].tracked_sunk),
        (2, 3)
    );
    let shore = &w.commerce.lend_lease.lend_lease_shipments[0];
    assert!(shore.market_arrived);
    assert_eq!((shore.convoys, shore.sailed, shore.aircraft_models.count(source)), (0, 0, 1));
    assert_eq!(shore.aircraft_models.1[&(source, BUYER)], 1);
    assert_service(&w);
    let mut loaded = restore(&w);
    for current in [&mut w, &mut loaded] {
        for _ in 0..3 {
            aoww_core::sim::lend_lease::tick_lend_lease(current);
        }
        assert_eq!(current.commerce.equipment_market.purchase_contracts[0].tracked_sunk, 3);
        assert!(cancel_purchase(current, id));
        aoww_core::sim::market_models::set_market_model_offer(current, CountryId(SELLER), FIGHTER, source, 1, 1).unwrap();
        let later = buy_model_from_market(current, CountryId(BUYER), CountryId(SELLER), FIGHTER, source, 1, 1).unwrap();
        assert!(later > id);
        assert_eq!(draw_cargo_aircraft(current, CountryId(BUYER), 0, 1, &Default::default()).0, 1);
        aoww_core::sim::lend_lease::tick_lend_lease(current);
        assert!(current.commerce.lend_lease.lend_lease_shipments.is_empty());
        assert_eq!(stock(current, BUYER, source), 3);
        assert_eq!(current.commerce.equipment_market.purchase_contracts[0].delivered, 0);
        assert_service(current);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn air_model_market_cancel_restores_only_real_unsent_reserve_and_invalid_offers_are_atomic() {
    let (mut w, source, target, cas) = fixture();
    let id = list_and_buy(&mut w, source, 7);
    change_named_aircraft_stock(&mut w, CountryId(SELLER), source, EquipmentType::Fighter, -5).unwrap();
    assert!(cancel_purchase(&mut w, id));
    assert_eq!(w.commerce.equipment_market.equipment_offers[0].amount, 5);
    for (kind, model, amount, price) in
        [(FIGHTER, source, 6, 1), (FIGHTER, u32::MAX, 1, 1), (FIGHTER, cas, 1, 1), (FIGHTER, target, 1, 1), (FIGHTER, source, 1, 3)]
    {
        aoww_core::testkit::assert_world_unchanged!(
            w,
            assert!(aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), kind, model, amount, price).is_err())
        );
    }
}

#[test]
fn air_model_market_air_payload_rejects_land_mixing_wrong_identity_and_bad_accounting() {
    let (mut w, source, target, _) = fixture();
    let mut shipment = LendLeaseShipment {
        sender: SELLER,
        receiver: BUYER,
        contract: 9,
        market_model: source,
        market_tracking: true,
        ..Default::default()
    };
    shipment.planes[0] = 1;
    shipment.aircraft_models.0.insert(source, 1);
    assert!(aoww_core::sim::market_models::exact_market_shipment_valid(&w, &shipment));
    for bad in 0..6 {
        let mut wrong = shipment.clone();
        match bad {
            0 => wrong.planes[0] = 2,
            1 => {
                wrong.aircraft_models.0.insert(target, 1);
            }
            2 => {
                wrong.models.0.insert(source, 1);
                wrong.land[0] = 1;
            }
            3 => wrong.planes[1] = 1,
            4 => wrong.market_tracking = false,
            _ => {
                wrong.aircraft_models.1.insert((source, u16::MAX), 1);
            }
        }
        assert!(!aoww_core::sim::market_models::exact_market_shipment_valid(&w, &wrong), "bad payload {bad}");
    }
    w.commerce.equipment_market.purchase_contracts.push(PurchaseContract {
        id: 9,
        seller: SELLER,
        buyer: BUYER,
        kind: FIGHTER,
        model: source,
        unit_price: 1,
        tracked_shipped: 1,
        ..Default::default()
    });
    w.commerce.lend_lease.lend_lease_shipments.push(shipment);
    assert!(aoww_core::sim::market_models::exact_market_state_valid(&w));
    w.commerce.equipment_market.purchase_contracts[0].tracked_shipped = 0;
    assert!(!aoww_core::sim::market_models::exact_market_state_valid(&w), "AIR in flight must enter actual shipped conservation");
}

#[test]
fn air_model_market_sender_extinction_keeps_physical_cargo_but_receiver_loss_or_war_discards_it() {
    for fault in 0..3 {
        let (mut w, source, _, _) = fixture();
        let id = list_and_buy(&mut w, source, 2);
        let p = &mut w.commerce.equipment_market.purchase_contracts[0];
        p.remaining = 0;
        p.tracked_shipped = 2;
        let defaults = Cargo::default();
        let mut cargo = Cargo { market_model: source, ..defaults };
        cargo.planes[0] = 2;
        cargo.aircraft_models.0.insert(source, 2);
        ship_cargo(
            &mut w,
            SELLER,
            BUYER,
            cargo,
            Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1_000_000 }, 1)),
            id,
        );
        w.day = w.commerce.lend_lease.lend_lease_shipments[0].arrives;
        match fault {
            0 => w.alive[SELLER as usize] = false,
            1 => w.alive[BUYER as usize] = false,
            _ => w.wars.declare(SELLER, BUYER),
        }
        tick_market(&mut w);
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
        assert!(w.commerce.equipment_market.purchase_contracts.is_empty());
        assert!(w.commerce.lend_lease.lend_lease_shipments.is_empty());
        assert_eq!(stock(&w, BUYER, source), if fault == 0 { 2 } else { 0 });
        assert_eq!(stock(&w, SELLER, source), 8);
    }
}

#[test]
fn air_model_market_transport_absent_weight_uses_a_base_point_and_air_cargo_saves() {
    let (mut w, model) = transport("");
    let kind = EquipmentType::Transport as u8;
    assert_eq!(w.st.equipment.checked_equipment_lend_lease_cost("transport_plane_equipment_1"), Ok(None));
    let points = aoww_core::sim::market_models::aircraft::market_model_transport_points(&w, EquipmentType::Transport, model).unwrap();
    assert!(points > 0.0);
    assert_eq!(points, w.st.defines.convoys_per_lend_lease_point as f64);
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), kind, model, 3, 1).unwrap();
    let id = buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), kind, model, 3, 1).unwrap();
    let p = &mut w.commerce.equipment_market.purchase_contracts[0];
    p.remaining = 0;
    p.tracked_shipped = 3;
    let defaults = Cargo::default();
    let mut cargo = Cargo { market_model: model, ..defaults };
    cargo.planes[3] = 3;
    cargo.aircraft_models.0.insert(model, 3);
    ship_cargo(&mut w, SELLER, BUYER, cargo, Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1_000_000 }, 1)), id);
    assert!(lend_lease_state_valid(&w));
    assert_eq!(w.commerce.lend_lease.lend_lease_shipments[0].planes, [0, 0, 0, 3, 0]);
    let mut loaded = restore(&w);
    for state in [&mut w, &mut loaded] {
        state.day = state.commerce.lend_lease.lend_lease_shipments[0].arrives;
        aoww_core::sim::lend_lease::tick_lend_lease(state);
        assert_eq!(state.pools.transports[BUYER as usize], 3);
        assert_eq!(stock(state, BUYER, model), 3);
        assert_service(state);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn air_model_market_transport_explicit_weight_wins_and_malformed_sources_never_default() {
    let (w, model) = transport("lend_lease_cost=200");
    assert_eq!(
        aoww_core::sim::market_models::aircraft::market_model_transport_points(&w, EquipmentType::Transport, model),
        Ok(200.0 * w.st.defines.convoys_per_lend_lease_point as f64)
    );
    for declaration in ["lend_lease_cost=-1", "lend_lease_cost=nan", "lend_lease_cost=broken"] {
        // Snapshot a valid world before injecting a malformed external source.
        // Such a catalog cannot reproduce the frozen plan for save validation;
        // restore only that source after proving the command did not replace
        // static data, then compare the complete dynamic save state.
        let (mut bad, model) = transport("");
        let before = aoww_core::testkit::world_bytes(&bad);
        let valid_static = Arc::clone(&bad.st);
        Arc::make_mut(&mut bad.st).equipment = Arc::new(transport_equipment(declaration));
        let malformed_static = Arc::clone(&bad.st);
        assert!(bad.st.equipment.checked_equipment_lend_lease_cost("transport_plane_equipment_1").is_err());
        assert_eq!(
            aoww_core::sim::market_models::set_market_model_offer(&mut bad, CountryId(SELLER), EquipmentType::Transport as u8, model, 1, 1),
            Err(MarketError::Invalid)
        );
        assert!(Arc::ptr_eq(&bad.st, &malformed_static), "rejected market command must preserve static data");
        bad.st = valid_static;
        assert_eq!(aoww_core::testkit::world_bytes(&bad), before);
    }
    let cyclic = equipment("equipments={ loop_a={parent=loop_b lend_lease_cost=1} loop_b={parent=loop_a} }");
    assert!(cyclic.checked_equipment_lend_lease_cost("loop_a").is_err());
    assert!(cyclic.checked_equipment_lend_lease_cost("absent_model").is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed aircraft definitions and Atlantic sea routes")]
fn air_model_market_native_atlantic_fighter_and_default_transport_need_convoys_and_keep_identity() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let seller = data.tag("ENG").unwrap();
    let buyer = data.tag("USA").unwrap();
    w.session.human_country = Some(seller);
    let fighter = w.equipment.equipment_designs[seller as usize]
        .iter()
        .find(|d| {
            d.kind == Some(EquipmentType::Fighter) && aoww_core::sim::market_models::market_model_unit_price(&w, FIGHTER, d.id, 1).is_ok()
        })
        .expect("actual native fighter identity is required")
        .id;
    let plan = w.st.equipment.resolve_design("transport_plane_equipment_1", None, &Default::default(), &Default::default()).unwrap();
    assert!(plan.complete);
    let transport = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    w.equipment.equipment_designs[seller as usize].push(equipment_designs::EquipmentDesign {
        id: transport,
        version: transport,
        name: "Native market freighter".into(),
        kind: Some(EquipmentType::Transport),
        ready: true,
        allow_without_tech: true,
        plan,
        ..Default::default()
    });
    assert_eq!(w.st.equipment.checked_equipment_lend_lease_cost("transport_plane_equipment_1"), Ok(None));
    for (kind, model) in [(EquipmentType::Fighter, fighter), (EquipmentType::Transport, transport)] {
        change_named_aircraft_stock(&mut w, CountryId(seller), model, kind, 2).unwrap();
        let before = stock(&w, buyer, model);
        let designs = w.equipment.equipment_designs[buyer as usize].len();
        let imports = w.commerce.equipment_market.production_licensing.imports.len();
        aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(seller), kind as u8, model, 2, 1).unwrap();
        let id = buy_model_from_market(&mut w, CountryId(buyer), CountryId(seller), kind as u8, model, 2, 1).unwrap();
        w.pools.convoys[buyer as usize] = 0;
        dispatch(&mut w, id);
        assert!(w.commerce.lend_lease.lend_lease_shipments.iter().all(|s| s.contract != id));
        assert_eq!(w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == id).unwrap().remaining, 2);
        w.pools.convoys[buyer as usize] = 500;
        dispatch(&mut w, id);
        let shipment = w
            .commerce
            .lend_lease
            .lend_lease_shipments
            .iter()
            .find(|s| s.contract == id)
            .expect("physical AIR cargo must sail the real Atlantic route");
        assert_eq!(shipment.market_model, model);
        assert_eq!(shipment.aircraft_models.count(model), 2);
        assert!(shipment.models.0.is_empty());
        assert!(shipment.convoys > 0);
        assert!(shipment.route.provinces.iter().any(|&p| w.st.map.defs[p as usize].kind == aoww_core::map::ProvKind::Sea));
        let arrival = shipment.arrives;
        let mut loaded = restore(&w);
        for state in [&mut w, &mut loaded] {
            assert!(cancel_purchase(state, id));
            state.day = arrival;
            aoww_core::sim::lend_lease::tick_lend_lease(state);
            assert_eq!(stock(state, buyer, model), before + 2);
            assert_eq!(
                (
                    state.equipment.equipment_designs[buyer as usize].len(),
                    state.commerce.equipment_market.production_licensing.imports.len()
                ),
                (designs, imports)
            );
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    }
}
