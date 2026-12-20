//! Technology-sharing group memberships and per-country bonus changes.

use aoww_save::Bin;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TechSharingState {
    /// Per country: the technology sharing groups it belongs to.
    pub tech_sharing_groups: Vec<BTreeSet<String>>,
    /// Per country: `modify_tech_sharing_bonus` changes to its per-country share, by group.
    pub tech_sharing_changes: Vec<BTreeMap<String, f64>>,
}

impl TechSharingState {
    pub fn new(countries: usize) -> Self {
        Self { tech_sharing_groups: vec![BTreeSet::new(); countries], tech_sharing_changes: vec![BTreeMap::new(); countries] }
    }

    /// Save format section: memberships, then bonus changes. A read fails if a
    /// group is not `known` or a change is non-finite or zero.
    pub fn state(&mut self, b: &mut Bin, countries: usize, known: impl Fn(&str) -> bool) {
        b.vec_len(&mut self.tech_sharing_groups, countries);
        b.vec_len(&mut self.tech_sharing_changes, countries);
        if b.is_err() {
            return;
        }
        if self.tech_sharing_groups.iter().flatten().any(|id| !known(id))
            || self.tech_sharing_changes.iter().flatten().any(|(id, v)| !known(id) || !v.is_finite() || *v == 0.0)
        {
            b.fail("invalid technology sharing");
        }
    }
}

#[cfg(test)]
#[path = "tech_sharing_unit_tests.rs"]
mod tests;
