#[test]
fn graphics_cpu_uniforms_match_wgsl_vec4_tail() {
    assert_eq!(std::mem::size_of::<super::Globals>(), 176);
    assert_eq!(std::mem::size_of::<super::ObjectGlobals>(), 112);
    assert_eq!(std::mem::size_of::<super::Globals>() % 16, 0);
    assert_eq!(std::mem::size_of::<super::ObjectGlobals>() % 16, 0);
}
