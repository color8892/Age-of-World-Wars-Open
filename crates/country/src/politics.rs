//! Country politics: ideology, power, stability, war support, ideas and
//! exile legitimacy. Core runs the politics scripts and the daily changes.

use aoww_save::{Bin, Saveable};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Ideology {
    Democratic,
    Fascism,
    Communism,
    #[default]
    Neutrality,
}

impl Ideology {
    pub fn parse(party: Option<&str>) -> Ideology {
        match party {
            Some("democratic") => Ideology::Democratic,
            Some("fascism") => Ideology::Fascism,
            Some("communism") => Ideology::Communism,
            _ => Ideology::Neutrality,
        }
    }

    /// Willingness to start wars, per mille. Democracies never start them here.
    pub fn aggression(self) -> i64 {
        match self {
            Ideology::Fascism => 1000,
            Ideology::Communism => 600,
            Ideology::Neutrality => 250,
            Ideology::Democratic => 0,
        }
    }

    /// World tension (per mille) needed before this ideology starts a war.
    pub fn tension_needed(self) -> i32 {
        match self {
            Ideology::Fascism => 100,
            Ideology::Communism => 250,
            Ideology::Neutrality => 500,
            Ideology::Democratic => i32::MAX,
        }
    }
}

impl Saveable for Ideology {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PoliticsState {
    /// Political power (hundredths), stability and war support (thousandths), command power (hundredths).
    pub political_power: Vec<i32>,
    pub stability: Vec<i32>,
    pub war_support: Vec<i32>,
    /// Ruling ideology (changes with `set_politics`), country flags,
    /// national spirits (names), and war goals (target countries).
    pub ideology: Vec<Ideology>,
    /// Party popularity 0..1 (`game_data::PARTIES` order).
    pub popularity: Vec<[f64; 4]>,
    pub ideas: Vec<Vec<String>>,
    /// Optional presentation identity per country; never changes its actual tag or ID.
    pub cosmetic_tags: Vec<Option<String>>,
    /// Per country: a government in exile's legitimacy, hundredths of a point (v122).
    pub legitimacy: Vec<i32>,
    /// Ideas that run out: (country, idea, the day they leave), in the order they were given.
    pub timed_ideas: Vec<(u16, String, u32)>,
}

#[cfg(test)]
#[path = "politics_unit_tests.rs"]
mod tests;
