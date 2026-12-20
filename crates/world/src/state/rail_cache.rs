use aoww_logistics::rail_solver::{RailInputs, RailOutputs};

#[derive(Default)]
pub struct RailCounts {
    pub lookups: u64,
    pub misses: u64,
    pub hits: u64,
}

pub struct RailCache {
    pub entry: Option<(RailInputs, RailOutputs)>,
    pub counts: RailCounts,
    pub profile: bool,
}

impl Default for RailCache {
    fn default() -> Self {
        Self { entry: None, counts: Default::default(), profile: std::env::var_os("AOWW_SUPPLY_RAIL_PROFILE").is_some() }
    }
}

impl Clone for RailCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl RailCache {
    pub fn is_empty(&self) -> bool {
        self.entry.is_none()
    }
}
