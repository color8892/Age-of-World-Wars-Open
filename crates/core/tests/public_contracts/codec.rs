//! Literal malformed payloads exercise the real codec, without proprietary data.
use aoww_core::game_data::{LeaderInfo, RosterLeader};
use aoww_core::save::{Bin, Header, Saveable};
use aoww_core::sim::{BattlePlan, GlobalFlag, LineKind, PeaceParticipant, PeacePending};
use aoww_save::MapValue;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Debug;

fn counted(count: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = count.to_le_bytes().to_vec();
    bytes.extend_from_slice(payload);
    bytes
}

fn current_reader(payload: &[u8]) -> Bin {
    // Construct independently of Bin::header's writer.
    let mut bytes = b"AOWWS".to_vec();
    bytes.extend_from_slice(&aoww_core::save::version().to_le_bytes());
    bytes.extend_from_slice(&[0u8; 20]);
    bytes.extend_from_slice(payload);
    let mut reader = Bin::reader(bytes);
    reader.header(&mut Header::default());
    reader
}

fn rejects_count_at_eof<T>(mut value: T)
where
    T: Saveable + Clone + PartialEq + Debug,
{
    for count in [1, 2, u32::MAX] {
        let before = value.clone();
        let mut reader = Bin::reader(counted(count, &[]));
        value.state(&mut reader);
        assert!(reader.done().unwrap_err().to_string().contains("element count"));
        assert_eq!(value, before, "impossible count must fail before clearing the collection");
    }
}

fn literal_round_trip<T>(expected: T, bytes: &[u8])
where
    T: Saveable + Default + PartialEq + Debug,
{
    let mut reader = Bin::reader(bytes.to_vec());
    let mut value = T::default();
    value.state(&mut reader);
    reader.done().unwrap();
    assert_eq!(value, expected);
    let mut writer = Bin::writer();
    value.state(&mut writer);
    assert_eq!(writer.written().unwrap(), bytes);
}

#[test]
fn vec_overcount_does_not_become_a_shorter_successful_list() {
    let mut reader = Bin::reader(vec![2, 0, 0, 0, 7]);
    let mut values = vec![99u8];
    reader.vec(&mut values);
    assert!(reader.done().unwrap_err().to_string().contains("element count"));
    assert_eq!(values, vec![99]);
}

#[test]
fn vec_rejects_every_truncation_of_a_literal_payload() {
    let bytes = [3, 0, 0, 0, 5, 6, 7];
    for end in 0..bytes.len() {
        let mut reader = Bin::reader(bytes[..end].to_vec());
        reader.vec(&mut Vec::<u8>::new());
        assert!(reader.done().is_err(), "accepted prefix of length {end}");
    }
    literal_round_trip(vec![5u8, 6, 7], &bytes);
}

#[test]
fn wider_elements_still_reject_truncated_bodies() {
    let mut reader = Bin::reader(counted(1, &[7, 8]));
    reader.vec(&mut Vec::<u32>::new());
    assert!(reader.done().is_err());
}

#[test]
fn vec_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(vec![7u32]);
}

#[test]
fn deque_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(VecDeque::from([7u8]));
}

#[test]
fn set_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(BTreeSet::from(["keep".to_owned()]));
}

#[test]
fn numeric_map_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(BTreeMap::from([("keep".to_owned(), 1.5f64)]));
}

#[test]
fn boolean_map_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(BTreeMap::from([("keep".to_owned(), true)]));
}

#[test]
fn string_list_map_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(BTreeMap::from([("keep".to_owned(), vec!["value".to_owned()])]));
}

#[test]
fn flag_map_rejects_nonzero_and_huge_counts_at_eof() {
    rejects_count_at_eof(BTreeMap::from([("keep".to_owned(), aoww_core::sim::GlobalFlag { set_day: 7, expires: Some(90), value: 1.5 })]));
}

#[test]
fn valid_vec_keeps_trailing_fields_and_current_version_header() {
    // Only the current version is supported (development policy).
    let mut payload = counted(2, &[7, 8]);
    payload.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    let mut reader = current_reader(&payload);
    let mut values = Vec::<u8>::new();
    let mut trailing = 0u32;
    reader.vec(&mut values);
    trailing.state(&mut reader);
    reader.done().unwrap();
    assert_eq!(values, vec![7, 8]);
    assert_eq!(trailing, 0x1234_5678);
    let mut writer = Bin::writer();
    writer.header(&mut Header::default());
    writer.vec(&mut values);
    trailing.state(&mut writer);
    assert_eq!(&writer.written().unwrap()[29..], &payload);
}

#[test]
fn empty_collections_at_eof_remain_valid() {
    let bytes = 0u32.to_le_bytes();
    literal_round_trip(Vec::<u8>::new(), &bytes);
    literal_round_trip(VecDeque::<u8>::new(), &bytes);
    literal_round_trip(BTreeSet::<String>::new(), &bytes);
    literal_round_trip(BTreeMap::<String, f64>::new(), &bytes);
    literal_round_trip(BTreeMap::<String, bool>::new(), &bytes);
    literal_round_trip(BTreeMap::<String, Vec<String>>::new(), &bytes);
    literal_round_trip(BTreeMap::<String, aoww_core::sim::GlobalFlag>::new(), &bytes);
}

#[test]
fn valid_collection_bytes_match_independent_literals() {
    literal_round_trip(VecDeque::from([7u8, 8]), &[2, 0, 0, 0, 7, 8]);
    // Count 1; key/string length 1; ASCII 'a'.
    literal_round_trip(BTreeSet::from(["a".to_owned()]), &[1, 0, 0, 0, 1, 0, 0, 0, b'a']);
    let mut bytes = vec![1, 0, 0, 0, 1, 0, 0, 0, b'a'];
    bytes.extend_from_slice(&1.5f64.to_le_bytes());
    literal_round_trip(BTreeMap::from([("a".to_owned(), 1.5f64)]), &bytes);
    literal_round_trip(BTreeMap::from([("a".to_owned(), true)]), &[1, 0, 0, 0, 1, 0, 0, 0, b'a', 1]);
    literal_round_trip(
        BTreeMap::from([("a".to_owned(), vec!["x".to_owned()])]),
        &[1, 0, 0, 0, 1, 0, 0, 0, b'a', 1, 0, 0, 0, 1, 0, 0, 0, b'x'],
    );
    let mut bytes = vec![1, 0, 0, 0, 1, 0, 0, 0, b'a'];
    bytes.extend_from_slice(&7u32.to_le_bytes());
    bytes.push(1); // Some(expiry)
    bytes.extend_from_slice(&90u32.to_le_bytes());
    bytes.extend_from_slice(&1.5f64.to_le_bytes());
    literal_round_trip(
        BTreeMap::from([("a".to_owned(), aoww_core::sim::GlobalFlag { set_day: 7, expires: Some(90), value: 1.5 })]),
        &bytes,
    );
}

#[test]
fn nested_string_list_overcount_is_not_swallowed_by_its_map() {
    let bytes = [1, 0, 0, 0, 1, 0, 0, 0, b'a', 1, 0, 0, 0];
    let mut reader = Bin::reader(bytes.to_vec());
    let mut values = BTreeMap::<String, Vec<String>>::new();
    values.state(&mut reader);
    assert!(reader.done().unwrap_err().to_string().contains("element count"));
}

#[test]
fn invalid_utf8_strings_fail_without_changing_destination() {
    for payload in [&[0xff][..], &[0xc3, 0x28][..], &[0xe4, 0xb8][..]] {
        let mut reader = current_reader(&counted(payload.len() as u32, payload));
        let mut value = "保留".to_owned();
        reader.string(&mut value);
        assert!(reader.done().unwrap_err().to_string().contains("UTF-8"), "accepted {payload:?}");
        assert_eq!(value, "保留");
    }
}

#[test]
fn valid_chinese_string_round_trips_with_current_header_and_trailing_field() {
    let mut payload = counted(6, &[0xe4, 0xb8, 0xad, 0xe6, 0x96, 0x87]);
    payload.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    let mut reader = current_reader(&payload);
    let mut value = String::new();
    let mut trailing = 0u32;
    reader.string(&mut value);
    trailing.state(&mut reader);
    reader.done().unwrap();
    assert_eq!(value, "中文");
    assert_eq!(trailing, 0x1234_5678);
    let mut writer = Bin::writer();
    writer.header(&mut Header::default());
    writer.string(&mut value);
    trailing.state(&mut writer);
    assert_eq!(&writer.written().unwrap()[29..], &payload);
}

#[test]
fn resource_rows_reject_count_at_eof_before_clearing_existing_rows() {
    let mut reader = current_reader(&counted(1, &[]));
    let mut rows = vec![[7i32; aoww_core::sim::res::N]];
    reader.res_vec(&mut rows);
    assert!(reader.done().unwrap_err().to_string().contains("element count"));
    assert_eq!(rows, vec![[7; aoww_core::sim::res::N]]);
}

#[test]
fn fixed_country_lengths_are_still_checked_before_replacement() {
    let mut reader = Bin::reader(counted(1, &[7]));
    let mut values = vec![41u8, 42];
    reader.vec_len(&mut values, 2);
    assert!(reader.done().is_err());
    assert_eq!(values, vec![41, 42]);
}

#[test]
fn matching_fixed_count_with_missing_payload_is_not_accepted() {
    let mut reader = Bin::reader(counted(2, &[7]));
    let mut values = vec![41u8, 42];
    reader.vec_len(&mut values, 2);
    assert!(reader.done().unwrap_err().to_string().contains("element count"));
    assert_eq!(values, vec![41, 42]);
}

#[test]
fn checked_count_preserves_the_first_failure() {
    let mut reader = Bin::reader(counted(u32::MAX, &[]));
    reader.fail("first failure");
    assert_eq!(reader.checked_collection_count(u32::MAX), None);
    assert_eq!(reader.done().map_err(String::from).unwrap_err(), "first failure");
}

#[test]
fn battle_plan_saveable_round_trips_all_line_kinds_and_fields() {
    for kind in [LineKind::Front, LineKind::Fallback, LineKind::Offensive, LineKind::Spearhead, LineKind::AreaDefense] {
        let mut plan = BattlePlan {
            id: 42,
            owner: 3,
            kind,
            path: vec![10, 11, 12],
            target: Some(99),
            parent: Some(7),
            divisions: vec![100, 101],
            active: true,
        };
        let mut writer = Bin::writer();
        plan.state(&mut writer);
        let bytes = writer.written().expect("BattlePlan encodes");

        let mut reader = Bin::reader(bytes);
        let mut restored = BattlePlan::default();
        restored.state(&mut reader);
        reader.done().expect("BattlePlan decodes");

        assert_eq!(restored.id, 42);
        assert_eq!(restored.owner, 3);
        assert_eq!(restored.kind, kind);
        assert_eq!(restored.path, vec![10, 11, 12]);
        assert_eq!(restored.target, Some(99));
        assert_eq!(restored.parent, Some(7));
        assert_eq!(restored.divisions, vec![100, 101]);
        assert!(restored.active);
    }
}

#[test]
fn peace_pending_saveable_validates_limited_pairs_on_write_and_read() {
    // Valid limited-peace payload round-trips cleanly.
    let mut valid = PeacePending {
        winner: 0,
        defeated: 1,
        defeated_countries: vec![1],
        participants: vec![PeaceParticipant { country: 0, contribution: 10.0, ..Default::default() }],
        limited_pairs: Some(vec![(0, 1)]),
        limited_contexts: vec![(0, 1, 55)],
        ..Default::default()
    };
    let mut writer = Bin::writer();
    valid.state(&mut writer);
    let bytes = writer.written().expect("valid PeacePending encodes");

    let mut reader = Bin::reader(bytes);
    let mut restored = PeacePending::default();
    restored.state(&mut reader);
    reader.done().expect("valid PeacePending decodes");
    assert_eq!(restored.winner, 0);
    assert_eq!(restored.defeated, 1);
    assert_eq!(restored.limited_pairs, Some(vec![(0, 1)]));
    assert_eq!(restored.limited_contexts, vec![(0, 1, 55)]);

    // Invalid limited pairs (mismatched limited_contexts) must fail on write.
    let mut invalid = PeacePending {
        winner: 0,
        defeated: 1,
        defeated_countries: vec![1],
        participants: vec![PeaceParticipant { country: 0, ..Default::default() }],
        limited_pairs: Some(vec![(0, 1)]),
        limited_contexts: Vec::new(),
        ..Default::default()
    };
    let mut bad_writer = Bin::writer();
    invalid.state(&mut bad_writer);
    assert!(bad_writer.done().is_err(), "invalid limited peace pairs rejected on write");

    // Crafting a raw serde payload with invalid limited pairs must fail on read without mutating target.
    let mut raw_writer = Bin::writer();
    raw_writer.serde(&mut invalid);
    let bad_bytes = raw_writer.written().unwrap();
    let mut bad_reader = Bin::reader(bad_bytes);
    let mut target = PeacePending { winner: 9, ..Default::default() };
    target.state(&mut bad_reader);
    assert!(bad_reader.done().is_err(), "invalid limited peace pairs rejected on read");
    assert_eq!(target.winner, 9, "failed read must not overwrite target");
}

#[test]
fn roster_leader_and_global_flag_round_trip_via_save_codecs() {
    let mut leader = RosterLeader {
        group: "democratic".to_owned(),
        ideology: "liberalism".to_owned(),
        leader: LeaderInfo {
            character: "GER_leader".to_owned(),
            name: "Example Leader".to_owned(),
            id: 77,
            traits: vec!["staunch_constitutionalist".to_owned()],
        },
    };
    let mut flag_some = GlobalFlag { set_day: 12, expires: Some(120), value: -3.5 };
    let mut flag_none = GlobalFlag { set_day: 1, expires: None, value: 42.0 };

    let mut writer = Bin::writer();
    leader.state(&mut writer);
    MapValue::entry(&mut flag_some, &mut writer);
    MapValue::entry(&mut flag_none, &mut writer);
    let bytes = writer.written().expect("RosterLeader + GlobalFlag encode");

    let mut reader = Bin::reader(bytes);
    let mut restored_leader = RosterLeader::default();
    let mut restored_some = GlobalFlag::default();
    let mut restored_none = GlobalFlag::default();
    restored_leader.state(&mut reader);
    MapValue::entry(&mut restored_some, &mut reader);
    MapValue::entry(&mut restored_none, &mut reader);
    reader.done().expect("RosterLeader + GlobalFlag decode");

    assert_eq!(restored_leader, leader);
    assert_eq!(restored_some, flag_some);
    assert_eq!(restored_none, flag_none);
}

#[test]
fn empty_fixed_list_preserves_the_following_field() {
    let mut reader = Bin::reader(counted(0, &[83]));
    let mut values = vec![41u8, 42];
    reader.vec_len(&mut values, 0);
    let mut marker = 0u8;
    aoww_save::Saveable::state(&mut marker, &mut reader);
    reader.done().unwrap();
    assert!(values.is_empty());
    assert_eq!(marker, 83);
}
