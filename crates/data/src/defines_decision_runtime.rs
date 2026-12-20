//! NGame decision interface timer in whole days. Engine rule (docs/scripting.md#script-numbers):
//! the define's number is truncated toward zero; a value outside the day range is unknown.
use aoww_types::cast;

pub(super) const INTERFACE_KEY: &str = "MISSION_REMOVE_FROM_INTERFACE_DEFAULT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecisionRuntimeRules {
    pub interface_days: Option<i32>,
}

impl Default for DecisionRuntimeRules {
    fn default() -> Self {
        // Synthetic fixtures pin the installed vanilla source value. This is
        // not a claim about an unproven native constructor/missing-key fallback.
        Self { interface_days: Some(13) }
    }
}

pub(super) fn from_sections(sections: &super::Sections) -> DecisionRuntimeRules {
    DecisionRuntimeRules {
        interface_days: sections.get("NGAME").and_then(|section| section.get(INTERFACE_KEY)).and_then(|raw| whole_days(raw)),
    }
}

fn whole_days(raw: &str) -> Option<i32> {
    let value = raw.trim().parse::<f64>().ok()?.trunc();
    // The range check comes before the cast, which would otherwise saturate.
    (value.is_finite() && value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX)).then(|| cast::f64_to_i32(value))
}

/// Validate this one numeric define's source shape. The shared legacy tokenizer
/// keeps quoted text and numeric text in the same string representation, so its
/// quote sidecar must participate. A compound Lua expression is not evaluated by
/// this loader and must not become its first numeric token.
pub(super) fn plain_scalar(tokens: &[String], quoted: &[usize], value: usize) -> bool {
    if quoted.binary_search(&value).is_ok() {
        return false;
    }
    match tokens.get(value + 1).map(String::as_str) {
        None | Some("," | ";" | "}") => true,
        Some(name) => {
            name.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
                && tokens.get(value + 2).is_some_and(|next| next == "=")
        }
    }
}

#[cfg(test)]
#[path = "defines_decision_runtime_unit_tests.rs"]
mod tests;
