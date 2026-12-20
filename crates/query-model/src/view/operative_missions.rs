//! Persistent operative mission choices and effects for GUI and JSON clients.
use crate::view::presentation::CountryAppearance;

#[derive(Clone, Debug, Default)]
pub struct OperativeMissionDraft {
    pub slot: u8,
    pub mission: u8,
    pub target: Option<u16>,
    pub state: Option<u16>,
}
#[derive(Clone, Debug)]
pub struct OperativeMissionChoice {
    pub mission: u8,
    pub key: String,
    pub blocker: Option<String>,
}
#[derive(Clone, Debug)]
pub struct OperativeMissionAnchor {
    pub state: u16,
    pub name: String,
    pub strength: f64,
}
#[derive(Clone, Debug)]
pub struct AssignedOperativeMission {
    pub slot: u8,
    pub identity: Option<u64>,
    pub key: String,
    pub target: u16,
    pub state: Option<u16>,
    pub active: bool,
}
#[derive(Clone, Debug)]
pub struct OperativeMissionPreview {
    pub operative_name: String,
    pub owner: CountryAppearance,
    pub target: Option<CountryAppearance>,
    pub assigned: Option<AssignedOperativeMission>,
    pub key: String,
    pub daily_first: f64,
    pub daily_second: f64,
    pub detection_chance: f64,
    pub target_defense: f64,
    pub trade_influence: f64,
    pub diplomatic_acceptance: f64,
    pub diplomatic_tension_reduction: f64,
    pub network_coverage: f64,
    pub blocker: Option<String>,
    pub can_recall: bool,
}
