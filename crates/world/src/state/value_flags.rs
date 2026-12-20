use aoww_save::{Bin, Saveable};

/// Flag owners: a country (index into the tags) or a state (index into `Static::states`).
pub const COUNTRY: u8 = 0;

pub const STATE: u8 = 1;

/// What a flag remembers beside its name: the day it was set, the day it lapses and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct FlagInfo {
    pub set_day: u32,
    pub expires: Option<u32>,
    pub value: f64,
}

/// A flag's info as written in a save (`kind` is `COUNTRY` or `STATE`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FlagRecord {
    pub kind: u8,
    pub index: u32,
    pub name: String,
    pub set_day: u32,
    pub expires: u32,
    pub value: f64,
}

/// A resistance target added by `add_resistance_target`: `amount` in hundredths of a point, only
/// where the original owner is `occupied` and the controller `occupier` (`NONE` = any), until
/// `expires` (`u32::MAX` = for good). `id` lets `remove_resistance_target` find it again.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ResistanceMod {
    pub id: i32,
    pub state: u32,
    pub amount: i32,
    pub occupied: u16,
    pub occupier: u16,
    pub expires: u32,
}

/// `force_enable_resistance` / `force_disable_resistance` on a state: where the occupier and the
/// resisting country match (`NONE` = any), resistance runs (or not) whatever the cores say. The
/// native enable list is checked before the disable list, independently of insertion order.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ResistanceRule {
    pub state: u32,
    pub enable: bool,
    pub occupier: u16,
    pub occupied: u16,
}

crate::serde_saveable!(ResistanceRule, FlagRecord, ResistanceMod);
