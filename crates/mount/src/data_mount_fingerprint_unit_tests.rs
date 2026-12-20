use super::{PortableSha256, Sha256};
#[test]
fn mount_fingerprint_sha256_known_vectors_and_streaming() {
    assert_eq!(Sha256::new().hex(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(PortableSha256::new().hex(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    let mut h = Sha256::new();
    h.update(b"a");
    h.update(b"bc");
    assert_eq!(h.hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let mut h = PortableSha256::new();
    h.update(b"a");
    h.update(b"bc");
    assert_eq!(h.hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let mut h = Sha256::new();
    for _ in 0..1_000 {
        h.update(&[b'a'; 1000]);
    }
    assert_eq!(h.hex(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    let mut h = PortableSha256::new();
    for _ in 0..1_000 {
        h.update(&[b'a'; 1000]);
    }
    assert_eq!(h.hex(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
}

#[test]
fn sha256_backends_match_for_padding_boundaries_and_large_streams() {
    for len in [55, 56, 63, 64, 65, 4096, 65536, 1048576] {
        let input: Vec<u8> = (0..len).map(|i| (i % 256) as u8).collect();
        let mut portable = PortableSha256::new();
        portable.update(&input);
        let expected = portable.hex();
        let mut selected = Sha256::new();
        selected.update(&input);
        assert_eq!(selected.hex(), expected, "whole {len}");
        for chunk_size in [31, 65536] {
            let mut portable = PortableSha256::new();
            let mut selected = Sha256::new();
            for chunk in input.chunks(chunk_size) {
                portable.update(chunk);
                selected.update(chunk);
            }
            assert_eq!(portable.hex(), expected, "portable stream {len}/{chunk_size}");
            assert_eq!(selected.hex(), expected, "selected stream {len}/{chunk_size}");
        }
    }
}

#[test]
fn sha256_field_framing_matches_portable_and_manual_little_endian_streams() {
    for len in [0, 3, 55, 56, 63, 64, 65, 4096, 65536, 1048576] {
        let input: Vec<u8> = (0..len).map(|i| (i % 256) as u8).collect();
        let mut portable = PortableSha256::new();
        portable.field(b"layer");
        portable.field(&input);
        portable.field(b"");
        let expected = portable.hex();
        let mut selected = Sha256::new();
        selected.field(b"layer");
        selected.field(&input);
        selected.field(b"");
        assert_eq!(selected.hex(), expected, "field {len}");
        let mut streamed = Sha256::new();
        streamed.field(b"layer");
        streamed.update(&(input.len() as u64).to_le_bytes());
        for chunk in input.chunks(65536) {
            streamed.update(chunk);
        }
        streamed.field(b"");
        assert_eq!(streamed.hex(), expected, "manual framing {len}");
    }
}
