//! Narrow naval-invasion catalog, preflight and live progress views.

pub use aoww_types::{NavalInvasionError, RouteView};

#[derive(Clone, Debug)]
pub struct CoastView {
    pub province: u32,
    pub controller: u16,
    /// Actual base level; coastal provinces without a port remain valid sources.
    pub port_level: u8,
}

#[derive(Clone, Debug)]
pub struct DivisionView {
    pub id: u32,
    pub source: u32,
    pub template_name: String,
    pub strength: i32,
    pub org: i32,
    /// Creation eligibility for this division, independent of target and caps.
    pub eligibility: Option<NavalInvasionError>,
}

#[derive(Clone, Debug, Default)]
pub struct NavalInvasionCatalog {
    pub sources: Vec<CoastView>,
    pub targets: Vec<CoastView>,
    pub divisions: Vec<DivisionView>,
}

#[derive(Clone, Debug, Default)]
pub struct NavalInvasionAssessment {
    pub prepare_days: u16,
    pub days_left: u16,
    pub plan_count: u32,
    pub plan_cap: u32,
    pub division_count: u32,
    pub division_cap: u32,
    /// Free hulls after current sailing, supply and actual trade reservations.
    pub convoys_free: i64,
    pub convoys_needed: u64,
    /// At most one route per selected source; no all-target route scan.
    pub routes: Vec<RouteView>,
    pub crossing_days: Option<u32>,
    /// Applicable to a draft only; existing plans have no creation action.
    pub create_error: Option<NavalInvasionError>,
    /// Drafts report the launch blocker after preparation; plans include Preparing.
    pub execute_error: Option<NavalInvasionError>,
    /// Current route/control/convoy blocker with the preparation countdown omitted.
    pub launch_error_after_prepare: Option<NavalInvasionError>,
}

#[derive(Clone, Debug)]
pub struct PlanView {
    pub id: u32,
    pub target: u32,
    pub divisions: Vec<u32>,
    pub assessment: NavalInvasionAssessment,
}

#[derive(Clone, Debug)]
pub struct SailingView {
    pub division: u32,
    pub source: u32,
    pub target: u32,
    pub arrive_day: u32,
    pub days_left: u32,
    pub convoys: u32,
    /// Arrival time passed: existing hourly beach combat may still be ongoing.
    pub fighting_for_beach: bool,
}

#[derive(Clone, Debug)]
pub struct LandingView {
    pub division: u32,
    pub province: u32,
    pub progress: f32,
    pub marines: bool,
}

#[derive(Clone, Debug)]
pub struct UnitLocationView {
    pub id: u32,
    pub province: u32,
    pub alive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NavalInvasionOverview {
    pub day: u32,
    pub plans: Vec<PlanView>,
    pub sailings: Vec<SailingView>,
    pub landings: Vec<LandingView>,
    /// Lets the current GUI session follow launched IDs after the plan disappears.
    pub units: Vec<UnitLocationView>,
}
