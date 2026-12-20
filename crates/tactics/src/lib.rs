//! Land tactics catalog and stateful deterministic rules, independent of World and save codecs.

pub mod border_war;
pub mod land_combat;
pub mod land_tactics_catalog;
pub mod land_tactics_runtime;
pub mod preferred;
mod save;
pub mod template_terrain;

mod pdx {
    pub use aoww_script::*;
}
