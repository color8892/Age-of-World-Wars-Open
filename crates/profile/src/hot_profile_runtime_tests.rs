use super::{RUNTIME_KEYS, RUNTIME_N, RuntimeCounters, RuntimeKey, RuntimeTimed};

#[test]
fn disabled_scopes_leave_all_local_counters_untouched() {
    let counters = RuntimeCounters::new();
    for (key, _) in RUNTIME_KEYS {
        drop(RuntimeTimed::start(&counters, key, false));
    }
    assert_eq!(counters.take(), [(0, 0); RUNTIME_N]);
}

#[test]
fn enabled_scope_records_on_early_error_and_raw_drain_resets_every_key() {
    let counters = RuntimeCounters::new();
    let run = |result: Result<(), ()>| -> Result<(), ()> {
        let _scope = RuntimeTimed::start(&counters, RuntimeKey::TailDeadlines, true);
        result?;
        Ok(())
    };
    assert_eq!(run(Err(())), Err(()));
    assert_eq!(run(Ok(())), Ok(()));
    let measured = counters.take();
    assert_eq!(measured[RuntimeKey::TailDeadlines as usize].0, 2);
    assert!(measured[1..].iter().all(|row| *row == (0, 0)));
    assert_eq!(counters.take(), [(0, 0); RUNTIME_N]);
    for (i, (key, _)) in RUNTIME_KEYS.into_iter().enumerate() {
        assert_eq!(key as usize, i, "raw row order must retain its key identity");
        counters.record(key, 9_007_199_254_740_993);
    }
    assert_eq!(counters.take(), [(1, 9_007_199_254_740_993); RUNTIME_N]);
}
