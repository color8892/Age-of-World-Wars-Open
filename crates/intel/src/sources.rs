//! Combat and captive intelligence source pools: native daily aggregation,
//! decay and caps, the combat gain formulas, and the pool save records.
//!
//! A pool row belongs to one (observer, target, source) triple. Gains made
//! during a day are pending; the day-end tick (or the next gain on a later
//! day) settles them into the pool through the source's [`IntelPoolRule`].

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

/// Pool amounts are stored in millionths of an intel point.
pub const MICRO: f64 = 1_000_000.0;

/// Source index of each pool kind.
pub const LAND_COMBAT: u8 = 0;
pub const NAVAL_COMBAT: u8 = 1;
pub const AIR_COMBAT: u8 = 2;
pub const CAPTURED_OPERATIVE: u8 = 3;

/// Decay, aggregation and caps of one source pool (from the intel defines).
#[derive(Clone, Copy, Debug)]
pub struct IntelPoolRule {
    pub flat_decay: f64,
    pub mult_decay: f64,
    pub log_factor: f64,
    pub divisor: f64,
    pub maximums: [f64; 4],
    pub absolute_maximums: Option<[f64; 4]>,
}

impl IntelPoolRule {
    pub fn decay(self, pool: f64, days: u32) -> f64 {
        // Engine rule: each day the pool first loses the flat decay, then is scaled by the multiplicative decay.
        let factor = self.mult_decay.powf(days as f64);
        let flat = if self.mult_decay == 1.0 {
            self.flat_decay * days as f64
        } else {
            self.flat_decay * self.mult_decay * (1.0 - factor) / (1.0 - self.mult_decay)
        };
        (pool * factor - flat).max(0.0)
    }
    pub fn aggregate(self, daily: f64) -> f64 {
        self.log_factor * daily.ln_1p() + if self.divisor == 0.0 { 0.0 } else { daily / self.divisor }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntelSourcePool {
    pub observer: u16,
    pub target: u16,
    /// 0 land combat, 1 naval combat, 2 air combat, 3 captured operative.
    pub source: u8,
    pub pool_micro: [u64; 4],
    pub pending_micro: [u64; 4],
    pub last_day: u32,
    pub pending_day: Option<u32>,
    pub settled_day: Option<u32>,
}

impl Saveable for IntelSourcePool {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.observer);
        b.num(&mut self.target);
        b.num(&mut self.source);
        for n in &mut self.pool_micro {
            b.num(n);
        }
        for n in &mut self.pending_micro {
            b.num(n);
        }
        b.num(&mut self.last_day);
        b.item(&mut self.pending_day);
        b.item(&mut self.settled_day);
    }
}

/// Intel points as stored millionths, rounded and clamped to the storable range.
pub fn units(n: f64) -> u64 {
    aoww_types::cast::f64_to_u64((n.max(0.0) * MICRO).round().clamp(0.0, u64::MAX as f64))
}

/// Settle a row on `day`: decay since its last day, add the pending day's
/// aggregated gain if it is due, cap, and clear the pending gain.
pub fn settle(row: &mut IntelSourcePool, rule: IntelPoolRule, day: u32) {
    let days = day.saturating_sub(row.last_day);
    let due = row.pending_day.is_some_and(|d| d <= day);
    for (i, (pool, pending)) in row.pool_micro.iter_mut().zip(row.pending_micro).enumerate() {
        let gain = if due { rule.aggregate(pending as f64 / MICRO) } else { 0.0 };
        let value = rule.decay(*pool as f64 / MICRO, days) + gain;
        *pool = units(rule.absolute_maximums.map_or(value, |cap| cap.get(i).map_or(value, |&limit| value.min(limit))));
    }
    row.pending_micro = [0; 4];
    row.pending_day = None;
    row.last_day = day;
    row.settled_day = Some(day);
}

/// Add today's gain to the (observer, target, source) row, creating it in
/// sorted position. Invalid sources or gains and rows already settled today
/// change nothing; a pending gain from an earlier day is settled first.
/// The caller checks that both countries are alive and distinct.
#[allow(clippy::too_many_arguments)]
pub fn add(pools: &mut Vec<IntelSourcePool>, observer: u16, target: u16, source: u8, gain: [f64; 4], day: u32, rules: &[IntelPoolRule; 4]) {
    if source >= 4 || gain.iter().any(|n| !n.is_finite() || *n < 0.0) || !gain.iter().any(|&n| n > 0.0) {
        return;
    }
    let key = (observer, target, source);
    let Some(&rule) = rules.get(source as usize) else { return };
    let i = match pools.binary_search_by_key(&key, |r| (r.observer, r.target, r.source)) {
        Ok(i) => i,
        Err(i) => {
            pools.insert(i, IntelSourcePool { observer, target, source, last_day: day, ..Default::default() });
            i
        }
    };
    let Some(row) = pools.get_mut(i) else { return };
    if let Some(pending) = row.pending_day.filter(|&d| d < day) {
        settle(row, rule, pending);
    }
    // Native aggregation is once per day; actual hooks run before day-end.
    if row.settled_day.is_some_and(|d| d >= day) {
        return;
    }
    row.pending_day = Some(day);
    for (n, gain) in row.pending_micro.iter_mut().zip(gain) {
        *n = n.saturating_add(units(gain));
    }
}

/// Whether the captive pool (captor over owner) was already settled on `day`.
pub fn captive_settled(pools: &[IntelSourcePool], captor: u16, owner: u16, day: u32) -> bool {
    pools.iter().any(|r| r.observer == captor && r.target == owner && r.source == CAPTURED_OPERATIVE && r.settled_day == Some(day))
}

/// Day-end tick: settle every row not settled today, then drop empty rows and
/// rows whose observer or target is no longer `alive`.
pub fn tick(pools: &mut Vec<IntelSourcePool>, day: u32, rules: &[IntelPoolRule; 4], alive: impl Fn(u16) -> bool) {
    for row in pools.iter_mut() {
        if row.settled_day != Some(day)
            && let Some(&rule) = rules.get(row.source as usize)
        {
            settle(row, rule, day);
        }
    }
    pools.retain(|r| r.pool_micro.iter().chain(&r.pending_micro).any(|&v| v > 0) && alive(r.observer) && alive(r.target));
}

/// Current intel levels of one pool on `day` (decayed, capped by the rule's maximums).
pub fn levels(pools: &[IntelSourcePool], observer: u16, target: u16, source: u8, rule: IntelPoolRule, day: u32) -> [f64; 4] {
    // Insertion and load validation both enforce this unique ordering.
    let Some(row) =
        pools.binary_search_by_key(&(observer, target, source), |r| (r.observer, r.target, r.source)).ok().and_then(|i| pools.get(i))
    else {
        return [0.0; 4];
    };
    std::array::from_fn(|i| {
        let pool = row.pool_micro.get(i).copied().unwrap_or(0);
        rule.decay(pool as f64 / MICRO, day.saturating_sub(row.last_day)).min(rule.maximums.get(i).copied().unwrap_or(f64::MAX))
    })
}

/// Drop every row where `owner` observes or is the target.
pub fn clear_country(pools: &mut Vec<IntelSourcePool>, owner: u16) {
    pools.retain(|r| r.observer != owner && r.target != owner);
}

/// Whether loaded rows are sorted, unique and consistent for a game on `day`.
pub fn is_valid(pools: &[IntelSourcePool], countries: usize, day: u32, rules: &[IntelPoolRule; 4]) -> bool {
    !(pools.pairs().any(|r| (r[0].observer, r[0].target, r[0].source) >= (r[1].observer, r[1].target, r[1].source))
        || pools.iter().any(|r| {
            r.observer == r.target
                || r.observer as usize >= countries
                || r.target as usize >= countries
                || r.source >= 4
                || r.last_day > day
                || r.pending_day.is_some_and(|d| d > day || d < r.last_day)
                || r.settled_day.is_some_and(|d| d > r.last_day)
                || r.pool_micro != [0; 4] && r.settled_day != Some(r.last_day)
                || r.pending_day.is_none() && r.pending_micro != [0; 4]
                || r.pending_day.is_some() && r.pending_micro == [0; 4]
                || r.pending_day.zip(r.settled_day).is_some_and(|(p, s)| p <= s)
                || r.pool_micro == [0; 4] && r.pending_micro == [0; 4]
                || rules
                    .get(r.source as usize)
                    .and_then(|rule| rule.absolute_maximums)
                    .is_some_and(|cap| r.pool_micro.iter().zip(cap).any(|(&v, max)| v > units(max)))
        }))
}

/// Land-combat gain before the observer's combat-intel factor: (army, air).
pub fn land_combat_gain(n: impl Fn(&str) -> f64, committed: u32, reserve: u32, retreating: u32, planes: u32, recon: f64) -> (f64, f64) {
    let army = if committed as u64 + reserve as u64 + retreating as u64 > 0 {
        (n("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_INSTANCE")
            + committed as f64 * n("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_COMITTED_DIVISIONS")
            + reserve as f64 * n("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RESERVE_DIVISIONS")
            + retreating as f64 * n("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RETREATING_DIVISIONS"))
            * n("LAND_COMBAT_ARMY_INTEL_FACTOR")
            * (1.0 + recon * n("RECON_INTEL_BONUS"))
    } else {
        0.0
    };
    let air = if planes > 0 {
        (n("LAND_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INSTANCE") + planes as f64 * n("LAND_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_PLANE"))
            * n("LAND_COMBAT_AIR_INTEL_FACTOR")
    } else {
        0.0
    };
    (army, air)
}

/// Naval-combat gain before the observer's factor: [civilian, army, navy, air].
#[allow(clippy::too_many_arguments)]
pub fn naval_combat_gain(
    n: impl Fn(&str) -> f64,
    submarines: u32,
    screens: u32,
    capitals: u32,
    internal_planes: u32,
    external_planes: u32,
    trade_convoys: u32,
    transfer_convoys: u32,
) -> [f64; 4] {
    let navy = if submarines as u64 + screens as u64 + capitals as u64 > 0 {
        (n("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_INSTANCE")
            + submarines as f64 * n("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_SUBMARINE")
            + screens as f64 * n("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_SCREEN_SHIP")
            + capitals as f64 * n("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_CAPITAL_SHIP")
            + internal_planes as f64 * n("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_INTERNAL_PLANES"))
            * n("NAVAL_COMBAT_NAVY_INTEL_FACTOR")
    } else {
        0.0
    };
    let civilian = if trade_convoys > 0 {
        (n("NAVAL_COMBAT_CIVILIAN_INTEL_OVER_OPPONENT_PER_INSTANCE")
            + trade_convoys as f64 * n("NAVAL_COMBAT_CIVILIAN_INTEL_OVER_OPPONENT_PER_TRADE_CONVOY"))
            * n("NAVAL_COMBAT_CIVILIAN_INTEL_FACTOR")
    } else {
        0.0
    };
    let army = if transfer_convoys > 0 {
        (n("NAVAL_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_INSTANCE")
            + transfer_convoys as f64 * n("NAVAL_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_TRANSFER_CONVOY"))
            * n("NAVAL_COMBAT_ARMY_INTEL_FACTOR")
    } else {
        0.0
    };
    let air = if internal_planes as u64 + external_planes as u64 > 0 {
        (n("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INSTANCE")
            + internal_planes as f64 * n("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INTERNAL_PLANES")
            + external_planes as f64 * n("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_EXTERNAL_PLANES"))
            * n("NAVAL_COMBAT_AIR_INTEL_FACTOR")
    } else {
        0.0
    };
    [civilian, army, navy, air]
}

/// Air-combat air gain before the observer's factor.
pub fn air_combat_gain(n: impl Fn(&str) -> f64, planes: u32) -> f64 {
    (n("AIR_COMBAT_AIR_INTEL_PER_INSTANCE") + planes as f64 * n("AIR_COMBAT_AIR_INTEL_PER_OPPONENT_PLANE"))
        * n("AIR_COMBAT_AIR_INTEL_FACTOR")
}

/// Extra aircraft in an accepted naval engagement, before the factor:
/// (navy, air). The ship hook already supplies PER_INSTANCE for the navy.
pub fn naval_air_gain(n: impl Fn(&str) -> f64, internal: u32, external: u32) -> (f64, f64) {
    let navy = internal as f64 * n("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_INTERNAL_PLANES") * n("NAVAL_COMBAT_NAVY_INTEL_FACTOR");
    let air = (n("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INSTANCE")
        + internal as f64 * n("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INTERNAL_PLANES")
        + external as f64 * n("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_EXTERNAL_PLANES"))
        * n("NAVAL_COMBAT_AIR_INTEL_FACTOR");
    (navy, air)
}

#[cfg(test)]
#[path = "sources_unit_tests.rs"]
mod tests;
