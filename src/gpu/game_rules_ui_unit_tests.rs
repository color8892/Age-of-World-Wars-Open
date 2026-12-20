use super::*;
#[test]
fn player_ui_native_rules_reach_later_options_and_reject_unknown_index() {
    let rows = vec![("allow_wargoals".into(), "DEFAULT".into(), (0..20).map(|i| format!("option_{i}")).collect())];
    let mut state = RulesUi::default();
    click(&mut state, &rows, "rules_select_0");
    click(&mut state, &rows, "rules_options_next");
    assert_eq!(state.option_page, 1);
    assert!(
        matches!(click(&mut state,&rows,"rules_option_13"),Some(Action::GameRuleSet{rule,option}) if rule=="allow_wargoals"&&option=="option_13")
    );
    assert!(click(&mut state, &rows, "rules_option_99").is_none());
}
