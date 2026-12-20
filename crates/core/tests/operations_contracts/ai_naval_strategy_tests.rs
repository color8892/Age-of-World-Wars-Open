//! Synthetic physical campaigns; battle capture itself remains in naval-invasion combat tests.
use aoww_core::save::Bin;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::World;
use aoww_core::sim::test_planners::SOURCE_PORT_BUDGET;
use aoww_core::sim::test_planners::TARGET_BUDGET;
use aoww_core::sim::test_planners::planning_windows;
use std::collections::BTreeSet;

use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::ParaDrop;
use aoww_core::sim::WarMode;
use aoww_core::sim::test_planners::ai_naval_invasions;
use aoww_core::sim::test_planners::ai_naval_land_component;
use aoww_core::sim::test_planners::ai_naval_objective;
use aoww_core::sim::test_planners::ai_naval_operation_targets;
use aoww_core::sim::test_planners::land_contact;
use aoww_core::sim::test_planners::state_ai_naval_staging;
use aoww_core::testkit::contracts::tick_naval_invasions;
use aoww_core::testkit::logistics::create_naval_invasion;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::sea_supply_deliveries;

use std::sync::Arc;

fn fixture(count: usize) -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.session.human_country = None;
    w.training_state.recruit_manual.fill(false);
    w.production.build_manual.fill(false);
    w.production.production_manual.fill(false);
    w.focus.manual.fill(false);
    w.research.tech_manual.fill(false);
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.air_service.aircraft_service = Default::default();
    w.capital[0] = aoww_types::ProvinceId(1);
    w.pools.convoys[0] = 1000;
    w.equipment.train_stockpiles[0] = 10000;
    w.buildings.local_supply.fill(0);
    w.wars.declare(0, 1);
    w.logistics.supply_ratio.fill(1000);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_bases[61] = 5;
    st.naval_bases[72] = 5;
    st.naval_base_provinces = vec![61, 72];
    let defines = Arc::make_mut(&mut st.defines);
    defines.supply_base_mult = 0.0;
    defines.capital_supply_base = 30.0;
    defines.capital_initial_supply_flow = 30.0;
    defines.capital_supply_civilian_factories = 0.0;
    defines.capital_supply_military_factories = 0.0;
    defines.capital_supply_dockyards = 0.0;
    defines.railway_base_flow = 30.0;
    defines.railway_flow_per_level = 0.0;
    defines.supply_convoy_factor = 0.25;
    for _ in 0..count {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Infantry, 0);
        d.strength = FULL;
        d.org = FULL;
        d.army = NONE;
        d.manual = false;
        w.divisions.push(d);
    }
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    aoww_core::testkit::route::seed_route_control(&mut w, 0, &[61], 72);
    w.day = 5;
    w
}

fn ready(w: &mut World) {
    for p in &mut w.naval.invasions {
        p.days_left = 0;
    }
}
fn close_departure(w: &mut World) {
    // The only water edge out of the real embarkation port is now blocked.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert((61, 73), aoww_core::sea_passage::Passage { name: "ai-campaign-closed-strait".into(), rule: None });
}

#[test]
fn strategy_peace_ai_naval_land_war_keeps_reserves_and_chooses_a_useful_port() {
    let mut w = fixture(12);
    assert!(land_contact(&w, 0, 1));
    ai_naval_invasions(&mut w);
    let plan = w.naval.invasions.iter().find(|p| p.owner == 0).unwrap();
    assert_eq!(plan.target, 72);
    assert!(plan.divisions.len() <= 3, "a land war keeps at least three quarters at home");
    assert!(plan.divisions.iter().all(|id| w.naval.ai_naval_staging.iter().any(|r| r.division == *id && r.port == 61)));
    assert_eq!(ai_naval_operation_targets(&w, CountryId(0)), vec![72]);
    assert!(w.divisions.iter().filter(|d| d.owner == 0 && !d.manual).count() >= 9);
}

#[test]
fn strategy_peace_ai_naval_physical_routes_block_planning_and_midplan_strait_loss_cancels() {
    let mut blocked = fixture(12);
    close_departure(&mut blocked);
    ai_naval_invasions(&mut blocked);
    assert!(blocked.naval.invasions.is_empty());
    assert!(blocked.naval.ai_naval_staging.is_empty());
    let mut w = fixture(12);
    ai_naval_invasions(&mut w);
    let ids = w.naval.invasions[0].divisions.clone();
    close_departure(&mut w);
    ready(&mut w);
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.is_empty());
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(w.naval.ai_naval_staging.is_empty());
    assert!(w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| !d.manual));
}

#[test]
fn strategy_peace_ai_naval_prepared_plan_waits_for_actual_control_then_spends_real_hulls() {
    let mut w = fixture(12);
    w.naval.fleet_registry.fleets.clear();
    ai_naval_invasions(&mut w);
    let plan = w.naval.invasions[0].clone();
    ready(&mut w);
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert_eq!(w.naval.invasions.len(), 1);
    assert!(w.logistics.transit.sailings.is_empty(), "destination orders are not sea control");
    aoww_core::testkit::route::seed_route_control(&mut w, 0, &[61], 72);
    let free = aoww_core::sim::naval_invasion::naval_invasion_free_convoys(&w, CountryId(0));
    w.day = 15;
    ai_naval_invasions(&mut w);
    let hulls = w.logistics.transit.sailings.iter().filter(|s| s.owner == 0).map(|s| s.convoys as i64).sum::<i64>();
    assert!(hulls > 0);
    assert_eq!(free - aoww_core::sim::naval_invasion::naval_invasion_free_convoys(&w, CountryId(0)), hulls);
    assert_eq!(w.logistics.transit.sailings.iter().map(|s| s.division).collect::<BTreeSet<_>>(), plan.divisions.into_iter().collect());
    assert!(
        w.divisions.iter().filter(|d| w.logistics.transit.sailings.iter().any(|s| s.division == d.id)).all(|d| d.loc == 61),
        "departure never teleports the army"
    );
}

#[test]
fn strategy_peace_ai_naval_manual_script_plans_and_airborne_units_are_never_claimed() {
    let mut w = fixture(12);
    let manual = w.divisions[0].id;
    w.divisions[0].manual = true;
    w.divisions[0].order = 61;
    let para = w.divisions[1].id;
    w.logistics.transit.paradrops.push(ParaDrop { division: para, ..Default::default() });
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions[0].divisions.iter().all(|id| *id != manual && *id != para));
    w.pools.convoys[0] = 0;
    w.day = 10;
    ready(&mut w);
    ai_naval_invasions(&mut w);
    assert!(w.divisions.iter().find(|d| d.id == manual).unwrap().manual, "an unleased manual order is never released");
    let mut other = fixture(12);
    let id = other.divisions[0].id;
    let plan = create_naval_invasion(&mut other, CountryId(0), 72, &[id]).unwrap();
    let before = other.naval.invasions.clone();
    ai_naval_invasions(&mut other);
    assert_eq!(other.naval.invasions, before);
    assert_eq!(other.naval.invasions[0].id, plan);
    assert!(other.naval.ai_naval_staging.is_empty(), "script plans remain script-owned");
}

#[test]
fn strategy_peace_ai_naval_reassignment_abandons_only_the_owned_plan_and_human_takeover_preserves_it() {
    let mut w = fixture(12);
    ai_naval_invasions(&mut w);
    let selected = w.naval.invasions[0].divisions.clone();
    w.divisions.iter_mut().find(|d| d.id == selected[0]).unwrap().order = 13;
    w.day = 6;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.is_empty());
    assert_eq!(w.divisions.iter().find(|d| d.id == selected[0]).unwrap().order, 13);
    assert!(w.divisions.iter().find(|d| d.id == selected[0]).unwrap().manual);
    assert!(w.divisions.iter().filter(|d| selected[1..].contains(&d.id)).all(|d| !d.manual));
    let mut player = fixture(12);
    ai_naval_invasions(&mut player);
    let before = player.naval.invasions.clone();
    player.session.human_country = Some(0);
    player.day = 6;
    ai_naval_invasions(&mut player);
    assert_eq!(player.naval.invasions, before);
    assert!(player.naval.ai_naval_staging.is_empty());
    assert!(player.divisions.iter().filter(|d| before[0].divisions.contains(&d.id)).all(|d| d.manual));
}

#[test]
fn strategy_peace_ai_naval_supplied_beachhead_gets_another_real_wave_and_stops_at_capacity() {
    let mut w = fixture(20);
    ai_naval_invasions(&mut w);
    let first = w.naval.invasions[0].clone();
    assert_eq!(first.divisions.len(), 4);
    ready(&mut w);
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert_eq!(w.logistics.transit.sailings.len(), 4);
    let arrival = w.logistics.transit.sailings[0].arrive_day;
    // Explicit occupation fixture: the battle engine has secured this port.
    // Its legal owner stays the enemy; the real crossing performs the landing.
    w.controller[72] = aoww_types::CountryId(0);
    w.day = arrival;
    tick_naval_invasions(&mut w);
    ai_naval_invasions(&mut w);
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(w.divisions.iter().filter(|d| first.divisions.contains(&d.id)).all(|d| d.loc == 72 && !d.manual));
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(sea_supply_deliveries(&w).iter().any(|&(owner, port, n)| owner == 0 && port == 72 && n > 0));
    assert!(w.logistics.supply_ratio[72] >= 800);
    w.day = ((w.day / 5) + 1) * 5;
    ai_naval_invasions(&mut w);
    let second = w.naval.invasions.iter().find(|p| p.owner == 0).unwrap().clone();
    assert_eq!(second.target, 72);
    assert!(second.divisions.iter().all(|id| !first.divisions.contains(id)));
    ready(&mut w);
    w.day += 5;
    ai_naval_invasions(&mut w);
    assert!(!w.logistics.transit.sailings.is_empty());
    w.day = w.logistics.transit.sailings.iter().map(|s| s.arrive_day).max().unwrap();
    tick_naval_invasions(&mut w);
    ai_naval_invasions(&mut w);
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    w.day = ((w.day / 5) + 1) * 5;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.iter().all(|p| p.target != 72), "two full waves fill the bounded beachhead budget");
    assert_eq!(w.divisions.iter().filter(|d| d.owner == 0 && d.loc == 72).count(), 8);
}

#[test]
fn strategy_peace_ai_naval_overseas_waves_require_live_supply_and_a_real_front() {
    let mut w = fixture(20);
    w.controller[72] = aoww_types::CountryId(0);
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    let home = ai_naval_land_component(&w, 0, w.capital[0].raw());
    assert_eq!(ai_naval_objective(&w, 0, &home, 4).unwrap().target, 72);
    w.pools.convoys[0] = 0;
    assert!(ai_naval_objective(&w, 0, &home, 4).is_none_or(|p| p.target != 72));
    w.pools.convoys[0] = 1000;
    w.logistics.supply_ratio[72] = 500;
    assert!(ai_naval_objective(&w, 0, &home, 4).is_none_or(|p| p.target != 72));
    w.logistics.supply_ratio[72] = 1000;
    w.wars.end(0, 1);
    assert!(ai_naval_objective(&w, 0, &home, 4).is_none());
}

#[test]
fn strategy_peace_ai_naval_staging_checkpoint_continues_with_identical_orders_and_thread_counts() {
    let mut w = fixture(12);
    for d in &mut w.divisions {
        d.loc = 1;
    }
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.is_empty());
    assert!(!w.naval.ai_naval_staging.is_empty());
    let bytes = aoww_core::testkit::world_bytes(&w);
    let path = aoww_core::testkit::TempSave::new("ai-naval-strategy");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(restored.naval.ai_naval_staging, w.naval.ai_naval_staging);
    let run = |mut world: World, threads| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        for r in world.naval.ai_naval_staging.clone() {
            let d = world.divisions.iter_mut().find(|d| d.id == r.division).unwrap();
            d.loc = r.port;
            d.next = NO_HOP;
        }
        world.day = 10;
        pool.install(|| ai_naval_invasions(&mut world));
        ready(&mut world);
        world.day = 15;
        pool.install(|| ai_naval_invasions(&mut world));
        aoww_core::testkit::world_bytes(&world)
    };
    assert_eq!(run(w, 1), run(restored, 24));
}

#[test]
fn strategy_peace_ai_naval_heavy_defences_choose_a_port_adjacent_beach_and_ties_are_stable() {
    let mut w = fixture(12);
    for _ in 0..8 {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), 72, DivisionKind::Infantry, 0);
        d.strength = FULL;
        d.org = FULL;
        w.divisions.push(d);
    }
    let home = ai_naval_land_component(&w, 0, w.capital[0].raw());
    let candidate = ai_naval_objective(&w, 0, &home, 3).unwrap();
    assert_eq!(candidate.target, 71, "an adjacent beach avoids an overmatched port assault");
    let mut reversed = w.clone();
    reversed.divisions.reverse();
    assert_eq!(ai_naval_objective(&reversed, 0, &home, 3).unwrap().target, candidate.target);
}

#[test]
fn strategy_peace_ai_naval_infeasible_staging_is_released_instead_of_waiting_forever() {
    let mut w = fixture(12);
    for d in &mut w.divisions {
        d.loc = 1;
    }
    ai_naval_invasions(&mut w);
    let staged = w.naval.ai_naval_staging.iter().map(|r| r.division).collect::<Vec<_>>();
    assert!(!staged.is_empty());
    for _ in 0..8 {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), 72, DivisionKind::Infantry, 0);
        d.strength = FULL;
        d.org = FULL;
        w.divisions.push(d);
    }
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.iter().all(|p| p.owner != 0));
    assert!(w.naval.ai_naval_staging.iter().all(|r| r.owner != 0), "the enemy may legitimately plan its own counter-invasion");
    assert!(w.divisions.iter().filter(|d| staged.contains(&d.id)).all(|d| !d.manual));
}

#[test]
fn strategy_peace_ai_naval_saved_leases_reject_duplicate_and_fabricated_physical_identities() {
    let mut original = fixture(12);
    ai_naval_invasions(&mut original);
    for fault in 0..4 {
        let mut w = original.clone();
        match fault {
            0 => w.naval.ai_naval_staging.push(w.naval.ai_naval_staging[0].clone()),
            1 => w.naval.ai_naval_staging[0].owner = 1,
            2 => w.naval.ai_naval_staging[0].port = 1,
            _ => w.naval.ai_naval_staging[0].target = u32::MAX,
        }
        let mut b = Bin::writer();
        state_ai_naval_staging(&mut w, &mut b);
        assert!(b.is_err(), "invalid lease fault {fault} must fail save validation");
    }
}

#[test]
fn strategy_peace_ai_naval_planning_budget_is_bounded_and_rotates_every_port_target_pair() {
    let ports = (0..35).collect::<Vec<u32>>();
    let targets = (100..173).collect::<Vec<u32>>();
    let rounds = ports.len().div_ceil(SOURCE_PORT_BUDGET) * targets.len().div_ceil(TARGET_BUDGET);
    let mut visited = BTreeSet::new();
    for round in 0..rounds {
        let (p, t) = planning_windows(&ports, &targets, round as u64);
        assert!(p.len() <= SOURCE_PORT_BUDGET && t.len() <= TARGET_BUDGET);
        assert_eq!(planning_windows(&ports, &targets, round as u64), (p.clone(), t.clone()));
        for source in p {
            for &target in &t {
                visited.insert((source, target));
            }
        }
    }
    assert_eq!(visited.len(), ports.len() * targets.len(), "rotation must not permanently hide a feasible source/target pair");
}
