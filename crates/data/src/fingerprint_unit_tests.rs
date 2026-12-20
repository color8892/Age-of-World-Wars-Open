use super::*;

#[test]
fn shared_hash_matches_standard_vectors_and_padding_boundary() {
    assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn streaming_hash_matches_reference_digests_across_block_boundaries_and_splits() {
    // Reference digests computed with an independent SHA-256 (Python hashlib) over
    // bytes `(i * 7 + 3) % 251`, around the 55/56/64-byte padding and block edges.
    let cases: [(usize, &str); 8] = [
        (55, "1deace58c745f3ecadde68a5923f494c3703fa73f0306483ccb898a5826e8d70"),
        (56, "06dbe23685750e4d3881ded95047abaf93fa8f9c5d3501dc57c717a72ff1398e"),
        (63, "47fb38b12335c9298d09280515c0666489a189d1554bb0ac1a0740806ce9d8b6"),
        (64, "dfa798724b1a8014994f363e5da7474ed26ce3757fb29e07aa47ad5a9352d37b"),
        (65, "dd2eab5a5507d7717c63ce953d9ac61752c21e664425ad1227054722a0d97f69"),
        (119, "c6e0f435df5d7d265baacca31e0602c00aa22fa6d3819aed664649294c743756"),
        (120, "17eb8960823a644bde3065620bb9d45931fe8993fd8eb692a17aff0fd725db6a"),
        (128, "3a9c1e22e20578eebe442238f431befd688bd56698eb7c77d95d3f97d8f58207"),
    ];
    for (len, expected) in cases {
        let data: Vec<u8> = (0..len).map(|i| ((i * 7 + 3) % 251) as u8).collect();
        assert_eq!(sha256_hex(&data), expected, "one-shot, {len} bytes");
        for split in [0, 1, len / 2, len.saturating_sub(1), len] {
            let (head, tail) = data.split_at(split);
            let mut hash = PortableSha256::new();
            hash.update(head);
            hash.update(tail);
            assert_eq!(hash.hex(), expected, "{len} bytes split at {split}");
        }
    }
    let mut million = PortableSha256::new();
    for _ in 0..1000 {
        million.update(&[b'a'; 1000]);
    }
    assert_eq!(million.hex(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    let mut abc = PortableSha256::new();
    abc.update(b"abc");
    assert_eq!(abc.prefix64(), 0xba78_16bf_8f01_cfea);
}
