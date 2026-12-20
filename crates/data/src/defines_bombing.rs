//! Bombing and CAS coefficients read from the defines; allocation and the 100 HP conversion
//! are engine rules.
use super::DefinesError;
use std::collections::HashMap;
#[derive(Clone, Debug)]
pub struct BombingRules {
    pub damage: f64,
    pub province_priority: f64,
    pub state_priority: f64,
    pub state_building_scale: f64,
    pub infra_priority: f64,
    pub railway_priority: f64,
    pub cas_per_enemy_width: f32,
    pub cas_str_dice: f32,
    pub cas_org_dice: f32,
    pub cas_str_damage: f32,
    pub cas_org_damage: f32,
    /// Defines; the expected-loss rule below is an engine rule (docs/air.md#cas-loss-model).
    pub cas_aa_target_chance: f32,
    pub cas_aa_attack_amount: f32,
    pub cas_aa_reduction_factor: f32,
    pub cas_aa_max_reduction: f32,
    /// Static weather targeting modifiers, stored as remaining damage factors.
    pub rain_targetting: f32,
    pub blizzard_targetting: f32,
    pub truck_damage: f64,
    pub truck_max: f64,
    pub no_truck_disruption: f64,
    pub truck_infra_spill: f64,
}
impl Default for BombingRules {
    fn default() -> Self {
        Self {
            damage: 2.0,
            province_priority: 1.5,
            state_priority: 1.5,
            state_building_scale: 1.0,
            infra_priority: 0.7,
            railway_priority: 0.2,
            cas_per_enemy_width: 3.0,
            cas_str_dice: 2.0,
            cas_org_dice: 5.0,
            cas_str_damage: 0.035,
            cas_org_damage: 0.035,
            cas_aa_target_chance: 0.07,
            cas_aa_attack_amount: 0.005,
            cas_aa_reduction_factor: 2.5,
            cas_aa_max_reduction: 0.75,
            rain_targetting: 0.5,
            blizzard_targetting: 0.3,
            truck_damage: 0.27,
            truck_max: 0.3,
            no_truck_disruption: 0.02,
            truck_infra_spill: 0.0016,
        }
    }
}
impl BombingRules {
    /// Engine rule (docs/air.md#cas-loss-model): the expected share of a CAS group that enemy
    /// anti-air shoots down in one window, `target_chance × clamp(AA × attack_amount, 0, 1) / 2`,
    /// integrated before the stochastic rounding so losses stay steady. No per-plane roll and no
    /// minimum of one loss.
    pub fn cas_aa_loss_fraction(&self, aa: f32) -> f64 {
        self.cas_aa_target_chance as f64 * (aa.max(0.0) as f64 * self.cas_aa_attack_amount as f64).clamp(0.0, 1.0) * 0.5
    }
    /// Independent air-to-ground expected dice. Ground defence, hardness and
    /// armour belong to ground fire and cannot absorb this separate budget.
    /// Computes strength and organization damage from a CAS payload.
    pub fn cas_damage(&self, payload: f32) -> (f32, f32) {
        let payload = payload.max(0.0);
        (payload * (self.cas_str_dice + 1.0) * 0.5 * self.cas_str_damage, payload * (self.cas_org_dice + 1.0) * 0.5 * self.cas_org_damage)
    }
}

pub(crate) fn load_sections(sections: &HashMap<String, HashMap<String, String>>, r: &mut BombingRules) -> Result<(), DefinesError> {
    if let Some(s) = sections.get("NAIR") {
        for (key, value) in [
            ("AIR_WING_BOMB_DAMAGE_FACTOR", &mut r.damage),
            ("STRATEGIC_BOMBING_PROV_BUILD_PRIO_SCALE", &mut r.province_priority),
            ("STRATEGIC_BOMBING_STATE_BUILD_PRIO_SCALE", &mut r.state_priority),
            ("STRATEGIC_BOMBING_STATE_BUILDING_SCALE", &mut r.state_building_scale),
            ("STRATEGIC_BOMBING_INFRA_PRIO_SCALE", &mut r.infra_priority),
            ("STRATEGIC_BOMBING_RAILWAY_PRIORITY_SCALE", &mut r.railway_priority),
            ("AIR_WING_ATTACK_LOGISTICS_TRUCK_DAMAGE_FACTOR", &mut r.truck_damage),
            ("AIR_WING_ATTACK_LOGISTICS_TRUCK_MAX_FACTOR", &mut r.truck_max),
            ("AIR_WING_ATTACK_LOGISTICS_NO_TRUCK_DISRUPTION_FACTOR", &mut r.no_truck_disruption),
            ("AIR_WING_ATTACK_LOGISTICS_INFRA_DAMAGE_SPILL_FACTOR", &mut r.truck_infra_spill),
        ] {
            if let Some(raw) = s.get(key) {
                *value = raw
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NAir.{key}")))?;
            }
        }
    }
    if let Some(section) = sections.get("NMILITARY") {
        for (key, value) in [
            ("LAND_AIR_COMBAT_MAX_PLANES_PER_ENEMY_WIDTH", &mut r.cas_per_enemy_width),
            ("LAND_AIR_COMBAT_STR_DICE_SIZE", &mut r.cas_str_dice),
            ("LAND_AIR_COMBAT_ORG_DICE_SIZE", &mut r.cas_org_dice),
            ("LAND_AIR_COMBAT_STR_DAMAGE_MODIFIER", &mut r.cas_str_damage),
            ("LAND_AIR_COMBAT_ORG_DAMAGE_MODIFIER", &mut r.cas_org_damage),
            ("ANTI_AIR_TARGETTING_TO_CHANCE", &mut r.cas_aa_target_chance),
            ("ANTI_AIR_ATTACK_TO_AMOUNT", &mut r.cas_aa_attack_amount),
        ] {
            if let Some(raw) = section.get(key) {
                *value = raw
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NMilitary.{key}")))?;
            }
        }
    }
    if let Some(section) = sections.get("NAIR") {
        for (key, value) in [
            ("ANTI_AIR_ATTACK_TO_DAMAGE_REDUCTION_FACTOR", &mut r.cas_aa_reduction_factor),
            ("ANTI_AIR_MAXIMUM_DAMAGE_REDUCTION_FACTOR", &mut r.cas_aa_max_reduction),
        ] {
            if let Some(raw) = section.get(key) {
                *value = raw
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NAir.{key}")))?;
            }
        }
    }
    ensure!(r.cas_aa_target_chance <= 1.0, "invalid NMilitary.ANTI_AIR_TARGETTING_TO_CHANCE");
    ensure!(r.cas_aa_max_reduction <= 1.0, "invalid NAir.ANTI_AIR_MAXIMUM_DAMAGE_REDUCTION_FACTOR");
    ensure!(r.truck_max <= 1.0, "invalid NAir.AIR_WING_ATTACK_LOGISTICS_TRUCK_MAX_FACTOR");
    Ok(())
}

#[cfg(test)]
#[path = "defines_bombing_unit_tests.rs"]
mod tests;
