//! Worker pool construction for the simulation.

pub(crate) const MAX_SIM_THREADS: usize = 8;

fn background_workers(logical: usize, configured: Option<&str>, requested: Option<usize>) -> usize {
    let limit = requested.unwrap_or(MAX_SIM_THREADS).clamp(1, MAX_SIM_THREADS);
    configured.and_then(|s| s.parse::<usize>().ok()).filter(|&n| n > 0).unwrap_or(logical).clamp(1, limit)
}

/// The application also uses Rayon before the simulation pool exists,
/// including the map/data join and initial world construction. Bound those
/// calls at process startup, without changing the environment or library
/// callers' pools. Explicit simulation pools remain independent.
pub(crate) fn configure_background_workers(requested: Option<usize>) -> Result<(), String> {
    let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
    let configured = std::env::var("RAYON_NUM_THREADS").ok();
    let count = background_workers(logical, configured.as_deref(), requested);
    rayon::ThreadPoolBuilder::new().num_threads(count).build_global().map_err(|e| format!("failed to start background workers: {e}"))
}

/// A rayon pool of `threads` workers.
pub fn pool(threads: usize) -> Result<rayon::ThreadPool, String> {
    if !(1..=MAX_SIM_THREADS).contains(&threads) {
        return Err(format!("expected 1 to {MAX_SIM_THREADS} workers, got {threads}"));
    }
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| format!("failed to build worker pool: {e}"))
}

pub fn describe() -> String {
    let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
    format!("{logical} logical CPUs")
}

#[cfg(test)]
#[path = "cpu_unit_tests.rs"]
mod tests;
