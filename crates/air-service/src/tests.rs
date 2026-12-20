//! Tests for the aircraft service runtime.
//!
//! Every refusal test compares the complete ledger snapshot before and after,
//! so "nothing changed" is checked against the whole state, not a spot field.
//! The real-data tests build two committed models of the real designer chain
//! (`aircraft_catalog` → `aircraft_design_draft` → `aircraft_design_validation`)
//! from the installed game files and require `AOWW_DATA_DIR` (default `game-data`)
//! to be present: a missing game-data directory fails the test, it never
//! silently skips.

use super::*;

// ---------------------------------------------------------------------------
// Fixture adapter
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Fixture {
    models: BTreeMap<u32, Result<ModelSpec, ModelIssue>>,
    totals: BTreeMap<(u16, ServiceRole), i64>,
    anonymous: BTreeMap<(u16, ServiceRole), ServiceStats>,
}

impl ServiceModelSource for Fixture {
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        match self.models.get(&model) {
            Some(Ok(spec)) => Ok(Some(*spec)),
            Some(Err(issue)) => Err(issue.clone()),
            None => Ok(None),
        }
    }
    fn role_total(&self, owner: u16, role: ServiceRole) -> Option<i64> {
        self.totals.get(&(owner, role)).copied()
    }
    fn anonymous_stats(&self, owner: u16, role: ServiceRole) -> Option<ServiceStats> {
        self.anonymous.get(&(owner, role)).copied()
    }
}

fn stats(attack: f32, defence: f32, agility: f32, speed: f32) -> ServiceStats {
    ServiceStats { attack, defence, agility, speed }
}

/// The scene every fixture test starts from: country 1 with a strong and a
/// weak fighter model, a no-gun CAS model, uninterpretable diagnostics, and a
/// weaker country 2. Country 1 reports 300 fighters, 100 CAS, 50 bombers.
fn fixture() -> Fixture {
    let mut f = Fixture::default();
    f.models
        .insert(11, Ok(ModelSpec { role: ServiceRole::Fighter, creator: 1, stats: stats(30.0, 9.0, 36.0, 510.0), attack_stated: true }));
    f.models
        .insert(12, Ok(ModelSpec { role: ServiceRole::Fighter, creator: 3, stats: stats(15.0, 7.0, 31.0, 480.0), attack_stated: true }));
    // A modular CAS carries bombs: the configuration states no air_attack.
    f.models.insert(21, Ok(ModelSpec { role: ServiceRole::Cas, creator: 1, stats: stats(0.0, 8.0, 30.0, 400.0), attack_stated: false }));
    f.models.insert(31, Err(ModelIssue::MissingStat("air_defence")));
    f.models.insert(32, Err(ModelIssue::RoleUnsupported { equipment: "transport_plane_equipment_1".into() }));
    for (owner, fighter, cas, bomber) in [(1u16, 300i64, 100i64, 50i64), (2u16, 200, 80, 40)] {
        f.totals.insert((owner, ServiceRole::Fighter), fighter);
        f.totals.insert((owner, ServiceRole::Cas), cas);
        f.totals.insert((owner, ServiceRole::Bomber), bomber);
        f.totals.insert((owner, ServiceRole::Scout), 0);
        // Transport is the fifth physical service role (v163); this scene
        // owns none, rather than leaving its national total undefined.
        f.totals.insert((owner, ServiceRole::Transport), 0);
        f.anonymous.insert((owner, ServiceRole::Fighter), stats(5.0, 5.0, 5.0, 400.0));
        f.anonymous.insert((owner, ServiceRole::Cas), stats(0.0, 6.0, 20.0, 380.0));
        f.anonymous.insert((owner, ServiceRole::Bomber), stats(12.0, 10.0, 4.0, 380.0));
    }
    f
}

/// A ledger holding country 1's intake: 100 of model 11, 60 of model 12,
/// 40 anonymous fighters and 50 of the CAS model.
fn stocked(f: &Fixture) -> AircraftServiceLedger {
    let mut ledger = AircraftServiceLedger::new();
    ledger.receive(f, 1, ServiceRole::Fighter, Some(11), 100).unwrap();
    ledger.receive(f, 1, ServiceRole::Fighter, Some(12), 60).unwrap();
    ledger.receive(f, 1, ServiceRole::Fighter, None, 40).unwrap();
    ledger.receive(f, 1, ServiceRole::Cas, Some(21), 50).unwrap();
    ledger
}

fn wing_of(model: Option<u32>, count: u32) -> (Option<u32>, u32) {
    (model, count)
}
#[test]
fn physical_donor_origins_follow_aircraft_assign_loss_withdraw_cargo_and_restore() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.note_stock_origin(1, 11, 2, 60).unwrap();
    ledger.assign(&f, 1, 77, ServiceRole::Fighter, &[(Some(11), 70)]).unwrap();
    assert_eq!(ledger.wing_origins(77), vec![(11, 2, 30)]);
    ledger.apply_losses(1, 77, &[(Some(11), 50)]).unwrap();
    assert_eq!(ledger.wing_origins(77), vec![(11, 2, 20)]);
    ledger.withdraw(1, 77, Some(11), 10).unwrap();
    assert_eq!(ledger.wing_origins(77), vec![(11, 2, 10)]);
    let before = ledger.named_stock(1, 11);
    let mut snapshot = ledger.snapshot();
    let origins = snapshot.take_origins(1, None, 11, 5, before);
    assert_eq!(origins, vec![(2, 5)]);
    snapshot.stock.iter_mut().find(|e| e.owner == 1 && e.model == Some(11)).unwrap().count -= 5;
    let restored = AircraftServiceLedger::restore(snapshot).unwrap();
    restored.check_invariants(&f).unwrap();
    assert_eq!(AircraftServiceLedger::restore(restored.snapshot()).unwrap(), restored);
    let mut invalid = restored.snapshot();
    invalid.origins[0].count = u32::MAX;
    assert_eq!(AircraftServiceLedger::restore(invalid).unwrap_err(), RestoreError::InvalidOrigins);
}

// ---------------------------------------------------------------------------
// Intake
// ---------------------------------------------------------------------------

#[test]
fn service_receive_intake_is_recorded_and_whole_refusals_change_nothing() {
    let f = fixture();
    let mut ledger = AircraftServiceLedger::new();
    ledger.receive(&f, 1, ServiceRole::Fighter, Some(11), 100).unwrap();
    ledger.receive(&f, 1, ServiceRole::Fighter, None, 40).unwrap();
    ledger.receive(&f, 1, ServiceRole::Cas, Some(21), 50).unwrap();
    assert_eq!(ledger.named_stock(1, 11), 100);
    assert_eq!(ledger.anonymous_stock(1, ServiceRole::Fighter), 40);
    assert_eq!(ledger.named_stock(1, 21), 50);
    ledger.check_invariants(&f).expect("a fresh intake keeps every invariant");

    let before = ledger.snapshot();
    for attempt in [
        // Zero planes are nothing to record.
        ledger.receive(&f, 1, ServiceRole::Fighter, Some(11), 0),
        // Country u16::MAX is NONE, not a country.
        ledger.receive(&f, u16::MAX, ServiceRole::Fighter, Some(11), 1),
        // Unknown and uninterpretable models are refused with diagnostics.
        ledger.receive(&f, 1, ServiceRole::Fighter, Some(99), 1),
        ledger.receive(&f, 1, ServiceRole::Fighter, Some(31), 1),
        ledger.receive(&f, 1, ServiceRole::Fighter, Some(32), 1),
        // A CAS model is not a fighter.
        ledger.receive(&f, 1, ServiceRole::Fighter, Some(21), 1),
        // Country 3 has no reported totals: refusing beats guessing.
        ledger.receive(&f, 3, ServiceRole::Fighter, Some(11), 1),
        // 140 ledger fighters + 300 more would exceed the reported 300.
        ledger.receive(&f, 1, ServiceRole::Fighter, Some(11), 300),
    ] {
        attempt.unwrap_err();
    }
    assert_eq!(ledger.snapshot(), before, "every refusal left the whole ledger untouched");

    // Planes up to the reported total do fit.
    ledger.receive(&f, 1, ServiceRole::Fighter, Some(12), 100).unwrap();
    assert_eq!(ledger.role_ledger_total(&f, 1, ServiceRole::Fighter).unwrap(), 240);
}

#[test]
fn service_receive_stock_overflow_is_refused_without_a_zero_entry() {
    let mut f = fixture();
    f.totals.insert((4, ServiceRole::Fighter), i64::MAX);
    f.totals.insert((4, ServiceRole::Cas), 0);
    f.totals.insert((4, ServiceRole::Bomber), 0);
    f.totals.insert((4, ServiceRole::Scout), 0);
    f.totals.insert((4, ServiceRole::Transport), 0);
    let mut ledger = AircraftServiceLedger::new();
    ledger.receive(&f, 4, ServiceRole::Fighter, Some(11), u32::MAX).unwrap();
    let before = ledger.snapshot();
    assert_eq!(ledger.receive(&f, 4, ServiceRole::Fighter, Some(11), 1), Err(ReceiveError::StockOverflow { model: Some(11), count: 1 }));
    assert_eq!(ledger.snapshot(), before);
    ledger.check_invariants(&f).unwrap();
}

// ---------------------------------------------------------------------------
// Assignment
// ---------------------------------------------------------------------------

#[test]
fn service_assign_moves_stock_into_mixed_batches_and_extends_them() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20)]).unwrap();
    let wing = ledger.wing_assignment(1).unwrap();
    assert_eq!(wing.total(), 70);
    assert_eq!(wing.named.get(&11), Some(&50));
    assert_eq!(wing.anonymous, 20);
    assert_eq!(ledger.named_stock(1, 11), 50);
    assert_eq!(ledger.anonymous_stock(1, ServiceRole::Fighter), 20);
    // Extending the same wing and batch is allowed (one batch per model).
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 10)]).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().named.get(&11), Some(&60));
    assert_eq!(ledger.named_stock(1, 11), 40);
    ledger.check_invariants(&f).unwrap();
}

#[test]
fn service_assign_refusals_are_whole_and_compared_against_the_full_ledger() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20)]).unwrap();
    let before = ledger.snapshot();
    for attempt in [
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[]),
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(11), 0)]),
        ledger.assign(&f, u16::MAX, 2, ServiceRole::Fighter, &[wing_of(Some(11), 1)]),
        // Wing 1 belongs to country 1.
        ledger.assign(&f, 2, 1, ServiceRole::Fighter, &[wing_of(Some(11), 1)]),
        // Wing 1 flies fighters; a CAS request is a role mismatch twice over.
        ledger.assign(&f, 1, 1, ServiceRole::Cas, &[wing_of(Some(21), 1)]),
        ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(21), 1)]),
        // Unknown and uninterpretable models.
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(99), 1)]),
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(31), 1)]),
        // The same model twice in one request.
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(11), 1), wing_of(Some(11), 1)]),
        // More than the stock holds (stock of 11 is 50 after the assignment).
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(11), 51)]),
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(None, 21)]),
    ] {
        attempt.unwrap_err();
    }
    assert_eq!(ledger.snapshot(), before, "every refused assignment left the whole ledger untouched");

    // Assigning within the stock is a move, not growth: 101 planes move even
    // though the ledger already sits near the engine's 300 (the subset rule
    // is enforced when planes enter the ledger, not when they move).
    ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20), wing_of(Some(12), 31)]).unwrap();
    assert_eq!(ledger.role_ledger_total(&f, 1, ServiceRole::Fighter).unwrap(), 200);
}

#[test]
fn service_assign_refuses_when_the_ledger_already_exceeds_the_engine_total() {
    let f = fixture();
    // Corrupted state (a hand-edited snapshot): the ledger holds more
    // fighters than the engine reports. Every growing-or-moving operation is
    // refused until the state is fixed.
    let mut ledger = stocked(&f);
    let mut snapshot = ledger.snapshot();
    for entry in &mut snapshot.stock {
        if entry.model == Some(11) {
            entry.count += 1000;
        }
    }
    ledger = AircraftServiceLedger::restore(snapshot).unwrap();
    let before = ledger.snapshot();
    assert!(matches!(
        ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 1)]),
        Err(AssignError::RoleTotalExceeded { adding: 0, .. })
    ));
    assert_eq!(ledger.snapshot(), before);
}

#[test]
fn service_assign_refuses_a_stale_request_after_the_stock_moved() {
    let f = fixture();
    let mut ledger = stocked(&f);
    // A caller that queued an assignment of 50 of model 11 commits after the
    // stock was spent elsewhere: refused with the concrete reason, not a
    // partial fit and never a negative stock.
    ledger.assign(&f, 1, 9, ServiceRole::Fighter, &[wing_of(Some(11), 100)]).unwrap();
    let before = ledger.snapshot();
    assert_eq!(
        ledger.assign(&f, 1, 2, ServiceRole::Fighter, &[wing_of(Some(11), 50)]),
        Err(AssignError::InsufficientStock { model: Some(11), have: 0, want: 50 })
    );
    assert_eq!(ledger.snapshot(), before);
}

// ---------------------------------------------------------------------------
// Withdrawal
// ---------------------------------------------------------------------------

#[test]
fn service_withdraw_returns_planes_to_the_same_stock_and_refuses_excess() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20)]).unwrap();
    ledger.withdraw(1, 1, Some(11), 10).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().named.get(&11), Some(&40));
    assert_eq!(ledger.named_stock(1, 11), 60);
    ledger.withdraw(1, 1, None, 20).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().anonymous, 0);
    assert_eq!(ledger.anonymous_stock(1, ServiceRole::Fighter), 40);
    // The empty wing assignment disappears, stock keeps the planes.
    ledger.withdraw(1, 1, Some(11), 40).unwrap();
    assert!(ledger.wing_assignment(1).is_none());
    assert_eq!(ledger.role_ledger_total(&f, 1, ServiceRole::Fighter).unwrap(), 200);

    let before = ledger.snapshot();
    for attempt in [
        ledger.withdraw(1, 1, Some(11), 1),
        ledger.withdraw(1, 99, Some(11), 1),
        ledger.withdraw(2, 1, Some(11), 1),
        ledger.withdraw(1, 1, Some(11), 0),
    ] {
        attempt.unwrap_err();
    }
    assert_eq!(ledger.snapshot(), before);
}

// ---------------------------------------------------------------------------
// Replenishment (preview + commit)
// ---------------------------------------------------------------------------

#[test]
fn service_replenish_draws_named_then_anonymous_and_commits_exactly() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50)]).unwrap();
    // Stock: 50 of model 11, 60 of model 12, 40 anonymous fighters.
    let plan = ledger.replenish_preview(&f, 1, 1, 100).unwrap();
    assert_eq!(plan.draws, vec![wing_of(Some(11), 50)], "the wing's 50 missing planes, model id ascending");
    assert_eq!(plan.added, 50);
    assert_eq!(ledger.wing_assignment(1).unwrap().total(), 50, "the preview changed nothing");
    let added = ledger.replenish_commit(&f, &plan).unwrap();
    assert_eq!(added, 50);
    assert_eq!(ledger.wing_assignment(1).unwrap().total(), 100);
    assert_eq!(ledger.named_stock(1, 11), 0);
    assert_eq!(ledger.named_stock(1, 12), 60);
    ledger.check_invariants(&f).unwrap();

    // Stock exhaustion yields an honest partial plan (named, then anonymous).
    let plan = ledger.replenish_preview(&f, 1, 1, 300).unwrap();
    assert_eq!(plan.draws, vec![wing_of(Some(12), 60), wing_of(None, 40)]);
    assert_eq!(plan.added, 100);
    ledger.replenish_commit(&f, &plan).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().total(), 200);
    assert_eq!(ledger.role_ledger_total(&f, 1, ServiceRole::Fighter).unwrap(), 200, "every received fighter is on the wing");
}

#[test]
fn service_replenish_commit_refuses_a_stale_plan_instead_of_going_negative() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50)]).unwrap();
    let plan = ledger.replenish_preview(&f, 1, 1, 100).unwrap();
    // The stock moved after the preview: the same planes were assigned away.
    ledger.assign(&f, 1, 7, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(Some(12), 20)]).unwrap();
    let before = ledger.snapshot();
    assert_eq!(ledger.replenish_commit(&f, &plan), Err(AssignError::InsufficientStock { model: Some(11), have: 0, want: 50 }));
    assert_eq!(ledger.snapshot(), before, "the stale commit changed nothing");
}

#[test]
fn service_replenish_refuses_uninterpretable_stock_with_its_diagnostic() {
    let f = fixture();
    // Inject an uninterpretable model into stock through a snapshot (intake
    // would have refused it): the next replenish must not silently skip it.
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50)]).unwrap();
    let mut snapshot = ledger.snapshot();
    snapshot.stock.push(StockEntry { owner: 1, role: ServiceRole::Fighter, model: Some(31), count: 5 });
    let ledger = AircraftServiceLedger::restore(snapshot).unwrap();
    assert!(matches!(ledger.replenish_preview(&f, 1, 1, 100), Err(AssignError::UnresolvableModel { model: 31, .. })));
    assert!(ledger.check_invariants(&f).is_err(), "invariants flag the uninterpretable stock too");
}

// ---------------------------------------------------------------------------
// Losses
// ---------------------------------------------------------------------------

#[test]
fn service_losses_destroy_actual_batches_and_never_return_to_stock() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20)]).unwrap();
    let stock_before = ledger.snapshot().stock;
    ledger.apply_losses(1, 1, &[wing_of(Some(11), 30), wing_of(None, 5)]).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().named.get(&11), Some(&20));
    assert_eq!(ledger.wing_assignment(1).unwrap().anonymous, 15);
    assert_eq!(ledger.role_ledger_total(&f, 1, ServiceRole::Fighter).unwrap(), 165);
    assert_eq!(ledger.snapshot().stock, stock_before, "destroyed planes are not back in any stock");

    // A repeated submission of the same losses is refused whole.
    let before = ledger.snapshot();
    assert_eq!(
        ledger.apply_losses(1, 1, &[wing_of(Some(11), 30), wing_of(None, 5)]),
        Err(LossError::InsufficientBatch { model: Some(11), have: 20, want: 30 })
    );
    assert_eq!(ledger.snapshot(), before);

    for attempt in [
        ledger.apply_losses(1, 1, &[]),
        ledger.apply_losses(1, 1, &[wing_of(Some(11), 0)]),
        ledger.apply_losses(1, 99, &[wing_of(Some(11), 1)]),
        ledger.apply_losses(2, 1, &[wing_of(Some(11), 1)]),
        // The wing flew no model 12.
        ledger.apply_losses(1, 1, &[wing_of(Some(12), 1)]),
        // The same model twice in one submission.
        ledger.apply_losses(1, 1, &[wing_of(Some(11), 1), wing_of(Some(11), 1)]),
        // Only 20 of model 11 remain on the wing.
        ledger.apply_losses(1, 1, &[wing_of(Some(11), 21)]),
        // Only 15 anonymous planes remain.
        ledger.apply_losses(1, 1, &[wing_of(None, 16)]),
    ] {
        attempt.unwrap_err();
    }
    assert_eq!(ledger.snapshot(), before, "every refused loss left the whole ledger untouched");

    // Losing every last plane disbands the assignment.
    ledger.apply_losses(1, 1, &[wing_of(Some(11), 20), wing_of(None, 15)]).unwrap();
    assert!(ledger.wing_assignment(1).is_none());
}

// ---------------------------------------------------------------------------
// Sortie batches
// ---------------------------------------------------------------------------

#[test]
fn service_sortie_batches_apportion_the_wing_count_exactly_and_deterministically() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 80), wing_of(Some(12), 60), wing_of(None, 30)]).unwrap();
    // 170 batches at 33%: quotas 26 + 19 + 9 = 54, expected sortie 56, two
    // deficit planes go to the largest remainders (anonymous 90, model 12's
    // 80, model 11's 40) — the anonymous batch and model 12 gain one each.
    let batches = ledger.wing_sortie_batches(&f, 1, 1, 56, 33).unwrap();
    assert_eq!(batches.iter().map(|b| b.planes as u64).sum::<u64>(), 56, "the sortie count is split exactly");
    assert_eq!(batches.iter().map(|b| (b.model, b.planes)).collect::<Vec<_>>(), vec![(None, 10), (Some(11), 26), (Some(12), 20)],);
    assert_eq!(batches.iter().find(|b| b.model == Some(11)).unwrap().stats, stats(30.0, 9.0, 36.0, 510.0));
    assert_eq!(batches.iter().find(|b| b.model == Some(12)).unwrap().stats, stats(15.0, 7.0, 31.0, 480.0));
    // Anonymous planes fly the adapter's representative stats.
    assert_eq!(batches.iter().find(|b| b.model.is_none()).unwrap().stats, stats(5.0, 5.0, 5.0, 400.0));
    // Deterministic: the same inputs give the same batches.
    assert_eq!(ledger.wing_sortie_batches(&f, 1, 1, 56, 33).unwrap(), batches);

    // A divisible efficiency splits without a deficit; full efficiency flies
    // every plane; zero efficiency flies none.
    let half = ledger.wing_sortie_batches(&f, 1, 1, 85, 50).unwrap();
    assert_eq!(half.iter().map(|b| (b.model, b.planes)).collect::<Vec<_>>(), vec![(None, 15), (Some(11), 40), (Some(12), 30)]);
    assert_eq!(ledger.wing_sortie_batches(&f, 1, 1, 170, 100).unwrap().iter().map(|b| b.planes).sum::<u32>(), 170);
    assert!(ledger.wing_sortie_batches(&f, 1, 1, 0, 0).unwrap().is_empty());

    // A sortie count the batches cannot produce is refused, not fudged.
    for bad in [84, 86, 170, 0] {
        assert!(ledger.wing_sortie_batches(&f, 1, 1, bad, 50).is_err(), "sortie {bad} at 50% is inconsistent");
    }

    // A no-gun model keeps its legal zero attack and the flag says so.
    ledger.assign(&f, 1, 2, ServiceRole::Cas, &[wing_of(Some(21), 40)]).unwrap();
    let cas = ledger.wing_sortie_batches(&f, 1, 2, 40, 100).unwrap();
    assert_eq!(cas[0].stats.attack, 0.0);
    assert!(!cas[0].attack_stated);
    // Anonymous batches copy the representative's stated attack.
    ledger.assign(&f, 1, 3, ServiceRole::Fighter, &[wing_of(None, 10)]).unwrap();
    let anon = ledger.wing_sortie_batches(&f, 1, 3, 10, 100).unwrap();
    assert!(anon[0].attack_stated && anon[0].stats.attack > 0.0);
}

#[test]
fn service_sortie_batches_refuse_unknown_wings_owners_and_unresolvable_models() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 100), wing_of(None, 20)]).unwrap();
    // Unknown wing and wrong owner are refused before anything flies.
    assert_eq!(ledger.wing_sortie_batches(&f, 1, 99, 100, 100), Err(SortieError::UnknownWing(99)));
    assert_eq!(ledger.wing_sortie_batches(&f, 2, 1, 120, 100), Err(SortieError::WingOwnerMismatch { wing: 1, owner: 2 }));
    // An uninterpretable model refuses its sortie with the diagnostic.
    let mut snapshot = ledger.snapshot();
    snapshot.wings[0].batches.push((Some(31), 10));
    let broken = AircraftServiceLedger::restore(snapshot).unwrap();
    assert!(matches!(broken.wing_sortie_batches(&f, 1, 1, 130, 100), Err(SortieError::UnresolvableModel { model: 31, .. })));
    // Anonymous planes without adapter stats refuse instead of inventing.
    let mut bare = fixture();
    bare.anonymous.remove(&(1, ServiceRole::Fighter));
    assert!(matches!(
        ledger.wing_sortie_batches(&bare, 1, 1, 120, 100),
        Err(SortieError::AnonymousStatsUnknown { owner: 1, role: ServiceRole::Fighter })
    ));
}

// ---------------------------------------------------------------------------
// Trimming (engine-driven shrinkage)
// ---------------------------------------------------------------------------

#[test]
fn service_trim_removes_anonymous_first_then_named_and_disbands_at_zero() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(Some(12), 30), wing_of(None, 20)]).unwrap();
    ledger.trim_wing(1, 1, 90).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().anonymous, 10, "anonymous planes go first");
    ledger.trim_wing(1, 1, 60).unwrap();
    let wing = ledger.wing_assignment(1).unwrap();
    assert_eq!((wing.named.get(&11), wing.named.get(&12), wing.anonymous), (Some(&30), Some(&30), 0));
    // Trimming to the current or a higher count is a no-op.
    ledger.trim_wing(1, 1, 60).unwrap();
    ledger.trim_wing(1, 1, 1000).unwrap();
    assert_eq!(ledger.wing_assignment(1).unwrap().total(), 60);
    // Zero disbands.
    ledger.trim_wing(1, 1, 0).unwrap();
    assert!(ledger.wing_assignment(1).is_none());
    assert_eq!(ledger.trim_wing(1, 1, 0), Err(TrimError::UnknownWing(1)), "the wing is gone; a second trim is a caller bug");
    assert_eq!(ledger.trim_wing(2, 9, 0), Err(TrimError::UnknownWing(9)));
}

// ---------------------------------------------------------------------------
// Snapshot / restore
// ---------------------------------------------------------------------------

#[test]
fn service_snapshot_restore_round_trip_preserves_the_ledger_exactly() {
    let f = fixture();
    let mut ledger = stocked(&f);
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20)]).unwrap();
    ledger.assign(&f, 1, 2, ServiceRole::Cas, &[wing_of(Some(21), 30)]).unwrap();
    ledger.receive(&f, 2, ServiceRole::Fighter, Some(12), 25).unwrap();
    ledger.assign(&f, 2, 3, ServiceRole::Fighter, &[wing_of(Some(12), 25)]).unwrap();
    ledger.receive(&f, 2, ServiceRole::Bomber, None, 15).unwrap();
    let snapshot = ledger.snapshot();
    let restored = AircraftServiceLedger::restore(snapshot.clone()).expect("a healthy snapshot restores");
    assert_eq!(restored, ledger, "the round trip is exact");
    assert_eq!(restored.snapshot(), snapshot);
    restored.check_invariants(&f).expect("the restored ledger keeps every invariant");
}

#[test]
fn service_restore_refuses_damaged_snapshots_as_a_whole() {
    let mut ledger = stocked(&fixture());
    ledger.assign(&fixture(), 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 50), wing_of(None, 20)]).unwrap();
    let healthy = ledger.snapshot();

    let mut zero_stock = healthy.clone();
    zero_stock.stock.push(StockEntry { owner: 1, role: ServiceRole::Fighter, model: Some(12), count: 0 });
    assert!(matches!(AircraftServiceLedger::restore(zero_stock), Err(RestoreError::ZeroCount { owner: 1, .. })));
    let mut zero_batch = healthy.clone();
    zero_batch.wings[0].batches.push((Some(12), 0));
    assert!(matches!(AircraftServiceLedger::restore(zero_batch), Err(RestoreError::ZeroCount { .. })));
    let mut dup_stock = healthy.clone();
    let first = dup_stock.stock.iter().find(|e| e.model == Some(11)).unwrap().clone();
    dup_stock.stock.push(first);
    assert_eq!(AircraftServiceLedger::restore(dup_stock), Err(RestoreError::DuplicateStock { owner: 1, model: 11 }));
    let mut dup_anon = healthy.clone();
    let anon = dup_anon.stock.iter().find(|e| e.model.is_none()).unwrap().clone();
    dup_anon.stock.push(anon);
    assert!(matches!(AircraftServiceLedger::restore(dup_anon), Err(RestoreError::DuplicateAnonymousStock { .. })));
    let mut dup_wing = healthy.clone();
    dup_wing.wings.push(dup_wing.wings[0].clone());
    assert_eq!(AircraftServiceLedger::restore(dup_wing), Err(RestoreError::DuplicateWing(1)));
    let mut dup_batch = healthy.clone();
    dup_batch.wings[0].batches.push((Some(11), 10));
    assert_eq!(AircraftServiceLedger::restore(dup_batch), Err(RestoreError::DuplicateBatch { wing: 1, model: Some(11) }));
    let mut dup_anon_batch = healthy.clone();
    dup_anon_batch.wings[0].batches.push((None, 5));
    assert_eq!(AircraftServiceLedger::restore(dup_anon_batch), Err(RestoreError::DuplicateBatch { wing: 1, model: None }));
    let mut reserved = healthy.clone();
    reserved.stock.push(StockEntry { owner: u16::MAX, role: ServiceRole::Fighter, model: Some(11), count: 1 });
    assert_eq!(AircraftServiceLedger::restore(reserved), Err(RestoreError::ReservedOwner));
    let mut reserved_wing = healthy;
    reserved_wing.wings.push(WingEntry { wing: 2, owner: u16::MAX, role: ServiceRole::Fighter, batches: vec![(Some(11), 1)] });
    assert_eq!(AircraftServiceLedger::restore(reserved_wing), Err(RestoreError::ReservedOwner));
}

// ---------------------------------------------------------------------------
// The subset rule over a whole service flow
// ---------------------------------------------------------------------------

#[test]
fn service_ledger_stays_a_subset_of_the_engine_totals_through_a_whole_flow() {
    let f = fixture();
    let mut ledger = AircraftServiceLedger::new();
    // Production intake; the engine totals are the authority throughout.
    ledger.receive(&f, 1, ServiceRole::Fighter, Some(11), 120).unwrap();
    ledger.receive(&f, 1, ServiceRole::Fighter, None, 100).unwrap();
    ledger.check_invariants(&f).unwrap();
    ledger.assign(&f, 1, 1, ServiceRole::Fighter, &[wing_of(Some(11), 80), wing_of(None, 20)]).unwrap();
    ledger.check_invariants(&f).unwrap();
    let plan = ledger.replenish_preview(&f, 1, 1, 150).unwrap();
    ledger.replenish_commit(&f, &plan).unwrap();
    ledger.check_invariants(&f).unwrap();
    ledger.apply_losses(1, 1, &[wing_of(None, 30)]).unwrap();
    ledger.check_invariants(&f).unwrap();
    ledger.withdraw(1, 1, Some(11), 20).unwrap();
    ledger.check_invariants(&f).unwrap();
    ledger.trim_wing(1, 1, 100).unwrap();
    ledger.check_invariants(&f).unwrap();
    assert_eq!(ledger.role_ledger_total(&f, 1, ServiceRole::Fighter).unwrap(), 190);

    // A ledger the engine cannot back is refused by the invariant check.
    let over = stocked(&f);
    let mut snapshot = over.snapshot();
    for entry in &mut snapshot.stock {
        if entry.model == Some(11) {
            entry.count = 10_000;
        }
    }
    let inflated = AircraftServiceLedger::restore(snapshot).unwrap();
    assert!(inflated.check_invariants(&f).is_err(), "the ledger may never hold more than the engine reports");
}

// ---------------------------------------------------------------------------
// Real game data: two committed models of the real designer chain
// ---------------------------------------------------------------------------

fn game_dir() -> std::path::PathBuf {
    std::env::var_os("AOWW_DATA_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("game-data"))
}

/// Fails the test when the real game data is absent; real-data tests never
/// skip silently.
fn require_game_data() -> std::path::PathBuf {
    let dir = game_dir();
    assert!(
        dir.join("common/units/equipment/plane_airframes.txt").is_file(),
        "real game data is required at {} (set AOWW_DATA_DIR); real-data tests do not skip",
        dir.display()
    );
    dir
}

/// Every gate passes: the test submits designs as a country that researched
/// everything with the DLC installed and plenty of air experience.
struct AllGates;

impl aoww_data::aircraft_design_validation::GateContext for AllGates {
    fn has_dlc(&self, _name: &str) -> Option<bool> {
        Some(true)
    }
    fn airframe_tech_unlocked(&self, _airframe_id: &str) -> Option<bool> {
        Some(true)
    }
    fn module_tech_unlocked(&self, _module_id: &str) -> Option<bool> {
        Some(true)
    }
    fn evaluate_trigger(&self, _script: &aoww_script::Script) -> Option<bool> {
        Some(true)
    }
    fn air_experience_hundredths(&self) -> Option<i64> {
        Some(100_000)
    }
    fn xp_rules(&self) -> Option<aoww_data::aircraft_design_validation::XpRules> {
        Some(aoww_data::aircraft_design_validation::XpRules { add: 500, replace: 300, convert: 100, remove: 100 })
    }
    fn design_name_taken(&self, _name: &str) -> Option<bool> {
        Some(false)
    }
}

/// The documented integration adapter, reduced to committed plans: model id →
/// the designer's `CommitPlan`; the spec reads the four combat stats from the
/// plan's totals exactly as the `World` adapter is specified to read them from
/// `EquipmentDesign.plan.stats` (missing `air_attack` is the legal no-gun
/// case; `air_defence`, `air_agility`, `maximum_speed` are required).
struct PlanSource {
    plans: BTreeMap<u32, aoww_data::aircraft_design_validation::CommitPlan>,
    totals: BTreeMap<(u16, ServiceRole), i64>,
}

impl PlanSource {
    fn spec_of(&self, plan: &aoww_data::aircraft_design_validation::CommitPlan) -> Result<ModelSpec, ModelIssue> {
        let defence =
            usable_stat("air_defence", *plan.stat_preview.totals.get("air_defence").ok_or(ModelIssue::MissingStat("air_defence"))?)?;
        let agility =
            usable_stat("air_agility", *plan.stat_preview.totals.get("air_agility").ok_or(ModelIssue::MissingStat("air_agility"))?)?;
        let speed =
            usable_stat("maximum_speed", *plan.stat_preview.totals.get("maximum_speed").ok_or(ModelIssue::MissingStat("maximum_speed"))?)?;
        let (attack, attack_stated) = match plan.stat_preview.totals.get("air_attack") {
            Some(&value) => (usable_stat("air_attack", value)?, true),
            None => (0.0, false),
        };
        // The airframe type decides the role; both designs here are fighters
        // (`small_plane_airframe_1`, type = fighter) with no bombs fitted.
        Ok(ModelSpec { role: ServiceRole::Fighter, creator: 1, stats: ServiceStats { attack, defence, agility, speed }, attack_stated })
    }
}

impl ServiceModelSource for PlanSource {
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        self.plans.get(&model).map(|plan| self.spec_of(plan)).transpose()
    }
    fn role_total(&self, owner: u16, role: ServiceRole) -> Option<i64> {
        self.totals.get(&(owner, role)).copied()
    }
    fn anonymous_stats(&self, _owner: u16, _role: ServiceRole) -> Option<ServiceStats> {
        Some(stats(5.0, 5.0, 5.0, 400.0))
    }
}

/// Commits `weapon` onto the real `small_plane_airframe_1` through the real
/// designer chain and returns the plan.
fn commit_real_fighter(
    catalog: &aoww_data::aircraft_catalog::AircraftCatalog,
    weapon: &str,
    name: &str,
) -> aoww_data::aircraft_design_validation::CommitPlan {
    use aoww_data::aircraft_design_draft::AircraftDraft;
    let mut draft = AircraftDraft::new(catalog, "small_plane_airframe_1").expect("the real airframe resolves");
    draft.set_module(catalog, "fixed_main_weapon_slot", weapon).expect("the weapon fits the main weapon slot");
    aoww_data::aircraft_design_validation::prepare_commit(catalog, &draft, &AllGates, name)
        .expect("a complete fighter with weapon and engine commits")
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn service_real_data_two_committed_small_airframe_1_models_fly_different_attributes() {
    let dir = require_game_data();
    let catalog = aoww_data::aircraft_catalog::AircraftCatalog::load(&dir).expect("the real aircraft catalog loads");
    // The designer's own example (docs/air.md#aircraft-designer-data): the 1936
    // small airframe with its default engine, armed with two different real
    // fighter weapons (light_mg_2x: air_attack 5, light_mg_4x: air_attack 10,
    // both from `modules/00_plane_modules.txt`).
    let weak = commit_real_fighter(&catalog, "light_mg_2x", "MG-2x fighter");
    let strong = commit_real_fighter(&catalog, "light_mg_4x", "MG-4x fighter");
    assert_eq!(weak.stat_preview.totals["air_attack"], 5.0 * aoww_data::defines::AIR_ATTACK_FACTOR, "light_mg_2x adds 5 air_attack");
    assert_eq!(strong.stat_preview.totals["air_attack"], 10.0 * aoww_data::defines::AIR_ATTACK_FACTOR, "light_mg_4x adds 10 air_attack");
    for plan in [&weak, &strong] {
        assert_eq!(plan.stat_preview.totals["air_defence"], 9.0, "small_plane_airframe_1 defence, no module adds any");
        assert_eq!(plan.stat_preview.totals["air_agility"], 40.0, "small_plane_airframe_1 agility");
        assert!(plan.stat_preview.totals["maximum_speed"] > 0.0);
        assert!(plan.ic_cost_hundredths > 0);
    }
    assert!(strong.ic_cost_hundredths > weak.ic_cost_hundredths, "the heavier gun costs more IC");

    // The service ledger puts the two models on two same-size wings.
    let mut source = PlanSource { plans: BTreeMap::from([(1, weak), (2, strong)]), totals: BTreeMap::new() };
    source.totals.insert((1, ServiceRole::Fighter), 200);
    source.totals.insert((1, ServiceRole::Cas), 0);
    source.totals.insert((1, ServiceRole::Bomber), 0);
    source.totals.insert((1, ServiceRole::Scout), 0);
    source.totals.insert((1, ServiceRole::Transport), 0);
    let mut ledger = AircraftServiceLedger::new();
    ledger.receive(&source, 1, ServiceRole::Fighter, Some(1), 100).unwrap();
    ledger.receive(&source, 1, ServiceRole::Fighter, Some(2), 100).unwrap();
    ledger.assign(&source, 1, 1, ServiceRole::Fighter, &[wing_of(Some(1), 100)]).unwrap();
    ledger.assign(&source, 1, 2, ServiceRole::Fighter, &[wing_of(Some(2), 100)]).unwrap();
    ledger.check_invariants(&source).unwrap();
    // Same-size wings, different actual models: the combat inputs differ.
    let weak_batch = &ledger.wing_sortie_batches(&source, 1, 1, 100, 100).unwrap()[0];
    let strong_batch = &ledger.wing_sortie_batches(&source, 1, 2, 100, 100).unwrap()[0];
    assert_eq!(weak_batch.planes, strong_batch.planes);
    assert!(strong_batch.stats.attack > weak_batch.stats.attack);
    assert_eq!(weak_batch.stats.defence, strong_batch.stats.defence, "only the gun differs");
    // A wing can only fly what its stock actually holds: without the strong
    // model in stock no assignment can make a wing stronger.
    let mut empty = AircraftServiceLedger::new();
    empty.receive(&source, 1, ServiceRole::Fighter, Some(1), 100).unwrap();
    empty.assign(&source, 1, 1, ServiceRole::Fighter, &[wing_of(Some(1), 100)]).unwrap();
    assert_eq!(
        empty.assign(&source, 1, 1, ServiceRole::Fighter, &[wing_of(Some(2), 1)]),
        Err(AssignError::InsufficientStock { model: Some(2), have: 0, want: 1 }),
        "no strong model in stock, no strong wing"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn service_real_data_committed_models_keep_their_attributes_regardless_of_technology() {
    let dir = require_game_data();
    let catalog = aoww_data::aircraft_catalog::AircraftCatalog::load(&dir).expect("the real aircraft catalog loads");
    // The committed plan is a frozen record: the adapter reads the design's
    // stored totals, so later research cannot upgrade or downgrade an
    // already-serviced model (no tech-driven auto-upgrade of old models).
    let plan = commit_real_fighter(&catalog, "light_mg_2x", "Frozen fighter");
    let source = PlanSource { plans: BTreeMap::from([(7, plan)]), totals: BTreeMap::new() };
    let first = source.resolve_model(7).unwrap().unwrap();
    let again = source.resolve_model(7).unwrap().unwrap();
    assert_eq!(first, again);
    assert_eq!(first.stats.attack, 5.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32);
    assert_eq!(first.stats.defence, 9.0);
    assert_eq!(first.role, ServiceRole::Fighter);
    assert!(first.attack_stated);
}

#[test]
fn physical_split_never_exchanges_donor_or_reliability_with_same_model_stock() {
    let f = fixture();
    let mut l = AircraftServiceLedger::new();
    l.receive(&f, 1, ServiceRole::Fighter, Some(11), 20).unwrap();
    l.receive_stock_physical_batches(&[ServicePropertyEntry {
        owner: 1,
        role: ServiceRole::Fighter,
        wing: None,
        model: Some(11),
        sender: Some(2),
        reliability_delta_ppm: -100_000,
        count: 20,
    }])
    .unwrap();
    l.assign(&f, 1, 10, ServiceRole::Fighter, &[(Some(11), 20)]).unwrap();
    l.receive(&f, 1, ServiceRole::Fighter, Some(11), 20).unwrap();
    l.receive_stock_physical_batches(&[ServicePropertyEntry {
        owner: 1,
        role: ServiceRole::Fighter,
        wing: None,
        model: Some(11),
        sender: Some(3),
        reliability_delta_ppm: 100_000,
        count: 20,
    }])
    .unwrap();
    let before = l.snapshot();
    for (owner, child, batches) in [
        (2, 11, vec![(Some(11), 8)]),
        (1, 0, vec![(Some(11), 8)]),
        (1, 11, vec![(Some(11), 20)]),
        (1, 11, vec![(Some(11), 1), (Some(11), 1)]),
    ] {
        assert!(l.split_assignment(&f, owner, 10, child, &batches).is_err());
        assert_eq!(l.snapshot(), before);
    }
    l.split_assignment(&f, 1, 10, 11, &[(Some(11), 8)]).unwrap();
    assert_eq!(l.named_stock(1, 11), 20);
    assert_eq!(l.snapshot().stock, before.stock);
    let child = l.wing_physical_batches(11);
    assert_eq!(child.len(), 1);
    assert_eq!((child[0].sender, child[0].reliability_delta_ppm, child[0].count), (Some(2), -100_000, 8));
    assert_eq!(l.wing_assignment(10).unwrap().total(), 12);
    assert_eq!(l.wing_assignment(11).unwrap().total(), 8);
    l.check_invariants(&f).unwrap();
    assert_eq!(AircraftServiceLedger::restore(l.snapshot()).unwrap().snapshot(), l.snapshot());
}

#[test]
fn single_batch_sorties_check_budget_before_resolving_a_flying_model() {
    for model in [None, Some(11)] {
        let mut src = fixture();
        let mut ledger = stocked(&src);
        ledger.assign(&src, 1, 7, ServiceRole::Fighter, &[(model, 17)]).unwrap();
        for efficiency in [0, 1, 5, 6, 49, 50, 99, 100] {
            let n = 17 * u32::from(efficiency) / 100;
            let flights = ledger.wing_sortie_batches(&src, 1, 7, n, efficiency).unwrap();
            assert_eq!(flights.len(), usize::from(n > 0));
            if n > 0 {
                assert_eq!((flights[0].model, flights[0].planes), (model, n));
            }
            assert!(matches!(ledger.wing_sortie_batches(&src, 1, 7, n + 1, efficiency), Err(SortieError::InconsistentSortie { .. })));
        }
        if model.is_none() {
            src.anonymous.clear();
            assert!(ledger.wing_sortie_batches(&src, 1, 7, 0, 0).unwrap().is_empty());
            assert!(matches!(ledger.wing_sortie_batches(&src, 1, 7, 17, 100), Err(SortieError::AnonymousStatsUnknown { .. })));
        }
    }
}
