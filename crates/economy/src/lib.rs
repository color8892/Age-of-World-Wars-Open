//! Economy rules and state, independent of `World` and application code. The
//! resource-market matching and the trade state (imports, daily resource books,
//! route cache) live here so they can be tested on their own; Core keeps the
//! adapters that read other domains (docs/economy-supply.md#resource-market).

pub mod equipment_designs;
pub mod equipment_market;
pub mod equipment_rewards;
pub mod lend_lease;
pub mod market;
pub mod mio;
pub mod naval_designs;
pub mod production;
pub mod trade;
