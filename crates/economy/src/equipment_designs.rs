//! Equipment design records: combat stat blocks, resolved design plans,
//! named land/air models and immutable aircraft mission profiles, with their
//! save encoding. Core loads the catalogs, runs the designers and applies the
//! models to production and combat.

use crate::equipment_rewards::EquipmentRewardSnapshot;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_save::{Bin, Saveable};
pub use aoww_types::equipment_stats::{DesignPlan, KEYS, Stats};
use aoww_types::res;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EquipmentDesign {
    pub id: u32,
    pub version: u32,
    pub name: String,
    pub name_group: String,
    pub model: String,
    pub icon: String,
    pub plan: DesignPlan,
    pub kind: Option<EquipmentType>,
    /// The design has been created, rather than waiting for its first chassis
    /// unlock. Current production eligibility also checks the researched row.
    pub ready: bool,
    pub allow_without_tech: bool,
    pub obsolete: bool,
    pub mark_older: bool,
    /// A dissolved country's historical model or a physical-only production
    /// snapshot: globally resolvable for existing pieces, outside the player's
    /// active design, production and licensing selection namespaces.
    pub retired: bool,
    /// Stable organization catalog index, not the mutable MIO instance index (v136).
    pub design_team: Option<u16>,
    /// Equipment modifiers fixed when this variant is created; older equipment keeps its stats.
    pub mio_equipment_bonus: BTreeMap<String, f64>,
    pub equipment_rewards: EquipmentRewardSnapshot,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ModuleEntry {
    slot: String,
    module: String,
}
#[derive(Default)]
struct UpgradeEntry {
    name: String,
    level: u32,
}
impl Saveable for ModuleEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for UpgradeEntry {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.name);
        b.num(&mut self.level);
    }
}
impl EquipmentDesign {
    pub fn equipment_bonus(&self, key: &str) -> f64 {
        self.mio_equipment_bonus.get(key).copied().unwrap_or(0.0) + self.equipment_rewards.bonus(key)
    }
    pub fn equipment_stat(&self, key: &str) -> Option<f64> {
        self.plan.stats.get(key).map(|v| *v * (1.0 + self.equipment_bonus(key)).max(0.0))
    }
    pub fn combat_stats(&self) -> Stats {
        let mut stats = self.plan.combat_stats();
        for (key, value) in &self.equipment_rewards.combined(&self.mio_equipment_bonus) {
            let field = match key.as_str() {
                "soft_attack" => &mut stats.soft_attack,
                "hard_attack" => &mut stats.hard_attack,
                "air_attack" => &mut stats.air_attack,
                "defense" => &mut stats.defense,
                "breakthrough" => &mut stats.breakthrough,
                "ap_attack" => &mut stats.ap_attack,
                "armor_value" => &mut stats.armor,
                "hardness" => &mut stats.hardness,
                _ => continue,
            };
            *field *= (1.0 + aoww_types::cast::f64_to_f32(*value)).max(0.0);
        }
        stats.hardness = stats.hardness.min(1.0);
        stats
    }
    pub fn effective_ic_cost(&self) -> i64 {
        aoww_types::cast::f64_to_i64((self.plan.ic_cost as f64 * (1.0 + self.equipment_bonus("build_cost_ic")).max(0.0)).round()).max(1)
    }
    pub fn effective_resources(&self) -> [f64; res::N] {
        let factor = (1.0 + self.equipment_bonus("resources")).max(0.0);
        self.plan.resources.map(|n| n as f64 * factor)
    }
    /// Existing identity bytes stay checksum-stable when no design retires.
    pub fn state_identity(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.version);
        for text in [&mut self.name, &mut self.name_group, &mut self.model, &mut self.icon, &mut self.plan.equipment] {
            b.string(text);
        }
        let mut modules: Vec<ModuleEntry> = if b.writing() {
            self.plan.modules.iter().map(|(slot, module)| ModuleEntry { slot: slot.clone(), module: module.clone() }).collect()
        } else {
            Vec::new()
        };
        let mut upgrades: Vec<UpgradeEntry> = if b.writing() {
            self.plan.upgrades.iter().map(|(name, &level)| UpgradeEntry { name: name.clone(), level }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut modules);
        b.vec(&mut upgrades);
        if !b.writing() {
            let nm = modules.len();
            let nu = upgrades.len();
            self.plan.modules = modules.into_iter().map(|m| (m.slot, m.module)).collect();
            self.plan.upgrades = upgrades.into_iter().map(|u| (u.name, u.level)).collect();
            if self.plan.modules.len() != nm || self.plan.upgrades.len() != nu {
                b.fail("duplicate design slot or upgrade");
            }
        }
        b.item(&mut self.plan.stats);
        b.res(&mut self.plan.resources);
        b.num(&mut self.plan.ic_cost);
        b.boolean(&mut self.plan.complete);
        b.item(&mut self.kind);
        b.boolean(&mut self.ready);
        b.boolean(&mut self.allow_without_tech);
        b.boolean(&mut self.obsolete);
        b.boolean(&mut self.mark_older);
    }
}
impl Saveable for EquipmentDesign {
    fn state(&mut self, b: &mut Bin) {
        self.state_identity(b);
        b.boolean(&mut self.retired);
        b.item(&mut self.design_team);
        b.item(&mut self.mio_equipment_bonus);
        b.item(&mut self.equipment_rewards);
    }
}

/// Explicit forward design semantics. Pre-v138 models have no record and
/// retain their original stored attributes and role-range approximation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AircraftDesignProfile {
    pub design: u32,
    pub parent: u32,
    pub xp_paid: i32,
    pub thrust_factor: f64,
    pub single_naval: bool,
    pub allowed_missions: Vec<String>,
    pub types: Vec<String>,
    pub missions: BTreeMap<String, BTreeMap<String, f64>>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AircraftProfileStat {
    key: String,
    value: f64,
}
impl Saveable for AircraftProfileStat {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
#[derive(Default)]
struct MissionProfileState {
    name: String,
    stats: BTreeMap<String, f64>,
}
impl Saveable for MissionProfileState {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.name);
        let mut entries: Vec<_> = if b.writing() {
            self.stats.iter().map(|(key, &value)| AircraftProfileStat { key: key.clone(), value }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut entries);
        if !b.writing() {
            let n = entries.len();
            self.stats = entries.into_iter().map(|s| (s.key, s.value)).collect();
            if self.stats.len() != n {
                b.fail("duplicate aircraft mission attribute");
            }
        }
    }
}
impl Saveable for AircraftDesignProfile {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.design);
        b.num(&mut self.parent);
        b.num(&mut self.xp_paid);
        b.num(&mut self.thrust_factor);
        b.boolean(&mut self.single_naval);
        b.vec(&mut self.allowed_missions);
        b.vec(&mut self.types);
        let mut missions: Vec<_> = if b.writing() {
            self.missions.iter().map(|(name, stats)| MissionProfileState { name: name.clone(), stats: stats.clone() }).collect()
        } else {
            Vec::new()
        };
        b.vec(&mut missions);
        if !b.writing() {
            let n = missions.len();
            self.missions = missions.into_iter().map(|m| (m.name, m.stats)).collect();
            if self.missions.len() != n {
                b.fail("duplicate aircraft mission profile");
            }
        }
    }
}

/// Pure XP cost calculation after global and branch-specific equipment upgrade modifiers.
pub fn country_design_xp_cost(licensed_fee: f64, global_mod: f32, specific_mod: f32) -> Result<i32, &'static str> {
    if !specific_mod.is_finite() || !global_mod.is_finite() {
        return Err("invalid country design XP modifier");
    }
    let factor = (1.0 + global_mod as f64 + specific_mod as f64).max(0.0);
    let value = licensed_fee * factor;
    if !licensed_fee.is_finite() || licensed_fee < 0.0 || !value.is_finite() || value.round() > i32::MAX as f64 {
        return Err("country design XP overflow");
    }
    Ok(aoww_types::cast::f64_to_i32(value.round()))
}

/// Apply MIO + reward percentage bonuses to a resolved `DesignPlan`'s stats, IC cost, and resources.
pub fn apply_equipment_bonus_to_plan(plan: &mut DesignPlan, bonus: &BTreeMap<String, f64>) {
    for (key, value) in &mut plan.stats {
        *value *= (1.0 + bonus.get(key).copied().unwrap_or(0.0)).max(0.0);
    }
    plan.ic_cost = aoww_types::cast::f64_to_i64(
        (plan.ic_cost as f64 * (1.0 + bonus.get("build_cost_ic").copied().unwrap_or(0.0)).max(0.0)).round().max(1.0),
    );
    plan.resources = plan.resources.map(|value| {
        aoww_types::cast::f64_to_i32(
            (value as f64 * (1.0 + bonus.get("resources").copied().unwrap_or(0.0)).max(0.0)).ceil().clamp(0.0, i32::MAX as f64),
        )
    });
}

/// Manpower-weighted experience retention factor during template refit/conversion.
pub fn refit_xp_retention_from_manpower(
    manpower_counts: impl IntoIterator<Item = (i64, u32, u32)>,
    same_battalion_xp_drop: f32,
    changed_battalion_xp_drop: f32,
) -> f64 {
    let mut total = 0i64;
    let mut same = 0i64;
    for (men, old_count, new_count) in manpower_counts {
        total += old_count as i64 * men;
        same += old_count.min(new_count) as i64 * men;
    }
    if total == 0 {
        return 1.0;
    }
    let drop = (same as f64 * same_battalion_xp_drop as f64 + (total - same) as f64 * changed_battalion_xp_drop as f64) / total as f64;
    (1.0 - drop).clamp(0.0, 1.0)
}

/// Dilute division experience proportionally when recruits are delivered to its manpower pool.
pub fn dilute_xp_for_added_men(old_exp: u16, old_men: i64, added_men: i64) -> u16 {
    if added_men <= 0 {
        return old_exp;
    }
    let total = old_men.max(0).saturating_add(added_men);
    aoww_types::cast::to_u16(old_exp as i128 * old_men.max(0) as i128 / total as i128)
}

/// Computes `(new_strength, kept_men, returned_men)` when refitting a division between templates.
pub fn division_refit_personnel(d_strength: i32, old_mp: i64, new_mp: i64, full_scale: i32) -> Option<(i32, i64, i64)> {
    if d_strength <= 0 || old_mp <= 0 || new_mp <= 0 {
        return None;
    }
    let old_men = aoww_types::cast::to_i64(old_mp as i128 * d_strength as i128 / full_scale as i128);
    let strength = if old_mp == new_mp {
        d_strength
    } else {
        aoww_types::cast::to_i32((old_men as i128 * full_scale as i128 / new_mp as i128).min(full_scale as i128))
    };
    if strength <= 0 {
        return None;
    }
    let kept_men = aoww_types::cast::to_i64(new_mp as i128 * strength as i128 / full_scale as i128);
    Some((strength, kept_men, old_men - kept_men))
}

#[cfg(test)]
#[path = "equipment_designs_unit_tests.rs"]
mod tests;
