use super::*;

fn ship(id: u64, owner: u16, port: u32) -> RepairCandidate {
    RepairCandidate {
        ship: ShipId(id),
        owner,
        port: Some(port),
        hp: 50.0,
        hp_max: 100.0,
        location: RepairLocation::InPort,
        access: PortAccess::Allowed,
    }
}
fn country(owner: u16, docks: u32, limit: u32) -> CountryBudget {
    CountryBudget { owner, available_dockyards: docks, repair_limit: limit }
}
fn port(id: u32, slots: u32) -> PortBudget {
    PortBudget { port: id, available_slots: slots }
}
fn rules() -> ScheduleRules {
    // Test fixture only: not a vanilla HP/dockyard conversion assertion.
    ScheduleRules { dockyards_per_ship: 1, port_slots_per_ship: 1, daily_hp_fraction: 0.05 }
}
fn plan(c: &[RepairCandidate], b: &[CountryBudget], p: &[PortBudget]) -> RepairSchedule {
    schedule_repairs(42, c, b, p, rules()).unwrap()
}

#[test]
fn allied_port_charges_controller_and_shares_its_national_ceiling() {
    let candidates = [ship(1, 1, 10), ship(2, 0, 10), ship(3, 1, 20)];
    let countries = [country(0, 3, 1), country(1, 0, 0)];
    let ports = [port(10, 3), port(20, 3)];
    let policy = RepairPolicy {
        dockyard_owners: BTreeMap::from([(10, 0), (20, 1)]),
        daily_hp_fractions: BTreeMap::from([(0, 0.01), (1, 0.2)]),
        ..Default::default()
    };
    let schedule = schedule_repairs_with_policy(42, &candidates, &countries, &ports, rules(), &policy).unwrap();
    assert_eq!(schedule.assignments.len(), 1);
    let assignment = &schedule.assignments[0];
    assert_eq!((assignment.ship, assignment.owner, assignment.budget_owner), (ShipId(1), 1, 0));
    assert_eq!(assignment.hp_after, 70.0);
    assert_eq!((schedule.countries[0].repair_used, schedule.countries[0].production_available), (1, 2));
    assert_eq!(schedule.countries[1].repair_used, 0);
    assert!(schedule.waiting.iter().all(|wait| wait.reason == WaitReason::CountryDockyardLimit));
    let mut reversed = candidates;
    reversed.reverse();
    assert_eq!(schedule, schedule_repairs_with_policy(42, &reversed, &countries, &ports, rules(), &policy).unwrap());
}

#[test]
fn allied_port_supplier_validation_and_disabled_slots() {
    let candidates = [ship(1, 1, 10)];
    let countries = [country(0, 3, 3), country(1, 3, 3)];
    for (port_id, owner) in [(10, 99), (99, 0)] {
        let policy = RepairPolicy { dockyard_owners: BTreeMap::from([(port_id, owner)]), ..Default::default() };
        let errors = schedule_repairs_with_policy(42, &candidates, &countries, &[port(10, 1)], rules(), &policy).unwrap_err();
        assert!(errors.contains(&InputError::InvalidPortDockyardOwner { port: port_id, owner }));
    }
    let policy = RepairPolicy { dockyard_owners: BTreeMap::from([(10, 0)]), ..Default::default() };
    let schedule = schedule_repairs_with_policy(42, &candidates, &countries, &[port(10, 0)], rules(), &policy).unwrap();
    assert!(schedule.assignments.is_empty());
    assert_eq!(schedule.waiting[0].reason, WaitReason::PortSlotLimit);
    assert!(schedule.countries.iter().all(|country| country.repair_used == 0));
}

#[test]
fn shared_port_slots_are_spent_once_across_countries_by_ship_id() {
    let result = plan(&[ship(9, 0, 10), ship(2, 1, 10)], &[country(0, 4, 4), country(1, 4, 4)], &[port(10, 1)]);
    assert_eq!(result.assignments.iter().map(|a| a.ship).collect::<Vec<_>>(), vec![ShipId(2)]);
    assert_eq!(result.waiting, vec![WaitingShip { ship: ShipId(9), reason: WaitReason::PortSlotLimit }]);
    assert_eq!(result.ports[0].used_slots, 1);
    assert_eq!(result.countries[0].repair_used, 0);
    assert_eq!(result.countries[1].repair_used, 1);
}

#[test]
fn national_limit_spans_ports_and_unused_ceiling_stays_available_for_production() {
    let result = plan(&[ship(8, 0, 20), ship(2, 0, 10)], &[country(0, 7, 1)], &[port(10, 3), port(20, 3)]);
    assert_eq!(result.assignments[0].ship, ShipId(2));
    assert_eq!(result.waiting[0].reason, WaitReason::CountryDockyardLimit);
    assert_eq!(result.countries[0].production_available, 6);
    assert_eq!(result.ports[1].remaining_slots, 3);
    let empty = plan(&[], &[country(0, 7, 5)], &[port(10, 3)]);
    assert_eq!(empty.countries[0].production_available, 7);
}

#[test]
fn country_cannot_borrow_another_countrys_unused_dockyards() {
    let result = plan(&[ship(1, 0, 10), ship(2, 1, 10)], &[country(0, 0, 10), country(1, 5, 5)], &[port(10, 5)]);
    assert_eq!(result.waiting[0].reason, WaitReason::CountryDockyardLimit);
    assert_eq!(result.assignments[0].owner, 1);
    assert_eq!(result.countries[1].production_available, 4);
}

#[test]
fn all_input_orders_and_repeated_previews_produce_identical_results() {
    let ships = [ship(9, 0, 20), ship(3, 1, 10), ship(1, 0, 10)];
    let budgets = [country(0, 3, 1), country(1, 3, 2)];
    let ports = [port(10, 1), port(20, 2)];
    let expected = plan(&ships, &budgets, &ports);
    for permutation in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        for reverse_country in [false, true] {
            for reverse_port in [false, true] {
                let cs = permutation.map(|i| ships[i]);
                let bs = if reverse_country { [budgets[1], budgets[0]] } else { budgets };
                let ps = if reverse_port { [ports[1], ports[0]] } else { ports };
                assert_eq!(plan(&cs, &bs, &ps), expected);
            }
        }
    }
    assert_eq!(plan(&ships, &budgets, &ports), expected);
    assert_eq!(ships, [ship(9, 0, 20), ship(3, 1, 10), ship(1, 0, 10)]);
}

#[test]
fn zero_budgets_and_policy_limits_do_not_create_free_work() {
    for budget in [country(0, 0, 5), country(0, 5, 0)] {
        let result = plan(&[ship(1, 0, 10)], &[budget], &[port(10, 5)]);
        assert!(result.assignments.is_empty());
        assert_eq!(result.waiting[0].reason, WaitReason::CountryDockyardLimit);
        assert_eq!(result.ports[0].used_slots, 0);
    }
    let result = plan(&[ship(1, 0, 10)], &[country(0, 5, 5)], &[port(10, 0)]);
    assert!(result.assignments.is_empty());
    assert_eq!(result.waiting[0].reason, WaitReason::PortSlotLimit);
    assert_eq!(result.countries[0].repair_used, 0);
}

#[test]
fn every_ineligible_branch_preserves_both_budget_pools() {
    let mut cs = (1..=6).map(|id| ship(id, 0, 10)).collect::<Vec<_>>();
    cs[0].location = RepairLocation::Sunk;
    cs[0].hp = 0.0;
    cs[1].location = RepairLocation::AtSea;
    cs[2].hp = cs[2].hp_max;
    cs[3].port = None;
    cs[4].access = PortAccess::Denied;
    cs[5].access = PortAccess::Unknown;
    let result = plan(&cs, &[country(0, 1, 1)], &[port(10, 1)]);
    assert_eq!(
        result.waiting.iter().map(|w| w.reason).collect::<Vec<_>>(),
        vec![
            WaitReason::Sunk,
            WaitReason::AtSea,
            WaitReason::Undamaged,
            WaitReason::NoPort,
            WaitReason::PortUnavailable,
            WaitReason::PortUnknown
        ]
    );
    assert_eq!(result.countries[0].repair_used, 0);
    assert_eq!(result.ports[0].used_slots, 0);
}

#[test]
fn final_hp_is_capped_and_non_unit_resource_quanta_are_explicit() {
    let mut candidate = ship(1, 0, 10);
    candidate.hp = 99.0;
    let result = schedule_repairs(
        42,
        &[candidate, ship(2, 0, 10)],
        &[country(0, 5, 5)],
        &[port(10, 3)],
        ScheduleRules { dockyards_per_ship: 2, port_slots_per_ship: 2, daily_hp_fraction: 0.05 },
    )
    .unwrap();
    assert_eq!(result.assignments[0].hp_after, 100.0);
    assert_eq!(result.assignments[0].hp_repaired, 1.0);
    assert_eq!(result.countries[0].repair_used, 2);
    assert_eq!(result.countries[0].production_available, 3);
    assert_eq!(result.ports[0].remaining_slots, 1);
    assert_eq!(result.waiting[0].reason, WaitReason::PortSlotLimit);
}

#[test]
fn policy_above_live_availability_clamps_and_u32_budgets_do_not_overflow() {
    let result = schedule_repairs(
        42,
        &[ship(u64::MAX, 0, 10)],
        &[country(0, u32::MAX, u32::MAX)],
        &[port(10, u32::MAX)],
        ScheduleRules { dockyards_per_ship: u32::MAX, port_slots_per_ship: u32::MAX, daily_hp_fraction: 1.0 },
    )
    .unwrap();
    assert_eq!(result.countries[0].production_available, 0);
    assert_eq!(result.ports[0].remaining_slots, 0);
    let clamped = plan(&[ship(1, 0, 10), ship(2, 0, 10)], &[country(0, 1, u32::MAX)], &[port(10, 9)]);
    assert_eq!(clamped.countries[0].repair_ceiling, 1);
    assert_eq!(clamped.assignments.len(), 1);
}

#[test]
fn malformed_or_duplicate_input_refuses_the_whole_snapshot_in_stable_order() {
    let cs = [ship(1, 0, 10), ship(1, 0, 10), ship(3, 9, 99)];
    let bs = [country(0, 5, 5), country(0, 6, 6)];
    let ps = [port(10, 5), port(10, 6)];
    let errors = schedule_repairs(42, &cs, &bs, &ps, rules()).unwrap_err();
    assert_eq!(
        errors,
        vec![
            InputError::DuplicateCountry(0),
            InputError::DuplicatePort(10),
            InputError::DuplicateCandidate(ShipId(1)),
            InputError::UnknownCountry { ship: ShipId(3), owner: 9 },
            InputError::UnknownPort { ship: ShipId(3), port: 99 }
        ]
    );
    let mut reversed = cs;
    reversed.reverse();
    assert_eq!(schedule_repairs(42, &reversed, &[bs[1], bs[0]], &[ps[1], ps[0]], rules()).unwrap_err(), errors);
}

#[test]
fn conflicting_duplicate_ship_cannot_spend_two_countries_or_ports() {
    let cs = [ship(1, 0, 10), ship(1, 1, 20)];
    assert_eq!(
        schedule_repairs(42, &cs, &[country(0, 1, 1), country(1, 1, 1)], &[port(10, 1), port(20, 1)], rules()).unwrap_err(),
        vec![InputError::DuplicateCandidate(ShipId(1))]
    );
}

#[test]
fn hp_validation_rejects_nan_infinity_out_of_range_and_status_mismatch() {
    for hp in [f32::NAN, f32::INFINITY, -1.0, 101.0] {
        let mut s = ship(1, 0, 10);
        s.hp = hp;
        assert!(
            schedule_repairs(42, &[s], &[country(0, 1, 1)], &[port(10, 1)], rules())
                .unwrap_err()
                .contains(&InputError::InvalidHp { ship: ShipId(1), field: HpField::Current })
        );
    }
    for hp_max in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
        let mut s = ship(1, 0, 10);
        s.hp_max = hp_max;
        assert!(
            schedule_repairs(42, &[s], &[country(0, 1, 1)], &[port(10, 1)], rules())
                .unwrap_err()
                .contains(&InputError::InvalidHp { ship: ShipId(1), field: HpField::Maximum })
        );
    }
    for s in [RepairCandidate { hp: 0.0, ..ship(1, 0, 10) }, RepairCandidate { location: RepairLocation::Sunk, ..ship(1, 0, 10) }] {
        assert_eq!(
            schedule_repairs(42, &[s], &[country(0, 1, 1)], &[port(10, 1)], rules()).unwrap_err(),
            vec![InputError::InconsistentSunkState(ShipId(1))]
        );
    }
    assert_eq!(
        schedule_repairs(42, &[ship(0, 0, 10)], &[country(0, 1, 1)], &[port(10, 1)], rules()).unwrap_err(),
        vec![InputError::InvalidShipId]
    );
}

#[test]
fn invalid_rules_fail_even_for_empty_inputs() {
    for fraction in [0.0, -0.1, 1.1, f32::NAN, f32::INFINITY] {
        assert_eq!(
            schedule_repairs(0, &[], &[], &[], ScheduleRules { daily_hp_fraction: fraction, ..rules() }).unwrap_err(),
            vec![InputError::InvalidRule(RuleField::DailyHpFraction)]
        );
    }
    assert_eq!(
        schedule_repairs(0, &[], &[], &[], ScheduleRules { dockyards_per_ship: 0, port_slots_per_ship: 0, ..rules() }).unwrap_err(),
        vec![InputError::InvalidRule(RuleField::DockyardsPerShip), InputError::InvalidRule(RuleField::PortSlotsPerShip)]
    );
}

#[test]
fn rounding_without_hp_progress_does_not_spend_capacity() {
    let result = schedule_repairs(
        0,
        &[ship(1, 0, 10)],
        &[country(0, 1, 1)],
        &[port(10, 1)],
        ScheduleRules { daily_hp_fraction: f32::MIN_POSITIVE, ..rules() },
    )
    .unwrap();
    assert_eq!(result.waiting[0].reason, WaitReason::NoRepresentableProgress);
    assert_eq!(result.countries[0].repair_used, 0);
    assert_eq!(result.ports[0].used_slots, 0);
}

#[test]
fn finite_extreme_hp_never_produces_infinite_output() {
    let s = RepairCandidate { hp: f32::MAX / 2.0, hp_max: f32::MAX, ..ship(1, 0, 10) };
    let result =
        schedule_repairs(0, &[s], &[country(0, 1, 1)], &[port(10, 1)], ScheduleRules { daily_hp_fraction: 1.0, ..rules() }).unwrap();
    assert_eq!(result.assignments[0].hp_after, f32::MAX);
    assert!(result.assignments[0].hp_repaired.is_finite());
}

#[test]
fn denied_ship_does_not_block_an_allied_ship_in_the_same_port() {
    let s = RepairCandidate { access: PortAccess::Denied, ..ship(1, 0, 10) };
    let result = plan(&[s, ship(2, 1, 10)], &[country(0, 1, 1), country(1, 1, 1)], &[port(10, 1)]);
    assert_eq!(result.assignments[0].ship, ShipId(2));
    assert_eq!(result.waiting[0].reason, WaitReason::PortUnavailable);
}

#[test]
fn every_assignment_and_report_obeys_resource_and_hp_conservation() {
    let ships = (1..=30).map(|id| ship(id, (id % 3) as u16, (id % 2) as u32 + 10)).collect::<Vec<_>>();
    let result = plan(&ships, &[country(0, 7, 3), country(1, 8, 4), country(2, 9, 5)], &[port(10, 4), port(11, 5)]);
    assert_eq!(result.assignments.len() + result.waiting.len(), ships.len());
    for c in &result.countries {
        let used = result.assignments.iter().filter(|a| a.budget_owner == c.owner).map(|a| a.dockyards_used).sum::<u32>();
        assert_eq!(c.repair_used, used);
        assert!(used <= c.repair_ceiling);
        assert_eq!(used + c.production_available, c.available_dockyards);
    }
    for p in &result.ports {
        let used = result.assignments.iter().filter(|a| a.port == p.port).map(|a| a.slots_used).sum::<u32>();
        assert_eq!(used, p.used_slots);
        assert_eq!(used + p.remaining_slots, p.available_slots);
    }
    for a in &result.assignments {
        assert!(a.hp_after > a.hp_before && a.hp_after <= a.hp_max);
        assert_eq!(a.hp_after - a.hp_before, a.hp_repaired);
    }
}
