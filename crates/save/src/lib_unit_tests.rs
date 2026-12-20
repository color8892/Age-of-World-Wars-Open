use super::*;
use std::collections::BTreeMap;

fn round_trip<T: Saveable + Default + PartialEq + std::fmt::Debug>(mut value: T, bytes: &[u8]) {
    let mut writer = Bin::writer();
    writer.item(&mut value);
    assert_eq!(writer.written().unwrap(), bytes);
    let mut reader = Bin::reader(bytes.to_vec());
    let mut restored = T::default();
    reader.item(&mut restored);
    reader.done().unwrap();
    assert_eq!(restored, value);
}

#[test]
fn numbers_strings_and_lists_are_little_endian_and_counted() {
    round_trip(0x0102_0304u32, &[4, 3, 2, 1]);
    round_trip(String::from("ab"), &[2, 0, 0, 0, b'a', b'b']);
    round_trip(vec![7u16, 8], &[2, 0, 0, 0, 7, 0, 8, 0]);
    round_trip(Some(5u8), &[1, 5]);
    round_trip(None::<u8>, &[0]);
}

#[test]
fn name_keyed_maps_write_count_then_name_and_value() {
    round_trip(BTreeMap::from([("x".to_owned(), true)]), &[1, 0, 0, 0, 1, 0, 0, 0, b'x', 1]);
    round_trip(BTreeMap::from([("y".to_owned(), vec!["z".to_owned()])]), &[1, 0, 0, 0, 1, 0, 0, 0, b'y', 1, 0, 0, 0, 1, 0, 0, 0, b'z']);
}

#[test]
fn map_booleans_other_than_zero_or_one_are_corrupt() {
    let mut reader = Bin::reader(vec![1, 0, 0, 0, 1, 0, 0, 0, b'x', 2]);
    let mut map = BTreeMap::<String, bool>::new();
    reader.item(&mut map);
    assert_eq!(reader.done().unwrap_err(), BinError::Invalid("invalid boolean".into()));
}

#[test]
fn header_rejects_other_versions() {
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(&(VERSION + 1).to_le_bytes());
    bytes.extend_from_slice(&[0; 20]);
    let mut reader = Bin::reader(bytes);
    reader.header(&mut Header::default());
    assert!(reader.done().is_err());
}
