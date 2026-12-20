//! Pure military industrial organization (MIO) state types and bonus accumulators,
//! independent of `World`.

use aoww_save::{Bin, Saveable};

pub const RESEARCH_WORK_SCALE: u64 = 1_000_000;

/// Fixed-point work for a project whose design team was changed (v135).
/// Its original locked duration includes any already-spent research rewards.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MioResearchWork {
    pub country: u16,
    pub slot: u8,
    pub tech: u16,
    pub reference_speed: u32,
    pub total: u64,
    pub completed: u64,
    pub daily: u32,
}

impl MioResearchWork {
    pub fn project(&self) -> (u16, u32, u32) {
        let days = aoww_types::cast::to_u32(self.total.div_ceil(self.daily.max(1) as u64).clamp(1, u32::MAX as u64));
        let progress = if self.completed >= self.total {
            days
        } else {
            aoww_types::cast::to_u32(self.completed as u128 * days as u128 / self.total.max(1) as u128).min(days - 1)
        };
        (self.tech, progress, days)
    }
}

/// Pure preview of changing an active research project's design team.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResearchTeamChange {
    pub progress: u32,
    pub days: u32,
    pub remaining_days: u32,
    pub pp_per_day: f32,
}

/// One country's organization.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MioInstance {
    pub country: u16,
    /// Index into `MioData::organizations`.
    pub org: u16,
    pub size: u16,
    /// Funds, hundredths.
    pub funds: i64,
    /// Points to unlock traits with.
    pub points: u16,
    /// Unlocked traits, indices into the organization's `traits`, in unlock order.
    pub traits: Vec<u16>,
    /// Production line ids of `country` it manufactures for.
    pub lines: Vec<u32>,
    /// Script adjustments in thousandths: `add_mio_funds_gain_factor`, `add_mio_research_bonus`,
    /// `add_mio_design_team_assign_cost`.
    pub funds_gain: i32,
    pub research_bonus: i32,
    pub design_team_cost: i32,
    /// Optional replacement for DESIGN_TEAM_CHANGE_XP_COST, thousandths of XP.
    pub design_change_base: Option<u32>,
    /// Script percentage added to the designer's base change cost, thousandths.
    pub design_change_factor: i32,
    /// Per land equipment slot: the share (parts per million) of the country's equipment of that
    /// slot — in stock and in its divisions — that this organization made (v128).
    pub shares: Vec<(u8, u32)>,
    /// Policies allowed at instance creation; subsequent flags cannot enable a disallowed policy.
    pub policy_allowed: Vec<u16>,
    pub policy_initialized: bool,
    pub policy: Option<u16>,
    pub policy_change_day: Option<u32>,
    /// Script add_mio_task_capacity, in whole tasks.
    pub task_capacity: i32,
    /// Country policy base adjustments replicated across its organizations (policy, milli PP, days).
    pub policy_adjustments: Vec<MioPolicyAdjustment>,
    /// Explicit type tags for numeric script variables referring to this organization.
    pub variable_refs: Vec<MioVariableReference>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct MioVariableReference {
    pub country: u16,
    pub name: String,
}

pub fn mio_reference_number(country: u16, org: u16) -> f64 {
    // All values fit exactly in f64. Type tags, not this number alone, establish reference identity.
    -((1u64 << 40) as f64) - country as f64 * 65536.0 - org as f64
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MioPolicyAdjustment {
    pub policy: u16,
    pub cost: i32,
    pub cooldown: i32,
}

macro_rules! impl_serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl Saveable for $t {
            fn state(&mut self, b: &mut Bin) {
                b.serde_inline(self)
            }
        })+
    };
}

impl_serde_saveable!(MioResearchWork, MioVariableReference, MioPolicyAdjustment, MioInstance);

/// The share-weighted equipment bonus of a country's organizations on one land equipment slot:
/// added to 1 and multiplied into that equipment's stats.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MioEquipmentBonus {
    pub soft_attack: f32,
    pub hard_attack: f32,
    pub air_attack: f32,
    pub defense: f32,
    pub breakthrough: f32,
    pub ap_attack: f32,
    pub armor: f32,
    pub hardness: f32,
    pub reliability: f32,
}

impl MioEquipmentBonus {
    pub fn add(&mut self, key: &str, v: f32) {
        let field = match key {
            "soft_attack" => &mut self.soft_attack,
            "hard_attack" => &mut self.hard_attack,
            "air_attack" => &mut self.air_attack,
            "defense" => &mut self.defense,
            "breakthrough" => &mut self.breakthrough,
            "ap_attack" => &mut self.ap_attack,
            "armor_value" => &mut self.armor,
            "hardness" => &mut self.hardness,
            "reliability" => &mut self.reliability,
            _ => return,
        };
        *field += v;
    }
}

/// What the traits of an organization do to a production line it manufactures for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MioProduction {
    pub cost: f32,
    pub capacity: f32,
    pub efficiency_gain: f32,
    pub efficiency_cap: f32,
    pub resource_penalty: f32,
    pub resource_need: f32,
    pub conversion_speed: f32,
    pub reliability: f32,
}

impl MioProduction {
    pub fn add(&mut self, key: &str, value: f32) {
        let field = match key {
            "production_cost_factor" => &mut self.cost,
            "production_capacity_factor" => &mut self.capacity,
            "production_efficiency_gain_factor" => &mut self.efficiency_gain,
            "production_efficiency_cap_factor" => &mut self.efficiency_cap,
            "production_resource_penalty_factor" => &mut self.resource_penalty,
            "production_resource_need_factor" => &mut self.resource_need,
            "production_conversion_speed_factor" => &mut self.conversion_speed,
            "reliability" => &mut self.reliability,
            _ => return,
        };
        *field += value;
    }
}

/// Computes the funds required (in hundredths) for an MIO to size up.
pub fn mio_size_up_cost(
    size: u32,
    funds_for_size_up: f32,
    size_up_level_factor: f32,
    size_up_level_pow: f32,
    size_up_requirement_mod: f32,
) -> i64 {
    let base = funds_for_size_up as f64 + size_up_level_factor as f64 * (size as f64).powf(size_up_level_pow as f64);
    let factor = (1.0 + size_up_requirement_mod as f64).max(0.0);
    aoww_types::cast::f64_to_i64((base * factor * 100.0).round().max(1.0))
}

#[cfg(test)]
#[path = "mio_unit_tests.rs"]
mod tests;
