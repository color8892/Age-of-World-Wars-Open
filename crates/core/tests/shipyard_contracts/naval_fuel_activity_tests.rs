use aoww_core::testkit::fleet_fuel::*;
// Native mission factors on actual navigation and the saved physical oil ledger.
// Does not assert a native dispatch/range policy or the unresolved training escort exception.
use aoww_core::naval_ship_combat::NavalEngagement;
use aoww_core::naval_ship_combat::ShipEngagementState;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::sim::CountryId;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::sim::unit_fuel::NavalFuelActivity;
use aoww_core::sim::unit_fuel::UnitFuelBuffer;
use aoww_core::sim::unit_fuel::micro;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::prepare_unit_fuel_at;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::sync::Arc;

fn ledger(w: &World, fleet: u32) -> &UnitFuelBuffer {
    w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == 0 && b.id == fleet).unwrap()
}
fn position(w: &World, fleet: u32) -> (u32, u64) {
    let id = w.naval.fleets[&fleet].0;
    let r = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id).unwrap();
    (r.province().unwrap(), r.progress_mm)
}
fn conserved(w: &World) {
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
}

#[test]
fn strike_force_actual_singleton_departure_consumes_mission_factor_once() {
    // NNavy.MISSION_FUEL_COSTS index 2: movement, distinct from dock standby.
    for factor in [1.0_f32, 0.37] {
        let (mut w, fleet, _, port, _, _) = fixture();
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_mission_fuel_costs[2] = factor;
        preflight(&mut w, 1);
        assert!(ledger(&w, fleet).stored_micro > 0);
        assert_eq!(ledger(&w, fleet).consumed_micro, 0);
        assert_eq!(position(&w, fleet), (port, 0));
        let base = aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
            &w,
            w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
        );
        let stored = ledger(&w, fleet).stored_micro;
        advance_naval_navigation(&mut w, 1);
        assert!(position(&w, fleet).1 > 0, "real first edge, not a hand-made partial route");
        let expected = micro(base * factor as f64);
        assert!(expected > 0);
        assert_eq!(ledger(&w, fleet).consumed_micro, expected);
        assert_eq!(ledger(&w, fleet).stored_micro, stored - expected);
        let before = w.logistics.unit_fuel_buffers.clone();
        let pos = position(&w, fleet);
        advance_naval_navigation(&mut w, 1);
        preflight(&mut w, 1);
        assert_eq!(position(&w, fleet), pos);
        assert_eq!(w.logistics.unit_fuel_buffers, before);
        conserved(&w);
    }
}

#[test]
fn strike_force_blocked_or_zero_speed_has_no_fabricated_movement_fuel() {
    for blocked in [true, false] {
        let (mut w, fleet, _, port, _, _) = fixture();
        let st = Arc::make_mut(&mut w.st);
        if blocked {
            let neighbors = st.map.neighbors(port as usize).to_vec();
            let map = Arc::make_mut(&mut st.map);
            for to in neighbors {
                map.sea_passages
                    .insert((port.min(to), port.max(to)), aoww_core::sea_passage::Passage { name: "activity_blocked".into(), rule: None });
            }
        } else {
            Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("activity_hull").unwrap().stats.insert("naval_speed".into(), 0.0);
        }
        preflight(&mut w, 1);
        let stored = ledger(&w, fleet).stored_micro;
        advance_naval_navigation(&mut w, 1);
        assert_eq!(position(&w, fleet), (port, 0));
        assert_eq!(ledger(&w, fleet).consumed_micro, 0);
        assert_eq!(ledger(&w, fleet).stored_micro, stored);
        conserved(&w);
    }
}

#[test]
fn strike_force_stationary_cost_keeps_onbase_factor_separate_from_movement() {
    let (mut w, fleet, _, port, _, _) = fixture();
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing;
    rules.navy_on_base_fuel_cost = 0.8;
    rules.navy_strike_force_on_base_fuel_cost = 0.25;
    rules.navy_mission_fuel_costs[2] = 0.37;
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().target_zone = None;
    preflight(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    assert_eq!(position(&w, fleet), (port, 0));
    let base = aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
    );
    assert_eq!(ledger(&w, fleet).consumed_micro, micro(base * 0.8_f32 as f64 * 0.25));
    conserved(&w);
}

#[test]
fn training_without_target_zone_consumes_native_training_cost_after_refill() {
    let (mut w, fleet, _, port, _, _) = fixture();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Training;
    f.target_zone = None;
    assert_eq!(w.st.defines.supply_routing.navy_mission_fuel_costs[7], 0.6);
    preflight(&mut w, 1);
    assert_eq!(ledger(&w, fleet).consumed_micro, 0);
    advance_naval_navigation(&mut w, 1);
    assert_eq!(position(&w, fleet), (port, 0));
    let base = aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
    );
    assert_eq!(ledger(&w, fleet).consumed_micro, micro(base * 0.6_f32 as f64));
    let before = ledger(&w, fleet).clone();
    advance_naval_navigation(&mut w, 1);
    assert_eq!(ledger(&w, fleet), &before);
    conserved(&w);
}

#[test]
fn naval_fuel_recent_combat_is_exact_participation_not_stale_zone_presence() {
    let (mut w, fleet, ship, port, sea, zone) = fixture();
    let (idle, _) = add_ship(&mut w, 0, port);
    let enemy_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    Arc::make_mut(&mut w.st).naval_bases[enemy_port as usize] = 2;
    let (enemy, enemy_ship) = add_ship(&mut w, 1, enemy_port);
    w.wars.declare(0, 1);
    // Load two actual dock hours before placing the battle witness at sea.
    // Sea presence cannot refill from the task force's distant home port.
    preflight(&mut w, 0);
    preflight(&mut w, 1);
    for id in [fleet, idle, enemy] {
        let runtime = w.naval.fleets[&id].0;
        let row = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
        row.route = vec![sea];
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap();
        f.mission = NavalMission::Hold;
        f.target_zone = None;
    }
    w.naval.engagements.insert(
        zone,
        NavalEngagement {
            zone,
            started_hour: 0,
            last_hour: Some(1),
            participants: [vec![ship], vec![enemy_ship]],
            ships: vec![ShipEngagementState { ship, ..Default::default() }, ShipEngagementState { ship: enemy_ship, ..Default::default() }],
            ..Default::default()
        },
    );
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap();
    let check = |w: &World| {
        for hour in 0..=5 {
            let expected = w
                .naval
                .fleet_registry
                .fleets
                .iter()
                .filter(|f| aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(w, f, hour))
                .map(|f| f.id)
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(aoww_core::sim::naval_air_rules().naval_combat_fleets(w, hour), expected, "hour {hour}");
        }
    };
    check(&w);
    let mut changed = w.clone();
    changed.naval.engagements.get_mut(&zone).unwrap().participants[0].clear();
    check(&changed);
    changed.naval.engagements.get_mut(&zone).unwrap().ships.retain(|r| r.ship != enemy_ship);
    check(&changed);
    assert!(aoww_core::sim::naval_air_rules().naval_combat_fleets(&changed, 2).is_empty());
    assert!(aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(&w, f, 1));
    assert!(aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(&w, f, 2));
    assert!(!aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(&w, f, 3));
    assert!(!aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == idle).unwrap(),
        2
    ));
    preflight(&mut w, 2);
    advance_naval_navigation(&mut w, 2);
    assert_eq!(position(&w, fleet), (sea, 0), "recent battle pauses navigation");
    let base = aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
    );
    assert_eq!(ledger(&w, fleet).consumed_micro, micro(base * 2.0));
    assert_eq!(
        ledger(&w, idle).consumed_micro,
        micro(base * w.st.defines.supply_routing.navy_hold_mission_movement_cost as f64),
        "nonparticipant actually returns toward port and pays movement, not combat"
    );
    let before = ledger(&w, fleet).consumed_micro;
    preflight(&mut w, 3);
    advance_naval_navigation(&mut w, 3);
    assert!(position(&w, fleet).1 > 0, "expired battle no longer holds the actual return route");
    assert_eq!(ledger(&w, fleet).consumed_micro - before, micro(base * w.st.defines.supply_routing.navy_hold_mission_movement_cost as f64));
    let e = w.naval.engagements.get_mut(&zone).unwrap();
    e.started_hour = 4;
    e.last_hour = Some(4);
    assert!(!aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
        3
    ));
    let e = w.naval.engagements.get_mut(&zone).unwrap();
    e.started_hour = 0;
    e.last_hour = None;
    check(&w);
    assert!(!aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap(),
        3
    ));
    conserved(&w);
}

#[test]
fn naval_fuel_full_header_refill_before_navigation_resumes_bytes_identically() {
    let (mut uninterrupted, fleet, _, _, _, _) = fixture();
    preflight(&mut uninterrupted, 1);
    assert_eq!(ledger(&uninterrupted, fleet).consumed_micro, 0);
    let dir = std::path::PathBuf::from("target/validation/naval-fuel-v181/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("refill-before-navigation-{}.aoww", std::process::id()));
    let before = aoww_core::testkit::world_bytes(&uninterrupted);
    let checksum = aoww_core::sim::world_day::checksum(&uninterrupted);
    aoww_core::sim::save_state::save_to(&uninterrupted, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&uninterrupted), before, "writer is pure");
    let (mut resumed, _, _, _, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), checksum);
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), before);
    for hour in [1, 1, 2] {
        preflight(&mut uninterrupted, hour);
        preflight(&mut resumed, hour);
        advance_naval_navigation(&mut uninterrupted, hour);
        advance_naval_navigation(&mut resumed, hour);
        assert_eq!(aoww_core::sim::world_day::checksum(&resumed), aoww_core::sim::world_day::checksum(&uninterrupted));
        assert_eq!(aoww_core::testkit::world_bytes(&resumed), aoww_core::testkit::world_bytes(&uninterrupted));
    }
    assert!(ledger(&resumed, fleet).consumed_micro > 0);
    assert!(position(&resumed, fleet).1 > 0);
    conserved(&resumed);
    conserved(&uninterrupted);
}

fn consumed_owner(w: &World, owner: u16) -> u64 {
    w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1 && b.owner == owner).map(|b| b.consumed_micro).sum()
}
fn activity(w: &World, ship: u64) -> &NavalFuelActivity {
    w.naval.fuel_activity.iter().find(|r| r.kind == 1 && r.owner == 0 && r.id == ship).unwrap()
}
#[test]
fn naval_hull_fuel_movement_then_late_combat_upgrades_only_to_hourly_maximum() {
    let (mut w, fleet, ship, _, _, _) = fixture();
    preflight(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    assert!(position(&w, fleet).1 > 0);
    assert_eq!(ledger(&w, fleet).consumed_micro, 1_000_000);
    assert_eq!(activity(&w, ship).requested_micro, 1_000_000);
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, true);
    assert_eq!(ledger(&w, fleet).consumed_micro, 2_000_000, "combat replaces the movement maximum, not an extra full charge");
    assert_eq!(activity(&w, ship).requested_micro, 2_000_000);
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship, ship], 1, true);
    advance_naval_navigation(&mut w, 1);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    conserved(&w);
}

#[test]
fn naval_hull_fuel_shortfall_attempt_does_not_recover_old_arrears_after_same_hour_topup() {
    let (mut w, fleet, ship, _, _, _) = fixture();
    preflight(&mut w, 1);
    let b = w.logistics.unit_fuel_buffers.iter_mut().find(|b| b.branch == 1 && b.id == fleet).unwrap();
    b.lost_micro += b.stored_micro - 100_000;
    b.stored_micro = 100_000;
    advance_naval_navigation(&mut w, 1);
    assert!(position(&w, fleet).1 > 0);
    assert_eq!(ledger(&w, fleet).consumed_micro, 100_000);
    assert_eq!(activity(&w, ship).requested_micro, 1_000_000, "attempt includes unmet demand");
    // Isolated physical delivery injection, not a claim of native same-hour supply scheduling.
    let b = w.logistics.unit_fuel_buffers.iter_mut().find(|b| b.branch == 1 && b.id == fleet).unwrap();
    b.stored_micro += 2_000_000;
    b.transferred_micro += 2_000_000;
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, false);
    assert_eq!(ledger(&w, fleet).consumed_micro, 100_000, "retry cannot pay the old 900k shortfall");
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, true);
    assert_eq!(ledger(&w, fleet).consumed_micro, 1_100_000, "only newly increased combat demand is attempted");
    assert_eq!(activity(&w, ship).requested_micro, 2_000_000);
    let before = ledger(&w, fleet).clone();
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, true);
    assert_eq!(ledger(&w, fleet), &before);
    conserved(&w);
}

#[test]
fn naval_hull_fuel_paid_credit_follows_ship_through_same_hour_split_and_merge() {
    let (mut w, origin, ship, port, _, _) = fixture();
    preflight(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, true);
    let paid = consumed_owner(&w, 0);
    assert_eq!(paid, 2_000_000);
    let record = activity(&w, ship).clone();
    let split = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    assert_ne!(split, origin);
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, true);
    assert_eq!(consumed_owner(&w, 0), paid);
    assert_eq!(activity(&w, ship), &record);
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[ship], Some(origin)).unwrap();
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 1, true);
    assert_eq!(consumed_owner(&w, 0), paid);
    assert_eq!(activity(&w, ship), &record);
    assert_eq!(w.naval.fuel_activity.iter().filter(|r| r.kind == 1 && r.id == ship).count(), 1);
    conserved(&w);
}

#[test]
fn naval_hull_fuel_new_actual_gun_phase_upgrades_previously_paid_movement() {
    let (mut w, fleet, ship, _, _, zone) = fixture();
    let enemy_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[enemy_port as usize] = 2;
    Arc::make_mut(&mut st.map).adj_len_m.fill(1_000);
    let hull = Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("activity_hull").unwrap();
    hull.stats.insert("lg_attack".into(), 1.0);
    hull.stats.insert("surface_visibility".into(), 10.0);
    let d = Arc::make_mut(&mut st.defines);
    d.naval_all_activate_hours = 0;
    d.naval_search.base = 10_000.0;
    let (enemy, enemy_ship) = add_ship(&mut w, 1, enemy_port);
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == enemy).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(zone);
    preflight(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()), Some(zone));
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == enemy).unwrap()), Some(zone));
    assert_eq!(ledger(&w, fleet).consumed_micro, 1_000_000);
    assert!(w.naval.engagements.is_empty());
    w.wars.declare(0, 1);
    tick_naval_search(&mut w, 1);
    named_naval_combat_hour(&mut w, 1);
    let e = w.naval.engagements.get(&zone).expect("contact producer starts actual engagement");
    assert_eq!(e.last_hour, Some(1));
    assert!(e.participants.iter().flatten().any(|&id| id == ship));
    assert!(e.participants.iter().flatten().any(|&id| id == enemy_ship));
    assert!(e.ships.iter().any(|s| s.next_fire_hour[1] > 1), "actual light-gun scheduler accepted this new battle hour");
    assert_eq!(ledger(&w, fleet).consumed_micro, 2_000_000, "gun phase tops movement up to combat, not three base units");
    assert_eq!(activity(&w, ship).requested_micro, 2_000_000);
    let paid = consumed_owner(&w, 0);
    named_naval_combat_hour(&mut w, 1);
    assert_eq!(consumed_owner(&w, 0), paid);
    conserved(&w);
}

#[test]
fn naval_new_hull_cannot_reopen_older_paid_fleet_hour_but_equal_hour_can_pay() {
    for full_preflight in [true, false] {
        let (mut w, fleet, old_ship, port, _, _) = fixture();
        // The newcomer really meets the stocked force at its dock. An at-sea
        // target now correctly requires a voyage before sharing its fuel store.
        w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().target_zone = None;
        if full_preflight {
            preflight(&mut w, 2);
        } else {
            let reach = vec![true; w.controller.len()];
            prepare_unit_fuel_at(&mut w, 2, true, &reach);
            assert_eq!(w.logistics.unit_fuel_last_hour, None, "isolate shared buffer clocks from global full preflight");
        }
        advance_naval_navigation(&mut w, 2);
        w.event_queue.script_military_hour = Some(2);
        assert_eq!(activity(&w, old_ship).hour, 2);
        assert_eq!(ledger(&w, fleet).last_consume_hour, Some(2));
        let (_, new_ship) = add_ship(&mut w, 0, port);
        aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(0), &[new_ship], Some(fleet)).unwrap();
        assert_eq!(w.naval.runtime.ship(ShipId(new_ship)).unwrap().fleet, Some(w.naval.fleets[&fleet]));
        assert!(w.naval.fuel_activity.iter().all(|r| r.kind != 1 || r.id != new_ship));
        assert!(ledger(&w, fleet).stored_micro > 0, "new hull joins an already stocked physical store");
        let paid = consumed_owner(&w, 0);
        let claims = w.naval.fuel_activity.clone();
        let buffers = w.logistics.unit_fuel_buffers.clone();
        aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[new_ship], 1, false);
        advance_naval_navigation(&mut w, 1);
        assert_eq!(w.naval.fuel_activity, claims, "old event/navigation cannot create a missing old actor claim");
        assert_eq!(w.logistics.unit_fuel_buffers, buffers);
        assert_eq!(consumed_owner(&w, 0), paid);
        aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[new_ship], 2, false);
        assert_eq!(activity(&w, new_ship).hour, 2);
        assert_eq!(activity(&w, new_ship).requested_micro, 1_000_000);
        assert_eq!(consumed_owner(&w, 0), paid + 1_000_000, "equal current hour is not rejected as stale");
        let claims = w.naval.fuel_activity.clone();
        let buffers = w.logistics.unit_fuel_buffers.clone();
        aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[new_ship], 2, false);
        assert_eq!(w.naval.fuel_activity, claims);
        assert_eq!(w.logistics.unit_fuel_buffers, buffers);
        conserved(&w);
    }
}

#[test]
fn naval_future_refill_alone_seals_old_actor_attempt_without_a_consume_or_global_clock() {
    let (mut w, fleet, ship, _, _, _) = fixture();
    let reach = vec![true; w.controller.len()];
    prepare_unit_fuel_at(&mut w, 3, true, &reach);
    assert_eq!(w.logistics.unit_fuel_last_hour, None);
    assert_eq!(ledger(&w, fleet).last_consume_hour, None);
    assert_eq!(ledger(&w, fleet).last_refill_hour, Some(3));
    assert!(ledger(&w, fleet).stored_micro > 0);
    assert!(w.naval.fuel_activity.is_empty());
    let before = w.logistics.unit_fuel_buffers.clone();
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 2, false);
    assert_eq!(w.logistics.unit_fuel_buffers, before);
    assert!(w.naval.fuel_activity.is_empty(), "future refill alone rejects old claim before insertion");
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 3, false);
    assert_eq!(activity(&w, ship).hour, 3);
    assert_eq!(activity(&w, ship).requested_micro, 1_000_000);
    assert_eq!(ledger(&w, fleet).consumed_micro, 1_000_000);
    let before = w.logistics.unit_fuel_buffers.clone();
    let claims = w.naval.fuel_activity.clone();
    aoww_core::testkit::scenarios::settle_naval_ship_fuel_event(&mut w, &[ship], 3, false);
    assert_eq!(w.logistics.unit_fuel_buffers, before);
    assert_eq!(w.naval.fuel_activity, claims);
    conserved(&w);
}

#[test]
fn navy_fuel_consumption_factor_scales_the_fuel_a_ship_burns() {
    let (mut w, _, ship, _, _, _) = fixture();
    let instance = w.naval.runtime.ship(ShipId(ship)).unwrap().clone();
    let base = aoww_core::testkit::scenarios::naval_ship_base_fuel_hour(&w, &instance);
    assert!(base > 0.0, "the fixture hull burns fuel");
    w.countries.country_mods[0].navy_fuel_consumption = -0.25;
    assert!((aoww_core::testkit::scenarios::naval_ship_base_fuel_hour(&w, &instance) - base * 0.75).abs() < 1e-9);
    w.countries.country_mods[0].navy_fuel_consumption = 1.0;
    assert!((aoww_core::testkit::scenarios::naval_ship_base_fuel_hour(&w, &instance) - base * 2.0).abs() < 1e-9);
    w.countries.country_mods[0].navy_fuel_consumption = -3.0;
    assert_eq!(aoww_core::testkit::scenarios::naval_ship_base_fuel_hour(&w, &instance), 0.0, "never negative");
}
