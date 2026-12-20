//! Unit-leader sickness rules loaded from `common/on_actions`.
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct LeaderSicknessRules {
    pub daily_chance: f64,
    pub exposure_threshold: f64,
    pub sick_days: u32,
    pub immunity_days: u32,
    pub terrain: BTreeMap<String, f64>,
}
