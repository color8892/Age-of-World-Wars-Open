//! Fast whole-engine tripwire on the synthetic 12×6 world (no proprietary data).
//!
//! After 1, 3 and 7 days in every `WarMode` the full-state checksum must equal the
//! recorded value. A refactor that is meant to be bit-exact fails here within
//! seconds instead of at a long real-data run; a rule change that moves the numbers
//! on purpose re-records them with `AOWW_PRINT_GOLDEN=1 cargo test ... -- --nocapture`.

use aoww_core::sim::WarMode;
use aoww_core::testkit;

const MODES: [(&str, WarMode); 3] = [("none", WarMode::None), ("historical", WarMode::Historical), ("chaos", WarMode::Chaos)];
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

/// SHA-256 prefix (v2). All twelve v1 values were verified on the same
/// serialized states before migration. Factories without a producible category stay idle.
/// This fixture has no historical declarations after the history-driven start
/// change (b544f264). Only Chaos starts with hostilities on the grid.
/// Re-recorded when every draw moved to the shared `aoww_types::rng` streams: all
/// random outcomes changed by design, from the first day on. Re-recorded when the
/// refinery raise joined the saved state (v233), which changes only the encoding. Re-recorded
/// when the AI began training wings and divisions in peace (Chaos, at war, is unchanged). Re-recorded
/// when a fuel store below its reserve began to ask for oil; day 1 is unchanged.
const PEACETIME: [u64; 3] = [4361583197949358800, 11504716927528099501, 11077442116342262283];
const GOLDEN: [[u64; 3]; 3] = [PEACETIME, PEACETIME, [2236308463477296106, 6186339872526206343, 5170696685292094405]];

#[test]
fn the_grid_has_no_history_declaring_a_war() {
    for (name, mode) in MODES {
        let (w, data) = testkit::synthetic_world(mode);
        assert_eq!(w.wars.at_war(data.tag("GER").unwrap(), data.tag("POL").unwrap()), matches!(mode, WarMode::Chaos), "{name}");
    }
}

#[test]
fn synthetic_world_checksums_match_the_recorded_values() {
    for (i, (name, mode)) in MODES.into_iter().enumerate() {
        let got = checksums(mode);
        if std::env::var_os("AOWW_PRINT_GOLDEN").is_some() {
            println!("GOLDEN {name} {got:?}");
            continue;
        }
        assert_eq!(got, GOLDEN[i], "{name}: checksums after days {CHECKPOINTS:?}");
    }
}

#[test]
fn synthetic_world_checksums_are_repeatable() {
    for (name, mode) in MODES {
        assert_eq!(checksums(mode), checksums(mode), "{name}: two runs must agree");
    }
}

/// Every draw is a pure function of its stream and keys, so the worker count cannot move a result.
#[test]
fn synthetic_world_checksums_do_not_depend_on_the_thread_count() {
    let run = |threads| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| MODES.map(|(_, mode)| checksums(mode)))
    };
    assert_eq!(run(1), run(8), "1 and 8 workers must agree in every mode");
}
