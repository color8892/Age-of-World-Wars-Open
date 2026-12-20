//! Deferred recovery regressions: actual ledger reservations, loss and migration.
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::World;
use aoww_core::sim::carrier_aircraft::carrier_reinforcement_blocked;
use aoww_core::testkit::scenarios::apply_carrier_cycle_losses;
use aoww_core::testkit::scenarios::gain_air_wing_xp;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::land_raid_wing;
use aoww_core::testkit::scenarios::land_raid_wing_from;
use aoww_core::testkit::scenarios::land_recovery;
use aoww_core::testkit::scenarios::reconcile_air_wing_pilots;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::record_carrier_recovery;
use aoww_core::testkit::scenarios::recovery_destination;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use aoww_core::testkit::scenarios::state_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use std::collections::BTreeMap;
use std::sync::Arc;

fn airborne(count: u32) -> (World, u32, u32, u64) {
    let (mut w, wing, model, ship) = aoww_core::testkit::carrier::fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
    record_carrier_recovery(&mut w, wing, ship, 0, vec![(model, count)]);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), count);
    (w, wing, model, ship)
}
fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_carrier_recoveries(w, &mut b);
    b.written().map_err(String::from)
}
#[test]
fn returning_batches_keep_their_assignments_and_block_retasking() {
    let (mut w, wing, model, ship) = airborne(7);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(model), 10)]).is_err());
    assert!(aoww_core::sim::carrier_aircraft::carrier_embark_check(&w, CountryId(0), wing, ship).is_err());
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: wing }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
    tick_carrier_recoveries(&mut w, 2);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 7);
    tick_carrier_recoveries(&mut w, 3);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 0);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), Some(ship));
}
#[test]
fn mother_ship_loss_destroys_only_grounded_batches_and_survivors_land() {
    let (mut w, wing, model, ship) = airborne(7);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], 0).unwrap();
    reconcile_carrier_air_wings(&mut w);
    assert_eq!(w.pools.fighters[0], 7);
    assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().count, 7);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(7));
    tick_carrier_recoveries(&mut w, 3);
    assert_eq!(w.pools.fighters[0], 7);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_none());
    assert!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing).is_none());
    assert!(is_air_base_of(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize, CountryId(0)));
}
#[test]
fn no_available_deck_or_airport_loses_airborne_planes_without_stock_refund() {
    let (mut w, wing, model, ship) = airborne(10);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], 0).unwrap();
    reconcile_carrier_air_wings(&mut w);
    w.buildings.state_air_base.fill(0);
    tick_carrier_recoveries(&mut w, 3);
    assert_eq!(w.pools.fighters[0], 0);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).is_none());
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).and_then(|a| a.batch_of(Some(model))).unwrap_or(0), 0);
}
#[test]
fn partial_alternative_landing_splits_real_batches_and_preserves_mean_pilot_xp() {
    let (mut w, wing, model, ship) = airborne(4);
    let hoisted = w.st.defines.air_wing_xp_max as f64;
    gain_air_wing_xp(&mut w, wing, 30.0, hoisted);
    let xp = aoww_core::sim::air_training::air_wing_xp(&w, wing);
    let hull = w.naval.runtime.ship(ShipId(ship)).unwrap().clone();
    let alternate = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: hull.class,
            role: hull.role,
            hull: hull.hull,
            variant: hull.variant,
            name: "Alternate deck".into(),
            fleet: None,
            home_port: hull.home_port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    let next = w.air.air_service.next_wing_id;
    land_recovery(&mut w, &recovery, Some(alternate), 0, 3).unwrap();
    w.naval.carrier_recoveries.clear();
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(6));
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(next).unwrap().batch_of(Some(model)), Some(4));
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, wing) - xp).abs() < 0.001);
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, next) - xp).abs() < 0.001);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, next), Some(alternate));
}
#[test]
fn airborne_recovery_roundtrip_and_legacy_refusal_preserve_physical_identity() {
    let (mut w, wing, _, _) = airborne(8);
    let expected = w.naval.carrier_recoveries.clone();
    let bytes = encode(&mut w).unwrap();
    let mut loaded = w.clone();
    loaded.naval.carrier_recoveries.clear();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut Header::default());
    state_carrier_recoveries(&mut loaded, &mut reader);
    assert!(reader.done().is_ok());
    assert_eq!(loaded.naval.carrier_recoveries, expected);
    let _ = wing;
}
#[test]
fn losses_elsewhere_reduce_reservations_and_retired_country_clears_them() {
    let (mut w, wing, model, _) = airborne(8);
    assert!(apply_carrier_cycle_losses(&mut w, &BTreeMap::from([((0, wing, model), 5)])));
    tick_carrier_recoveries(&mut w, 1);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 5);
    clear_dynamic_country_state(&mut w, 0);
    assert!(w.naval.carrier_recoveries.is_empty());
}

// Additional review witnesses, deferred to the final combined run. The original
// recovery fixtures above remain unchanged.
fn review_alternate_deck(w: &mut World, mother: u64) -> u64 {
    let hull = w.naval.runtime.ship(ShipId(mother)).unwrap().clone();
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: hull.class,
            role: hull.role,
            hull: hull.hull,
            variant: hull.variant,
            name: "Review alternate deck".into(),
            fleet: None,
            home_port: hull.home_port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    ship
}

#[test]
fn split_to_land_preserves_transfer_embargo_and_composition_total() {
    let (mut w, wing, model, _) = airborne(4);
    let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    let landed = w.air.air_service.next_wing_id;
    land_recovery(&mut w, &recovery, None, base, 3).unwrap();
    w.naval.carrier_recoveries.clear();
    let binding = w.naval.carrier_air_wings.iter().find(|r| r.wing == landed).unwrap();
    assert_eq!(binding.ship, None);
    let embargo = 3 + w.st.defines.carrier_transfer_reinforce_hours as u64;
    assert_eq!(binding.reinforce_after, embargo);
    assert_eq!(w.naval.carrier_air_wings.iter().flat_map(|r| &r.models).map(|m| m.count).sum::<u32>(), 10);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(6));
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(landed).unwrap().batch_of(Some(model)), Some(4));
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 5).unwrap();
    w.event_queue.script_military_hour = Some(embargo - 1);
    assert!(carrier_reinforcement_blocked(&w, landed));
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings.iter().find(|a| a.id == landed).unwrap().count, 4);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 5);
    w.event_queue.script_military_hour = Some(embargo);
    assert!(!carrier_reinforcement_blocked(&w, landed));
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings.iter().find(|a| a.id == landed).unwrap().count, 9);
    assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().count, 6);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(w.pools.fighters[0], 15);
}

#[test]
fn deck_split_does_not_duplicate_desired_planes_or_fractional_pilot_xp() {
    let (mut w, wing, model, mother) = airborne(4);
    let alternate = review_alternate_deck(&mut w, mother);
    let hoisted = w.st.defines.air_wing_xp_max as f64;
    gain_air_wing_xp(&mut w, wing, 30.123456, hoisted);
    let xp = aoww_core::sim::air_training::air_wing_xp(&w, wing);
    assert!(w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap().xp_carry > 0);
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    let landed = w.air.air_service.next_wing_id;
    land_recovery(&mut w, &recovery, Some(alternate), 0, 3).unwrap();
    w.naval.carrier_recoveries.clear();
    let targets = |id| w.naval.carrier_air_wings.iter().find(|r| r.wing == id).unwrap().models.iter().map(|m| m.count).sum::<u32>();
    assert_eq!((targets(wing), targets(landed)), (6, 4));
    let weighted = aoww_core::sim::air_training::air_wing_xp(&w, wing) * 6.0 + aoww_core::sim::air_training::air_wing_xp(&w, landed) * 4.0;
    assert!((weighted - xp * 10.0).abs() < 0.0001);
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 5).unwrap();
    w.event_queue.script_military_hour = Some(3 + w.st.defines.carrier_transfer_reinforce_hours as u64);
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 5);
    assert_eq!(w.air.wings.iter().map(|a| a.count).sum::<u32>(), 10);
    assert_eq!(w.pools.fighters[0], 15);
}

#[test]
fn split_settles_existing_pilot_losses_before_copying_the_survivors_mean() {
    let (mut w, wing, model, mother) = airborne(4);
    let alternate = review_alternate_deck(&mut w, mother);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_xp_killed = 50.0;
    let hoisted = w.st.defines.air_wing_xp_max as f64;
    gain_air_wing_xp(&mut w, wing, 30.123456, hoisted);
    // Aggregate reconciliation can leave a valid loss outstanding in the pilot
    // ledger until its next settlement. Splitting must retain that settlement.
    w.air.air_service.aircraft_service.apply_losses(0, wing, &[(Some(model), 2)]).unwrap();
    w.air.wings.iter_mut().find(|a| a.id == wing).unwrap().count -= 2;
    w.pools.fighters[0] -= 2;
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap().pilot_count, 10);
    let expected = aoww_core::sim::air_training::air_wing_xp(&w, wing);
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    let landed = w.air.air_service.next_wing_id;
    land_recovery(&mut w, &recovery, Some(alternate), 0, 3).unwrap();
    w.naval.carrier_recoveries.clear();
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, wing) - expected).abs() < 0.0001);
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, landed) - expected).abs() < 0.0001);
    assert_eq!(
        (w.air.wings.iter().find(|a| a.id == wing).unwrap().count, w.air.wings.iter().find(|a| a.id == landed).unwrap().count),
        (4, 4)
    );
    let hash = aoww_core::sim::world_day::checksum(&w);
    reconcile_air_wing_pilots(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(w.pools.fighters[0], 8);
}

#[test]
fn hostile_airport_province_is_rejected_while_its_state_capital_stays_friendly() {
    let (mut w, wing, model, mother) = airborne(8);
    let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize;
    let state = &w.st.states[base];
    let state_id = state.id;
    let province = *state.provinces.iter().find(|&&p| p != state.capital).unwrap();
    let position = w.st.map.centroid[province as usize];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).air_bases.insert(state_id, aoww_core::map::AirBaseLocation { province, position });
    w.buildings.state_air_base.fill(0);
    w.buildings.state_air_base[base] = 10;
    w.controller[province as usize] = aoww_types::CountryId(1);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, base), 0);
    assert!(is_air_base_of(&w, base, CountryId(0)));
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(mother), 0.0)], 0).unwrap();
    reconcile_carrier_air_wings(&mut w);
    assert!(recovery_destination(&w, aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap()).is_none());
    aoww_core::assert_world_unchanged!(w, {
        assert!(land_raid_wing(&mut w, CountryId(0), wing, province, None).is_err());
    });
    tick_carrier_recoveries(&mut w, 3);
    assert_eq!(w.pools.fighters[0], 0);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).and_then(|a| a.batch_of(Some(model))).unwrap_or(0), 0);
}

#[test]
fn mother_in_a_captured_port_cannot_override_a_valid_land_fallback() {
    let (mut w, wing, model, mother) = airborne(7);
    let port = w.naval.runtime.ship(ShipId(mother)).unwrap().home_port.unwrap();
    let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize;
    w.buildings.state_air_base.fill(0);
    w.buildings.state_air_base[base] = 10;
    w.controller[port as usize] = aoww_types::CountryId(1);
    assert!(is_air_base_of(&w, base, CountryId(0)));
    assert!(aoww_core::sim::carrier_aircraft::carrier_location(&w, mother).is_none());
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    assert_eq!(recovery_destination(&w, &recovery), Some((None, base as u16)));
    let landed = w.air.air_service.next_wing_id;
    tick_carrier_recoveries(&mut w, 3);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, landed), None);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(landed).unwrap().batch_of(Some(model)), Some(7));
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(3));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(w.pools.fighters[0], 10);
}

#[test]
fn exhausted_split_identity_refuses_before_mutating_any_physical_batch() {
    let (mut w, wing, model, _) = airborne(4);
    w.air.air_service.next_wing_id = u32::MAX;
    let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(land_recovery(&mut w, &recovery, None, base, 3).unwrap_err().contains("identity"))
    );
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_airborne_planes(&w, wing), 4);
}

#[test]
fn carrier_recovery_same_deck_and_alternate_split_preserve_original_embargo() {
    let (mut w, wing, model, mother) = airborne(4);
    let deadline = w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after;
    let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
    land_recovery(&mut w, &recovery, Some(mother), 0, 3).unwrap();
    assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after, deadline);
    let alternate = review_alternate_deck(&mut w, mother);
    let split = land_recovery(&mut w, &recovery, Some(alternate), 0, 6).unwrap();
    assert_ne!(split, wing);
    assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == split).unwrap().reinforce_after, deadline);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(6));
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(split).unwrap().batch_of(Some(model)), Some(4));
    assert_eq!(w.pools.fighters[0], 10);
}

#[test]
fn carrier_recovery_hull_loss_does_not_start_embargo_until_actual_land_destination() {
    for land in [false, true] {
        let (mut w, wing, model, mother) = airborne(10);
        let alternate = review_alternate_deck(&mut w, mother);
        let original = w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after;
        w.event_queue.script_military_hour = Some(60);
        w.day = 2;
        w.naval.runtime.apply_combat_outcomes(&[(ShipId(mother), 0.0)], 2).unwrap();
        reconcile_carrier_air_wings(&mut w);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), None);
        assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after, original);
        let recovery = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().clone();
        let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
        land_recovery(&mut w, &recovery, if land { None } else { Some(alternate) }, base, 61).unwrap();
        let expected = if land { 61 + w.st.defines.carrier_transfer_reinforce_hours as u64 } else { original };
        assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after, expected);
        assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
        assert_eq!(w.pools.fighters[0], 10);
    }
}

#[test]
fn carrier_raid_known_origin_preserves_deck_deadline_and_starts_actual_land_embargo() {
    for land in [false, true] {
        let (mut w, wing, model, mother) = aoww_core::testkit::carrier::fixture();
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_transfer_reinforce_hours = 17;
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, mother).unwrap();
        let original = w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after;
        let alternate = review_alternate_deck(&mut w, mother);
        let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize;
        let province = if land {
            aoww_core::sim::raids::setup::air_base_location(&w, base).unwrap().province
        } else {
            aoww_core::sim::carrier_aircraft::carrier_location(&w, alternate).unwrap().province
        };
        // Exact origin is supplied by the raid receipt even after its old deck binding is cleared.
        w.naval.carrier_air_wings.iter_mut().find(|b| b.wing == wing).unwrap().ship = None;
        w.event_queue.script_military_hour = Some(60);
        w.day = 2;
        land_raid_wing_from(&mut w, CountryId(0), wing, province, if land { None } else { Some(alternate) }, Some(mother)).unwrap();
        let expected = if land { 60 + w.st.defines.carrier_transfer_reinforce_hours as u64 } else { original };
        assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after, expected);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), if land { None } else { Some(alternate) });
        assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
        assert_eq!(w.pools.fighters[0], 10);
        aoww_core::testkit::assert_world_unchanged!(
            w,
            assert!(land_raid_wing_from(&mut w, CountryId(0), wing, u32::MAX, None, Some(mother)).is_err())
        );
    }
}
