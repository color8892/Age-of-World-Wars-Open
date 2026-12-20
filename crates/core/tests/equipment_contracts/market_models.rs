//! Bounded exact-model market witnesses.
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_designs::equipment_designs_valid;
use aoww_core::sim::equipment_inventory::{self, BatchModel};
use aoww_core::sim::lend_lease::Cargo;
use aoww_core::sim::lend_lease::ship_cargo;
use aoww_core::sim::market::buy_from_market;
use aoww_core::sim::market::cancel_purchase;
use aoww_core::sim::market::set_market_offer;
use aoww_core::sim::market::tick_market;
use aoww_core::sim::market_models::buy_model_from_market;
use aoww_core::sim::market_models::buy_pool_from_market;
use aoww_core::sim::market_models::set_market_pool_offer;
use aoww_core::sim::{EquipmentType, KINDS, LendLeaseShipment, MarketError, WarMode, World};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

const SELLER: u16 = 0;
const BUYER: u16 = 1;
const DONOR: u16 = 2;
const KIND: u8 = EquipmentType::InfantryWeapons as u8;

use aoww_core::testkit::script;

fn fixture() -> (World, u32, u32) {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("aoww-model-market-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("equipment.txt");
    std::fs::write(&path, "equipments={ infantry_equipment={is_archetype=yes type=infantry build_cost_ic=1 lend_lease_cost=1} infantry_equipment_1={archetype=infantry_equipment build_cost_ic=1} infantry_equipment_2={archetype=infantry_equipment build_cost_ic=3.7} }").unwrap();
    let equipment = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    let data = aoww_core::testkit::grid_data(24, 6, &["AAA", "BBB", "CCC"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
    w.alive.fill(true);
    w.buildings.state_civ.fill(20);
    w.session.human_country = Some(SELLER);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.production.build_manual.fill(true);
    w.focus.manual.fill(true);
    w.equipment.stockpiles.fill([0; KINDS]);
    w.equipment.captured.fill([0; KINDS]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=Cheap type=infantry_equipment_1 allow_without_tech=yes}"),
        SELLER,
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=Costly type=infantry_equipment_2 allow_without_tech=yes}"),
        SELLER,
    );
    let cheap = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Cheap").unwrap().id;
    let costly = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Costly").unwrap().id;
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, cheap).unwrap().effective_ic_cost(), 100);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, costly).unwrap().effective_ic_cost(), 370);
    w.equipment.stockpiles[0][0] = 20;
    let lots = &mut w.equipment.named_inventory.stock[0];
    lots.0.insert(cheap, 10);
    lots.0.insert(costly, 10);
    lots.1.insert((cheap, DONOR), 10);
    lots.2.insert(
        equipment_inventory::EquipmentBatchKey { model: BatchModel::Named(cheap), origin: Some(DONOR), reliability_delta_ppm: 100_000 },
        10,
    );
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    assert!(equipment_designs_valid(&w));
    (w, cheap, costly)
}

fn fresh_roundtrip(w: &mut World) -> World {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let path =
        std::env::temp_dir().join(format!("aoww-market-public-{}-{}.aoww", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    let before = aoww_core::testkit::world_bytes(w);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(w), before, "writer must not repair the tested physical state");
    // A fresh world built independently has no offers, contracts or shipments.
    let (mut loaded, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    loaded
}

fn due(w: &mut World) {
    w.day = w.commerce.equipment_market.purchase_contracts[0].next_delivery;
    tick_market(w);
}

#[test]
fn model_market_native_cost_quote_frozen_contract_and_shared_offer_budget() {
    let (mut w, cheap, costly) = fixture();
    assert_eq!(aoww_core::sim::market_models::market_model_unit_price(&w, KIND, cheap, 0), Ok(150));
    assert_eq!(aoww_core::sim::market_models::market_model_unit_price(&w, KIND, cheap, 1), Ok(200));
    assert_eq!(aoww_core::sim::market_models::market_model_unit_price(&w, KIND, costly, 2), Ok(925));
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 10, 1).unwrap();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 10, 1).unwrap();
    assert_eq!(w.commerce.equipment_market.equipment_offers.len(), 1, "repeat replaces one key instead of reserving the same stock twice");
    let id = buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 6, 1).unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(
        aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 5, 1),
        Err(MarketError::NothingForSale)
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(
        !set_market_offer(&mut w, CountryId(SELLER), KIND, 11, 1),
        "ten cheap commitments plus eleven category units exceed twenty real units"
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == id).unwrap().unit_price, 200);
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 4, 2).unwrap();
    assert_eq!(w.commerce.equipment_market.purchase_contracts[0].unit_price, 200, "a later offer price cannot rewrite the signed quote");
    let mut loaded = fresh_roundtrip(&mut w);
    due(&mut loaded);
    due(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_eq!(w.equipment.named_inventory.stock[BUYER as usize].count(costly), 0);
}

#[test]
fn model_market_exact_stockout_keeps_payment_and_dispatches_only_restocked_identity() {
    let (mut w, cheap, costly) = fixture();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 5, 1).unwrap();
    buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 5, 3).unwrap();
    // Actual stock leaves via the existing tracked draw; costly stock remains.
    let before = w.equipment.named_inventory.stock[0].count(cheap);
    let drawn = w.equipment.named_inventory.stock[0].take_model_subset(cheap, 10, before);
    w.equipment.named_inventory.stock[0].0.remove(&cheap);
    w.equipment.stockpiles[0][0] -= 10;
    assert!(aoww_core::sim::market_models::exact_market_state_valid(&w), "stockout does not invalidate an existing contract");
    due(&mut w);
    let paid = w.commerce.equipment_market.purchase_contracts[0].paid;
    assert!(paid > 0);
    assert_eq!(w.commerce.equipment_market.purchase_contracts[0].remaining, 5);
    assert_eq!(w.equipment.named_inventory.stock[0].count(costly), 10, "never substitute an expensive model");
    w.equipment.stockpiles[0][0] += 10;
    w.equipment.named_inventory.stock[0].merge(drawn);
    w.day = w.commerce.equipment_market.purchase_contracts[0].next_delivery;
    tick_market(&mut w);
    assert_eq!(w.equipment.named_inventory.stock[BUYER as usize].count(cheap), 5);
    assert_eq!(w.equipment.named_inventory.stock[BUYER as usize].1[&(cheap, DONOR)], 5);
    assert_eq!(w.equipment.named_inventory.stock[BUYER as usize].2.values().sum::<i64>(), 5);
    assert_eq!(w.equipment.stockpiles[0][0] + w.equipment.stockpiles[1][0], 20);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
fn model_market_category_dispatch_cannot_consume_reserved_named_model() {
    let (mut w, cheap, costly) = fixture();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 10, 1).unwrap();
    assert!(set_market_offer(&mut w, CountryId(SELLER), KIND, 10, 1));
    let id = buy_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, 10, 1).unwrap();
    let p = w.commerce.equipment_market.purchase_contracts.iter_mut().find(|p| p.id == id).unwrap();
    p.paid = 10 * p.unit_price as i64;
    w.day = p.next_delivery;
    tick_market(&mut w);
    assert_eq!(w.equipment.named_inventory.stock[0].count(cheap), 10);
    assert_eq!(w.equipment.named_inventory.stock[1].count(cheap), 0);
    assert_eq!(w.equipment.named_inventory.stock[1].count(costly), 10);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
fn model_market_legacy_only_dispatch_keeps_anonymous_then_original_named_draw() {
    let (mut w, cheap, costly) = fixture();
    w.equipment.stockpiles[0][0] += 10;
    assert!(!aoww_core::sim::market_models::has_exact_market_commitments(
        &w.commerce.equipment_market,
        aoww_core::sim::CountryId(SELLER),
        KIND
    ));
    assert!(set_market_offer(&mut w, CountryId(SELLER), KIND, 15, 1));
    buy_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, 15, 1).unwrap();
    let p = &mut w.commerce.equipment_market.purchase_contracts[0];
    p.paid = 15 * p.unit_price as i64;
    w.day = p.next_delivery;
    tick_market(&mut w);
    assert_eq!(w.equipment.stockpiles[1][0], 15);
    assert_eq!(w.equipment.named_inventory.stock[1].count(cheap), 5);
    assert_eq!(w.equipment.named_inventory.stock[1].count(costly), 0);
    assert_eq!(w.equipment.named_inventory.stock[1].1[&(cheap, DONOR)], 5);
    assert_eq!(w.equipment.named_inventory.stock[0].count(cheap), 5);
    assert_eq!(w.equipment.named_inventory.stock[0].count(costly), 10);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
fn model_market_foreign_physical_resale_keeps_immutable_profile_without_import_or_mio_assignment() {
    let (mut w, cheap, _) = fixture();
    let original = aoww_core::sim::equipment_inventory::equipment_design_any(&w, cheap).unwrap().clone();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 5, 1).unwrap();
    buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 5, 3).unwrap();
    due(&mut w);
    assert_eq!(w.equipment.named_inventory.stock[1].count(cheap), 5);
    let designs = w.equipment.equipment_designs[1].len();
    let imports = w.commerce.equipment_market.production_licensing.imports.len();
    let mios = w.production.mio.mios.len();
    w.session.human_country = Some(BUYER);
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(BUYER), KIND, cheap, 3, 1).unwrap();
    assert_eq!(aoww_core::sim::market_models::market_model_unit_price(&w, KIND, cheap, 1), Ok(200));
    buy_model_from_market(&mut w, CountryId(DONOR), CountryId(BUYER), KIND, cheap, 3, 2).unwrap();
    due(&mut w);
    assert_eq!(w.equipment.named_inventory.stock[2].count(cheap), 3);
    assert_eq!(w.equipment.named_inventory.stock[2].1[&(cheap, DONOR)], 3);
    let actual = aoww_core::sim::equipment_inventory::equipment_design_any(&w, cheap).unwrap();
    assert_eq!(actual.plan, original.plan);
    assert_eq!(actual.mio_equipment_bonus, original.mio_equipment_bonus);
    assert_eq!(actual.design_team, original.design_team);
    assert_eq!(
        (
            w.equipment.equipment_designs[1].len(),
            w.commerce.equipment_market.production_licensing.imports.len(),
            w.production.mio.mios.len()
        ),
        (designs, imports, mios)
    );
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
fn model_market_inflight_pending_reload_cancel_and_half_convoy_loss_are_once_only() {
    let (mut w, cheap, _) = fixture();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 10, 1).unwrap();
    let id = buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 6, 1).unwrap();
    // Isolate the real physical shipping/arrival path from route generation.
    let p = &mut w.commerce.equipment_market.purchase_contracts[0];
    p.remaining = 0;
    p.paid = 0;
    p.tracked_shipped = 6;
    let mut cargo = Cargo::default();
    cargo.land[0] = 6;
    cargo.models.0.insert(cheap, 6);
    cargo.market_model = cheap;
    ship_cargo(&mut w, SELLER, BUYER, cargo, Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1_000_000 }, 2)), id);
    assert_eq!(w.equipment.named_inventory.stock[0].count(cheap), 4);
    assert!(!w.commerce.lend_lease.lend_lease_shipments[0].market_arrived);
    let crossing = w.commerce.lend_lease.lend_lease_shipments[0].arrives;
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "not-yet-due cargo cannot bypass travel by having warehouse space");
    w.commerce.lend_lease.lend_lease_shipments[0].convoys = 1;
    w.equipment.stockpiles[1][0] = i64::MAX - 2;
    w.day = crossing;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(
        (w.commerce.equipment_market.purchase_contracts[0].delivered, w.commerce.equipment_market.purchase_contracts[0].tracked_sunk),
        (2, 3)
    );
    assert_eq!(w.equipment.named_inventory.stock[1].count(cheap), 2);
    let pending = &w.commerce.lend_lease.lend_lease_shipments[0];
    assert!(pending.market_arrived);
    assert_eq!((pending.convoys, pending.sailed), (0, 0));
    assert_eq!(pending.models.count(cheap), 1);
    assert_eq!(pending.models.1[&(cheap, DONOR)], 1);
    assert_eq!(pending.models.2.values().sum::<i64>(), 1);
    let mut loaded = fresh_roundtrip(&mut w);
    for state in [&mut w, &mut loaded] {
        for _ in 0..3 {
            aoww_core::sim::lend_lease::tick_lend_lease(state);
        }
        assert_eq!(state.commerce.equipment_market.purchase_contracts[0].tracked_sunk, 3);
        assert_eq!(state.commerce.lend_lease.lend_lease_shipments[0].models.count(cheap), 1);
        assert!(cancel_purchase(state, id));
        assert!(state.commerce.equipment_market.purchase_contracts.is_empty());
        let other = buy_model_from_market(state, CountryId(DONOR), CountryId(SELLER), KIND, cheap, 1, 1).unwrap();
        assert!(other > id);
        state.equipment.stockpiles[1][0] -= 1;
        aoww_core::sim::lend_lease::tick_lend_lease(state);
        assert!(state.commerce.lend_lease.lend_lease_shipments.is_empty());
        assert_eq!(state.equipment.named_inventory.stock[1].count(cheap), 3);
        assert_eq!(state.equipment.named_inventory.stock[1].1[&(cheap, DONOR)], 3);
        assert_eq!(state.commerce.equipment_market.purchase_contracts[0].delivered, 0, "orphan cargo must not credit another contract");
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(state));
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
}

#[test]
fn model_market_cancel_unsent_returns_only_real_offer_and_rejects_bad_model_atomically() {
    let (mut w, cheap, costly) = fixture();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 10, 1).unwrap();
    let id = buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 7, 1).unwrap();
    assert!(cancel_purchase(&mut w, id));
    assert_eq!(w.commerce.equipment_market.equipment_offers[0].amount, 10);
    for (kind, model, amount, price) in
        [(KIND, cheap, 11, 1), (KIND, u32::MAX, 1, 1), (EquipmentType::Fighter as u8, cheap, 1, 1), (KIND, costly, 1, 3)]
    {
        aoww_core::testkit::assert_world_unchanged!(
            w,
            assert!(aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), kind, model, amount, price).is_err())
        );
    }
    w.equipment.named_inventory.stock[0].0.remove(&cheap);
    w.equipment.named_inventory.stock[0].1.clear();
    w.equipment.named_inventory.stock[0].2.clear();
    w.equipment.stockpiles[0][0] -= 10;
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 0, 1).unwrap();
    assert!(w.commerce.equipment_market.equipment_offers.is_empty());
}

#[test]
fn model_market_arrived_metadata_requires_exact_model_and_no_remaining_crossing() {
    let (w, cheap, _) = fixture();
    let mut shipment = LendLeaseShipment {
        sender: SELLER,
        receiver: BUYER,
        contract: 99,
        market_tracking: true,
        market_model: cheap,
        market_arrived: true,
        arrives: w.day,
        ..Default::default()
    };
    shipment.land[0] = 1;
    shipment.models.0.insert(cheap, 1);
    assert!(aoww_core::sim::market_models::exact_market_shipment_valid(&w, &shipment));
    for bad in 0..5 {
        let mut invalid = shipment.clone();
        match bad {
            0 => invalid.market_model = 0,
            1 => invalid.sailed = 1,
            2 => invalid.convoys = 1,
            3 => invalid.route.provinces.push(0),
            _ => invalid.arrives = w.day + 1,
        }
        assert!(!aoww_core::sim::market_models::exact_market_shipment_valid(&w, &invalid));
    }
}

fn settle(w: &mut World) {
    for _ in 0..20 {
        if w.commerce.equipment_market.purchase_contracts.iter().all(|p| p.remaining == 0) {
            break;
        }
        due(w);
    }
}

#[test]
fn model_market_captured_stock_sells_at_half_price_and_stays_captured() {
    let (mut w, cheap, _) = fixture();
    w.equipment.captured[0][0] = 6;
    w.equipment.named_inventory.captured[0].0.insert(cheap, 6);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    assert_eq!(
        aoww_core::sim::market_models::market_pool_unit_price(&w, KIND, cheap, 1, true),
        Ok(100),
        "captured stock quotes half the normal 200"
    );
    assert_eq!(set_market_pool_offer(&mut w, CountryId(SELLER), KIND, cheap, 7, 1, true), Err(MarketError::NothingForSale));
    assert_eq!(
        set_market_pool_offer(&mut w, CountryId(SELLER), KIND, 0, 6, 1, true),
        Err(MarketError::NothingForSale),
        "every captured piece here has a model, so none sells as anonymous"
    );
    set_market_pool_offer(&mut w, CountryId(SELLER), KIND, cheap, 6, 1, true).unwrap();
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), KIND, cheap, 10, 1).unwrap();
    assert_eq!(w.commerce.equipment_market.equipment_offers.len(), 2, "own and captured stock are separate offers");
    assert_eq!(
        aoww_core::sim::market_models::check_pool_purchase(&w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 7, 3, true),
        Err(MarketError::NothingForSale)
    );
    let id = buy_pool_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, cheap, 6, 3, true).unwrap();
    assert_eq!(w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == id).unwrap().unit_price, 100);
    let mut loaded = fresh_roundtrip(&mut w);
    settle(&mut loaded);
    settle(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_eq!(
        (w.equipment.captured[1][0], w.equipment.named_inventory.captured[1].count(cheap)),
        (6, 6),
        "the buyer keeps it as captured stock"
    );
    assert_eq!(w.equipment.stockpiles[1][0], 0);
    assert_eq!(w.equipment.captured[0][0], 0);
    assert_eq!(w.equipment.stockpiles[0][0], 20, "the seller's own stock is untouched");
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    assert!(aoww_core::sim::market_models::exact_market_state_valid(&w));
}

#[test]
fn model_market_anonymous_captured_stock_sells_by_category_and_stays_anonymous() {
    let (mut w, cheap, _) = fixture();
    w.equipment.captured[0][0] = 10;
    w.equipment.named_inventory.captured[0].0.insert(cheap, 4);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    let normal = aoww_core::sim::market_models::market_pool_unit_price(&w, KIND, 0, 1, false).unwrap();
    let captured = aoww_core::sim::market_models::market_pool_unit_price(&w, KIND, 0, 1, true).unwrap();
    assert_eq!(captured, (normal as f64 * aoww_core::sim::market::MARKET_CAPTURED_PRICE_FACTOR).round() as u32);
    assert_eq!(aoww_core::sim::market_models::market_pool_stock(&w, CountryId(SELLER), KIND, 0, true), Ok(6));
    assert_eq!(set_market_pool_offer(&mut w, CountryId(SELLER), KIND, 0, 7, 1, true), Err(MarketError::NothingForSale));
    set_market_pool_offer(&mut w, CountryId(SELLER), KIND, 0, 6, 1, true).unwrap();
    set_market_pool_offer(&mut w, CountryId(SELLER), KIND, cheap, 4, 1, true).unwrap();
    assert!(set_market_offer(&mut w, CountryId(SELLER), KIND, 5, 1));
    assert_eq!(w.commerce.equipment_market.equipment_offers.len(), 3, "own, named captured and anonymous captured are separate offers");
    assert_eq!(
        aoww_core::sim::market::check_purchase(&w, CountryId(BUYER), CountryId(SELLER), KIND, 6, 1),
        Err(MarketError::NothingForSale),
        "the category offer of own stock is not the captured one"
    );
    let id = buy_pool_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, 0, 6, 3, true).unwrap();
    assert_eq!(w.commerce.equipment_market.purchase_contracts.iter().find(|p| p.id == id).unwrap().unit_price, captured);
    let mut loaded = fresh_roundtrip(&mut w);
    settle(&mut loaded);
    settle(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_eq!(w.equipment.captured[1][0], 6, "the buyer keeps it as captured stock");
    assert!(w.equipment.named_inventory.captured[1].0.is_empty(), "no model is made up for it");
    assert_eq!((w.equipment.captured[0][0], w.equipment.named_inventory.captured[0].count(cheap)), (4, 4), "named captured pieces stay");
    assert_eq!(w.equipment.stockpiles[1][0], 0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    assert!(aoww_core::sim::market_models::exact_market_state_valid(&w));
    // A cancelled contract puts what is left back on the anonymous captured offer.
    set_market_pool_offer(&mut w, CountryId(SELLER), KIND, cheap, 0, 1, true).unwrap();
    w.equipment.named_inventory.captured[0].0.clear();
    set_market_pool_offer(&mut w, CountryId(SELLER), KIND, 0, 4, 1, true).unwrap();
    let id = buy_pool_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), KIND, 0, 3, 1, true).unwrap();
    assert!(aoww_core::sim::market::cancel_purchase(&mut w, id));
    assert_eq!(w.commerce.equipment_market.equipment_offers.iter().find(|o| o.key() == (SELLER, KIND, 0, true)).unwrap().amount, 4);
}

#[test]
fn model_market_trains_trade_by_model_and_keep_their_lots() {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("aoww-train-market-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("equipment.txt");
    std::fs::write(&path, "equipments={ train_equipment={is_archetype=yes type=train build_cost_ic=10 lend_lease_cost=1} train_equipment_1={archetype=train_equipment build_cost_ic=10} }").unwrap();
    let equipment = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    let data = aoww_core::testkit::grid_data(24, 6, &["AAA", "BBB", "CCC"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
    w.alive.fill(true);
    w.buildings.state_civ.fill(20);
    w.session.human_country = Some(SELLER);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.production.build_manual.fill(true);
    w.focus.manual.fill(true);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=Loco type=train_equipment_1 allow_without_tech=yes}"),
        SELLER,
    );
    let loco = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Loco").expect("train variant").id;
    w.equipment.train_stockpiles.fill(0);
    w.logistics.train_inventory.iter_mut().for_each(|l| *l = Default::default());
    aoww_core::testkit::equipment::add_train_stock(&mut w, CountryId(SELLER), None, 3).unwrap();
    aoww_core::testkit::equipment::add_train_stock(&mut w, CountryId(SELLER), Some(loco), 4).unwrap();
    let train = EquipmentType::Train as u8;
    assert_eq!(aoww_core::sim::market_models::market_pool_stock(&w, CountryId(SELLER), train, loco, false), Ok(4));
    assert!(!set_market_offer(&mut w, CountryId(SELLER), train, 1, 1), "trains are never traded by bare count");
    assert_eq!(
        aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), train, loco, 5, 1),
        Err(MarketError::NothingForSale)
    );
    aoww_core::sim::market_models::set_market_model_offer(&mut w, CountryId(SELLER), train, loco, 4, 1).unwrap();
    assert_eq!(
        aoww_core::sim::market_models::market_model_unit_price(&w, train, loco, 1),
        Ok((aoww_core::sim::equipment_inventory::equipment_design_any(&w, loco).unwrap().effective_ic_cost() as f64
            * w.st.defines.market_ic_to_cic as f64)
            .round() as u32)
    );
    buy_model_from_market(&mut w, CountryId(BUYER), CountryId(SELLER), train, loco, 4, 5).unwrap();
    let path = aoww_core::testkit::TempSave::new("train-market");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    settle(&mut loaded);
    settle(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_eq!((w.equipment.train_stockpiles[1], w.logistics.train_inventory[1].count(loco)), (4, 4));
    assert_eq!((w.equipment.train_stockpiles[0], w.logistics.train_inventory[0].count(loco)), (3, 0), "anonymous trains stay home");
    assert!(aoww_core::testkit::equipment::train_inventory_valid(&w));
    assert!(aoww_core::sim::market_models::exact_market_state_valid(&w));
}
