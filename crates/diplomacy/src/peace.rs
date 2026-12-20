//! Pure peace-conference turn score distribution helpers.

/// Distributes one turn's peace-conference score across participants,
/// applying the minor-boost floor without exceeding each participant's allocation.
pub fn grant_peace_turn_shares(allocations: &[f64], granted: &mut [f64], fraction: f64, minor_boost_fraction: f64) {
    let total = allocations.iter().sum::<f64>() * fraction;
    for (alloc, g) in allocations.iter().zip(granted.iter_mut()) {
        *g = (*g + (alloc * fraction).max(total * minor_boost_fraction)).min(*alloc);
    }
}

#[cfg(test)]
#[path = "peace_unit_tests.rs"]
mod tests;
