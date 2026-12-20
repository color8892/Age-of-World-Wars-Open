//! Immutable draft and previews published to the naval designer front end.
use aoww_navy::naval_ship_catalog::ShipStats;
use std::collections::BTreeMap;

#[derive(Clone, Default, Debug)]
pub struct NavalDraft {
    pub hull: String,
    /// Owned immutable runtime name on this hull, including executed history.
    pub source: Option<String>,
    /// Stable organization token, resolved to its current country instance at submission.
    pub mio: Option<String>,
    pub name: String,
    /// Changes relative to the source; `empty` explicitly removes a module.
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
}

pub struct NavalHullChoice {
    pub hull: String,
    pub unlocked: bool,
}
pub struct NavalBaseChoice {
    pub hull: String,
    pub name: String,
}
pub struct NavalSlotChoice {
    pub slot: String,
    pub required: bool,
    pub module: Option<String>,
}
pub struct NavalModuleChoice {
    pub module: String,
    pub unlocked: bool,
    pub compatible: bool,
}
pub struct NavalMioChoice {
    pub token: String,
    pub name: String,
}
pub struct NavalUpgradeChoice {
    pub token: String,
    pub level: u32,
    pub maximum: u32,
    pub can_raise: bool,
}

pub struct NavalPreview {
    pub stats: Option<ShipStats>,
    pub resources: BTreeMap<String, f64>,
    pub xp_cost: Option<i32>,
    pub navy_experience: i32,
    /// Backend refusal translated to an engine localization key.
    pub blocker: Option<String>,
}
