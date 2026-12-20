use aoww_core::sim::test_runtime::IdBuild;
use aoww_core::sim::test_runtime::IdHasher;
use aoww_core::sim::test_runtime::IdMap;
use aoww_core::sim::test_runtime::IdSet;
use std::hash::BuildHasher;
use std::hash::Hash;
use std::hash::Hasher;

fn hash_of<T: Hash>(value: T) -> u64 {
    IdBuild::default().hash_one(value)
}

#[test]
fn hashing_is_deterministic_and_separates_neighbouring_ids() {
    assert_eq!(hash_of(42u32), hash_of(42u32));
    let hashes: std::collections::BTreeSet<u64> = (0u32..10_000).map(hash_of).collect();
    assert_eq!(hashes.len(), 10_000);
}

#[test]
fn byte_writes_match_the_sequential_mix() {
    let mut bytes = IdHasher::default();
    bytes.write(&[1, 2, 3]);
    let mut manual = IdHasher::default();
    for b in [1u64, 2, 3] {
        manual.mix(b);
    }
    assert_eq!(bytes.finish(), manual.finish());
}

#[test]
fn maps_and_sets_behave_like_std_collections() {
    let mut map: IdMap<u32, &str> = IdMap::default();
    map.insert(7, "seven");
    map.insert(7, "again");
    map.insert(8, "eight");
    assert_eq!(map.len(), 2);
    assert_eq!(map[&7], "again");
    let set: IdSet<u16> = [1u16, 2, 2, 3].into_iter().collect();
    assert_eq!(set.len(), 3);
}
