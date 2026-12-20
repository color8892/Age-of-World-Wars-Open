//! Deferred kamikaze permission, target commitment, physical loss and persistence witnesses.
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_combat::CombatShip;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::AirMission;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::kamikaze_strikes;
use aoww_core::testkit::scenarios::settle_kamikaze_hull_outcomes;
use aoww_core::testkit::scenarios::ship_strike_profile;
use aoww_core::testkit::scenarios::ships_at_sea_in;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aoww_core::testkit::deck::fixture as kamikaze_carrier_test_world;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::land_raid_wing;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::tick_carrier_battle_air;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_mines::validate_naval_mine_runtime;
fn rule(w: &mut World, enabled: bool) {
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(if enabled { "set_rule = { can_use_kamikaze_pilots = yes }" } else { "set_rule = { can_use_kamikaze_pilots = no }" }),
        0,
    );
    assert_eq!(aoww_core::sim::rules::country_rule(w, 0, "can_use_kamikaze_pilots"), Some(enabled));
}
fn carrier_world() -> (World, u32, u32, u64, u64) {
    let (mut w, wing, model, carrier, enemy) = kamikaze_carrier_test_world();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.carrier_battle.kamikaze_base_damage = 2.0;
    d.carrier_battle.kamikaze_base_targeting = 10.0;
    d.carrier_battle.kamikaze_damage_mult = 1.0;
    d.carrier_battle.kamikaze_losses_mult = 1.0;
    d.port_strike_damage_to_str = 0.01;
    d.port_strike_targetting = 1.0;
    d.air_accident_chance_base = 0.0;
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 3).unwrap();
    (w, wing, model, carrier, enemy)
}
fn land_world() -> (World, u32, u32, u64) {
    let (mut w, wing, model, _, enemy) = carrier_world();
    // A sea province alone is not a target: actual surface visibility and
    // a physical spotting source must admit this fleet through naval search.
    let hull = w.naval.runtime.ship(ShipId(enemy)).unwrap().hull.clone();
    let stats = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats;
    stats.insert("surface_visibility".into(), 25.0);
    stats.insert("surface_detection".into(), 100.0);
    // The shared fixture's real naval navigation has already arrived at 24h.
    // Observe it at that absolute time, never before its actual arrival.
    assert_eq!(w.day, 1);
    w.event_queue.script_military_hour = Some(24);
    let state = w.air.wings.iter().find(|w| w.id == wing).unwrap().base_state as usize;
    let airport = aoww_core::sim::raids::setup::air_base_location(&w, state).unwrap().province;
    land_raid_wing(&mut w, CountryId(0), wing, airport, None).unwrap();
    // Actual region-change readiness leaves unused planes, making a repeated
    // same-day settlement observable rather than hidden by an empty wing.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).efficiency_region_change_penalty = 0.6;
    w.air.wings.iter_mut().find(|w| w.id == wing).unwrap().days_in_zone = 0;
    (w, wing, model, enemy)
}
fn assign(w: &mut World, wing: u32) {
    let command = Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
        owner: CountryId(0),
        wing_id: wing,
        mission: AirMission::NavalKamikaze,
        target_zone: Some(0),
    });
    assert!(aoww_core::sim::air_operations::air_mission_order_error(w, CountryId(0), wing, AirMission::NavalKamikaze, Some(0)).is_none());
    aoww_core::testkit::scenarios::apply(w, &command);
    assert_eq!(w.air.wings.iter().find(|w| w.id == wing).unwrap().mission, AirMission::NavalKamikaze);
}
fn prepare(w: &mut World, wing: u32, model: u32) -> u32 {
    w.event_queue.script_military_hour = Some(24);
    air_search_hour(w, 24);
    prepare_air_flights_day(w);
    // Fund the mission at arrival, then admit its real eight-hour strike window.
    w.event_queue.script_military_hour = Some(32);
    air_search_hour(w, 32);
    tick_naval_search(w, 32);
    let a = aoww_core::sim::air_operations::air_mission_assessment(w, w.air.wings.iter().find(|w| w.id == wing).unwrap());
    assert!(a.blocked.is_none());
    assert!(a.sorties > 0);
    let record = w.air.wing_flights.iter().find(|r| r.wing == wing && r.last_day == Some(w.day)).unwrap();
    assert_eq!(record.mission, AirMission::NavalKamikaze);
    assert_eq!(a.sorties, record.sorties);
    let (ships, Some(province)) = ships_at_sea_in(w, CountryId(0), 0) else {
        panic!("fixture needs a real enemy fleet");
    };
    assert!(!ships.is_empty(), "actual naval search must admit a physical target, not merely its province");
    assert!(ships.iter().any(|(id, _)| w.naval.runtime.ship(ShipId(*id)).is_some_and(|s| ship_strike_profile(w, s).1 > 0.0)));
    assert!(aircraft_batch_reaches(w, w.air.wings.iter().find(|w| w.id == wing).unwrap(), Some(model), province));
    a.sorties
}
fn counts(w: &World, wing: u32, model: u32) -> (u32, i32, u32, u32) {
    (
        w.air.wings.iter().find(|w| w.id == wing).map_or(0, |w| w.count),
        w.pools.fighters[0],
        w.air.air_service.aircraft_service.wing_assignment(wing).and_then(|a| a.batch_of(Some(model))).unwrap_or(0),
        w.air.air_service.aircraft_service.named_stock(0, model),
    )
}
fn set_enemy_aa(w: &mut World, enemy: u64, aa: f32) {
    let hull = w.naval.runtime.ship(ShipId(enemy)).unwrap().hull.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats.insert("anti_air_attack".into(), aa);
    if aa > 0.0 {
        // This all-destroyed component fixture isolates damage after a
        // successful defence; it does not claim the native chance is 100%.
        let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        d.ship_anti_air_chance = 1.0;
        d.ship_anti_air_targeting = 1.0;
        d.naval_condition.strike_agility_factor = 0.0;
        let profile = ship_strike_profile(w, w.naval.runtime.ship(ShipId(enemy)).unwrap());
        assert_eq!(aoww_sim_naval_air::port_strike::naval_aa_fraction(&[profile], 0.0, 0, 24, 0, &w.st.defines), 1.0);
    }
}
fn cycle(w: &mut World, carrier: u64, enemy: u64, hour: u64) {
    // Callers supply absolute hours; the shared fleet arrived at 24h.
    cycle_in_battle(w, carrier, enemy, hour, 24);
}
fn cycle_in_battle(w: &mut World, carrier: u64, enemy: u64, hour: u64, start: u64) {
    w.event_queue.script_military_hour = Some(hour);
    let sides = [carrier, enemy].map(|id| {
        let s = w.naval.runtime.ship(ShipId(id)).unwrap();
        vec![CombatShip::from_design(
            s,
            &w.st.naval_catalog,
            aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, s).unwrap(),
        )]
    });
    let empty = BTreeSet::new();
    tick_carrier_battle_air(w, 0, hour, start, [&sides[0], &sides[1]], [&empty, &empty]);
}

#[test]
fn kamikaze_country_rule_gates_actual_menu_command_and_assessment() {
    let (mut w, wing, _, _) = land_world();
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::air_operations::air_mission_order_error(&w, CountryId(0), wing, AirMission::NavalKamikaze, Some(0))
            .unwrap()
            .to_string()
            .contains("not enabled")
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wing,
            mission: AirMission::NavalKamikaze,
            target_zone: Some(0),
        }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    rule(&mut w, true);
    assert!(!aoww_core::sim::rules::country_rule(&w, 1, "can_use_kamikaze_pilots").unwrap_or(false));
    assign(&mut w, wing);
    rule(&mut w, false);
    let wing = w.air.wings.iter().find(|w| w.id == wing).unwrap();
    assert_eq!(
        aoww_core::sim::air_operations::air_mission_assessment(&w, wing).blocked,
        Some(aoww_sim_naval_air::AirMissionBlock::InvalidMission)
    );
}
#[test]
fn land_kamikaze_consumes_every_committed_named_plane_and_preserves_unused_stock() {
    let (mut w, wing, model, enemy) = land_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    set_enemy_aa(&mut w, enemy, 0.0);
    let committed = prepare(&mut w, wing, model);
    assert!(committed < 10);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    assert_eq!(counts(&w, wing, model), (10, 13, 10, 3));
    kamikaze_strikes(&mut w);
    assert_eq!(counts(&w, wing, model), (10 - committed, 13 - committed as i32, 10 - committed, 3));
    assert!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp < hp);
    let receipt = w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap();
    assert_eq!(receipt.completion_day, Some(w.day));
    assert_eq!(receipt.completion_sorties_micro, committed as u64 * 1_000_000);
    assert!(w.naval.carrier_recoveries.iter().all(|r| r.wing != wing));
    let after = aoww_core::testkit::world_bytes(&w);
    kamikaze_strikes(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), after);
}
#[test]
fn all_committed_aircraft_destroyed_by_ship_aa_still_settle_only_once() {
    let (mut w, wing, model, enemy) = land_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    set_enemy_aa(&mut w, enemy, 1_000_000_000.0);
    let committed = prepare(&mut w, wing, model);
    assert!(committed < 10);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    kamikaze_strikes(&mut w);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp, hp);
    assert_eq!(counts(&w, wing, model), (10 - committed, 13 - committed as i32, 10 - committed, 3));
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap().completion_day, Some(w.day));
    let after = aoww_core::testkit::world_bytes(&w);
    for _ in 0..3 {
        kamikaze_strikes(&mut w);
        assert_eq!(aoww_core::testkit::world_bytes(&w), after);
    }
}
#[test]
fn absence_of_an_actual_target_preserves_aircraft_and_does_not_mark_a_completion() {
    let (mut w, wing, model, enemy) = land_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    prepare(&mut w, wing, model);
    let fleet = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 1).unwrap();
    fleet.mission = NavalMission::Hold;
    let before = counts(&w, wing, model);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    kamikaze_strikes(&mut w);
    assert_eq!(counts(&w, wing, model), before);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp, hp);
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap().completion_day, None);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 1).unwrap().mission = NavalMission::Patrol;
    kamikaze_strikes(&mut w);
    assert!(counts(&w, wing, model).0 < before.0, "a later real target can still be attacked in this funded day");
}
#[test]
fn an_unfunded_mission_cannot_attack_even_when_a_named_target_is_present() {
    let (mut w, wing, model, enemy) = land_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    assert!(!w.air.wing_flights.iter().any(|r| r.wing == wing && r.last_day == Some(w.day)));
    let before = counts(&w, wing, model);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    kamikaze_strikes(&mut w);
    assert_eq!(counts(&w, wing, model), before);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp, hp);
}
#[test]
fn a_carrier_kamikaze_cycle_consumes_committed_models_without_a_recovery_record() {
    let (mut w, wing, model, carrier, enemy) = carrier_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    set_enemy_aa(&mut w, enemy, 0.0);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    cycle(&mut w, carrier, enemy, 24);
    let sorties = aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().sorties;
    assert_eq!(sorties, 10);
    assert_eq!(counts(&w, wing, model), (0, 3, 0, 3));
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().air_losses, sorties);
    assert!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp < hp);
    assert!(w.naval.carrier_recoveries.iter().all(|r| r.wing != wing));
    let after = aoww_core::testkit::world_bytes(&w);
    cycle(&mut w, carrier, enemy, 24);
    assert_eq!(aoww_core::testkit::world_bytes(&w), after);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    cycle(&mut w, carrier, enemy, 27);
    assert_eq!(counts(&w, wing, model), (0, 3, 0, 3));
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp, hp);
    assert!(w.naval.carrier_recoveries.iter().all(|r| r.wing != wing));
}
#[test]
fn carrier_ship_aa_destroys_the_committed_suicide_wave_without_refunding_or_recovering_it() {
    let (mut w, wing, model, carrier, enemy) = carrier_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    set_enemy_aa(&mut w, enemy, 1_000_000_000.0);
    let hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    assert_eq!(w.day, 1);
    // This battle begins after actual arrival. A fabricated start at zero
    // would expire the selected full-offensive stance exactly at 24h and
    // legitimately commit only the default stance's five aircraft.
    assert_eq!(aoww_core::sim::carrier_battle::carrier_offensive_ratio(&w, carrier, 24, 24), 1.0);
    assert_eq!(
        aoww_sim_naval_air::port_strike::naval_aa_fraction(
            &[ship_strike_profile(&w, w.naval.runtime.ship(ShipId(enemy)).unwrap())],
            0.0,
            wing,
            24,
            0xCAAA_0000,
            &w.st.defines
        ),
        1.0
    );
    cycle_in_battle(&mut w, carrier, enemy, 24, 24);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().sorties, 10);
    assert_eq!(counts(&w, wing, model), (0, 3, 0, 3));
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp, hp);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().air_losses, 10);
    assert!(w.naval.carrier_recoveries.iter().all(|r| r.wing != wing));
    cycle_in_battle(&mut w, carrier, enemy, 24, 24);
    assert_eq!(counts(&w, wing, model), (0, 3, 0, 3));
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().air_losses, 10);
}

fn war_ship_score(w: &World, actor: u16, enemy: u16) -> f64 {
    w.war.war_contribution.iter().find(|r| r.actor == actor && r.enemy == enemy).map_or(0.0, |r| r.score)
}
fn valued_enemy(w: &mut World, ship: u64) -> f64 {
    let hull = w.naval.runtime.ship(ShipId(ship)).unwrap().hull.clone();
    let stats = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats;
    stats.insert("build_cost_ic".into(), 200.0);
    stats.insert("manpower".into(), 500.0);
    200.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR")
        + 500.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR")
}

#[test]
fn extended_war_score_actual_kamikaze_first_sinking_counts_once_after_checkpoint() {
    let (mut w, wing, model, enemy) = land_world();
    rule(&mut w, true);
    assign(&mut w, wing);
    set_enemy_aa(&mut w, enemy, 0.0);
    let expected = valued_enemy(&mut w, enemy);
    prepare(&mut w, wing, model);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).port_strike_damage_to_str = 100_000.0;
    let ships = w.pools.ships[1];
    kamikaze_strikes(&mut w);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().status, ShipStatus::Sunk);
    assert_eq!(w.pools.ships[1], ships - 1, "per-hit shared settlement must not subtract the casualty again at batch end");
    assert!((war_ship_score(&w, 0, 1) - expected).abs() < 1e-9);
    reconcile_naval_mine_runtime(&mut w);
    assert!(validate_naval_mine_runtime(&w));
    let path = aoww_core::testkit::TempSave::new("extended-kamikaze-score");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    for world in [&mut w, &mut loaded] {
        aoww_core::assert_world_unchanged!(*world, {
            kamikaze_strikes(world);
        });
        assert!((war_ship_score(world, 0, 1) - expected).abs() < 1e-9);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn extended_war_score_kamikaze_damage_only_aa_and_failed_settlement_do_not_score_a_ship() {
    for fault in 0..3 {
        let (mut w, wing, model, enemy) = land_world();
        rule(&mut w, true);
        assign(&mut w, wing);
        set_enemy_aa(&mut w, enemy, if fault == 1 { 1_000_000_000.0 } else { 0.0 });
        valued_enemy(&mut w, enemy);
        prepare(&mut w, wing, model);
        if fault == 2 {
            Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).port_strike_damage_to_str = f32::NAN;
        }
        let before = aoww_core::testkit::world_bytes(&w);
        kamikaze_strikes(&mut w);
        assert!(w.naval.runtime.ship(ShipId(enemy)).unwrap().hp > 0.0);
        assert_eq!(war_ship_score(&w, 0, 1), 0.0);
        if fault == 2 {
            assert_eq!(aoww_core::testkit::world_bytes(&w), before, "rejected hull settlement must not commit plane losses or completion");
        }
    }
}

fn score_event_world() -> (World, u64, u32) {
    use aoww_core::naval_ship_catalog::HullDef;
    use aoww_core::naval_ship_catalog::ShipCatalog;
    use aoww_core::naval_ship_runtime::ShipDraft;
    use aoww_core::naval_ship_runtime::ShipRuntime;
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "FRA"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 2).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "event_hull".into(),
        HullDef {
            name: "event_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("build_cost_ic".into(), 200.0),
                ("manpower".into(), 500.0),
            ]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 1;
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 2,
            class: "event_screen".into(),
            role: ShipRole::Screen,
            hull: "event_hull".into(),
            variant: None,
            name: "Finite target".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[2] = 1;
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    (w, id.0, port)
}

#[test]
fn extended_war_score_kamikaze_receipts_preserve_the_actual_finishing_country() {
    let (mut w, ship, _) = score_event_world();
    settle_kamikaze_hull_outcomes(&mut w, &[(0, ship, 40.0), (1, ship, 60.0), (0, ship, 200.0)]).unwrap();
    assert_eq!(war_ship_score(&w, 0, 2), 0.0);
    let expected = valued_enemy(&mut w, ship);
    assert!(expected > 0.0);
    assert!((war_ship_score(&w, 1, 2) - expected).abs() < 1e-9);
    assert_eq!(w.pools.ships[2], 0);
    assert_eq!(w.war.war_contribution.iter().filter(|r| r.enemy == 2).count(), 1);
    settle_kamikaze_hull_outcomes(&mut w, &[(0, ship, 1000.0), (1, ship, 1000.0)]).unwrap();
    assert!((war_ship_score(&w, 1, 2) - expected).abs() < 1e-9);
}

#[test]
fn extended_war_score_kamikaze_refit_progress_is_not_a_physical_sinking() {
    let (mut w, ship, port) = score_event_world();
    w.naval.work.push(aoww_core::sim::naval_construction::NavalWorkOrder {
        id: 1,
        owner: 2,
        ship: Some(ship),
        hull: "event_hull".into(),
        port,
        progress: 80.0,
        cost: 100.0,
        status: "refitting".into(),
        ..Default::default()
    });
    settle_kamikaze_hull_outcomes(&mut w, &[(0, ship, 40.0), (1, ship, 100.0)]).unwrap();
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 100.0);
    assert!(w.naval.work[0].progress < 80.0);
    assert_eq!(war_ship_score(&w, 0, 2), 0.0);
    assert_eq!(war_ship_score(&w, 1, 2), 0.0);
}
