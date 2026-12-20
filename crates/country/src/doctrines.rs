//! Doctrines per country: chosen grand doctrines, track progress, completed
//! sub-doctrines, and the mastery reserves and timed sources that feed them.
//! Core runs the costs, unlocks and payments, which read data and modifiers.

use aoww_save::{Bin, Saveable};

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DoctrineProgress {
    pub grand: String,
    pub track: String,
    pub sub: String,
    /// Unspent mastery, in thousandths.
    pub mastery: u32,
    pub unlocked: u16,
    pub milestone: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MasteryBank {
    pub owner: u16,
    pub grand: String,
    pub track: String,
    /// Reserved mastery in thousandths.
    pub milli: u32,
    /// Fractional thousandths, in millionths; splitting sources cannot lose
    /// the original .25 bank rate at every payment boundary.
    pub remainder_micro: u32,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MasteryTimedEffect {
    pub owner: u16,
    pub start_day: u32,
    pub end_day: u32,
    pub last_day: Option<u32>,
    pub name: String,
    pub folder: Option<String>,
    pub grand: Option<String>,
    pub sub: Option<String>,
    pub track: Option<String>,
    pub index: Option<u32>,
    pub daily_milli: u32,
    pub bonus: f64,
}

impl Saveable for DoctrineProgress {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for MasteryBank {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for MasteryTimedEffect {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DoctrineState {
    pub doctrine_mastery_banks: Vec<MasteryBank>,
    pub mastery_effects: Vec<MasteryTimedEffect>,
    /// Grand doctrines (land, sea, air) per country.
    pub grand_doctrines: Vec<Vec<String>>,
    pub doctrine_progress: Vec<Vec<DoctrineProgress>>,
    pub completed_subdoctrines: Vec<Vec<String>>,
}

#[cfg(test)]
#[path = "doctrines_unit_tests.rs"]
mod tests;
