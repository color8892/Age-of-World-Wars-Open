use super::*;

#[test]
fn priority_changes_preserve_blocked_models_and_clear_strict_at_empty() {
    let mut draft = ModelPolicyDraft {
        index: 1,
        expected: DivisionTemplate::default(),
        kind: 0,
        design: 0,
        order: vec![3, 8],
        blocked: vec![5],
        automatic: false,
        strict: true,
    };
    policy_move_priority(&mut draft, 3, true);
    policy_move_priority(&mut draft, 99, false);
    assert_eq!(draft.order, [3, 8]);
    policy_move_priority(&mut draft, 8, true);
    assert_eq!(draft.order, [8, 3]);
    policy_remove_priority(&mut draft, 8);
    assert!(draft.strict);
    policy_remove_priority(&mut draft, 3);
    policy_toggle_mode(&mut draft);
    policy_toggle_automatic(&mut draft);
    assert!(!draft.strict && !draft.automatic);
    assert_eq!(draft.blocked, [5]);
}
