//! Pure diplomacy rules, independent of `World` and application code. Core keeps the
//! state, the save codec and the adapters (docs/country.md#opinion-arithmetic).

pub mod opinion;
pub mod peace;
pub mod requests;
pub mod subjects;
pub mod tension;
pub mod wargoals;
