use super::*;

#[test]
fn agreement_round_trips_through_the_save_codec() {
    let mut lease = LendLease {
        sender: 1,
        receiver: 2,
        lines: vec![LendLeaseLine { kind: LEND_LEASE_FUEL, amount: 5, monthly: true, pending: 7, ..Default::default() }],
        since: 3,
        next_delivery: 33,
        delivered: vec![(0, 4)],
        produced_models: vec![(9, 2)],
        ..Default::default()
    };
    let mut w = Bin::writer();
    lease.state(&mut w);
    let mut r = Bin::reader(w.written().unwrap());
    let mut back = LendLease::default();
    back.state(&mut r);
    assert!(!r.is_err());
    assert_eq!(back, lease);
}

#[test]
fn convoy_archetype_maps_land_air_and_missile_types() {
    use crate::equipment_types::EquipmentType;
    assert_eq!(convoy_archetype(EquipmentType::InfantryWeapons), "infantry_equipment");
    assert_eq!(convoy_archetype(EquipmentType::Tanks), "medium_tank_chassis");
    assert_eq!(convoy_archetype(EquipmentType::Fighter), "small_plane_airframe");
    assert_eq!(convoy_archetype(EquipmentType::Cas), "small_plane_airframe");
    assert_eq!(convoy_archetype(EquipmentType::Scout), "medium_plane_airframe");
    assert_eq!(convoy_archetype(EquipmentType::Bomber), "large_plane_airframe");
    assert_eq!(convoy_archetype(EquipmentType::Transport), "large_plane_airframe");
    assert_eq!(convoy_archetype(EquipmentType::Train), "large_plane_airframe");
    assert_eq!(convoy_archetype(EquipmentType::GuidedMissile), "guided_missile_equipment");
    assert_eq!(convoy_archetype(EquipmentType::SamMissile), "sam_missile_equipment");
}

#[test]
fn valid_lend_lease_line_enforces_all_invariants() {
    let base = LendLeaseLine {
        kind: 0,
        amount: 100,
        monthly: true,
        percent: false,
        daily: false,
        remainder: 0,
        model: 0,
        pending: 0,
        once_accrued: false,
    };
    assert!(valid_lend_lease_line(&base, true, false));

    // Zero amount is invalid.
    assert!(!valid_lend_lease_line(&LendLeaseLine { amount: 0, ..base }, true, false));

    // Non-lend-lease equipment kind is rejected unless it is non-percent fuel.
    assert!(!valid_lend_lease_line(&base, false, false));
    let fuel = LendLeaseLine { kind: LEND_LEASE_FUEL, ..base };
    assert!(valid_lend_lease_line(&fuel, false, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { percent: true, ..fuel }, false, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { model: 1, ..fuel }, false, false));

    // Percent bounds: 1000 allowed, 1001 rejected.
    assert!(valid_lend_lease_line(&LendLeaseLine { percent: true, amount: 1000, ..base }, true, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { percent: true, amount: 1001, ..base }, true, false));

    // Daily requires monthly.
    assert!(!valid_lend_lease_line(&LendLeaseLine { daily: true, monthly: false, ..base }, true, false));

    // Remainder < 1000 and only allowed on daily+percent lines.
    assert!(valid_lend_lease_line(&LendLeaseLine { daily: true, monthly: true, percent: true, remainder: 999, ..base }, true, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { daily: true, monthly: true, percent: true, remainder: 1000, ..base }, true, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { remainder: 1, ..base }, true, false));

    // once_accrued requires !monthly && pending > 0.
    assert!(valid_lend_lease_line(&LendLeaseLine { monthly: false, once_accrued: true, pending: 1, ..base }, true, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { monthly: true, once_accrued: true, pending: 1, ..base }, true, false));
    assert!(!valid_lend_lease_line(&LendLeaseLine { monthly: false, once_accrued: true, pending: 0, ..base }, true, false));

    // Missiles require a specific model > 0.
    assert!(!valid_lend_lease_line(&base, true, true));
    assert!(valid_lend_lease_line(&LendLeaseLine { model: 42, ..base }, true, true));
}
