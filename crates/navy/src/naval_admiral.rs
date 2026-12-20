//! Pure naval admiral skill and trait modifier aggregation.

use std::collections::{BTreeMap, BTreeSet};

/// Parent-fleet commander skill multipliers on live task-force ships.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NavalAdmiralSkillModifiers {
    pub damage: Option<f32>,
    pub defense: Option<f32>,
}

/// Aggregated ordinary-admiral trait modifiers applied to a task force.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavalAdmiralTraitModifiers {
    pub active: Vec<String>,
    pub applied_traits: Vec<String>,
    pub unknown_traits: Vec<String>,
    /// Only normal modifier keys without a proven direct ship consumer.
    pub unsupported: Vec<String>,
    pub modifiers: BTreeMap<String, f32>,
}

/// Return true if a native admiral trait modifier key has a live ship consumer.
pub fn supported_admiral_trait_modifier(key: &str) -> bool {
    matches!(
        key,
        "naval_damage_factor"
            | "naval_defense_factor"
            | "navy_capital_ship_attack_factor"
            | "navy_screen_attack_factor"
            | "navy_submarine_attack_factor"
            | "naval_light_gun_hit_chance_factor"
            | "naval_heavy_gun_hit_chance_factor"
            | "naval_torpedo_hit_chance_factor"
            | "naval_torpedo_damage_reduction_factor"
            | "naval_torpedo_enemy_critical_chance_factor"
            | "naval_weather_penalty_factor"
            | "navy_anti_air_attack_factor"
            | "naval_speed_factor"
            | "navy_submarine_detection_factor"
            | "naval_detection"
            | "sortie_efficiency"
            | "fighter_sortie_efficiency"
    )
}

/// Aggregate supported modifiers from active admiral traits using a catalog lookup.
pub fn aggregate_naval_admiral_traits<'a>(
    active: Vec<String>,
    lookup: impl Fn(&str) -> Option<(&'a BTreeMap<String, f32>, &'a [String])>,
) -> NavalAdmiralTraitModifiers {
    let mut out = NavalAdmiralTraitModifiers { active, ..Default::default() };
    let mut bad_sums = BTreeSet::new();
    for name in &out.active {
        let Some((modifiers, unresolved)) = lookup(name) else {
            out.unknown_traits.push(name.clone());
            continue;
        };
        let mut applied = false;
        for (key, &value) in modifiers {
            if supported_admiral_trait_modifier(key) {
                if bad_sums.contains(key) {
                    continue;
                }
                let sum = out.modifiers.get(key).copied().unwrap_or(0.0) + value;
                if sum.is_finite() {
                    out.modifiers.insert(key.clone(), sum);
                    applied = true;
                } else {
                    out.modifiers.remove(key);
                    bad_sums.insert(key.clone());
                    out.unsupported.push(format!("sum.{key}"));
                }
            } else {
                out.unsupported.push(format!("{name}.{key}"));
            }
        }
        out.unsupported.extend(unresolved.iter().map(|key| format!("{name}.{key}")));
        if applied {
            out.applied_traits.push(name.clone());
        }
    }
    out.applied_traits.retain(|name| {
        lookup(name).is_some_and(|(modifiers, _)| {
            modifiers.keys().any(|key| supported_admiral_trait_modifier(key) && out.modifiers.contains_key(key))
        })
    });
    out.unsupported.sort();
    out.unsupported.dedup();
    out
}

#[cfg(test)]
#[path = "naval_admiral_unit_tests.rs"]
mod tests;
