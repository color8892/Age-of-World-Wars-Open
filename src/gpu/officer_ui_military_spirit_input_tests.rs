use super::*;
#[test]
fn selector_routes_slot_pages_and_exact_idea_id() {
    assert!(matches!(click("military_spirit_slot_5"), Some(Action::SpiritSlot(5))));
    assert!(matches!(click("military_spirit_next"), Some(Action::SpiritPage(true))));
    assert!(matches!(click("military_spirit_prev"), Some(Action::SpiritPage(false))));
    assert!(matches!(click("military_spirit_pick_night_fighting_spirit"),Some(Action::SpiritChoose(id)) if id=="night_fighting_spirit"));
}
