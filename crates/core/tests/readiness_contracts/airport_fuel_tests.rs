//! Deferred v158 actual-base, fractional-transfer, loss, projection and save fixtures.
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::carrier_recovery;
use aoww_core::testkit::scenarios::air_fuel_available_micro;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::consume_air_fuel_micro;
use aoww_core::testkit::scenarios::prepare_airport_fuel_buffers;
use aoww_core::testkit::scenarios::reconcile_airport_fuel_buffers;
use aoww_core::testkit::scenarios::state_airport_fuel;
use aoww_core::testkit::steps::new_wing;
use aoww_logistics::fuel::AirportFuelBuffer;
use aoww_logistics::fuel::debit_national;
use aoww_logistics::fuel::national_available;
use std::sync::Arc;

fn fixture() -> (World, AirWing) {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.air.wings.clear();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.transports.fill(0);
    w.air.air_service.aircraft_service = Default::default();
    w.logistics.airport_fuel_buffers.clear();
    w.air.fuel_carry.fill(0);
    w.pools.fuel.fill(10000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.buildings.local_supply.fill(0);
    w.equipment.train_stockpiles.fill(10000);
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 10);
    wing.mission = AirMission::Training;
    w.pools.fighters[0] = 10;
    w.air.wings.push(wing);
    w.capital[0] = aoww_types::ProvinceId(aircraft_base_location(&w, &wing).unwrap().province);
    (w, wing)
}
fn ledger<'a>(w: &'a World, wing: &AirWing) -> &'a AirportFuelBuffer {
    let p = aircraft_base_location(w, wing).unwrap().province;
    w.logistics.airport_fuel_buffers.iter().find(|r| r.owner == wing.owner && r.province == p).unwrap()
}
fn conserved(r: &AirportFuelBuffer) {
    assert_eq!(r.transferred_micro, r.stored_micro + r.consumed_micro + r.lost_micro);
}
fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_airport_fuel(w, &mut b);
    b.written().map_err(String::from)
}

#[test]
fn airport_fuel_national_micro_debit_respects_prior_fraction_without_debt() {
    let (mut fuel, mut carry) = (2, 100_000);
    assert_eq!(national_available(fuel, carry), 1_900_000);
    assert_eq!(debit_national(&mut fuel, &mut carry, 300_000), 300_000);
    assert_eq!((fuel, carry), (2, 400_000));
    assert_eq!(debit_national(&mut fuel, &mut carry, 10_000_000), 1_600_000);
    assert_eq!((fuel, carry), (0, 0));
    assert_eq!(debit_national(&mut fuel, &mut carry, 1), 0);
}
#[test]
fn airport_fuel_transfer_then_consumption_does_not_debit_national_twice() {
    let (mut w, wing) = fixture();
    let before = national_available(w.pools.fuel[0], w.air.fuel_carry[0]);
    prepare_airport_fuel_buffers(&mut w, 0);
    let transferred = ledger(&w, &wing).transferred_micro;
    assert!(transferred > 0);
    assert_eq!(before - national_available(w.pools.fuel[0], w.air.fuel_carry[0]), transferred);
    let national = (w.pools.fuel[0], w.air.fuel_carry[0]);
    assert_eq!(consume_air_fuel_micro(&mut w, &wing, u64::MAX), transferred);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), national);
    conserved(ledger(&w, &wing));
    assert_eq!(consume_air_fuel_micro(&mut w, &wing, 1), 0);
    prepare_airport_fuel_buffers(&mut w, 1);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), national, "same-day refill cannot replay after consumption");
}
#[test]
fn airport_fuel_empty_base_cannot_borrow_another_base_or_national_reserve() {
    let (mut w, first) = fixture();
    let mut second = new_wing(&mut w, CountryId(0), 1, AirWingType::Fighter, 1);
    second.mission = AirMission::Training;
    w.air.wings.push(second);
    w.pools.fighters[0] += 1;
    let p = aircraft_base_location(&w, &first).unwrap().province;
    w.logistics.airport_fuel_buffers.push(AirportFuelBuffer {
        owner: 0,
        province: p,
        capacity_micro: 5_000_000,
        stored_micro: 5_000_000,
        transferred_micro: 5_000_000,
        last_refill_day: Some(0),
        ..Default::default()
    });
    let national = (w.pools.fuel[0], w.air.fuel_carry[0]);
    assert_eq!(air_fuel_available_micro(&w, &first), 5_000_000);
    assert_eq!(air_fuel_available_micro(&w, &second), 0);
    assert_eq!(consume_air_fuel_micro(&mut w, &second, 1_000_000), 0);
    assert_eq!(consume_air_fuel_micro(&mut w, &first, 1_000_000), 1_000_000);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), national);
    conserved(ledger(&w, &first));
}
#[test]
fn airport_fuel_native_max_flow_scales_refill_and_is_not_army_96_hours() {
    let (mut w, wing) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.air_max_fuel_flow_mult = 0.5;
    let planned = aoww_core::sim::airport_fuel::airport_planned_fuel_micro(&w, &wing);
    prepare_airport_fuel_buffers(&mut w, 0);
    let r = ledger(&w, &wing);
    assert_eq!(r.capacity_micro, planned);
    assert_eq!(r.transferred_micro, (planned as f64 * 0.5).round() as u64);
    conserved(r);
}
#[test]
fn airport_fuel_isolated_base_does_not_receive_fuel_from_national_stock() {
    let (mut w, wing) = fixture();
    w.capital[0] = aoww_types::ProvinceId(w.st.states[1].capital);
    w.logistics.railway_levels.fill(0);
    w.logistics.railway_damage.fill(0);
    let st = Arc::make_mut(&mut w.st);
    st.hub.fill(false);
    st.naval_bases.fill(0);
    st.naval_base_provinces.clear();
    // The capital's own last-mile spread would still reach a nearby airport; ring the
    // airport with foreign-held provinces so no capital/import route reaches it at all.
    let base = aircraft_base_location(&w, &wing).unwrap().province;
    let ring: Vec<u32> = w.st.map.neighbors(base as usize).to_vec();
    assert!(!ring.contains(&w.capital[0].raw()) && w.capital[0] != base);
    for q in ring {
        w.controller[q as usize] = aoww_types::CountryId(1);
    }
    assert!(!aoww_core::sim::airport_fuel::airport_fuel_reach(&w)[base as usize]);
    let national = (w.pools.fuel[0], w.air.fuel_carry[0]);
    prepare_airport_fuel_buffers(&mut w, 0);
    assert_eq!(air_fuel_available_micro(&w, &wing), 0);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), national);
    assert_eq!(ledger(&w, &wing).transferred_micro, 0);
}
#[test]
fn airport_fuel_actual_airport_capture_loses_store_while_state_capital_stays_friendly() {
    let (mut w, wing) = fixture();
    let state = wing.base_state as usize;
    let state_id = w.st.states[state].id;
    let province = w.st.states[state].provinces[1];
    let position = w.st.map.centroid[province as usize];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).air_bases.insert(state_id, aoww_core::map::AirBaseLocation { province, position });
    assert_eq!(aircraft_base_location(&w, &wing).unwrap().province, province);
    prepare_airport_fuel_buffers(&mut w, 0);
    let stored = ledger(&w, &wing).stored_micro;
    assert!(stored > 0);
    let national = (w.pools.fuel[0], w.air.fuel_carry[0]);
    w.controller[province as usize] = aoww_types::CountryId(1);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, state), 0);
    assert_eq!(air_fuel_available_micro(&w, &wing), 0);
    reconcile_airport_fuel_buffers(&mut w);
    let r = ledger(&w, &wing);
    assert_eq!((r.stored_micro, r.lost_micro), (0, stored));
    conserved(r);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), national);
}
#[test]
fn airport_fuel_carrier_uses_national_pool_and_ignores_former_land_store() {
    let (mut w, id, _, ship) = aoww_core::testkit::carrier::fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    let wing = *w.air.wings.iter().find(|r| r.id == id).unwrap();
    let old = aoww_core::sim::raids::setup::air_base_location(&w, wing.base_state as usize).unwrap().province;
    w.logistics.airport_fuel_buffers.push(AirportFuelBuffer {
        owner: 0,
        province: old,
        capacity_micro: 5_000_000,
        stored_micro: 5_000_000,
        transferred_micro: 5_000_000,
        last_refill_day: Some(0),
        ..Default::default()
    });
    w.pools.fuel[0] = 2;
    w.air.fuel_carry[0] = 500_000;
    assert_eq!(aoww_core::sim::airport_fuel::air_fuel_budget_key(&w, &wing), (0, None));
    assert_eq!(air_fuel_available_micro(&w, &wing), 1_500_000);
    assert_eq!(consume_air_fuel_micro(&mut w, &wing, 2_000_000), 1_500_000);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (0, 0));
    assert_eq!(w.logistics.airport_fuel_buffers[0].stored_micro, 5_000_000);
}
#[test]
fn airport_fuel_unbound_airborne_recovery_never_uses_former_airport() {
    let (mut w, id, model, ship) = aoww_core::testkit::carrier::fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    let wing = *w.air.wings.iter().find(|r| r.id == id).unwrap();
    let province = aoww_core::sim::carrier_aircraft::carrier_location(&w, ship).unwrap().province;
    w.naval.carrier_recoveries.push(carrier_recovery::CarrierRecovery {
        wing: id,
        owner: 0,
        carrier: ship,
        province,
        launched_hour: 0,
        recover_hour: 4,
        range_px: 10000.0,
        models: vec![(model, 5)],
    });
    w.naval.carrier_air_wings.iter_mut().find(|r| r.wing == id).unwrap().ship = None;
    w.buildings.state_air_base[wing.base_state as usize] = 0;
    w.pools.fuel[0] = 3;
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, id), None);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, id), 5);
    assert_eq!(aoww_core::sim::airport_fuel::air_fuel_budget_key(&w, &wing), (0, None));
    assert_eq!(air_fuel_available_micro(&w, &wing), 3_000_000);
}
#[test]
fn airport_fuel_current_roundtrip_preserves_buffers() {
    let (mut w, wing) = fixture();
    prepare_airport_fuel_buffers(&mut w, 0);
    consume_air_fuel_micro(&mut w, &wing, 1);
    let bytes = encode(&mut w).unwrap();
    let (mut restored, _) = fixture();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_airport_fuel(&mut restored, &mut b);
    assert!(!b.is_err());
    assert_eq!(restored.logistics.airport_fuel_buffers, w.logistics.airport_fuel_buffers);
}

use aoww_core::sim::Command;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::air_mission_base_assessment;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::aircraft_base_available;
use aoww_core::testkit::scenarios::prepare_airport_fuel_buffers_with_reach;
use aoww_core::testkit::scenarios::refresh_airport_ground_supply;
use aoww_core::testkit::scenarios::refresh_infra;
// Included in airport_fuel::tests; reuse its actual fixture and conservation helper.
/// Runs the production (lazy) form and returns how many times the reach was computed.
fn lazy_reach_run(w: &mut World, h: u64) -> usize {
    let calls = std::cell::Cell::new(0);
    prepare_airport_fuel_buffers_with_reach(w, h, |world| {
        calls.set(calls.get() + 1);
        aoww_core::sim::airport_fuel::airport_fuel_reach(world)
    });
    calls.get()
}
/// The reference: the reach is computed up front, at the position where it was originally
/// evaluated (after reconciliation and the ground-supply refresh), and handed in unchanged.
fn upfront_reach_run(w: &mut World, h: u64) {
    reconcile_airport_fuel_buffers(w);
    refresh_airport_ground_supply(w);
    let reach = aoww_core::sim::airport_fuel::airport_fuel_reach(w);
    prepare_airport_fuel_buffers_with_reach(w, h, |_| reach.clone());
}
fn lazy_reach_same(a: &World, b: &World) {
    assert_eq!(a.logistics.airport_fuel_buffers, b.logistics.airport_fuel_buffers);
    assert_eq!(a.pools.fuel, b.pools.fuel);
    assert_eq!(a.air.fuel_carry, b.air.fuel_carry);
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    for row in &a.logistics.airport_fuel_buffers {
        conserved(row);
    }
}
fn lazy_reach_pair(seed: World, h: u64, expected: usize) -> World {
    let mut lazy = seed.clone();
    let mut upfront = seed;
    assert_eq!(lazy_reach_run(&mut lazy, h), expected);
    upfront_reach_run(&mut upfront, h);
    lazy_reach_same(&lazy, &upfront);
    lazy
}
#[test]
fn airport_fuel_lazy_reach_new_base_all_refilled_empty_and_cross_day_match_the_upfront_reach_reference() {
    let (w, wing) = fixture();
    let mut w = lazy_reach_pair(w, 0, 1);
    assert!(ledger(&w, &wing).transferred_micro > 0);
    let transferred = ledger(&w, &wing).transferred_micro;
    consume_air_fuel_micro(&mut w, &wing, 1);
    w = lazy_reach_pair(w, 1, 0);
    assert_eq!(ledger(&w, &wing).transferred_micro, transferred);
    w.day = 1;
    w = lazy_reach_pair(w, 24, 1);
    assert_eq!(ledger(&w, &wing).last_refill_day, Some(1));
    let mut empty = fixture().0;
    empty.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut empty);
    empty.pools.fighters.fill(0);
    lazy_reach_pair(empty, 0, 0);
}
#[test]
fn airport_fuel_lazy_reach_carrier_only_and_zero_debit_noncanonical_carry_are_preserved() {
    let (mut w, id, _, ship) = aoww_core::testkit::carrier::fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    assert!(
        w.air.wings.iter().all(|wing| aoww_core::sim::airport_fuel::air_fuel_budget_key(&w, wing).1.is_none()),
        "fixture must be actual carrier-only requests"
    );
    lazy_reach_pair(w, 0, 0);
    let (mut w, wing) = fixture();
    prepare_airport_fuel_buffers(&mut w, 0);
    // Invalid intermediate carry witness: original debit(0) normalizes it.
    // Do not serialize initial malformed input or relax any reader invariant.
    w.air.fuel_carry[0] = 1_500_000;
    let fuel = w.pools.fuel[0];
    let after = lazy_reach_pair(w, 1, 0);
    assert_eq!((after.pools.fuel[0], after.air.fuel_carry[0]), (fuel - 1, 500_000));
    assert_eq!(ledger(&after, &wing).last_refill_day, Some(0));
}
#[test]
fn airport_fuel_lazy_reach_unreachable_capture_rebase_new_airport_and_multiple_owners_shortage() {
    let (mut w, wing) = fixture();
    w.capital[0] = aoww_types::ProvinceId(w.st.states[1].capital);
    w.logistics.railway_levels.fill(0);
    w.logistics.railway_damage.fill(0);
    {
        let st = Arc::make_mut(&mut w.st);
        st.hub.fill(false);
        st.naval_bases.fill(0);
        st.naval_base_provinces.clear();
    }
    let base = aircraft_base_location(&w, &wing).unwrap().province;
    for q in w.st.map.neighbors(base as usize).to_vec() {
        w.controller[q as usize] = aoww_types::CountryId(1);
    }
    let w = lazy_reach_pair(w, 0, 1);
    assert_eq!(ledger(&w, &wing).stored_micro, 0);
    let (mut w, wing) = fixture();
    prepare_airport_fuel_buffers(&mut w, 0);
    let p = aircraft_base_location(&w, &wing).unwrap().province;
    let stored = ledger(&w, &wing).stored_micro;
    assert!(stored > 0);
    w.controller[p as usize] = aoww_types::CountryId(1);
    let w = lazy_reach_pair(w, 1, 0);
    assert_eq!(ledger(&w, &wing).lost_micro, stored);
    let (mut w, first) = fixture();
    prepare_airport_fuel_buffers(&mut w, 0);
    let mut second = new_wing(&mut w, CountryId(0), 1, AirWingType::Fighter, 10);
    second.mission = AirMission::Training;
    w.air.wings.push(second);
    w.pools.fighters[0] += 10;
    w.pools.fuel[0] = 1;
    w.air.fuel_carry[0] = 999_999;
    let mut w = lazy_reach_pair(w, 1, 1);
    assert!(ledger(&w, &first).last_refill_day == Some(0));
    // Actual Rebase command: prove acceptance and physical relocation, not just a warm destination row.
    let before = *w.air.wings.iter().find(|wing| wing.id == first.id).unwrap();
    let origin = aircraft_base_location(&w, &before).expect("actual origin airport").province;
    let destination = aoww_core::sim::raids::setup::air_base_location(&w, 1).expect("existing destination airport").province;
    assert_eq!(before.base_state, 0);
    assert_ne!(origin, destination);
    assert!(
        aoww_core::sim::airport_fuel::airport_fuel_base_valid(&w, CountryId(before.owner), destination),
        "legal owned/allied destination required"
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: first.id, new_base_state: 1 }),
    );
    let rebased = *w.air.wings.iter().find(|wing| wing.id == first.id).unwrap();
    assert_eq!((rebased.id, rebased.owner, rebased.count), (before.id, before.owner, before.count));
    assert_eq!(rebased.base_state, 1, "Rebase must really be accepted");
    assert_eq!(aircraft_base_location(&w, &rebased).unwrap().province, destination);
    assert_ne!(aircraft_base_location(&w, &rebased).unwrap().province, origin);
    lazy_reach_pair(w, 2, 0);
    let (mut w, _) = fixture();
    prepare_airport_fuel_buffers(&mut w, 0);
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).expect("second owner airport");
    let mut other = new_wing(&mut w, CountryId(1), base as u16, AirWingType::Fighter, 10);
    other.mission = AirMission::Training;
    w.air.wings.push(other);
    w.pools.fighters[1] += 10;
    w.pools.fuel[0] = 1;
    w.pools.fuel[1] = 2;
    w.air.fuel_carry[0] = 1_500_000;
    w.air.fuel_carry[1] = 400_000;
    lazy_reach_pair(w, 0, 1);
}
fn lazy_reach_full(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("lazy-airport");
    aoww_core::sim::save_state::save_to(w, &path).expect("complete Header writer");
    let raw = aoww_core::save::read(&path).unwrap();
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, raw.clone()).expect("complete actual Header reader");
    lazy_reach_same(w, &loaded);
    raw
}
#[test]
fn airport_fuel_lazy_reach_full_header_and_paid_continuation_one_eight() {
    let (mut lazy, wing) = fixture();
    // The shared fuel-only fixture zeros unsaved local_supply. This Header
    // continuation fixture must use the same Static-derived infrastructure
    // initializer as the actual reader, before cloning either strategy.
    refresh_infra(&mut lazy);
    let mut eager = lazy.clone();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let raw = lazy_reach_full(&lazy);
    aoww_core::testkit::load_complete(&mut lazy, raw).unwrap();
    for day in 0..3 {
        for w in [&mut lazy, &mut eager] {
            w.day = day;
        }
        one.install(|| {
            lazy_reach_run(&mut lazy, day as u64 * 24);
        });
        eight.install(|| {
            upfront_reach_run(&mut eager, day as u64 * 24);
        });
        let amount = consume_air_fuel_micro(&mut lazy, &wing, 123_456);
        assert_eq!(amount, consume_air_fuel_micro(&mut eager, &wing, 123_456));
        lazy_reach_same(&lazy, &eager);
        assert_eq!(lazy_reach_full(&lazy), lazy_reach_full(&eager));
        let raw = lazy_reach_full(&lazy);
        aoww_core::testkit::load_complete(&mut lazy, raw).unwrap();
    }
}
#[test]
#[cfg(feature = "real-data-tests")]
fn airport_fuel_lazy_reach_native_training_request_then_same_day_skips_actual_reach() {
    let (mut seed, _) = aoww_core::testkit::real_world(WarMode::None).expect("native data required, no skip");
    refresh_airport_ground_supply(&mut seed);
    let reachable = aoww_core::sim::airport_fuel::airport_fuel_reach(&seed);
    let wing = *seed
        .air
        .wings
        .iter()
        .find(|w| {
            if w.count == 0
                || w.wing_type == AirWingType::Transport
                || aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&seed, w.id).is_some()
            {
                return false;
            }
            let mut training = **w;
            training.mission = AirMission::Training;
            training.target_zone = None;
            let Some(province) = aoww_core::sim::airport_fuel::air_fuel_budget_key(&seed, &training).1 else {
                return false;
            };
            let p = province as usize;
            aoww_core::sim::airport_fuel::airport_fuel_base_valid(&seed, CountryId(training.owner), province)
                && aircraft_base_available(&seed, &training)
                && air_mission_base_assessment(&seed, &training).blocked.is_none()
                && aoww_core::sim::airport_fuel::airport_planned_fuel_micro(&seed, &training) > 0
                && reachable.get(p) == Some(&true)
                && seed.logistics.supply_ratio[p] > 0
                && seed.st.defines.supply_routing.air_max_fuel_flow_mult > 0.0
                && national_available(seed.pools.fuel[training.owner as usize], seed.air.fuel_carry[training.owner as usize])
                    > aoww_core::sim::airport_fuel::airport_planned_fuel_micro(&seed, &training)
                && !seed
                    .logistics
                    .airport_fuel_buffers
                    .iter()
                    .any(|r| r.owner == training.owner && r.province == province && r.last_refill_day == Some(seed.day))
        })
        .expect("actual nonempty unrefilled supplied native land wing with positive Training fuel required");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut seed,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(wing.owner),
            wing_id: wing.id,
            mission: AirMission::Training,
            target_zone: None,
        })],
    );
    let chosen = *seed.air.wings.iter().find(|w| w.id == wing.id).unwrap();
    assert_eq!((chosen.id, chosen.owner, chosen.count), (wing.id, wing.owner, wing.count));
    assert!(chosen.count > 0);
    assert_eq!(chosen.mission, AirMission::Training);
    assert!(air_mission_base_assessment(&seed, &chosen).blocked.is_none());
    let province = aircraft_base_location(&seed, &chosen).expect("actual native land airport").province;
    assert_eq!(aoww_core::sim::airport_fuel::air_fuel_budget_key(&seed, &chosen), (chosen.owner, Some(province)));
    assert!(
        aoww_core::sim::airport_fuel::airport_planned_fuel_micro(&seed, &chosen) > 0,
        "chosen wing itself must contribute a positive native request"
    );
    let before =
        seed.logistics.airport_fuel_buffers.iter().find(|r| r.owner == chosen.owner && r.province == province).cloned().unwrap_or_default();
    assert_ne!(before.last_refill_day, Some(seed.day));
    let available = national_available(seed.pools.fuel[chosen.owner as usize], seed.air.fuel_carry[chosen.owner as usize]);
    let transferred_before: u128 =
        seed.logistics.airport_fuel_buffers.iter().filter(|r| r.owner == chosen.owner).map(|r| r.transferred_micro as u128).sum();
    let mut lazy = seed.clone();
    let mut eager = seed;
    let first = lazy_reach_run(&mut lazy, 0);
    assert_eq!(first, 1, "real unrefilled training request must need reach");
    upfront_reach_run(&mut eager, 0);
    lazy_reach_same(&lazy, &eager);
    let received = lazy
        .logistics
        .airport_fuel_buffers
        .iter()
        .find(|r| r.owner == chosen.owner && r.province == province)
        .expect("chosen airport must be materialized");
    assert_eq!(received.last_refill_day, Some(lazy.day));
    assert!(received.transferred_micro > before.transferred_micro, "chosen native airport must actually receive physical fuel");
    assert_eq!(received.stored_micro - before.stored_micro, received.transferred_micro - before.transferred_micro);
    conserved(received);
    let transferred_after: u128 =
        lazy.logistics.airport_fuel_buffers.iter().filter(|r| r.owner == chosen.owner).map(|r| r.transferred_micro as u128).sum();
    assert_eq!(
        (available - national_available(lazy.pools.fuel[chosen.owner as usize], lazy.air.fuel_carry[chosen.owner as usize])) as u128,
        transferred_after - transferred_before,
        "national debit must equal all actual owner airport transfers, not a global reach counter"
    );
    let warm = lazy_reach_run(&mut lazy, 1);
    assert_eq!(warm, 0);
    upfront_reach_run(&mut eager, 1);
    lazy_reach_same(&lazy, &eager);
    assert_eq!(lazy_reach_full(&lazy), lazy_reach_full(&eager));
    eprintln!("AIRPORT_LAZY_REACH native_wings={} initial_evaluations={first} same_day_evaluations={warm}", lazy.air.wings.len());
}

#[test]
fn airport_wing_chunks_keep_budget_totals_order_independent_on_same_day_and_rollover() {
    let (mut seed, wing) = fixture();
    for i in 1..97 {
        let mut extra = new_wing(&mut seed, CountryId(0), wing.base_state, AirWingType::Fighter, 3 + i % 9);
        extra.mission = if i % 7 == 0 { AirMission::None } else { AirMission::Training };
        seed.pools.fighters[0] += i32::try_from(extra.count).unwrap();
        seed.air.wings.push(extra);
    }
    let run = |threads, reverse| {
        let mut w = seed.clone();
        if reverse {
            w.air.wings.reverse();
        }
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            prepare_airport_fuel_buffers(&mut w, 0);
            let first = ledger(&w, &wing).transferred_micro;
            assert!(first > 0);
            assert_eq!(consume_air_fuel_micro(&mut w, &wing, first), first);
            prepare_airport_fuel_buffers(&mut w, 1);
            assert_eq!(ledger(&w, &wing).transferred_micro, first);
            w.day += 1;
            prepare_airport_fuel_buffers(&mut w, 24);
            conserved(ledger(&w, &wing));
            assert!(ledger(&w, &wing).transferred_micro > first);
        });
        (encode(&mut w).unwrap(), w.pools.fuel, w.air.fuel_carry)
    };
    let expected = run(1, false);
    for threads in [1, 8] {
        assert_eq!(expected, run(threads, true));
    }
}

#[test]
fn reserved_carrier_shares_scarce_fuel_only_on_an_airports_first_refill() {
    use aoww_core::testkit::scenarios::{carrier_internal_daily_fuel_request, carrier_internal_reserved};
    let (mut w, deck_id, _, _, _) = aoww_core::testkit::deck::fixture();
    let deck = *w.air.wings.iter().find(|s| s.id == deck_id).unwrap();
    assert!(carrier_internal_reserved(&w, deck.id));
    let deck_fuel = carrier_internal_daily_fuel_request(&w, &deck).unwrap();
    assert!(deck_fuel > 0.0);
    let mut wing = new_wing(&mut w, CountryId(0), deck.base_state, AirWingType::Fighter, 10);
    wing.mission = AirMission::Training;
    w.pools.fighters[0] += i32::try_from(wing.count).unwrap();
    w.air.wings.push(wing);
    w.buildings.local_supply.fill(100_000);
    w.logistics.airport_fuel_buffers.clear();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.air_max_fuel_flow_mult = 1.0;
    w.pools.fuel[0] = 1;
    w.air.fuel_carry[0] = 0;
    let run = |w: &mut World, hour| prepare_airport_fuel_buffers_with_reach(w, hour, |state| vec![true; state.controller.len()]);
    run(&mut w, 24);
    let row = ledger(&w, &wing);
    let deck_wanted = (deck_fuel * 1_000_000.0).round() as u64;
    let land_wanted = row.capacity_micro;
    assert!(land_wanted > 0);
    let expected = aoww_logistics::fuel::apportion(1_000_000, &[deck_wanted, land_wanted]);
    assert_eq!(row.transferred_micro, expected[1]);
    let paid = row.transferred_micro;
    assert!(paid > 0 && paid < 1_000_000);
    assert_eq!(national_available(w.pools.fuel[0], w.air.fuel_carry[0]), 1_000_000 - paid);
    // The aircraft on deck consume their reserve later. A second preparation
    // on this day cannot debit the national pool or refill the same airport.
    assert_eq!(consume_air_fuel_micro(&mut w, &wing, paid), paid);
    run(&mut w, 25);
    assert_eq!(ledger(&w, &wing).transferred_micro, paid);
    assert_eq!(national_available(w.pools.fuel[0], w.air.fuel_carry[0]), 1_000_000 - paid);
}
