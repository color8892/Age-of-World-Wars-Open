//! Scripted localisation placeholder replacement.
//!
//! Evaluates scripted placeholders in square brackets (e.g. `[ROOT.GetName]`,
//! `[FROM.GetNameDefCap]`, `[GER.GetNameDef]`) by dispatching to a scope-based
//! name lookup function.

/// Normalises scope names: `ROOT`, `FROM`, `THIS`, and `PREV` are matched
/// case-insensitively and converted to uppercase. All other scopes (such as
/// country tags like `GER`) are returned unchanged.
fn normalise_scope(scope: &str) -> &str {
    if scope.eq_ignore_ascii_case("ROOT") {
        "ROOT"
    } else if scope.eq_ignore_ascii_case("FROM") {
        "FROM"
    } else if scope.eq_ignore_ascii_case("THIS") {
        "THIS"
    } else if scope.eq_ignore_ascii_case("PREV") {
        "PREV"
    } else {
        scope
    }
}

/// Checks whether a function name matches one of the recognized localisation name functions.
fn is_known_name_function(func: &str) -> bool {
    const KNOWN_FUNCTIONS: [&str; 9] = [
        "getname",
        "getnamedef",
        "getnamedefcap",
        "getnamewithflag",
        "getadjective",
        "getadjectivecap",
        "getnonideologyname",
        "getnonideologynamedefcap",
        "getnonideologynamedef",
    ];

    KNOWN_FUNCTIONS.iter().any(|&known| func.eq_ignore_ascii_case(known))
}

/// Fills scripted localisation placeholders in `text` using `name_of` to resolve scopes.
///
/// Placeholders are enclosed in square brackets `[...]`. The content is split on the last
/// `.` into a scope and function name. If no `.` is present, the scope is empty.
///
/// Recognized name functions query `name_of(scope_normalised)` where `ROOT`, `FROM`,
/// `THIS`, and `PREV` are upper-cased and any other scope is passed as-is. If `name_of`
/// returns `Some(name)`, the placeholder is replaced with `name`. If `None`, the placeholder
/// is removed.
///
/// Placeholders with unknown functions are removed entirely. Unmatched `[` characters
/// without a closing `]` are preserved as literal text. Leading and trailing whitespace
/// of the final string is trimmed.
pub fn fill(text: &str, name_of: &dyn Fn(&str) -> Option<String>) -> String {
    let mut result = String::with_capacity(text.len());
    let mut remainder = text;

    while let Some((before, after_open)) = remainder.split_once('[') {
        result.push_str(before);

        match after_open.split_once(']') {
            Some((inside, after_close)) => {
                if let Some((before_next, _)) = inside.split_once('[') {
                    result.push('[');
                    result.push_str(before_next);
                    remainder = after_open.get(before_next.len()..).unwrap_or("");
                    continue;
                }

                let (scope, func) = inside.rsplit_once('.').unwrap_or(("", inside));

                if is_known_name_function(func) {
                    let scope_normalised = normalise_scope(scope);
                    if let Some(name) = name_of(scope_normalised) {
                        result.push_str(&name);
                    }
                }

                remainder = after_close;
            }
            None => {
                result.push('[');
                result.push_str(after_open);
                remainder = "";
                break;
            }
        }
    }
    result.push_str(remainder);

    result.trim().to_string()
}

#[cfg(test)]
#[path = "scripted_loc_unit_tests.rs"]
mod tests;
