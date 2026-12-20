//! Persistent operative missions: the mission kinds, mission posts, bilateral
//! influence records and their save encoding, the stacking and fixed-point
//! helpers, and the load check. Core runs the daily mission tick and supplies
//! agency, operative and rule inputs.

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

/// Influence amounts are stored in millionths.
pub const MICRO: f64 = 1_000_000.0;

/// The four persistent operative missions; `code` is the saved and command id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperativeMissionKind {
    CounterIntelligence,
    ControlTrade,
    DiplomaticPressure,
    BoostIdeology,
}
impl OperativeMissionKind {
    pub const ALL: [Self; 4] = [Self::CounterIntelligence, Self::ControlTrade, Self::DiplomaticPressure, Self::BoostIdeology];
    pub fn code(self) -> u8 {
        match self {
            Self::CounterIntelligence => 0,
            Self::ControlTrade => 1,
            Self::DiplomaticPressure => 2,
            Self::BoostIdeology => 3,
        }
    }
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(code as usize).copied()
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::CounterIntelligence => "counter_intelligence",
            Self::ControlTrade => "control_trade",
            Self::DiplomaticPressure => "diplomatic_pressure",
            Self::BoostIdeology => "boost_ideology",
        }
    }
    pub fn detection_index(self) -> usize {
        match self {
            Self::CounterIntelligence => 3,
            Self::ControlTrade => 6,
            Self::DiplomaticPressure => 7,
            Self::BoostIdeology => 5,
        }
    }
    pub fn modifier(self) -> &'static str {
        match self {
            Self::CounterIntelligence => "intelligence_agency_defense",
            Self::ControlTrade => "control_trade_mission_factor",
            Self::DiplomaticPressure => "diplomatic_pressure_mission_factor",
            Self::BoostIdeology => "boost_ideology_mission_factor",
        }
    }
    pub fn xp_rule(self) -> &'static str {
        match self {
            Self::CounterIntelligence => "COUNTER_INTELLIGENCE_DAILY_XP_GAIN",
            Self::ControlTrade => "CONTROL_TRADE_DAILY_XP_GAIN",
            Self::DiplomaticPressure => "DIPLOMATIC_PRESSURE_DAILY_XP_GAIN",
            Self::BoostIdeology => "BOOST_IDEOLOGY_DAILY_XP_GAIN",
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeMissionPost {
    pub owner: u16,
    pub slot: u8,
    pub identity: Option<u64>,
    pub kind: u8,
    pub target: u16,
    pub state: Option<u16>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BilateralMissionInfluence {
    pub owner: u16,
    pub target: u16,
    pub trade_micro: u32,
    pub pressure_micro: u32,
    pub tension_micro: u32,
    /// Captures the faction represented when pressure accumulated. Leaving a
    /// faction cannot carry that faction's recruitment influence to a new one.
    pub pressure_group: u16,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeMissionState {
    pub missions: Vec<OperativeMissionPost>,
    pub influence: Vec<BilateralMissionInfluence>,
    /// One daily clock covers drift, decay, XP and all network discovery rolls.
    pub last_day: Option<u32>,
}
/// Stores a non-negative amount in millionths, saturating at `u32::MAX`.
pub fn micro(value: f64) -> u32 {
    aoww_types::cast::f64_to_u32((value.max(0.0) * MICRO).round().min(u32::MAX as f64))
}
/// Sums values largest first, each scaled by `factor` to the power of its rank.
pub fn stacked(mut values: Vec<f64>, factor: f64) -> f64 {
    values.sort_by(|a, b| b.total_cmp(a));
    values.into_iter().enumerate().map(|(rank, value)| value * factor.powi(aoww_types::cast::to_i32(rank))).sum()
}

impl Saveable for OperativeMissionPost {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for BilateralMissionInfluence {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for OperativeMissionState {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Influence caps from the mission rules, in the stored millionths.
#[derive(Clone, Copy, Debug)]
pub struct InfluenceCaps {
    pub trade: u32,
    pub pressure: u32,
    pub tension: u32,
}

impl OperativeMissionState {
    /// Checks the loaded posts and influence rows. `post_agency_valid` is the
    /// world check that the post's operative still exists in a created agency
    /// and is not committed to an operation.
    pub fn is_valid(
        &self,
        countries: usize,
        states: usize,
        day: u32,
        caps: InfluenceCaps,
        mut post_agency_valid: impl FnMut(&OperativeMissionPost) -> bool,
    ) -> bool {
        self.last_day.is_none_or(|d| d <= day)
            && self.missions.pairs().all(|p| (p[0].owner, p[0].slot) < (p[1].owner, p[1].slot))
            && self.missions.iter().all(|p| {
                (p.owner as usize) < countries
                    && (p.target as usize) < countries
                    && OperativeMissionKind::from_code(p.kind).is_some()
                    && (if p.kind == 0 { p.state.is_none() } else { p.owner != p.target && p.state.is_some_and(|s| (s as usize) < states) })
                    && post_agency_valid(p)
            })
            && self.influence.pairs().all(|p| (p[0].owner, p[0].target) < (p[1].owner, p[1].target))
            && self.influence.iter().all(|p| {
                (p.owner as usize) < countries
                    && (p.target as usize) < countries
                    && (p.pressure_group as usize) < countries
                    && p.owner != p.target
                    && (p.trade_micro > 0 || p.pressure_micro > 0 || p.tension_micro > 0)
                    && p.trade_micro <= caps.trade
                    && p.pressure_micro <= caps.pressure
                    && p.tension_micro <= caps.tension
            })
    }
}

#[cfg(test)]
#[path = "missions_unit_tests.rs"]
mod tests;
