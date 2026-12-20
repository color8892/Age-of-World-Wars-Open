//! Scoped observations of actual bomber combat debits, independent of `World`.
#![allow(clippy::missing_const_for_thread_local)]

use std::cell::Cell;

#[derive(Clone, Copy)]
struct Capture {
    world_key: usize,
    owner: u16,
    removed: u64,
    trace_enabled: bool,
    traced: bool,
}

thread_local! {
    static CAPTURE: Cell<Option<Capture>> = const { Cell::new(None) };
}

struct CaptureGuard;

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        CAPTURE.with(|slot| slot.set(None));
    }
}

/// Enter on the Rayon worker that advances this World. The address is only an
/// identity token: it is never dereferenced, and the caller keeps the World in
/// place until `run` returns. Nested capture is refused before changing TLS.
pub fn capture_bomber_losses<T>(world_key: usize, owner: u16, run: impl FnOnce() -> T) -> (T, u64) {
    let (result, removed, _) = capture_impl(world_key, owner, false, run);
    (result, removed)
}

/// Report whether a matching settlement was traced, independently of losses.
pub fn capture_bomber_losses_with_trace<T>(world_key: usize, owner: u16, run: impl FnOnce() -> T) -> (T, u64, bool) {
    capture_impl(world_key, owner, true, run)
}

fn capture_impl<T>(world_key: usize, owner: u16, trace_enabled: bool, run: impl FnOnce() -> T) -> (T, u64, bool) {
    CAPTURE.with(|slot| {
        assert!(slot.get().is_none(), "nested bomber loss capture");
        slot.set(Some(Capture { world_key, owner, removed: 0, trace_enabled, traced: false }));
    });
    let guard = CaptureGuard;
    let result = run();
    let capture = CAPTURE.with(|slot| slot.get()).unwrap_or_else(|| unreachable!("active bomber loss capture"));
    drop(guard);
    (result, capture.removed, capture.traced)
}

/// Formatting stays lazy and outside TLS; this observes computed settlement,
/// not whether its proposed rounded losses were subsequently committed.
pub fn trace_settlement(world_key: usize, owner: u16, make: impl FnOnce() -> String) {
    let trace = CAPTURE.with(|slot| {
        let Some(mut capture) = slot.get() else { return false };
        if capture.world_key != world_key || capture.owner != owner || !capture.trace_enabled || capture.traced {
            return false;
        }
        capture.traced = true;
        slot.set(Some(capture));
        true
    });
    if trace {
        println!("AIR_BOMBER_SETTLEMENT {}", make());
    }
}

/// Called only after an accepted bomber combat debit, never a proposed loss.
pub fn record_bomber_loss(world_key: usize, owner: u16, removed: u32) {
    CAPTURE.with(|slot| {
        let Some(mut capture) = slot.get() else { return };
        if capture.world_key != world_key || capture.owner != owner {
            return;
        }
        capture.removed = capture.removed.saturating_add(u64::from(removed));
        slot.set(Some(capture));
    });
}

#[cfg(test)]
#[path = "loss_witness_unit_tests.rs"]
mod tests;
