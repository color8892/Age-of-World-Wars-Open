//! Saved physical fleet navigation routes and cursors.

use crate::save::serde_saveable;

/// Collection of active physical fleet navigation cursors.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalNavigationRuntime {
    pub fleets: Vec<FleetNavigation>,
}

/// Physical route cursor for one fleet, including coastal port endpoint when docked.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FleetNavigation {
    pub fleet: u64,
    pub owner: u16,
    pub last_hour: u64,
    pub route: Vec<u32>,
    pub leg: u32,
    pub progress_mm: u64,
    pub destination_zone: Option<u16>,
}

serde_saveable!(FleetNavigation, NavalNavigationRuntime);

impl FleetNavigation {
    /// Current physical province along `route` at `leg`.
    pub fn province(&self) -> Option<u32> {
        self.route.get(self.leg as usize).copied()
    }
}

impl NavalNavigationRuntime {
    /// Drop all navigation cursors owned by `owner`.
    pub fn clear(&mut self, owner: u16) {
        self.fleets.retain(|f| f.owner != owner);
    }
}
