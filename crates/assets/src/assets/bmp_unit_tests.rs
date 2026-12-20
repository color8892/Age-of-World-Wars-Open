#[test]
fn zero_width_bitmap_is_rejected_without_panicking() {
    let mut f = vec![0u8; 54];
    f[0..2].copy_from_slice(b"BM");
    f[10..14].copy_from_slice(&54i32.to_le_bytes());
    f[22..26].copy_from_slice(&1i32.to_le_bytes());
    f[28] = 24;
    let path = std::env::temp_dir().join(format!("aoww-bmp-zero-width-{}.bmp", std::process::id()));
    std::fs::write(&path, &f).unwrap();
    let result = super::load(&path);
    std::fs::remove_file(&path).ok();
    assert!(result.err().is_some_and(|e| e.ends_with("invalid size")));
}
