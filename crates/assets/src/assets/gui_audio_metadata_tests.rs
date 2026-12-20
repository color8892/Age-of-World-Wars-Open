use super::*;
#[test]
fn authored_click_and_hover_sound_ids_are_preserved() {
    let (root, warnings) = pdx::parse("buttontype={name=button clicksound=click_default oversound=ui_menu_over}");
    assert!(warnings.is_empty());
    let element = parse_element("buttontype", root.get_block("buttontype").unwrap());
    assert_eq!(element.click_sound.as_deref(), Some("click_default"));
    assert_eq!(element.hover_sound.as_deref(), Some("ui_menu_over"));
}
