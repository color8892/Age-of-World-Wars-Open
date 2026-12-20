use super::*;
use aoww_data::defines::{PositioningEffects, PositioningSide};
use aoww_save::{Bin, Saveable};
use aoww_types::cast::{f64_to_f32, f64_to_u32, f64_to_u64};
use std::collections::{BTreeMap, BTreeSet};

/// Per-ship combat clocks and fractional fire budget, sorted by ship ID in the engagement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShipEngagementState {
    pub ship: u64,
    pub visible_until: u32,
    pub hidden_after: u32,
    pub shot_work: [u64; 4],
    pub next_fire_hour: [u32; 4],
}

/// A live battle survives day boundaries, damage, save/load and ship-order changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavalEngagement {
    pub zone: u16,
    pub started_hour: u32,
    pub last_hour: Option<u32>,
    /// New-arrival positioning penalty in millionths of one full proportion.
    /// Integer storage preserves Eq and prevents repeated floating decay drift.
    pub positioning_join_work: [u32; 2],
    pub participants: [Vec<u64>; 2],
    pub ships: Vec<ShipEngagementState>,
}

const SHOT_WORK: u64 = 1_000_000;

impl NavalEngagement {
    /// Current surviving ships determine the native fleet-size term. Surface
    /// detection uses a stable-order mean, matching the fleet attribute rather
    /// than granting the same detection stat a second fleet-size multiplier.
    /// The native comments specify the difference term but not aggregation;
    /// this mean remains an explicit adapter choice.
    pub fn positioning(&self, sides: [&[CombatShip]; 2], d: &aoww_data::defines::Defines) -> [PositioningEffects; 2] {
        let input = sides.map(|side| {
            let mut live: Vec<_> = side.iter().filter(|s| s.hp > 0.0).collect();
            live.sort_by_key(|s| s.id);
            // Engine rule (docs/navy.md#carrier-positioning): each carrier's
            // ready planes, scaled down below CARRIER_PLANES_AMOUNT_FOR_POSITIONING.
            let planes = d.naval_position.carrier_planes.max(1.0) as f64;
            let carrier_strength = f64_to_f32(
                live.iter()
                    .filter(|s| s.is_carrier)
                    .map(|s| {
                        let n = s.carrier_planes as f64;
                        n * (n / planes).min(1.0)
                    })
                    .sum::<f64>(),
            );
            let bonus = f64_to_f32(live.iter().map(|s| s.positioning_bonus as f64).sum::<f64>() / live.len().max(1) as f64);
            PositioningSide {
                ships: aoww_types::cast::to_u32(live.len().min(u32::MAX as usize)),
                surface_detection: f64_to_f32(
                    live.iter().map(|s| s.stats.surface_detection.max(0.0) as f64).sum::<f64>() / live.len().max(1) as f64,
                ),
                joining_penalty: 0.0,
                carrier_strength,
                bonus,
            }
        });
        let input = [
            PositioningSide { joining_penalty: self.positioning_join_work[0] as f32 / 1_000_000.0, ..input[0] },
            PositioningSide { joining_penalty: self.positioning_join_work[1] as f32 / 1_000_000.0, ..input[1] },
        ];
        [d.naval_position.effects(input[0], input[1]), d.naval_position.effects(input[1], input[0])]
    }
    pub fn new(zone: u16, hour: u32, sides: [&[CombatShip]; 2]) -> Self {
        let mut state = Self { zone, started_hour: hour, ..Default::default() };
        for (participants, side) in state.participants.iter_mut().zip(sides) {
            *participants = side.iter().filter(|s| s.hp > 0.0).map(|s| s.id.0).collect();
            participants.sort_unstable();
            participants.dedup();
        }
        state
    }

    /// At least one survivor from both original coalitions must still participate.
    pub fn continues(&self, sides: [&[CombatShip]; 2], hour: u32) -> bool {
        hour >= self.started_hour
            // Each side against its own coalition and the other one (`participants[1 - index]`).
            && sides.iter().zip(&self.participants).zip(self.participants.iter().rev()).all(|((side, own), other)| {
                side.iter().any(|s| s.hp > 0.0 && own.binary_search(&s.id.0).is_ok())
                    && side.iter().all(|s| other.binary_search(&s.id.0).is_err())
            })
    }

    pub fn can_fire(ship: &CombatShip, elapsed: u32, d: &aoww_data::defines::Defines) -> bool {
        let activation = if ship.is_carrier {
            d.naval_carrier_activate_hours
        } else if matches!(ship.role, ShipRole::Capital | ShipRole::Submarine) {
            d.naval_capital_activate_hours
        } else {
            d.naval_all_activate_hours
        };
        elapsed >= activation
    }

    /// Executes an actual hour over the current HP snapshots. Weapons have persisted
    /// cooldown clocks; attack-to-shots and damage composition remain estimates.
    /// Both sides fire before that hour's losses settle, rather than before the whole day's loss.
    pub fn step(
        &mut self,
        hour: u32,
        sides: [&[CombatShip]; 2],
        d: &aoww_data::defines::Defines,
        rules: &BattleRules,
        seed: u64,
    ) -> Option<BattleReport> {
        let empty = BTreeSet::new();
        self.step_with_observations(hour, sides, d, rules, seed, [&empty, &empty])
    }

    /// Fresh external ship observations permit fire for this hour without
    /// extending the target's intrinsic reveal/hide timers.
    pub fn step_with_observations(
        &mut self,
        hour: u32,
        sides: [&[CombatShip]; 2],
        d: &aoww_data::defines::Defines,
        rules: &BattleRules,
        seed: u64,
        observations: [&BTreeSet<ShipId>; 2],
    ) -> Option<BattleReport> {
        if hour < self.started_hour || self.last_hour.is_some_and(|last| hour <= last) {
            return None;
        }
        let elapsed = hour - self.started_hour;
        let ctx = BattleContext {
            zone: self.zone,
            first_hour: elapsed == 0,
            day: hour / 24,
            seed: aoww_types::rng::roll(aoww_types::rng::Stream::NavalCombat, &[seed, u64::from(hour)]),
        };
        // Reject duplicate/stale hours above before spending arrival penalties.
        // Participants are the historical set: temporary departures and returns
        // cannot incur a second arrival charge. Sunk snapshots never arrive.
        let decay_hours = self.last_hour.map_or(0, |last| hour - last);
        for ((side, participants), join_work) in sides.iter().zip(&self.participants).zip(&mut self.positioning_join_work) {
            let mut arrivals: Vec<_> =
                side.iter().filter(|s| s.hp > 0.0 && participants.binary_search(&s.id.0).is_err()).map(|s| s.id.0).collect();
            arrivals.sort_unstable();
            arrivals.dedup();
            *join_work =
                d.naval_position.joining_work(*join_work, decay_hours, aoww_types::cast::to_u32(arrivals.len().min(u32::MAX as usize)));
        }
        let positioning = self.positioning(sides, d);
        let mut shots = BTreeMap::new();
        let mut detection = [0.0f64; 2];
        for (side_index, ((side, participants), side_detection)) in sides.iter().zip(&mut self.participants).zip(&mut detection).enumerate()
        {
            participants.extend(side.iter().filter(|s| s.hp > 0.0).map(|s| s.id.0));
            participants.sort_unstable();
            participants.dedup();
            let mut active: Vec<_> = side.iter().filter(|s| s.hp > 0.0).collect();
            active.sort_by_key(|s| s.id);
            *side_detection = active.iter().map(|s| s.stats.sub_detection.max(0.0) as f64).sum::<f64>() / active.len().max(1) as f64;
            for ship in active {
                let index = match self.ships.binary_search_by_key(&ship.id.0, |s| s.ship) {
                    Ok(index) => index,
                    Err(index) => {
                        self.ships.insert(
                            index,
                            ShipEngagementState {
                                ship: ship.id.0,
                                // Orientation currently follows the adapter's stable coalition order.
                                // Initial defender exposure and attacker hide duration use distinct defines.
                                visible_until: if side_index == 1 { hour.saturating_add(d.submarine_revealed_timeout) } else { hour },
                                hidden_after: hour.saturating_add(d.submarine_hide_timeout),
                                ..Default::default()
                            },
                        );
                        index
                    }
                };
                if !Self::can_fire(ship, elapsed, d) {
                    continue;
                }
                let Some(state) = self.ships.get_mut(index) else {
                    continue;
                };
                for ((weapon, attack), (next_fire_hour, shot_work)) in [
                    (WeaponKind::HeavyGun, ship.stats.hg_attack),
                    (WeaponKind::LightGun, ship.stats.lg_attack),
                    (WeaponKind::Torpedo, ship.stats.torpedo_attack),
                    (WeaponKind::DepthCharge, ship.stats.sub_attack),
                ]
                .into_iter()
                .zip(state.next_fire_hour.iter_mut().zip(state.shot_work.iter_mut()))
                {
                    if hour < *next_fire_hour || attack <= 0.0 {
                        continue;
                    }
                    let work = f64_to_u64(
                        (attack.max(0.0) as f64 * rules.shots_per_attack_point.max(0.0) as f64 * 1_000_000.0)
                            .round()
                            .clamp(0.0, u64::MAX as f64),
                    );
                    let total = shot_work.saturating_add(work);
                    let count = aoww_types::cast::to_u32((total / SHOT_WORK).min(u32::MAX as u64));
                    *shot_work = total % SHOT_WORK;
                    // Depth charges currently use the small-gun timer: the public array
                    // has no independent ASW entry, so this association is an estimate.
                    let cooldown = match weapon {
                        WeaponKind::HeavyGun => d.naval_gun_cooldowns[0],
                        WeaponKind::Torpedo => d.naval_gun_cooldowns[1],
                        _ => d.naval_gun_cooldowns[2],
                    };
                    // `naval_torpedo_cooldown_factor` raises the rate torpedoes are fired at.
                    let cooldown =
                        if weapon == WeaponKind::Torpedo { cooldown / (1.0 + ship.torpedo_cooldown_factor).max(0.1) } else { cooldown };
                    *next_fire_hour = hour.saturating_add(f64_to_u32(f64::from(cooldown.ceil().max(1.0))));
                    shots.insert((ship.id, weapon), count);
                }
            }
        }
        // Each side's submarines are spotted by the other side (`detection[1 - side_index]`).
        for ((side, side_positioning), observer_detection) in sides.iter().zip(&positioning).zip(detection.iter().rev()) {
            for target in side.iter().filter(|s| s.hp > 0.0 && s.role == ShipRole::Submarine) {
                let Ok(state_index) = self.ships.binary_search_by_key(&target.id.0, |s| s.ship) else {
                    continue;
                };
                let Some(state) = self.ships.get_mut(state_index) else {
                    continue;
                };
                // The official anniversary balance notes identify positioning's
                // reveal penalty as visibility (+100% at minimum positioning),
                // applied before the native reworked stealth denominator.
                let visibility = target.stats.sub_visibility as f64 * side_positioning.submarine_visibility as f64;
                let stealth = (d.submarine_base_stealth as f64 - visibility).max(0.1);
                let passive = (observer_detection * d.submarine_reveal_detection_mult as f64 / stealth).clamp(0.0, 1.0);
                let firing = shots.get(&(target.id, WeaponKind::Torpedo)).copied().unwrap_or(0) > 0;
                let mut rng = Rng::new(aoww_types::rng::Stream::NavalSubReveal, &ctx, target.id.0);
                let spotted = (rng.unit() as f64) < passive
                    || (firing
                        && (rng.unit() as f64)
                            < (passive * d.submarine_torpedo_reveal_mult as f64 * (1.0 + target.torpedo_reveal_factor as f64).max(0.0))
                                .clamp(0.0, 1.0));
                if spotted {
                    state.visible_until = hour.saturating_add(d.submarine_revealed_timeout);
                    state.hidden_after = hour.saturating_add(d.submarine_hide_timeout);
                }
            }
        }
        let detected = self.detected_submarines(hour, sides, observations);
        self.last_hour = Some(hour);
        let mut report =
            resolve_naval_battle_with_shots(&ctx, sides[0], sides[1], rules, [&detected[0], &detected[1]], Some(&shots), positioning);
        report.hour = Some(hour);
        Some(report)
    }

    /// Targets visible to each combat side at this exact hour. External
    /// observations permit targeting without extending the native clocks.
    pub fn detected_submarines(&self, hour: u32, sides: [&[CombatShip]; 2], observations: [&BTreeSet<ShipId>; 2]) -> [BTreeSet<ShipId>; 2] {
        let mut detected = [BTreeSet::new(), BTreeSet::new()];
        // Each side's submarines are seen by the other side (`observer = 1 - side_index`).
        for ((side, observed), found) in sides.iter().zip(observations.iter().rev()).zip(detected.iter_mut().rev()) {
            for target in side.iter().filter(|s| s.hp > 0.0 && s.role == ShipRole::Submarine) {
                let timed = self
                    .ships
                    .binary_search_by_key(&target.id.0, |s| s.ship)
                    .ok()
                    .and_then(|index| self.ships.get(index))
                    .is_some_and(|state| hour < state.visible_until || hour < state.hidden_after);
                if timed || observed.contains(&target.id) {
                    found.insert(target.id);
                }
            }
        }
        detected
    }
}

impl Saveable for ShipEngagementState {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.ship);
        b.num(&mut self.visible_until);
        b.num(&mut self.hidden_after);
        for work in &mut self.shot_work {
            b.num(work);
        }
        for hour in &mut self.next_fire_hour {
            b.num(hour);
        }
    }
}

impl Saveable for NavalEngagement {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.zone);
        b.num(&mut self.started_hour);
        b.item(&mut self.last_hour);
        b.vec(&mut self.participants[0]);
        b.vec(&mut self.participants[1]);
        b.vec(&mut self.ships);
        b.item(&mut self.positioning_join_work);
        if self.last_hour.is_none() && self.positioning_join_work != [0; 2] {
            b.fail("naval joining penalties require an hourly clock");
        }
    }
}
