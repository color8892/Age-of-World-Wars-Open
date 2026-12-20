//! Conserved physical naval mine fields, 24h carry budgets, and hourly allocation.

use crate::save::serde_saveable;
use aoww_types::NONE;
use aoww_types::cast::f64_to_u64;
use aoww_types::slice::Pairs;
use std::collections::BTreeMap;

/// Precision unit for conserved physical mine counts (one mine = 1,000,000 micro-mines).
pub const MINE_MICRO: u64 = 1_000_000;

/// Saved physical naval mine fields, fractional carry receipts, and movement voyages.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalMineRuntime {
    pub last_hour: Option<u64>,
    pub fields: Vec<MineField>,
    /// Fractions of a millionth: every accepted hourly action draws 1/24 of
    /// its daily budget. Actor namespaces: actual ship=0, actual wing=1,
    /// peaceful field decay=2. Laying=0, sweeping=1. Never keyed per enemy.
    pub carries: Vec<MineCarry>,
    /// Positive physical movement only, including progress within an edge.
    /// Multiple movement sources merge into one ship/hour receipt.
    pub voyages: Vec<MineVoyage>,
}

/// Fractional 1/24 daily mine budget remainder for a physical actor.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MineCarry {
    pub kind: u8,
    pub actor: u64,
    pub owner: u16,
    pub action: u8,
    pub remainder: u8,
}

/// Merged per-ship hourly sea-zone transit receipt for mine contact rolls.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MineVoyage {
    pub ship: u64,
    pub owner: u16,
    pub hour: u64,
    pub zones: Vec<u16>,
}

/// Physical mine stock in a sea zone owned by one country.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MineField {
    pub owner: u16,
    pub zone: u16,
    pub mines: u64,
}

serde_saveable!(MineField, MineCarry, MineVoyage, NavalMineRuntime);

impl NavalMineRuntime {
    /// Validate sortedness, country/zone bounds, capacity invariants, and timestamps.
    pub fn validate(&self, countries: usize, zones: usize, capacity: u64, now: u64) -> bool {
        self.last_hour.is_none_or(|h| h <= now)
            && self.fields.pairs().all(|f| (f[0].zone, f[0].owner) < (f[1].zone, f[1].owner))
            && (self.carries.is_empty() || self.last_hour.is_some())
            && self.fields.iter().all(|f| (f.owner as usize) < countries && (f.zone as usize) < zones && f.mines > 0 && f.mines <= capacity)
            && self.carries.pairs().all(|p| Self::carry_key(&p[0]) < Self::carry_key(&p[1]))
            && self.carries.iter().all(|r| {
                r.kind <= 2
                    && r.action <= 1
                    && (r.owner as usize) < countries
                    && r.remainder > 0
                    && r.remainder < 24
                    && (r.kind != 2 || r.action == 0 && usize::try_from(r.actor).is_ok_and(|actor| actor < zones))
            })
            && self.voyages.pairs().all(|p| (p[0].hour, p[0].ship) < (p[1].hour, p[1].ship))
            && self.voyages.iter().all(|r| {
                (r.owner as usize) < countries
                    && r.hour <= now
                    && self.last_hour.is_none_or(|h| r.hour > h)
                    && !r.zones.is_empty()
                    && r.zones.pairs().all(|p| p[0] < p[1])
                    && r.zones.iter().all(|&z| (z as usize) < zones)
            })
    }

    /// Remove all mine fields, carries, and voyages belonging to `owner`.
    pub fn clear(&mut self, owner: u16) {
        self.fields.retain(|f| f.owner != owner);
        self.carries.retain(|r| r.owner != owner);
        self.voyages.retain(|r| r.owner != owner);
        if self.fields.is_empty() && self.carries.is_empty() && self.voyages.is_empty() {
            self.last_hour = None;
        }
    }

    fn carry_key(r: &MineCarry) -> (u8, u64, u16, u8) {
        (r.kind, r.actor, r.owner, r.action)
    }

    /// Advance 1/24 of a daily micro-budget with exact carry preservation.
    pub fn hourly_budget(&mut self, kind: u8, actor: u64, owner: u16, action: u8, daily_micro: u64) -> u64 {
        let key = (kind, actor, owner, action);
        let found = self.carries.binary_search_by_key(&key, Self::carry_key);
        let old = found.ok().and_then(|i| self.carries.get(i)).map_or(0, |carry| carry.remainder as u64);
        let whole = daily_micro / 24;
        let fraction = daily_micro % 24 + old;
        let remainder = (fraction % 24) as u8;
        match found {
            Ok(i) if remainder == 0 => {
                self.carries.remove(i);
            }
            Ok(i) => {
                if let Some(carry) = self.carries.get_mut(i) {
                    carry.remainder = remainder;
                }
            }
            Err(i) if remainder > 0 => self.carries.insert(i, MineCarry { kind, actor, owner, action, remainder }),
            Err(_) => {}
        }
        whole + fraction / 24
    }

    /// Record positive physical transit through `zones` for `ship` at `hour`.
    pub fn record_voyage(&mut self, ship: u64, owner: u16, hour: u64, zones: &[u16]) {
        if self.last_hour.is_some_and(|h| hour <= h) {
            return;
        }
        let mut zones: Vec<_> = zones.iter().copied().filter(|&z| z != NONE).collect();
        zones.sort_unstable();
        zones.dedup();
        if zones.is_empty() {
            return;
        }
        let key = (hour, ship);
        match self.voyages.binary_search_by_key(&key, |r| (r.hour, r.ship)) {
            Ok(i) => {
                if let Some(voyage) = self.voyages.get_mut(i)
                    && voyage.owner == owner
                {
                    voyage.zones.extend(zones);
                    voyage.zones.sort_unstable();
                    voyage.zones.dedup();
                }
            }
            Err(i) => self.voyages.insert(i, MineVoyage { ship, owner, hour, zones }),
        }
    }

    /// Add `amount` micro-mines capped at `capacity`, returning actual delta planted.
    pub fn plant(&mut self, owner: u16, zone: u16, amount: u64, capacity: u64) -> u64 {
        if amount == 0 || capacity == 0 {
            return 0;
        }
        let key = (zone, owner);
        let pos = self.fields.binary_search_by_key(&key, |f| (f.zone, f.owner));
        let i = match pos {
            Ok(i) => i,
            Err(i) => {
                self.fields.insert(i, MineField { owner, zone, mines: 0 });
                i
            }
        };
        let Some(field) = self.fields.get_mut(i) else {
            return 0;
        };
        let old = field.mines;
        if old >= capacity {
            return 0;
        }
        field.mines = old.saturating_add(amount).min(capacity);
        field.mines - old
    }

    /// Apportion one sweeper budget across all hostile fields in `zone`.
    pub fn sweep(&mut self, owner: u16, zone: u16, amount: u64, hostile: impl Fn(u16, u16) -> bool) -> u64 {
        let eligible: Vec<_> =
            self.fields.iter().enumerate().filter(|(_, f)| f.zone == zone && hostile(owner, f.owner)).map(|(i, f)| (i, f.mines)).collect();
        let total = eligible.iter().map(|(_, n)| *n as u128).sum::<u128>();
        let amount = (amount as u128).min(total);
        if amount == 0 {
            return 0;
        }
        let mut draws: Vec<_> = eligible
            .iter()
            .map(|&(i, n)| {
                let product = n as u128 * amount;
                // amount <= total, so each share is at most n.
                (i, u64::try_from(product / total).unwrap_or(u64::MAX), product % total)
            })
            .collect();
        let assigned = draws.iter().map(|(_, n, _)| *n as u128).sum::<u128>();
        draws.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        for row in draws.iter_mut().take((amount - assigned) as usize) {
            row.1 += 1;
        }
        for (i, n, _) in draws {
            if let Some(field) = self.fields.get_mut(i) {
                field.mines -= n;
            }
        }
        self.fields.retain(|f| f.mines > 0);
        // amount was clamped from a u64, so it fits.
        u64::try_from(amount).unwrap_or(u64::MAX)
    }
}

/// Largest-remainder allocation keeps one physical actor's work conserved
/// across reachable sea zones; ties always use the actual zone id.
pub fn mine_allocate(amount: u64, weights: &BTreeMap<u16, f64>) -> Vec<(u16, u64)> {
    let total: f64 = weights.values().sum();
    if amount == 0 || !total.is_finite() || total <= 0.0 {
        return Vec::new();
    }
    let mut rows: Vec<_> = weights
        .iter()
        .map(|(&zone, &weight)| {
            let n = (amount as f64 * weight / total).max(0.0);
            (zone, f64_to_u64(n.floor()), n.fract())
        })
        .collect();
    let assigned = rows.iter().map(|r| r.1).sum::<u64>();
    rows.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    for r in rows.iter_mut().take(usize::try_from(amount.saturating_sub(assigned)).unwrap_or(usize::MAX)) {
        r.1 += 1;
    }
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|(z, n, _)| (z, n)).collect()
}

/// Deterministic roll for physical mine contact / critical hits.
pub fn mine_roll(ship: u64, hour: u64, salt: u64, chance: f64) -> bool {
    aoww_types::rng::chance(aoww_types::rng::Stream::NavalMines, &[ship, hour, salt], chance.clamp(0.0, 1.0))
}

/// Convert a whole-mine float quantity to conserved micro-mines.
pub fn mine_daily_micro(value: f64) -> u64 {
    if value.is_finite() && value > 0.0 { f64_to_u64((value * MINE_MICRO as f64).round().clamp(0.0, u64::MAX as f64)) } else { 0 }
}

#[cfg(test)]
#[path = "naval_mines_unit_tests.rs"]
mod tests;
