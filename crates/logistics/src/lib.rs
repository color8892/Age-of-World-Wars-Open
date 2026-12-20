//! Logistics state independent of `World`. Core owns the aggregate stocks,
//! production and supply, and decides when equipment moves.

pub mod equipment_types;
pub mod fairness;
pub mod fuel;
pub mod lend_lease;
pub mod lots;
pub mod rail_solver;
pub mod shipments;
pub mod supply;
pub mod trucks;
