use super::*;
use std::collections::BTreeSet;

#[test]
fn splitmix64_golden_words_and_wrapping_state() {
    let mut state = 0;
    assert_eq!(
        [splitmix64_next(&mut state), splitmix64_next(&mut state), splitmix64_next(&mut state)],
        [0xe220a8397b1dcdaf, 0x6e789e6aa1b965f4, 0x06c45d188009454f]
    );
    assert_eq!(state, 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(3));
}

/// Pinned words: a change here changes every simulation result, so it has to be deliberate.
#[test]
fn roll_golden_words() {
    assert_eq!(str_key(""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(str_key("a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(roll(Stream::ScriptEvent, &[]), GOLDEN_EMPTY);
    assert_eq!(roll(Stream::ScriptEvent, &[1, 2, 3]), GOLDEN_123);
    assert_eq!(roll(Stream::NavalCombat, &[1, 2, 3]), GOLDEN_NAVAL_123);
}

// Computed by an independent Python implementation of the same definition.
const GOLDEN_EMPTY: u64 = 0x0638_2a31_6697_afdb;
const GOLDEN_123: u64 = 0x7132_98b4_47bc_316e;
const GOLDEN_NAVAL_123: u64 = 0x77d6_e661_77d4_bc0d;

#[test]
fn stream_names_and_salts_are_unique() {
    let names: BTreeSet<_> = Stream::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(names.len(), Stream::ALL.len());
    let salts: BTreeSet<_> = Stream::ALL.iter().map(|s| s.salt()).collect();
    assert_eq!(salts.len(), Stream::ALL.len());
}

/// The weakness this module replaces: two systems keyed by the same `(day, id)` drew the same number.
#[test]
fn equal_keys_in_different_streams_are_unrelated() {
    for day in 0..64u64 {
        for id in 0..16u64 {
            let draws: BTreeSet<_> = Stream::ALL.iter().map(|&s| roll(s, &[day, id])).collect();
            assert_eq!(draws.len(), Stream::ALL.len(), "day {day} id {id}");
        }
    }
}

#[test]
fn keys_are_order_and_length_sensitive() {
    let s = Stream::LandCombat;
    let a = roll(s, &[1, 2]);
    assert_ne!(a, roll(s, &[2, 1]));
    assert_ne!(a, roll(s, &[1, 2, 0]));
    assert_ne!(roll(s, &[0]), roll(s, &[]));
    assert_ne!(roll(s, &[0]), roll(s, &[0, 0]));
    assert_eq!(a, roll(s, &[1, 2]));
}

/// Packing fields into one word with shifts let fields collide (`country << 16 ^ event`);
/// separate keys cannot.
#[test]
fn separate_keys_do_not_collide_where_packed_words_did() {
    let packed = |country: u64, event: u64| (country << 16) ^ event;
    assert_eq!(packed(1, 0), packed(0, 1 << 16));
    let s = Stream::ScriptEvent;
    assert_ne!(roll(s, &[1, 0]), roll(s, &[0, 1 << 16]));
}

#[test]
fn single_bit_changes_avalanche() {
    let s = Stream::Operatives;
    let base = roll(s, &[12_345, 678]);
    let mut total = 0u32;
    for bit in 0..64 {
        let flipped = roll(s, &[12_345 ^ (1 << bit), 678]);
        let changed = (base ^ flipped).count_ones();
        assert!((12..=52).contains(&changed), "bit {bit}: {changed} output bits changed");
        total += changed;
    }
    let mean = f64::from(total) / 64.0;
    assert!((28.0..=36.0).contains(&mean), "mean {mean}");
}

#[test]
fn unit_draws_are_in_range_and_roughly_uniform() {
    let mut buckets = [0u32; 10];
    let n = 20_000u64;
    for i in 0..n {
        let x = unit(Stream::AirAces, &[i]);
        assert!((0.0..1.0).contains(&x));
        buckets[crate::cast::f64_to_usize(x * 10.0)] += 1;
    }
    for (i, &count) in buckets.iter().enumerate() {
        assert!((1_800..=2_200).contains(&count), "bucket {i}: {count}");
    }
}

#[test]
fn chance_edges_and_rate() {
    let s = Stream::NavalMines;
    assert!((0..1_000).all(|i| !chance(s, &[i], 0.0)));
    assert!((0..1_000).all(|i| chance(s, &[i], 1.0)));
    assert!((0..1_000).all(|i| !chance(s, &[i], f64::NAN)));
    let hits = (0..10_000u64).filter(|&i| chance(s, &[i], 0.25)).count();
    assert!((2_300..=2_700).contains(&hits), "{hits}");
}

#[test]
fn below_and_index_stay_in_range() {
    let s = Stream::AiResearch;
    assert_eq!(below(s, &[1], 0), 0);
    assert_eq!(index(s, &[1], 0), 0);
    assert_eq!(below(s, &[1], 1), 0);
    let mut seen = [false; 7];
    for i in 0..1_000u64 {
        let v = index(s, &[i], 7);
        assert!(v < 7);
        seen[v] = true;
        assert!(below(s, &[i], u64::MAX) < u64::MAX);
    }
    assert!(seen.iter().all(|&s| s));
}

#[test]
fn stream_rng_is_reproducible_and_matches_its_seed() {
    let mut a = StreamRng::new(Stream::NavalCombat, &[7, 9]);
    let mut b = StreamRng::new(Stream::NavalCombat, &[7, 9]);
    let mut state = roll(Stream::NavalCombat, &[7, 9]);
    for _ in 0..32 {
        let x = a.next_u64();
        assert_eq!(x, b.next_u64());
        assert_eq!(x, splitmix64_next(&mut state));
    }
    let mut c = StreamRng::new(Stream::NavalCombat, &[7, 10]);
    let mut d = StreamRng::new(Stream::NavalSubReveal, &[7, 9]);
    let first = StreamRng::new(Stream::NavalCombat, &[7, 9]).next_u64();
    assert_ne!(first, c.next_u64());
    assert_ne!(first, d.next_u64());
    let mut r = StreamRng::new(Stream::LandTactics, &[1]);
    for _ in 0..1_000 {
        assert!((0.0..1.0).contains(&r.unit()));
        assert!((0.0..1.0).contains(&r.unit_f32()));
        assert!(r.index(5) < 5);
        assert!(r.below(3) < 3);
    }
}

#[test]
fn signed_keys_keep_their_bits() {
    assert_eq!(signed_key(-1), u64::MAX);
    assert_eq!(signed_key(5), 5);
}

/// Draws are pure: the same keys give the same number from any thread, in any order.
#[test]
fn draws_do_not_depend_on_thread_or_order() {
    let keys: Vec<u64> = (0..2_000).collect();
    let forward: Vec<u64> = keys.iter().map(|&k| roll(Stream::LandCombat, &[k, 3])).collect();
    let mut backward: Vec<(u64, u64)> = keys.iter().rev().map(|&k| (k, roll(Stream::LandCombat, &[k, 3]))).collect();
    backward.sort_unstable();
    assert_eq!(forward, backward.into_iter().map(|(_, v)| v).collect::<Vec<_>>());
    let threaded: Vec<u64> = std::thread::scope(|scope| {
        let handles: Vec<_> = keys
            .chunks(250)
            .map(|chunk| scope.spawn(move || chunk.iter().map(|&k| roll(Stream::LandCombat, &[k, 3])).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(forward, threaded);
}
