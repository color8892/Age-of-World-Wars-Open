use aoww_save::{Bin, Saveable};

const FLIGHT_MICRO: u64 = 1_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneRuntime {
    pub next_id: u64,
    pub flights: Vec<AirborneFlight>,
    pub history: Vec<AirborneOutcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneFlight {
    pub id: u64,
    pub owner: u16,
    pub division: u32,
    pub source: u32,
    pub target: u32,
    pub plan: Option<u32>,
    pub started_hour: u64,
    pub last_hour: u64,
    pub arrival_hour: u64,
    pub return_hour: u64,
    /// Route in travel order. Repeated visits are permitted, adjacent repeats are not.
    pub route: Vec<u32>,
    pub crossed: u32,
    pub wings: Vec<AirborneWing>,
    pub fuel_paid: i64,
    pub command_power_paid: i32,
    pub arrived: bool,
    pub cancelled: bool,
    pub delivered: u32,
    pub result: u8,
    pub next_event: u64,
    pub refunded_micro: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirbornePath {
    pub provinces: Vec<u32>,
    pub length_mm: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneWing {
    pub wing: u32,
    pub base: u16,
    pub batches: Vec<AirborneBatch>,
    /// Accumulated delivery disruption of surviving cargo in millionths.
    pub disruption: u32,
    pub outbound: AirbornePath,
    pub return_path: AirbornePath,
    /// 0 pre-takeoff, 1 outbound, 2 returning, 3 home, 4 awaiting delivery, 5 stranded.
    pub phase: u8,
    pub leg: u32,
    pub progress_mm: u64,
    pub last_hour: u64,
    pub time_left_micro: u32,
    pub observed_leg: Option<u32>,
    pub next_event: u64,
    pub fuel_budget_micro: u64,
    pub fuel_burned_micro: u64,
    pub fuel_remainder: u32,
    pub encounters: Vec<AirborneEncounter>,
    pub interception_budget_micro: u64,
    pub return_base: u16,
    pub failure_reported: bool,
    pub aa_encounters: Vec<AirborneAaEncounter>,
    pub refunded_micro: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneEncounter {
    pub zone: u16,
    pub window: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneAaEncounter {
    pub state: u16,
    pub window: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneBatch {
    pub model: Option<u32>,
    pub departed: u32,
    pub survived: u32,
    pub speed_mm_per_hour: u64,
    pub fuel_micro_per_hour: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirborneOutcome {
    pub id: u64,
    pub owner: u16,
    pub division: u32,
    pub source: u32,
    pub target: u32,
    pub started_hour: u64,
    pub finished_hour: u64,
    pub departed: u32,
    pub delivered: u32,
    /// 0 landed, 1 cargo destroyed, 2 cancelled, 3 actor/division invalidated.
    pub result: u8,
}

crate::serde_saveable!(
    AirborneBatch,
    AirbornePath,
    AirborneEncounter,
    AirborneAaEncounter,
    AirborneWing,
    AirborneFlight,
    AirborneOutcome,
    AirborneRuntime
);

impl AirborneRuntime {
    /// Domain validation is shared by save readers and prospective mutations.
    /// Permanent history may reference a dead owner or removed division.
    pub fn validate(&self, provinces: usize, countries: usize, now: u64) -> bool {
        let location = |p: u32| (p as usize) < provinces;
        let mut divisions = std::collections::BTreeSet::new();
        let mut wings = std::collections::BTreeSet::new();
        self.flights.windows(2).all(|a| matches!(a, [x, y] if x.id < y.id))
            && self.history.windows(2).all(|a| matches!(a, [x, y] if x.id < y.id))
            && self.flights.iter().all(|f| {
                f.id < self.next_id
                    && (f.owner as usize) < countries
                    && divisions.insert(f.division)
                    && self.history.binary_search_by_key(&f.id, |h| h.id).is_err()
                    && location(f.source)
                    && location(f.target)
                    && f.started_hour <= f.last_hour
                    && f.last_hour <= now
                    && (!f.arrived || f.arrival_hour <= f.last_hour)
                    && f.result <= 3
                    && f.route.iter().copied().all(location)
                    && f.route.windows(2).all(|p| matches!(p, [a, b] if a != b))
                    && f.crossed as usize <= f.route.len()
                    && f.fuel_paid >= 0
                    && aoww_types::cast::to_u64(f.fuel_paid) <= u64::MAX / FLIGHT_MICRO
                    && f.command_power_paid >= 0
                    && f.next_event < u64::MAX
                    && f.wings
                        .iter()
                        .flat_map(|w| &w.batches)
                        .try_fold(0u64, |n, b| n.checked_add(b.departed as u64))
                        .is_some_and(|n| n <= u32::MAX as u64)
                    && f.delivered as u64 <= f.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed as u64).sum::<u64>()
                    && !f.wings.is_empty()
                    && f.wings.windows(2).all(|w| matches!(w, [a, b] if a.wing < b.wing))
                    && f.wings.iter().all(|w| {
                        wings.insert(w.wing)
                            && w.disruption <= 1_000_000
                            && !w.batches.is_empty()
                            && w.phase <= 5
                            && w.last_hour <= f.last_hour
                            && w.time_left_micro <= aoww_types::cast::to_u32(FLIGHT_MICRO)
                            && w.fuel_remainder < aoww_types::cast::to_u32(FLIGHT_MICRO)
                            && w.outbound.valid(provinces)
                            && w.return_path.valid(provinces)
                            && w.outbound.provinces.last() == Some(&f.target)
                            && w.active_path().provinces.get(w.leg as usize).is_some()
                            && (if let Some(&length) = w.active_path().length_mm.get(w.leg as usize) {
                                w.progress_mm < length
                            } else {
                                w.progress_mm == 0
                            })
                            && w.observed_leg.is_none_or(|l| l == w.leg)
                            && w.fuel_burned_micro <= w.fuel_budget_micro
                            && w.next_event < u64::MAX
                            && w.refunded_micro
                                <= w.fuel_budget_micro.saturating_sub(w.fuel_burned_micro.saturating_add(u64::from(w.fuel_remainder > 0)))
                            && w.encounters.windows(2).all(|p| matches!(p, [a, b] if (a.zone, a.window) < (b.zone, b.window)))
                            && w.aa_encounters.windows(2).all(|p| matches!(p, [a, b] if (a.state, a.window) < (b.state, b.window)))
                            && w.batches.windows(2).all(|p| matches!(p, [a, b] if a.model < b.model))
                            && w.batches.iter().all(|p| p.departed > 0 && p.survived <= p.departed && p.speed_mm_per_hour > 0)
                    })
                    && f.wings
                        .iter()
                        .try_fold(0u64, |n, w| n.checked_add(w.fuel_budget_micro))
                        .is_some_and(|n| n as u128 <= u128::try_from(f.fuel_paid).unwrap_or(0) * FLIGHT_MICRO as u128)
                    && f.wings.iter().try_fold(0u64, |n, w| n.checked_add(w.refunded_micro)) == Some(f.refunded_micro)
            })
            && self.history.iter().all(|h| {
                h.id < self.next_id
                    && (h.owner as usize) < countries
                    && location(h.source)
                    && location(h.target)
                    && h.started_hour <= h.finished_hour
                    && h.finished_hour <= now
                    && h.delivered <= h.departed
                    && h.result <= 3
            })
    }
}

impl AirbornePath {
    pub fn valid(&self, provinces: usize) -> bool {
        !self.provinces.is_empty()
            && self.length_mm.len() + 1 == self.provinces.len()
            && self.provinces.iter().all(|&p| (p as usize) < provinces)
            && self.provinces.windows(2).all(|p| matches!(p, [a, b] if a != b))
            && self.length_mm.iter().all(|&d| d > 0)
    }
}

impl AirborneWing {
    pub fn active_path(&self) -> &AirbornePath {
        if matches!(self.phase, 2 | 5) { &self.return_path } else { &self.outbound }
    }
    pub fn speed(&self) -> Option<u64> {
        self.batches.iter().filter(|b| b.survived > 0).map(|b| b.speed_mm_per_hour).filter(|&s| s > 0).min()
    }
    pub fn rate(&self) -> Option<u64> {
        self.batches.iter().try_fold(0u64, |n, b| n.checked_add(b.fuel_micro_per_hour.checked_mul(b.survived as u64)?))
    }
    pub fn required(&self, path: &AirbornePath, leg: u32, progress: u64) -> Option<u64> {
        let Some(speed) = self.speed() else {
            return Some(0);
        };
        let rate = self.rate()? as u128;
        let time = path.length_mm.get(leg as usize..)?.iter().enumerate().try_fold(0u128, |t, (i, &length)| {
            let distance = if i == 0 { length.checked_sub(progress)? } else { length };
            t.checked_add((distance as u128 * FLIGHT_MICRO as u128).div_ceil(speed as u128))
        })?;
        u64::try_from(rate.checked_mul(time)?.div_ceil(FLIGHT_MICRO as u128)).ok()
    }
}
