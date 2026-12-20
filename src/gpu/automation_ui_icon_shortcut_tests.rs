use super::*;
#[test]
fn icon_native_shortcuts_are_exact_whitelisted_keycodes() {
    for (name, code) in [
        ("N", KeyCode::KeyN),
        ("F1", KeyCode::F1),
        ("F2", KeyCode::F2),
        ("F3", KeyCode::F3),
        ("F4", KeyCode::F4),
        ("F5", KeyCode::F5),
        ("F6", KeyCode::F6),
        ("F7", KeyCode::F7),
        ("F8", KeyCode::F8),
        ("F9", KeyCode::F9),
        ("F10", KeyCode::F10),
    ] {
        assert_eq!(key(name).unwrap(), code);
    }
    for name in ["F11", "F0", "f1", "n", "N "] {
        assert!(key(name).is_err());
    }
}
