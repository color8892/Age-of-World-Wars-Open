use super::*;

fn draft(id_name: &str, owner: u16, role: ShipRole, hp_max: f32) -> ShipDraft {
    ShipDraft {
        owner,
        class: "destroyer".into(),
        role,
        hull: "ship_hull_light_1".into(),
        variant: None,
        name: id_name.into(),
        fleet: None,
        home_port: Some(100),
        hp: hp_max,
        hp_max,
        experience: 0.2,
        pride: false,
    }
}

struct TestEnv {
    capability: BTreeMap<u16, f32>,
    ports: BTreeMap<u32, Tristate>,
}

impl TestEnv {
    fn new() -> TestEnv {
        TestEnv { capability: BTreeMap::new(), ports: BTreeMap::new() }
    }
    fn with_cap(mut self, owner: u16, cap: f32) -> TestEnv {
        self.capability.insert(owner, cap);
        self
    }
    fn with_port(mut self, prov: u32, state: Tristate) -> TestEnv {
        self.ports.insert(prov, state);
        self
    }
}

impl RepairEnvironment for TestEnv {
    fn capability(&self, owner: u16) -> f32 {
        self.capability.get(&owner).copied().unwrap_or(0.0)
    }
    fn port_state(&self, _owner: u16, province: u32) -> Tristate {
        self.ports.get(&province).copied().unwrap_or(Tristate::Unknown)
    }
}

#[test]
fn ids_are_stable_unique_and_not_consumed_by_failures() {
    let mut rt = ShipRuntime::new();
    let a = rt.register(draft("Same Name", 1, ShipRole::Screen, 25.0)).unwrap();
    let b = rt.register(draft("Same Name", 1, ShipRole::Screen, 25.0)).unwrap();
    assert_ne!(a, b, "equal display names, distinct identities");
    assert_eq!(a.0 + 1, b.0, "ids are handed out in order");
    // Failures consume no ids.
    assert!(rt.register(ShipDraft { hp_max: 0.0, ..draft("bad", 1, ShipRole::Screen, 0.0) }).is_err());
    assert!(rt.register(ShipDraft { hp: 999.0, ..draft("bad", 1, ShipRole::Screen, 25.0) }).is_err());
    let before = rt.peek_next_fleet_id();
    let f = rt.create_fleet(1, "F", None);
    assert_eq!(f, before, "create_fleet hands out exactly the peeked id");
    assert!(rt.register(ShipDraft { fleet: Some(FleetId(9999)), ..draft("bad", 1, ShipRole::Screen, 25.0) }).is_err());
    let c = rt.register(draft("C", 1, ShipRole::Screen, 25.0)).unwrap();
    assert_eq!(c.0, b.0 + 1, "no id was burned by the rejected registrations");
    assert!(rt.validate().is_empty());
}

#[test]
fn naval_ship_experience_gain_is_bounded_preserves_identity_and_refuses_invalid_mutations() {
    let mut rt = ShipRuntime::new();
    let id = rt.register(draft("Experienced", 1, ShipRole::Screen, 25.0)).unwrap();
    let before = rt.ship(id).unwrap().clone();
    assert!((rt.gain_ship_experience(id, 0.2, 0.3).unwrap() - 0.1).abs() < 1e-6);
    assert_eq!(rt.ship(id).unwrap().experience, 0.3);
    assert_eq!(rt.gain_ship_experience(id, 0.5, 0.2).unwrap(), 0.0, "training must not demote a veteran");
    rt.gain_ship_experience(id, 100.0, 1.0).unwrap();
    let after = rt.ship(id).unwrap();
    assert_eq!((after.experience, after.id, &after.name, after.hp, after.fleet), (1.0, before.id, &before.name, before.hp, before.fleet));
    let snapshot = rt.snapshot().bytes;
    for (gain, cap) in [(f32::NAN, 1.0), (-1.0, 1.0), (1.0, 1.1), (1.0, f32::INFINITY)] {
        assert!(rt.gain_ship_experience(id, gain, cap).is_err());
        assert_eq!(rt.snapshot().bytes, snapshot);
    }
    assert!(rt.gain_ship_experience(ShipId(u64::MAX), 0.1, 1.0).is_err());
    let restored = ShipRuntime::restore(&snapshot).unwrap();
    assert_eq!(restored.ship(id).unwrap().experience, 1.0);
    rt.set_dockyard_unavailable(1, id, true).unwrap();
    let repairing = rt.snapshot().bytes;
    assert!(rt.gain_ship_experience(id, 0.1, 1.0).is_err());
    assert_eq!(rt.snapshot().bytes, repairing);
    rt.set_dockyard_unavailable(1, id, false).unwrap();
    rt.mark_sunk(&[SinkRequest { ship: id, by: None }], 7).unwrap();
    let sunk = rt.snapshot().bytes;
    assert!(rt.gain_ship_experience(id, 0.1, 1.0).is_err());
    assert_eq!(rt.snapshot().bytes, sunk);
}

#[test]
fn transfer_plans_are_atomic_and_conservative() {
    let mut rt = ShipRuntime::new();
    let f1 = rt.create_fleet(1, "Main", Some(10));
    let mut ships = Vec::new();
    for i in 0..5 {
        ships.push(rt.register(ShipDraft { fleet: Some(f1), ..draft(&format!("S{i}"), 1, ShipRole::Screen, 25.0) }).unwrap());
    }
    let counts_before = rt.country_counts(1);

    // Split: new fleet takes three ships.
    let new_fleet = rt.peek_next_fleet_id();
    let plan = TransferPlan {
        owner: 1,
        steps: vec![
            TransferStep::CreateFleet { fleet: new_fleet, name: "Detachment".into(), base: Some(20) },
            TransferStep::ToFleet { ship: ships[0], fleet: new_fleet },
            TransferStep::ToFleet { ship: ships[2], fleet: new_fleet },
            TransferStep::ToFleet { ship: ships[4], fleet: new_fleet },
        ],
    };
    rt.validate_transfer(&plan).unwrap();
    let bytes_before = rt.snapshot().bytes;
    let summary = rt.apply_transfer(&plan).unwrap();
    assert_eq!((summary.fleets_created, summary.ships_moved), (1, 3));
    assert_eq!(rt.fleet_counts(new_fleet).unwrap().total(), 3);
    assert_eq!(rt.fleet_counts(f1).unwrap().total(), 2);
    // Conservation: nothing was created or destroyed by moving ships.
    assert_eq!(rt.country_counts(1), counts_before);
    // Reserve round trip.
    let reserve_plan = TransferPlan { owner: 1, steps: vec![TransferStep::ToReserve { ship: ships[1] }] };
    rt.apply_transfer(&reserve_plan).unwrap();
    assert!(rt.ship(ships[1]).unwrap().fleet.is_none());
    assert_eq!(rt.country_counts(1), counts_before);
    assert!(rt.validate().is_empty());
    let _ = bytes_before;
}

#[test]
fn illegal_transfers_change_nothing() {
    let mut rt = ShipRuntime::new();
    let f1 = rt.create_fleet(1, "Main", None);
    let f_foreign = rt.create_fleet(2, "Foreign", None);
    let s1 = rt.register(ShipDraft { fleet: Some(f1), ..draft("A", 1, ShipRole::Screen, 25.0) }).unwrap();
    let s2 = rt.register(ShipDraft { fleet: Some(f1), ..draft("B", 1, ShipRole::Screen, 25.0) }).unwrap();
    let sunk_ship = rt.register(ShipDraft { fleet: Some(f1), ..draft("C", 1, ShipRole::Screen, 25.0) }).unwrap();
    rt.mark_sunk(&[SinkRequest { ship: sunk_ship, by: Some(2) }], 5).unwrap();

    let cases: Vec<TransferPlan> = vec![
        // Unknown ship / unknown fleet.
        TransferPlan { owner: 1, steps: vec![TransferStep::ToFleet { ship: ShipId(999), fleet: f1 }] },
        TransferPlan { owner: 1, steps: vec![TransferStep::ToFleet { ship: s1, fleet: FleetId(999) }] },
        // Cross-country: a ship into another country's fleet.
        TransferPlan { owner: 1, steps: vec![TransferStep::ToFleet { ship: s1, fleet: f_foreign }] },
        // Sunk ships stay where they are.
        TransferPlan { owner: 1, steps: vec![TransferStep::ToReserve { ship: sunk_ship }] },
        // Duplicate inside one plan.
        TransferPlan {
            owner: 1,
            steps: vec![TransferStep::ToFleet { ship: s1, fleet: f_foreign }, TransferStep::ToFleet { ship: s1, fleet: f1 }],
        },
        // No-op: reserving a ship that is already in the reserve.
        TransferPlan { owner: 1, steps: vec![TransferStep::ToReserve { ship: s2 }] },
        // Stale new-fleet id.
        TransferPlan { owner: 1, steps: vec![TransferStep::CreateFleet { fleet: FleetId(9999), name: "X".into(), base: None }] },
    ];
    // A legal move first, so the last case (reserving an already-reserve
    // ship) is a genuine no-op.
    rt.apply_transfer(&TransferPlan { owner: 1, steps: vec![TransferStep::ToReserve { ship: s2 }] }).unwrap();
    let bytes_before = rt.snapshot().bytes;
    for (i, plan) in cases.iter().enumerate() {
        assert!(rt.validate_transfer(plan).is_err(), "case {i} must be refused");
        assert!(rt.apply_transfer(plan).is_err(), "case {i} must not apply");
    }
    assert_eq!(rt.snapshot().bytes, bytes_before, "rejected plans leave the state untouched");
    assert!(rt.validate().is_empty());
}

#[test]
fn sinking_happens_once_and_updates_every_view() {
    let mut rt = ShipRuntime::new();
    let f1 = rt.create_fleet(1, "Main", None);
    let a = rt.register(ShipDraft { fleet: Some(f1), ..draft("A", 1, ShipRole::Screen, 25.0) }).unwrap();
    let b = rt.register(ShipDraft { fleet: Some(f1), ..draft("B", 1, ShipRole::Capital, 300.0) }).unwrap();
    let sunk = rt.mark_sunk(&[SinkRequest { ship: a, by: Some(2) }], 30).unwrap();
    assert_eq!(sunk, vec![(a, Some(2))]);
    assert_eq!(rt.ship(a).unwrap().status, ShipStatus::Sunk);
    assert_eq!(rt.ship(a).unwrap().sunk_day, Some(30));
    assert!(rt.ship(a).unwrap().fleet.is_none(), "sunk ships leave their fleet");
    assert_eq!(rt.fleet(f1).unwrap().members, BTreeSet::from([b.0]));
    assert_eq!(rt.country_counts(1).screens, 0, "active counts exclude sunk ships");
    assert_eq!(rt.country_counts(1).capitals, 1);
    assert_eq!(rt.sunk_counts(1).screens, 1);
    // Sinking twice is refused, all-or-nothing.
    assert_eq!(rt.mark_sunk(&[SinkRequest { ship: a, by: Some(2) }], 31), Err(SinkError::AlreadySunk(a)));
    assert_eq!(
        rt.mark_sunk(&[SinkRequest { ship: a, by: Some(2) }, SinkRequest { ship: b, by: None }], 31),
        Err(SinkError::AlreadySunk(a))
    );
    assert_eq!(rt.ship(b).unwrap().status, ShipStatus::Available, "the batch refused, B still afloat");
    // A batch naming a sunk ship is refused at the first offending request.
    assert_eq!(
        rt.mark_sunk(&[SinkRequest { ship: a, by: Some(2) }, SinkRequest { ship: a, by: Some(2) }], 31),
        Err(SinkError::AlreadySunk(a))
    );
    assert!(rt.validate().is_empty());
}

#[test]
fn repair_needs_port_and_capability_and_stops_at_full() {
    let mut rt = ShipRuntime::new();
    let rules = RepairRules::default();
    let a = rt.register(ShipDraft { home_port: Some(100), hp: 10.0, ..draft("A", 1, ShipRole::Screen, 25.0) }).unwrap();
    let b = rt.register(ShipDraft { home_port: Some(100), hp: 5.0, ..draft("B", 1, ShipRole::Screen, 25.0) }).unwrap();
    let at_sea = rt.register(ShipDraft { home_port: None, hp: 10.0, ..draft("S", 1, ShipRole::Screen, 25.0) }).unwrap();
    let sunk = rt.register(ShipDraft { home_port: Some(100), hp: 0.0, ..draft("K", 1, ShipRole::Screen, 25.0) }).unwrap();
    rt.mark_sunk(&[SinkRequest { ship: sunk, by: None }], 1).unwrap();

    // No capability: everything skipped.
    let env = TestEnv::new().with_port(100, Tristate::True);
    let plan = rt.plan_repair(1, 2, &[a, b, at_sea, sunk], &env, &rules);
    assert!(plan.assignments.is_empty());
    assert_eq!(
        plan.skipped,
        vec![(a, RepairSkip::NoCapability), (b, RepairSkip::NoCapability), (at_sea, RepairSkip::NoPort), (sunk, RepairSkip::Sunk)]
    );

    // Unknown port never passes (fail closed).
    let env_unknown = TestEnv::new().with_cap(1, 10.0).with_port(100, Tristate::Unknown);
    let plan = rt.plan_repair(1, 2, &[a], &env_unknown, &rules);
    assert_eq!(plan.skipped, vec![(a, RepairSkip::PortUnknown)]);

    // Port held by someone else does not repair either.
    let env_false = TestEnv::new().with_cap(1, 10.0).with_port(100, Tristate::False);
    let plan = rt.plan_repair(1, 2, &[a], &env_false, &rules);
    assert_eq!(plan.skipped, vec![(a, RepairSkip::PortUnavailable)]);

    // Capability is served in ship-id order and stops when the pool is dry.
    let env = TestEnv::new().with_cap(1, 1.0).with_port(100, Tristate::True);
    let plan = rt.plan_repair(1, 2, &[b, a], &env, &rules);
    assert_eq!(plan.assignments.len(), 1, "one capability unit repairs one ship");
    assert_eq!(plan.assignments[0].ship, a, "lower ship id is served first regardless of input order");
    assert_eq!(plan.skipped, vec![(b, RepairSkip::NoCapability)]);

    // Full capability repairs everyone to the daily fraction, capped at max.
    let env = TestEnv::new().with_cap(1, 2.0).with_port(100, Tristate::True);
    let plan = rt.plan_repair(1, 2, &[a, b], &env, &rules);
    assert_eq!(plan.assignments.len(), 2);
    assert!((plan.assignments[0].hp_repaired - 25.0 * 0.05).abs() < 1e-4);
    assert!((plan.assignments[1].hp_repaired - 25.0 * 0.05).abs() < 1e-4);
    rt.apply_repair(&plan).unwrap();
    assert_eq!(rt.ship(a).unwrap().status, ShipStatus::Repairing);
    // A nearly whole ship reaches the cap and becomes Available.
    let near =
        rt.register(ShipDraft { home_port: Some(100), hp: 25.0 - 25.0 * 0.05 / 2.0, ..draft("N", 1, ShipRole::Screen, 25.0) }).unwrap();
    let plan = rt.plan_repair(1, 3, &[near], &env, &rules);
    rt.apply_repair(&plan).unwrap();
    let n = rt.ship(near).unwrap();
    assert_eq!(n.hp, 25.0, "repair stops at the HP cap");
    assert_eq!(n.status, ShipStatus::Available);

    // Sunk ships are never revived by a stale plan.
    let stale = RepairPlan {
        owner: 1,
        day: 4,
        assignments: vec![RepairAssignment { ship: sunk, hp_repaired: 5.0, capability_used: 1.0 }],
        skipped: vec![],
    };
    assert!(rt.apply_repair(&stale).is_err());
    assert_eq!(rt.ship(sunk).unwrap().status, ShipStatus::Sunk);
    assert!(rt.validate().is_empty());
}

#[test]
fn combat_outcomes_damage_and_sink_atomically() {
    let mut rt = ShipRuntime::new();
    let f1 = rt.create_fleet(1, "Main", None);
    let a = rt.register(ShipDraft { fleet: Some(f1), ..draft("A", 1, ShipRole::Screen, 25.0) }).unwrap();
    let b = rt.register(ShipDraft { fleet: Some(f1), ..draft("B", 1, ShipRole::Screen, 25.0) }).unwrap();
    // Gaining HP is not a battle result.
    assert!(rt.apply_combat_outcomes(&[(a, 30.0)], 5).is_err());
    assert_eq!(rt.ship(a).unwrap().hp, 25.0, "refused batches change nothing");
    // A fight that damages one and sinks the other.
    let applied = rt.apply_combat_outcomes(&[(a, 18.0), (b, 0.0)], 6).unwrap();
    assert_eq!(applied, CombatApplied { damaged: 2, sunk: 1 });
    assert_eq!(rt.ship(a).unwrap().hp, 18.0);
    assert_eq!(rt.ship(b).unwrap().status, ShipStatus::Sunk);
    assert!(rt.ship(b).unwrap().fleet.is_none());
    assert_eq!(rt.fleet_counts(f1).unwrap().total(), 1);
    // Feeding the same report twice is refused (no double sinking).
    assert_eq!(rt.apply_combat_outcomes(&[(b, 0.0)], 6), Err(CombatApplyError::AlreadySunk(b)));
    assert!(rt.validate().is_empty());
}

#[test]
fn snapshot_round_trips_every_field() {
    let mut rt = ShipRuntime::new();
    let f1 = rt.create_fleet(1, "Kriegsmarine", Some(241));
    let a = rt
        .register(ShipDraft {
            owner: 1,
            class: "heavy_cruiser".into(),
            role: ShipRole::Capital,
            hull: "ship_hull_cruiser_panzerschiff".into(),
            variant: Some(("GER".into(), "Deutschland".into())),
            name: "Admiral Scheer".into(),
            fleet: Some(f1),
            home_port: Some(241),
            hp: 150.0,
            hp_max: 150.0,
            experience: 0.3,
            pride: true,
        })
        .unwrap();
    let b =
        rt.register(ShipDraft { owner: 1, role: ShipRole::Submarine, hp_max: 40.0, ..draft("U-7", 1, ShipRole::Submarine, 40.0) }).unwrap();
    rt.apply_combat_outcomes(&[(b, 20.0)], 7).unwrap();
    rt.mark_sunk(&[SinkRequest { ship: b, by: Some(2) }], 8).unwrap();
    rt.apply_combat_outcomes(&[(a, 100.0)], 9).unwrap();

    let snap = rt.snapshot();
    let restored = snap.restore().unwrap();
    assert!(restored.validate().is_empty());
    assert_eq!(restored.snapshot().bytes, snap.bytes, "re-encoding is byte-identical");
    // Spot every kind of field.
    let ra = restored.ship(a).unwrap();
    assert_eq!(ra.name, "Admiral Scheer");
    assert_eq!(ra.variant, Some(("GER".to_owned(), "Deutschland".to_owned())));
    assert!(ra.pride);
    assert_eq!(ra.hp, 100.0);
    assert_eq!(ra.status, ShipStatus::Available, "damaged but not yet nominated for repair");
    assert_eq!(restored.ship(b).unwrap().status, ShipStatus::Sunk);
    assert_eq!(restored.ship(b).unwrap().sunk_day, Some(8));
    assert_eq!(restored.fleet(f1).unwrap().members, BTreeSet::from([a.0]));
    assert_eq!(restored.next_ship_id(), rt.next_ship_id());
    assert_eq!(restored.country_counts(1), rt.country_counts(1));
}

#[test]
fn damaged_snapshots_are_refused_whole() {
    let mut rt = ShipRuntime::new();
    let f1 = rt.create_fleet(1, "F", None);
    let a = rt.register(ShipDraft { fleet: Some(f1), ..draft("A", 1, ShipRole::Screen, 25.0) }).unwrap();
    let b = rt.register(ShipDraft { hp: 10.0, ..draft("B", 1, ShipRole::Screen, 25.0) }).unwrap();

    // Structural corruption through test-only mutators, then encode: the
    // snapshot must be rejected on restore, entirely.
    type CorruptionCase = (&'static str, Box<dyn Fn(&mut ShipRuntime)>);
    let cases: Vec<CorruptionCase> = vec![
        (
            "dangling fleet ref",
            Box::new(move |rt| {
                rt.test_corrupt_fleet_ref(a, Some(FleetId(999)));
            }),
        ),
        (
            "hp above max",
            Box::new(move |rt| {
                rt.test_corrupt_hp(a, 100.0);
            }),
        ),
        (
            "negative hp",
            Box::new(move |rt| {
                rt.test_corrupt_hp(a, -1.0);
            }),
        ),
        (
            "sunk without day",
            Box::new(move |rt| {
                rt.test_corrupt_sink_day(b, None);
                rt.test_corrupt_status(b, ShipStatus::Sunk);
            }),
        ),
        (
            "sunk but in a fleet",
            Box::new(move |rt| {
                rt.test_corrupt_status(b, ShipStatus::Sunk);
                rt.test_corrupt_sink_day(b, Some(3));
                rt.test_corrupt_fleet_ref(b, Some(f1));
            }),
        ),
        (
            "repairing without port",
            Box::new(move |rt| {
                rt.test_corrupt_status(a, ShipStatus::Repairing);
                rt.test_corrupt_port(a, None);
            }),
        ),
        (
            "stale id generator",
            Box::new(move |rt| {
                rt.test_corrupt_next_ship_id(0);
            }),
        ),
    ];
    for (label, corrupt) in cases {
        let mut rt2 = ShipRuntime::restore(&rt.snapshot().bytes).unwrap();
        corrupt(&mut rt2);
        let bytes = rt2.snapshot().bytes;
        let err = ShipRuntime::restore(&bytes).err().unwrap_or_else(|| panic!("{label}: must be refused"));
        assert!(matches!(err, RestoreError::Invalid(_)), "{label}: got {err:?}");
    }

    // Byte-level damage: bad magic, truncation, trailing bytes.
    let good = rt.snapshot().bytes;
    let mut bad_magic = good.clone();
    bad_magic[0] = b'X';
    assert!(matches!(ShipRuntime::restore(&bad_magic), Err(RestoreError::BadMagic)));
    let mut truncated = good.clone();
    truncated.truncate(truncated.len() - 3);
    assert!(matches!(ShipRuntime::restore(&truncated), Err(RestoreError::Truncated { .. })));
    let mut trailing = good.clone();
    trailing.push(0);
    assert!(matches!(ShipRuntime::restore(&trailing), Err(RestoreError::TrailingBytes(1))));
    // A format bump is refused.
    let mut bad_format = good.clone();
    bad_format[8] = 99;
    assert!(matches!(ShipRuntime::restore(&bad_format), Err(RestoreError::UnsupportedFormat(99))));
    // The untouched snapshot still restores.
    assert!(ShipRuntime::restore(&good).is_ok());
}

#[cfg(test)]
impl ShipRuntime {
    fn test_corrupt_fleet_ref(&mut self, id: ShipId, to: Option<FleetId>) -> &mut Self {
        self.ships.get_mut(&id.0).unwrap().fleet = to;
        self
    }
    fn test_corrupt_hp(&mut self, id: ShipId, hp: f32) -> &mut Self {
        self.ships.get_mut(&id.0).unwrap().hp = hp;
        self
    }
    fn test_corrupt_status(&mut self, id: ShipId, status: ShipStatus) -> &mut Self {
        self.ships.get_mut(&id.0).unwrap().status = status;
        self
    }
    fn test_corrupt_sink_day(&mut self, id: ShipId, day: Option<u32>) -> &mut Self {
        self.ships.get_mut(&id.0).unwrap().sunk_day = day;
        self
    }
    fn test_corrupt_port(&mut self, id: ShipId, port: Option<u32>) -> &mut Self {
        self.ships.get_mut(&id.0).unwrap().home_port = port;
        self
    }
    fn test_corrupt_next_ship_id(&mut self, next: u64) -> &mut Self {
        self.next_ship_id = next;
        self
    }
}

#[test]
fn save_restores_retirement_gaps_and_sparse_ids_without_reusing_keys() {
    let mut rt = ShipRuntime::new();
    for owner in 0..3 {
        let fleet = rt.create_fleet(owner, "group", Some(100));
        rt.register(ShipDraft { fleet: Some(fleet), ..draft("row", owner, ShipRole::Screen, 60.0) }).unwrap();
    }
    rt.remove_country(1);
    let bytes = rt.snapshot().bytes;
    let mut restored = ShipRuntime::restore(&bytes).unwrap();
    assert_eq!(restored.snapshot().bytes, bytes);
    assert!(restored.ship(ShipId(1)).is_none());
    assert!(restored.fleet(FleetId(1)).is_none());
    let fleet = restored.create_fleet(2, "new", None);
    assert_eq!(fleet.0, 3);
    let new = restored.register(ShipDraft { fleet: Some(fleet), ..draft("next", 2, ShipRole::Screen, 60.0) }).unwrap();
    assert_eq!(new.0, 3);
    restored.test_corrupt_next_ship_id(u64::MAX - 1);
    let distant = restored.register(draft("distant", 2, ShipRole::Screen, 60.0)).unwrap();
    let saved = restored.snapshot();
    let mut again = saved.restore().unwrap();
    assert_eq!(again.snapshot().bytes, saved.bytes);
    assert_eq!(again.ships().map(|s| s.id.0).collect::<Vec<_>>(), [0, 2, 3, u64::MAX - 1]);
    assert_eq!(again.fleets().map(|f| f.id.0).collect::<Vec<_>>(), [0, 2, 3]);
    again.apply_combat_outcomes(&[(distant, 48.0)], 4).unwrap();
    assert_eq!(again.ship(distant).unwrap().hp, 48.0);
    again.remove_country(2);
    assert!(again.ship(distant).is_none());
    assert_eq!(again.ships().count(), 1);
    assert_eq!(again.fleets().count(), 1);
    assert!(again.validate().is_empty());
}
