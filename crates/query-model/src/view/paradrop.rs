//! Narrow airborne-invasion catalog, sequential lift preview and live progress.

pub use super::naval_invasion::UnitLocationView;
pub use aoww_types::ParadropError;
use aoww_world::types::AirMission;

#[derive(Clone, Debug)]
pub struct DivisionView {
    pub id: u32,
    pub source: u32,
    pub template_name: String,
    pub strength: i32,
    pub org: i32,
    pub planes_needed: u32,
    pub can_paradrop: bool,
    pub eligibility: Option<ParadropError>,
}

#[derive(Clone, Debug)]
pub struct TargetView {
    pub province: u32,
    pub controller: u16,
}

#[derive(Clone, Debug)]
pub struct TransportView {
    pub id: u32,
    pub base_state: u16,
    pub count: u32,
    pub mission: AirMission,
    pub busy_days: u32,
    pub base_province: Option<u32>,
    /// Actual base, raid/flight reservation and idle mission eligibility.
    pub available: bool,
    pub distance_km: Option<f32>,
    pub in_range: Option<bool>,
    pub route_allowed: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct ParadropCatalog {
    /// Current division locations, independent of transport bases.
    pub sources: Vec<u32>,
    pub targets: Vec<TargetView>,
    pub divisions: Vec<DivisionView>,
    pub transports: Vec<TransportView>,
}

#[derive(Clone, Debug)]
pub struct MemberView {
    pub division: u32,
    pub planes_needed: u32,
    pub wings: Vec<u32>,
    pub error: Option<ParadropError>,
    /// The execute command prunes dead and foreign members without trying to lift them.
    pub removed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ParadropAssessment {
    pub prepare_days: u16,
    pub days_left: u16,
    pub plan_count: u32,
    pub plan_cap: u32,
    pub division_count: u32,
    pub division_cap: u32,
    pub transport_wings: u32,
    pub transport_planes: u32,
    pub idle_wings: u32,
    pub idle_planes: u32,
    pub planes_needed: u64,
    pub launchable: u32,
    pub remaining: u32,
    pub removed: u32,
    pub transports: Vec<TransportView>,
    /// Simulates id-order reservation of entire wings, as the actual command does.
    pub members: Vec<MemberView>,
    pub create_error: Option<ParadropError>,
    /// Only preparation or a missing plan rejects Execute; partial attempts stay legal.
    pub execute_error: Option<ParadropError>,
    pub launch_error_after_prepare: Option<ParadropError>,
}

#[derive(Clone, Debug)]
pub struct PlanView {
    pub id: u32,
    pub target: u32,
    pub divisions: Vec<u32>,
    pub selected_wings: Vec<u32>,
    pub assessment: ParadropAssessment,
}

#[derive(Clone, Debug)]
pub struct DropView {
    pub division: u32,
    pub province: u32,
    pub drop_day: u32,
    pub combat_days_left: u32,
    pub regain_days_left: u32,
    pub supply_grace_hours_left: u32,
}

#[derive(Clone, Debug)]
pub struct LiftView {
    pub wing: u32,
    pub base_state: u16,
    pub count: u32,
    pub until_day: u32,
    pub days_left: u32,
}

#[derive(Clone, Debug)]
pub struct AirborneWingView {
    pub wing: u32,
    pub base: u16,
    pub return_base: u16,
    pub phase: &'static str,
    pub departed: u32,
    pub survived: u32,
}

#[derive(Clone, Debug)]
pub struct AirborneFlightView {
    pub id: u64,
    pub plan: Option<u32>,
    pub division: u32,
    pub source: u32,
    pub target: u32,
    pub started_hour: u64,
    pub last_hour: u64,
    pub arrived: bool,
    pub cancelled: bool,
    pub delivered: u32,
    pub departed: u32,
    pub survived: u32,
    pub wings: Vec<AirborneWingView>,
    pub cancel_available: bool,
}

#[derive(Clone, Debug)]
pub struct AirborneOutcomeView {
    pub id: u64,
    pub division: u32,
    pub source: u32,
    pub target: u32,
    pub started_hour: u64,
    pub finished_hour: u64,
    pub departed: u32,
    pub delivered: u32,
    pub result: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct ParadropOverview {
    pub day: u32,
    pub plans: Vec<PlanView>,
    pub drops: Vec<DropView>,
    pub lifts: Vec<LiftView>,
    pub units: Vec<UnitLocationView>,
    pub flights: Vec<AirborneFlightView>,
    pub outcomes: Vec<AirborneOutcomeView>,
}
