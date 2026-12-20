use super::*;
#[test]
fn air_wing_title_uses_explicit_utf8_name_and_keeps_unnamed_fallback() {
    assert_eq!(air_wing_title(7, Some("第1飛行隊"), 40, ""), "第1飛行隊 · 40架");
    assert_eq!(air_wing_title(7, None, 40, ""), "機隊 8 · 40架");
}
