//! Own-thread CPU cycles only; no elapsed-time conversion, recording or drop hook.
use std::marker::PhantomData;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CycleError {
    #[cfg_attr(not(test), expect(dead_code, reason = "The OS error result is only constructed by tests."))]
    Os(u32),
    CounterReversed,
    ThreadChanged,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reading {
    pub(super) thread_id: u32,
    pub(super) cycles: u64,
}

/// A cycle span belongs to its starting OS thread. Rc's marker prevents both
/// Send and Sync, without owning an OS handle or a reference-counted allocation.
pub(super) struct CycleStart {
    started: Result<Reading, CycleError>,
    _same_thread: PhantomData<Rc<()>>,
}

impl CycleStart {
    pub(super) fn start() -> Self {
        Self::start_with(read)
    }

    pub(super) fn finish(self) -> Result<u64, CycleError> {
        self.finish_with(read)
    }

    pub(super) fn start_with(read: impl FnOnce() -> Result<Reading, CycleError>) -> Self {
        Self { started: read(), _same_thread: PhantomData }
    }

    pub(super) fn finish_with(self, read: impl FnOnce() -> Result<Reading, CycleError>) -> Result<u64, CycleError> {
        let before = self.started?;
        let after = read()?;
        if before.thread_id != after.thread_id {
            return Err(CycleError::ThreadChanged);
        }
        after.cycles.checked_sub(before.cycles).ok_or(CycleError::CounterReversed)
    }
}

fn read() -> Result<Reading, CycleError> {
    Err(CycleError::Unsupported)
}

#[cfg(test)]
#[path = "thread_cycles_unit_tests.rs"]
mod tests;
