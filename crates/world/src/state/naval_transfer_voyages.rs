use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalTransferVoyage {
    pub ship: u64,
    pub owner: u16,
    pub target: Option<u32>,
    pub started_hour: u64,
    pub last_hour: u64,
    pub route: Vec<u32>,
    pub leg: u32,
    pub progress_mm: u64,
    pub destination: Option<u32>,
}

crate::serde_saveable!(NavalTransferVoyage);

impl NavalTransferPosition {
    pub fn province(&self) -> Option<u32> {
        self.route.get(self.leg as usize).copied()
    }
}

impl NavalTransferVoyage {
    pub fn position(&self) -> Option<u32> {
        self.route.get(self.leg as usize).copied()
    }
    pub fn cursor(&self) -> NavalTransferPosition {
        NavalTransferPosition { last_hour: self.last_hour, route: self.route.clone(), leg: self.leg, progress_mm: self.progress_mm }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavalTransferPosition {
    pub route: Vec<u32>,
    pub leg: u32,
    pub progress_mm: u64,
    pub last_hour: u64,
}

impl From<&aoww_navy::naval_navigation::FleetNavigation> for NavalTransferPosition {
    fn from(r: &aoww_navy::naval_navigation::FleetNavigation) -> Self {
        Self { route: r.route.clone(), leg: r.leg, progress_mm: r.progress_mm, last_hour: r.last_hour }
    }
}
