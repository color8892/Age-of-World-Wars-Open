//! Climate acclimatization engine rules; see docs/land.md#climate-acclimatization.
//! The movement phase owns its division; no shared writer or unordered reductions.
use aoww_types::WeatherCondition;
use aoww_world::{Static, state::division_template::DivisionTemplate, types::Division};

fn climate(weather: WeatherCondition) -> Option<usize> {
    match weather {
        WeatherCondition::DeepSnow => Some(0),
        WeatherCondition::DesertHeat => Some(1),
        _ => None,
    }
}

/// The actual selected template: line battalions average, support companies add.
/// Missing/unusable native factors contribute zero, never a made-up support identity.
pub fn template_gain(template: &DivisionTemplate, units: &aoww_data::units_data::UnitData) -> [f32; 2] {
    let mut line = [0.0; 2];
    let mut support = [0.0; 2];
    let mut count = 0;
    for (name, n) in template.sub_units() {
        if n == 0 {
            continue;
        }
        let Some(unit) = units.get(name) else {
            continue;
        };
        if !unit.is_support {
            count += n;
        }
        let target = if unit.is_support { &mut support } else { &mut line };
        for (slot, value) in
            target.iter_mut().zip([unit.acclimatization_cold_climate_gain_factor, unit.acclimatization_hot_climate_gain_factor])
        {
            *slot += value.filter(|v| v.is_finite()).unwrap_or(0.0) * n as f32;
        }
    }
    let [l0, l1] = line;
    let [s0, s1] = support;
    let denom = if count > 0 { count as f32 } else { 1.0 };
    let scale = if count > 0 { 1.0 / denom } else { 0.0 };
    [(l0 * scale + s0).max(-1.0), (l1 * scale + s1).max(-1.0)]
}

/// Whether the idle optimization may skip this physical division.
pub fn needs_tick(d: &Division, weather: WeatherCondition) -> bool {
    if d.strength <= 0 {
        return false;
    }
    match climate(weather) {
        Some(i) => d.acclimatization.get(i).is_some_and(|&v| v < 1.0) || d.acclimatization.get(1 - i).is_some_and(|&v| v > 0.0),
        None => d.acclimatization.iter().any(|&p| p > 0.0),
    }
}

pub fn tick(st: &Static, template: Option<&DivisionTemplate>, d: &mut Division, weather: WeatherCondition, in_battle: bool) {
    if d.strength <= 0 {
        return;
    }
    let base = st.defines.acclimatization_speed_gain.max(0.0) / 24.0;
    match climate(weather) {
        Some(i) => {
            let gain = template.map_or([0.0; 2], |t| template_gain(t, &st.unit_data));
            let combat = if in_battle { st.defines.acclimatization_in_combat_speed_factor.max(0.0) } else { 1.0 };
            if let (Some(slot), Some(&g)) = (d.acclimatization.get_mut(i), gain.get(i)) {
                *slot = (*slot + base * (1.0 + g).max(0.0) * combat).clamp(0.0, 1.0);
            }
            // Opposite loss is environmental, not multiplied by training support or combat.
            if let Some(slot) = d.acclimatization.get_mut(1 - i) {
                *slot = (*slot - base * st.defines.acclimatization_loss_speed_factor.max(0.0)).max(0.0);
            }
        }
        None => {
            for p in &mut d.acclimatization {
                *p = (*p - base).max(0.0);
            }
        }
    }
}

/// Engine rule: the attrition level of a division in deep snow while its country is at war. It
/// costs equipment (strength) like the out-of-supply attrition does, so the same
/// `ATTRITION_EQUIPMENT_LOSS_CHANCE` and reliability apply. Acclimatisation to snow halves it at
/// most, and the country's `winter_attrition_factor` scales it (never below zero).
///
/// Strength lost this hour, in millionths of a strength point (`FULL` is the whole division).
pub fn winter_attrition_millionths(
    weather: WeatherCondition,
    at_war: bool,
    acclimatization: f32,
    reliability_scale: f32,
    country_factor: f32,
    equipment_loss_chance: f32,
    base_level: f32,
) -> u64 {
    if weather != WeatherCondition::DeepSnow || !at_war {
        return 0;
    }
    let relief = 1.0 - 0.5 * acclimatization.clamp(0.0, 1.0);
    let level = base_level * relief * (1.0 + country_factor).max(0.0);
    aoww_types::cast::f64_to_u64(
        (aoww_world::FULL as f64 * f64::from(level) * f64::from(equipment_loss_chance) * f64::from(reliability_scale) * 1_000_000.0)
            .round()
            .max(0.0),
    )
}

/// Preserve the legacy integer recovery exactly at zero acclimatization.
pub fn recover_org(regen: i32, d: &Division, weather: WeatherCondition, defines: &aoww_data::defines::Defines, heat_ability: f32) -> i32 {
    let (baseline, progress) = match weather {
        WeatherCondition::DeepSnow => (regen * defines.deep_snow_org_regen_factor / 100, d.acclimatization[0]),
        WeatherCondition::DesertHeat => {
            let baseline = if heat_ability != 0.0 {
                let penalty = (100 - defines.desert_org_regen_factor) as f32 * (1.0 + heat_ability).max(0.0);
                aoww_types::cast::f32_to_i32((regen as f32 * (100.0 - penalty).max(0.0) / 100.0).round())
            } else {
                regen * defines.desert_org_regen_factor / 100
            };
            (baseline, d.acclimatization[1])
        }
        _ => return regen,
    };
    baseline + aoww_types::cast::f32_to_i32(((regen - baseline).max(0) as f32 * progress.clamp(0.0, 1.0)).round())
}
