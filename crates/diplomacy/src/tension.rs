//! World tension and the history behind it (the tension window). Core adds
//! and decays tension from wars, justifications and scripts.

use aoww_save::{Bin, Saveable};

/// Why world tension moved: one row of the world-tension window's list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TensionCause {
    /// A war goal was justified (`a` against `b`).
    Justify,
    /// A war was declared.
    DeclareWar,
    /// A guarantor joined a war.
    Guarantee,
    /// A country capitulated.
    Capitulation,
    /// A script's `add_threat` / `add_named_threat`.
    Script,
    /// Anything else that moved it.
    #[default]
    Other,
}

impl TensionCause {
    /// Whether the window shows a target country after the reason.
    pub fn takes_target(self) -> bool {
        matches!(self, TensionCause::Justify | TensionCause::DeclareWar | TensionCause::Guarantee)
    }
}

/// One entry of the world-tension history: what happened, when, and how much it
/// moved the tension (same units as `World::tension`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TensionEntry {
    pub day: u32,
    pub delta: i32,
    pub cause: TensionCause,
    /// The country that acted, and the one it acted against (`NONE` if none).
    pub a: u16,
    pub b: u16,
    /// The name a script gave the change (`add_named_threat = { name = ... }`),
    /// used as the window's reason instead of the cause's own text.
    pub label: String,
}

impl Saveable for TensionCause {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for TensionEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldTensionState {
    /// World tension, 0..=1000.
    pub tension: i32,
    /// The recent history behind `tension`, newest last (the tension window).
    pub tension_log: Vec<TensionEntry>,
}

#[cfg(test)]
#[path = "tension_unit_tests.rs"]
mod tests;
