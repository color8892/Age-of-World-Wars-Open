//! Naval design and dockyard work-order records: named ship designs, the
//! historical design log, name reservations, port repair policies, equipment
//! snapshots and work orders, with their save encoding. Core resolves hulls,
//! runs construction and applies the snapshots.

use aoww_save::{Bin, Saveable};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NavalEquipmentSnapshot {
    pub design_org: Option<u16>,
    pub equipment_bonus: BTreeMap<String, f64>,
    pub rewards: crate::equipment_rewards::EquipmentRewardSnapshot,
}
impl NavalEquipmentSnapshot {
    pub fn bonus(&self, key: &str) -> f64 {
        let mut total = self.equipment_bonus.get(key).copied().unwrap_or(0.0);
        for bonus in self.rewards.grants.values() {
            if let Some(&value) = bonus.get(key) {
                total += value;
            }
        }
        total
    }
    pub fn combined_bonus(&self) -> BTreeMap<String, f64> {
        self.rewards.combined(&self.equipment_bonus)
    }
    pub fn has_equipment_bonus(&self) -> bool {
        self.design_org.is_some() || !self.equipment_bonus.is_empty() || !self.rewards.is_empty()
    }
}

/// Immutable player variant. Names remain reserved after retirement because
/// runtime ships identify their design by source country and variant name.
#[derive(Debug, Clone, Default)]
pub struct NavalDesign {
    pub id: u32,
    pub hull: String,
    pub name: String,
    pub name_group: Option<String>,
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    pub obsolete: bool,
    pub retired: bool,
    pub snapshot: NavalEquipmentSnapshot,
}
/// The executed historical fit and its original design-team snapshot. Kept
/// after country retirement so foreign-held ships retain their actual source.
#[derive(Debug, Clone, Default)]
pub struct NavalHistoricalDesign {
    pub version: u32,
    pub execution_index: u32,
    pub hull: String,
    pub name: String,
    pub name_group: Option<String>,
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    pub obsolete: bool,
    pub retired: bool,
    pub design_team: Option<String>,
    pub snapshot: NavalEquipmentSnapshot,
    /// The history effect has executed, but its concrete hull awaits research.
    /// A pending record has no MIO snapshot until creation actually occurs.
    pub pending: bool,
}
impl NavalHistoricalDesign {
    fn state_v139(&mut self, b: &mut Bin) {
        b.num(&mut self.version);
        b.num(&mut self.execution_index);
        b.string(&mut self.hull);
        b.string(&mut self.name);
        b.item(&mut self.name_group);
        b.boolean(&mut self.obsolete);
        b.boolean(&mut self.retired);
        b.item(&mut self.design_team);
        let mut modules: Vec<_> = if b.writing() {
            self.modules.iter().map(|(slot, module)| NavalModuleEntry { slot: slot.clone(), module: module.clone() }).collect()
        } else {
            Vec::new()
        };
        let mut upgrades: Vec<_> = if b.writing() {
            self.upgrades.iter().map(|(name, &level)| NavalUpgradeEntry { name: name.clone(), level }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut modules);
        b.vec(&mut upgrades);
        b.item(&mut self.snapshot);
        if b.is_err() {
            return;
        }
        if !modules.is_sorted_by(|a, b| a.slot < b.slot)
            || !upgrades.is_sorted_by(|a, b| a.name < b.name)
            || modules.iter().any(|m| m.slot.is_empty() || m.module.is_empty() || m.module == "empty")
            || upgrades.iter().any(|u| u.name.is_empty() || u.level == 0)
        {
            b.fail("invalid historical naval fit map");
            return;
        }
        if !b.writing() {
            self.modules = modules.into_iter().map(|m| (m.slot, m.module)).collect();
            self.upgrades = upgrades.into_iter().map(|u| (u.name, u.level)).collect();
        }
    }
}
impl Saveable for NavalHistoricalDesign {
    fn state(&mut self, b: &mut Bin) {
        self.state_v139(b);
        b.boolean(&mut self.pending);
    }
}
/// Accepted automatic names remain reserved across cancellation, sinking and
/// capture. Existing old ships are consulted without inventing their origin.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalNameReservation {
    pub owner: u16,
    pub group: String,
    pub number: u32,
    pub name: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalPortRepairPolicy {
    pub owner: u16,
    pub priority: u8,
    pub enabled: bool,
}
/// Save entry of the per-port repair policy map.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct NavalPortRepairEntry {
    pub port: u32,
    pub policy: NavalPortRepairPolicy,
}
impl Saveable for NavalPortRepairEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct NavalModuleEntry {
    slot: String,
    module: String,
}
impl Saveable for NavalModuleEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct NavalUpgradeEntry {
    name: String,
    level: u32,
}
impl Saveable for NavalUpgradeEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for NavalDesign {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.string(&mut self.hull);
        b.string(&mut self.name);
        let mut modules: Vec<_> = if b.writing() {
            self.modules.iter().map(|(slot, module)| NavalModuleEntry { slot: slot.clone(), module: module.clone() }).collect()
        } else {
            Vec::new()
        };
        let mut upgrades: Vec<_> = if b.writing() {
            self.upgrades.iter().map(|(name, &level)| NavalUpgradeEntry { name: name.clone(), level }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut modules);
        b.vec(&mut upgrades);
        b.boolean(&mut self.obsolete);
        b.boolean(&mut self.retired);
        b.item(&mut self.snapshot);
        b.item(&mut self.name_group);
        if !b.is_err() {
            if !modules.is_sorted_by(|a, b| a.slot < b.slot)
                || !upgrades.is_sorted_by(|a, b| a.name < b.name)
                || modules.iter().any(|m| m.slot.is_empty() || m.module.is_empty())
                || upgrades.iter().any(|u| u.name.is_empty() || u.level == 0)
            {
                b.fail("invalid naval design module or upgrade map");
                return;
            }
            if !b.writing() {
                self.modules = modules.into_iter().map(|m| (m.slot, m.module)).collect();
                self.upgrades = upgrades.into_iter().map(|u| (u.name, u.level)).collect();
            }
        }
    }
}
#[derive(Debug, Clone, Default)]
struct NavalBonusEntry {
    key: String,
    value: f64,
}
impl Saveable for NavalBonusEntry {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.key);
        b.num(&mut self.value);
    }
}
impl Saveable for NavalEquipmentSnapshot {
    fn state(&mut self, b: &mut Bin) {
        if b.writing() && self.equipment_bonus.iter().any(|(key, value)| key.is_empty() || !value.is_finite()) {
            b.fail("invalid naval equipment snapshot");
            return;
        }
        b.item(&mut self.design_org);
        let mut values: Vec<_> = if b.writing() {
            self.equipment_bonus.iter().map(|(key, &value)| NavalBonusEntry { key: key.clone(), value }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut values);
        if !b.writing() && !b.is_err() {
            if !values.is_sorted_by(|a, b| a.key < b.key) || values.iter().any(|p| p.key.is_empty() || !p.value.is_finite()) {
                b.fail("invalid naval equipment snapshot");
                return;
            }
            self.equipment_bonus = values.into_iter().map(|p| (p.key, p.value)).collect();
        }
        b.item(&mut self.rewards);
    }
}
/// Save entry of the per-ship equipment snapshot map.
#[derive(Debug, Clone, Default)]
pub struct NavalShipSnapshot {
    pub ship: u64,
    pub snapshot: NavalEquipmentSnapshot,
}
impl Saveable for NavalShipSnapshot {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.ship);
        b.item(&mut self.snapshot);
    }
}

#[derive(Debug, Clone, Default)]
pub struct NavalWorkOrder {
    pub id: u64,
    pub owner: u16,
    pub ship: Option<u64>,
    pub hull: String,
    pub variant: Option<String>,
    pub name: String,
    pub port: u32,
    pub dockyards: u32,
    pub progress: f32,
    pub cost: f32,
    pub paused: bool,
    pub allocated: u32,
    pub status: String,
    pub design_org: Option<u16>,
    pub equipment_bonus: BTreeMap<String, f64>,
    pub equipment_rewards: crate::equipment_rewards::EquipmentRewardSnapshot,
    pub manufacturer: Option<u16>,
}
impl NavalWorkOrder {
    /// Fields shared by every work-order encoding, also folded verbatim into the checksum.
    fn state_base_fields(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.owner);
        b.item(&mut self.ship);
        b.string(&mut self.hull);
        b.item(&mut self.variant);
        b.string(&mut self.name);
        b.num(&mut self.port);
        b.num(&mut self.dockyards);
        b.num(&mut self.progress);
        b.num(&mut self.cost);
        b.boolean(&mut self.paused);
        b.num(&mut self.allocated);
        b.string(&mut self.status);
    }
}
impl Saveable for NavalWorkOrder {
    fn state(&mut self, b: &mut Bin) {
        self.state_base_fields(b);
        let mut snapshot = NavalEquipmentSnapshot {
            design_org: self.design_org,
            equipment_bonus: self.equipment_bonus.clone(),
            rewards: self.equipment_rewards.clone(),
        };
        b.item(&mut snapshot);
        b.item(&mut self.manufacturer);
        if !b.writing() {
            self.design_org = snapshot.design_org;
            self.equipment_bonus = snapshot.equipment_bonus;
            self.equipment_rewards = snapshot.rewards;
        }
    }
}
impl Saveable for NavalNameReservation {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for NavalPortRepairPolicy {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[cfg(test)]
#[path = "naval_designs_unit_tests.rs"]
mod tests;
