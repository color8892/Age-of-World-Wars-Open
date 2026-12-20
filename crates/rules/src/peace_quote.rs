//! Ordered peace quote modifiers with caller-owned identity and trigger resolution.

/// One borrowed modifier in the exact order supplied by the caller.
///
/// The caller resolves faction references and marks their selection before calling
/// the reducer. `enable` is opaque: only an applicable non-faction row passes it
/// to the trigger callback. Selected faction modifiers bypass their enable gate.
pub struct ModifierView<'a, E> {
    pub id: &'a str,
    pub actions: &'a [String],
    pub faction: bool,
    pub selected: bool,
    pub multiplier: f64,
    pub enable: E,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteFailure {
    UnknownEnable,
    InvalidMultiplier,
    InvalidProduct,
}

impl QuoteFailure {
    pub fn message(self) -> &'static str {
        match self {
            Self::UnknownEnable => "enable trigger is Unknown",
            Self::InvalidMultiplier => "invalid multiplier",
            Self::InvalidProduct => "multiplier product overflow or underflow",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuoteError<'a> {
    pub id: &'a str,
    pub reason: QuoteFailure,
}

/// Apply matching modifiers sequentially, without sorting or regrouping factors.
///
/// Tokens match exactly. Unknown enable answers stop the quote before validating
/// that row's multiplier. A false enable answer skips the multiplier entirely.
/// The base is returned unchanged when no row applies, including nonfinite or
/// nonpositive bases; product validation follows each accepted multiplication.
/// Faction reference validation, diagnostics, contest costs and final rounding
/// remain the caller's responsibility.
pub fn modified_cost<'a, E>(
    base: f64,
    token: &str,
    modifiers: impl IntoIterator<Item = ModifierView<'a, E>>,
    mut enabled: impl FnMut(E) -> Option<bool>,
) -> Result<f64, QuoteError<'a>> {
    let mut cost = base;
    for modifier in modifiers {
        if !modifier.actions.iter().any(|action| action == token) || modifier.faction && !modifier.selected {
            continue;
        }
        let answer = if modifier.faction { Some(true) } else { enabled(modifier.enable) };
        match answer {
            Some(false) => continue,
            Some(true) => {}
            None => return Err(QuoteError { id: modifier.id, reason: QuoteFailure::UnknownEnable }),
        }
        if !modifier.multiplier.is_finite() || modifier.multiplier <= 0.0 {
            return Err(QuoteError { id: modifier.id, reason: QuoteFailure::InvalidMultiplier });
        }
        cost *= modifier.multiplier;
        if !cost.is_finite() || cost <= 0.0 {
            return Err(QuoteError { id: modifier.id, reason: QuoteFailure::InvalidProduct });
        }
    }
    Ok(cost)
}

#[cfg(test)]
#[path = "peace_quote_tests.rs"]
mod tests;
