//! Runtime regression tests shared by Cargo and the standalone harness.

use crate::operative_recruitment_pool::{
    BypassRecruitment, CandidateId, OperativeCandidateSpec, RecruitmentContext, RestoreError as PoolRestoreError,
    find_create_operative_leader_blocks,
};
use crate::operative_recruitment_runtime::{
    DeliveredIdentity, InFlightEntry, OperativeId, OperativeRecruitmentRuntime, PlayerRecruitError, RegistrationOutcome,
    RuntimeRestoreError, ScriptRegistrationError,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

// ------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------

fn parse_spec(text: &str) -> OperativeCandidateSpec {
    let (root, _) = crate::pdx::parse(text);
    OperativeCandidateSpec::from_block(&root, Some("synthetic"))
}

fn bypass_no_spec(name: &str) -> OperativeCandidateSpec {
    parse_spec(&format!(
        "name = \"{}\"\n\
         GFX = GFX_portrait_synthetic\n\
         traits = {{ operative_escape_artist operative_infiltrator }}\n\
         nationalities = {{ ENG }}\n\
         gender = female\n\
         available_to_spy_master = yes\n\
         bypass_recruitment = no",
        name
    ))
}

fn bypass_yes_spec(name: &str) -> OperativeCandidateSpec {
    parse_spec(&format!(
        "name = \"{}\"\n\
         GFX = GFX_portrait_synthetic_hero\n\
         traits = {{ operative_commando }}\n\
         nationalities = {{ POL }}\n\
         gender = male\n\
         bypass_recruitment = yes",
        name
    ))
}

fn agency_ctx(created: bool, capacity: u8, occupied: &[u8], days: u16) -> RecruitmentContext {
    RecruitmentContext {
        agency_created: created,
        slot_capacity: capacity,
        occupied_slots: occupied.iter().copied().collect(),
        recruitment_days: days,
    }
}

fn pooled(runtime: &mut OperativeRecruitmentRuntime, country: u16, spec: OperativeCandidateSpec) -> CandidateId {
    match runtime.register_script_candidate(country, spec, None, &agency_ctx(true, 4, &[], 30)) {
        Ok(RegistrationOutcome::Pooled { candidate_id }) => candidate_id,
        other => panic!("expected pooled outcome, got {:?}", other),
    }
}

fn recruit(runtime: &mut OperativeRecruitmentRuntime, country: u16, id: CandidateId, ctx: &RecruitmentContext) {
    runtime.begin_player_recruit(country, id, ctx).unwrap_or_else(|e| panic!("recruit {} failed: {}", id, e));
}

fn err_of(runtime: &mut OperativeRecruitmentRuntime, country: u16, id: CandidateId, ctx: &RecruitmentContext) -> PlayerRecruitError {
    runtime.begin_player_recruit(country, id, ctx).unwrap_err()
}

// ------------------------------------------------------------------
// Script registration: bypass_recruitment routing
// ------------------------------------------------------------------

#[test]
fn recruitment_register_no_enters_pool() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let outcome = runtime.register_script_candidate(0, bypass_no_spec("Nancy Wake"), None, &agency_ctx(true, 2, &[], 30));
    let id = match outcome {
        Ok(RegistrationOutcome::Pooled { candidate_id }) => candidate_id,
        other => panic!("expected pooled, got {:?}", other),
    };
    assert_eq!(id, CandidateId(1));
    assert_eq!(runtime.pool().candidate_count(0), 1);
    assert_eq!(runtime.total_in_flight(), 0);
    assert_eq!(runtime.total_delivered(), 0);
    // The pool candidate keeps the script identity verbatim.
    let stored = &runtime.pool().get_candidate(0, id).unwrap().spec;
    assert_eq!(stored.name.as_ref().map(String::as_str), Some("Nancy Wake"));
    assert_eq!(stored.bypass_recruitment, BypassRecruitment::No);
}

#[test]
fn recruitment_register_yes_delivers_immediately_with_identity() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let outcome = runtime.register_script_candidate(7, bypass_yes_spec("Witold Pilecki"), None, &agency_ctx(true, 2, &[0], 30));
    let identity = match outcome {
        Ok(RegistrationOutcome::Delivered(identity)) => *identity,
        other => panic!("expected delivered, got {:?}", other),
    };
    assert_eq!(identity.operative_id, OperativeId(1));
    assert_eq!(identity.candidate_id, CandidateId(0), "immediate recruits never had a pool id");
    assert_eq!(identity.country, 7);
    assert_eq!(identity.slot, 1, "slot 0 was occupied by the caller");
    assert_eq!(identity.spec.name.as_ref().map(String::as_str), Some("Witold Pilecki"));
    assert_eq!(runtime.total_delivered(), 1);
    assert_eq!(runtime.delivered_count(7), 1);
    assert_eq!(runtime.total_in_flight(), 0);
    assert_eq!(runtime.pool().total_candidate_count(), 0);
    assert_eq!(runtime.next_operative_id(), OperativeId(2));
}

#[test]
fn recruitment_register_missing_bypass_refused_no_guess() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    // The vanilla wiki makes bypass_recruitment the one mandatory argument
    // and says it "should be set to no"; the two vanilla scripts omitting
    // it (norway.txt) are undefined there, so the runtime refuses instead
    // of silently treating them as `no`.
    let (root, _) = crate::pdx::parse(
        "name = \"Kasper Skjeggenes\"\n\
         GFX = GFX_portrait_europe_generic_operative_male_22\n\
         traits = { operative_escape_artist operative_commando }\n\
         available_to_spy_master = yes\n\
         female = no\n\
         nationalities = { NOR }",
    );
    let spec = OperativeCandidateSpec::from_block(&root, Some("common/national_focus/norway.txt"));
    assert_eq!(spec.bypass_recruitment, BypassRecruitment::Missing);

    let outcome = runtime.register_script_candidate(0, spec, None, &agency_ctx(true, 2, &[], 30));
    assert_eq!(outcome, Err(ScriptRegistrationError::BypassMissing));
    assert_eq!(runtime.pool().total_candidate_count(), 0);
    assert_eq!(runtime.total_in_flight(), 0);
    assert_eq!(runtime.total_delivered(), 0);
}

#[test]
fn recruitment_register_unknown_bypass_refused() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let (root, _) = crate::pdx::parse("name = \"Odd Agent\" bypass_recruitment = perhaps");
    let spec = OperativeCandidateSpec::from_block(&root, None);
    let outcome = runtime.register_script_candidate(0, spec, None, &agency_ctx(true, 2, &[], 30));
    match outcome {
        Err(e) => {
            assert!(matches!(e, ScriptRegistrationError::BypassUnknown(_)));
            assert!(e.to_string().contains("perhaps"), "diagnostic names the value: {}", e);
        }
        Ok(_) => panic!("unknown bypass must not register"),
    }
    assert_eq!(runtime.pool().total_candidate_count(), 0);
    assert_eq!(runtime.total_delivered(), 0);
}

#[test]
fn recruitment_register_yes_refusals_consume_no_id() {
    for (name, ctx, reason) in [
        ("Early Hero", agency_ctx(false, 2, &[], 30), "not created"),
        ("Crowded Hero", agency_ctx(true, 1, &[0], 30), "no available operative slot"),
    ] {
        let mut runtime = OperativeRecruitmentRuntime::new();
        match runtime.register_script_candidate(0, bypass_yes_spec(name), None, &ctx) {
            Err(e) => assert!(e.to_string().contains(reason), "{name}: {e}"),
            Ok(_) => panic!("{name}: immediate recruit must fail"),
        }
        assert_eq!(runtime.total_delivered(), 0, "{name}");
        assert_eq!(runtime.next_operative_id(), OperativeId(1), "{name}: no id consumed on refusal");
    }
}

// ------------------------------------------------------------------
// Player recruitment: validation and slot occupancy
// ------------------------------------------------------------------

#[test]
fn recruitment_player_recruit_uses_context_days_and_slot() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Agent A"));
    // 20 days: the synthetic defines value used by the engine's loader test.
    let ctx = agency_ctx(true, 3, &[0], 20);
    let record = runtime.begin_player_recruit(0, id, &ctx).unwrap_or_else(|e| panic!("recruit failed: {}", e));
    assert_eq!(record.candidate_id, id);
    assert_eq!(record.slot, 1, "slot 0 is occupied by the caller");
    assert_eq!(record.days_left, 20);
    assert_eq!(runtime.pool().candidate_count(0), 0, "candidate left the pool");
    assert_eq!(runtime.in_flight_count(0), 1);
    assert_eq!(runtime.in_flight_slots(0), BTreeSet::from([1]));
    assert_eq!(runtime.delivered_count(0), 0);
}

#[test]
fn recruitment_in_flight_occupies_slot_until_delivery() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id1 = pooled(&mut runtime, 0, bypass_no_spec("Agent One"));
    let id2 = pooled(&mut runtime, 0, bypass_no_spec("Agent Two"));
    let ctx = agency_ctx(true, 1, &[], 30);
    recruit(&mut runtime, 0, id1, &ctx);
    // Capacity 1 is now consumed by the in-flight record.
    assert_eq!(err_of(&mut runtime, 0, id2, &ctx), PlayerRecruitError::NoAvailableSlot { capacity: 1, occupied_count: 1 });
    assert_eq!(runtime.pool().candidate_count(0), 1, "refused candidate stays in the pool");
    // Delivery frees the runtime's hold on the slot; the caller then owns
    // it through its agency occupancy.
    for _ in 0..30 {
        runtime.advance_country(0);
    }
    assert!(runtime.in_flight_slots(0).is_empty());
    let ctx_free = agency_ctx(true, 1, &[], 30);
    recruit(&mut runtime, 0, id2, &ctx_free);
    assert_eq!(runtime.in_flight_count(0), 1);
    assert_eq!(runtime.delivered_count(0), 1);
}

#[test]
fn recruitment_immediate_respects_in_flight_slots() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Waiting Agent"));
    recruit(&mut runtime, 0, id, &agency_ctx(true, 1, &[], 30));
    let before = runtime.snapshot();
    assert!(
        runtime.register_script_candidate(0, bypass_yes_spec("Immediate Agent"), None, &agency_ctx(true, 1, &[], 30)).is_err(),
        "in-flight recruitment occupies the only slot"
    );
    assert_eq!(runtime.snapshot(), before, "refused immediate recruitment changed state");
    let outcome = runtime.register_script_candidate(0, bypass_yes_spec("Immediate Agent"), None, &agency_ctx(true, 2, &[], 30)).unwrap();
    let RegistrationOutcome::Delivered(identity) = outcome else { panic!("expected immediate delivery") };
    assert_eq!(identity.slot, 1, "slot zero belongs to the in-flight recruit");
}

#[test]
fn recruitment_duplicate_recruit_click_refused_candidate_not_lost() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Once Only"));
    let ctx = agency_ctx(true, 4, &[], 30);
    recruit(&mut runtime, 0, id, &ctx);
    let before = runtime.snapshot();
    assert_eq!(
        err_of(&mut runtime, 0, id, &ctx),
        PlayerRecruitError::CandidateNotFound(id),
        "a repeated click finds no candidate and must not duplicate the recruit"
    );
    assert_eq!(runtime.snapshot(), before, "refusal changed nothing");
    assert_eq!(runtime.in_flight_count(0), 1);
}

#[test]
fn recruitment_cross_country_candidate_refused() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id_ger = pooled(&mut runtime, 3, bypass_no_spec("German Agent"));
    let ctx = agency_ctx(true, 4, &[], 30);
    assert_eq!(
        err_of(&mut runtime, 0, id_ger, &ctx),
        PlayerRecruitError::CandidateNotFound(id_ger),
        "another country's pool does not serve this id"
    );
    assert_eq!(runtime.pool().candidate_count(3), 1, "the owning country keeps its candidate");
    assert_eq!(runtime.total_in_flight(), 0);
}

#[test]
fn recruitment_no_agency_refused() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Early Bird"));
    let ctx = agency_ctx(false, 4, &[], 30);
    assert_eq!(err_of(&mut runtime, 0, id, &ctx), PlayerRecruitError::AgencyNotCreated);
    assert_eq!(runtime.pool().candidate_count(0), 1);
    assert_eq!(runtime.total_in_flight(), 0);
}

#[test]
fn recruitment_full_capacity_refused_candidate_not_lost() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Blocked"));
    // The caller's agency already fills every slot.
    let ctx = agency_ctx(true, 2, &[0, 1], 30);
    assert_eq!(err_of(&mut runtime, 0, id, &ctx), PlayerRecruitError::NoAvailableSlot { capacity: 2, occupied_count: 2 });
    assert_eq!(runtime.pool().candidate_count(0), 1);
    assert_eq!(runtime.total_in_flight(), 0);
}

#[test]
fn recruitment_caller_and_in_flight_slots_are_both_counted() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id1 = pooled(&mut runtime, 0, bypass_no_spec("First"));
    let id2 = pooled(&mut runtime, 0, bypass_no_spec("Second"));
    let id3 = pooled(&mut runtime, 0, bypass_no_spec("Third"));
    let ctx = agency_ctx(true, 3, &[2], 30);
    recruit(&mut runtime, 0, id1, &ctx); // takes slot 0
    recruit(&mut runtime, 0, id2, &ctx); // takes slot 1 (0 is in flight)
    assert_eq!(
        err_of(&mut runtime, 0, id3, &ctx),
        PlayerRecruitError::NoAvailableSlot { capacity: 3, occupied_count: 3 },
        "caller slot 2 plus in-flight slots 0 and 1 fill capacity 3"
    );
    assert_eq!(runtime.pool().candidate_count(0), 1);
}

// ------------------------------------------------------------------
// Daily advance: boundaries and exactly-once delivery
// ------------------------------------------------------------------

#[test]
fn recruitment_advance_boundary_thirty_days() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Slow Recruit"));
    let ctx = agency_ctx(true, 2, &[], 30);
    recruit(&mut runtime, 0, id, &ctx);
    for day in 1..=29 {
        let deliveries = runtime.advance_country(0);
        assert!(deliveries.is_empty(), "day {} delivered early", day);
        assert_eq!(runtime.get_in_flight(0, id).unwrap().days_left, 30 - day);
        assert_eq!(runtime.delivered_count(0), 0);
    }
    let deliveries = runtime.advance_country(0);
    assert_eq!(deliveries.len(), 1, "day 30 delivers");
    assert_eq!(deliveries[0].candidate_id, id);
    assert_eq!(runtime.delivered_count(0), 1);
    assert_eq!(runtime.total_in_flight(), 0);
}

#[test]
fn recruitment_advance_zero_and_one_day_boundaries() {
    // days = 1: delivered on the first advance.
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Quick"));
    recruit(&mut runtime, 0, id, &agency_ctx(true, 2, &[], 1));
    let deliveries = runtime.advance_country(0);
    assert_eq!(deliveries.len(), 1);
    assert_eq!(runtime.total_in_flight(), 0);

    // days = 0: nothing left to wait, delivered on the first advance.
    let mut runtime0 = OperativeRecruitmentRuntime::new();
    let id0 = pooled(&mut runtime0, 0, bypass_no_spec("Instant"));
    recruit(&mut runtime0, 0, id0, &agency_ctx(true, 2, &[], 0));
    assert_eq!(runtime0.get_in_flight(0, id0).unwrap().days_left, 0);
    let deliveries = runtime0.advance_country(0);
    assert_eq!(deliveries.len(), 1);
    assert_eq!(runtime0.total_in_flight(), 0);
}

#[test]
fn recruitment_delivery_happens_exactly_once() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = pooled(&mut runtime, 0, bypass_no_spec("Once"));
    recruit(&mut runtime, 0, id, &agency_ctx(true, 2, &[], 1));
    let first = runtime.advance_country(0);
    assert_eq!(first.len(), 1);
    let delivered_id = first[0].operative_id;
    let snapshot = runtime.snapshot();
    assert!(runtime.advance_country(0).is_empty(), "second advance redelivers nothing");
    assert!(runtime.advance_country(0).is_empty(), "third advance redelivers nothing");
    assert_eq!(runtime.snapshot(), snapshot, "the state is stable after delivery");
    assert_eq!(runtime.get_delivered(0, delivered_id).unwrap().candidate_id, id);
    assert_eq!(runtime.next_operative_id(), OperativeId(2), "no id burned twice");
}

#[test]
fn recruitment_countries_advance_independently() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let a = pooled(&mut runtime, 0, bypass_no_spec("Eng Agent"));
    let b = pooled(&mut runtime, 2, bypass_no_spec("Sov Agent"));
    let ctx = agency_ctx(true, 2, &[], 2);
    recruit(&mut runtime, 0, a, &ctx);
    recruit(&mut runtime, 2, b, &ctx);
    assert!(runtime.advance_country(0).is_empty(), "country 0 needs one more day");
    assert!(runtime.advance_country(2).is_empty(), "country 2 day 1 of 2");
    let for_two = runtime.advance_country(2);
    assert_eq!(for_two.len(), 1, "country 2 advances on its own");
    assert_eq!(for_two[0].country, 2);
    assert_eq!(runtime.in_flight_count(0), 1, "country 0 untouched");
    let for_zero = runtime.advance_country(0);
    assert_eq!(for_zero.len(), 1);
    assert_eq!(for_zero[0].country, 0);
}

// ------------------------------------------------------------------
// Identity preservation
// ------------------------------------------------------------------

#[test]
fn recruitment_same_name_keeps_distinct_identities() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let a = pooled(&mut runtime, 0, bypass_no_spec("Nancy Wake"));
    let b = pooled(&mut runtime, 0, bypass_no_spec("Nancy Wake"));
    assert_ne!(a, b, "same-named candidates are never merged");
    let ctx = agency_ctx(true, 4, &[], 30);
    recruit(&mut runtime, 0, a, &ctx);
    recruit(&mut runtime, 0, b, &ctx);
    for _ in 0..30 {
        runtime.advance_country(0);
    }
    let deliveries: Vec<DeliveredIdentity> = runtime.delivered_identities(0).into_iter().cloned().collect();
    assert_eq!(deliveries.len(), 2);
    assert_ne!(deliveries[0].operative_id, deliveries[1].operative_id);
    let names: Vec<&str> = deliveries.iter().map(|d| d.spec.name.as_ref().map(String::as_str).unwrap()).collect();
    assert_eq!(names, vec!["Nancy Wake", "Nancy Wake"]);
    assert_eq!(runtime.delivered_count(0), 2);
}

#[test]
fn recruitment_identity_preserved_through_pool_in_flight_delivered() {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let (root, _) = crate::pdx::parse(
        "name = \"Nancy Wake\"\n\
         GFX = \"GFX_portrait_nancy_wake\"\n\
         portrait_tag_override = \"ENG\"\n\
         traits = { operative_escape_artist operative_commando }\n\
         nationalities = { ENG FRA }\n\
         gender = female\n\
         available_to_spy_master = yes\n\
         bypass_recruitment = no\n\
         unrecognised_body_field = 42",
    );
    let spec = OperativeCandidateSpec::from_block(&root, Some("history/countries/ENG - Britain.txt"));
    let raw = spec.raw_items.clone();
    let id = pooled(&mut runtime, 0, spec);
    let pooled_spec = runtime.pool().get_candidate(0, id).unwrap().spec.clone();
    let ctx = agency_ctx(true, 2, &[], 30);
    recruit(&mut runtime, 0, id, &ctx);
    let in_flight = runtime.get_in_flight(0, id).unwrap();
    assert_eq!(in_flight.spec, pooled_spec, "in-flight keeps the pooled spec");
    for _ in 0..30 {
        runtime.advance_country(0);
    }
    let deliveries = runtime.advance_country(0);
    assert!(deliveries.is_empty(), "everything was delivered on the 30 advances");
    assert_eq!(runtime.delivered_count(0), 1);
    let delivered_id = OperativeId(1);
    let delivered: &DeliveredIdentity = runtime.get_delivered(0, delivered_id).unwrap();
    assert_eq!(delivered.spec.name.as_ref().map(String::as_str), Some("Nancy Wake"));
    assert_eq!(delivered.spec.gfx.as_ref().map(String::as_str), Some("GFX_portrait_nancy_wake"));
    assert_eq!(delivered.spec.traits.as_ref(), Some(&vec!["operative_escape_artist".to_string(), "operative_commando".to_string()]));
    assert_eq!(delivered.spec.nationalities.as_ref(), Some(&vec!["ENG".to_string(), "FRA".to_string()]));
    assert_eq!(delivered.spec.raw_items, raw, "raw script body survives the whole flow");
    assert_eq!(delivered.spec.unhandled_items.len(), 1);
    assert_eq!(delivered.spec.source.as_deref(), Some("history/countries/ENG - Britain.txt"));
}

// ------------------------------------------------------------------
// Snapshot / restore
// ------------------------------------------------------------------

/// A state covering every ledger: pooled, in-flight, pool-delivered and
/// immediate-delivered identities, across two countries. Generator state:
/// candidates 1-4 handed out, operative ids 1-2 delivered.
fn rich_runtime() -> OperativeRecruitmentRuntime {
    let mut runtime = OperativeRecruitmentRuntime::new();
    let _keep0 = pooled(&mut runtime, 0, bypass_no_spec("Waiting"));
    let _keep1 = pooled(&mut runtime, 0, bypass_no_spec("Waiting Two"));
    let flying = pooled(&mut runtime, 0, bypass_no_spec("Flying"));
    let done = pooled(&mut runtime, 5, bypass_no_spec("Finished"));
    let ctx = agency_ctx(true, 4, &[], 3);
    recruit(&mut runtime, 0, flying, &ctx);
    recruit(&mut runtime, 5, done, &ctx);
    for _ in 0..3 {
        runtime.advance_country(5);
    }
    runtime.register_script_candidate(0, bypass_yes_spec("Immediate Hero"), None, &agency_ctx(true, 4, &[], 3)).unwrap();
    assert_eq!(runtime.pool().candidate_count(0), 2);
    assert_eq!(runtime.in_flight_count(0), 1);
    assert_eq!(runtime.delivered_count(5), 1);
    assert_eq!(runtime.delivered_count(0), 1);
    assert_eq!(runtime.next_operative_id(), OperativeId(3));
    runtime
}

#[test]
fn recruitment_snapshot_round_trip() {
    let runtime = rich_runtime();
    let snap = runtime.snapshot();
    let restored =
        OperativeRecruitmentRuntime::restore(snap.clone(), Some(8)).unwrap_or_else(|e| panic!("restore refused a valid snapshot: {}", e));
    assert_eq!(restored.snapshot(), snap, "snapshot → restore → snapshot is identity");
    assert_eq!(restored, runtime);
    // The generators survived: the next candidate id continues at 5.
    let mut post = restored;
    let id = pooled(&mut post, 0, bypass_no_spec("Post Restore"));
    assert_eq!(id, CandidateId(5));
    assert_eq!(post.next_operative_id(), OperativeId(3), "no operative id was consumed");
}

#[test]
fn recruitment_restore_then_flow_continues() {
    let runtime = rich_runtime();
    let snap = runtime.snapshot();
    let mut restored = OperativeRecruitmentRuntime::restore(snap, Some(8)).unwrap();
    // The in-flight record keeps counting down where the snapshot left it.
    for _ in 0..2 {
        assert!(restored.advance_country(0).is_empty());
    }
    let deliveries = restored.advance_country(0);
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].spec.name.as_ref().map(String::as_str), Some("Flying"));
    assert_eq!(restored.delivered_count(0), 2);
    // The pooled candidates are still recruitable after the round trip.
    let waiting = restored.pool().list_candidates(0)[0].id;
    recruit(&mut restored, 0, waiting, &agency_ctx(true, 4, &[], 30));
    assert_eq!(restored.in_flight_count(0), 1);
}

#[test]
fn recruitment_snapshot_rejects_bad_operative_generator() {
    let runtime = rich_runtime();
    let base = runtime.snapshot();

    let mut snap = base.clone();
    snap.next_operative_id = 0;
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::ReservedOperativeId));

    let mut snap = base.clone();
    snap.next_operative_id = u64::MAX;
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::NextOperativeIdOverflow));

    let mut snap = base.clone();
    snap.next_operative_id = 2;
    assert_eq!(
        OperativeRecruitmentRuntime::restore(snap, None),
        Err(RuntimeRestoreError::OperativeIdRollback { operative_id: OperativeId(2), next_id: 2 })
    );

    let mut snap = base;
    let dup = snap.delivered[0].clone();
    snap.delivered.push(dup);
    let dup_id = snap.delivered.last().unwrap().identity.operative_id;
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::DuplicateOperativeId(dup_id)));
}

#[test]
fn recruitment_snapshot_rejects_bad_in_flight_references() {
    let runtime = rich_runtime();
    let base = runtime.snapshot();

    let mut snap = base.clone();
    snap.in_flight[0].record.candidate_id = CandidateId(0);
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::ReservedInFlightCandidateId));

    let mut snap = base.clone();
    snap.in_flight[0].record.candidate_id = CandidateId(99);
    assert_eq!(
        OperativeRecruitmentRuntime::restore(snap, None),
        Err(RuntimeRestoreError::InFlightCandidateRollback { candidate_id: CandidateId(99), next_id: 5 })
    );

    let mut snap = base.clone();
    let mut record = snap.in_flight[0].record.clone();
    record.candidate_id = CandidateId(3);
    snap.in_flight.push(InFlightEntry { country: 0, record });
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::DuplicateInFlightCandidate(CandidateId(3))));

    // Two recruits of one country in the same slot.
    let mut snap = base;
    let first = snap.in_flight[0].clone();
    let mut record = first.record.clone();
    record.candidate_id = CandidateId(if first.record.candidate_id.0 == 4 { 2 } else { 4 });
    snap.in_flight.push(InFlightEntry { country: first.country, record });
    assert_eq!(
        OperativeRecruitmentRuntime::restore(snap, None),
        Err(RuntimeRestoreError::DuplicateInFlightSlot { country: first.country, slot: first.record.slot })
    );
}

#[test]
fn recruitment_snapshot_rejects_candidate_reference_collisions() {
    let runtime = rich_runtime();
    let base = runtime.snapshot();

    // A candidate id both in the pool and in flight.
    let mut snap = base.clone();
    snap.in_flight[0].record.candidate_id = CandidateId(1);
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::CandidateReferenceCollision(CandidateId(1))));

    // A candidate id both in the pool and delivered.
    let mut snap = base.clone();
    snap.delivered[1].identity.candidate_id = CandidateId(2);
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::CandidateReferenceCollision(CandidateId(2))));

    // The same candidate id delivered twice.
    let mut snap = base;
    snap.delivered[0].identity.candidate_id = snap.delivered[1].identity.candidate_id;
    let collided = CandidateId(4);
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::CandidateReferenceCollision(collided)));
}

#[test]
fn recruitment_snapshot_rejects_country_errors() {
    let runtime = rich_runtime();
    let base = runtime.snapshot();

    let mut snap = base.clone();
    snap.in_flight[0].country = 5;
    assert_eq!(
        OperativeRecruitmentRuntime::restore(snap, None),
        Err(RuntimeRestoreError::CountryMismatch { entry_country: 5, record_country: 0 })
    );

    let mut snap = base.clone();
    snap.delivered[0].country = 3;
    assert_eq!(
        OperativeRecruitmentRuntime::restore(snap, None),
        Err(RuntimeRestoreError::CountryMismatch { entry_country: 3, record_country: 0 })
    );

    let mut snap = base;
    snap.delivered[0].country = 8;
    snap.delivered[0].identity.country = 8;
    assert_eq!(OperativeRecruitmentRuntime::restore(snap, Some(8)), Err(RuntimeRestoreError::CountryOutOfRange { country: 8, limit: 8 }));
}

#[test]
fn recruitment_snapshot_rejects_broken_pool_part_and_is_atomic() {
    let runtime = rich_runtime();
    let base = runtime.snapshot();

    // Pool-side corruption surfaces as the delegated pool error.
    let mut snap = base.clone();
    let entry = snap.pool.entries[0].clone();
    snap.pool.entries.push(entry);
    let dup = snap.pool.entries.last().unwrap().candidate.id;
    assert_eq!(
        OperativeRecruitmentRuntime::restore(snap, None),
        Err(RuntimeRestoreError::Pool(PoolRestoreError::DuplicateCandidateId(dup)))
    );

    // Corruption in the last entry refuses the whole snapshot: no partial
    // restore that would silently drop the earlier records.
    let mut snap = base;
    snap.delivered.last_mut().unwrap().identity.operative_id = OperativeId(99);
    assert!(matches!(OperativeRecruitmentRuntime::restore(snap, None), Err(RuntimeRestoreError::OperativeIdRollback { .. })));
}

// ------------------------------------------------------------------
// Real vanilla data
// ------------------------------------------------------------------

fn game_dir() -> Option<PathBuf> {
    crate::pdx::test_game_dir()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn recruitment_real_nancy_wake_full_flow() {
    let Some(dir) = game_dir() else { return };
    let path = dir.join("history/countries/ENG - Britain.txt");
    let text = crate::pdx::read_text(&path).expect("read ENG history");
    let (root, _) = crate::pdx::parse(&text);
    let mut blocks = Vec::new();
    find_create_operative_leader_blocks(&root, &mut blocks);
    let nancy = blocks.iter().find(|b| b.get_str("name") == Some("Nancy Wake")).expect("Nancy Wake in ENG history");

    let spec = OperativeCandidateSpec::from_block(nancy, Some("history/countries/ENG - Britain.txt"));
    assert_eq!(spec.bypass_recruitment, BypassRecruitment::No);

    let mut runtime = OperativeRecruitmentRuntime::new();
    let id = match runtime.register_script_candidate(0, spec, None, &agency_ctx(true, 1, &[], 30)).unwrap() {
        RegistrationOutcome::Pooled { candidate_id } => candidate_id,
        other => panic!("Nancy Wake must pool: {:?}", other),
    };
    assert_eq!(runtime.pool().candidate_count(0), 1);

    // Capacity 1 with slot 0 taken: the recruit is refused and nothing is
    // lost; once the caller frees the slot, the flow completes.
    let full = agency_ctx(true, 1, &[0], 30);
    assert_eq!(err_of(&mut runtime, 0, id, &full), PlayerRecruitError::NoAvailableSlot { capacity: 1, occupied_count: 1 });
    let ctx = agency_ctx(true, 1, &[], 30);
    recruit(&mut runtime, 0, id, &ctx);
    for _ in 0..29 {
        assert!(runtime.advance_country(0).is_empty());
    }
    let deliveries = runtime.advance_country(0);
    assert_eq!(deliveries.len(), 1, "Nancy Wake is ready on day 30, exactly once");
    assert_eq!(deliveries[0].spec.name.as_ref().map(String::as_str), Some("Nancy Wake"));
    assert_eq!(deliveries[0].spec.gfx.as_ref().map(String::as_str), Some("GFX_portrait_nancy_wake"));
    assert_eq!(deliveries[0].spec.traits.as_ref(), Some(&vec!["operative_escape_artist".to_string()]));
    assert_eq!(deliveries[0].spec.nationalities.as_ref(), Some(&vec!["ENG".to_string()]));
    assert!(runtime.advance_country(0).is_empty(), "delivered exactly once");
    assert_eq!(runtime.delivered_count(0), 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn recruitment_real_pilecki_immediate_flow() {
    let Some(dir) = game_dir() else { return };
    let path = dir.join("common/national_focus/poland.txt");
    let text = crate::pdx::read_text(&path).expect("read Poland focus");
    let (root, _) = crate::pdx::parse(&text);
    let mut blocks = Vec::new();
    find_create_operative_leader_blocks(&root, &mut blocks);
    let pilecki = blocks.iter().find(|b| b.get_str("name") == Some("Witold Pilecki")).expect("Witold Pilecki in Poland focus");

    let spec = OperativeCandidateSpec::from_block(pilecki, Some("common/national_focus/poland.txt"));
    assert_eq!(spec.bypass_recruitment, BypassRecruitment::Yes);

    let mut runtime = OperativeRecruitmentRuntime::new();
    let identity = match runtime.register_script_candidate(9, spec, None, &agency_ctx(true, 2, &[], 30)).unwrap() {
        RegistrationOutcome::Delivered(identity) => *identity,
        other => panic!("Pilecki must deliver immediately: {:?}", other),
    };
    assert_eq!(identity.candidate_id, CandidateId(0));
    assert_eq!(identity.spec.name.as_ref().map(String::as_str), Some("Witold Pilecki"));
    assert_eq!(identity.spec.gfx.as_ref().map(String::as_str), Some("GFX_operative_portrait_POL_witold_pilecki"));
    assert_eq!(
        identity.spec.traits.as_ref(),
        Some(&vec!["operative_escape_artist".to_string(), "operative_infiltrator".to_string(), "operative_commando".to_string()])
    );
    assert_eq!(identity.spec.nationalities.as_ref(), Some(&vec!["POL".to_string(), "GER".to_string()]));
    assert_eq!(runtime.delivered_count(9), 1);
    assert_eq!(runtime.pool().total_candidate_count(), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn recruitment_real_data_branch_routing_scan() {
    let Some(dir) = game_dir() else { return };
    let mut pooled_count = 0u32;
    let mut delivered_count = 0u32;
    let mut missing_count = 0u32;
    let mut unknown_count = 0u32;
    for sub in ["history/countries", "common/scripted_effects", "common/national_focus", "events"] {
        let root_dir = dir.join(sub);
        assert!(root_dir.is_dir(), "expected vanilla directory {} to exist", root_dir.display());
        for entry in std::fs::read_dir(&root_dir).expect("read dir").flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "txt") {
                continue;
            }
            let Ok(src) = crate::pdx::read_text(&path) else { continue };
            if !src.contains("create_operative_leader") {
                continue;
            }
            let (root, _) = crate::pdx::parse(&src);
            let mut blocks = Vec::new();
            find_create_operative_leader_blocks(&root, &mut blocks);
            for block in blocks {
                let spec = OperativeCandidateSpec::from_block(block, path.to_str());
                let mut runtime = OperativeRecruitmentRuntime::new();
                match &spec.bypass_recruitment {
                    BypassRecruitment::No => {
                        let res = runtime.register_script_candidate(0, spec, None, &agency_ctx(true, 255, &[], 30));
                        assert!(matches!(res, Ok(RegistrationOutcome::Pooled { .. })), "bypass=no must pool in {}", path.display());
                        pooled_count += 1;
                    }
                    BypassRecruitment::Yes => {
                        let res = runtime.register_script_candidate(0, spec, None, &agency_ctx(true, 255, &[], 30));
                        assert!(matches!(res, Ok(RegistrationOutcome::Delivered(_))), "bypass=yes must deliver in {}", path.display());
                        delivered_count += 1;
                    }
                    BypassRecruitment::Missing => {
                        let res = runtime.register_script_candidate(0, spec, None, &agency_ctx(true, 255, &[], 30));
                        assert!(matches!(res, Err(ScriptRegistrationError::BypassMissing)), "missing bypass refused in {}", path.display());
                        missing_count += 1;
                    }
                    BypassRecruitment::Unknown(_) => unknown_count += 1,
                }
            }
        }
    }
    // Vanilla counts pinned by the pool scan (111 create_operative_leader
    // in these four directories): 98 no → pool, 11 yes → immediate
    // delivery, 2 missing → refused diagnostic (norway.txt), 0 unknown.
    assert_eq!(pooled_count, 98, "bypass = no routed to the pool");
    assert_eq!(delivered_count, 11, "bypass = yes routed to immediate delivery");
    assert_eq!(missing_count, 2, "missing bypass refused with diagnostic");
    assert_eq!(unknown_count, 0, "no unknown bypass values in vanilla data");
}
