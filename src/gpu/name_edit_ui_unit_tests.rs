use super::*;

#[test]
fn army_name_dialog_preserves_unicode_and_keeps_draft_on_refusal() {
    let mut state = NameEditUi::new(Target::Army(7), String::new());
    state.type_text("第一軍團🙂\n");
    assert_eq!(state.text, "第一軍團🙂");
    state.backspace();
    assert_eq!(state.text, "第一軍團");
    assert!(matches!(state.action().unwrap(), Action::ArmyRename { army_id: 7, name } if name == "第一軍團"));
    state.error = Some("army no longer exists".into());
    let text = state.text.clone();
    state.pending = true;
    state.type_text("x");
    state.backspace();
    state.clear();
    assert_eq!(state.text, text);
    assert!(state.action().is_err());
    state.pending = false;
    assert_eq!(state.text, text);
    state.clear();
    state.type_text(&"軍".repeat(129));
    assert_eq!(state.text.chars().count(), 128);
    state.clear();
    assert!(state.action().is_err());
    state.target = Target::Group(11);
    state.type_text("  北方集團軍  ");
    assert!(matches!(state.action().unwrap(), Action::ArmyGroupRename { group_id: 11, name } if name == "北方集團軍"));
}
