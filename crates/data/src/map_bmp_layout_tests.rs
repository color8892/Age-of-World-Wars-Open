use super::bmp_layout;

fn header(offset: i32, width: i32, height: i32, len: usize) -> Vec<u8> {
    let mut f = vec![0u8; len.max(54)];
    f[0..2].copy_from_slice(b"BM");
    f[10..14].copy_from_slice(&offset.to_le_bytes());
    f[18..22].copy_from_slice(&width.to_le_bytes());
    f[22..26].copy_from_slice(&height.to_le_bytes());
    f
}

#[test]
fn bmp_layout_rejects_empty_negative_overflowing_and_truncated_sizes() {
    assert_eq!(bmp_layout(&header(54, 0, 1, 54), 3).err(), Some("invalid size"));
    assert_eq!(bmp_layout(&header(54, -4, 1, 54), 3).err(), Some("invalid size"));
    assert_eq!(bmp_layout(&header(54, 1, 0, 54), 3).err(), Some("invalid size"));
    assert_eq!(bmp_layout(&header(-1, 1, 1, 54), 3).err(), Some("invalid size"));
    assert_eq!(bmp_layout(&header(54, i32::MAX, i32::MIN, 54), 3).err(), Some("truncated"));
    assert_eq!(bmp_layout(&header(54, 2, 2, 69), 3).err(), Some("truncated"));
    let top_down = bmp_layout(&header(54, 2, -2, 70), 3).unwrap();
    assert_eq!((top_down.width, top_down.height, top_down.stride, top_down.bottom_up), (2, 2, 8, false));
    assert!(bmp_layout(&header(54, 3, 1, 58), 1).unwrap().bottom_up);
}
