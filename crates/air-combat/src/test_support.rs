//! Test-only fixture copied from the original Data Defines defaults.
//! Production Rules deliberately does not implement Default.
use crate::Rules;

pub fn default_rules() -> Rules {
    Rules {
        air_better_agility_damage_reduction: 0.45,
        air_better_speed_damage_increase: 0.65,
        air_biggest_agility_diff: 4.0,
        air_biggest_speed_diff: 3.5,
        air_combat_final_damage_planes: 50.0,
        air_combat_final_damage_planes_factor: 0.1,
        air_combat_final_damage_scale: 0.015,
        air_damage_scale: 1.0,
        air_damage_stats_mult: 0.2,
        air_disruption_agility_factor: 0.0,
        air_disruption_attack_factor: 0.0,
        air_disruption_defence_attack_factor: 0.5,
        air_disruption_defence_defence_factor: 0.5,
        air_disruption_defence_speed_factor: 1.0,
        air_disruption_detection_factor: 1.0,
        air_disruption_factor: 4.0,
        air_disruption_factor_carrier: 6.0,
        air_disruption_speed_factor: 1.0,
        air_escort_agility_factor: 1.0,
        air_escort_attack_factor: 1.0,
        air_escort_factor: 2.0,
        air_escort_speed_factor: 1.0,
        air_hours_delay_after_combat: 4.0,
        air_multiplane_cap: 3.0,
        air_plane_hp_per_defence: 100.0,
        air_top_speed_damage_bonus: 0.025,
        air_wing_max_stats_speed: 800.0,
    }
}
