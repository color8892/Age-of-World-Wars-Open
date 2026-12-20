use super::*;
#[test]
fn mio_assignment_action_descriptions_cover_attach_and_remove_in_both_languages() {
    for language in ["english", "simp_chinese"] {
        let loc = Loc { language: language.into(), entries: Default::default() };
        let assign = serde_json::json!({"kind":"mio_assign","line_id":7,"organization":"native_mio"});
        let remove = serde_json::json!({"kind":"mio_assign","line_id":7,"organization":null});
        let text = crate::player::describe_action(&assign, &loc);
        assert!(!text.trim().is_empty());
        assert!(text.contains("native_mio"));
        let cleared = crate::player::describe_action(&remove, &loc);
        assert!(!cleared.trim().is_empty());
        assert!(cleared.contains('7'));
        assert!(!cleared.contains("null"));
        assert_ne!(text, cleared);
    }
}
