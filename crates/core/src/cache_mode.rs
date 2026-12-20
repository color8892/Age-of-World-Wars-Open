//! Whether the static-data caches are bypassed.
//!
//! Release builds always use the caches. They are keyed by the address of the loaded static
//! data, which the game never edits. Tests edit that data in place (`Arc::make_mut` on a unique
//! `Arc` keeps the address), which a cache cannot see, so a test build bypasses the caches by
//! default and recomputes on every call. Integration targets link the regular library and start
//! with caches enabled. Cache comparisons use explicit thread-local overrides in both builds.
//!
//! The cached code is the same code in both builds: only this one runtime switch differs, and in
//! release builds it is the constant `false`.

#[cfg(not(any(test, feature = "test-support")))]
#[inline(always)]
pub(crate) const fn bypassed() -> bool {
    false
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static BYPASS: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(test)) };
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn bypassed() -> bool {
    BYPASS.with(std::cell::Cell::get)
}

/// Runs `f` on this thread with the caches on, then restores the previous mode.
#[cfg(any(test, feature = "test-support"))]
pub fn with_caches<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BYPASS.with(|b| b.set(self.0));
        }
    }
    let _restore = Restore(BYPASS.with(|b| b.replace(false)));
    f()
}

/// Bypass caches for this thread and restore its previous mode, including on unwind.
#[cfg(any(test, feature = "test-support"))]
pub fn without_caches<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BYPASS.with(|b| b.set(self.0));
        }
    }
    let _restore = Restore(BYPASS.with(|b| b.replace(true)));
    f()
}
