use super::*;
#[test]
fn pcm16_and_pcm24_sign_channels_and_reject_truncation() {
    let b = test_wav(16, 1, &[0, 128, 255, 127]);
    let c = decode(&b).unwrap();
    assert_eq!(&c.samples[..2], &[-1.0, -1.0]);
    assert!(c.samples[2] > 0.999);
    let b = test_wav(24, 2, &[0, 0, 128, 255, 255, 127]);
    let c = decode(&b).unwrap();
    assert_eq!(c.samples[0], -1.0);
    assert!(c.samples[1] > 0.9999);
    assert!(decode(&b[..b.len() - 1]).is_err());
    assert!(decode(b"OggSbroken").is_err());
}
