//! Persistent occupation identities and threshold membership, without World scheduling.
//!
//! None means unresolved, not an inferred empty history. The codec checks only
//! intrinsic shape; callers must also validate against their World dimensions
//! and, when available, the current sorted core sets. No migration invents
//! hysteresis membership or reconciles caches in this module.

use crate::occupation_thresholds::ActiveThresholds;
use aoww_save::{Bin, Saveable};
use aoww_types::NONE;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct CountryPair {
    pub occupier: u16,
    pub occupied: u16,
}

impl CountryPair {
    pub fn validate(&self, ncountry: usize) -> Result<(), String> {
        validate_country_count(ncountry)?;
        country(self.occupier, ncountry)?;
        country(self.occupied, ncountry)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivePair {
    pub resistance: ActiveThresholds,
    pub compliance: ActiveThresholds,
}

impl ActivePair {
    pub fn validate(&self) -> Result<(), String> {
        self.resistance.validate().map_err(|e| format!("resistance: {e:?}"))?;
        self.compliance.validate().map_err(|e| format!("compliance: {e:?}"))
    }

    fn is_empty(&self) -> bool {
        self.resistance.entries().is_empty() && self.compliance.entries().is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateThresholdContext {
    /// None is a known absence of an applicable occupation context.
    pub countries: Option<CountryPair>,
    pub active: ActivePair,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateOccupationRuntime {
    /// Native candidate order; this is deliberately not sorted on load.
    pub core_order: Option<Vec<u16>>,
    /// Some(NONE) is a resolved absence of a resisting country.
    pub selected: Option<u16>,
    /// An independent cache, not derived from selection or active membership.
    pub eligibility: Option<bool>,
    pub thresholds: Option<StateThresholdContext>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreOccupationGroup {
    pub countries: CountryPair,
    /// Ordered state indices. A state may occur in at most one group.
    pub members: Vec<u32>,
    pub active: Option<ActivePair>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OccupationRuntime {
    pub states: Vec<StateOccupationRuntime>,
    /// None means the group book has not been resolved; Some(empty) is known.
    pub groups: Option<Vec<CoreOccupationGroup>>,
}

fn validate_country_count(ncountry: usize) -> Result<(), String> {
    if ncountry > NONE as usize {
        return Err("occupation country dimension exceeds reserved NONE".into());
    }
    Ok(())
}

fn country(id: u16, ncountry: usize) -> Result<(), String> {
    if id == NONE || id as usize >= ncountry {
        return Err("invalid occupation country identity".into());
    }
    Ok(())
}

impl OccupationRuntime {
    pub fn unresolved(nstate: usize) -> Self {
        Self { states: vec![StateOccupationRuntime::default(); nstate], groups: None }
    }

    /// Shape validation independent of an actual World's country catalog.
    pub fn validate_intrinsic(&self) -> Result<(), String> {
        for state in &self.states {
            if let Some(order) = &state.core_order {
                let mut seen = BTreeSet::new();
                if order.iter().any(|id| *id == NONE || !seen.insert(*id)) {
                    return Err("invalid occupation core order".into());
                }
            }
            if let Some(context) = &state.thresholds {
                context.active.validate()?;
                if let Some(pair) = context.countries {
                    pair.validate(NONE as usize)?;
                } else if !context.active.is_empty() {
                    return Err("occupation membership without a state context".into());
                }
            }
        }
        if let Some(groups) = &self.groups {
            if groups.windows(2).any(|w| matches!(w, [a, b] if a.countries >= b.countries)) {
                return Err("occupation group keys are not strictly ordered".into());
            }
            let mut members = BTreeSet::new();
            for group in groups {
                group.countries.validate(NONE as usize)?;
                if let Some(active) = &group.active {
                    active.validate()?;
                }
                for member in &group.members {
                    if *member as usize >= self.states.len() || !members.insert(*member) {
                        return Err("invalid or repeated occupation group member".into());
                    }
                }
            }
        }
        Ok(())
    }

    /// Check World dimensions and optional current core-set provenance without
    /// resolving any unknown cache or requiring phase-dependent caches to agree.
    pub fn validate(&self, nstate: usize, ncountry: usize, current_sorted_cores: Option<&[Vec<u16>]>) -> Result<(), String> {
        self.validate_intrinsic()?;
        validate_country_count(ncountry)?;
        if self.states.len() != nstate {
            return Err("occupation state dimension mismatch".into());
        }
        if let Some(cores) = current_sorted_cores {
            if cores.len() != nstate {
                return Err("occupation core dimension mismatch".into());
            }
            for row in cores {
                if row.windows(2).any(|w| matches!(w, [a, b] if a >= b)) {
                    return Err("current occupation cores are not strictly sorted".into());
                }
                for id in row {
                    country(*id, ncountry)?;
                }
            }
        }
        for (index, state) in self.states.iter().enumerate() {
            if let Some(order) = &state.core_order {
                for id in order {
                    country(*id, ncountry)?;
                }
                if let Some(cores) = current_sorted_cores {
                    let mut sorted = order.clone();
                    sorted.sort_unstable();
                    if cores.get(index) != Some(&sorted) {
                        return Err("occupation core order has stale provenance".into());
                    }
                }
            }
            if let Some(id) = state.selected
                && id != NONE
            {
                country(id, ncountry)?;
            }
            if let Some(context) = &state.thresholds
                && let Some(pair) = context.countries
            {
                pair.validate(ncountry)?;
            }
        }
        if let Some(groups) = &self.groups {
            for group in groups {
                group.countries.validate(ncountry)?;
            }
        }
        Ok(())
    }
}

impl Saveable for CountryPair {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self);
    }
}
impl Saveable for ActivePair {
    fn state(&mut self, b: &mut Bin) {
        self.resistance.state(b);
        self.compliance.state(b);
    }
}
impl Saveable for StateThresholdContext {
    fn state(&mut self, b: &mut Bin) {
        self.countries.state(b);
        self.active.state(b);
    }
}
impl Saveable for StateOccupationRuntime {
    fn state(&mut self, b: &mut Bin) {
        self.core_order.state(b);
        self.selected.state(b);
        self.eligibility.state(b);
        self.thresholds.state(b);
    }
}
impl Saveable for CoreOccupationGroup {
    fn state(&mut self, b: &mut Bin) {
        self.countries.state(b);
        self.members.state(b);
        self.active.state(b);
    }
}
impl Saveable for OccupationRuntime {
    fn state(&mut self, b: &mut Bin) {
        self.states.state(b);
        self.groups.state(b);
        if let Err(message) = self.validate_intrinsic() {
            b.fail(&message);
        }
    }
}
