//! Safe atomic views of counter buffers that several threads update in one phase.
//!
//! `AtomicI32` and `AtomicU32` have the same layout as `i32` and `u32`, so a `&mut [i32]` can be
//! turned into a shared `&[AtomicI32]` without copying; the adds and minimums are plain locked
//! instructions and the result does not depend on which thread gets there first.
use std::sync::atomic::{AtomicI32, AtomicU32};

/// Shared atomic view of `v` for the lifetime of the borrow.
pub fn atomic_i32(v: &mut [i32]) -> &[AtomicI32] {
    AtomicI32::from_mut_slice(v)
}

/// See [`atomic_i32`].
pub fn atomic_u32(v: &mut [u32]) -> &[AtomicU32] {
    AtomicU32::from_mut_slice(v)
}
