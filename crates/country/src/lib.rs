//! Per-country script progress records: national focus, decisions,
//! missions, research and technology-sharing memberships, with their save encoding. Core runs the
//! scripts, triggers and data lookups that change them and reexports the types
//! at `aoww_core::sim`.

pub mod ai;
pub mod decisions;
pub mod doctrines;
pub mod experience;
pub mod focus;
pub mod missions;
mod owner_methods;
pub mod politics;
pub mod pools;
pub mod research;
pub mod special_projects;
pub mod tech_sharing;
