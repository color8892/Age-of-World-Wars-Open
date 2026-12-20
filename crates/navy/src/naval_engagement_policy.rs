//! Saved player engagement policies and AI default aggression lookup.

use crate::save::serde_saveable;

/// Saved task-force engagement level (`0..=4`) selected for a fleet.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FleetEngagementPolicy {
    pub fleet: u32,
    pub owner: u16,
    pub level: u8,
}
serde_saveable!(FleetEngagementPolicy);

/// Normalize an AI mission aggression index from defines (`1..=4`, fallback 1/2).
pub fn normalize_ai_aggression_level(raw: i32, weaker: bool) -> usize {
    // Until strategic AI assigns strike forces, its patrol remains a
    // built-in low/medium mission rather than disabling every AI naval war.
    if raw <= 0 { if weaker { 1 } else { 2 } } else { usize::try_from(raw).map_or(4, |raw| raw.min(4)) }
}
