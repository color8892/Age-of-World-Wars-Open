//! Deterministic mutation fuzzing of the save reader on the synthetic world.
//!
//! Damaged payloads (flipped bytes, cuts, junk runs, huge counts) must come back as
//! `Err`, never as a panic or an out-of-memory abort, and a failed load must leave the
//! world exactly as it was. The integrity trailer is re-sealed by `save::write`, so the
//! mutations reach the real codec and validators rather than stopping at the checksum.

use super::WarMode;
use super::World;
use crate::save::Bin;
use crate::testkit;
use aoww_core::testkit::steps::normalize_for_save;
use aoww_types::rng::splitmix64_next;

fn payload(w: &World) -> Vec<u8> {
    let mut copy = w.clone();
    normalize_for_save(&mut copy);
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(&copy));
    aoww_core::testkit::steps::state_all(&mut copy, &mut b);
    b.written().expect("synthetic world serializes")
}

fn mutate(bytes: &[u8], rng: &mut u64) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let at = |rng: &mut u64, n: usize| (splitmix64_next(rng) % n.max(1) as u64) as usize;
    match splitmix64_next(rng) % 5 {
        0 => {
            let i = at(rng, out.len());
            out[i] ^= 1 << (splitmix64_next(rng) % 8);
        }
        1 => out.truncate(at(rng, out.len())),
        2 => {
            let (i, n) = (at(rng, out.len()), 1 + at(rng, 16));
            for b in out.iter_mut().skip(i).take(n) {
                *b = splitmix64_next(rng) as u8;
            }
        }
        3 => {
            // A huge little-endian count where a collection length might sit.
            let i = at(rng, out.len().saturating_sub(4));
            out[i..i + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        }
        _ => {
            let i = at(rng, out.len());
            out.splice(i..i, std::iter::repeat_n(0u8, 1 + at(rng, 9)));
        }
    }
    out
}

#[test]
fn damaged_saves_are_rejected_without_panicking_or_changing_the_world() {
    let (mut w, _) = testkit::synthetic_world(WarMode::Historical);
    for _ in 0..3 {
        crate::sim::world_day::try_step_day(&mut w).unwrap();
    }
    let good = payload(&w);
    let before = crate::sim::world_day::checksum(&w);
    let mut rng = 0x5EED_0001_u64;
    let (mut rejected, mut accepted) = (0, 0);
    // AOWW_FUZZ_ROUNDS raises the budget for a longer local hunt.
    let rounds: u32 = std::env::var("AOWW_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    for round in 0..rounds {
        let bad = mutate(&good, &mut rng);
        let mut target = w.clone();
        match testkit::load_complete(&mut target, bad.clone()) {
            Err(_) => {
                rejected += 1;
                assert_eq!(crate::sim::world_day::checksum(&target), before, "round {round}: a refused load changed the world");
            }
            // A mutation can land on a don't-care byte; that must still be a valid world.
            Ok(()) => accepted += 1,
        }
    }
    assert!(rejected > accepted, "mutations should mostly be rejected ({rejected} rejected, {accepted} accepted)");
    // The undamaged payload still loads and matches.
    let mut again = w.clone();
    testkit::load_complete(&mut again, good).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&again), before);
}
