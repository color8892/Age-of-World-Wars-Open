//! Ship organisation runtime state, pursuit sweeps, and save serialization.

use crate::naval_ship_combat::{CombatShip, NavalEngagement};
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavalConditionRuntime {
    pub last_hour: Option<u64>,
    /// Strictly increasing actual ShipIds; only ships which suffered org damage.
    pub ships: Vec<ShipCondition>,
    /// Actual escaped targets and the participating enemy ships pursuing them.
    /// Main-battle weapon clocks must be moved intact into each actor.
    pub chases: Vec<NavalChase>,
    /// Internal movement-to-combat handoff. Save is allowed only at an hour barrier.
    pub pending_contacts: Vec<PendingChaseContact>,
    /// Barrier-local exclusion from the later main-battle phase. Persisted
    /// weapon clocks own firing; this receipt prevents creating a fresh battle
    /// for a ship whose pursuit ended earlier in this same hour.
    pub spent_hour: Option<u32>,
    pub spent_ships: Vec<u64>,
}

#[derive(Clone, Debug)]
pub struct PendingChaseContact {
    pub hour: u32,
    pub chase: NavalChase,
    pub sides: [Vec<CombatShip>; 2],
    pub release_after_contact: bool,
}

impl PartialEq for PendingChaseContact {
    fn eq(&self, other: &Self) -> bool {
        self.hour == other.hour
            && self.chase == other.chase
            && self.release_after_contact == other.release_after_contact
            && self.sides.iter().zip(&other.sides).all(|(a, b)| {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(a, b)| {
                        (
                            a.id,
                            a.owner,
                            a.role,
                            &a.stats,
                            a.hp,
                            a.hit_profile_mult,
                            a.is_carrier,
                            a.weather_hit_chance_factor,
                            a.damage_factor,
                            a.defense_factor,
                        ) == (
                            b.id,
                            b.owner,
                            b.role,
                            &b.stats,
                            b.hp,
                            b.hit_profile_mult,
                            b.is_carrier,
                            b.weather_hit_chance_factor,
                            b.damage_factor,
                            b.defense_factor,
                        )
                    })
            })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChaseVessel {
    pub ship: u64,
    pub route: Vec<u32>,
    pub leg: u32,
    pub progress_mm: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavalChase {
    pub target: u64,
    pub started_hour: u32,
    pub last_hour: Option<u32>,
    pub chasers: Vec<ChaseVessel>,
    pub clock: NavalEngagement,
    pub previous_gap_mm: Option<u64>,
}

crate::save::serde_saveable!(ChaseVessel, ShipCondition);

impl Saveable for NavalChase {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.target);
        b.num(&mut self.started_hour);
        b.item(&mut self.last_hour);
        b.vec(&mut self.chasers);
        b.item(&mut self.clock);
        b.item(&mut self.previous_gap_mm);
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShipCondition {
    pub ship: u64,
    pub organisation: f32,
    pub changed_hour: u64,
    pub retreat_started: Option<u64>,
    pub escape_micro: u32,
    pub battle_started: u32,
    pub battle_zone: u16,
}

impl Saveable for NavalConditionRuntime {
    fn state(&mut self, b: &mut Bin) {
        if b.writing() && !self.pending_contacts.is_empty() {
            b.fail("naval chase save requires completed hourly combat");
            return;
        }
        if !b.writing() {
            self.pending_contacts.clear();
            self.spent_hour = None;
            self.spent_ships.clear();
        }
        b.item(&mut self.last_hour);
        b.vec(&mut self.ships);
        b.vec(&mut self.chases);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChaseSweep {
    pub a: u32,
    pub b: u32,
    pub p0: f64,
    pub p1: f64,
    pub t0: f64,
    pub t1: f64,
    pub length: f64,
}

pub fn chase_sweeps_contact(a: &ChaseSweep, b: &ChaseSweep) -> bool {
    let start = a.t0.max(b.t0);
    let end = a.t1.min(b.t1);
    if start > end {
        return false;
    }
    let value = |s: &ChaseSweep, t: f64| if s.t1 == s.t0 { s.p1 } else { s.p0 + (s.p1 - s.p0) * (t - s.t0) / (s.t1 - s.t0) };
    if a.a == a.b && b.a == b.b {
        return a.a == b.a;
    }
    if a.a == a.b {
        let p = if a.a == b.a {
            0.0
        } else if a.a == b.b {
            b.length
        } else {
            return false;
        };
        return (value(b, start) - p) * (value(b, end) - p) <= 0.0;
    }
    if b.a == b.b {
        return chase_sweeps_contact(b, a);
    }
    let reverse = if a.a == b.a && a.b == b.b {
        false
    } else if a.a == b.b && a.b == b.a {
        true
    } else {
        return false;
    };
    let difference = |t| value(a, t) - if reverse { b.length - value(b, t) } else { value(b, t) };
    difference(start) * difference(end) <= 0.0
}

pub fn chase_should_resign(elapsed: u64, minimum: u64, previous: Option<u64>, gap: Option<u64>, fastest: f64, target: f64) -> bool {
    elapsed >= minimum && previous.zip(gap).is_some_and(|(old, new)| new >= old) && fastest <= target
}
