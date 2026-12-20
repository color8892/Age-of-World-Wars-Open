//! Operative lifecycle records: vacancy refresh clocks, generated recruitment
//! candidates, earned-trait progress and deaths, with their save encoding and
//! load check. Core runs the daily lifecycle and supplies agency, recruitment
//! and trait-catalog inputs.

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeRefresh {
    pub owner: u16,
    pub slot: u8,
    pub days_left: u16,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GeneratedCandidate {
    pub owner: u16,
    pub candidate: u64,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeTraitProgress {
    pub trait_id: String,
    pub xp_milli: u64,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeProgress {
    pub owner: u16,
    pub slot: u8,
    pub identity: Option<u64>,
    pub xp_milli: u64,
    pub trait_xp: Vec<OperativeTraitProgress>,
    pub earned_traits: Vec<String>,
    pub added_nationalities: Vec<String>,
    pub capture_checked: Option<u16>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeDeath {
    pub owner: u16,
    pub slot: u8,
    pub identity: Option<u64>,
    pub captor: u16,
    pub day: u32,
    /// 0: captive execution deadline; 1: suicide pills on capture.
    pub cause: u8,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeLifecycle {
    pub refresh: Vec<OperativeRefresh>,
    pub generated: Vec<GeneratedCandidate>,
    pub progress: Vec<OperativeProgress>,
    pub deaths: Vec<OperativeDeath>,
}

impl Saveable for OperativeRefresh {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for GeneratedCandidate {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for OperativeTraitProgress {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for OperativeProgress {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for OperativeDeath {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for OperativeLifecycle {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Rule limits the lifecycle load check needs.
#[derive(Clone, Copy, Debug)]
pub struct LifecycleBounds {
    pub countries: usize,
    pub day: u32,
    pub max_recruited: u8,
    pub recruitment_days: u16,
}

impl OperativeLifecycle {
    /// Checks the loaded lifecycle records. Core passes the world checks:
    /// whether a generated candidate is still in the recruitment pool, whether
    /// a progress row's operative still serves, whether a nationality tag is
    /// known, a trait's XP cost (`None` for an unknown trait, `Some(None)` for
    /// a trait that cannot be earned), and whether a dead operative's identity
    /// was delivered and no longer serves.
    pub fn is_valid(
        &self,
        bounds: LifecycleBounds,
        generated_known: impl Fn(&GeneratedCandidate) -> bool,
        progress_serving: impl Fn(&OperativeProgress) -> bool,
        nationality_known: impl Fn(&str) -> bool,
        trait_cost: impl Fn(&str) -> Option<Option<u64>>,
        death_identity_valid: impl Fn(&OperativeDeath, u64) -> bool,
    ) -> bool {
        let valid_owner = |c: u16| (c as usize) < bounds.countries;
        let ordered = |v: &[String]| v.pairs().all(|p| p[0] < p[1]) && v.iter().all(|x| !x.is_empty());
        let death_ids: Vec<_> = self.deaths.iter().filter_map(|d| d.identity).collect();
        let death_set: std::collections::BTreeSet<u64> = death_ids.iter().copied().collect();
        death_ids.len() == death_set.len()
            && self.refresh.pairs().all(|p| (p[0].owner, p[0].slot) < (p[1].owner, p[1].slot))
            && self.refresh.iter().all(|r| valid_owner(r.owner) && r.slot < bounds.max_recruited && r.days_left <= bounds.recruitment_days)
            && self.generated.pairs().all(|p| p[0].candidate < p[1].candidate)
            && self.generated.iter().all(|r| valid_owner(r.owner) && r.candidate != 0 && generated_known(r))
            && self.progress.pairs().all(|p| (p[0].owner, p[0].slot) < (p[1].owner, p[1].slot))
            && self.progress.iter().all(|p| {
                valid_owner(p.owner)
                    && progress_serving(p)
                    && ordered(&p.earned_traits)
                    && ordered(&p.added_nationalities)
                    && p.capture_checked.is_none_or(|c| valid_owner(c) && c != p.owner)
                    && p.added_nationalities.iter().all(|tag| nationality_known(tag))
                    && p.trait_xp.pairs().all(|r| r[0].trait_id < r[1].trait_id)
                    && p.trait_xp.iter().all(|r| trait_cost(&r.trait_id).flatten().is_some_and(|cost| r.xp_milli <= cost))
                    && p.earned_traits.iter().all(|t| trait_cost(t).is_some())
            })
            && self.deaths.iter().all(|d| {
                valid_owner(d.owner)
                    && valid_owner(d.captor)
                    && d.owner != d.captor
                    && d.day <= bounds.day
                    && d.cause <= 1
                    && d.identity.is_none_or(|id| death_identity_valid(d, id))
            })
    }
}

#[cfg(test)]
#[path = "lifecycle_unit_tests.rs"]
mod tests;
