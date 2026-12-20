//! The synthetic 12×6 world is far below most parallel size gates, so its normal
//! runs take the serial paths only. Forcing every gate open runs the parallel
//! paths on the same world; their fixed merge order must reproduce the serial
//! checksums exactly. A failure names a parallel path that changes a result.
//!
//! This is its own test binary: forcing is process-wide and must not leak into
//! the serial reference run or into other tests.

use aoww_core::sim::WarMode;
use aoww_core::testkit;

const MODES: [WarMode; 3] = [WarMode::None, WarMode::Historical, WarMode::Chaos];
const CHECKPOINTS: [u32; 3] = [1, 3, 7];

fn checksums(mode: WarMode) -> Vec<u64> {
    let (mut w, _) = testkit::synthetic_world(mode);
    let mut out = Vec::new();
    for day in 1..=*CHECKPOINTS.last().unwrap() {
        aoww_core::sim::world_day::try_step_day(&mut w).unwrap_or_else(|error| panic!("day {day}: {error}"));
        if CHECKPOINTS.contains(&day) {
            out.push(aoww_core::sim::world_day::checksum(&w));
        }
    }
    out
}

fn run(threads: usize) -> [Vec<u64>; 3] {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    pool.install(|| MODES.map(checksums))
}

#[test]
fn forced_parallel_paths_match_the_serial_run() {
    assert!(!aoww_types::parallel::forced(), "unset AOWW_FORCE_PARALLEL for the serial reference");
    let serial = run(1);
    let forced = {
        let _forced = aoww_types::parallel::force();
        [run(2), run(8)]
    };
    for (threads, got) in [2, 8].into_iter().zip(forced) {
        for ((mode, serial), got) in MODES.iter().zip(&serial).zip(got) {
            assert_eq!(&got, serial, "{mode:?}: forced parallel paths on {threads} workers, days {CHECKPOINTS:?}");
        }
    }
}
