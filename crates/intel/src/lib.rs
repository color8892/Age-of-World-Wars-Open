//! Intelligence rules and state, independent of `World`. Core supplies the
//! inputs that read other domains (who is alive, country modifiers, combat
//! counts, captives, radar coverage) and keeps the save order.

pub mod data;
pub mod effects;
pub mod events;
pub mod lifecycle;
pub mod missions;
pub mod networks;
pub mod operation_costs;
pub mod preparation;
pub mod sources;
pub mod visibility;
pub mod visibility_rules;
