//! Government-panel queries: occupation, subjects, diplomatic permissions and agency rows.
use aoww_types::CountryId;

use crate::query::presentation::country_appearance;
use crate::view::Snapshot;
use crate::view::government::*;
use aoww_commands::Command;
use aoww_types::NONE;
use aoww_world::World;
use std::collections::BTreeSet;

mod diplomacy;
mod intel;
mod politics;

pub use diplomacy::*;
pub use intel::*;
pub use politics::*;
