//! Deferred v160 witnesses: real missile identity, physical cargo and donor conservation.
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::lend_lease::lend_lease_state_valid;
use aoww_core::sim::lend_lease::note_lend_lease_model_production;
use aoww_core::sim::lend_lease::ship_cargo;
use aoww_core::sim::lend_lease::{Cargo, LendLeaseLine};
use aoww_core::sim::lend_lease_missiles::MissileOriginLot;
use aoww_core::sim::lend_lease_missiles::missile_lend_lease_convoy_points;
use aoww_core::sim::market::check_purchase;
use aoww_core::sim::market::set_market_offer;
use aoww_core::sim::{EquipmentType, FULL, KINDS, ProductionLine, WarMode};
use aoww_core::testkit::steps::change_named_missile_stock;
use aoww_core::testkit::steps::reset_missiles_of;
use aoww_core::testkit::steps::sea_trade_route;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

const NATIVE: &str = r#"equipments={
 guided_missile_equipment={is_archetype=yes is_buildable=yes type=missile build_cost_ic=36 lend_lease_cost=1.5 can_license=no allow_mission_type={strategic_bomber} can_be_produced={always=yes}}
 guided_missile_equipment_1={archetype=guided_missile_equipment one_use_only=yes air_range=4000 maximum_speed=640 air_bombing=450}
 ballistic_missile_equipment={is_archetype=yes is_buildable=yes type=ballistic_missile build_cost_ic=50 lend_lease_cost=1.5 can_license=no allow_mission_type={barrage_mission} can_be_produced={always=yes}}
 ballistic_missile_equipment_1={archetype=ballistic_missile_equipment one_use_only=yes air_range=4000 maximum_speed=5760 air_bombing=550}
 nuclear_missile_equipment={is_archetype=yes is_buildable=yes type=nuclear_missile build_cost_ic=800 lend_lease_cost=1.5 can_license=no allow_mission_type={drop_nuke} can_be_produced={always=yes}}
 nuclear_missile_equipment_1={archetype=nuclear_missile_equipment one_use_only=yes air_range=4000 maximum_speed=6500 air_bombing=500}
}"#;
static SERIAL: AtomicU32 = AtomicU32::new(1);
fn equipment(text: &str) -> aoww_core::equipment::EquipmentData {
    let p = std::path::Path::new("target/validation/v160-tests/tmp").join(format!(
        "missile-ll-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("equipment.txt"), text).unwrap();
    let d = aoww_core::equipment::load(&p).unwrap();
    std::fs::remove_file(p.join("equipment.txt")).unwrap();
    std::fs::remove_dir(p).unwrap();
    d
}
fn fixture() -> (World, [u32; 3], u32) {
    let mut data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "POL"], 2, 2);
    let map = Arc::new(aoww_core::testkit::grid_map(24, 7, 1));
    for state in &mut data.states {
        if let Some(&port) = state.provinces.iter().find(|&&p| map.defs[p as usize].coastal) {
            state.naval_bases.push((port, 1));
        }
    }
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.divisions.clear();
    w.buildings.state_mil.fill(20);
    w.equipment.stockpiles.fill([0; KINDS]);
    w.strategic.missile_stock.iter_mut().for_each(BTreeMap::clear);
    w.pools.convoys.fill(100);
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(equipment(NATIVE));
    Arc::make_mut(&mut st.buildings).defs.insert(
        "rocket_site".into(),
        aoww_core::buildings::BuildingDef {
            name: "rocket_site".into(),
            is_rocket_site: true,
            rocket_launch_capacity: 1,
            state_max: 3,
            ..Default::default()
        },
    );
    Arc::make_mut(&mut st.tech).techs.push(aoww_core::tech::Technology {
        id: "missile_ll_fixture".into(),
        enables: vec!["guided_missile_equipment_1".into(), "ballistic_missile_equipment_1".into(), "nuclear_missile_equipment_1".into()],
        ..Default::default()
    });
    for r in &mut w.research.researched {
        r.resize(w.st.tech.techs.len(), true);
        r.fill(true);
    }
    for c in 0..3 {
        w.wars.declare(c, 3);
    }
    w.strategic.nuclear_stock[0] = [2, 1];
    w.strategic.nuclear_stock[1] = [0, 0];
    w.strategic.nuclear_stock[2] = [0, 0];
    let models = ["guided_missile_equipment_1", "ballistic_missile_equipment_1", "nuclear_missile_equipment_1"].map(|equipment| {
        let mut d = EquipmentDesign { name: format!("actual {equipment}"), ..Default::default() };
        d.plan.equipment = equipment.into();
        let id = grant_equipment_design(&mut w, CountryId(0), d, &Default::default(), &Default::default(), 0).unwrap();
        change_named_missile_stock(&mut w, CountryId(0), id, 100).unwrap();
        id
    });
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.buildings.state_rocket_sites[state] = 1;
    let launcher = aoww_core::sim::missiles::create_missile_launcher(&mut w, CountryId(1), Some(state as u32), None, 0).unwrap();
    (w, models, launcher)
}
fn line(w: &World, model: u32, n: u32) -> LendLeaseLine {
    LendLeaseLine {
        kind: aoww_core::sim::equipment_inventory::equipment_design_any(w, model).unwrap().kind.unwrap() as u8,
        model,
        amount: n,
        ..Default::default()
    }
}
fn send(w: &mut World, s: u16, r: u16, model: u32, n: u32) {
    aoww_core::sim::lend_lease::start_lend_lease(w, CountryId(s), CountryId(r), &[line(w, model, n)]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(w);
}
#[test]
fn v160_missile_ll_native_identity_land_arrival_and_warheads_are_independent() {
    let (mut w, models, _) = fixture();
    let before = (
        w.equipment.stockpiles.clone(),
        w.pools.fighters.clone(),
        w.pools.cas.clone(),
        w.pools.bombers.clone(),
        w.strategic.nuclear_stock.clone(),
    );
    for id in models {
        send(&mut w, 0, 1, id, 7);
        assert_eq!(
            (
                aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), id),
                aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), id)
            ),
            (93, 7)
        );
        assert_eq!(
            w.strategic.missile_lend_lease_origins.iter().find(|p| p.owner == 1 && p.model == id).unwrap().lots,
            vec![MissileOriginLot { chain: vec![0, 1], count: 7 }]
        );
    }
    assert_eq!(
        (
            w.equipment.stockpiles.clone(),
            w.pools.fighters.clone(),
            w.pools.cas.clone(),
            w.pools.bombers.clone(),
            w.strategic.nuclear_stock.clone()
        ),
        before
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), models[0]), 7, "once cannot duplicate on a repeated tick");
    assert!(lend_lease_state_valid(&w));
}
#[test]
fn v160_missile_ll_native_from_binds_receiver_even_inside_state_script() {
    let (mut w, m, _) = fixture();
    Arc::make_mut(&mut w.st).equipment =
        Arc::new(equipment(&NATIVE.replace("can_license=no", "can_be_lend_leased={tag=GER FROM={tag=FRA}}")));
    w.event_queue.script_from_state = 0;
    assert!(aoww_core::sim::lend_lease_missiles::missile_lend_lease_model_allowed(&w, CountryId(0), CountryId(1), m[0]));
    assert!(!aoww_core::sim::lend_lease_missiles::missile_lend_lease_model_allowed(&w, CountryId(0), CountryId(2), m[0]));
    assert!(!aoww_core::sim::lend_lease_missiles::missile_lend_lease_model_allowed(&w, CountryId(1), CountryId(0), m[0]));
    assert_eq!(w.event_queue.script_from_state, 0, "query does not mutate the caller's scope");
}
#[test]
fn v160_missile_ll_actual_model_production_fraction_carries_whole_item_debt() {
    let (mut w, m, _) = fixture();
    change_named_missile_stock(&mut w, CountryId(0), m[0], -100).unwrap();
    change_named_missile_stock(&mut w, CountryId(0), m[1], -100).unwrap();
    let mut l = line(&w, m[0], 250);
    l.monthly = true;
    l.daily = true;
    l.percent = true;
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l]).unwrap();
    for day in 0..4 {
        w.day += 1;
        change_named_missile_stock(&mut w, CountryId(0), m[0], 1).unwrap();
        change_named_missile_stock(&mut w, CountryId(0), m[1], 1).unwrap();
        note_lend_lease_model_production(
            &mut w,
            &[(0, EquipmentType::GuidedMissile as u8, m[0], 1), (0, EquipmentType::BallisticMissile as u8, m[1], 1)],
        );
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
        assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), u32::from(day == 3));
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    }
    assert_eq!(
        (
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), m[0]),
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), m[1])
        ),
        (3, 4)
    );
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines[0].remainder, 0);
}
#[test]
fn v160_missile_ll_shared_model_pending_budget_cannot_take_another_model() {
    let (mut w, m, _) = fixture();
    change_named_missile_stock(&mut w, CountryId(0), m[0], -97).unwrap();
    let mut recurring = line(&w, m[0], 3);
    recurring.monthly = true;
    let l0 = line(&w, m[0], 4);
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l0, recurring]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), 3);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), m[1]), 100);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines.iter().map(|l| l.pending).sum::<u64>(), 4);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines.iter().map(|l| l.pending).sum::<u64>(), 4, "debt does not reaccrue on retry");
    change_named_missile_stock(&mut w, CountryId(0), m[0], 4).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), 7);
}
#[test]
fn v160_missile_ll_native_convoy_weight_and_blocked_route_preserve_debt() {
    let (mut w, m, _) = fixture();
    assert!((missile_lend_lease_convoy_points(&w, m[0], 100).unwrap() - 1.5).abs() < 1e-6);
    // Isolate dispatch from the existing cached land-route search.
    w.commerce.trade.routes.insert(
        (0, 1),
        aoww_economy::trade::CachedLandRoute { checked_day: w.day, capitals: [w.capital[0], w.capital[1]], connected: false },
    );
    w.strategic.nuclear_building_damage.clear();
    w.pools.convoys[0] = 0;
    assert!(sea_trade_route(&w, CountryId(1), CountryId(0)).is_some(), "fixture has real coastal port levels and an open convoy route");
    let l0 = line(&w, m[0], 100);
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l0]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), m[0]), 100);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines[0].pending, 100);
    w.pools.convoys[0] = 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_lease_shipments.len(), 1);
    let s = &w.commerce.lend_lease.lend_lease_shipments[0];
    assert_eq!((s.convoys, s.sailed, s.missile_models.0[&m[0]]), (1, 1, 50));
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines[0].pending, 50);
}
#[test]
fn v160_missile_ll_domestic_and_donated_selection_is_conserved() {
    let (mut w, m, _) = fixture();
    send(&mut w, 0, 1, m[0], 5);
    change_named_missile_stock(&mut w, CountryId(1), m[0], 2).unwrap();
    change_named_missile_stock(&mut w, CountryId(1), m[0], -3).unwrap();
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), 4);
    assert_eq!(w.strategic.missile_lend_lease_origins[0].lots[0].count, 4);
    send(&mut w, 1, 2, m[0], 4);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), 0);
    assert!(w.strategic.missile_lend_lease_origins.iter().all(|p| p.owner != 1));
    assert_eq!(w.strategic.missile_lend_lease_origins[0].lots[0].chain, vec![0, 1, 2]);
}
#[test]
fn v160_missile_ll_receiving_stock_cap_reduces_origin_count_to_actual_acceptance() {
    let (mut w, m, _) = fixture();
    change_named_missile_stock(&mut w, CountryId(1), m[0], u32::MAX as i64 - 1).unwrap();
    send(&mut w, 0, 1, m[0], 5);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), m[0]), 95);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), u32::MAX);
    assert_eq!(w.strategic.missile_lend_lease_origins[0].lots[0].count, 1);
    assert!(lend_lease_state_valid(&w));
}
#[test]
fn v160_missile_ll_dynamic_ancestor_pruning_keeps_cargo_and_current_transfer() {
    let (mut w, m, _) = fixture();
    send(&mut w, 0, 1, m[0], 5);
    let mut cargo = Cargo::default();
    cargo.missile_models.0.insert(m[0], 3);
    ship_cargo(&mut w, 1, 2, cargo, Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1000 }, 1)), 0);
    reset_missiles_of(&mut w, CountryId(0));
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]), 2);
    assert_eq!(w.commerce.lend_lease.lend_lease_shipments[0].missile_models.0[&m[0]], 3);
    assert_eq!(
        w.commerce.lend_lease.lend_lease_shipments[0].missile_origins[0].lots,
        vec![MissileOriginLot { chain: vec![1, 2], count: 3 }]
    );
    assert!(lend_lease_state_valid(&w));
}
#[test]
fn v160_missile_ll_gui_add_preserves_other_lines_and_accrued_once_debt() {
    let (mut w, m, _) = fixture();
    change_named_missile_stock(&mut w, CountryId(0), m[0], -100).unwrap();
    let l0 = line(&w, m[0], 2);
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l0]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    aoww_core::sim::lend_lease::add_missile_lend_lease_line(&mut w, CountryId(0), CountryId(1), m[0], 1, false, false, false).unwrap();
    aoww_core::sim::lend_lease::add_missile_lend_lease_line(&mut w, CountryId(0), CountryId(1), m[1], 100, true, true, true).unwrap();
    let contract = aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(0), aoww_types::CountryId(1)).unwrap();
    assert_eq!(contract.lines.len(), 2);
    let once = contract.lines.iter().find(|l| l.model == m[0]).unwrap();
    assert_eq!((once.amount, once.pending, once.once_accrued), (3, 3, true));
}
#[test]
fn v160_missile_ll_actual_named_production_records_only_that_models_share() {
    let (mut w, m, _) = fixture();
    let fighters = w.pools.fighters[1];
    w.strategic.missile_stock.iter_mut().for_each(BTreeMap::clear);
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage[0].fill(0.0);
    for (id, model) in [(1, m[0]), (2, m[1])] {
        let design = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap();
        let kind = design.kind.unwrap();
        let cost = design.effective_ic_cost();
        w.production.production_lines[0].push(ProductionLine {
            id,
            design_id: model,
            equipment_type: kind,
            factories: 1,
            efficiency: 1000,
            progress: cost - 1,
            remaining: Some(1),
            ..Default::default()
        });
    }
    let mut l = line(&w, m[0], 1000);
    l.monthly = true;
    l.daily = true;
    l.percent = true;
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l]).unwrap();
    aoww_core::testkit::steps::production(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].daily_produced_models, vec![(m[0], 1)]);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(
        (
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), m[0]),
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), m[1])
        ),
        (1, 1)
    );
    assert_eq!(w.pools.fighters[1], fighters, "missile production does not fill aircraft reserves");
}
#[test]
fn v160_missile_ll_market_cannot_enter_legacy_aircraft_or_land_cargo() {
    let (mut w, m, _) = fixture();
    for model in m {
        let kind = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().kind.unwrap() as u8;
        assert!(!set_market_offer(&mut w, CountryId(0), kind, 1, 1));
        assert_eq!(check_purchase(&w, CountryId(1), CountryId(0), kind, 1, 1), Err(aoww_core::sim::MarketError::Invalid));
    }
    assert!(w.commerce.equipment_market.equipment_offers.is_empty());
    assert!(w.commerce.equipment_market.purchase_contracts.is_empty());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; deferred final verification")]
fn v160_missile_ll_real_native_models_costs_and_absent_permission_are_read() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    for archetype in ["guided_missile_equipment", "ballistic_missile_equipment", "nuclear_missile_equipment"] {
        assert_eq!(w.st.equipment.equipment_lend_lease_cost(archetype), Some(1.5));
        assert!(w.st.equipment.equipment_lend_lease_condition(archetype).unwrap().is_none());
        assert!(!w.st.license_catalog.can_license(&format!("{archetype}_1")));
    }
}
#[test]
fn missiles_trade_on_the_market_by_model_and_land_with_their_provenance() {
    use aoww_core::sim::market_models::{buy_pool_from_market, market_pool_stock, set_market_pool_offer};
    let (mut w, m, _) = fixture();
    w.buildings.state_civ.fill(20);
    let model = m[0];
    let kind = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().kind.unwrap() as u8;
    assert_eq!(market_pool_stock(&w, CountryId(0), kind, model, false), Ok(100));
    assert_eq!(set_market_pool_offer(&mut w, CountryId(0), kind, model, 12, 1, true), Err(aoww_core::sim::MarketError::Invalid));
    assert_eq!(set_market_pool_offer(&mut w, CountryId(0), kind, model, 101, 1, false), Err(aoww_core::sim::MarketError::NothingForSale));
    set_market_pool_offer(&mut w, CountryId(0), kind, model, 12, 1, false).unwrap();
    buy_pool_from_market(&mut w, CountryId(1), CountryId(0), kind, model, 12, 1, false).unwrap();
    for _ in 0..400 {
        if w.commerce.equipment_market.purchase_contracts.is_empty() && w.commerce.lend_lease.lend_lease_shipments.is_empty() {
            break;
        }
        if let Some(p) = w.commerce.equipment_market.purchase_contracts.first() {
            w.day = w.day.max(p.next_delivery);
        }
        aoww_core::sim::market::tick_market(&mut w);
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
        assert!(aoww_core::sim::market_models::exact_market_state_valid(&w), "day {}", w.day);
        w.day += 1;
    }
    assert!(w.commerce.equipment_market.purchase_contracts.is_empty(), "the contract completes");
    assert_eq!(
        (
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model),
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(1), model)
        ),
        (88, 12)
    );
    assert!(
        w.strategic.missile_lend_lease_origins.iter().any(|p| p.owner == 1 && p.model == model),
        "the bought missiles remember who made them"
    );
    assert!(lend_lease_state_valid(&w));
}
