//! Owner-only physical named-hull locations and ordinary transfer activity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavalShipPositionView {
    pub ship: u64,
    pub fleet: Option<u32>,
    pub configured_port: Option<u32>,
    pub configured_base: Option<u32>,
    pub position: Option<u32>,
    pub next: Option<u32>,
    pub leg: Option<u32>,
    pub progress_mm: Option<u64>,
    pub last_hour: Option<u64>,
    pub physical_port: Option<u32>,
    pub transfer_kind: Option<&'static str>,
    pub target_fleet: Option<u32>,
    pub destination: Option<u32>,
    pub blocked: Option<bool>,
    pub status: &'static str,
    pub reserve_ready: bool,
    pub manual_transfer_available: bool,
    pub transfer_unavailable: Option<String>,
}

/// An owned physical contributor, before battle aggregation/cap and pending
/// commander bonuses. This is not a prediction of final combat damage.
#[derive(Clone, Debug)]
pub struct NavalShoreSourceView {
    pub ship: u64,
    pub fleet: u32,
    pub province: u32,
    pub heavy: f32,
    pub light: f32,
    pub raw_fraction: f64,
}
