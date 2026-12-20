//! Scripted equipment reward records: per-grant provenance snapshots carried
//! by variants and the reward grants themselves, with their save encoding.
//! Core matches selectors and applies the grants.

use aoww_save::{Bin, Saveable};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EquipmentRewardSnapshot {
    /// A copied/licensed variant keeps each original grant exactly once.
    pub grants: BTreeMap<u64, BTreeMap<String, f64>>,
}

impl EquipmentRewardSnapshot {
    pub fn is_empty(&self) -> bool {
        self.grants.is_empty()
    }
    pub fn bonus(&self, key: &str) -> f64 {
        self.grants.values().map(|bonus| bonus.get(key).copied().unwrap_or(0.0)).sum()
    }
    pub fn combined(&self, mio: &BTreeMap<String, f64>) -> BTreeMap<String, f64> {
        let mut out = mio.clone();
        for bonus in self.grants.values() {
            for (key, value) in bonus {
                *out.entry(key.clone()).or_default() += value;
            }
        }
        out
    }
    pub fn contains(&self, source: &Self) -> bool {
        source.grants.iter().all(|(id, bonus)| self.grants.get(id) == Some(bonus))
    }
}
impl Saveable for EquipmentRewardSnapshot {
    fn state(&mut self, b: &mut Bin) {
        let mut grants: Vec<_> = if b.writing() {
            self.grants.iter().map(|(&id, bonus)| SavedRewardGrant { id, bonus: bonus.clone() }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut grants);
        if !b.writing() && !b.is_err() {
            if !grants.is_sorted_by(|a, b| a.id < b.id) {
                b.fail("unordered equipment reward grants");
                return;
            }
            self.grants = grants.into_iter().map(|grant| (grant.id, grant.bonus)).collect();
        }
        if self
            .grants
            .iter()
            .any(|(&id, bonus)| id == 0 || bonus.is_empty() || bonus.iter().any(|(key, value)| key.is_empty() || !value.is_finite()))
        {
            b.fail("invalid equipment reward snapshot");
        }
        if self.combined(&BTreeMap::new()).values().any(|v| !v.is_finite()) {
            b.fail("equipment reward sum overflow");
        }
    }
}

#[derive(Default)]
struct SavedRewardGrant {
    id: u64,
    bonus: BTreeMap<String, f64>,
}
impl Saveable for SavedRewardGrant {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        state_reward_stats(&mut self.bonus, b);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SavedRewardStat {
    key: String,
    value: f64,
}
impl Saveable for SavedRewardStat {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
fn state_reward_stats(stats: &mut BTreeMap<String, f64>, b: &mut Bin) {
    let mut values: Vec<_> =
        if b.writing() { stats.iter().map(|(key, &value)| SavedRewardStat { key: key.clone(), value }).collect() } else { Vec::new() };
    b.vec(&mut values);
    if b.is_err() {
        return;
    }
    if !values.is_sorted_by(|a, b| a.key < b.key) || values.iter().any(|s| s.key.is_empty() || !s.value.is_finite()) {
        b.fail("invalid equipment reward stats");
        return;
    }
    if !b.writing() {
        *stats = values.into_iter().map(|s| (s.key, s.value)).collect();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EquipmentReward {
    pub id: u64,
    pub country: u16,
    pub retired: bool,
    pub name: String,
    pub prefix: String,
    pub project: Option<u16>,
    pub selector: String,
    pub instant: bool,
    pub bonus: BTreeMap<String, f64>,
}
impl Saveable for EquipmentReward {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.country);
        b.boolean(&mut self.retired);
        b.string(&mut self.name);
        b.string(&mut self.prefix);
        b.item(&mut self.project);
        b.string(&mut self.selector);
        b.boolean(&mut self.instant);
        state_reward_stats(&mut self.bonus, b);
    }
}

#[cfg(test)]
#[path = "equipment_rewards_unit_tests.rs"]
mod tests;
