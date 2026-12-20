//! Script and save-state helpers shared by unit tests across core and app.

use crate::pdx::Script;

/// Parse `text` into a script, ignoring parser warnings. Tests that exercise
/// malformed input use this; tests of well-formed scripts use `strict_script`.
pub fn script(text: &str) -> Script {
    Script::from_block(&crate::pdx::parse(text).0, &Default::default())
}

/// Parse `text` into a script and fail the test on any parser warning.
pub fn strict_script(text: &str) -> Script {
    let (block, warnings) = crate::pdx::parse(text);
    assert!(warnings.is_empty(), "test script has parser warnings: {warnings:?}");
    Script::from_block(&block, &Default::default())
}

/// Evaluate `$body` and assert that the save bytes of `$world` are identical
/// before and after, i.e. the expression was a pure read or a refused write.
/// The expression's value is returned.
#[macro_export]
macro_rules! assert_world_unchanged {
    ($world:expr, $body:expr $(,)?) => {{
        let before = $crate::testkit::world_bytes(&$world);
        let result = $body;
        assert!($crate::testkit::world_bytes(&$world) == before, "world state changed: {}", stringify!($body));
        result
    }};
}
