//! Deferred real-identity organisation and v165 continuation checks.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::NavalMission;
use aoww_core::sim::Wars;
use aoww_core::sim::World;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::testkit::scenarios::advance_naval_chase_target;
use aoww_core::testkit::scenarios::advance_naval_chases;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_organisation;
use aoww_core::testkit::scenarios::apply_naval_organisation_damage;
use aoww_core::testkit::scenarios::begin_combat_repair_return;
use aoww_core::testkit::scenarios::begin_naval_chases;
use aoww_core::testkit::scenarios::finish_chase_combat_hour;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::naval_retreat_hour;
use aoww_core::testkit::scenarios::naval_ship_escaped_battle;
use aoww_core::testkit::scenarios::prune_naval_condition;
use aoww_core::testkit::scenarios::sea_edge_allowed;
use aoww_core::testkit::scenarios::state_naval_condition;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_navy::naval_condition::ChaseSweep;
use aoww_navy::naval_condition::ChaseVessel;
use aoww_navy::naval_condition::NavalChase;
use aoww_navy::naval_condition::chase_should_resign;
use aoww_navy::naval_condition::chase_sweeps_contact;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeSet;
use std::sync::Arc;
fn navy() -> (World, u64) {
    let (mut w, screen, _) = aoww_core::testkit::observation::navy();
    let class = w.naval.runtime.ship(ShipId(screen)).unwrap().class.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .classes
        .insert(class.clone(), aoww_core::naval_ship_catalog::ShipClass { name: class, max_organisation: 35.0, ..Default::default() });
    (w, screen)
}
#[test]
fn naval_organisation_actual_hp_converts_by_native_org_str_ratio_and_recovers_once_per_hour() {
    let (mut w, ship) = navy();
    assert_eq!(aoww_core::sim::naval_condition::naval_ship_organisation(&w, ship), Some((35.0, 35.0)));
    apply_naval_organisation_damage(&mut w, &[(ship, 6.0)], 24, false);
    assert_eq!(aoww_core::sim::naval_condition::naval_ship_organisation(&w, ship), Some((25.0, 35.0)));
    advance_naval_organisation(&mut w, 25);
    assert!((aoww_core::sim::naval_condition::naval_ship_organisation(&w, ship).unwrap().0 - 25.2).abs() < 1e-5);
    let before = w.naval.condition_runtime.clone();
    advance_naval_organisation(&mut w, 25);
    assert_eq!(w.naval.condition_runtime, before);
    let path = aoww_core::testkit::TempSave::new("v165-org");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.naval.condition_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    advance_naval_organisation(&mut w, 26);
    advance_naval_organisation(&mut restored, 26);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
}
#[test]
fn final_hour_loss_is_pruned_before_the_same_day_save() {
    use aoww_core::naval_ship_runtime::SinkRequest;
    let (mut w, ship) = navy();
    apply_naval_organisation_damage(&mut w, &[(ship, 6.0)], 23, false);
    advance_naval_organisation(&mut w, 23);
    assert!(w.naval.condition_runtime.ships.iter().any(|row| row.ship == ship));
    let fleet = w.naval.runtime.ship(ShipId(ship)).unwrap().fleet.unwrap();
    assert!(w.naval.navigation_runtime.fleets.iter().any(|row| row.fleet == fleet.0));
    w.naval.runtime.mark_sunk(&[SinkRequest { ship: ShipId(ship), by: None }], w.day).unwrap();
    let mut invalid = Bin::writer();
    state_naval_condition(&mut w, &mut invalid);
    assert!(invalid.is_err(), "the validator must reject a stale entry");

    aoww_core::testkit::scenarios::reconcile_forces(&mut w);
    assert!(!w.naval.condition_runtime.ships.iter().any(|row| row.ship == ship));
    assert!(!w.naval.navigation_runtime.fleets.iter().any(|row| row.fleet == fleet.0));
    let mut b = Bin::writer();
    state_naval_condition(&mut w, &mut b);
    let mut reader = Bin::reader(b.written().unwrap());
    let mut resumed = w.clone();
    resumed.naval.condition_runtime = Default::default();
    state_naval_condition(&mut resumed, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(w.naval.condition_runtime, resumed.naval.condition_runtime);
}

#[test]
fn naval_retreat_user_org_threshold_native_minimum_chance_and_real_repair_route() {
    let (mut w, ship) = navy();
    apply_naval_organisation_damage(&mut w, &[(ship, 18.0)], 24, false);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.naval_condition.retreat_chance = 1.0;
    d.naval_condition.escape_base = 24.0;
    let instance = w.naval.runtime.ship(ShipId(ship)).unwrap();
    let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap();
    let combat = aoww_core::naval_ship_combat::CombatShip::from_design(instance, &w.st.naval_catalog, design);
    let sides = [vec![combat], vec![]];
    let empty = BTreeSet::new();
    assert!(naval_retreat_hour(&mut w, 31, 0, 24, &sides, [&empty, &empty]).is_empty());
    assert!(naval_retreat_hour(&mut w, 32, 0, 24, &sides, [&empty, &empty]).contains(&ShipId(ship)));
    assert!(w.naval.runtime.ship(ShipId(ship)).unwrap().fleet.is_none());
    let voyage = &w.naval.repair_returns[&ship];
    assert!(!voyage.route.is_empty());
    assert_eq!(voyage.started_hour, 32);
    assert!(naval_ship_escaped_battle(&w, ship, 0, 24));
    assert!(!naval_ship_escaped_battle(&w, ship, 0, 33));
}

#[test]
fn dormant_chase_actor_preserves_independent_weapon_clocks_and_rejects_forged_identity() {
    let (mut w, chaser, target) = aoww_core::testkit::observation::navy();
    let p = w.naval.runtime.ship(ShipId(chaser)).unwrap().home_port.unwrap();
    // A chase target is an actual escaped, detached hull, not another fleet
    // member with only a fabricated chase reference.
    assert!(begin_combat_repair_return(&mut w, target, 32));
    let clock = aoww_core::naval_ship_combat::NavalEngagement {
        zone: 0,
        started_hour: 24,
        last_hour: Some(32),
        positioning_join_work: [0; 2],
        participants: [vec![chaser], vec![target]],
        ships: vec![aoww_core::naval_ship_combat::ShipEngagementState {
            ship: chaser,
            next_fire_hour: [33, 33, 36, 33],
            shot_work: [1, 2, 3, 4],
            ..Default::default()
        }],
    };
    w.naval.condition_runtime.last_hour = Some(32);
    w.naval.condition_runtime.chases.push(NavalChase {
        target,
        started_hour: 32,
        last_hour: Some(32),
        chasers: vec![ChaseVessel { ship: chaser, route: vec![p], leg: 0, progress_mm: 0 }],
        clock,
        previous_gap_mm: Some(1000),
    });
    let mut b = Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    state_naval_condition(&mut w, &mut b);
    let bytes = b.written().unwrap();
    let expected = w.naval.condition_runtime.clone();
    let mut resumed = w.clone();
    resumed.naval.condition_runtime = Default::default();
    let mut b = Bin::reader(bytes);
    b.header(&mut aoww_core::save::Header::default());
    state_naval_condition(&mut resumed, &mut b);
    assert!(!b.is_err());
    assert_eq!(resumed.naval.condition_runtime, expected);
    assert_eq!(resumed.naval.condition_runtime.chases[0].clock.ships[0].next_fire_hour, [33, 33, 36, 33]);
    // The active edge may have to finish before returning via its origin.
    // The replan itself must stay simple, including when reading a save.
    let sea = *w.st.map.neighbors(p as usize).iter().find(|&&id| w.st.map.defs[id as usize].kind == ProvKind::Sea).unwrap();
    let cursor = &mut resumed.naval.condition_runtime.chases[0].chasers[0];
    cursor.route = vec![p, sea, p];
    cursor.progress_mm = 1;
    let mut entered = Bin::writer();
    entered.header(&mut aoww_core::save::Header::default());
    state_naval_condition(&mut resumed, &mut entered);
    let mut reader = Bin::reader(entered.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    let mut restored = w.clone();
    state_naval_condition(&mut restored, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(restored.naval.condition_runtime, resumed.naval.condition_runtime);
    for (route, leg, progress) in
        [(vec![p, sea, p], 0, 0), (vec![p, sea, p, sea], 0, 1), (vec![p, sea, p], 1, 1), (vec![p, sea, p], 0, u64::MAX)]
    {
        let cursor = &mut restored.naval.condition_runtime.chases[0].chasers[0];
        cursor.route = route;
        cursor.leg = leg;
        cursor.progress_mm = progress;
        let mut bad = Bin::writer();
        state_naval_condition(&mut restored, &mut bad);
        assert!(bad.written().is_err());
    }
    resumed.naval.condition_runtime.chases[0].target = u64::MAX;
    let mut bad = Bin::writer();
    state_naval_condition(&mut resumed, &mut bad);
    assert!(bad.written().is_err());
    w.wars = Wars::new(w.st.n_countries);
    prune_naval_condition(&mut w);
    assert!(w.naval.condition_runtime.chases.is_empty());
}

#[test]
fn movement_only_pursuit_decays_once_and_rejects_stale_hour_retries() {
    let (mut w, chaser, target) = aoww_core::testkit::observation::navy();
    let port = w.naval.runtime.ship(ShipId(chaser)).unwrap().home_port.unwrap();
    let destination = w.naval.runtime.ship(ShipId(target)).unwrap().home_port.unwrap();
    let voyage = aoww_core::sim::naval_repair_return::NavalRepairReturn {
        ship: target,
        owner: 1,
        started_hour: 32,
        route: vec![destination],
        observed_hp: 1000.0,
        ..Default::default()
    };
    w.naval.condition_runtime.last_hour = Some(32);
    w.naval.condition_runtime.chases.push(NavalChase {
        target,
        started_hour: 32,
        last_hour: Some(32),
        chasers: vec![ChaseVessel { ship: chaser, route: vec![port], ..Default::default() }],
        clock: aoww_core::naval_ship_combat::NavalEngagement {
            zone: 0,
            started_hour: 24,
            last_hour: Some(32),
            positioning_join_work: [70_000, 180_000],
            participants: [vec![chaser], vec![target]],
            ..Default::default()
        },
        previous_gap_mm: None,
    });
    // A target stationary at a physical land port cannot create the sea-edge
    // contact required for pursuit fire. The chaser still spends movement hours.
    assert_eq!(w.st.map.defs[destination as usize].kind, ProvKind::Land);
    advance_naval_chase_target(&mut w, 33, &voyage, 0);
    assert!(w.naval.condition_runtime.pending_contacts.is_empty());
    assert_eq!(w.naval.condition_runtime.chases[0].clock.positioning_join_work, [20_000, 130_000]);
    let snapshot = w.naval.condition_runtime.clone();
    advance_naval_chase_target(&mut w, 33, &voyage, 0);
    advance_naval_chase_target(&mut w, 32, &voyage, 0);
    assert_eq!(w.naval.condition_runtime, snapshot);
    advance_naval_chase_target(&mut w, 35, &voyage, 0);
    assert!(w.naval.condition_runtime.pending_contacts.is_empty());
    assert_eq!(w.naval.condition_runtime.chases[0].clock.positioning_join_work, [0, 30_000]);
    assert_eq!(w.naval.condition_runtime.chases[0].clock.last_hour, Some(35));
}

#[test]
fn positive_pursuit_pays_after_stationary_ordinary_navigation_and_retries_once() {
    for mission in [NavalMission::Hold, NavalMission::StrikeForce] {
        let (mut w, chaser, target) = aoww_core::testkit::observation::navy();
        // The design cache keys immutable catalogs by the address of Static.
        w.st = std::sync::Arc::new((*w.st).clone());
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
            .hulls
            .get_mut("search_screen")
            .unwrap()
            .stats
            .insert("fuel_consumption".into(), 10.0);
        let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing;
        rules.navy_hold_mission_movement_cost = 0.375;
        rules.navy_mission_fuel_costs[2] = 0.625;
        rules.navy_on_base_fuel_cost = 0.0;
        let factor = if mission == NavalMission::Hold { 0.375 } else { 0.625 };
        let instance = w.naval.runtime.ship(ShipId(chaser)).unwrap().clone();
        let runtime = instance.fleet.unwrap();
        let port = instance.home_port.unwrap();
        let engine = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
        let destination = w.naval.runtime.ship(ShipId(target)).unwrap().home_port.unwrap();
        assert!(aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
        // This is an initial physical-position setup, not a payment prediction.
        // The independent chase cursor starts at that same real port and must
        // cross a genuine map edge after ordinary navigation excludes it.
        let row = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime.0).unwrap();
        row.route = vec![port];
        row.leg = 0;
        row.progress_mm = 0;
        row.last_hour = 32;
        row.destination_zone = None;
        let fleet = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == engine).unwrap();
        fleet.mission = mission;
        fleet.target_zone = None;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).adj_len_m.fill(100_000);
        w.day = 1;
        w.event_queue.script_military_hour = Some(33);
        w.logistics.unit_fuel_buffers.clear();
        w.naval.fuel_activity.clear();
        w.logistics.unit_fuel_last_hour = None;
        w.pools.max_fuel.fill(100_000);
        w.pools.fuel.fill(100_000);
        w.air.fuel_carry.fill(0);
        w.supply.fill(1000);
        w.logistics.supply_demand.fill(0);
        w.logistics.supply_ratio.fill(1000);
        // Refill while truly docked BEFORE assigning the independent chase.
        // A pursuing actor cannot borrow its fleet's stationary port cursor
        // as evidence of being docked, even before its first positive sweep.
        let reachable = vec![true; w.controller.len()];
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 33, &reachable);
        let voyage = aoww_core::sim::naval_repair_return::NavalRepairReturn {
            ship: target,
            owner: 1,
            started_hour: 32,
            route: vec![destination],
            observed_hp: 1000.0,
            ..Default::default()
        };
        w.naval.condition_runtime.last_hour = Some(32);
        w.naval.condition_runtime.chases.push(NavalChase {
            target,
            started_hour: 32,
            last_hour: Some(32),
            chasers: vec![ChaseVessel { ship: chaser, route: vec![port], ..Default::default() }],
            clock: aoww_core::naval_ship_combat::NavalEngagement {
                zone: 0,
                started_hour: 24,
                last_hour: Some(32),
                participants: [vec![chaser], vec![target]],
                ..Default::default()
            },
            previous_gap_mm: None,
        });
        let oil = |world: &World| {
            world.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == 0 && b.id == engine).unwrap().clone()
        };
        let before = oil(&w);
        let base = aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
            &w,
            w.naval.fleet_registry.fleets.iter().find(|f| f.id == engine).unwrap(),
        );
        let expected = (base * factor * 1_000_000.0).round() as u64;
        assert!(expected > 0 && before.stored_micro >= expected, "real supplied fleet oil must fund this pursuit");
        advance_naval_navigation(&mut w, 33);
        let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0).unwrap();
        assert_eq!((row.province(), row.progress_mm, row.last_hour), (Some(port), 0, 33));
        assert_eq!(oil(&w).consumed_micro, before.consumed_micro, "ordinary navigation did not move the chasing hull");
        assert_eq!(w.naval.fuel_activity.iter().find(|r| r.kind == 1 && r.owner == 0 && r.id == chaser).unwrap().requested_micro, 0);
        advance_naval_chase_target(&mut w, 33, &voyage, 0);
        let cursor = &w.naval.condition_runtime.chases[0].chasers[0];
        assert!(cursor.leg > 0 || cursor.progress_mm > 0, "actual pursuit traversed a positive part of a real map edge");
        assert!(w.naval.condition_runtime.pending_contacts.is_empty(), "stationary land target cannot create a sea gun contact");
        let paid = oil(&w);
        assert_eq!(paid.consumed_micro - before.consumed_micro, expected);
        assert_eq!(before.stored_micro - paid.stored_micro, expected);
        assert_eq!(w.naval.fuel_activity.iter().find(|r| r.kind == 1 && r.owner == 0 && r.id == chaser).unwrap().requested_micro, expected);
        let buffers = w.logistics.unit_fuel_buffers.clone();
        let claims = w.naval.fuel_activity.clone();
        let pursuit = w.naval.condition_runtime.clone();
        advance_naval_chase_target(&mut w, 33, &voyage, 0);
        advance_naval_chase_target(&mut w, 32, &voyage, 0);
        advance_naval_navigation(&mut w, 33);
        assert_eq!(w.logistics.unit_fuel_buffers, buffers);
        assert_eq!(w.naval.fuel_activity, claims);
        assert_eq!(w.naval.condition_runtime, pursuit);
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
}

#[test]
fn chase_continuous_crossing_requires_same_edge_and_same_time_not_endpoint_overlap() {
    let a = ChaseSweep { a: 1, b: 2, p0: 0.0, p1: 90.0, t0: 0.0, t1: 1.0, length: 100.0 };
    let b = ChaseSweep { a: 1, b: 2, p0: 40.0, p1: 60.0, t0: 0.0, t1: 1.0, length: 100.0 };
    assert!(chase_sweeps_contact(&a, &b), "overtaking occurs between hourly endpoints");
    let reverse = ChaseSweep { a: 2, b: 1, p0: 0.0, p1: 90.0, ..a };
    assert!(chase_sweeps_contact(&a, &reverse), "head-on encounter occurs on the same physical edge");
    let different = ChaseSweep { a: 1, b: 3, ..b };
    assert!(!chase_sweeps_contact(&a, &different));
    let early = ChaseSweep { t0: 0.0, t1: 0.2, ..a };
    let late = ChaseSweep { t0: 0.8, t1: 1.0, ..b };
    assert!(!chase_sweeps_contact(&early, &late), "passing the same location at different times is not contact");
}

#[test]
fn chase_resignation_seven_eight_nine_hours_equal_speed_and_small_advantage() {
    assert!(!chase_should_resign(7, 8, Some(10), Some(10), 30.0, 30.0));
    assert!(chase_should_resign(8, 8, Some(10), Some(10), 30.0, 30.0));
    assert!(chase_should_resign(9, 8, Some(10), Some(11), 29.0, 30.0));
    assert!(!chase_should_resign(8, 8, Some(10), Some(9), 30.0, 30.0));
    assert!(!chase_should_resign(9, 8, Some(10), Some(10), 30.000001, 30.0));
    assert!(!chase_should_resign(8, 8, None, None, 30.0, 30.0), "unknown distance cannot prove ordinary resignation");
}

#[test]
fn resignation_contact_keeps_fuel_payer_until_guns_and_mined_target_releases_without_combat_charge() {
    use aoww_core::naval_ship_combat::CombatShip;
    use aoww_core::naval_ship_combat::NavalEngagement;
    use aoww_core::naval_ship_combat::ShipEngagementState;
    let (mut w, chaser, target) = aoww_core::testkit::observation::navy();
    // The design cache keys immutable catalogs by the address of Static.
    w.st = std::sync::Arc::new((*w.st).clone());
    let hull = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("search_screen").unwrap();
    hull.stats.insert("fuel_consumption".into(), 10.0);
    hull.stats.insert("sub_detection".into(), 1_000_000.0);
    let rules = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    rules.naval_base_hit = 1.0;
    rules.naval_min_hit = 1.0;
    assert_eq!(rules.naval_condition.chase_resign_hours, 8);
    assert_eq!(rules.supply_routing.navy_hold_mission_movement_cost, 1.0);
    assert_eq!(rules.supply_routing.navy_combat_fuel_cost, 2.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).adj_len_m.fill(100_000);
    let destination = w.naval.runtime.ship(ShipId(target)).unwrap().home_port.unwrap();
    // A real sea-to-port route with a sea/sea first edge permits a continuous
    // crossing, while the target waits one millimetre ahead on that same edge.
    let route = (0..w.st.map.num_provinces())
        .filter(|&p| w.st.map.defs[p].kind == ProvKind::Sea)
        .filter_map(|p| {
            aoww_core::sea_route::find_navigation(&w.st.map, p as u32, &[destination], |a, b| {
                sea_edge_allowed(&w, CountryId(0), a, b, true)
            })
        })
        .find(|r| r.provinces.len() >= 3 && w.st.map.defs[r.provinces[1] as usize].kind == ProvKind::Sea)
        .expect("coastal fixture has a real sea/sea approach to the target port")
        .provinces;
    let sea = route[0];
    let runtime = w.naval.runtime.ship(ShipId(chaser)).unwrap().fleet.unwrap();
    let engine = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
    let port = w.naval.runtime.ship(ShipId(chaser)).unwrap().home_port.unwrap();
    assert!(aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    *w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime.0).unwrap() =
        aoww_navy::naval_navigation::FleetNavigation { fleet: runtime.0, owner: 0, last_hour: 39, route: vec![sea], ..Default::default() };
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == engine).unwrap();
    f.mission = NavalMission::Hold;
    f.target_zone = None;
    w.day = 1;
    w.event_queue.script_military_hour = Some(40);
    w.logistics.unit_fuel_buffers.clear();
    w.naval.fuel_activity.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.fuel.fill(100_000);
    w.pools.max_fuel.fill(100_000);
    w.air.fuel_carry.fill(0);
    w.supply.fill(1000);
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_ratio.fill(1000);
    let reach = vec![true; w.controller.len()];
    // Fund this isolated pursuit fixture at an actual dock before the sea
    // cursor is installed. The later sea-hour preflight cannot remote-refill.
    let sea_cursor = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0).unwrap().clone();
    let dock = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime.0).unwrap();
    dock.route = vec![port];
    dock.progress_mm = 0;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 39, &reach);
    *w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime.0).unwrap() = sea_cursor;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour_with_reach(&mut w, 40, &reach);
    let oil =
        |world: &World| world.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == 0 && b.id == engine).unwrap().clone();
    let base = aoww_core::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(
        &w,
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == engine).unwrap(),
    );
    let movement = (base * 1_000_000.0).round() as u64;
    let combat = (base * 2.0 * 1_000_000.0).round() as u64;
    assert!(movement > 0 && oil(&w).stored_micro >= combat, "actual port supply funds both activity levels");
    let initial = oil(&w).consumed_micro;
    let sides = [chaser, target].map(|id| {
        let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
        vec![CombatShip::from_design(
            ship,
            &w.st.naval_catalog,
            aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).unwrap(),
        )]
    });
    w.naval
        .runtime
        .apply_transfer(&aoww_core::naval_ship_runtime::TransferPlan {
            owner: 1,
            steps: vec![aoww_core::naval_ship_runtime::TransferStep::ToReserve { ship: ShipId(target) }],
        })
        .unwrap();
    w.naval.repair_returns.insert(
        target,
        aoww_core::sim::naval_repair_return::NavalRepairReturn {
            ship: target,
            owner: 1,
            started_hour: 32,
            route,
            progress_mm: 1,
            observed_hp: 1000.0,
            ..Default::default()
        },
    );
    let mut clock = NavalEngagement {
        zone: 0,
        started_hour: 24,
        last_hour: Some(32),
        participants: [vec![chaser], vec![target]],
        ships: [chaser, target].map(|ship| ShipEngagementState { ship, ..Default::default() }).to_vec(),
        ..Default::default()
    };
    begin_naval_chases(&mut w, 32, &BTreeSet::from([ShipId(target)]), &sides, &mut clock);
    let chase = &mut w.naval.condition_runtime.chases[0];
    chase.last_hour = Some(39);
    chase.clock.last_hour = Some(39);
    chase.previous_gap_mm = Some(0);
    advance_naval_navigation(&mut w, 40);
    assert_eq!(oil(&w).consumed_micro, initial, "stationary ordinary pass is only a zero-demand receipt");
    let voyage = w.naval.repair_returns[&target].clone();
    advance_naval_chase_target(&mut w, 40, &voyage, 0);
    assert!(w.naval.condition_runtime.chases.is_empty(), "native eight-hour non-improving pursuit resigns");
    assert_eq!(w.naval.condition_runtime.pending_contacts.len(), 1);
    assert!(w.naval.condition_runtime.pending_contacts[0].release_after_contact);
    assert!(w.naval.condition_runtime.pending_contacts[0].chase.chasers[0].progress_mm > 1, "real positive sweep crossed the target");
    assert_eq!(w.naval.runtime.ship(ShipId(chaser)).unwrap().fleet, Some(runtime), "pending gun step retains the paying fleet");
    assert_eq!(oil(&w).consumed_micro - initial, movement);
    let mut mined = w.clone();
    let counts = named_counts(&mined);
    mined.naval.runtime.apply_combat_outcomes(&[(ShipId(target), 0.0)], mined.day).unwrap();
    synchronize_naval_counts(&mut mined, &counts);
    finish_chase_combat_hour(&mut mined, 40);
    assert!(mined.naval.battles.is_empty());
    assert!(mined.naval.condition_runtime.pending_contacts.is_empty());
    assert_eq!(oil(&mined).consumed_micro - initial, movement, "mined-away target cannot create combat demand");
    assert!(mined.naval.runtime.ship(ShipId(chaser)).unwrap().fleet.is_none());
    assert_eq!(
        mined.naval.repair_returns[&chaser].phase,
        VoyagePhase::Returning,
        "survivor still physically returns after the cancelled contact"
    );
    finish_chase_combat_hour(&mut w, 40);
    assert_eq!(w.naval.battles.len(), 1, "actual accepted gun phase settles before resignation release");
    assert_eq!(oil(&w).consumed_micro - initial, combat, "late combat pays only the remaining movement-to-combat difference");
    assert!(w.naval.runtime.ship(ShipId(chaser)).unwrap().fleet.is_none());
    assert_eq!(w.naval.repair_returns[&chaser].phase, VoyagePhase::Returning);
    for world in [&mut w, &mut mined] {
        let paid = world.logistics.unit_fuel_buffers.clone();
        let claims = world.naval.fuel_activity.clone();
        finish_chase_combat_hour(world, 40);
        advance_naval_chases(world, 40);
        assert_eq!(world.logistics.unit_fuel_buffers, paid);
        assert_eq!(world.naval.fuel_activity, claims);
        for b in &world.logistics.unit_fuel_buffers {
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
}

#[test]
fn navy_org_factor_scales_the_maximum_organisation_of_the_ships_of_the_country() {
    let (mut w, ship) = navy();
    let owner = w.naval.runtime.ship(ShipId(ship)).unwrap().owner as usize;
    assert_eq!(aoww_core::sim::naval_condition::naval_ship_organisation(&w, ship), Some((35.0, 35.0)));
    w.countries.country_mods[owner].navy_org = 0.2;
    let (_, max) = aoww_core::sim::naval_condition::naval_ship_organisation(&w, ship).unwrap();
    assert!((max - 42.0).abs() < 1e-4, "35 organisation at +20% is 42");
    w.countries.country_mods[owner].navy_org = -2.0;
    assert_eq!(
        aoww_core::sim::naval_condition::naval_ship_organisation(&w, ship),
        None,
        "a ship with no organisation left has none to report"
    );
}

#[test]
fn role_defence_factors_add_to_the_defence_of_ships_of_that_role() {
    let (mut w, ship) = navy();
    let owner = w.naval.runtime.ship(ShipId(ship)).unwrap().owner as usize;
    let defence = |w: &World| {
        let instance = w.naval.runtime.ship(ShipId(ship)).unwrap();
        let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, instance).unwrap();
        let mut combat = aoww_core::naval_ship_combat::CombatShip::from_design(instance, &w.st.naval_catalog, design);
        naval_country_modifiers(w, &mut combat);
        combat.defense_factor
    };
    let plain = defence(&w);
    let mods = &mut w.countries.country_mods[owner];
    (mods.navy_capital_defence, mods.navy_screen_defence, mods.navy_submarine_defence) = (0.25, 0.25, 0.25);
    let with = defence(&w);
    let role_applies = (with - plain - 0.25).abs() < 1e-6;
    let other_role = (with - plain).abs() < 1e-6;
    assert!(role_applies || other_role, "a ship gets its own role's factor or none, never another's");
    assert!(role_applies, "this fixture's ship has a combat role, so its own factor applies");
}

#[test]
fn naval_retreat_modifiers_scale_chance_and_speed() {
    let (mut w, ship) = navy();
    let owner = w.naval.runtime.ship(ShipId(ship)).unwrap().owner as usize;
    apply_naval_organisation_damage(&mut w, &[(ship, 18.0)], 24, false);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.naval_condition.retreat_chance = 1.0;
    d.naval_condition.escape_base = 6.0;
    let instance = w.naval.runtime.ship(ShipId(ship)).unwrap();
    let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap();
    let combat = aoww_core::naval_ship_combat::CombatShip::from_design(instance, &w.st.naval_catalog, design);
    let sides = [vec![combat], vec![]];
    let empty = BTreeSet::new();

    // 1. With -100% chance modifier, retreat never succeeds.
    let mut w_no_retreat = w.clone();
    w_no_retreat.countries.country_mods[owner].naval_retreat_chance = -1.0;
    assert!(naval_retreat_hour(&mut w_no_retreat, 32, 0, 24, &sides, [&empty, &empty]).is_empty());

    // 2. Normal speed at hour 32 accumulates some escape progress but does not escape.
    let mut w_normal = w.clone();
    assert!(naval_retreat_hour(&mut w_normal, 32, 0, 24, &sides, [&empty, &empty]).is_empty());

    // 3. With +300% speed modifier, it accumulates enough in hour 32 to escape immediately.
    let mut w_fast = w.clone();
    w_fast.countries.country_mods[owner].naval_retreat_speed = 3.0;
    assert!(naval_retreat_hour(&mut w_fast, 32, 0, 24, &sides, [&empty, &empty]).contains(&ShipId(ship)));
}

#[test]
fn convoy_retreat_speed_scales_other_ship_retreat() {
    let (mut w, ship) = navy();
    let owner = w.naval.runtime.ship(ShipId(ship)).unwrap().owner as usize;
    apply_naval_organisation_damage(&mut w, &[(ship, 18.0)], 24, false);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.naval_condition.retreat_chance = 1.0;
    d.naval_condition.escape_base = 6.0;
    d.naval_condition.escape_speed = 0.0;

    let instance = w.naval.runtime.ship(ShipId(ship)).unwrap();
    let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap();
    let mut combat = aoww_core::naval_ship_combat::CombatShip::from_design(instance, &w.st.naval_catalog, design);
    combat.role = aoww_core::naval_ship_catalog::ShipRole::Other;
    let sides = [vec![combat], vec![]];
    let empty = BTreeSet::new();

    let mut w_normal = w.clone();
    assert!(naval_retreat_hour(&mut w_normal, 32, 0, 24, &sides, [&empty, &empty]).is_empty());

    let mut w_fast = w.clone();
    w_fast.countries.country_mods[owner].convoy_retreat_speed = 3.0;
    assert!(naval_retreat_hour(&mut w_fast, 32, 0, 24, &sides, [&empty, &empty]).contains(&ShipId(ship)));
}

#[test]
fn parallel_pursuit_matches_single_ship_motion_and_ordered_receipts() {
    let (mut seed, first, target) = aoww_core::testkit::observation::navy();
    let ship = seed.naval.runtime.ship(ShipId(first)).unwrap().clone();
    let port = ship.home_port.unwrap();
    let destination = seed.naval.runtime.ship(ShipId(target)).unwrap().home_port.unwrap();
    let voyage = aoww_core::sim::naval_repair_return::NavalRepairReturn {
        ship: target,
        owner: 1,
        started_hour: 32,
        route: vec![destination],
        observed_hp: 1000.0,
        ..Default::default()
    };
    Arc::make_mut(&mut Arc::make_mut(&mut seed.st).map).adj_len_m.fill(100_000);
    let mut ids = vec![first];
    let counts = named_counts(&seed);
    for i in 1..97 {
        let id = seed
            .naval
            .runtime
            .register(aoww_core::naval_ship_runtime::ShipDraft {
                owner: ship.owner,
                class: ship.class.clone(),
                role: ship.role,
                hull: ship.hull.clone(),
                variant: ship.variant.clone(),
                name: format!("pursuit {i}"),
                fleet: ship.fleet,
                home_port: ship.home_port,
                hp: ship.hp,
                hp_max: ship.hp_max,
                experience: 0.0,
                pride: false,
            })
            .unwrap();
        ids.push(id.0);
    }
    synchronize_naval_counts(&mut seed, &counts);
    let run = |size, workers| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        let mut w = seed.clone();
        let mut chasers: Vec<_> =
            ids.iter().take(size).map(|&id| ChaseVessel { ship: id, route: vec![port], ..Default::default() }).collect();
        // A missing actor must not shift the remaining work onto a different ship.
        chasers.insert(1, ChaseVessel { ship: u64::MAX, ..Default::default() });
        w.naval.condition_runtime.chases.push(NavalChase {
            target,
            started_hour: 32,
            last_hour: Some(32),
            chasers,
            clock: aoww_core::naval_ship_combat::NavalEngagement {
                zone: 0,
                started_hour: 24,
                last_hour: Some(32),
                participants: [ids.iter().copied().take(size).collect(), vec![target]],
                ..Default::default()
            },
            previous_gap_mm: None,
        });
        pool.install(|| advance_naval_chase_target(&mut w, 33, &voyage, 0));
        (w.naval.condition_runtime, w.naval.mine_runtime.voyages, w.naval.fuel_activity, w.logistics.unit_fuel_buffers)
    };
    let single = run(1, 1);
    let reference = run(ids.len(), 1);
    let actors = &reference.0.chases[0].chasers;
    let cursor = &single.0.chases[0].chasers[0];
    assert!(cursor.progress_mm > 0);
    assert_eq!(actors.len(), ids.len());
    for (actor, id) in actors.iter().zip(&ids) {
        assert_eq!(actor.ship, *id);
        assert_eq!((&actor.route, actor.progress_mm, actor.leg), (&cursor.route, cursor.progress_mm, cursor.leg));
    }
    assert!(!reference.1.is_empty());
    assert_eq!(run(ids.len(), 8), reference);
}
