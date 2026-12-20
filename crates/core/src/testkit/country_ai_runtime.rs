//! Private operations exercised by the standalone country_ai tests.
use super::World;

use crate::sim::{CountryId, KINDS};

pub use super::damaged_building_levels;

pub fn fill_advisor_vacancy(w: &mut World, owner: CountryId, budget: i32) {
    super::cabinet::fill_advisor_vacancy(w, owner, budget)
}

pub fn hand_over_capitulation_spoils(
    w: &mut World,
    c: u16,
    enemies: &[u16],
    taken: &[u32],
    winner: u16,
    keep: f64,
    escaped: &std::collections::BTreeSet<u32>,
    abandoned: [i64; KINDS],
) {
    super::capitulation::hand_over_capitulation_spoils(w, c, enemies, taken, winner, keep, escaped, abandoned)
}

pub fn surplus_decision(w: &World, owner: CountryId, budget: i32) -> Option<u16> {
    super::cabinet::surplus_decision(w, owner, budget)
}
