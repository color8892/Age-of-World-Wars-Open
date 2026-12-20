use super::*;
#[test]
fn png_rgba_and_grayscale_decode() {
    for (kind, bytes, expected) in
        [(png::ColorType::Rgba, vec![10, 20, 30, 40], [10, 20, 30, 40]), (png::ColorType::Grayscale, vec![77], [77, 77, 77, 255])]
    {
        let mut encoded = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut encoded, 1, 1);
            enc.set_color(kind);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&bytes).unwrap();
        }
        assert_eq!(decode_png(&encoded).unwrap().pixel(0, 0), expected);
    }
    assert!(decode_png(b"bad png").is_err());
}
