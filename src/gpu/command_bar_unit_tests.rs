use super::*;

#[test]
fn button_names_map_back_to_their_commands() {
    for (cmd, _, id) in BUTTONS {
        assert_eq!(click(&format!("cmdbar_{id}")), Some(cmd));
    }
    assert_eq!(click("cmdbar_window"), None);
    assert_eq!(click("close_button"), None);
}
