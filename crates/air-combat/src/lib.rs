//! Air combat settlement: who flies, who shoots whom, and what is lost.
//!
//! `World::air_combat` (in `air_navy.rs`) gathers each air zone's participants
//! into `Force`s and calls `settle`, which is a pure function of its inputs:
//! all losses of a zone are computed from the same start-of-combat snapshot and
//! applied afterwards, so no side gains from the order it is processed in.
//! See `docs/air.md#air-combat` for the rules and which parts come from the game's
//! files (`NAir` defines, plane stats) and which are engine approximations.
// Retain the original indexed settlement order and callback API shape.
#![allow(clippy::needless_range_loop, clippy::too_many_arguments, clippy::type_complexity)]

use aoww_types::rng::{self, Stream};
use std::collections::BTreeMap;

/// The four aircraft attributes consumed by combat settlement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirStats {
    pub attack: f32,
    pub defence: f32,
    pub agility: f32,
    pub speed: f32,
}
impl AirStats {
    /// Neutral synthetic aircraft attributes when no model is available.
    pub const NEUTRAL: AirStats = AirStats { attack: 1.0, defence: 1.0, agility: 1.0, speed: 1.0 };
}

/// Explicit air-combat parameters provided by the calling simulation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub air_combat_final_damage_planes: f32,
    pub air_combat_final_damage_scale: f32,
    pub air_combat_final_damage_planes_factor: f32,
    pub air_disruption_factor_carrier: f32,
    pub air_disruption_factor: f32,
    pub air_disruption_agility_factor: f32,
    pub air_disruption_attack_factor: f32,
    pub air_disruption_speed_factor: f32,
    pub air_disruption_detection_factor: f32,
    pub air_escort_factor: f32,
    pub air_escort_speed_factor: f32,
    pub air_escort_agility_factor: f32,
    pub air_escort_attack_factor: f32,
    pub air_disruption_defence_defence_factor: f32,
    pub air_disruption_defence_attack_factor: f32,
    pub air_disruption_defence_speed_factor: f32,
    pub air_multiplane_cap: f32,
    pub air_better_agility_damage_reduction: f32,
    pub air_biggest_agility_diff: f32,
    pub air_better_speed_damage_increase: f32,
    pub air_biggest_speed_diff: f32,
    pub air_top_speed_damage_bonus: f32,
    pub air_wing_max_stats_speed: f32,
    pub air_plane_hp_per_defence: f32,
    pub air_hours_delay_after_combat: f32,
    pub air_damage_stats_mult: f32,
    pub air_damage_scale: f32,
}

/// Engine rule (docs/air.md#cas-loss-model): the final-damage cap bounds the permanent losses a
/// completely disrupted strike group has already earned, at
/// `planes × AIR_COMBAT_FINAL_DAMAGE_SCALE × min(1, planes / _PLANES)^_PLANES_FACTOR × combats`.
/// It adds no kills and keeps the fractional expectation for the stochastic rounding.
/// `combats` is the day's window count.
pub fn final_damage_expected(owed: f64, planes: u32, completion: f64, combats: f64, d: &Rules) -> f64 {
    if planes == 0 {
        return 0.0;
    }
    if !completion.is_finite() || completion > 1e-9 {
        return owed;
    }
    let threshold = d.air_combat_final_damage_planes as f64;
    let ratio = if threshold > 0.0 { (planes as f64 / threshold).min(1.0) } else { 1.0 };
    let cap = planes as f64 * d.air_combat_final_damage_scale as f64 * ratio.powf(d.air_combat_final_damage_planes_factor as f64) * combats;
    owed.min(cap.max(0.0))
}

#[cfg(any(test, feature = "test-support"))]
fn force_groups(forces: &[Force]) -> Vec<SideGroups> {
    forces
        .iter()
        .map(|f| SideGroups {
            owner: f.owner,
            groups: vec![
                ModelGroup { role: GroupRole::AirSuperiority, planes: f.fighters_as, stats: f.stats[FIGHTER] },
                ModelGroup { role: GroupRole::Interception, planes: f.fighters_int, stats: f.stats[FIGHTER] },
                ModelGroup { role: GroupRole::CloseAirSupport, planes: f.cas, stats: f.stats[CAS] },
                ModelGroup { role: GroupRole::Bomber, planes: f.bombers, stats: f.stats[BOMBER] },
            ],
        })
        .collect()
}

/// Public Air combat components, evaluated on actual participating batches.
/// The caller owns encounter allocation and the original mission window.
pub fn disruption_attack_power(planes: f64, stats: &AirStats, detection: f64, carrier: bool, d: &Rules) -> f64 {
    let carrier = if carrier { d.air_disruption_factor_carrier } else { d.air_disruption_factor } as f64;
    planes.max(0.0)
        * (1.0 + stats.agility.max(0.0) as f64 * d.air_disruption_agility_factor as f64)
        * (1.0 + stats.attack.max(0.0) as f64 * d.air_disruption_attack_factor as f64)
        * (1.0 + stats.speed.max(0.0) as f64 / 800.0 * d.air_disruption_speed_factor as f64)
        * (1.0 + detection.clamp(0.0, 1.0) * d.air_disruption_detection_factor as f64)
        * carrier
}
pub fn disruption_escort_power(planes: f64, stats: &AirStats, d: &Rules) -> f64 {
    planes.max(0.0)
        * d.air_escort_factor as f64
        * (1.0 + stats.speed.max(0.0) as f64 / 800.0 * d.air_escort_speed_factor as f64)
        * (1.0 + stats.agility.max(0.0) as f64 / 100.0 * d.air_escort_agility_factor as f64)
        * (1.0 + stats.attack.max(0.0) as f64 / 100.0 * d.air_escort_attack_factor as f64)
}
/// Remaining disruption reduces mission completion, never aircraft inventory.
/// Public formula: 1 - sqrt(disruption / (10*n*(1+defence)*(1+attack)*(1+speed))).
pub fn disruption_damage_factor(disruption: f64, planes: f64, stats: &AirStats, d: &Rules) -> f64 {
    if planes <= 0.0 {
        return 0.0;
    }
    let resistance = 10.0
        * planes
        * (1.0 + stats.defence.max(0.0) as f64 / 100.0 * d.air_disruption_defence_defence_factor as f64)
        * (1.0 + stats.attack.max(0.0) as f64 / 100.0 * d.air_disruption_defence_attack_factor as f64)
        * (1.0 + stats.speed.max(0.0) as f64 / 800.0 * d.air_disruption_defence_speed_factor as f64);
    (1.0 - (disruption.max(0.0) / resistance).sqrt()).clamp(0.0, 1.0)
}

/// One mission window over real model groups. The output is a completion
/// fraction, independent of the separately settled permanent loss vector.
pub fn mission_disruption(
    sides: &[SideGroups],
    d: &Rules,
    carrier: bool,
    at_war: impl Fn(u16, u16) -> bool,
    allied: impl Fn(u16, u16) -> bool,
    detection: impl Fn(u16) -> f64,
) -> BTreeMap<(u16, usize), f64> {
    mission_disruption_impl(sides, d, carrier, &at_war, &allied, &detection)
}

fn mission_disruption_impl(
    sides: &[SideGroups],
    d: &Rules,
    carrier: bool,
    at_war: &dyn Fn(u16, u16) -> bool,
    allied: &dyn Fn(u16, u16) -> bool,
    detection: &dyn Fn(u16) -> f64,
) -> BTreeMap<(u16, usize), f64> {
    let strike = |side: &SideGroups| {
        side.groups
            .iter()
            .filter(|g| matches!(g.role, GroupRole::CloseAirSupport | GroupRole::Bomber))
            .map(|g| g.planes as f64)
            .sum::<f64>()
    };
    let mut result = BTreeMap::new();
    let mut ordered = sides.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|side| side.owner);
    for receiver in &ordered {
        let planes = strike(receiver);
        if planes <= 0.0 {
            continue;
        }
        let mut budget = planes * d.air_multiplane_cap.max(0.0) as f64;
        let mut disruption = 0.0;
        for enemy in ordered.iter().filter(|side| at_war(receiver.owner, side.owner)) {
            let targets = sides.iter().filter(|side| at_war(enemy.owner, side.owner)).map(strike).sum::<f64>();
            if targets <= 0.0 {
                continue;
            }
            let detect = detection(enemy.owner).clamp(0.0, 1.0);
            for group in enemy.groups.iter().filter(|g| matches!(g.role, GroupRole::AirSuperiority | GroupRole::Interception)) {
                let n = (group.planes as f64 * planes / targets * detect).min(budget);
                budget -= n;
                disruption += disruption_attack_power(n, &group.stats, detect, carrier, d);
            }
        }
        let friendly_targets = sides.iter().filter(|side| allied(receiver.owner, side.owner)).map(strike).sum::<f64>().max(planes);
        let mut protection = 0.0;
        for escort in ordered.iter().filter(|side| {
            allied(receiver.owner, side.owner)
                && sides.iter().any(|enemy| at_war(receiver.owner, enemy.owner) && at_war(side.owner, enemy.owner))
        }) {
            for group in escort.groups.iter().filter(|g| g.role == GroupRole::AirSuperiority) {
                let n = group.planes as f64 * planes / friendly_targets;
                protection += disruption_escort_power(n, &group.stats, d);
            }
        }
        let remaining = (disruption - protection).max(0.0);
        for (i, group) in
            receiver.groups.iter().enumerate().filter(|(_, g)| matches!(g.role, GroupRole::CloseAirSupport | GroupRole::Bomber))
        {
            result.insert(
                (receiver.owner, i),
                disruption_damage_factor(remaining * group.planes as f64 / planes, group.planes as f64, &group.stats, d),
            );
        }
    }
    result
}

/// Index into `Force::stats`.
pub const FIGHTER: usize = 0;
pub const CAS: usize = 1;
pub const BOMBER: usize = 2;

/// One country's sortie planes in one zone. Counts are *effective* planes
/// (physical count scaled by mission efficiency, see `sortie_planes`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Force {
    pub owner: u16,
    /// Fighters on air superiority: they escort the country's own strike planes first.
    pub fighters_as: u32,
    /// Fighters on interception: they never escort.
    pub fighters_int: u32,
    pub cas: u32,
    pub bombers: u32,
    /// Representative model stats: fighter, CAS, strategic bomber.
    pub stats: [AirStats; 3],
}

impl Force {
    // Sums are u64 so that no combination of counts can overflow.
    pub fn fighters(&self) -> u64 {
        self.fighters_as as u64 + self.fighters_int as u64
    }
    pub fn strike(&self) -> u64 {
        self.cas as u64 + self.bombers as u64
    }
    pub fn total(&self) -> u64 {
        self.fighters() + self.strike()
    }
}

/// Planes lost by one country in one zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Losses {
    pub owner: u16,
    pub fighters: u32,
    pub cas: u32,
    pub bombers: u32,
}

/// The planes of a wing that fly: its count scaled by mission efficiency,
/// rounded down (an integer product, so every system reads the same number).
pub fn sortie_planes(count: u32, mission_efficiency: u8) -> u32 {
    cast::u64_low_u32(count as u64 * mission_efficiency as u64 / 100)
}

/// Escort planes assigned to cover `strike` planes: one escort covers
/// `NAir.ESCORT_FACTOR` strike planes, and only air-superiority fighters escort.
pub fn escorts_assigned(f: &Force, d: &Rules) -> u32 {
    if d.air_escort_factor <= 0.0 || f.strike() == 0 {
        return 0;
    }
    let need = cast::f64_to_u64((f.strike() as f64 / d.air_escort_factor as f64).ceil());
    // At most `fighters_as`, so it always fits.
    u32::try_from(need.min(f.fighters_as as u64)).unwrap_or(u32::MAX)
}

/// Share of the strike planes covered by escorts, 0..=1.
pub fn escort_cover(f: &Force, d: &Rules) -> f64 {
    if f.strike() == 0 {
        return 0.0;
    }
    (escorts_assigned(f, d) as f64 * d.air_escort_factor as f64 / f.strike() as f64).clamp(0.0, 1.0)
}

/// Damage multiplier for the attacker being faster than its target.
/// `NAir`: the bonus is `(min(ratio, BIGGEST_SPEED_FACTOR_DIFF) - 1) * COMBAT_BETTER_SPEED_DAMAGE_INCREASE`.
/// The wiki's air-to-air damage: base damage − agility mitigation + bonus from relative speed +
/// bonus from absolute speed, as a factor on the base damage:
/// - agility mitigation `COMBAT_BETTER_AGILITY_DAMAGE_REDUCTION` (0.45) × max(min(defender agility ÷
///   attacker agility, `BIGGEST_AGILITY_FACTOR_DIFF` 4) − 1, 0);
/// - relative speed `COMBAT_BETTER_SPEED_DAMAGE_INCREASE` (0.65) × max(min(attacker speed ÷
///   defender speed, `BIGGEST_SPEED_FACTOR_DIFF` 3.5) − 1, 0);
/// - absolute speed, when the attacker is faster, `TOP_SPEED_DAMAGE_BONUS_FACTOR` (0.025) ×
///   min(attacker speed, `AIR_WING_MAX_STATS_SPEED`) ÷ 100 km/h.
pub fn damage_factor(attacker: &AirStats, target: &AirStats, d: &Rules) -> f64 {
    let agility = if target.agility > attacker.agility {
        let ratio = if attacker.agility <= 0.0 { f64::INFINITY } else { target.agility as f64 / attacker.agility as f64 };
        d.air_better_agility_damage_reduction as f64 * (ratio.min(d.air_biggest_agility_diff as f64) - 1.0).max(0.0)
    } else {
        0.0
    };
    let (relative, absolute) = if target.speed > 0.0 && attacker.speed > target.speed {
        let ratio = attacker.speed as f64 / target.speed as f64;
        (
            d.air_better_speed_damage_increase as f64 * (ratio.min(d.air_biggest_speed_diff as f64) - 1.0).max(0.0),
            d.air_top_speed_damage_bonus as f64 * (attacker.speed as f64).min(d.air_wing_max_stats_speed as f64) / 100.0,
        )
    } else {
        (0.0, 0.0)
    };
    (1.0 - agility + relative + absolute).max(0.0)
}

/// Planes destroyed by `damage` against planes of `defence`: the wiki's damage × 0.01 ÷ air
/// defense (`air_plane_hp_per_defence` is the 100 behind that 0.01), at least 0.001 a combat.
pub fn planes_destroyed(damage: f64, defence: f32, d: &Rules) -> f64 {
    if damage.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return 0.0;
    }
    (damage / (defence.max(0.1) as f64 * d.air_plane_hp_per_defence as f64)).max(0.001)
}

/// Deterministic value in [0, 1) from the day, zone, country and group:
/// it dithers the rounding of a fractional loss, so small fleets lose planes at
/// the right average rate without any stored remainder.
pub fn dither(day: u32, zone: u16, owner: u16, group: u8) -> f64 {
    rng::unit(Stream::AirCombatDither, &[0, u64::from(day), u64::from(zone), u64::from(owner), u64::from(group)])
}

/// All absolute-hour bits enter the hourly stream; no u32 saturation at long dates.
pub fn dither_hour(hour: u64, zone: u16, owner: u16, group: u8) -> f64 {
    rng::unit(Stream::AirCombatDither, &[1, hour, u64::from(zone), u64::from(owner), u64::from(group)])
}

/// The rounding dither of one loss bucket (0..4): hourly settlement keys the
/// absolute hour, daily settlement the day (`key` came from a `u32` day there).
fn group_dither(hourly: bool, key: u64, zone: u16, owner: u16, bucket: usize) -> f64 {
    // Buckets are 0..4, so they always fit in `u8`.
    let bucket = u8::try_from(bucket).unwrap_or(u8::MAX);
    if hourly { dither_hour(key, zone, owner, bucket) } else { dither(cast::u64_low_u32(key), zone, owner, bucket) }
}

/// Target groups of a side, in fixed order: free fighters, escorts, CAS, bombers.
/// Weights add up to the side's planes: escorts also draw the share of fire
/// that was aimed at the strike planes they cover.
fn target_weights(f: &Force, d: &Rules) -> [f64; 4] {
    let escorts = escorts_assigned(f, d);
    let cover = escort_cover(f, d);
    [
        (f.fighters() - escorts as u64) as f64,
        escorts as f64 + f.strike() as f64 * cover,
        f.cas as f64 * (1.0 - cover),
        f.bombers as f64 * (1.0 - cover),
    ]
}

/// Settles one zone. `forces` are in owner order; `at_war` tells whether two
/// owners are enemies (alive and at war). Returns the losses of every force that lost planes.
#[cfg(any(test, feature = "test-support"))]
pub fn settle(zone: u16, day: u32, forces: &[Force], at_war: impl Fn(u16, u16) -> bool, d: &Rules) -> Vec<Losses> {
    settle_with_detection(zone, day, forces, at_war, d, |_| 1.0)
}

/// Detection changes how many planes engage, without shrinking physical
/// formations, escort assignment, target weights or the loss caps twice.
#[cfg(any(test, feature = "test-support"))]
pub fn settle_with_detection(
    zone: u16,
    day: u32,
    forces: &[Force],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
) -> Vec<Losses> {
    let completion = mission_disruption(&force_groups(forces), d, false, &at_war, |a, b| a == b, &detected);
    settle_with_completion(zone, day, forces, at_war, d, detected, &completion, |_, _| 1.0)
}

pub fn settle_with_completion(
    zone: u16,
    day: u32,
    forces: &[Force],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<Losses> {
    settle_rounds_with_detection(
        zone,
        day as u64,
        forces,
        &at_war,
        d,
        &detected,
        &reach,
        24.0 / (2.0 * d.air_hours_delay_after_combat as f64).max(1.0),
        false,
        completion,
    )
}
pub fn settle_one_with_completion(
    zone: u16,
    hour: u64,
    forces: &[Force],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<Losses> {
    settle_rounds_with_detection(zone, hour, forces, &at_war, d, &detected, &reach, 1.0, true, completion)
}
fn settle_rounds_with_detection(
    zone: u16,
    key: u64,
    forces: &[Force],
    at_war: &dyn Fn(u16, u16) -> bool,
    d: &Rules,
    detected: &dyn Fn(u16) -> f64,
    reach: &dyn Fn(u16, u16) -> f64,
    combats: f64,
    hourly: bool,
    completion: &BTreeMap<(u16, usize), f64>,
) -> Vec<Losses> {
    // Fractional losses per (force, group): free fighters, escorts, CAS, bombers.
    let mut owed = vec![[0f64; 4]; forces.len()];
    for (x, fx) in forces.iter().enumerate() {
        if fx.total() == 0 {
            continue;
        }
        // The enemies X fights here: at war, present, and at least one of the two has fighters.
        let enemies: Vec<(usize, &Force)> = forces
            .iter()
            .enumerate()
            .filter(|(y, fy)| *y != x && fy.total() > 0 && at_war(fx.owner, fy.owner) && (fx.fighters() > 0 || fy.fighters() > 0))
            .collect();
        // Engine rule: only the planes over the area both sides reach fight;
        // `reach(a, b)` is the share of a's reachable area that b also reaches.
        let faced: f64 = enemies.iter().map(|&(_, fy)| fy.total() as f64 * reach(fy.owner, fx.owner)).sum();
        if faced <= 0.0 {
            continue;
        }
        let scale = d.air_damage_stats_mult as f64 * d.air_damage_scale as f64 * combats;
        let attackers = [(fx.fighters(), fx.stats[FIGHTER]), (fx.cas as u64, fx.stats[CAS]), (fx.bombers as u64, fx.stats[BOMBER])];
        for &(y, fy) in &enemies {
            // X aims at each enemy in proportion to its planes; `COMBAT_MULTIPLANE_CAP`
            // caps its attackers per detected enemy plane, as a ratio.
            let (rx, ry) = (reach(fx.owner, fy.owner), reach(fy.owner, fx.owner));
            let share = fy.total() as f64 * ry / faced;
            let firing = fx.total() as f64 * rx * share;
            if firing <= 0.0 {
                continue;
            }
            // The wiki: "the number of friendly planes that can attack is at most 3x the number of
            // detected enemy planes" (`COMBAT_MULTIPLANE_CAP`).
            let visible = fy.total() as f64 * ry * detected(fx.owner).clamp(0.0, 1.0);
            let cap = (d.air_multiplane_cap as f64 * visible / firing).min(1.0);
            let weights = target_weights(fy, d);
            let total_w: f64 = weights.iter().sum();
            if total_w <= 0.0 {
                continue;
            }
            let target_stats = [fy.stats[FIGHTER], fy.stats[FIGHTER], fy.stats[CAS], fy.stats[BOMBER]];
            // `owed` has one entry per force, so `y` is always in range.
            let Some(owed_y) = owed.get_mut(y) else { continue };
            for (n, att) in attackers {
                if n == 0 || att.attack <= 0.0 {
                    continue;
                }
                let base = n as f64 * rx * share * cap * att.attack as f64 * scale;
                for ((&weight, t), slot) in weights.iter().zip(&target_stats).zip(owed_y.iter_mut()) {
                    if weight <= 0.0 {
                        continue;
                    }
                    let damage = base * (weight / total_w) * damage_factor(&att, t, d);
                    *slot += planes_destroyed(damage, t.defence, d);
                }
            }
        }
    }
    let mut out = Vec::new();
    for (f, owed_f) in forces.iter().zip(&owed) {
        let escorts = escorts_assigned(f, d);
        let sizes = [f.fighters() - escorts as u64, escorts as u64, f.cas as u64, f.bombers as u64];
        let mut lost = [0u32; 4];
        for (g, ((&size, &owed_g), lost_g)) in sizes.iter().zip(owed_f).zip(lost.iter_mut()).enumerate() {
            if size == 0 || owed_g <= 0.0 {
                continue;
            }
            let expected = if g >= 2 {
                final_damage_expected(
                    owed_g,
                    // Buckets 2 and 3 are `cas` and `bombers`, both `u32`.
                    u32::try_from(size).unwrap_or(u32::MAX),
                    completion.get(&(f.owner, g)).copied().unwrap_or(1.0),
                    combats,
                    d,
                )
            } else {
                owed_g
            };
            let q = (expected + group_dither(hourly, key, zone, f.owner, g)).floor();
            *lost_g = cast::f64_to_u32(q.clamp(0.0, size.min(u32::MAX as u64) as f64));
        }
        let l = Losses { owner: f.owner, fighters: lost[0].saturating_add(lost[1]), cas: lost[2], bombers: lost[3] };
        if l.fighters > 0 || l.cas > 0 || l.bombers > 0 {
            out.push(l);
        }
    }
    out
}

/// Splits `n` (at most the total) over `sizes` in proportion, by largest
/// remainder; equal remainders go to the lower key. No part exceeds its size.
pub fn proportional_split(n: u32, sizes: &[u32], keys: &[u32]) -> Vec<u32> {
    let total: u64 = sizes.iter().map(|&s| s as u64).sum();
    let n = (n as u64).min(total);
    if total == 0 || n == 0 {
        return vec![0; sizes.len()];
    }
    // `n <= total`, so each part is at most its size and fits in `u32`.
    let mut out: Vec<u32> = sizes.iter().map(|&s| u32::try_from(s as u64 * n / total).unwrap_or(u32::MAX)).collect();
    let mut left = n - out.iter().map(|&x| x as u64).sum::<u64>();
    // Stable sort of indices by (largest remainder, key), as before.
    let mut order: Vec<(std::cmp::Reverse<u64>, Option<u32>, usize)> =
        sizes.iter().enumerate().map(|(i, &s)| (std::cmp::Reverse(s as u64 * n % total), keys.get(i).copied(), i)).collect();
    order.sort_by_key(|&(remainder, key, _)| (remainder, key));
    for (_, _, i) in order {
        if left == 0 {
            break;
        }
        let (Some(part), Some(&size)) = (out.get_mut(i), sizes.get(i)) else { continue };
        if *part < size {
            *part += 1;
            left -= 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Per-model settlement (aircraft service runtime)
// ---------------------------------------------------------------------------

/// Combat role of one model group in the generalized settlement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupRole {
    AirSuperiority,
    Interception,
    CloseAirSupport,
    Bomber,
}

/// One model's sortie group on one side: `planes` *effective*
/// (efficiency-scaled) planes of one model — or of a wing's anonymous batch —
/// flying `role`, with the model's own attributes. Built from
/// `aircraft_service_runtime::SortieBatch` at the integration site.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelGroup {
    pub role: GroupRole,
    pub planes: u32,
    pub stats: AirStats,
}

/// One side's sortie groups: every group the side's flying wings sent up,
/// one per (wing, model) batch, in any stable order (air-superiority groups
/// are drawn for escort duty in this order).
#[derive(Clone, Debug, Default)]
pub struct SideGroups {
    pub owner: u16,
    pub groups: Vec<ModelGroup>,
}

/// Losses of one side: one count per input group, in input order, so the
/// caller can write each loss back to the batch that flew.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupLosses {
    pub owner: u16,
    pub losses: Vec<u32>,
}

/// Settles one zone from per-model groups — the generalized `settle`: every
/// group keeps its own attributes for target allocation and damage (no
/// averaging of mixed models into one representative), while the target
/// weights, escort rules, multiplane cap, speed and agility factors, and the
/// simultaneous start-of-combat snapshot are exactly the settlement of
/// `docs/air.md#air-combat`. Losses are returned for *every* side, aligned with
/// its input groups (0 = untouched).
///
/// Differences from `settle` with one group per role, both documented engine
/// approximations: escorts are drawn from air-superiority groups in input
/// order until the requirement is filled (identical totals when there is one
/// such group), and losses are floored per group rather than per side-bucket,
/// so single-day integers can differ by a plane while the continuous losses
/// and their mean stay the same.
#[cfg(any(test, feature = "test-support"))]
pub fn settle_groups(zone: u16, day: u32, sides: &[SideGroups], at_war: impl Fn(u16, u16) -> bool, d: &Rules) -> Vec<GroupLosses> {
    settle_groups_with_detection(zone, day, sides, at_war, d, |_| 1.0)
}

#[cfg(any(test, feature = "test-support"))]
pub fn settle_groups_with_detection(
    zone: u16,
    day: u32,
    sides: &[SideGroups],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
) -> Vec<GroupLosses> {
    let completion = mission_disruption(sides, d, false, &at_war, |a, b| a == b, &detected);
    settle_groups_with_completion(zone, day, sides, at_war, d, detected, &completion, |_, _| 1.0)
}
#[cfg(any(test, feature = "test-support"))]
pub fn settle_groups_one_with_detection(
    zone: u16,
    hour: u64,
    sides: &[SideGroups],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
) -> Vec<GroupLosses> {
    let completion = mission_disruption(sides, d, false, &at_war, |a, b| a == b, &detected);
    settle_groups_one_with_completion(zone, hour, sides, at_war, d, detected, &completion, |_, _| 1.0)
}
pub fn settle_groups_with_completion(
    zone: u16,
    day: u32,
    sides: &[SideGroups],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<GroupLosses> {
    settle_group_rounds_with_detection(
        zone,
        day as u64,
        sides,
        &at_war,
        d,
        &detected,
        &reach,
        24.0 / (2.0 * d.air_hours_delay_after_combat as f64).max(1.0),
        false,
        completion,
    )
}
pub fn settle_groups_one_with_completion(
    zone: u16,
    hour: u64,
    sides: &[SideGroups],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Rules,
    detected: impl Fn(u16) -> f64,
    completion: &BTreeMap<(u16, usize), f64>,
    reach: impl Fn(u16, u16) -> f64,
) -> Vec<GroupLosses> {
    settle_group_rounds_with_detection(zone, hour, sides, &at_war, d, &detected, &reach, 1.0, true, completion)
}
fn settle_group_rounds_with_detection(
    zone: u16,
    key: u64,
    sides: &[SideGroups],
    at_war: &dyn Fn(u16, u16) -> bool,
    d: &Rules,
    detected: &dyn Fn(u16) -> f64,
    reach: &dyn Fn(u16, u16) -> f64,
    combats: f64,
    hourly: bool,
    completion: &BTreeMap<(u16, usize), f64>,
) -> Vec<GroupLosses> {
    let has_fighters = |i: usize| {
        sides
            .get(i)
            .is_some_and(|s| s.groups.iter().any(|g| matches!(g.role, GroupRole::AirSuperiority | GroupRole::Interception) && g.planes > 0))
    };
    let total: Vec<u64> = sides.iter().map(|s| s.groups.iter().map(|g| g.planes as u64).sum()).collect();
    let strike: Vec<u64> = sides
        .iter()
        .map(|s| {
            s.groups.iter().filter(|g| matches!(g.role, GroupRole::CloseAirSupport | GroupRole::Bomber)).map(|g| g.planes as u64).sum()
        })
        .collect();
    // Escorts drawn per air-superiority group, in group order, and the share
    // of the strike planes they cover (`escorts_assigned` / `escort_cover`,
    // split across groups).
    let mut drawn: Vec<Vec<u32>> = Vec::with_capacity(sides.len());
    let mut drawn_total = vec![0u32; sides.len()];
    let mut cover = vec![0.0f64; sides.len()];
    for (((s, &strike_i), drawn_total_i), cover_i) in sides.iter().zip(&strike).zip(drawn_total.iter_mut()).zip(cover.iter_mut()) {
        let mut need: u32 = if d.air_escort_factor > 0.0 && strike_i > 0 {
            u32::try_from(cast::f64_to_u64((strike_i as f64 / d.air_escort_factor as f64).ceil()).min(u32::MAX as u64)).unwrap_or(u32::MAX)
        } else {
            0
        };
        let mut here = vec![0u32; s.groups.len()];
        for (group, here_g) in s.groups.iter().zip(here.iter_mut()) {
            if need == 0 {
                break;
            }
            if group.role == GroupRole::AirSuperiority {
                let take = need.min(group.planes);
                *here_g = take;
                *drawn_total_i += take;
                need -= take;
            }
        }
        *cover_i = if strike_i > 0 { (*drawn_total_i as f64 * d.air_escort_factor as f64 / strike_i as f64).clamp(0.0, 1.0) } else { 0.0 };
        drawn.push(here);
    }
    // Per-side plane totals of the four target buckets: free fighters,
    // escorts, CAS, bombers (the buckets of `target_weights`).
    let mut free = vec![0u64; sides.len()];
    let mut cas = vec![0u64; sides.len()];
    let mut bom = vec![0u64; sides.len()];
    for ((((s, drawn_i), free_i), cas_i), bom_i) in sides.iter().zip(&drawn).zip(free.iter_mut()).zip(cas.iter_mut()).zip(bom.iter_mut()) {
        for (group, &drawn_g) in s.groups.iter().zip(drawn_i) {
            match group.role {
                GroupRole::AirSuperiority => *free_i += (group.planes - drawn_g) as u64,
                GroupRole::Interception => *free_i += group.planes as u64,
                GroupRole::CloseAirSupport => *cas_i += group.planes as u64,
                GroupRole::Bomber => *bom_i += group.planes as u64,
            }
        }
    }
    // Fire weights per bucket: escorts also draw the covered share of the
    // strike planes' fire, so a covered strike plane's share hits its escort.
    let weights: Vec<[f64; 4]> = free
        .iter()
        .zip(&drawn_total)
        .zip(&strike)
        .zip(&cover)
        .zip(cas.iter().zip(&bom))
        .map(|((((&free_i, &drawn_i), &strike_i), &cover_i), (&cas_i, &bom_i))| {
            [free_i as f64, drawn_i as f64 + strike_i as f64 * cover_i, cas_i as f64 * (1.0 - cover_i), bom_i as f64 * (1.0 - cover_i)]
        })
        .collect();
    // Fractional losses per (side, group, bucket).
    let mut owed: Vec<Vec<[f64; 4]>> = sides.iter().map(|s| vec![[0.0; 4]; s.groups.len()]).collect();
    let scale = d.air_damage_stats_mult as f64 * d.air_damage_scale as f64 * combats;
    for (x, (fx, &total_x)) in sides.iter().zip(&total).enumerate() {
        if total_x == 0 {
            continue;
        }
        let enemies: Vec<(usize, &SideGroups, u64)> = sides
            .iter()
            .zip(&total)
            .enumerate()
            .filter(|&(y, (fy, &total_y))| y != x && total_y > 0 && at_war(fx.owner, fy.owner) && (has_fighters(x) || has_fighters(y)))
            .map(|(y, (fy, &total_y))| (y, fy, total_y))
            .collect();
        let faced: f64 = enemies.iter().map(|&(_, fy, total_y)| total_y as f64 * reach(fy.owner, fx.owner)).sum();
        if faced <= 0.0 {
            continue;
        }
        for g in fx.groups.iter() {
            if g.planes == 0 || g.stats.attack <= 0.0 {
                continue;
            }
            for &(y, fy, total_y) in &enemies {
                // Every per-side vector has one entry per side, so these lookups always succeed.
                let (Some(weights_y), Some(drawn_y), Some(&free_y), Some(&drawn_total_y), Some(&cas_y), Some(&bom_y), Some(owed_y)) =
                    (weights.get(y), drawn.get(y), free.get(y), drawn_total.get(y), cas.get(y), bom.get(y), owed.get_mut(y))
                else {
                    continue;
                };
                let (rx, ry) = (reach(fx.owner, fy.owner), reach(fy.owner, fx.owner));
                let share = total_y as f64 * ry / faced;
                let firing = total_x as f64 * rx * share;
                if firing <= 0.0 {
                    continue;
                }
                let visible = total_y as f64 * ry * detected(fx.owner).clamp(0.0, 1.0);
                let cap = (d.air_multiplane_cap as f64 * visible / firing).min(1.0);
                let base = g.planes as f64 * rx * share * cap * g.stats.attack as f64 * scale;
                let total_w: f64 = weights_y.iter().sum();
                if total_w <= 0.0 {
                    continue;
                }
                // Every target group takes the share of fire of each of its
                // buckets that its planes make up, against its own stats.
                for ((t, &drawn_t), owed_t) in fy.groups.iter().zip(drawn_y).zip(owed_y.iter_mut()) {
                    if t.planes == 0 {
                        continue;
                    }
                    // The group's buckets: (bucket, bucket plane total, the
                    // group's planes in it). An air-superiority group sits in
                    // the free-fighter and the escort bucket at once.
                    let parts = match t.role {
                        GroupRole::AirSuperiority => {
                            [(0usize, free_y, (t.planes - drawn_t) as u64), (1usize, drawn_total_y as u64, drawn_t as u64)]
                        }
                        GroupRole::Interception => [(0usize, free_y, t.planes as u64), (0usize, 0, 0)],
                        GroupRole::CloseAirSupport => [(2usize, cas_y, t.planes as u64), (2usize, 0, 0)],
                        GroupRole::Bomber => [(3usize, bom_y, t.planes as u64), (3usize, 0, 0)],
                    };
                    for &(bucket, bucket_planes, size) in &parts {
                        if size == 0 || bucket_planes == 0 {
                            continue;
                        }
                        let (Some(&bucket_weight), Some(slot)) = (weights_y.get(bucket), owed_t.get_mut(bucket)) else { continue };
                        if bucket_weight <= 0.0 {
                            continue;
                        }
                        let part = bucket_weight * size as f64 / bucket_planes as f64;
                        let damage = base * (part / total_w) * damage_factor(&g.stats, &t.stats, d);
                        *slot += planes_destroyed(damage, t.stats.defence, d);
                    }
                }
            }
        }
    }
    // Floor per group and bucket with the shared dither, clamped to the
    // bucket's planes; the buckets of a group partition its planes.
    let mut out = Vec::with_capacity(sides.len());
    for ((f, drawn_i), owed_i) in sides.iter().zip(&drawn).zip(&owed) {
        let mut losses = Vec::with_capacity(f.groups.len());
        for (gi, ((g, &drawn_g), owed_g)) in f.groups.iter().zip(drawn_i).zip(owed_i).enumerate() {
            let sizes: [u64; 4] = match g.role {
                GroupRole::AirSuperiority => [(g.planes - drawn_g) as u64, drawn_g as u64, 0, 0],
                GroupRole::Interception => [g.planes as u64, 0, 0, 0],
                GroupRole::CloseAirSupport => [0, 0, g.planes as u64, 0],
                GroupRole::Bomber => [0, 0, 0, g.planes as u64],
            };
            let mut lost = 0u64;
            for (bucket, (&size, &owed_b)) in sizes.iter().zip(owed_g).enumerate() {
                if size == 0 || owed_b <= 0.0 {
                    continue;
                }
                let expected = if matches!(g.role, GroupRole::CloseAirSupport | GroupRole::Bomber) {
                    final_damage_expected(owed_b, g.planes, completion.get(&(f.owner, gi)).copied().unwrap_or(1.0), combats, d)
                } else {
                    owed_b
                };
                let q = (expected + group_dither(hourly, key, zone, f.owner, bucket)).floor();
                lost += cast::f64_to_u64(q.clamp(0.0, size as f64));
            }
            losses.push(u32::try_from(lost.min(u32::MAX as u64)).unwrap_or(u32::MAX));
        }
        out.push(GroupLosses { owner: f.owner, losses });
    }
    out
}

/// Pure snapshot inputs for settling one logistics strike against a supply hub.
#[derive(Clone, Copy, Debug)]
pub struct LogisticsStrikeInputs {
    pub attack: f64,
    pub direct_disruption_factor: f32,
    pub disruption_scale: u32,
    pub has_node: bool,
    pub held_trucks: i64,
    pub truck_max: f64,
    pub truck_damage: f64,
    pub truck_infra_spill: f64,
    pub no_truck_disruption: f64,
    pub random_roll: f64,
    pub train_damage_factor: f32,
    pub air_logistics_train_damage_factor: f32,
}

/// Pure settled outcome of a single logistics strike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogisticsStrikeOutcome {
    pub direct_disruption: u32,
    pub extra_disruption: u32,
    pub truck_losses: i64,
    pub infra_spill: f64,
    pub train_damage_added: u64,
}

/// Settles supply-hub disruption, truck losses, infrastructure spill, and train damage for one logistics strike.
pub fn settle_logistics_strike(i: &LogisticsStrikeInputs) -> LogisticsStrikeOutcome {
    let mut direct_disruption = 0u32;
    let mut extra_disruption = 0u32;
    let mut truck_losses = 0i64;
    let mut infra_spill = 0.0f64;
    if i.has_node {
        direct_disruption = cast::f64_to_u32(
            (i.attack * i.direct_disruption_factor as f64 * i.disruption_scale as f64).round().clamp(0.0, u32::MAX as f64),
        );
        if i.held_trucks > 0 {
            let cap = (i.held_trucks as f64 * i.truck_max).floor().max(0.0);
            let expected = (i.attack * i.truck_damage).min(cap).max(0.0);
            truck_losses = cast::f64_to_i64((expected.floor() + if i.random_roll < expected.fract() { 1.0 } else { 0.0 }).min(cap));
            infra_spill = expected * i.truck_infra_spill;
        } else {
            extra_disruption =
                cast::f64_to_u32((i.attack * i.no_truck_disruption * i.disruption_scale as f64).round().clamp(0.0, u32::MAX as f64));
        }
    }
    let train_damage_added = cast::f64_to_u64(
        (i.attack * i.air_logistics_train_damage_factor as f64 * i.train_damage_factor as f64 * 1_000_000.0)
            .round()
            .clamp(0.0, u64::MAX as f64),
    );
    LogisticsStrikeOutcome { direct_disruption, extra_disruption, truck_losses, infra_spill, train_damage_added }
}

/// Computes sortie plane count for a batch subset of a wing (`eligible == None` uses aggregate `sortie_planes`).
pub fn aircraft_batch_sortie_planes(wing_count: u32, mission_efficiency: u8, count: u32, eligible: Option<u64>) -> u32 {
    let Some(eligible) = eligible else {
        return sortie_planes(count, mission_efficiency);
    };
    if eligible == 0 {
        return 0;
    }
    // At most `count`, so it always fits.
    u32::try_from((count as u128 * mission_efficiency as u128 * wing_count as u128 / (eligible as u128 * 100)).min(count as u128))
        .unwrap_or(u32::MAX)
}

/// Computes sortie stat scaling factor for a wing (`eligible == None` uses aggregate efficiency).
pub fn aircraft_sortie_stat_factor(wing_count: u32, mission_efficiency: u8, eligible: Option<u64>) -> f64 {
    let Some(eligible) = eligible else {
        return mission_efficiency as f64 / 100.0;
    };
    if eligible == 0 {
        return 0.0;
    }
    (mission_efficiency as f64 * wing_count as f64 / (100.0 * eligible as f64)).clamp(0.0, 1.0)
}

/// Clamps/normalizes a single batch's bombing or logistics payload stat.
pub fn aircraft_payload_stat(stat: f64, is_air_bombing: bool, max_bombing: f32) -> f64 {
    if !stat.is_finite() {
        return 0.0;
    }
    let stat = stat.max(0.0);
    if is_air_bombing { stat.min(max_bombing as f64) } else { stat }
}

/// Computes a carrier's active offensive sortie ratio based on battle duration and stance.
pub fn carrier_offensive_ratio(
    hour: u64,
    start: u64,
    selected_stance_hours: u32,
    selected_stance: Option<u8>,
    default_stance: u8,
    offensive_ratios: &[f32],
) -> f32 {
    let index =
        if hour.saturating_sub(start) < selected_stance_hours as u64 { selected_stance.unwrap_or(default_stance) } else { default_stance };
    offensive_ratios.get(index as usize).copied().unwrap_or(0.0)
}

/// Lossy numeric conversions with the exact semantics of `as`, named so that
/// each intentional truncation is visible at its call site. The crate keeps its
/// local helpers, so these mirror `aoww_types::cast` locally.
mod cast {
    /// `value as u32`: truncate toward zero, saturate at the bounds, NaN to 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn f64_to_u32(value: f64) -> u32 {
        value as u32
    }
    /// `value as u64`: truncate toward zero, saturate at the bounds, NaN to 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn f64_to_u64(value: f64) -> u64 {
        value as u64
    }
    /// `value as i64`: truncate toward zero, saturate at the bounds, NaN to 0.
    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn f64_to_i64(value: f64) -> i64 {
        value as i64
    }
    /// `value as u32`: the low 32 bits.
    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn u64_low_u32(value: u64) -> u32 {
        value as u32
    }
}

#[cfg(test)]
mod disruption_tests;
pub mod loss_witness;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;
