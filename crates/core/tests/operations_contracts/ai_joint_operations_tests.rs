use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::sim::test_planners::SeaPriority;
use std::collections::BTreeMap;

use aoww_core::sim::ArmyCommand;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::WarMode;
use aoww_core::sim::test_planners::ai_airborne_strategy;
use aoww_core::sim::test_planners::ai_joint_air_base_load;
use aoww_core::sim::test_planners::ai_joint_air_corridor;
use aoww_core::sim::test_planners::ai_joint_air_orders;
use aoww_core::sim::test_planners::ai_joint_air_priorities;
use aoww_core::sim::test_planners::ai_joint_airport_available;
use aoww_core::sim::test_planners::ai_joint_fleet_available;
use aoww_core::sim::test_planners::ai_joint_fleet_route;
use aoww_core::sim::test_planners::ai_joint_naval_orders;
use aoww_core::sim::test_planners::ai_joint_operations;
use aoww_core::sim::test_planners::ai_joint_partners;
use aoww_core::testkit::contracts::apply_army;
use aoww_core::testkit::contracts::flies_from_host;
use aoww_core::testkit::contracts::update_naval_operations;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::aircraft_coverage_fraction;
use aoww_core::testkit::scenarios::aircraft_sorties_at;
use aoww_core::testkit::scenarios::convoy_route;
use aoww_core::testkit::scenarios::invasion_sea_control;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::steps::new_wing;
use std::sync::Arc;

fn navy() -> World {
    let mut w = aoww_core::testkit::fleet::hourly_navy();
    w.session.human_country = None;
    w.production.production_manual.fill(false);
    w.training_state.recruit_manual.fill(false);
    w.focus.manual.fill(false);
    w.production.build_manual.fill(false);
    w.research.tech_manual.fill(false);
    w
}

#[test]
fn ai_strategy_joint_naval_orders_are_physical_idempotent_and_player_safe() {
    let mut w = navy();
    for fleet in &mut w.naval.fleet_registry.fleets {
        fleet.mission = NavalMission::Hold;
    }
    let before: Vec<_> = w.naval.runtime.active_ships().map(|s| (s.id, s.owner, s.hp, s.fleet)).collect();
    ai_joint_operations(&mut w);
    assert!(
        w.naval
            .fleet_registry
            .fleets
            .iter()
            .filter(|f| f.owner == 0)
            .any(|f| f.mission == NavalMission::Patrol && f.target_zone == Some(0))
    );
    assert_eq!(w.naval.runtime.active_ships().map(|s| (s.id, s.owner, s.hp, s.fleet)).collect::<Vec<_>>(), before);
    let bytes = aoww_core::testkit::world_bytes(&w);
    ai_joint_operations(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "repeated tasking cannot restart orders or spend fuel");
    w.session.human_country = Some(0);
    let fleet = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap();
    fleet.mission = NavalMission::Hold;
    let owned = fleet.clone();
    ai_joint_operations(&mut w);
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == owned.id).unwrap(), &owned);
}

#[test]
fn ai_strategy_joint_named_fleet_destination_never_grants_early_supremacy() {
    let mut w = navy();
    w.naval.navigation_runtime.fleets.clear();
    let from = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().base_prov;
    let to = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().base_prov;
    let route = convoy_route(&w, CountryId(0), &[from], &[to], true).unwrap();
    assert!(!invasion_sea_control(&w, CountryId(0), &route), "orders have no physical arrival evidence");
    update_naval_operations(&mut w, false);
    assert!(w.war.zones.naval_presence.iter().all(|p| p.iter().all(|&n| n == 0)));
    let enemy = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 1).unwrap();
    enemy.mission = NavalMission::Hold;
    advance_naval_navigation(&mut w, 24);
    advance_naval_navigation(&mut w, 48);
    assert!(invasion_sea_control(&w, CountryId(0), &route), "only the real arrival supplies launch control");
    update_naval_operations(&mut w, false);
    assert!(w.war.zones.naval_presence[0][0] > 0);
}

#[test]
fn ai_strategy_joint_busy_hulls_and_closed_routes_are_never_retasked() {
    let mut w = navy();
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().clone();
    assert!(ai_joint_fleet_available(&w, &fleet));
    assert!(!ai_joint_fleet_route(&w, &fleet, u16::MAX));
    let ship = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().id;
    w.naval.runtime.set_dockyard_unavailable(0, ship, true).unwrap();
    assert!(!ai_joint_fleet_available(&w, &fleet));
    assert!(
        ai_joint_naval_orders(&w, CountryId(0), &BTreeMap::from([(0, SeaPriority { operation: 300, ..Default::default() })])).is_empty()
    );
}

#[test]
fn ai_strategy_joint_fighter_support_uses_legal_orders_and_preserves_aircraft() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let wing = w.air.wings.iter_mut().find(|w| w.owner == 0 && w.wing_type == AirWingType::Fighter).unwrap();
    let zone = wing.target_zone.unwrap();
    let id = wing.id;
    wing.mission = AirMission::None;
    let count = w.pools.fighters.clone();
    let mut base_load = ai_joint_air_base_load(&w);
    let orders = ai_joint_air_orders(&w, CountryId(0), &BTreeMap::from([(zone, 500)]), &mut base_load);
    assert!(orders.iter().any(|c| matches!(c,Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {wing_id,mission:AirMission::AirSuperiority,..}) if *wing_id==id)));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &orders);
    let active = w.air.wings.iter().find(|w| w.id == id).unwrap();
    assert_eq!(active.mission, AirMission::AirSuperiority);
    assert_eq!(active.target_zone, Some(zone));
    assert_eq!(w.pools.fighters, count);
    assert!(aoww_core::sim::air_operations::air_mission_order_error(&w, CountryId(0), id, active.mission, Some(zone)).is_none());
}

#[test]
fn ai_strategy_joint_wing_keeps_a_young_region_while_the_plan_still_wants_it() {
    use aoww_sim_ai::ai_joint_operations::air_wing_keeps_region;
    assert!(air_wing_keeps_region(0, true, || true), "a wing that just arrived stays");
    assert!(air_wing_keeps_region(19, true, || true), "a wing one day short of the limit stays");
    assert!(!air_wing_keeps_region(20, true, || true), "an established wing follows the plan");
    assert!(!air_wing_keeps_region(3, false, || true), "a region the plan dropped is left");
    assert!(!air_wing_keeps_region(3, true, || false), "an order that became illegal is replaced");
    assert!(!air_wing_keeps_region(30, true, || unreachable!("an established wing needs no legality check")));
}

#[test]
fn ai_strategy_joint_air_serves_an_allied_front_against_a_common_enemy() {
    let data = aoww_core::testkit::grid_data(30, 6, &["GER", "POL", "ENG"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(30, 6, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    // A POL division stands next to a province ENG holds: the front belongs to POL alone.
    let front = (0..w.controller.len())
        .find(|&p| w.st.is_land(p) && w.controller[p] == 1 && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 2))
        .expect("a POL province on the border with ENG");
    let id = w.divisions.iter().find(|d| d.owner == 1).expect("a POL division").id;
    let division = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    division.loc = front as u32;
    division.strength = division.strength.max(1);
    let zone = w.st.prov_air_zone[front];
    let own = ai_joint_air_priorities(&w, CountryId(1), &BTreeMap::new());
    let ally = ai_joint_air_priorities(&w, CountryId(0), &BTreeMap::new());
    assert!(own.get(&zone).copied().unwrap_or(0) > 0, "the front's owner serves it");
    assert_eq!(
        ally.get(&zone).copied(),
        own.get(&zone).map(|weight| weight / 2),
        "an ally at war with the same enemy serves it at half weight"
    );
    w.diplomacy.factions.leader[0] = None;
    assert!(!ai_joint_air_priorities(&w, CountryId(0), &BTreeMap::new()).contains_key(&zone), "a country outside the faction does not");
}

#[test]
fn allied_airfields_serve_an_ally_at_war_with_a_common_enemy() {
    let data = aoww_core::testkit::grid_data(30, 6, &["GER", "POL", "ENG"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(30, 6, 0)), &data, WarMode::None, 1.0);
    let pol_base = (0..w.st.states.len())
        .find(|&s| w.controller.get(w.st.states[s].capital as usize) == Some(&CountryId(1)))
        .expect("a state POL holds");
    w.buildings.state_air_base[pol_base] = 1;
    assert!(is_air_base_of(&w, pol_base, CountryId(1)));
    assert!(!is_air_base_of(&w, pol_base, CountryId(0)), "a stranger cannot fly from it");
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    assert!(!is_air_base_of(&w, pol_base, CountryId(0)), "an ally with no common enemy cannot");
    w.wars.declare(0, 2);
    assert!(!is_air_base_of(&w, pol_base, CountryId(0)), "an enemy of only one of them does not count");
    w.wars.declare(1, 2);
    assert!(is_air_base_of(&w, pol_base, CountryId(0)), "an ally at war with a common enemy flies from it");
    assert!(!is_air_base_of(&w, pol_base, CountryId(2)), "the common enemy never does");
    w.diplomacy.factions.leader[0] = None;
    assert!(!is_air_base_of(&w, pol_base, CountryId(0)), "leaving the faction ends the access");
}

#[test]
fn ai_strategy_joint_wing_without_a_usable_base_moves_to_one_even_with_no_front() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let (id, zone, base) = {
        let wing = w.air.wings.iter().find(|w| w.owner == 0 && w.wing_type == AirWingType::Fighter).unwrap();
        (wing.id, wing.target_zone.unwrap(), wing.base_state)
    };
    let wing = w.air.wings.iter_mut().find(|w| w.id == id).unwrap();
    wing.mission = AirMission::AirSuperiority;
    wing.target_zone = Some(zone);
    let rebases = |w: &World| {
        let mut base_load = ai_joint_air_base_load(w);
        ai_joint_air_orders(w, CountryId(0), &BTreeMap::new(), &mut base_load)
            .iter()
            .filter_map(|c| match c {
                Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { wing_id, new_base_state, .. }) if *wing_id == id => {
                    Some(*new_base_state)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(rebases(&w).is_empty(), "a wing on a usable base stays when no front wants it");
    w.buildings.state_air_base[base as usize] = 0;
    let moved = rebases(&w);
    assert_eq!(moved.len(), 1, "a wing whose base has no airfield is moved: {moved:?}");
    assert_ne!(moved[0], base);
    assert!(w.buildings.state_air_base[moved[0] as usize] > 0);
}

#[test]
fn ai_strategy_joint_checkpoint_and_thread_count_preserve_actual_orders() {
    let mut a = navy();
    ai_joint_operations(&mut a);
    let path = aoww_core::testkit::TempSave::new("ai-joint-orders");
    aoww_core::testkit::assert_world_unchanged!(a, aoww_core::sim::save_state::save_to(&a, &path).unwrap());
    let mut b = a.clone();
    aoww_core::sim::save_state::load_from(&mut b, &path).unwrap();
    for (world, threads) in [(&mut a, 1), (&mut b, 8)] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            ai_joint_operations(world);
            advance_naval_navigation(world, 48);
            update_naval_operations(world, false);
        });
    }
    assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
}

#[test]
fn ai_strategy_joint_rebasing_rejects_a_captured_actual_airport() {
    let (mut w, _, _, _) = aoww_core::testkit::army_ability_world();
    let airport = aoww_core::sim::raids::setup::air_base_location(&w, 0).unwrap().province;
    w.buildings.state_air_base.fill(0);
    w.buildings.state_air_base[0] = 1;
    w.controller[airport as usize] = aoww_types::CountryId(1);
    let wing = new_wing(&mut w, CountryId(0), 1, AirWingType::Fighter, 100);
    let id = wing.id;
    w.air.wings.push(wing);
    let proposed = AirWing { base_state: 0, mission: AirMission::AirSuperiority, target_zone: Some(0), ..wing };
    assert!(is_air_base_of(&w, 0, CountryId(0)), "the state centre alone still belongs to the owner");
    assert!(!ai_joint_airport_available(&w, &proposed), "the real airport province was captured");
    let mut base_load = ai_joint_air_base_load(&w);
    let orders = ai_joint_air_orders(&w, CountryId(0), &BTreeMap::from([(0, 500)]), &mut base_load);
    assert!(
        !orders.iter().any(|c| matches!(c,Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing {wing_id,..}) if *wing_id==id))
    );
}

#[test]
fn ai_strategy_joint_fighter_tasking_unblocks_the_real_airborne_launch() {
    let (mut w, _, _, id) = aoww_core::testkit::army_ability_world();
    for (owner, army_id) in w.army_command.armies.iter().map(|a| (a.owner, a.id)).collect::<Vec<_>>() {
        apply_army(&mut w, &ArmyCommand::DeleteArmy { owner: CountryId(owner), army_id }).unwrap();
    }
    w.session.human_country = Some(1);
    w.production.production_manual.fill(false);
    w.training_state.recruit_manual.fill(false);
    w.focus.manual.fill(false);
    w.production.build_manual.fill(false);
    w.research.tech_manual.fill(false);
    w.wars.declare(0, 1);
    w.supply.fill(10_000);
    let base = aoww_core::sim::raids::setup::air_base_location(&w, 0).unwrap().province;
    let target = (0..w.controller.len()).find(|&p| w.st.is_land(p) && w.controller[p] == 1).unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.vp.fill(0);
    st.vp[target] = 20;
    Arc::make_mut(&mut st.defines).air_invasion_prepare_days = 0;
    let division = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    division.loc = base;
    division.army = NONE;
    division.manual = false;
    division.order = NO_HOP;
    let mut fighter = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 100);
    fighter.mission = AirMission::None;
    fighter.days_in_zone = 30;
    w.air.wings.push(fighter);
    let enemy_base = (0..w.buildings.state_air_base.len()).find(|&s| w.state_owner[s] == 1).unwrap();
    let enemy_airport = w.st.states[enemy_base].provinces.iter().copied().find(|&p| w.controller[p as usize] == 1).unwrap();
    w.buildings.state_air_base[enemy_base] = 2;
    {
        let st = Arc::make_mut(&mut w.st);
        let state_id = st.states[enemy_base].id;
        let position = st.map.centroid[enemy_airport as usize];
        Arc::make_mut(&mut st.map).air_bases.insert(state_id, aoww_core::map::AirBaseLocation { province: enemy_airport, position });
    }
    let mut enemy = new_wing(&mut w, CountryId(1), enemy_base as u16, AirWingType::Fighter, 5);
    enemy.mission = AirMission::AirSuperiority;
    enemy.target_zone = Some(0);
    enemy.days_in_zone = 30;
    w.air.wings.push(enemy);
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    ai_airborne_strategy(&mut w);
    assert!(w.army_command.ai_airborne_operations.contains_key(&0));
    let corridor = ai_joint_air_corridor(&w, CountryId(0));
    assert!(!corridor.is_empty());
    assert!(corridor.values().flatten().any(|&p| aircraft_sorties_at(&w, &enemy, p) > 0), "the hostile fighter really covers the route");
    assert!(!aoww_core::sim::paradrop::paradrop_air_route_allowed(&w, CountryId(0), 0, target));
    w.day = 1;
    ai_joint_operations(&mut w);
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    assert!(corridor.iter().all(|(&zone, provinces)| w.air.wings.iter().any(|wing| wing.owner == 0
        && wing.mission == AirMission::AirSuperiority
        && wing.target_zone == Some(zone)
        && provinces.iter().any(|&p| aircraft_sorties_at(&w, wing, p) > 0))));
    assert!(aoww_core::sim::paradrop::paradrop_air_route_allowed(&w, CountryId(0), 0, target));
    ai_airborne_strategy(&mut w);
    assert!(
        w.air.airborne_runtime.flights.iter().any(|f| f.owner == 0 && f.target == target as u32),
        "joint tasking must reach execute_air_invasion instead of directly moving divisions"
    );
}

#[test]
fn ai_strategy_joint_allied_objectives_require_a_shared_enemy() {
    let data = aoww_core::testkit::grid_data(30, 6, &["GER", "POL", "ENG"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(30, 6, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    assert_eq!(ai_joint_partners(&w, CountryId(0)), vec![0, 1]);
    let target = (0..w.controller.len()).find(|&p| w.st.is_land(p) && w.controller[p] == 2).unwrap() as u32;
    let zone = w.st.prov_air_zone[target as usize];
    w.army_command.ai_airborne_operations.insert(
        1,
        aoww_core::sim::test_planners::AiAirborneOperation { owner: 1, target, started_day: 0, expires_day: 7, ..Default::default() },
    );
    let shared = ai_joint_air_priorities(&w, CountryId(0), &BTreeMap::new()).get(&zone).copied().unwrap_or(0);
    w.wars.end(1, 2);
    assert_eq!(ai_joint_partners(&w, CountryId(0)), vec![0]);
    let independent = ai_joint_air_priorities(&w, CountryId(0), &BTreeMap::new()).get(&zone).copied().unwrap_or(0);
    assert!(shared >= independent + 400, "support follows an ally's same war, never its independent conflicts");
}

#[test]
fn ai_strategy_joint_allied_rebases_share_the_last_actual_airport_slots() {
    let mut data = aoww_core::testkit::grid_data(45, 3, &["GER", "POL", "ENG"], 0, 0);
    data.defines.air_zone_px = 30.0;
    let mut map = aoww_core::testkit::grid_map(45, 3, 0);
    let (home0, home1, shared) = (0u16, 5u16, 9u16);
    for base in [home0, home1, shared] {
        let state = &data.states[base as usize];
        let province = state.provinces[0];
        map.air_bases.insert(state.id, aoww_core::map::AirBaseLocation { province, position: map.centroid[province as usize] });
    }
    let mut w = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    w.session.human_country = None;
    w.production.production_manual.fill(false);
    w.training_state.recruit_manual.fill(false);
    w.focus.manual.fill(false);
    w.production.build_manual.fill(false);
    w.research.tech_manual.fill(false);
    w.diplomacy.factions.leader[0] = Some(1);
    w.diplomacy.factions.leader[1] = Some(1);
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    // Foreign air-base access requires the real exile-host rule, not merely alliance.
    assert!(aoww_core::testkit::contracts::become_exiled_in(&mut w, 0, 1, Some(100.0)));
    assert!(flies_from_host(&w, CountryId(0), CountryId(1)));
    assert!(aoww_core::sim::world_autonomy::is_ally(&w, 0, 1));
    w.buildings.state_air_base.fill(0);
    for base in [home0, home1, shared] {
        w.buildings.state_air_base[base as usize] = 1;
    }
    w.air.wings.clear();
    w.divisions.clear();
    let mut first = new_wing(&mut w, CountryId(0), home0, AirWingType::Fighter, 100);
    first.mission = AirMission::None;
    let mut second = new_wing(&mut w, CountryId(1), home1, AirWingType::Fighter, 100);
    second.mission = AirMission::None;
    let mut parked = new_wing(&mut w, CountryId(1), shared, AirWingType::Transport, 100);
    parked.mission = AirMission::None;
    w.air.wings.extend([first, second, parked]);
    let target = w.st.states[10].capital;
    let zone = w.st.prov_air_zone[target as usize];
    w.army_command.ai_airborne_operations.insert(
        1,
        aoww_core::sim::test_planners::AiAirborneOperation { owner: 1, target, started_day: 0, expires_day: 7, ..Default::default() },
    );
    assert_eq!(w.controller[aoww_core::sim::raids::setup::air_base_location(&w, shared as usize).unwrap().province as usize], 1);
    assert_eq!(ai_joint_air_base_load(&w).get(&shared), Some(&100));
    assert_eq!(w.buildings.state_air_base[shared as usize] as u64 * 200, 200);
    for wing in [first, second] {
        assert!(ai_joint_airport_available(&w, &wing));
        assert_eq!(
            aoww_core::sim::air_operations::air_mission_order_error(
                &w,
                CountryId(wing.owner),
                wing.id,
                AirMission::AirSuperiority,
                Some(zone)
            )
            .map(|e| e.to_string())
            .as_deref(),
            Some("target outside range")
        );
        let proposed = AirWing { base_state: shared, mission: AirMission::AirSuperiority, target_zone: Some(zone), ..wing };
        assert!(ai_joint_airport_available(&w, &proposed));
        assert!(aircraft_coverage_fraction(&w, &proposed, target as usize) > 0.0, "the real destination airport reaches the objective");
        let priorities = ai_joint_air_priorities(&w, CountryId(wing.owner), &BTreeMap::new());
        assert!(priorities.get(&zone).copied().unwrap_or(0) >= 400);
        let mut independent = ai_joint_air_base_load(&w);
        let orders = ai_joint_air_orders(&w, CountryId(wing.owner), &priorities, &mut independent);
        assert!(
            orders.iter().any(|c| matches!(c,Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing {wing_id,new_base_state,..})
            if *wing_id==wing.id&&*new_base_state==shared)),
            "either country can use the last 100 slots when planned alone"
        );
    }
    // Both parallel proposals want the same last slots. The later country
    // must see the first one's reservation before its order is committed.
    let run = |world: &mut World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| ai_joint_operations(world));
    };
    let mut serial = w.clone();
    run(&mut serial, 1);
    run(&mut w, 8);
    assert_eq!(aoww_core::testkit::world_bytes(&serial), aoww_core::testkit::world_bytes(&w));
    assert_eq!(
        w.air.wings.iter().find(|wing| wing.id == first.id).unwrap().base_state,
        shared,
        "ascending country order reserves the final 100 slots first"
    );
    assert_eq!(
        w.air.wings.iter().find(|wing| wing.id == second.id).unwrap().base_state,
        home1,
        "the second country must retain its original base after the shared reservation"
    );
    assert_eq!(ai_joint_air_base_load(&w).get(&shared), Some(&200));
    assert_eq!(w.air.wings.iter().find(|wing| wing.id == parked.id).unwrap().base_state, shared);
    assert_eq!(w.air.wings.iter().map(|wing| wing.count).sum::<u32>(), 300);
    let before = w.air.wings.clone();
    ai_joint_operations(&mut w);
    assert_eq!(w.air.wings, before, "another pass cannot double-book or restart the same orders");
}

fn supply_lane() -> World {
    let mut w = navy();
    let from = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().base_prov;
    let to = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().base_prov;
    w.controller[to as usize] = CountryId(0);
    let route = convoy_route(&w, CountryId(0), &[from], &[to], false).unwrap();
    w.naval.sea_supply_day = w.day;
    w.naval.sea_supply_shipments =
        vec![aoww_logistics::shipments::SeaSupplyShipment { owner: 0, capacity100: 100, initial_convoys: 10, convoys: 5, route }];
    w
}

#[test]
fn a_damaged_funded_lane_gets_a_real_escort_and_stale_lanes_are_dropped() {
    use aoww_core::sim::test_planners::ai_joint_sea_priorities;
    let mut w = supply_lane();
    let live = |w: &World| ai_joint_sea_priorities(w, CountryId(0)).get(&0).map_or(0, |p| p.live);
    assert_eq!(live(&w), 170, "one lane plus lost share and current hulls");
    w.naval.sea_supply_shipments[0].convoys = 10;
    assert_eq!(live(&w), 140);
    w.naval.sea_supply_shipments[0].convoys = 5;
    let mut stale = w.clone();
    stale.day += 1;
    assert_eq!(live(&stale), 0);
    let mut broken = w.clone();
    broken.naval.sea_supply_shipments[0].route.provinces.clear();
    assert_eq!(live(&broken), 0);
    let mut sunk = w.clone();
    sunk.naval.sea_supply_shipments[0].convoys = 0;
    assert_eq!(live(&sunk), 0);
    let baseline = w.war.zones.naval_presence.clone();
    ai_joint_operations(&mut w);
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap();
    assert_eq!((fleet.mission, fleet.target_zone), (NavalMission::ConvoyEscort, Some(0)));
    assert_eq!(w.war.zones.naval_presence, baseline, "an order cannot mint presence");
    let changed = aoww_core::testkit::world_bytes(&w);
    ai_joint_operations(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), changed, "retain already assigned escorts");
}

#[test]
fn joint_air_support_reaches_an_actual_shipping_waypoint_on_both_worker_counts() {
    let mut w = supply_lane();
    w.air.wings.clear();
    w.buildings.state_air_base[0] = 2;
    let wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 100);
    let id = wing.id;
    w.air.wings.push(AirWing { mission: AirMission::None, target_zone: None, ..wing });
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let mut snapshots = Vec::new();
    for n in [1, 8] {
        let mut run = w.clone();
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| ai_joint_operations(&mut run));
        let actual = run.air.wings.iter().find(|wing| wing.id == id).unwrap();
        assert_eq!(actual.mission, AirMission::AirSuperiority);
        assert!(
            run.naval.sea_supply_shipments[0].route.provinces.iter().any(|&p| {
                !run.st.is_land(p as usize)
                    && actual.target_zone == Some(run.st.prov_air_zone[p as usize])
                    && aircraft_sorties_at(&run, actual, p as usize) > 0
            }),
            "an air mission must cover the lane"
        );
        snapshots.push(aoww_core::testkit::world_bytes(&run));
    }
    assert_eq!(snapshots[0], snapshots[1]);
}

#[test]
fn only_active_legal_trade_gives_domestic_imports_extra_weight() {
    use aoww_core::sim::test_planners::ai_joint_sea_priorities;
    use aoww_types::res;
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 7, 1)), &data, WarMode::None, 1.0);
    w.wars.declare(0, 2);
    let port = |id: u16| w.st.naval_base_provinces.iter().copied().find(|&p| w.controller[p as usize] == id).unwrap();
    let (from, to) = (port(0), port(1));
    for p in [from, to] {
        Arc::make_mut(&mut w.st).naval_bases[p as usize] = 1;
    }
    let route = convoy_route(&w, CountryId(0), &[from], &[to], false).unwrap();
    w.naval.sea_shipments.push(aoww_world::state::naval_invasion::SeaShipment {
        owner: 0,
        seller: 1,
        res: res::STEEL as u8,
        convoys: 8,
        route,
    });
    let live = |w: &World| ai_joint_sea_priorities(w, CountryId(0)).values().map(|p| p.live).sum::<u64>();
    assert_eq!(live(&w), 0);
    w.commerce.trade.trades[0].push(aoww_economy::trade::Trade {
        seller: 1,
        res: res::STEEL as u8,
        factories: 1,
        manual: false,
        sea: true,
    });
    let funded = live(&w);
    assert!(funded > 0);
    w.commerce.trade.res_imported[0][res::STEEL] = 8;
    w.commerce.trade.res_need[0][res::STEEL] = 8;
    w.commerce.trade.res_production[0][res::STEEL] = 0;
    assert!(live(&w) > funded);
    w.diplomacy.embargoes.push((1, 0));
    assert_eq!(live(&w), 0);
}

#[test]
fn shared_coastal_zone_does_not_hide_a_legal_land_mission() {
    let mut w = supply_lane();
    w.air.wings.clear();
    w.buildings.state_air_base[0] = 2;
    let wing = new_wing(&mut w, CountryId(0), 0, AirWingType::StrategicBomber, 40);
    w.air.wings.push(AirWing { mission: AirMission::None, target_zone: None, ..wing });
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let front = w
        .controller
        .iter()
        .enumerate()
        .find(|(p, c)| **c == 0 && w.st.is_land(*p) && w.st.map.neighbors(*p).iter().any(|&q| w.controller[q as usize] == 1))
        .unwrap()
        .0;
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), front as u32, aoww_core::sim::DivisionKind::Infantry, 0);
    d.strength = 1000;
    w.divisions = vec![d];
    let zone = w.st.prov_air_zone[front];
    Arc::make_mut(&mut w.st).prov_air_zone.fill(zone);
    assert!(
        aoww_core::sim::air_operations::air_mission_order_error(&w, CountryId(0), wing.id, AirMission::StrategicBombing, Some(zone))
            .is_none()
    );
    let mut sea_only = w.clone();
    sea_only.divisions.clear();
    // Without industry there is no raid either (docs/ai.md#air-strategic-targets).
    sea_only.buildings.state_civ.fill(0);
    sea_only.buildings.state_mil.fill(0);
    ai_joint_operations(&mut sea_only);
    assert_eq!(sea_only.air.wings[0].mission, AirMission::None);
    ai_joint_operations(&mut w);
    assert_eq!(w.air.wings[0].mission, AirMission::StrategicBombing);
    assert_eq!(w.air.wings[0].target_zone, Some(zone));
}

/// Country 1 raids the industry around country 0's airfield with one bomber wing; country 0 has
/// `fighters` wings of 40 planes there, established on air superiority.
fn raided_home(fighters: usize) -> (World, u16) {
    let mut w = supply_lane();
    w.air.wings.clear();
    w.divisions.clear();
    w.naval.sea_supply_shipments.clear();
    let home = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == 0).expect("a state country 0 holds");
    let zone = w.st.state_air_zone[home];
    w.buildings.state_air_base[home] = 5;
    w.buildings.state_civ[home] = 3;
    for _ in 0..fighters {
        let wing = new_wing(&mut w, CountryId(0), home as u16, AirWingType::Fighter, 40);
        w.air.wings.push(AirWing { mission: AirMission::AirSuperiority, target_zone: Some(zone), days_in_zone: 90, ..wing });
    }
    let raider = new_wing(&mut w, CountryId(1), home as u16, AirWingType::StrategicBomber, 60);
    w.air.wings.push(AirWing { mission: AirMission::StrategicBombing, target_zone: Some(zone), ..raider });
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let (zones, countries) = (w.st.num_air_zones, w.st.n_countries);
    w.war.zones.bombers = vec![vec![0; countries]; zones];
    w.war.zones.bombers[usize::from(zone)][1] = 10;
    (w, zone)
}

fn interceptors(w: &World, zone: u16) -> usize {
    w.air.wings.iter().filter(|a| a.owner == 0 && a.mission == AirMission::Interception && a.target_zone == Some(zone)).count()
}

/// docs/ai.md#air-home-defence
#[test]
fn fighters_intercept_raids_on_home_industry_within_a_third_of_the_force() {
    let (raided, zone) = raided_home(9);
    let mut w = raided.clone();
    ai_joint_operations(&mut w);
    assert_eq!(interceptors(&w, zone), 2, "two wings of 40 match 60 bombers");
    let after = w.air.wings.clone();
    ai_joint_operations(&mut w);
    assert_eq!(w.air.wings, after, "another pass sends no more and recalls none");

    let (mut few, zone) = raided_home(3);
    ai_joint_operations(&mut few);
    assert_eq!(interceptors(&few, zone), 1, "a third of three wings");

    let mut idle = raided_home(3).0;
    idle.air.wings.iter_mut().filter(|a| a.owner == 0).for_each(|a| a.mission = AirMission::None);
    ai_joint_operations(&mut idle);
    assert_eq!(interceptors(&idle, zone), 2, "standby wings are not limited to a third");

    let mut quiet = raided.clone();
    quiet.war.zones.bombers[usize::from(zone)][1] = 0;
    ai_joint_operations(&mut quiet);
    assert_eq!(interceptors(&quiet, zone), 0, "bombers that did not fly are no raid");

    let mut player = raided;
    player.session.human_country = Some(0);
    ai_joint_operations(&mut player);
    assert_eq!(interceptors(&player, zone), 0, "the player's wings keep their orders");
}

#[test]
fn interceptors_wait_out_a_short_pause() {
    let (mut w, zone) = raided_home(9);
    ai_joint_operations(&mut w);
    w.war.zones.bombers[usize::from(zone)][1] = 0;
    let set_days =
        |w: &mut World, days| w.air.wings.iter_mut().filter(|a| a.mission == AirMission::Interception).for_each(|a| a.days_in_zone = days);
    set_days(&mut w, 19);
    let waiting = w.air.wings.clone();
    ai_joint_operations(&mut w);
    assert_eq!(w.air.wings, waiting, "a pause under the usual stay keeps them in place");
}

/// docs/ai.md#air-strategic-targets
#[test]
fn bombers_without_a_front_raid_enemy_industry_in_reach() {
    let mut w = supply_lane();
    w.air.wings.clear();
    w.divisions.clear();
    w.buildings.state_air_base[0] = 2;
    for kind in [AirWingType::StrategicBomber, AirWingType::CAS] {
        let wing = new_wing(&mut w, CountryId(0), 0, kind, 40);
        w.air.wings.push(AirWing { mission: AirMission::None, target_zone: None, ..wing });
    }
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    let mut idle = w.clone();
    ai_joint_operations(&mut idle);
    assert!(idle.air.wings.iter().all(|a| a.mission != AirMission::StrategicBombing), "nothing to bomb without factories");

    let target = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == 1).expect("a state the enemy holds");
    w.buildings.state_civ[target] = 3;
    let mut peace = w.clone();
    peace.wars = Default::default();
    ai_joint_operations(&mut peace);
    assert!(peace.air.wings.iter().all(|a| a.mission != AirMission::StrategicBombing), "a country at peace is not bombed");

    ai_joint_operations(&mut w);
    let bomber = w.air.wings.iter().find(|a| a.wing_type == AirWingType::StrategicBomber).unwrap();
    assert_eq!(bomber.mission, AirMission::StrategicBombing);
    assert_eq!(bomber.target_zone, Some(w.st.state_air_zone[target]));
    let cas = w.air.wings.iter().find(|a| a.wing_type == AirWingType::CAS).unwrap();
    assert_ne!(cas.mission, AirMission::StrategicBombing, "only strategic bombers raid industry");
}
