//! Complete transport/source receipts. All runtime execution is NOT_RUN in staging.

use aoww_core::sim::lend_lease::lend_lease_convoys_at_sea;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::sea_refuel::sea_refuel_reservations_valid;
use aoww_core::sim::sea_refuel::sea_refuel_reserved_convoys;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::{Command, CountryId, World};
use aoww_core::sim::{DivisionKind, NavalMission};
use aoww_core::testkit::refuel::advance_sea_refuel_navigation;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::refuel::sea_refuel_quote;
use aoww_core::testkit::refuel::settle_sea_refuel_deliveries;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::funded_sea_supply;
use aoww_core::testkit::scenarios::refresh_airport_ground_supply;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::scenarios::start_civil_war;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_core::testkit::steps::current_domestic_supply_plan;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_mines::validate_naval_mine_runtime;
#[cfg(feature = "real-data-tests")]
use aoww_sim_naval_air::sea_refuel::{MICRO, sea_refuel_speed};
use std::sync::Arc;
#[cfg(feature = "real-data-tests")]
fn fixture() -> (World, u32, u64, u32, u32) {
    aoww_core::testkit::sea_refuel_world()
}
// An unrelated actor is constructed through real registration, funded rail
// and actual navigation; tests never insert a MineVoyage by hand.
#[cfg(feature = "real-data-tests")]
fn independent_mine_actor(w: &mut World) -> u64 {
    let port = (0..w.controller.len()).find(|&p| w.controller[p] == 1 && w.st.map.defs[p].coastal).unwrap() as u32;
    assert_eq!((w.capital[1].raw(), port), (4, 64));
    {
        let st = Arc::make_mut(&mut w.st);
        st.naval_bases[port as usize] = 2;
        if !st.naval_base_provinces.contains(&port) {
            st.naval_base_provinces.push(port);
            st.naval_base_provinces.sort_unstable();
        }
    }
    assert!(aoww_core::sim::supply::railway::raise_railway_path(w, &[4, 16, 28, 40, 52, 64], 1));
    refresh_airport_ground_supply(w);
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(w)[port as usize]);
    assert!(aoww_sim_land::unit_fuel::buffers::supply_fuel_ratio(w, port as usize) > 0.0);
    let ship = w
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: 1,
            class: "refuel_fixture_screen".into(),
            role: aoww_core::naval_ship_catalog::ShipRole::Screen,
            hull: "refuel_fixture_screen".into(),
            variant: None,
            name: "unrelated mine receipt actor".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[1] += 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(w, CountryId(1), port, &[ship]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(1),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(0),
        })],
    );
    ship
}
#[cfg(feature = "real-data-tests")]
fn independent_voyages(w: &World, ship: u64) -> Vec<aoww_sim_naval_air::naval_mines::MineVoyage> {
    let rows = w.naval.mine_runtime.voyages.iter().filter(|v| v.ship == ship).cloned().collect::<Vec<_>>();
    assert!(!rows.is_empty(), "independent actual movement must produce a real pending voyage");
    assert!(rows.iter().all(|v| v.owner == 1 && w.naval.mine_runtime.last_hour.is_none_or(|h| v.hour > h)));
    rows
}
fn conserved(w: &World) {
    for v in &w.naval.sea_refuel_runtime.voyages {
        assert_eq!(
            v.loaded_micro as u128,
            v.cargo_micro as u128 + v.delivered_micro as u128 + v.lost_micro as u128 + v.returned_micro as u128
        );
        assert_eq!(v.initial_convoys as u64, v.convoys as u64 + v.lost_convoys as u64 + v.released_convoys as u64);
    }
    for b in &w.logistics.unit_fuel_buffers {
        assert_eq!(
            b.transferred_micro as u128 + b.transferred_in_micro as u128,
            b.stored_micro as u128
                + b.consumed_micro as u128
                + b.lost_micro as u128
                + b.transferred_out_micro as u128
                + b.returned_micro as u128
        );
    }
    assert!(sea_refuel_reservations_valid(w));
}
fn full(w: &World, label: &str) -> Vec<u8> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::var_os("AOWW_SEA_REFUEL_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("aoww-sea-refuel-fixtures"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{label}-{}-{n}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(w, &path).expect("full current Header writer");
    aoww_core::save::read(&path).unwrap()
}
fn reload(w: &World, label: &str) -> World {
    let bytes = full(w, label);
    let mut b = w.clone();
    aoww_core::testkit::load_complete(&mut b, bytes.clone()).expect("real Header reader validates all domains");
    assert_eq!(full(&b, label), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&b), aoww_core::sim::world_day::checksum(w));
    b
}
fn same(a: &World, b: &World) {
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(full(a, "left"), full(b, "right"));
    assert_eq!(a.naval.sea_refuel_runtime, b.naval.sea_refuel_runtime);
    conserved(a);
    conserved(b);
}
fn hour(w: &mut World, h: u64) {
    w.day = (h / 24) as u32;
    w.event_queue.script_military_hour = Some(h);
    refresh_airport_ground_supply(w);
    let reach = aoww_core::sim::airport_fuel::airport_fuel_reach(w);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(w, h, &reach);
    advance_naval_navigation(w, h);
    advance_sea_refuel_navigation(w, h);
    settle_sea_refuel_deliveries(w, h);
    conserved(w);
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_command_rejections_are_atomic_and_native_parameters_exact() {
    let (w, fleet, _, port, _) = fixture();
    let w = reload(&w, "initial-valid");
    let rules = w.st.defines.supply_routing;
    assert_eq!(rules.underway_replenishment_range_factor, 0.4);
    assert_eq!(rules.underway_replenishment_convoy_cost_per_fuel, 0.28);
    assert_eq!(rules.fuel_lease_convoy_ratio, 0.0005);
    assert_eq!(sea_refuel_speed(&w.st.equipment).unwrap(), (12.0_f64 * 1_852_000.0).round() as u64);
    for command in [
        Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet: u32::MAX,
            source_port: port,
            fuel: 10,
            expected: None,
        }),
        Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(1),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        }),
        Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: u32::MAX,
            fuel: 10,
            expected: None,
        }),
        Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 0,
            expected: None,
        }),
        Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::CancelSeaRefuel { owner: CountryId(0), id: 1 }),
    ] {
        let mut b = w.clone();
        let before = aoww_core::testkit::world_bytes(&b);
        assert!(aoww_core::sim::sea_refuel::sea_refuel_check(&b, &command).is_err());
        let _ = aoww_core::sim::world_commands::apply_commands(&mut b, &[command]);
        assert_eq!(aoww_core::testkit::world_bytes(&b), before);
    }
    let mut b = w.clone();
    b.pools.convoys[0] = 0;
    assert!(sea_refuel_quote(&b, CountryId(0), fleet, port, 10).unwrap_err().to_string().contains("convoys"));
    b = w.clone();
    b.pools.fuel[0] = 0;
    b.air.fuel_carry[0] = 0;
    assert!(sea_refuel_quote(&b, CountryId(0), fleet, port, 10).unwrap_err().to_string().contains("fuel"));
    let mut b = w;
    let quote = sea_refuel_quote(&b, CountryId(0), fleet, port, 10).unwrap();
    let before = aoww_logistics::fuel::national_available(b.pools.fuel[0], b.air.fuel_carry[0]);
    let hulls = b.pools.convoys[0];
    let command = Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
        owner: CountryId(0),
        fleet,
        source_port: port,
        fuel: 10,
        expected: None,
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut b, std::slice::from_ref(&command));
    assert_eq!(before - aoww_logistics::fuel::national_available(b.pools.fuel[0], b.air.fuel_carry[0]), quote.fuel_micro);
    assert_eq!(b.pools.convoys[0], hulls);
    assert_eq!(sea_refuel_reserved_convoys(&b, CountryId(0)), quote.convoys as i64);
    let snapshot = aoww_core::testkit::world_bytes(&b);
    let past = aoww_core::sim::nuclear_strikes::military_hour(&b) - 1;
    advance_sea_refuel_navigation(&mut b, past);
    settle_sea_refuel_deliveries(&mut b, past);
    assert_eq!(snapshot, aoww_core::testkit::world_bytes(&b), "saved future transport clocks reject a replayed earlier hour");
    assert!(aoww_core::sim::sea_refuel::sea_refuel_check(&b, &command).is_err());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut b, &[command]);
    assert_eq!(snapshot, aoww_core::testkit::world_bytes(&b));
    conserved(&b);
    let _ = reload(&b, "launched-valid");
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_full_hour_scheduler_header_1_8_and_continuation() {
    let (mut seed, fleet, _, port, _) = fixture();
    seed = reload(&seed, "scheduler-initial");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut seed,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 40,
            expected: None,
        })],
    );
    let mut one = seed.clone();
    let mut eight = reload(&seed, "scheduler-launched");
    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for _ in 0..3 {
        p1.install(|| {
            aoww_core::sim::world_day::step_day(&mut one);
        });
        p8.install(|| {
            aoww_core::sim::world_day::step_day(&mut eight);
        });
        same(&one, &eight);
    }
    assert!(one.naval.sea_refuel_runtime.voyages[0].delivered_micro > 0, "must actually deliver at sea");
    assert_eq!(one.naval.sea_refuel_runtime.voyages[0].cargo_micro, 0);
    assert!(one.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some());
    let mut loaded = reload(&one, "finished-valid");
    p1.install(|| {
        aoww_core::sim::world_day::step_day(&mut one);
    });
    p8.install(|| {
        aoww_core::sim::world_day::step_day(&mut loaded);
    });
    same(&one, &loaded);
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_moving_recipient_and_cancel_keep_physical_out_return_routes() {
    let (mut w, fleet, _, port, far) = fixture();
    w = reload(&w, "moving-initial");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseFleet { owner: CountryId(0), fleet_id: fleet, new_base_prov: far }),
            Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: false }),
        ],
    );
    let runtime = w.naval.fleets[&fleet].0;
    let mut while_moving = false;
    for h in 73..=200 {
        hour(&mut w, h);
        let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime).unwrap();
        if w.naval.sea_refuel_runtime.voyages[0].delivered_micro > 0 && row.progress_mm > 0 {
            while_moving = true;
        }
        if w.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some() {
            break;
        }
    }
    assert!(while_moving, "real recipient must move while real convoy route delivers");
    assert!(w.naval.sea_refuel_runtime.voyages[0].released_convoys > 0);
    let _ = reload(&w, "moving-after");
    let (mut w, fleet, _, port, _) = fixture();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    hour(&mut w, 73);
    let v = w.naval.sea_refuel_runtime.voyages[0].clone();
    assert!(v.progress_mm > 0);
    let stock = w.pools.convoys[0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::CancelSeaRefuel { owner: CountryId(0), id: v.id })],
    );
    assert_eq!(sea_refuel_reserved_convoys(&w, CountryId(0)), v.convoys as i64);
    let saved = reload(&w, "cancel-mid-edge");
    let mut resumed = saved;
    for h in 74..=150 {
        hour(&mut w, h);
        hour(&mut resumed, h);
        same(&w, &resumed);
        if w.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some() {
            break;
        }
    }
    let v = &w.naval.sea_refuel_runtime.voyages[0];
    assert_eq!(v.returned_micro, v.loaded_micro);
    assert_eq!(v.delivered_micro, 0);
    assert_eq!(w.pools.convoys[0], stock);
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_losses_overflow_and_duplicate_hour_preserve_all_ledgers() {
    let (mut w, fleet, ship, port, _) = fixture();
    // A real second registered hull makes a capacity-shrink receipt possible;
    // actual combat outcome retirement (not a fake ID or edited save bytes).
    let real = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(ship)).unwrap().clone();
    let other = w
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: 0,
            class: real.class,
            role: real.role,
            hull: real.hull,
            variant: real.variant,
            name: "Second fuel recipient".into(),
            fleet: real.fleet,
            home_port: real.home_port,
            hp: real.hp,
            hp_max: real.hp_max,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().screens += 1;
    w = reload(&w, "two-real-hulls");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 150,
            expected: None,
        })],
    );
    assert!(w.naval.sea_refuel_runtime.voyages[0].loaded_micro > 96 * MICRO);
    let before = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(aoww_core::naval_ship_runtime::ShipId(other), 0.0)], w.day).unwrap();
    synchronize_naval_counts(&mut w, &before);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    hour(&mut w, 73);
    let zone = aoww_sim_naval_air::sea_refuel::sea_refuel_zone(&w, &w.naval.sea_refuel_runtime.voyages[0]).unwrap();
    let boats = w.naval.sea_refuel_runtime.voyages[0].convoys;
    let loss = (boats / 4).max(1);
    let stock = w.pools.convoys[0];
    assert_eq!(sink_convoys(&mut w, CountryId(0), loss as i32, Some(zone)), loss as i32);
    assert_eq!(w.pools.convoys[0], stock - loss as i32);
    assert!(w.naval.sea_refuel_runtime.voyages[0].lost_micro > 0);
    conserved(&w);
    let bytes = aoww_core::testkit::world_bytes(&w);
    advance_sea_refuel_navigation(&mut w, 73);
    settle_sea_refuel_deliveries(&mut w, 73);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    let mut loaded = reload(&w, "loss-midway");
    for h in 74..=300 {
        hour(&mut w, h);
        hour(&mut loaded, h);
        same(&w, &loaded);
        if w.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some() {
            break;
        }
    }
    let v = &w.naval.sea_refuel_runtime.voyages[0];
    assert!(v.delivered_micro > 0);
    assert!(v.returned_micro > 0, "capacity shrink must return real excess oil");
    assert!(v.lost_micro > 0);
    assert_eq!(v.cargo_micro, 0);
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_civil_split_inherit_reset_and_current_header() {
    let (mut w, fleet, _, port, _) = fixture();
    let independent = independent_mine_actor(&mut w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    hour(&mut w, 73);
    let independent_before = independent_voyages(&w, independent);
    w = reload(&w, "civil-before");
    let mine_before_split = w.naval.mine_runtime.voyages.clone();
    assert!(!mine_before_split.is_empty(), "actual navigation must have pending physical movement receipts");
    let reserved = sea_refuel_reserved_convoys(&w, CountryId(0));
    let script = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse("ideology=communism size=0.5 army_ratio=0 navy_ratio=0 air_ratio=0").0,
        &Default::default(),
    );
    let rebel = start_civil_war(&mut w, 0, &script).expect("declared free Dxx slot");
    assert!(w.pools.convoys[0] as i64 >= reserved);
    assert!(validate_naval_mine_runtime(&w));
    assert_eq!(w.naval.mine_runtime.voyages, mine_before_split, "zero navy split retains still-owned physical actors");
    conserved(&w);
    let _ = reload(&w, "civil-after");
    let effect = |tag: &str| {
        aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&format!("annex_country={{target={tag}}}")).0, &Default::default())
    };
    let parent_tag = w.st.tags[0].clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect(&parent_tag), rebel);
    assert!(validate_naval_mine_runtime(&w), "formal inheritance must retire old-title mine actors before save");
    assert_eq!(independent_voyages(&w, independent), independent_before, "formal inheritance preserves unrelated valid future voyages");
    assert!(!w.alive[0]);
    assert_eq!(w.naval.sea_refuel_runtime.voyages[0].owner, rebel);
    assert!(w.naval.sea_refuel_runtime.voyages[0].returning);
    conserved(&w);
    let _ = reload(&w, "inherited-title");
    let cargo = w.naval.sea_refuel_runtime.voyages[0].cargo_micro;
    let loss = w.naval.sea_refuel_runtime.voyages[0].lost_micro;
    let ships = w.naval.sea_refuel_runtime.voyages[0].convoys;
    let rebel_tag = w.st.tags[rebel as usize].clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect(&rebel_tag), 1);
    assert!(!w.alive[rebel as usize]);
    assert!(w.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some());
    assert_eq!(w.naval.sea_refuel_runtime.voyages[0].lost_micro, loss + cargo);
    assert_eq!(w.naval.sea_refuel_runtime.voyages[0].lost_convoys, ships);
    conserved(&w);
    let before = w.naval.sea_refuel_runtime.clone();
    clear_dynamic_country_state(&mut w, rebel);
    assert_eq!(w.naval.sea_refuel_runtime, before, "retired identity reset cannot charge physical loss twice");
    let _ = reload(&w, "reset-physical-property");
}

#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_closed_passage_target_loss_and_source_capture_keep_receipts() {
    let (mut w, fleet, _, port, _) = fixture();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    hour(&mut w, 73);
    let v = w.naval.sea_refuel_runtime.voyages[0].clone();
    assert!(v.progress_mm > 0);
    let a = v.route[v.leg as usize];
    let b = v.route[v.leg as usize + 1];
    let edge = (a.min(b), a.max(b));
    // Explicit component witness: change an actual physical edge's policy via
    // Static CoW, preserving its current cursor; this is not a native canal fixture.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert(edge, aoww_core::sea_passage::Passage { name: "closed fixture passage".into(), rule: None });
    for h in 74..=76 {
        hour(&mut w, h);
        let now = &w.naval.sea_refuel_runtime.voyages[0];
        assert_eq!((now.leg, now.progress_mm, now.cargo_micro, now.convoys), (v.leg, v.progress_mm, v.cargo_micro, v.convoys));
    }
    let _ = reload(&w, "closed-route-cargo-held");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).sea_passages.remove(&edge);
    for h in 77..=200 {
        hour(&mut w, h);
        if w.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some() {
            break;
        }
    }
    assert!(w.naval.sea_refuel_runtime.voyages[0].delivered_micro > 0);
    let _ = reload(&w, "reopened-route-delivered");

    let (mut w, fleet, ship, port, _) = fixture();
    let independent = independent_mine_actor(&mut w);
    hour(&mut w, 73);
    let independent_before = independent_voyages(&w, independent);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    let before = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(aoww_core::naval_ship_runtime::ShipId(ship), 0.0)], w.day).unwrap();
    synchronize_naval_counts(&mut w, &before);
    // This component invokes ShipRuntime directly. Mirror the normal combat
    // settlement boundary; the full Header remains strict about sunk actors.
    reconcile_naval_mine_runtime(&mut w);
    assert!(validate_naval_mine_runtime(&w));
    assert_eq!(independent_voyages(&w, independent), independent_before, "sunk actor cleanup preserves unrelated valid future voyages");
    for h in 73..=200 {
        hour(&mut w, h);
        if w.naval.sea_refuel_runtime.voyages[0].finished_hour.is_some() {
            break;
        }
    }
    let v = &w.naval.sea_refuel_runtime.voyages[0];
    assert_eq!(v.delivered_micro, 0);
    assert_eq!(v.returned_micro, v.loaded_micro);
    assert!(v.finished_hour.is_some());
    let _ = reload(&w, "recipient-sunk-return");

    let (mut w, fleet, _, port, _) = fixture();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    let stock = w.pools.convoys[0];
    let boats = w.naval.sea_refuel_runtime.voyages[0].convoys;
    let state = w.st.states.iter().position(|s| s.provinces.contains(&port)).unwrap();
    let state_id = w.st.states[state].id;
    let effect = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&format!("transfer_state={state_id}")).0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect, 1);
    assert_eq!(w.controller[port as usize], 1);
    hour(&mut w, 73);
    let v = &w.naval.sea_refuel_runtime.voyages[0];
    assert_eq!(v.lost_micro, v.loaded_micro);
    assert_eq!(v.lost_convoys, boats);
    assert_eq!(w.pools.convoys[0], stock - boats as i32);
    assert!(v.finished_hour.is_some());
    conserved(&w);
    let _ = reload(&w, "source-captured-at-dock");
}

#[test]
#[cfg(feature = "real-data-tests")]
fn naval_sea_refuel_mixed_legacy_claims_funding_war_loss_and_full_reader() {
    let (mut w, fleet, _, port, far) = fixture();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    hour(&mut w, 73);
    let source = w.naval.sea_refuel_runtime.voyages[0].source_port;
    let native_count = w.naval.sea_refuel_runtime.voyages[0].convoys;
    assert!(native_count > 0);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[72] = 1;
    let unit = w.divisions.iter_mut().find(|d| d.owner == 0 && d.kind == DivisionKind::Infantry).unwrap();
    unit.loc = source;
    let unit_id = unit.id;
    w.experience.command_power[0] = aoww_core::sim::world_country::command_power_cap(&w, 0);
    let raid = aoww_core::sim::raids::setup::create_raid(
        &mut w,
        0,
        0,
        72,
        source,
        aoww_core::sim::raids::RaidUnit { kind: aoww_core::sim::raids::RaidUnit::DIVISION, id: unit_id },
        0,
    )
    .expect("formal real-division preparation reserves convoy cargo");
    assert_eq!(aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0)), 10);
    assert!(w.war.conflicts.active_raids.iter().any(|r| r.id == raid && r.launched.is_none()));
    // Explicit component shipment: real anonymous stock and real path, sourced
    // national oil; no invented equipment/model identity or byte normalization.
    let path = aoww_core::sea_route::find(&w.st.map, &[port], &[72]).unwrap();
    assert_eq!(aoww_logistics::fuel::debit_national(&mut w.pools.fuel[0], &mut w.air.fuel_carry[0], MICRO), MICRO);
    w.commerce.lend_lease.lend_lease_shipments.push(aoww_core::sim::lend_lease::LendLeaseShipment {
        sender: 0,
        receiver: 1,
        fuel: 1,
        convoys: 20,
        sailed: 20,
        arrives: w.day + 10,
        route: path,
        ..Default::default()
    });
    let route = aoww_core::sea_route::find(&w.st.map, &[source], &[far]).unwrap();
    w.naval.sea_supply_day = w.day;
    w.naval.sea_supply_shipments =
        vec![aoww_logistics::shipments::SeaSupplyShipment { owner: 0, capacity100: 100, initial_convoys: 10, convoys: 10, route }];
    let domestic = current_domestic_supply_plan(&w);
    assert!(!funded_sea_supply(&w, &domestic).deliveries.is_empty(), "nonempty real rail/port export positive witness");
    let _ = reload(&w, "mixed-before-cut");
    // Formal national removal leaves an old-reader-valid daily demand shortfall:
    // lend + prep raid + actual refuel exhaust stock, while 10 daily ships remain
    // an unfunded claim (not cancelled or removed to appease the reader).
    let wanted = native_count as i32 + 30;
    let remove = w.pools.convoys[0] - wanted;
    let effect = |n: i32| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&format!("add_convoys={n}")).0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect(-remove), 0);
    assert_eq!(w.pools.convoys[0], wanted);
    assert_eq!(w.naval.sea_supply_shipments[0].convoys, 10);
    assert_eq!(lend_lease_convoys_at_sea(&w, CountryId(0)), 20);
    assert_eq!(aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0)), 10);
    assert!(
        funded_sea_supply(&w, &current_domestic_supply_plan(&w)).deliveries.is_empty(),
        "all non-supply reservations are deducted exactly once"
    );
    let _ = reload(&w, "mixed-valid-legacy-demand-debt");
    let before = w.naval.sea_refuel_runtime.voyages[0].clone();
    let stock = w.pools.convoys[0];
    let zone = aoww_sim_naval_air::sea_refuel::sea_refuel_zone(&w, &before).unwrap();
    let sunk = sink_convoys(&mut w, CountryId(0), 5, Some(zone));
    assert_eq!(sunk, 5);
    assert_eq!(w.pools.convoys[0], stock - 5);
    conserved(&w);
    assert_eq!(before.loaded_micro, w.naval.sea_refuel_runtime.voyages[0].loaded_micro);
    assert!(w.naval.sea_refuel_runtime.voyages[0].lost_convoys > 0);
    assert!(funded_sea_supply(&w, &current_domestic_supply_plan(&w)).deliveries.is_empty());
    let _ = reload(&w, "mixed-after-real-sink");
    let held = sea_refuel_reserved_convoys(&w, CountryId(0)) as i32;
    let cut = w.pools.convoys[0] - (held + 3);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect(-cut), 0);
    let receipt = w.naval.sea_refuel_runtime.voyages[0].clone();
    let legacy_claim = w.naval.sea_supply_shipments[0].convoys;
    let r = w.war.conflicts.active_raids.remove(w.war.conflicts.active_raids.iter().position(|r| r.id == raid).unwrap());
    aoww_core::sim::test_runtime::release_raid(&mut w, r, 1.0);
    assert_eq!(w.pools.convoys[0], held, "raid direct additional-cargo loss cannot borrow dispatched fuel boats");
    assert_eq!(w.naval.sea_refuel_runtime.voyages[0], receipt);
    assert_eq!(w.naval.sea_supply_shipments[0].convoys, legacy_claim);
    assert!(lend_lease_convoys_at_sea(&w, CountryId(0)) > 0);
    let _ = reload(&w, "raid-direct-loss-protects-physical-refuel");
    let mut split = w.clone();
    let civil = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse("ideology=communism size=0.5 army_ratio=0 navy_ratio=0 air_ratio=0").0,
        &Default::default(),
    );
    start_civil_war(&mut split, 0, &civil).expect("formal split must preserve actual fuel convoys even with legacy lend debt");
    assert!(split.pools.convoys[0] as i64 >= sea_refuel_reserved_convoys(&split, CountryId(0)));
    let _ = reload(&split, "mixed-debt-civil-split");
    // With a real dispatch still at its source dock, no exposure pool can use
    // those boats to satisfy a different legacy route's loss request.
    let (mut docked, fleet, _, port, _) = fixture();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut docked,
        &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
            owner: CountryId(0),
            fleet,
            source_port: port,
            fuel: 10,
            expected: None,
        })],
    );
    let path = aoww_core::sea_route::find(&docked.st.map, &[port], &[72]).unwrap();
    assert_eq!(aoww_logistics::fuel::debit_national(&mut docked.pools.fuel[0], &mut docked.air.fuel_carry[0], MICRO), MICRO);
    docked.commerce.lend_lease.lend_lease_shipments.push(aoww_core::sim::lend_lease::LendLeaseShipment {
        sender: 0,
        receiver: 1,
        fuel: 1,
        convoys: 20,
        sailed: 20,
        arrives: docked.day + 10,
        route: path,
        ..Default::default()
    });
    let reserved = sea_refuel_reserved_convoys(&docked, CountryId(0)) as i32;
    let old = docked.pools.convoys[0];
    aoww_core::script::effect_dispatch::run_effects(&mut docked, &effect(reserved - old), 0);
    assert_eq!(lend_lease_convoys_at_sea(&docked, CountryId(0)), 20, "positive old sea claim must be present to exercise stock protection");
    let v = docked.naval.sea_refuel_runtime.voyages[0].clone();
    assert_eq!(sink_convoys(&mut docked, CountryId(0), i32::MAX, None), 0);
    assert_eq!(docked.naval.sea_refuel_runtime.voyages[0], v);
    let _ = reload(&docked, "docked-boats-protected");
    // Explicit script removal of an actual dispatched boat attributes cargo
    // loss but does not charge the national stock twice or manufacture a refund.
    let stock = docked.pools.convoys[0];
    aoww_core::script::effect_dispatch::run_effects(&mut docked, &effect(-1), 0);
    assert_eq!(docked.pools.convoys[0], stock - 1);
    let row = &docked.naval.sea_refuel_runtime.voyages[0];
    assert_eq!(row.lost_convoys, v.lost_convoys + 1);
    assert!(row.lost_micro > v.lost_micro);
    assert_eq!(row.returned_micro, 0);
    conserved(&docked);
    let _ = reload(&docked, "explicit-stock-loss-attributed-once");
}
