use aoww_core::save::Bin;
use aoww_core::sim::{PeaceAction, PeaceBid};

#[test]
fn serde_section_has_explicit_framing_and_leaves_next_field_aligned() {
    let mut value = (0x1234u16, vec![7u8, 8]);
    let mut writer = Bin::writer();
    writer.serde(&mut value);
    writer.num(&mut 0x5678u16);
    let mut literal = 5u64.to_le_bytes().to_vec();
    literal.extend_from_slice(&[0xB4, 0x24, 2, 7, 8, 0x78, 0x56]); // postcard varints, then a plain Bin u16
    assert_eq!(writer.written().unwrap(), literal);
    let mut reader = Bin::reader(literal);
    let mut restored = (0u16, Vec::<u8>::new());
    reader.serde(&mut restored);
    let mut next = 0u16;
    reader.num(&mut next);
    reader.done().unwrap();
    assert_eq!(restored, value);
    assert_eq!(next, 0x5678);
}

#[test]
fn serde_section_rejects_truncation_and_trailing_bytes_without_replacing_value() {
    let mut writer = Bin::writer();
    writer.serde(&mut (12u16, vec![1u32, 2, 3]));
    let bytes = writer.written().unwrap();
    for end in 0..bytes.len() {
        let mut reader = Bin::reader(bytes[..end].to_vec());
        let mut target = (99u16, vec![88u32]);
        reader.serde(&mut target);
        assert!(reader.done().is_err(), "accepted truncated section {end}");
        assert_eq!(target, (99, vec![88]));
    }
    let mut trailing = bytes;
    trailing.push(42);
    let len = (trailing.len() - 8) as u64;
    trailing[..8].copy_from_slice(&len.to_le_bytes());
    let mut reader = Bin::reader(trailing);
    reader.serde(&mut (0u16, Vec::<u32>::new()));
    assert!(reader.done().is_err());
}

#[test]
fn serde_peace_bids_preserve_all_actions_and_float_bits() {
    for action in [PeaceAction::Take, PeaceAction::Puppet, PeaceAction::Liberate] {
        let mut bid = PeaceBid { bidder: 2, state: 123, recipient: 4, action, cost: -0.0, contests: 3, uncontested: 4, settled: true };
        let mut writer = Bin::writer();
        writer.serde(&mut bid);
        let bytes = writer.written().unwrap();
        let mut reader = Bin::reader(bytes.clone());
        let mut restored = PeaceBid::default();
        reader.serde(&mut restored);
        reader.done().unwrap();
        assert_eq!(restored.action, action);
        assert_eq!(restored.cost.to_bits(), (-0.0f64).to_bits());
        let mut second = Bin::writer();
        second.serde(&mut restored);
        assert_eq!(second.written().unwrap(), bytes);
    }
}
