//! Pure special-project state types and scaling constants, independent of `World`.

use aoww_save::{Bin, Saveable};

/// Breakthrough progress is kept in ten-thousandths of a point (the defines' 1/100 %).
pub const POINT: i64 = 10_000;
/// Prototype progress is kept in thousandths of a percent.
pub const PERCENT: i64 = 1_000;
/// Experience and iteration days are kept in thousandths.
pub const MILLI: f64 = 1_000.0;

/// A character in the scientist role.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Scientist {
    /// The character's id; `character` is its index, rebuilt from the id on load.
    pub id: String,
    #[serde(skip)]
    pub character: u32,
    /// Per specialization: skill level and experience toward the next level (thousandths).
    pub levels: Vec<u8>,
    pub xp: Vec<i64>,
    /// Indices into `SpecialProjectData::traits`.
    pub traits: Vec<u16>,
    pub injured_until: u32,
    /// The role was removed (`remove_scientist_role`).
    pub removed: bool,
    /// A scientist made in play (`generate_scientist_character`, recruiting): its name.
    pub generated: Option<String>,
}

/// A facility building and what it is doing: basic research with a scientist, or a project.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Facility {
    pub province: u32,
    pub specialization: u8,
    /// The country running it (its controller when last seen).
    pub country: u16,
    /// Index into `World::sp_scientists`.
    pub scientist: Option<u32>,
    pub project: Option<u16>,
    /// Days of the current prototype iteration done (thousandths).
    pub days: i64,
    /// Damaged part of its one building level, in thousandths.
    pub damage: u16,
    pub repair_speed_modifier: i32,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProjectFlag {
    pub name: String,
    pub value: i64,
    pub day: u32,
}

macro_rules! impl_serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl Saveable for $t {
            fn state(&mut self, b: &mut Bin) {
                b.serde_inline(self)
            }
        })+
    };
}

impl_serde_saveable!(Scientist, Facility, ProjectFlag);

#[cfg(test)]
#[path = "special_projects_unit_tests.rs"]
mod tests;
