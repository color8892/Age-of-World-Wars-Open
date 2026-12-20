use super::{
    CycleError, CycleFinish, CycleStart, Named, NamedCounters, RUNTIME_KEYS, RUNTIME_N, RuntimeCounters, RuntimeCycleCounters, RuntimeKey,
    RuntimeTimed, ThreadCycleErrorCount, ThreadCycleErrorReason, cycle_start, drain_named, drain_named_cycles, thread_cycles,
};
use std::cell::Cell;
use thread_cycles::Reading;

fn begin(cycles: u64) -> CycleStart {
    CycleStart::start_with(|| Ok(Reading { thread_id: 7, cycles }))
}
fn end150(start: CycleStart) -> Result<u64, CycleError> {
    start.finish_with(|| Ok(Reading { thread_id: 7, cycles: 150 }))
}

#[test]
fn disabled_cycle_scopes_never_call_start_or_finish_readers() {
    let named = NamedCounters::default();
    let wall = RuntimeCounters::new();
    let cycles = RuntimeCycleCounters::new();
    let reads = Cell::new(0);
    let start = || {
        reads.set(reads.get() + 1);
        begin(100)
    };
    let never_finish: CycleFinish = |_| panic!("disabled cycle endpoint was read");
    drop(Named::start(&named, "disabled", cycle_start(false, start), never_finish));
    drop(RuntimeTimed::start(&wall, RuntimeKey::TailSupply, false).with_cycles(&cycles, cycle_start(false, start), never_finish));
    assert_eq!(reads.get(), 0);
    assert!(drain_named_cycles(&named).is_empty());
    assert_eq!(drain_named(&named)[0].1, 1, "existing named wall scope stays enabled");
    assert_eq!(wall.take(), [(0, 0); RUNTIME_N]);
    assert!(cycles.take().iter().all(|row| row.valid_calls == 0 && row.invalid_calls == 0 && row.cycles.is_none()));
}

#[test]
fn named_cycles_are_inclusive_on_early_return_and_unwind_and_survive_wall_drain() {
    let named = NamedCounters::default();
    let run = |result: Result<(), ()>| -> Result<(), ()> {
        let _scope = Named::start(&named, "early", Some(begin(100)), end150);
        result?;
        Ok(())
    };
    assert_eq!(run(Err(())), Err(()));
    assert_eq!(run(Ok(())), Ok(()));
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _scope = Named::start(&named, "panic", Some(begin(100)), end150);
        panic!("scope must settle its diagnostic on unwind");
    }));
    assert!(panic.is_err());
    {
        let _outer = Named::start(&named, "outer", Some(begin(100)), end150);
        let _inner =
            Named::start(&named, "inner", Some(begin(110)), |start| start.finish_with(|| Ok(Reading { thread_id: 7, cycles: 125 })));
    }
    let wall = drain_named(&named);
    assert_eq!(wall.iter().map(|r| r.1).sum::<u64>(), 5);
    let rows = drain_named_cycles(&named);
    let row = |name| rows.iter().find(|row| row.key == name).unwrap();
    assert_eq!((row("early").valid_calls, row("early").cycles), (2, Some(100)));
    assert_eq!(row("panic").cycles, Some(50));
    assert_eq!(row("outer").cycles, Some(50), "inclusive parent is not reduced by child");
    assert_eq!(row("inner").cycles, Some(15));
    assert!(drain_named_cycles(&named).is_empty());
    assert!(drain_named(&named).is_empty());
    drop(Named::start(&named, "reverse drain", Some(begin(100)), end150));
    assert_eq!(drain_named_cycles(&named)[0].cycles, Some(50));
    assert_eq!(drain_named(&named)[0].1, 1, "cycle drain must retain wall calls");
}

#[test]
fn invalid_cycle_reads_keep_reasons_codes_and_successful_zero_distinct() {
    let named = NamedCounters::default();
    for code in [5, 5, 87] {
        let start = CycleStart::start_with(|| Err(CycleError::Os(code)));
        drop(Named::start(&named, "invalid", Some(start), |start| start.finish_with(|| panic!("failed start must not read an endpoint"))));
    }
    drop(Named::start(&named, "zero", Some(begin(150)), end150));
    let rows = drain_named_cycles(&named);
    let invalid = rows.iter().find(|row| row.key == "invalid").unwrap();
    assert_eq!((invalid.valid_calls, invalid.invalid_calls, invalid.cycles), (0, 3, None));
    assert_eq!(
        invalid.errors,
        vec![
            ThreadCycleErrorCount { reason: ThreadCycleErrorReason::Os, os_code: Some(5), calls: 2 },
            ThreadCycleErrorCount { reason: ThreadCycleErrorReason::Os, os_code: Some(87), calls: 1 },
        ]
    );
    let zero = rows.iter().find(|row| row.key == "zero").unwrap();
    assert_eq!((zero.valid_calls, zero.invalid_calls, zero.cycles), (1, 0, Some(0)));
    assert!(zero.errors.is_empty());
}

#[test]
fn runtime_cycle_drain_retains_wall_counters_and_all_eight_key_identities() {
    let wall = RuntimeCounters::new();
    let cycles = RuntimeCycleCounters::new();
    let run = |result: Result<(), ()>| -> Result<(), ()> {
        let _scope = RuntimeTimed::start(&wall, RuntimeKey::TailDeadlines, true).with_cycles(&cycles, Some(begin(100)), end150);
        result?;
        Ok(())
    };
    assert_eq!(run(Err(())), Err(()));
    assert_eq!(run(Ok(())), Ok(()));
    let first = cycles.take();
    assert_eq!((first[0].valid_calls, first[0].cycles), (2, Some(100)));
    assert_eq!(wall.take()[0].0, 2);
    for (i, (key, label)) in RUNTIME_KEYS.into_iter().enumerate() {
        cycles.record(key, Ok(9_007_199_254_740_993));
        assert_eq!(first[i].key, label);
    }
    let rows = cycles.take();
    assert!(rows.iter().all(|row| row.cycles == Some(9_007_199_254_740_993) && row.valid_calls == 1));
    assert!(cycles.take().iter().all(|row| row.cycles.is_none()));
    cycles.record(RuntimeKey::CountryCallbacks, Err(CycleError::Unsupported));
    let row = cycles.take().pop().unwrap();
    assert_eq!((row.valid_calls, row.invalid_calls, row.cycles), (0, 1, None));
    assert_eq!(row.errors[0].reason, ThreadCycleErrorReason::Unsupported);
    assert_eq!(wall.take(), [(0, 0); RUNTIME_N]);
}
