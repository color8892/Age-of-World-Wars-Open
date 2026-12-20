//! Thin re-export wrappers keeping `crate::sim::*` paths intact while delegating to `aoww-sim-politics`.

mod factions_war;
pub use factions_war::*;
mod decisions_leaders;
pub use decisions_leaders::*;
mod leaders_projects;
pub use leaders_projects::*;
mod occupation_peace;
pub use occupation_peace::*;
mod diplomacy_civil;
pub use diplomacy_civil::*;
