//! Core adaptation for pure air combat settlement.
use aoww_air_combat::AirStats;
use aoww_data::defines::Defines;
use aoww_world::types::{AirMission, AirWing, AirWingType};
use std::collections::BTreeMap;

pub use aoww_air_combat::FIGHTER;
pub use aoww_air_combat::{
    Force, GroupLosses, GroupRole, Losses, ModelGroup, SideGroups, dither, dither_hour, proportional_split, sortie_planes,
};

pub fn rules(d: &Defines) -> aoww_air_combat::Rules {
    aoww_air_combat::Rules {
        air_combat_final_damage_planes: d.air_combat_final_damage_planes,
        air_combat_final_damage_scale: d.air_combat_final_damage_scale,
        air_combat_final_damage_planes_factor: d.air_combat_final_damage_planes_factor,
        air_disruption_factor_carrier: d.air_disruption_factor_carrier,
        air_disruption_factor: d.air_disruption_factor,
        air_disruption_agility_factor: d.air_disruption_agility_factor,
        air_disruption_attack_factor: d.air_disruption_attack_factor,
        air_disruption_speed_factor: d.air_disruption_speed_factor,
        air_disruption_detection_factor: d.air_disruption_detection_factor,
        air_escort_factor: d.air_escort_factor,
        air_escort_speed_factor: d.air_escort_speed_factor,
        air_escort_agility_factor: d.air_escort_agility_factor,
        air_escort_attack_factor: d.air_escort_attack_factor,
        air_disruption_defence_defence_factor: d.air_disruption_defence_defence_factor,
        air_disruption_defence_attack_factor: d.air_disruption_defence_attack_factor,
        air_disruption_defence_speed_factor: d.air_disruption_defence_speed_factor,
        air_multiplane_cap: d.air_multiplane_cap,
        air_better_agility_damage_reduction: d.air_better_agility_damage_reduction,
        air_biggest_agility_diff: d.air_biggest_agility_diff,
        air_better_speed_damage_increase: d.air_better_speed_damage_increase,
        air_biggest_speed_diff: d.air_biggest_speed_diff,
        air_top_speed_damage_bonus: d.air_top_speed_damage_bonus,
        air_wing_max_stats_speed: d.air_wing_max_stats_speed,
        air_plane_hp_per_defence: d.air_plane_hp_per_defence,
        air_hours_delay_after_combat: d.air_hours_delay_after_combat,
        air_damage_stats_mult: d.air_damage_stats_mult,
        air_damage_scale: d.air_damage_scale,
    }
}

pub fn disruption_attack_power(planes: f64, stats: &AirStats, detection: f64, carrier: bool, d: &Defines) -> f64 {
    aoww_air_combat::disruption_attack_power(planes, stats, detection, carrier, &rules(d))
}

pub fn disruption_escort_power(planes: f64, stats: &AirStats, d: &Defines) -> f64 {
    aoww_air_combat::disruption_escort_power(planes, stats, &rules(d))
}

pub fn disruption_damage_factor(disruption: f64, planes: f64, stats: &AirStats, d: &Defines) -> f64 {
    aoww_air_combat::disruption_damage_factor(disruption, planes, stats, &rules(d))
}

pub fn mission_disruption(
    sides: &[SideGroups],
    d: &Defines,
    carrier: bool,
    at_war: impl Fn(u16, u16) -> bool,
    allied: impl Fn(u16, u16) -> bool,
    detection: impl Fn(u16) -> f64,
) -> BTreeMap<(u16, usize), f64> {
    aoww_air_combat::mission_disruption(sides, &rules(d), carrier, at_war, allied, detection)
}

pub fn escorts_assigned(f: &Force, d: &Defines) -> u32 {
    aoww_air_combat::escorts_assigned(f, &rules(d))
}

pub fn damage_factor(attacker: &AirStats, target: &AirStats, d: &Defines) -> f64 {
    aoww_air_combat::damage_factor(attacker, target, &rules(d))
}

pub fn settle_with_completion(
    zone: u16,
    day: u32,
    forces: &[Force],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Defines,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<Losses> {
    aoww_air_combat::settle_with_completion(zone, day, forces, at_war, &rules(d), detected, completion, reach)
}

pub fn settle_one_with_completion(
    zone: u16,
    hour: u64,
    forces: &[Force],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Defines,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<Losses> {
    aoww_air_combat::settle_one_with_completion(zone, hour, forces, at_war, &rules(d), detected, completion, reach)
}

pub fn settle_groups_with_completion(
    zone: u16,
    day: u32,
    sides: &[SideGroups],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Defines,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<GroupLosses> {
    aoww_air_combat::settle_groups_with_completion(zone, day, sides, at_war, &rules(d), detected, completion, reach)
}

pub fn settle_groups_one_with_completion(
    zone: u16,
    hour: u64,
    sides: &[SideGroups],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Defines,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<GroupLosses> {
    aoww_air_combat::settle_groups_one_with_completion(zone, hour, sides, at_war, &rules(d), detected, completion, reach)
}

/// Removes up to `n` planes from the wings that flew. Engine rule
/// (docs/air.md#air-loss-allocation): split in proportion to each wing's
/// sortie planes by largest remainder (ties to the lower wing id), never more
/// from a wing than its sortie planes.
pub fn take_sortie_planes<'a>(wings: impl Iterator<Item = &'a mut AirWing>, n: u32) {
    let mut wings: Vec<&mut AirWing> = wings.collect();
    let sorties: Vec<u32> = wings.iter().map(|w| sortie_planes(w.count, w.mission_efficiency)).collect();
    let ids: Vec<u32> = wings.iter().map(|w| w.id).collect();
    for (w, take) in wings.iter_mut().zip(proportional_split(n, &sorties, &ids)) {
        w.count -= take;
    }
}

/// The group role of a wing of `wing_type` flying `mission`: the same
/// eligibility rule `World::air_combat` applies (`combat_role` plus the
/// raiding strategic bombers). `None` = the wing does not fight here.
pub fn group_role(wing_type: AirWingType, mission: AirMission) -> Option<GroupRole> {
    match (wing_type, mission) {
        (AirWingType::Fighter, AirMission::AirSuperiority) => Some(GroupRole::AirSuperiority),
        (AirWingType::Fighter, AirMission::Interception) => Some(GroupRole::Interception),
        (AirWingType::CAS, AirMission::CloseAirSupport) => Some(GroupRole::CloseAirSupport),
        (AirWingType::Scout, AirMission::Recon | AirMission::NavalPatrol) => Some(GroupRole::Bomber),
        (AirWingType::StrategicBomber, AirMission::StrategicBombing | AirMission::LogisticsStrike) => Some(GroupRole::Bomber),
        _ => None,
    }
}
