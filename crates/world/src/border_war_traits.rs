//! Land commander trait modifiers consumed by border wars and naval landings.
//! The source is `common/unit_leader`, distinct from country leader and operative traits.
use crate::leader_sickness::LeaderSicknessRules;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default)]
pub struct BorderWarTerrainTrait {
    pub attack: f64,
    pub defense: f64,
}

#[derive(Clone, Debug, Default)]
pub struct BorderWarTraitDef {
    pub enabled_abilities: BTreeSet<String>,
    /// Personal status/cost modifiers do not get shared with divisions.
    pub personal_modifiers: BTreeMap<String, f64>,
    pub modifiers: BTreeMap<String, f64>,
    /// Regular traits shared at FIELD_MARSHAL_ARMY_BONUS_RATIO.
    pub shared_modifiers: BTreeMap<String, f64>,
    /// Effects explicitly scoped to a field marshal's command.
    pub marshal_modifiers: BTreeMap<String, f64>,
    pub terrain: BTreeMap<String, BorderWarTerrainTrait>,
    /// Unconsumed modifiers stay visible instead of acquiring guessed effects.
    pub unsupported: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BorderWarTraitCatalog {
    pub sickness: Option<LeaderSicknessRules>,
    pub traits: BTreeMap<String, BorderWarTraitDef>,
    pub abilities: BTreeMap<String, aoww_data::army_ability_data::ArmyAbilityDef>,
}
