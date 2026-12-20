use super::{CycleError, CycleStart, Reading};
use std::cell::Cell;

#[test]
fn cycle_delta_preserves_zero_positive_and_full_width_values() {
    for (before, after, expected) in [(0, 0, 0), (7, 19, 12), (0, u64::MAX, u64::MAX), (u64::MAX - 2, u64::MAX, 2)] {
        let calls = Cell::new(0);
        let start = CycleStart::start_with(|| {
            calls.set(calls.get() + 1);
            Ok(Reading { thread_id: 3, cycles: before })
        });
        assert_eq!(calls.get(), 1);
        let result = start.finish_with(|| {
            calls.set(calls.get() + 1);
            Ok(Reading { thread_id: 3, cycles: after })
        });
        assert_eq!(result, Ok(expected));
        assert_eq!(calls.get(), 2, "one reading at each boundary");
    }
}

#[test]
fn start_failure_preserves_error_without_reading_end() {
    for error in [CycleError::Os(5), CycleError::Unsupported] {
        let start = CycleStart::start_with(|| Err(error));
        assert_eq!(start.finish_with(|| panic!("failed start must not query again")), Err(error));
    }
}

#[test]
fn end_failure_preserves_os_error() {
    let start = CycleStart::start_with(|| Ok(Reading { thread_id: 7, cycles: 100 }));
    assert_eq!(start.finish_with(|| Err(CycleError::Os(6))), Err(CycleError::Os(6)));
}

#[test]
fn decreasing_counter_is_rejected_without_wrapping_or_zero() {
    let start = CycleStart::start_with(|| Ok(Reading { thread_id: 7, cycles: u64::MAX }));
    assert_eq!(start.finish_with(|| Ok(Reading { thread_id: 7, cycles: 0 })), Err(CycleError::CounterReversed));
}

#[test]
fn thread_change_is_rejected_before_counter_comparison() {
    for after in [10, 110] {
        let start = CycleStart::start_with(|| Ok(Reading { thread_id: 7, cycles: 100 }));
        assert_eq!(start.finish_with(|| Ok(Reading { thread_id: 8, cycles: after })), Err(CycleError::ThreadChanged));
    }
}
