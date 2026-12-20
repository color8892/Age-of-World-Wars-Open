//! Parent-fleet organizational hierarchy above task-force `FleetId`s.

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;
use std::collections::BTreeSet;

/// Named parent fleet grouping task forces under an optional admiral.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalParentFleet {
    pub id: u32,
    pub owner: u16,
    pub name: String,
    pub admiral: Option<u32>,
    pub taskforces: Vec<u32>,
}

impl Saveable for NavalParentFleet {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self);
    }
}

/// Persistent parent-fleet roster and per-country observation coverage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavalOrganization {
    pub next_id: u32,
    pub parents: Vec<NavalParentFleet>,
    pub observed: BTreeSet<u16>,
}

impl Default for NavalOrganization {
    fn default() -> Self {
        Self { next_id: 1, parents: Vec::new(), observed: BTreeSet::new() }
    }
}

impl Saveable for NavalOrganization {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.next_id);
        b.vec(&mut self.parents);
        let mut observed: Vec<u16> = self.observed.iter().copied().collect();
        b.vec(&mut observed);
        if observed.pairs().any(|w| w[0] >= w[1]) {
            b.fail("duplicate or unordered naval organization coverage");
        }
        if !b.writing() && !b.is_err() {
            self.observed = observed.into_iter().collect();
        }
    }
}

/// Parent-fleet name policy: non-empty, <= 256 UTF-8 bytes, no control chars.
pub fn valid_parent_fleet_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control)
}

impl NavalOrganization {
    /// Parent fleets belonging to `owner`.
    pub fn parent_fleets(&self, owner: u16) -> Vec<&NavalParentFleet> {
        self.parents.iter().filter(|p| p.owner == owner).collect()
    }

    /// Parent fleet containing `taskforce`, if any.
    pub fn taskforce_parent(&self, taskforce: u32) -> Option<u32> {
        self.parents.iter().find(|p| p.taskforces.binary_search(&taskforce).is_ok()).map(|p| p.id)
    }

    /// Reassign sorted task-force `ids` into `parent`, removing emptied source parents.
    pub fn move_children(&mut self, parent: u32, ids: &[u32]) {
        let moved_from: BTreeSet<u32> = self
            .parents
            .iter()
            .filter(|p| p.id != parent && p.taskforces.iter().any(|id| ids.binary_search(id).is_ok()))
            .map(|p| p.id)
            .collect();
        for p in &mut self.parents {
            if p.id != parent {
                p.taskforces.retain(|id| ids.binary_search(id).is_err());
            }
        }
        self.parents.retain(|p| !moved_from.contains(&p.id) || !p.taskforces.is_empty());
        if let Some(row) = self.parents.iter_mut().find(|p| p.id == parent) {
            row.taskforces.extend_from_slice(ids);
            row.taskforces.sort_unstable();
            row.taskforces.dedup();
        }
    }

    /// Rename `parent` if present, returning an error otherwise.
    pub fn rename_parent(&mut self, parent: u32, name: &str) -> Result<(), String> {
        let row = self.parents.iter_mut().find(|p| p.id == parent).ok_or("owned parent fleet missing")?;
        row.name = name.into();
        Ok(())
    }

    /// Assign or clear `admiral` on `parent`, clearing any previous assignment of the same admiral.
    pub fn set_admiral(&mut self, parent: u32, admiral: Option<u32>) -> Result<(), String> {
        if let Some(ch) = admiral {
            for p in &mut self.parents {
                if p.admiral == Some(ch) {
                    p.admiral = None;
                }
            }
        }
        let row = self.parents.iter_mut().find(|p| p.id == parent).ok_or("owned parent fleet missing")?;
        row.admiral = admiral;
        Ok(())
    }
}
