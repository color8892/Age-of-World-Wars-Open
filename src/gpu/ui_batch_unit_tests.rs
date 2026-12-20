use super::*;

#[test]
fn quad_layout_matches_vertex_attributes() {
    // 2 × vec4 f32, 3 × unorm8x4, 1 × vec4 f32.
    assert_eq!(std::mem::size_of::<UiQuad>(), 16 + 16 + 4 + 4 + 4 + 16);
    let q = UiQuad::fill([1.0, 2.0, 3.0, 4.0], [9; 4]).radius(5.0).border(2.0, [7; 4]).atlas([0.5; 4], QuadMode::Mask);
    assert_eq!(q.params, [5.0, 2.0, 1.0, 0.0]);
    assert_eq!((q.top, q.bottom, q.border), ([9; 4], [9; 4], [7; 4]));
    assert_eq!([QuadMode::Fill as u32, QuadMode::Mask as u32, QuadMode::Image as u32], [0, 1, 2], "shader mode ids");
}
