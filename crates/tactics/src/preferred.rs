//! Preferred-tactic rules and deterministic battle-side commander selection helpers.

use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Weight factor applied when drawing a country's preferred tactic.
pub const PREFERRED_TACTIC_WEIGHT: f64 = 1.25;
/// Command power cost (in hundredths) to set a preferred tactic.
pub const PREFERRED_TACTIC_COST: i32 = 2_000;
/// Tactics that cannot be selected as preferred.
pub const UNPREFERABLE_TACTICS: [&str; 3] = ["tactic_assault", "tactic_counterattack", "tactic_tw_evade"];

/// Pick the dominant country by summed strength on one combat side, breaking ties by lowest country id.
pub fn dominant_side_country(entries: impl IntoIterator<Item = (u16, i64)>) -> Option<u16> {
    let mut sizes = BTreeMap::<u16, i64>::new();
    for (country, strength) in entries {
        *sizes.entry(country).or_default() += strength;
    }
    sizes.into_iter().max_by_key(|&(c, n)| (n, Reverse(c))).map(|(c, _)| c)
}

#[cfg(test)]
#[path = "preferred_unit_tests.rs"]
mod tests;
