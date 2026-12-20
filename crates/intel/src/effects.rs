//! Operation effect receipts: capture-cipher completions, direct intel
//! rewards and coordinated covert air strikes, with their save encoding,
//! keys and load check. Core grants the rewards and flies the strikes.

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DirectIntelReward {
    pub owner: u16,
    pub target: u16,
    pub operation: u16,
    pub completion: u32,
    pub granted_day: u32,
    pub expires_day: u32,
    pub levels: [f64; 4],
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CovertStrike {
    pub owner: u16,
    pub target: u16,
    pub operation: u16,
    pub completion: u32,
    pub strategic_region: u16,
    pub wing: u32,
    /// 0 port strike, 1 naval strike. Only these physical consumers are supported.
    pub mission: u8,
    pub prepared_day: u32,
    pub next_hour: u64,
    pub remaining: u16,
    pub launched: bool,
    pub finished: bool,
    pub failure: String,
    pub attacks: Vec<CovertAttack>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CovertAttack {
    pub hour: u64,
    pub fuel_micro: u64,
    pub sorties: u32,
    pub hull_damage: f64,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CipherCompletion {
    pub owner: u16,
    pub operation: u16,
    pub target: u16,
    pub completion: u32,
}
#[derive(Clone, Debug, Default)]
pub struct IntelEffects {
    pub cipher_completions: Vec<CipherCompletion>,
    pub rewards: Vec<DirectIntelReward>,
    pub strikes: Vec<CovertStrike>,
}
pub fn key(owner: u16, operation: u16, target: u16, completion: u32) -> (u16, u16, u16, u32) {
    (owner, operation, target, completion)
}
pub fn completion_key(r: &CipherCompletion) -> (u16, u16, u16, u32) {
    key(r.owner, r.operation, r.target, r.completion)
}
pub fn reward_key(r: &DirectIntelReward) -> (u16, u16, u16, u32) {
    key(r.owner, r.operation, r.target, r.completion)
}
pub fn strike_key(r: &CovertStrike) -> (u16, u16, u16, u32) {
    key(r.owner, r.operation, r.target, r.completion)
}

impl Saveable for DirectIntelReward {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for CovertStrike {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for CovertAttack {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for CipherCompletion {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// World bounds the receipt load check needs.
#[derive(Clone, Copy, Debug)]
pub struct ReceiptBounds {
    pub countries: usize,
    pub day: u32,
    pub air_zones: usize,
    pub next_wing_id: u32,
}

/// Checks loaded cipher completions, direct-intel rewards and coordinated
/// strikes. `cipher_operation(op)` says whether `op` is the capture-cipher
/// operation; `strike_attacks(op)` gives the covert attack count when `op` is
/// the coordinated-strike operation and `None` otherwise.
pub fn receipts_valid(
    completions: &[CipherCompletion],
    rewards: &[DirectIntelReward],
    strikes: &[CovertStrike],
    bounds: ReceiptBounds,
    cipher_operation: impl Fn(u16) -> bool,
    strike_attacks: impl Fn(u16) -> Option<usize>,
) -> bool {
    let countries =
        |owner: u16, target: u16| owner != target && (owner as usize) < bounds.countries && (target as usize) < bounds.countries;
    let invalid = completions.pairs().any(|w| completion_key(&w[0]) >= completion_key(&w[1]))
        || completions.iter().any(|r| !countries(r.owner, r.target) || !cipher_operation(r.operation))
        || rewards.pairs().any(|w| reward_key(&w[0]) >= reward_key(&w[1]))
        || strikes.pairs().any(|w| strike_key(&w[0]) >= strike_key(&w[1]))
        || rewards.iter().any(|r| {
            !countries(r.owner, r.target)
                || !r.levels.iter().any(|v| *v > 0.0)
                || completions.binary_search_by_key(&reward_key(r), completion_key).is_err()
                || r.granted_day > bounds.day
                || r.expires_day <= r.granted_day
                || !cipher_operation(r.operation)
                || r.levels.iter().any(|v| !v.is_finite() || !(0.0..=100.0).contains(v))
        })
        || strikes
            .iter()
            .enumerate()
            .any(|(i, r)| !r.finished && strikes.iter().take(i).any(|other| !other.finished && other.wing == r.wing))
        || strikes.iter().any(|r| {
            !countries(r.owner, r.target)
                || r.prepared_day > bounds.day
                || r.mission > 1
                || r.strategic_region as usize >= bounds.air_zones
                || r.wing == 0
                || r.wing >= bounds.next_wing_id
                || r.launched && r.next_hour < r.prepared_day as u64 * 24
                || strike_attacks(r.operation).is_none_or(|n| r.remaining as usize + r.attacks.len() != n && r.launched)
                || !r.launched && (!r.attacks.is_empty() || r.remaining != 0 || r.next_hour != 0)
                || !r.finished && !r.failure.is_empty()
                || r.finished && r.failure.is_empty() && (!r.launched || r.remaining != 0)
                || r.attacks.last().is_some_and(|a| r.next_hour != a.hour.saturating_add(6))
                || r.launched && !r.finished && r.remaining == 0
                || r.attacks.pairs().any(|w| w[1].hour < w[0].hour.saturating_add(6))
                || r.attacks
                    .iter()
                    .any(|a| a.sorties == 0 || !a.hull_damage.is_finite() || a.hull_damage < 0.0 || a.hour / 24 > bounds.day as u64)
        });
    !invalid
}

#[cfg(test)]
#[path = "effects_unit_tests.rs"]
mod tests;
