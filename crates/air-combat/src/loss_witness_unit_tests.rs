use super::{capture_bomber_losses, capture_bomber_losses_with_trace, record_bomber_loss, trace_settlement};
use std::cell::Cell;
use std::panic::catch_unwind;

#[test]
fn capture_filters_world_and_owner_and_accumulates_actual_losses_without_leaking() {
    record_bomber_loss(10, 2, 90);
    let (result, removed) = capture_bomber_losses(10, 2, || {
        record_bomber_loss(11, 2, 90);
        record_bomber_loss(10, 3, 90);
        record_bomber_loss(10, 2, u32::MAX);
        record_bomber_loss(10, 2, 7);
        "completed"
    });
    assert_eq!(result, "completed");
    assert_eq!(removed, u64::from(u32::MAX) + 7);
    record_bomber_loss(10, 2, 90);
    assert_eq!(capture_bomber_losses(10, 2, || ()).1, 0);
}

#[test]
fn nested_refusal_preserves_outer_capture_and_unwind_clears_tls() {
    let (_, removed) = capture_bomber_losses(10, 2, || {
        record_bomber_loss(10, 2, 3);
        let nested = catch_unwind(|| capture_bomber_losses(11, 3, || record_bomber_loss(11, 3, 90)));
        assert!(nested.is_err());
        record_bomber_loss(10, 2, 4);
    });
    assert_eq!(removed, 7);
    let panicked = catch_unwind(|| {
        capture_bomber_losses(10, 2, || {
            record_bomber_loss(10, 2, 90);
            panic!("capture body failed");
        });
    });
    assert!(panicked.is_err());
    assert_eq!(capture_bomber_losses(10, 2, || record_bomber_loss(10, 2, 5)).1, 5);
}

#[test]
fn settlement_trace_is_lazy_scoped_once_and_resets_between_captures() {
    let calls = Cell::new(0);
    let make = || {
        calls.set(calls.get() + 1);
        record_bomber_loss(10, 2, 3);
        "synthetic settlement".to_owned()
    };
    trace_settlement(10, 2, make);
    let (_, removed) = capture_bomber_losses(10, 2, || trace_settlement(10, 2, make));
    assert_eq!((calls.get(), removed), (0, 0));
    let (result, removed, traced) = capture_bomber_losses_with_trace(10, 2, || {
        trace_settlement(11, 2, make);
        trace_settlement(10, 3, make);
        assert_eq!(calls.get(), 0);
        trace_settlement(10, 2, make);
        trace_settlement(10, 2, make);
        "completed"
    });
    assert_eq!((result, removed, traced, calls.get()), ("completed", 3, true, 1));
    trace_settlement(10, 2, make);
    assert_eq!(calls.get(), 1);
    assert!(!capture_bomber_losses_with_trace(10, 2, || ()).2);
    let (_, removed, traced) = capture_bomber_losses_with_trace(10, 2, || trace_settlement(10, 2, make));
    assert_eq!((removed, traced), (3, true));
    assert_eq!(calls.get(), 2);
}
