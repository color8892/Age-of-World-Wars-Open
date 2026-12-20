//! Technology research per country: what is researched, the slots and their
//! progress, unspent research bonuses, and the stat aggregates rebuilt from
//! the researched technologies after a load.

use crate::doctrines::DoctrineState;
use aoww_save::{Bin, Saveable};

/// A focus or event research bonus, consumed when matching research starts.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ResearchBonus {
    pub bonus: f64,
    pub uses: u32,
    pub technologies: Vec<String>,
    pub categories: Vec<String>,
}

impl Saveable for ResearchBonus {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResearchState {
    /// Doctrine mastery, grand doctrines and subdoctrine progress, grouped out of the world.
    pub doctrines: DoctrineState,
    /// Per country: which technologies have been researched (indexed by the technology data).
    pub researched: Vec<Vec<bool>>,
    /// Number of concurrent research slots per country.
    pub research_slots: Vec<u8>,
    /// Per country: (tech_index, days_progress, total_days) per slot.
    pub current_research: Vec<Vec<Option<(u16, u32, u32)>>>,
    /// Unspent focus/event research bonuses, consumed when matching research starts.
    pub research_bonuses: Vec<Vec<ResearchBonus>>,
    /// Whether player manually chooses tech for this country (false = AI picks).
    pub tech_manual: Vec<bool>,
    /// Aggregated country stat bonuses from completed technologies.
    pub tech_research_speed: Vec<f32>,
    pub tech_factory_output: Vec<f32>,
    pub tech_civ_speed: Vec<f32>,
    pub tech_soft_attack: Vec<f32>,
    pub tech_hard_attack: Vec<f32>,
    pub tech_defense: Vec<f32>,
}

impl ResearchState {
    /// Save format section. The technology aggregates are derived from
    /// `researched` and rebuilt after reading, so they are not saved.
    pub fn state(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.researched, countries);
        b.vec_len(&mut self.research_slots, countries);
        b.vec_len(&mut self.current_research, countries);
        b.vec_len(&mut self.research_bonuses, countries);
        b.vec_len(&mut self.tech_manual, countries);
    }
}

#[cfg(test)]
#[path = "research_unit_tests.rs"]
mod tests;
