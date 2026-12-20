//! Benchmark-only stress start: the starting air and naval forces repeated.
//!
//! On the default start a change that removes a per-wing or per-ship scan, or
//! spreads per-entity work over threads, can be lost in the noise. [`ForceScale`]
//! builds the same start with every starting wing, named ship and anonymous
//! fleet present N times, so such changes are measured under heavy load. It is a
//! scenario knob for `aoww bench` (and `eval`/`snapshot`), not a game rule: no
//! define, formula or AI decision reads it, it is not saved, and
//! [`ForceScale::ONE`] builds exactly the world `new_world` builds.
//!
//! The load changes shape as well as size, on purpose: carrier air wings are
//! not repeated (repeated carriers start with empty decks), repeated task forces
//! have no parent fleet, and fuel, air bases, dockyards and convoys are not
//! scaled, so crowding, rebasing and fuel shortage appear sooner. Measure short
//! windows (about 12-30 days) and compare a change against its own base at the
//! same scale, never across scales.

use super::{AirWing, Fleet, World};

/// How many times the starting forces are present; 1 is the real start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForceScale {
    /// Every starting land-based air wing is repeated this many times (fresh ids,
    /// same base, type, size and mission), and each country's aircraft pools are
    /// multiplied to match.
    pub air: u32,
    /// Every native naval OOB is registered this many times (the repeats' ship
    /// names get a `#2`, `#3`, ... suffix), every anonymous starting fleet is
    /// repeated, and each country's ship and submarine pools are multiplied to
    /// match. Convoys are unchanged.
    pub navy: u32,
}

impl ForceScale {
    /// The real start: nothing is repeated.
    pub const ONE: Self = Self { air: 1, navy: 1 };
    /// The largest factor the command line accepts (start-up repeats the native
    /// OOB this many times).
    pub const MAX: u32 = 20;

    /// Whether this is the real start.
    pub fn is_one(self) -> bool {
        self == Self::ONE
    }
}

/// Appends `factor - 1` copies of every starting wing, in order and with fresh ids.
pub(super) fn repeat_start_wings(wings: &mut Vec<AirWing>, next_wing_id: &mut u32, factor: u32) {
    if factor <= 1 {
        return;
    }
    let originals = wings.clone();
    for _ in 1..factor {
        for wing in &originals {
            wings.push(AirWing { id: *next_wing_id, ..*wing });
            *next_wing_id += 1;
        }
    }
}

/// Appends `factor - 1` copies of every anonymous starting fleet, in order and with fresh ids.
pub(super) fn repeat_start_fleets(fleets: &mut Vec<Fleet>, next_fleet_id: &mut u32, factor: u32) {
    if factor <= 1 {
        return;
    }
    let originals = fleets.clone();
    for _ in 1..factor {
        for fleet in &originals {
            fleets.push(Fleet { id: *next_fleet_id, ..fleet.clone() });
            *next_fleet_id += 1;
        }
    }
}

/// Multiplies every country's starting stock by `factor`, saturating.
pub(super) fn scale_start_stock(stock: &mut [i32], factor: u32) {
    if factor <= 1 {
        return;
    }
    let factor = i32::try_from(factor).unwrap_or(i32::MAX);
    for count in stock {
        *count = count.saturating_mul(factor);
    }
}

/// The live force sizes the benchmark reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForceCensus {
    /// Air wings, land-based and carrier.
    pub air_wings: usize,
    /// Aircraft in those wings.
    pub aircraft_in_wings: u64,
    /// Named ships not sunk.
    pub named_ships: usize,
    /// Fleets in the registry, named and anonymous.
    pub fleets: usize,
}

/// Counts the world's air wings, their aircraft, its named ships and its fleets.
pub fn force_census(w: &World) -> ForceCensus {
    ForceCensus {
        air_wings: w.air.wings.len(),
        aircraft_in_wings: w.air.wings.iter().map(|wing| u64::from(wing.count)).sum(),
        named_ships: w.naval.runtime.active_ships().count(),
        fleets: w.naval.fleet_registry.fleets.len(),
    }
}
