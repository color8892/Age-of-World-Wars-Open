//! Fuel and supply ledgers: division/task-force and airport fuel stores,
//! naval fuel requests, the national fuel debit with its fractional carry, and
//! the persistent supply fairness carry, with their save encoding. Core runs
//! the hourly refills, consumption and supply settlement.

use aoww_save::{Bin, Saveable};

/// Fuel amounts are stored in millionths.
pub const MICRO: u64 = 1_000_000;

/// Converts a non-negative finite floating-point fuel amount into millionths.
pub fn micro(n: f64) -> u64 {
    if !n.is_finite() {
        return 0;
    }
    let scaled = (n.max(0.0) * (MICRO as f64)).round();
    let bits = scaled.to_bits();
    let exp = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0) - 1023;
    if exp < 0 {
        return 0;
    }
    if exp >= 64 {
        return u64::MAX;
    }
    let mantissa = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    if exp >= 52 { mantissa << (exp - 52) } else { mantissa >> (52 - exp) }
}

/// Apportions `total` millionths across `requests` using largest-remainder rounding.
pub fn apportion(total: u64, requests: &[u64]) -> Vec<u64> {
    let sum = requests.iter().map(|&v| u128::from(v)).sum::<u128>();
    if sum == 0 {
        return vec![0; requests.len()];
    }
    if u128::from(total) >= sum {
        return requests.to_vec();
    }
    let total = u128::from(total);
    let mut out: Vec<_> = requests.iter().map(|&v| aoww_save::cast::to_u64(total * u128::from(v) / sum)).collect();
    let mut left = total - out.iter().map(|&n| u128::from(n)).sum::<u128>();
    let mut order: Vec<_> =
        requests.iter().enumerate().map(|(i, &req)| (std::cmp::Reverse(total * u128::from(req) % sum), i, req)).collect();
    order.sort_by_key(|&(rem, i, _)| (rem, i));
    for (_, i, req) in order {
        if let Some(slot) = out.get_mut(i)
            && left > 0
            && *slot < req
        {
            *slot += 1;
            left -= 1;
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UnitFuelBuffer {
    pub branch: u8,
    pub owner: u16,
    pub id: u32,
    pub capacity_micro: u64,
    pub stored_micro: u64,
    pub transferred_micro: u64,
    pub consumed_micro: u64,
    pub lost_micro: u64,
    pub transferred_in_micro: u64,
    pub transferred_out_micro: u64,
    pub returned_micro: u64,
    pub last_refill_hour: Option<u64>,
    pub last_consume_hour: Option<u64>,
}

/// Latest hourly request per physical hull (kind 1) or anonymous fleet (0).
/// Requested oil includes unmet demand:
/// later refill/retry cannot pay an earlier shortfall for a second time.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalFuelActivity {
    pub kind: u8,
    pub owner: u16,
    pub id: u64,
    pub hour: u64,
    pub base_micro: u64,
    pub requested_micro: u64,
}
impl NavalFuelActivity {
    pub fn key(&self) -> (u8, u16, u64) {
        (self.kind, self.owner, self.id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirportFuelBuffer {
    pub owner: u16,
    pub province: u32,
    pub capacity_micro: u64,
    pub stored_micro: u64,
    pub transferred_micro: u64,
    pub consumed_micro: u64,
    pub lost_micro: u64,
    pub last_refill_day: Option<u32>,
}

/// National fuel available in millionths after the fractional carry.
pub fn national_available(fuel: i64, carry: u32) -> u64 {
    u64::try_from(fuel.max(0)).unwrap_or(0).saturating_mul(MICRO).saturating_sub(u64::from(carry))
}
/// Debits up to `wanted` millionths from the national pool, keeping the remainder in `carry`.
pub fn debit_national(fuel: &mut i64, carry: &mut u32, wanted: u64) -> u64 {
    let actual = wanted.min(national_available(*fuel, *carry));
    let total = actual.saturating_add(u64::from(*carry));
    *fuel -= i64::try_from(total / MICRO).unwrap_or(i64::MAX);
    *carry = aoww_save::cast::to_u32(total % MICRO);
    actual
}

/// Fractional supply carried between settlements for one (owner, recipient, source, node).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SupplyFairnessCarry {
    pub stage: u8,
    pub owner: u16,
    pub recipient: u32,
    pub source: u32,
    pub node: u32,
    pub micro: i64,
}
impl SupplyFairnessCarry {
    pub fn key(&self) -> (u16, u32, u32, u32) {
        (self.owner, self.recipient, self.source, self.node)
    }
}

impl Saveable for UnitFuelBuffer {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for NavalFuelActivity {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for AirportFuelBuffer {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for SupplyFairnessCarry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Snapshot of a division's hourly movement/combat/transit state for fuel activity calculation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DivisionFuelActivityInput {
    pub in_airborne_transit: bool,
    pub at_sea: bool,
    pub moving: bool,
    pub fighting: bool,
    pub training: bool,
    pub strategic: bool,
}

/// Fuel activity multipliers from defines for land divisions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DivisionFuelActivityMultipliers {
    pub naval_transfer: f32,
    pub strategic_deployment: f32,
    pub combat: f32,
    pub movement: f32,
    pub training: f32,
    pub idle: f32,
}

/// Computes a division's hourly fuel activity rate from its snapshot state.
pub fn division_fuel_activity_rate(input: DivisionFuelActivityInput, mults: DivisionFuelActivityMultipliers) -> f64 {
    if input.in_airborne_transit {
        return 0.0;
    }
    if input.at_sea {
        return f64::from(mults.naval_transfer);
    }
    if input.strategic {
        return f64::from(mults.strategic_deployment);
    }
    if input.fighting || input.moving {
        (if input.fighting { f64::from(mults.combat) } else { 0.0 }) + (if input.moving { f64::from(mults.movement) } else { 0.0 })
    } else if input.training {
        f64::from(mults.training)
    } else {
        f64::from(mults.idle)
    }
}

/// Naval mission variants needed to determine hourly fleet fuel burn rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavalFuelMissionKind {
    Hold,
    Patrol,
    StrikeForce,
    ConvoyRaiding,
    ConvoyEscort,
    MineLaying,
    MineSweeping,
    Training,
    NavalInvasionSupport,
}

/// Snapshot of one fleet's hourly fuel-burn context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavalFuelActivityInput {
    pub mission: NavalFuelMissionKind,
    pub moved: bool,
    pub fighting: bool,
    pub refit_transit: bool,
    pub on_friendly_port_idle: bool,
    pub has_target_zone: bool,
}

/// Fuel burn rates from defines for naval missions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavalFuelActivityRates {
    pub combat_cost: f32,
    pub hold_movement_cost: f32,
    pub on_base_cost: f32,
    pub strike_force_on_base_mult: f32,
    pub mission_costs: [f32; 10],
}

/// Computes a fleet's hourly fuel burn rate from its snapshot mission/movement state.
pub fn naval_fuel_activity_rate(input: NavalFuelActivityInput, rates: &NavalFuelActivityRates) -> f64 {
    if input.fighting {
        return f64::from(rates.combat_cost);
    }
    if (input.mission == NavalFuelMissionKind::Hold || input.refit_transit) && input.moved {
        return f64::from(rates.hold_movement_cost);
    }
    let [c0, c1, c2, c3, c4, c5, c6, c7, _, c9] = rates.mission_costs;
    let mission_cost = match input.mission {
        NavalFuelMissionKind::Hold => c0,
        NavalFuelMissionKind::Patrol => c1,
        NavalFuelMissionKind::StrikeForce => c2,
        NavalFuelMissionKind::ConvoyRaiding => c3,
        NavalFuelMissionKind::ConvoyEscort => c4,
        NavalFuelMissionKind::MineLaying => c5,
        NavalFuelMissionKind::MineSweeping => c6,
        NavalFuelMissionKind::Training => c7,
        NavalFuelMissionKind::NavalInvasionSupport => c9,
    };
    if input.mission == NavalFuelMissionKind::StrikeForce {
        return if input.moved { f64::from(c2) } else { f64::from(rates.on_base_cost) * f64::from(rates.strike_force_on_base_mult) };
    }
    if input.mission == NavalFuelMissionKind::Training {
        return f64::from(c7);
    }
    if input.mission == NavalFuelMissionKind::NavalInvasionSupport && !input.moved && input.on_friendly_port_idle {
        return f64::from(rates.on_base_cost);
    }
    if !input.has_target_zone || input.mission == NavalFuelMissionKind::Hold {
        f64::from(rates.on_base_cost)
    } else {
        f64::from(mission_cost)
    }
}

#[cfg(test)]
#[path = "fuel_unit_tests.rs"]
mod tests;
