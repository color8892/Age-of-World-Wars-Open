//! Operation order on the engine's represented current f32 ship stats.
//! Role predicates, missile decks and native fixed-point source precision are
//! deliberately outside these witnesses.
use aoww_core::save::Bin;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::World;
use aoww_core::sim::naval_construction;
use aoww_core::testkit::carrier::fixture as carrier_test_world;
use aoww_core::testkit::scenarios::aircraft_base_available;
use aoww_core::testkit::scenarios::aircraft_base_crowding;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::reinforce_carrier_air_wings;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn surface_size(w: &mut World, size: f64) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut("test_carrier")
        .unwrap()
        .stats
        .insert("carrier_size".into(), size as f32);
}
fn submarine_size(w: &mut World, size: f64) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .modules
        .get_mut("sub_deck")
        .unwrap()
        .add_stats
        .insert("submarine_carrier_size".into(), size as f32);
}
fn full(w: &World) -> Vec<u8> {
    let mut copy = w.clone();
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(&copy));
    aoww_core::testkit::steps::state_all(&mut copy, &mut b);
    b.written().unwrap()
}

#[test]
fn carrier_capacity_truncates_surface_and_submarine_stats_before_their_independent_increments() {
    let (mut w, _, _, ship) = carrier_test_world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 10;
    for (size, expected) in [(0.9, 0), (1.0, 10), (1.9, 10), (2.9, 20)] {
        surface_size(&mut w, size);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), expected, "surface size {size}");
    }
    let (mut sub, _, _, subship) = aoww_core::testkit::submarine_carrier_world();
    submarine_size(&mut sub, 1.9);
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut sub.st).defines);
    defines.carrier_size_increment = 100;
    defines.submarine_carrier_size_increment = 3;
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&sub, subship), 3);
    Arc::make_mut(&mut Arc::make_mut(&mut sub.st).defines).submarine_carrier_size_increment = 6;
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&sub, subship), 6);
    // Safety of this engine's public u32 physical capacity domain only;
    // these are not native signed overflow/negative-stat semantics.
    for invalid in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
        surface_size(&mut w, invalid);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 0, "unsupported physical size {invalid}");
    }
    surface_size(&mut w, 2.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = i32::MAX;
    assert_eq!(
        aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),
        0,
        "checked signed product cannot become a huge unsigned deck"
    );
}

#[test]
fn carrier_capacity_truncates_after_frozen_equipment_bonus_not_before_stat_assembly() {
    let (mut w, _, _, ship) = carrier_test_world();
    surface_size(&mut w, 2.0);
    w.naval.equipment_snapshots.insert(
        ship,
        naval_construction::NavalEquipmentSnapshot {
            equipment_bonus: BTreeMap::from([("carrier_size".into(), 0.45)]),
            ..Default::default()
        },
    );
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 20, "current2.9 truncates to2 before increment10");
    surface_size(&mut w, 1.5);
    w.naval.equipment_snapshots.get_mut(&ship).unwrap().equipment_bonus.insert("carrier_size".into(), 0.5);
    assert_eq!(
        aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),
        20,
        "current2.25 is assembled before truncation, not trunc(1.5)*1.5"
    );
    let (mut sub, _, _, subship) = aoww_core::testkit::submarine_carrier_world();
    submarine_size(&mut sub, 1.0);
    sub.naval.equipment_snapshots.insert(
        subship,
        naval_construction::NavalEquipmentSnapshot {
            equipment_bonus: BTreeMap::from([("submarine_carrier_size".into(), 0.9), ("carrier_size".into(), 100.0)]),
            ..Default::default()
        },
    );
    assert_eq!(
        aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&sub, subship),
        3,
        "fitted submarine1.9 uses only its own stat/increment"
    );
}

#[test]
fn carrier_capacity_real_embark_command_refuses_atomically_then_keeps_planes_when_capacity_falls() {
    let (mut w, wing, model, ship) = carrier_test_world();
    surface_size(&mut w, 1.9);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 6;
    assert_eq!(
        aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),
        6,
        "multiply-first would incorrectly admit this10-plane wing on11 slots"
    );
    let command = Command::AirNavy(aoww_core::sim::AirNavyCommand::EmbarkAirWing { owner: CountryId(0), wing_id: wing, ship });
    let before = aoww_core::testkit::world_bytes(&w);
    let stock = w.air.air_service.aircraft_service.snapshot();
    assert!(aoww_core::sim::player_operations::player_operation_validate(&w, &command).unwrap_err().to_string().contains("capacity"));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    // The actual player rejects at preflight and never submits a refused
    // command to the batch-wide reconciliation pipeline. The domain handler
    // independently retains the same atomic refusal.
    assert!(
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap_err().to_string().contains("capacity")
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), stock);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 10;
    aoww_core::sim::player_operations::player_operation_validate(&w, &command).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), Some(ship));
    let physical = w.air.air_service.aircraft_service.snapshot();
    let fighters = w.pools.fighters.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 6;
    reconcile_carrier_air_wings(&mut w);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 10);
    assert_eq!(w.pools.fighters, fighters);
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
    let actual = *w.air.wings.iter().find(|row| row.id == wing).unwrap();
    assert!((aircraft_base_crowding(&w, &actual) - 0.6).abs() < 1e-12);
    // Deployments can reorder the roster. Neither a stale slot nor a
    // different wing at that slot may change the count on this deck.
    for offset in 1..=16 {
        let mut extra = actual;
        extra.id = wing + offset;
        extra.count = 1;
        w.air.wings.push(extra);
    }
    w.air.wings.reverse();
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 10);
    w.air.wings.retain(|row| row.id != wing);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 0);
}

#[test]
fn carrier_capacity_full_current_restore_preserves_fractional_snapshot_and_overcrowded_physical_manifest() {
    let (mut w, wing, model, ship) = carrier_test_world();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::EmbarkAirWing { owner: CountryId(0), wing_id: wing, ship })],
    );
    w.naval.equipment_snapshots.insert(
        ship,
        naval_construction::NavalEquipmentSnapshot {
            equipment_bonus: BTreeMap::from([("carrier_size".into(), -0.25)]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 6;
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 6, "current1.5 truncates to1");
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 10);
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path =
        std::env::temp_dir().join(format!("aoww-carrier-capacity-{}-{}.aoww", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let bytes = full(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.carrier_air_wings.clear();
    loaded.naval.equipment_snapshots.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(full(&loaded), bytes);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&loaded, wing), Some(ship));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&loaded, ship), 6);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&loaded, ship), 10);
    assert_eq!(loaded.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(model)), Some(10));
    assert_eq!(loaded.naval.equipment_snapshots.get(&ship), w.naval.equipment_snapshots.get(&ship));
    let actual = *loaded.air.wings.iter().find(|row| row.id == wing).unwrap();
    assert!((aircraft_base_crowding(&loaded, &actual) - 0.6).abs() < 1e-12);
}

#[test]
fn carrier_capacity_zero_slots_preserve_fitted_deck_planes_full_save_and_legal_land_return() {
    for submarine in [false, true] {
        let (mut w, wing, model, ship) = if submarine { aoww_core::testkit::submarine_carrier_world() } else { carrier_test_world() };
        if submarine {
            submarine_size(&mut w, 1.0);
        } else {
            surface_size(&mut w, 1.0);
        }
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
        w.day = 3; // Clear the actual land/carrier reinforcement embargo.
        change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 1).unwrap();
        let held = if submarine { 2 } else { 10 };
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), held);
        let key = if submarine { "submarine_carrier_size" } else { "carrier_size" };
        w.naval.equipment_snapshots.insert(
            ship,
            naval_construction::NavalEquipmentSnapshot { equipment_bonus: BTreeMap::from([(key.into(), -0.25)]), ..Default::default() },
        );
        assert_eq!(
            aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),
            0,
            "fitted1 with snapshot-25% has current0.75, not a missing hangar"
        );
        let physical = w.air.air_service.aircraft_service.snapshot();
        let fighters = w.pools.fighters.clone();
        reconcile_carrier_air_wings(&mut w);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), held);
        assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical);
        assert_eq!(w.pools.fighters, fighters);
        let actual = *w.air.wings.iter().find(|row| row.id == wing).unwrap();
        assert!(!aircraft_base_available(&w, &actual));
        assert_eq!(aircraft_base_crowding(&w, &actual), 0.0);
        let path = aoww_core::testkit::TempSave::new("zero-carrier-capacity");
        let bytes = full(&w);
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut loaded = w.clone();
        loaded.naval.carrier_air_wings.clear();
        loaded.naval.equipment_snapshots.clear();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
        assert_eq!(full(&loaded), bytes);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&loaded, ship), 0);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&loaded, ship), held);
        assert_eq!(loaded.air.air_service.aircraft_service.snapshot(), physical);

        // Give the surface wing a genuine one-plane loss; the submarine wing
        // already has a2/3 deficit. A positive-capacity control actually spends
        // the named reserve, so the zero-slot refusal is not a full-wing no-op.
        if !submarine {
            loaded.air.air_service.aircraft_service.apply_losses(0, wing, &[(Some(model), 1)]).unwrap();
            loaded.air.wings.iter_mut().find(|row| row.id == wing).unwrap().count -= 1;
            loaded.pools.fighters[0] -= 1;
        }
        let before_count = loaded.air.wings.iter().find(|row| row.id == wing).unwrap().count;
        assert_eq!(loaded.air.air_service.aircraft_service.named_stock(0, model), 1);
        let mut control = loaded.clone();
        control.naval.equipment_snapshots.get_mut(&ship).unwrap().equipment_bonus.insert(key.into(), 0.0);
        reinforce_carrier_air_wings(&mut control);
        assert_eq!(control.air.air_service.aircraft_service.named_stock(0, model), 0);
        assert_eq!(control.air.wings.iter().find(|row| row.id == wing).unwrap().count, before_count + 1);
        let before_refill = loaded.air.air_service.aircraft_service.snapshot();
        let fighters = loaded.pools.fighters.clone();
        reinforce_carrier_air_wings(&mut loaded);
        assert_eq!(loaded.air.air_service.aircraft_service.snapshot(), before_refill);
        assert_eq!(loaded.pools.fighters, fighters);
        assert_eq!(loaded.air.wings.iter().find(|row| row.id == wing).unwrap().count, before_count);
        let base = loaded.air.wings.iter().find(|row| row.id == wing).unwrap().base_state;
        let command =
            Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: wing, new_base_state: base });
        aoww_core::sim::player_operations::player_operation_validate(&loaded, &command).unwrap();
        let _ = aoww_core::sim::world_commands::apply_commands(&mut loaded, &[command]);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&loaded, wing), None);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&loaded, ship), 0);
        assert_eq!(loaded.air.air_service.aircraft_service.snapshot(), before_refill);
        assert_eq!(loaded.air.wings.iter().find(|row| row.id == wing).unwrap().count, before_count);
        let landed = *loaded.air.wings.iter().find(|row| row.id == wing).unwrap();
        assert!(aircraft_base_available(&loaded, &landed));
        full(&loaded);
    }
}
