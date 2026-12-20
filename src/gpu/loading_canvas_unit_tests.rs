use super::*;
#[test]
fn canvas_is_bounded_and_renders_shared_glyphs_without_assets() {
    let small = raster_text("Loading 50%\nClose to exit", 960, 540, MAX_CANVAS_SIDE);
    assert_eq!((small.width, small.height), (960, 540));
    assert!(small.rgba.as_chunks::<4>().0.iter().any(|p| p == &FOREGROUND));
    let huge = raster_text("X", 16000, 9000, MAX_CANVAS_SIDE);
    assert!(huge.width <= MAX_CANVAS_SIDE && huge.height <= MAX_CANVAS_SIDE);
    let tiny = raster_text("LOADING", 0, 0, MAX_CANVAS_SIDE);
    assert_eq!((tiny.width, tiny.height), (1, 1));
}
#[test]
fn lower_case_uses_the_same_single_glyph_source() {
    assert_eq!(raster_text("loading", 640, 320, MAX_CANVAS_SIDE).rgba, raster_text("LOADING", 640, 320, MAX_CANVAS_SIDE).rgba);
}
