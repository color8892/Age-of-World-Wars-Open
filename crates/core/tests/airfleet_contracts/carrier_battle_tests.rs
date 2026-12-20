//! Deferred physical carrier-cycle regressions; no tests run during this batch.
use aoww_core::naval_ship_catalog::{HullDef, ShipRole};
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::save::Header;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::air_training;
use aoww_core::sim::carrier_recovery::carrier_recovery_busy;
use aoww_core::sim::carrier_recovery::tick_carrier_sortie_phases;
use aoww_core::sim::naval_repair_return::prune_naval_repair_returns;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::testkit::logistics::carrier_cycle_groups;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::air_wing_experience_bonus;
use aoww_core::testkit::scenarios::aircraft_batch_equipment_modifier;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_design_profiles_valid;
use aoww_core::testkit::scenarios::apply_carrier_cycle_losses;
use aoww_core::testkit::scenarios::carrier_internal_daily_fuel_request;
use aoww_core::testkit::scenarios::carrier_internal_reserved;
use aoww_core::testkit::scenarios::naval_operations_hour;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::prune_naval_condition;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::record_carrier_recovery;
use aoww_core::testkit::scenarios::reinforce_carrier_air_wings;
use aoww_core::testkit::scenarios::schedule_nuclear_strike;
use aoww_core::testkit::scenarios::set_carrier_offensive_stance;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_carrier_battle_air;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::scenarios::tick_nuclear_strikes;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use aoww_core::{
    naval_ship_runtime::{ShipId, ShipStatus},
    save::Bin,
    sim::{AirMission, AirWing, EquipmentType, World, air_operations},
};
use aoww_sim_naval_air::carrier_battle::{carrier_air_report, low_byte};
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_mines::validate_naval_mine_runtime;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) use aoww_core::testkit::deck::*;

#[test]
fn carrier_air_report_bounds_damage_and_attributes_actual_source_once() {
    let (w, _, _, carrier, enemy) = fixture();
    let s = sides(&w, carrier, enemy);
    let sources = BTreeMap::from([((carrier, enemy), 200.0), ((carrier + 1000, enemy), 200.0)]);
    let report = carrier_air_report(0, 0, 8, [&s[0], &s[1]], &[(ShipId(enemy), 0.0)], &sources);
    assert_eq!(report.sunk.len(), 1);
    assert_eq!(report.sunk[0].by, Some(ShipId(carrier)));
    assert_eq!(report.hits.len(), 1, "unknown carrier identities cannot receive a damage credit");
    assert_eq!(report.sunk[0].weapon, Some(aoww_core::naval_ship_combat::WeaponKind::CarrierAirStrike));
    assert!((report.hits.iter().map(|hit| hit.damage).sum::<f32>() - s[1][0].hp).abs() < 0.0001);
    let mut already = s;
    already[1][0].hp = 0.0;
    let no_repeat = carrier_air_report(0, 0, 8, [&already[0], &already[1]], &[(ShipId(enemy), 0.0)], &sources);
    assert!(no_repeat.sunk.is_empty());
    assert!(no_repeat.hits.is_empty());
}

#[test]
fn actual_carrier_cycle_reports_aviation_sinking_and_query_credit_once() {
    let (mut w, _, _, carrier, enemy) = fixture();
    bomber(&mut w, carrier);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(enemy), 0.001)], w.day).unwrap();
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().status, ShipStatus::Sunk);
    let reports = w.naval.battles.iter().filter(|r| r.sunk.iter().any(|s| s.ship == ShipId(enemy))).collect::<Vec<_>>();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].sunk[0].by, Some(ShipId(carrier)));
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(w.naval.battles.iter().flat_map(|r| &r.sunk).filter(|s| s.ship == ShipId(enemy)).count(), 1);
}

#[test]
fn carrier_stance_projection_is_read_only_and_rejects_invalid_orders_atomically() {
    let (mut w, _, _, ship, enemy) = fixture();
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::carrier_battle::carrier_offensive_stance_check(&w, CountryId(0), ship, 2).is_ok());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(set_carrier_offensive_stance(&mut w, CountryId(1), ship, 2).is_err());
    assert!(set_carrier_offensive_stance(&mut w, CountryId(0), enemy, 2).is_err());
    assert!(set_carrier_offensive_stance(&mut w, CountryId(0), ship, u8::MAX).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_offensive_ratio(&w, ship, 23, 0), 1.0);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_offensive_ratio(&w, ship, 24, 0), 0.5);
}

#[test]
fn named_carrier_cycles_reserve_daily_air_and_use_three_hour_cooldown() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    assert!(carrier_internal_reserved(&w, wing));
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    assert_eq!(w.pools.fuel[0], fuel);
    assert_eq!(
        aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).blocked,
        Some(air_operations::AirMissionBlock::CarrierCombat)
    );
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24));
    assert!(w.pools.fuel[0] < fuel);
    aoww_core::testkit::assert_world_unchanged!(w, cycle(&mut w, carrier, enemy, 0, false));
    let paid = w.pools.fuel[0];
    cycle(&mut w, carrier, enemy, 2, false);
    assert_eq!(w.pools.fuel[0], paid);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 0);
    assert!(carrier_recovery_busy(&w, wing), "landed aircraft remain in the one-hour readiness phase");
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24));
    cycle(&mut w, carrier, enemy, 3, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(27));
}

#[test]
fn consecutive_battles_use_current_stance_window_before_first_new_launch() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    let record = w.naval.carrier_battle_decks.iter_mut().find(|r| r.ship == carrier).unwrap();
    record.battle_start_hour = Some(24);
    record.last_cycle_hour = Some(69);
    let order = *w.air.wings.iter().find(|r| r.id == wing).unwrap();
    let fresh_without_actor = carrier_internal_daily_fuel_request(&w, &order).unwrap();
    let sides = sides(&w, carrier, enemy);
    w.naval.engagements.insert(0, aoww_core::naval_ship_combat::NavalEngagement::new(0, 24, [&sides[0], &sides[1]]));
    let stale = carrier_internal_daily_fuel_request(&w, &order).unwrap();
    w.naval.engagements.insert(0, aoww_core::naval_ship_combat::NavalEngagement::new(0, 72, [&sides[0], &sides[1]]));
    let fresh = carrier_internal_daily_fuel_request(&w, &order).unwrap();
    assert!(fresh > stale, "a previous battle must not expire the newly selected offensive stance");
    assert_eq!(fresh_without_actor, fresh, "a retained completed deck clock must not expire potential new contact");
    assert_eq!(
        aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().battle_start_hour,
        Some(24),
        "fuel assessment is read only; launch owns deck cycle timestamps"
    );
}

#[test]
fn native_carrier_combat_delay_defers_recovered_aircraft_without_second_fuel_debit() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_battle.combat_delay = 6;
    cycle(&mut w, carrier, enemy, 0, false);
    let paid = w.pools.fuel[0];
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24));
    cycle(&mut w, carrier, enemy, 3, false);
    assert!(!carrier_recovery_busy(&w, wing));
    assert_eq!(w.pools.fuel[0], paid);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24));
    cycle(&mut w, carrier, enemy, 6, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(30));
    assert!(w.pools.fuel[0] < paid);
    aoww_core::testkit::assert_world_unchanged!(w, cycle(&mut w, carrier, enemy, 6, false));
}

#[test]
fn pending_carrier_event_with_last_enemy_sunk_cancels_before_launch_and_preserves_paid_receipt() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    w.air.wing_flights.push(air_training::AirWingFlight {
        wing,
        owner: 0,
        last_day: Some(w.day),
        mission: AirMission::AirSuperiority,
        efficiency: 100,
        sorties: 10,
        pilot_count: 10,
        flight_count: 10,
        fuel_used: 40,
        ..Default::default()
    });
    let frozen = sides(&w, carrier, enemy);
    let counts = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(enemy), 0.0)], w.day).unwrap();
    // Direct outcome injection skips the hourly driver's complete sinking
    // settlement. Prune live-actor state before taking the full-save witness;
    // count synchronization also reconciles fleet navigation and naval search.
    prune_naval_condition(&mut w);
    prune_naval_repair_returns(&mut w);
    synchronize_naval_counts(&mut w, &counts);
    reconcile_carrier_air_wings(&mut w);
    reconcile_naval_mine_runtime(&mut w);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    assert!(validate_naval_mine_runtime(&w));
    assert!(aoww_core::testkit::scenarios::unit_fuel_valid(&w));
    assert!(w.naval.mine_runtime.voyages.iter().all(|v| v.ship != enemy));
    let empty = BTreeSet::new();
    let before = aoww_core::testkit::world_bytes(&w);
    tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    assert_eq!(
        aoww_core::testkit::world_bytes(&w),
        before,
        "an obsolete combat event must not launch, spend/refund fuel, reset deck statistics or lock cooldown"
    );
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_none());
    assert!(w.air.hour_runtime.sorties.is_empty());
    tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn future_battle_start_rejects_carrier_event_without_spending_launch_clock() {
    let (mut w, _, _, carrier, enemy) = fixture();
    let frozen = sides(&w, carrier, enemy);
    let empty = BTreeSet::new();
    aoww_core::assert_world_unchanged!(w, {
        tick_carrier_battle_air(&mut w, 0, 24, 25, [&frozen[0], &frozen[1]], [&empty, &empty]);
    });
}

#[test]
fn unavailable_deck_aircraft_do_not_extend_a_battle_cooldown_without_launch() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    // A real in-flight batch is owned by recovery and cannot launch again.
    record_carrier_recovery(&mut w, wing, carrier, 24, vec![(model, 7)]);
    let frozen = sides(&w, carrier, enemy);
    let empty = BTreeSet::new();
    aoww_core::assert_world_unchanged!(w, {
        tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    });
    assert!(
        aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour.is_none(),
        "a busy deck did not fight a new battle and cannot consume its next-launch clock"
    );
}

#[test]
fn funding_zero_actual_planes_does_not_consume_carrier_launch_clock() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.mission_efficiency_at_lack_of_fuel = 0.0;
    d.air_fuel_cost_mult = 1000.0;
    w.air.wing_flights.retain(|r| r.wing != wing || r.last_day != Some(w.day));
    w.pools.fuel[0] = 0;
    let frozen = sides(&w, carrier, enemy);
    let empty = BTreeSet::new();
    aoww_core::testkit::assert_world_unchanged!(w, tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]));
    assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour.is_none());
    assert!(w.air.hour_runtime.sorties.is_empty());
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_none());
    // Preserve the existing debit rule when a fractional budget is insufficient
    // for one physical plane. The bill is retained, without inventing a launch.
    w.pools.fuel[0] = 1;
    tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    assert_eq!(w.pools.fuel[0], 0);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().fuel_used, 1);
    assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour.is_none());
    assert!(w.air.hour_runtime.sorties.is_empty());
    let paid = aoww_core::testkit::world_bytes(&w);
    tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    assert_eq!(aoww_core::testkit::world_bytes(&w), paid, "retry cannot debit exhausted fuel or extend a nonexistent flight");
}

#[test]
fn available_to_reserve_chase_target_remains_an_enemy_for_carrier_launch() {
    use aoww_core::naval_ship_runtime::{TransferPlan, TransferStep};
    let (mut w, wing, _, carrier, enemy) = fixture();
    let frozen = sides(&w, carrier, enemy);
    w.naval.runtime.apply_transfer(&TransferPlan { owner: 1, steps: vec![TransferStep::ToReserve { ship: ShipId(enemy) }] }).unwrap();
    w.naval.runtime.set_ship_port(1, ShipId(enemy), None).unwrap();
    let target = w.naval.runtime.ship(ShipId(enemy)).unwrap();
    assert!(target.fleet.is_none());
    assert_eq!(target.status, ShipStatus::Available);
    let empty = BTreeSet::new();
    tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24));
    assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().sorties > 0);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_some());
}

#[test]
fn unopposed_deck_fighters_cannot_generate_combat_experience() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    let xp = aoww_core::sim::air_training::air_wing_xp(&w, wing);
    for h in [0, 3, 6] {
        cycle(&mut w, carrier, enemy, h, false);
    }
    assert_eq!(aoww_core::sim::air_training::air_wing_xp(&w, wing), xp);
    assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().sorties > 0);
}

#[test]
fn carrier_internal_paid_daily_flight_is_capped_and_never_debits_twice() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    w.air.wing_flights.push(air_training::AirWingFlight {
        wing,
        owner: 0,
        last_day: Some(w.day),
        mission: AirMission::AirSuperiority,
        efficiency: 100,
        sorties: 4,
        pilot_count: 10,
        flight_count: 10,
        ..Default::default()
    });
    let fuel = w.pools.fuel[0];
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(w.pools.fuel[0], fuel);
    assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().sorties <= 4);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().fuel_used, 0);
}

#[test]
fn carrier_cycle_fuel_shortfall_uses_shared_stock_and_bounded_actual_planes() {
    let (mut w, _, _, carrier, enemy) = fixture();
    bomber(&mut w, carrier);
    w.pools.fuel[0] = 1;
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(w.pools.fuel[0], 0);
    assert!(w.air.fuel_carry[0] < 1_000_000);
    let deck = aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap();
    assert!(deck.sorties > 0 && deck.sorties < 20);
    assert!(deck.fuel_used <= 1);
    assert!(synchronize_aircraft_service(&mut w).is_ok());
}

#[test]
fn carrier_hourly_sinking_decrements_country_and_fleet_counts_exactly_once() {
    let (mut w, _, _, carrier, enemy) = fixture();
    bomber(&mut w, carrier);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.port_strike_damage_to_str = 100.0;
    let province = aoww_core::sim::carrier_aircraft::carrier_location(&w, carrier).unwrap().province;
    let hour = (24..48).find(|&h| !air_operations::is_night(&w.st.map, province as usize, h)).unwrap() as u64;
    w.day = (hour / 24) as u32;
    tick_naval_search(&mut w, hour);
    naval_operations_hour(&mut w, hour);
    air_strikes_hour(&mut w, hour);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().status, ShipStatus::Sunk);
    assert_eq!(w.pools.ships[1], 0);
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().capitals, 0);
    naval_operations_hour(&mut w, hour);
    air_strikes_hour(&mut w, hour);
    naval_operations_hour(&mut w, hour + 1);
    air_strikes_hour(&mut w, hour + 1);
    assert_eq!(w.pools.ships[1], 0);
}

#[test]
fn carrier_strikes_require_this_sides_actual_submarine_contact() {
    let (mut w, _, _, carrier, enemy) = fixture();
    bomber(&mut w, carrier);
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.naval_catalog).hulls.insert(
        "hidden_sub".into(),
        HullDef {
            name: "hidden_sub".into(),
            ship_kind: Some("submarine".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 30.0)]),
            ..Default::default()
        },
    );
    let instance = w.naval.runtime.ship(ShipId(enemy)).unwrap().clone();
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(enemy), 0.0)], w.day).unwrap();
    let sub = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "submarine".into(),
            role: ShipRole::Submarine,
            hull: "hidden_sub".into(),
            variant: None,
            name: "Hidden submarine".into(),
            fleet: None,
            home_port: instance.home_port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    cycle(&mut w, carrier, sub, 0, false);
    assert_eq!(w.naval.runtime.ship(ShipId(sub)).unwrap().hp, 100.0);
    cycle(&mut w, carrier, sub, 3, true);
    assert!(w.naval.runtime.ship(ShipId(sub)).unwrap().hp < 100.0);
}

#[test]
fn carrier_accidents_remove_only_actual_named_batches_once_before_combat() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("reliability".into(), 0.0);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_reliability = 1.0;
    d.air_accident_effect = 1.0;
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(w.pools.fighters[0], 0);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).map_or(0, |r| r.batch_of(Some(model)).unwrap_or(0)), 0);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().air_losses, 10);
    assert!(synchronize_aircraft_service(&mut w).is_ok());
}

#[test]
fn carrier_accident_balance_zero_preserves_actual_flying_batches() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("reliability".into(), 0.0);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 0.0;
    d.air_accident_reliability = 1.0;
    d.air_accident_effect = 1.0;
    cycle(&mut w, carrier, enemy, 0, false);
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().air_losses, 0);
}

#[test]
fn carrier_accidents_consume_only_actual_frozen_reliability_property_batches() {
    let (mut old, wing, model, carrier, enemy) = fixture();
    old.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("reliability".into(), 0.8);
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut old.st).defines);
    defs.air_accident_chance_base = 100.0;
    defs.air_accident_balance = 1.0;
    defs.air_accident_reliability = 1.0;
    defs.air_accident_effect = 1.0;
    defs.carrier_accident_mult = 5.0;
    let mut protected = old.clone();
    let mut snapshot = protected.air.air_service.aircraft_service.snapshot();
    snapshot.properties.push(aoww_core::aircraft_service_runtime::ServicePropertyEntry {
        owner: 0,
        role: aoww_core::aircraft_service_runtime::ServiceRole::Fighter,
        wing: Some(wing),
        model: Some(model),
        sender: None,
        reliability_delta_ppm: 200_000,
        count: 10,
    });
    protected.air.air_service.aircraft_service = aoww_core::aircraft_service_runtime::AircraftServiceLedger::restore(snapshot).unwrap();
    cycle(&mut old, carrier, enemy, 0, false);
    cycle(&mut protected, carrier, enemy, 0, false);
    assert_eq!(old.pools.fighters[0], 0);
    assert_eq!(protected.pools.fighters[0], 10);
    assert_eq!(protected.air.air_service.aircraft_service.wing_reliability_batches(wing), vec![(Some(model), 200_000, 10)]);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&protected, carrier).unwrap().air_losses, 0);
}

#[test]
fn air_hour_runtime_carrier_five_stages_two_hour_landing_one_hour_readiness_conserve_models() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    let owned = w.pools.fighters[0];
    cycle(&mut w, carrier, enemy, 0, false);
    let r = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap();
    assert_eq!(r.recover_hour, 26);
    assert_eq!(w.air.hour_runtime.sorties[0].phase, aoww_sim_naval_air::air_hour_runtime::CarrierSortie::RETURNING);
    assert!(w.air.hour_runtime.sorties[0].attacked);
    let flying = aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing);
    assert!(flying > 0 && flying <= owned as u32);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(owned as u32));
    let fuel = w.pools.fuel[0];
    cycle(&mut w, carrier, enemy, 1, false);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), flying);
    assert_eq!(w.pools.fuel[0], fuel);
    cycle(&mut w, carrier, enemy, 2, false);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 0);
    assert_eq!(w.pools.fuel[0], fuel);
    assert_eq!(w.air.hour_runtime.sorties[0].phase, aoww_sim_naval_air::air_hour_runtime::CarrierSortie::READYING);
    assert!(aoww_core::sim::carrier_aircraft::carrier_embark_check(&w, CountryId(0), wing, carrier).is_err());
    assert_eq!(w.pools.fighters[0], owned);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    cycle(&mut w, carrier, enemy, 3, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(27));
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().launched_hour, 27);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().recover_hour, 29);
}

#[test]
fn air_hour_runtime_carrier_mother_sinking_preserves_airborne_batches_and_lands_at_two_hours() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    // Hour 24 is night at this carrier, when the deck's traffic is -100% unless the country offsets it.
    w.countries.country_mods[0].carrier_night_traffic = 1.0;
    set_carrier_offensive_stance(&mut w, CountryId(0), carrier, 2).unwrap();
    air_search_hour(&mut w, 24); // The ordinary clock exists before the actual deck launch.
    cycle(&mut w, carrier, enemy, 0, false);
    let flying = aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing);
    assert!(flying > 0);
    let before = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(carrier), 0.0)], w.day).unwrap();
    synchronize_naval_counts(&mut w, &before);
    reconcile_carrier_air_wings(&mut w);
    let surviving_voyages = w.naval.mine_runtime.voyages.iter().filter(|v| v.ship != carrier).cloned().collect::<Vec<_>>();
    // The ordinary hourly driver runs this actor cleanup after naval combat.
    // A direct sinking component must do the same before its save witness.
    reconcile_naval_mine_runtime(&mut w);
    assert_eq!(w.naval.mine_runtime.voyages, surviving_voyages, "only the sunk actor's pending voyages are removed");
    assert!(w.naval.mine_runtime.voyages.iter().all(|v| v.ship != carrier));
    assert_eq!(w.pools.fighters[0], flying as i32);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(flying));
    w.event_queue.script_military_hour = Some(26);
    tick_carrier_recoveries(&mut w, 26);
    tick_carrier_sortie_phases(&mut w, 26);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 0);
    assert_eq!(w.pools.fighters[0], flying as i32);
    assert!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing).is_none());
    assert!(carrier_recovery_busy(&w, wing));
    // Airport recovery resets days/mission between searches. That legitimate
    // physical change must remain saveable while the old clock awaits h3.
    w.event_queue.script_military_hour = Some(26);
    let path = aoww_core::testkit::TempSave::new("v164-carrier-airport");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.air.hour_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    let mut nuked = loaded.clone();
    let base = nuked.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize;
    let airport = aoww_core::sim::raids::setup::air_base_location(&nuked, base).unwrap().province;
    nuked.event_queue.script_military_hour = Some(26);
    let strike = schedule_nuclear_strike(&mut nuked, 1, airport, 0, false).unwrap();
    assert_eq!(nuked.strategic.nuclear_strikes.iter().find(|s| s.id == strike).unwrap().due_hour, 28);
    nuked.event_queue.script_military_hour = Some(28);
    let _ = tick_nuclear_strikes(&mut nuked, 28);
    assert_eq!(nuked.strategic.nuclear_history.last().unwrap().aircraft_lost, flying);
    assert_eq!(nuked.air.wings.iter().find(|a| a.id == wing).unwrap().count, 0);
    assert_eq!(nuked.pools.fighters[0], 0);
    assert_eq!(nuked.air.air_service.aircraft_service.wing_assignment(wing).and_then(|a| a.batch_of(Some(model))).unwrap_or(0), 0);
    assert_eq!(nuked.air.air_service.aircraft_service.named_stock(0, model), 0, "grounded losses never refund physical models");
    w.event_queue.script_military_hour = Some(27);
    tick_carrier_sortie_phases(&mut w, 27);
    assert!(!carrier_recovery_busy(&w, wing));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
}

#[test]
fn air_hour_runtime_carrier_v164_readiness_save_and_legacy_recovery_deadline_remain_distinct() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    cycle(&mut w, carrier, enemy, 0, false);
    w.event_queue.script_military_hour = Some(26);
    tick_carrier_recoveries(&mut w, 26);
    tick_carrier_sortie_phases(&mut w, 26);
    let path = aoww_core::testkit::TempSave::new("v164-carrier-ready");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.air.hour_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert!(carrier_recovery_busy(&loaded, wing));
    cycle(&mut w, carrier, enemy, 3, false);
    cycle(&mut loaded, carrier, enemy, 3, false);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    let (mut legacy, legacy_wing, legacy_model, legacy_carrier, _) = fixture();
    record_carrier_recovery(&mut legacy, legacy_wing, legacy_carrier, 24, vec![(legacy_model, 7)]);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_recovery(&legacy, legacy_wing).unwrap().recover_hour, 27);
    tick_carrier_recoveries(&mut legacy, 26);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&legacy, legacy_wing), 7);
    assert!(legacy.air.hour_runtime.sorties.is_empty());
    tick_carrier_recoveries(&mut legacy, 27);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&legacy, legacy_wing), 0);
    assert!(w.air.air_service.aircraft_service.wing_assignment(wing).and_then(|a| a.batch_of(Some(model))).is_some());
}

#[test]
fn air_hour_runtime_carrier_completion_xp_is_daily_maximum_not_one_reward_per_cycle() {
    let (mut w, wing, _, carrier, enemy) = fixture();
    let (attack, _) = bomber(&mut w, carrier);
    // This witness needs two real nonterminal strikes. The native bombing
    // night factor makes the default ten-plane payload exceed this 100-HP hull.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).port_strike_damage_to_str = 0.01;
    cycle(&mut w, carrier, enemy, 0, false);
    let first = aoww_core::sim::air_training::air_wing_xp(&w, attack);
    assert!(w.air.hour_runtime.combat_receipts.iter().any(|r| r.wing == attack && r.carrier_ground_micro > 0));
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24));
    let first_hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    assert!(first_hp > 0.0 && first_hp < 100.0);
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().status, ShipStatus::Available);
    cycle(&mut w, carrier, enemy, 3, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(27));
    let second_hp = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    assert!(second_hp > 0.0 && second_hp < first_hp, "both actual sorties must damage the surviving enemy");
    assert_eq!(w.naval.runtime.ship(ShipId(enemy)).unwrap().status, ShipStatus::Available);
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, attack) - first).abs() < 1e-6);
    assert!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing) > 0);
    assert!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, attack) > 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original carrier battle rules")]
fn native_carrier_battle_rules_and_sortie_modifiers_are_loaded() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let d = &w.st.defines.carrier_battle;
    assert_eq!((d.combat_delay, d.default_stance, d.selected_stance_hours), (3, 2, 24));
    assert_eq!((d.air_damage_stats, d.air_damage_scale, d.strike_damage_multiplier, d.defensive_fighters), (0.5, 5.0, 12.0, 0.35));
    assert_eq!(d.offensive_ratios, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
}

#[test]
fn carrier_continuous_cycles_do_not_postpone_loss_replacement_after_full_save() {
    let (mut w, wing, model, carrier, enemy) = fixture();
    let deadline = w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after;
    assert_eq!(deadline, w.st.defines.carrier_transfer_reinforce_hours as u64);
    for offset in (0..=24).step_by(3) {
        cycle(&mut w, carrier, enemy, offset, false);
        assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(24 + offset));
        assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after, deadline);
    }
    assert!(apply_carrier_cycle_losses(&mut w, &BTreeMap::from([((0, wing, model), 3)])));
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 3).unwrap();
    w.event_queue.script_military_hour = Some(50);
    tick_carrier_recoveries(&mut w, 50);
    tick_carrier_sortie_phases(&mut w, 50);
    assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().count, 7);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 3);
    // Full current codec, with physical ledger, deck binding and readiness receipt.
    // world_bytes is a headerless comparison payload. A Bin reader starts at
    // version zero; the actual save header must select the current World schema.
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let mut loaded = w.clone();
    loaded.naval.carrier_air_wings.clear();
    loaded.naval.carrier_recoveries.clear();
    loaded.air.hour_runtime = Default::default();
    let mut reader = Bin::reader(bytes);
    let mut header = Header::default();
    reader.header(&mut header);
    assert_eq!(
        (header.provinces, header.states, header.countries, header.techs, header.events),
        (
            w.controller.len() as u32,
            w.st.states.len() as u32,
            w.st.n_countries as u32,
            w.st.tech.techs.len() as u32,
            w.st.events.events.len() as u32
        )
    );
    aoww_core::testkit::steps::state_all(&mut loaded, &mut reader);
    reader.done().unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    for world in [&mut w, &mut loaded] {
        world.event_queue.script_military_hour = Some(51);
        tick_carrier_sortie_phases(world, 51);
        reinforce_carrier_air_wings(world);
        assert_eq!(world.air.wings.iter().find(|a| a.id == wing).unwrap().count, 10);
        assert_eq!(world.air.air_service.aircraft_service.named_stock(0, model), 0);
        assert_eq!(world.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
        assert_eq!(world.pools.fighters[0], 10);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    cycle(&mut w, carrier, enemy, 27, false);
    cycle(&mut loaded, carrier, enemy, 27, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, carrier).unwrap().last_cycle_hour, Some(51));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

fn naval_night_world(bombing: f32, cas: f32, country: f32, xp: f32, equipment: f64) -> (World, u32, u32, u64, u64) {
    let (mut w, _, _, carrier, enemy) = fixture();
    // Feed the real assembler before creating this named model. Editing its
    // stored plan afterwards would invalidate immutable mission provenance.
    // Only the bomber fits torpedo; the fixture's existing gun fighter stays valid.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).aircraft_catalog)
        .as_mut()
        .unwrap()
        .modules
        .get_mut("torpedo")
        .unwrap()
        .add_stats
        .insert("night_penalty".into(), equipment.to_string());
    let (wing, model) = bomber(&mut w, carrier);
    assert!(aircraft_design_profiles_valid(&w));
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.stats.get("night_penalty"),
        Some(&equipment)
    );
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_bombing_night_factor = bombing;
    d.air_cas_night_factor = cas;
    d.port_strike_damage_to_str = 0.01; // Keep every reference below hull saturation.
    d.air_wing_experience_min.night_penalty = xp;
    d.air_wing_experience_max.night_penalty = xp;
    w.countries.country_mods[0].air_night_penalty = country;
    // new_wing inherits the base region and type's default mission. Explicitly
    // park this wing so the actual carrier order must supply its naval target.
    let standby = w.air.wings.iter_mut().find(|w| w.id == wing).unwrap();
    standby.mission = AirMission::None;
    standby.target_zone = None;
    assert_eq!(
        w.air.wings.iter().find(|w| w.id == wing).unwrap().target_zone,
        None,
        "standby deck orders must be evaluated as the actual naval mission"
    );
    assert!(air_operations::is_night(
        &w.st.map,
        aoww_core::sim::carrier_aircraft::carrier_location(&w, carrier).unwrap().province as usize,
        24
    ));
    (w, wing, model, carrier, enemy)
}

fn naval_night_holder_reward(w: &mut World, owner: u16, amount: f64) {
    let source = format!("add_equipment_bonus = {{ bonus = {{ test_plane = {{ night_penalty = {amount} instant = yes }} }} }}");
    let (tree, warnings) = aoww_core::pdx::parse(&source);
    assert!(warnings.is_empty());
    aoww_core::script::effect_dispatch::run_effects(w, &aoww_core::pdx::Script::from_block(&tree, &Default::default()), owner);
    assert!(
        w.countries
            .equipment_rewards
            .iter()
            .any(|r| r.country == owner && r.selector == "test_plane" && r.instant && r.bonus.get("night_penalty") == Some(&amount)),
        "actual scripted equipment grant must exist"
    );
}

fn naval_night_cycle(w: &mut World, wing: u32, model: u32, carrier: u64, enemy: u64, hour: u64) -> f64 {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    tick_carrier_recoveries(w, hour);
    tick_carrier_sortie_phases(w, hour);
    let frozen = sides(w, carrier, enemy);
    let groups = carrier_cycle_groups(w, carrier, 0, hour, 24);
    let planes = groups.iter().filter(|g| g.wing == wing && g.model == model).map(|g| g.group.planes as f64).sum::<f64>();
    assert!(planes > 0.0);
    let actual = *w.air.wings.iter().find(|w| w.id == wing).unwrap();
    let order = AirWing { mission: AirMission::NavalStrike, target_zone: Some(w.st.sea_zone_air_zone[0]), ..actual };
    let penalty = w.countries.country_mods[0].air_night_penalty as f64
        + air_wing_experience_bonus(w, wing).night_penalty as f64
        + aircraft_batch_equipment_modifier(w, &order, Some(model), "night_penalty");
    let base_effect = (1.0 - (1.0 - w.st.defines.air_bombing_night_factor as f64) * (1.0 + penalty).max(0.0)).clamp(0.0, 1.0);
    let reduction = w.countries.country_mods[0].air_carrier_night_penalty_reduction_factor as f64;
    let effect = (base_effect + (1.0 - base_effect) * reduction.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let d = &w.st.defines;
    let expected = planes
        * (aircraft_batch_payload(w, &order, Some(model), "naval_strike_targetting") / 10.0 * d.port_strike_targetting as f64)
            .clamp(0.0, 1.0)
        * aircraft_batch_payload(w, &order, Some(model), "naval_strike_attack")
        * d.port_strike_damage_to_str as f64
        * d.carrier_battle.strike_damage_multiplier as f64
        * effect;
    let before = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    let empty = BTreeSet::new();
    tick_carrier_battle_air(w, 0, hour, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
    let after = w.naval.runtime.ship(ShipId(enemy)).unwrap().hp;
    assert!(((before - after) as f64 - expected).abs() < 0.00002, "naval night damage {} expected {expected}", before - after);
    assert_eq!(w.air.wings.iter().find(|w| w.id == wing).unwrap().count, actual.count);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(actual.count));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0, "a sortie must not refund aircraft to reserve");
    let attributed = w
        .naval
        .battles
        .iter()
        .filter(|r| r.hour == Some(hour as u32))
        .flat_map(|r| &r.hits)
        .filter(|h| {
            h.attacker == ShipId(carrier)
                && h.target == ShipId(enemy)
                && h.weapon == aoww_core::naval_ship_combat::WeaponKind::CarrierAirStrike
        })
        .map(|h| h.damage as f64)
        .sum::<f64>();
    assert!((attributed - (before - after) as f64).abs() < 0.00002, "this actual air event credits only its applied hull loss");
    expected
}

#[test]
fn carrier_naval_night_uses_bombing_source_and_country_pilot_equipment_penalties_once() {
    for (bombing, cas, country, xp, equipment) in [
        (0.5, 0.1, 0.0, 0.0, 0.0),
        (0.5, 0.9, 0.0, 0.0, 0.0),
        (0.0, 0.9, 0.0, 0.0, 0.0),
        (0.25, 0.1, 0.0, 0.0, 0.0),
        (0.5, 0.1, -0.2, 0.0, 0.0),
        (0.5, 0.1, 0.0, -0.1, 0.0),
        (0.5, 0.1, 0.0, 0.0, 0.2),
        (0.5, 0.9, -0.2, 0.1, -0.1),
    ] {
        let (mut w, wing, model, carrier, enemy) = naval_night_world(bombing, cas, country, xp, equipment);
        let damage = naval_night_cycle(&mut w, wing, model, carrier, enemy, 24);
        if bombing == 0.0 {
            assert_eq!(damage, 0.0);
        } else {
            assert!(damage > 0.0);
        }
        let before = aoww_core::testkit::world_bytes(&w);
        let hash = aoww_core::sim::world_day::checksum(&w);
        let frozen = sides(&w, carrier, enemy);
        let empty = BTreeSet::new();
        tick_carrier_battle_air(&mut w, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    for holder in [0, 1] {
        let (mut w, wing, model, carrier, enemy) = naval_night_world(0.5, 0.9, 0.0, 0.0, 0.1);
        naval_night_holder_reward(&mut w, holder, 0.2);
        let original = *w.air.wings.iter().find(|w| w.id == wing).unwrap();
        let order = AirWing { mission: AirMission::NavalStrike, target_zone: Some(0), ..original };
        let expected = if holder == 0 { 0.3 } else { 0.1 };
        assert!(
            (aircraft_batch_equipment_modifier(&w, &order, Some(model), "night_penalty") - expected).abs() < 1e-9,
            "creator snapshot and current holder grant must combine once; the enemy's grant is isolated"
        );
        assert!(naval_night_cycle(&mut w, wing, model, carrier, enemy, 24) > 0.0);
        assert_eq!(
            w.air.wings.iter().find(|w| w.id == wing).unwrap().target_zone,
            None,
            "derived battle order must not rewrite the player's standby mission"
        );
    }
}

#[test]
fn carrier_naval_night_full_world_save_preserves_models_recovery_and_next_event_credit() {
    let (mut w, wing, model, carrier, enemy) = naval_night_world(0.5, 0.9, 0.0, 0.0, 0.2);
    naval_night_holder_reward(&mut w, 0, 0.1);
    let order = AirWing { mission: AirMission::NavalStrike, target_zone: Some(0), ..*w.air.wings.iter().find(|w| w.id == wing).unwrap() };
    assert!((aircraft_batch_equipment_modifier(&w, &order, Some(model), "night_penalty") - 0.3).abs() < 1e-9);
    assert!(naval_night_cycle(&mut w, wing, model, carrier, enemy, 24) > 0.0);
    let first = w.naval.battles.iter().filter(|r| r.hour == Some(24)).flat_map(|r| &r.hits).cloned().collect::<Vec<_>>();
    assert!(!first.is_empty());
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut loaded = w.clone();
    loaded.naval.carrier_recoveries.clear();
    loaded.air.hour_runtime = Default::default();
    loaded.naval.battles.clear();
    aoww_core::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    for world in [&mut w, &mut loaded] {
        let before = aoww_core::testkit::world_bytes(world);
        let frozen = sides(world, carrier, enemy);
        let empty = BTreeSet::new();
        tick_carrier_battle_air(world, 0, 24, 24, [&frozen[0], &frozen[1]], [&empty, &empty]);
        assert_eq!(aoww_core::testkit::world_bytes(world), before);
        assert!(naval_night_cycle(world, wing, model, carrier, enemy, 27) > 0.0);
        assert!(world.naval.battles.iter().any(|r| r.hour == Some(27) && !r.hits.is_empty()));
    }
    // Historical reports are transient, while the physical deck/hour receipt
    // is saved. Replaying the old hour must not re-issue an attribution event.
    assert_eq!(w.naval.battles.iter().filter(|r| r.hour == Some(24)).flat_map(|r| &r.hits).cloned().collect::<Vec<_>>(), first);
    assert!(!loaded.naval.battles.iter().any(|r| r.hour == Some(24)));
    assert_eq!(
        w.naval.battles.iter().filter(|r| r.hour == Some(27)).cloned().collect::<Vec<_>>(),
        loaded.naval.battles.iter().filter(|r| r.hour == Some(27)).cloned().collect::<Vec<_>>()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native night bombing and land-CAS sources")]
fn native_carrier_naval_night_uses_province_bombing_modifier_not_land_cas_define() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let source = aoww_core::pdx::read_text(&root.join("common/modifiers/00_static_modifiers.txt")).unwrap();
    let (tree, warnings) = aoww_core::pdx::parse(&source);
    assert!(warnings.is_empty());
    let targeting = tree.get_block("night").unwrap().get_f64("air_bombing_targetting").unwrap();
    assert_eq!(targeting, -0.5);
    let defines = aoww_core::pdx::read_text(&root.join("common/defines/00_defines.lua")).unwrap();
    let row = defines.lines().find(|line| line.trim_start().starts_with("CAS_NIGHT_ATTACK_FACTOR")).unwrap();
    assert!(row.contains("in land combats at night"));
    let cas = row.split("--").next().unwrap().split_once('=').unwrap().1.trim().trim_end_matches(',').parse::<f32>().unwrap();
    assert_eq!(cas, 0.1);
    let (mut w, wing, model, carrier, enemy) = naval_night_world((1.0 + targeting) as f32, cas, 0.0, 0.0, 0.0);
    assert!(naval_night_cycle(&mut w, wing, model, carrier, enemy, 24) > 0.0);
    // Installed coefficient/namespace witness through the physical carrier
    // caller; traffic and exact native target allocation are not proven here.
}

#[test]
fn a_carrier_that_changes_hands_takes_its_deck_wing_along() {
    let (mut w, wing, _model, carrier) = aoww_core::testkit::carrier::fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, carrier).unwrap();
    settle(&mut w, wing);
    let count = w.air.wings.iter().find(|a| a.id == wing).unwrap().count;
    assert!(count > 0);
    let total = |w: &World, c: usize| w.pools.fighters[c] + w.pools.cas[c] + w.pools.bombers[c] + w.pools.scouts[c] + w.pools.transports[c];
    let (before0, before1) = (total(&w, 0), total(&w, 1));
    w.naval.runtime.capture_ship(ShipId(carrier), 1).unwrap();
    reconcile_carrier_air_wings(&mut w);
    let moved = w.air.wings.iter().find(|a| a.id == wing).expect("the deck wing survives the transfer");
    assert_eq!((moved.owner, moved.count), (1, count));
    assert_eq!(total(&w, 0), before0 - count as i32);
    assert_eq!(total(&w, 1), before1 + count as i32);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), Some(carrier));
    assert!(synchronize_aircraft_service(&mut w).is_ok());
}

#[test]
fn air_carrier_night_penalty_reduction_factor_reduces_naval_night_penalty() {
    let (mut w, wing, model, carrier, enemy) = naval_night_world(0.2, 0.1, 0.0, 0.0, 0.0);
    let base_damage = naval_night_cycle(&mut w, wing, model, carrier, enemy, 24);
    assert!(base_damage > 0.0);
    let (mut w2, wing2, model2, carrier2, enemy2) = naval_night_world(0.2, 0.1, 0.0, 0.0, 0.0);
    w2.countries.country_mods[0].air_carrier_night_penalty_reduction_factor = 0.5;
    let reduced_damage = naval_night_cycle(&mut w2, wing2, model2, carrier2, enemy2, 24);
    assert!(reduced_damage > base_damage, "reduced penalty yields higher damage at night");
}

/// The dither seed wraps to its low byte; model or ship ids above 255 must not panic
/// (a checked narrowing did, 1006 does not fit in u8).
#[test]
fn dither_seed_wraps_instead_of_panicking_on_large_ids() {
    assert_eq!(low_byte(1006), 0xEE);
    assert_eq!(low_byte(0x1_00FF), 0xFF);
    assert_eq!(low_byte(u32::MAX), 0xFF);
    assert_eq!(low_byte(7), 7);
}

#[test]
fn reservation_batch_rechecks_the_next_snapshot_and_preserves_first_fleet() {
    let (mut w, wing, _, carrier, _) = fixture();
    let check = |w: &World| {
        let batch = aoww_sim_naval_air::carrier_battle::carrier_reservations(w);
        for row in &w.air.wings {
            assert_eq!(batch(row.id), carrier_internal_reserved(w, row.id));
        }
        assert!(!batch(u32::MAX));
        batch(wing)
    };
    assert!(check(&w));
    let runtime = w.naval.runtime.ship(ShipId(carrier)).unwrap().fleet.unwrap();
    let fleet = w.naval.fleet_registry.fleets.iter().position(|f| w.naval.fleets.get(&f.id) == Some(&runtime)).unwrap();
    let prior = w.naval.fleet_registry.fleets[fleet].mission_efficiency;
    w.naval.fleet_registry.fleets[fleet].mission_efficiency = 0;
    assert!(!check(&w));
    w.naval.fleet_registry.fleets[fleet].mission_efficiency = prior;
    assert!(check(&w));

    // Component-only alias. The index must select the first occurrence,
    // exactly as the direct lookup does, even if another row is active.
    let mut duplicate = w.naval.fleet_registry.fleets[fleet].clone();
    duplicate.id = u32::MAX;
    duplicate.mission_efficiency = 0;
    assert!(w.naval.fleets.insert(duplicate.id, runtime).is_none());
    w.naval.fleet_registry.fleets.insert(fleet, duplicate);
    assert!(!check(&w));
    w.naval.fleet_registry.fleets.swap(fleet, fleet + 1);
    assert!(check(&w));
}
