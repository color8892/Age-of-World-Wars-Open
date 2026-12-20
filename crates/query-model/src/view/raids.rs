//! Raid data exposed to player interfaces without access to mutable World state.
#[derive(Clone, Debug, Default)]
pub struct RaidPanel {
    pub country: u16,
    pub types: Vec<RaidTypeView>,
    pub active: Vec<RaidView>,
    pub history: Vec<RaidResultView>,
    pub available_nukes: [u32; 2],
    pub allocated_command_power: f64,
    pub nuclear_progress: [f64; 2],
    pub nuclear_daily_rate: [f64; 2],
    pub reactors: Vec<ReactorView>,
    pub nuclear_strikes: Vec<NuclearStrikeView>,
    pub nuclear_history: Vec<NuclearResultView>,
    pub missile_models: Vec<MissileModelView>,
    pub missile_launchers: Vec<MissileLauncherView>,
    pub missile_orders: Vec<MissileOrderView>,
    pub missile_production: Vec<MissileProductionLineView>,
    pub missile_flights: Vec<MissileFlightView>,
    pub missile_results: Vec<MissileFlightView>,
    pub missile_targets: Vec<u32>,
    pub sam_policy: (u8, Vec<u8>),
}
#[derive(Clone, Debug)]
pub struct MissileModelView {
    pub design: u32,
    pub name: String,
    pub equipment: String,
    pub available: u32,
    pub range_km: f64,
    pub speed_kmh: f64,
    pub production_ready: bool,
}
#[derive(Clone, Debug)]
pub struct MissileLauncherView {
    pub id: u32,
    pub state: Option<u32>,
    pub ship: Option<u64>,
    pub slot: u32,
    pub province: Option<u32>,
    pub name: String,
    pub design: Option<u32>,
    pub equipment: Option<String>,
    pub count: u32,
    pub capacity: u32,
    pub available: bool,
    pub busy: bool,
    pub conventional: bool,
    pub sam_enabled: bool,
}
#[derive(Clone, Debug)]
pub enum MissileOrderKind {
    Create { state: Option<u32>, ship: Option<u64>, slot: u32 },
    Load { launcher: u32, design: u32, amount: u32, before: u32 },
    Unload { launcher: u32, amount: u32, before: u32 },
    Production { equipment: String, factories: u32 },
    SamPolicy { mapping: u8, targets: Vec<u8> },
    SamLauncher { launcher: u32, enabled: bool },
}
#[derive(Clone, Debug)]
pub struct MissileOrderView {
    pub name: String,
    pub blocked: Option<String>,
    pub order: MissileOrderKind,
}
#[derive(Clone, Debug)]
pub struct MissileProductionLineView {
    pub id: u32,
    pub design: u32,
    pub equipment: String,
    pub factories: u32,
}
#[derive(Clone, Debug)]
pub struct MissileFlightView {
    pub id: u32,
    pub launcher: u32,
    pub target: u32,
    pub design: u32,
    pub equipment: String,
    pub amount: u32,
    pub mission: String,
    pub launched_hour: u64,
    pub due_hour: u64,
    pub remaining_hours: u64,
    pub payload: f64,
    pub effective_payload: Option<f64>,
    pub damage: Option<[u32; 4]>,
}
#[derive(Clone, Debug)]
pub struct NuclearStrikeView {
    pub id: u32,
    pub actor: u16,
    pub target: u32,
    pub weapon: String,
    pub launched_hour: u64,
    pub due_hour: u64,
    pub remaining_hours: u64,
}
#[derive(Clone, Debug)]
pub struct NuclearResultView {
    pub strike: NuclearStrikeView,
    pub victim: u16,
    pub strength_damage: i64,
    pub aircraft_lost: u32,
    pub war_support_lost: f64,
}
#[derive(Clone, Debug)]
pub struct ReactorView {
    pub state: u32,
    pub building: String,
    pub levels: u8,
    pub damaged: u8,
    pub damage_fraction: f64,
}
#[derive(Clone, Debug)]
pub struct RaidTypeView {
    pub id: String,
    pub category: String,
    pub prepare_days: u32,
    pub command_power: f64,
    pub cooldown_days: u32,
    pub once: bool,
    pub icon: String,
    pub equipment: Vec<(String, u32)>,
}
#[derive(Clone, Debug)]
pub struct RaidView {
    pub id: u32,
    pub raid_type: String,
    pub target: u32,
    pub source: u32,
    pub victim: u16,
    pub unit_kind: String,
    pub unit: u32,
    pub risk: u8,
    pub preparation: u32,
    pub prepare_days: u32,
    pub launched: bool,
    pub remaining_hours: u32,
    pub chances: Option<[f64; 3]>,
    pub launch_blocked: Option<String>,
    pub equipment: Vec<(String, u32, u32)>,
    pub launched_hour: Option<u64>,
    pub arrival_hour: Option<u64>,
    pub travel: Option<RaidTravelView>,
    pub route: Option<RaidRouteView>,
    pub target_leader: Option<u32>,
    pub target_capture: Option<u64>,
    pub source_ship: Option<u64>,
    pub returning: bool,
    pub return_destination: Option<u32>,
    pub return_blocked: bool,
    pub result: Option<String>,
    pub missile: Option<(u32, String, u32)>,
}
#[derive(Clone, Copy, Debug)]
pub struct RaidTravelView {
    pub distance_km: f64,
    pub range_km: Option<f64>,
    pub speed_kmh: f64,
    pub hours: u32,
}
#[derive(Clone, Debug)]
pub struct RaidRouteView {
    pub mode: String,
    pub provinces: Vec<u32>,
    pub current_province: Option<u32>,
    pub leg: u32,
    pub remaining_km: f64,
    pub blocked: bool,
}
#[derive(Clone, Debug)]
pub struct RaidResultView {
    pub id: u32,
    pub raid_type: String,
    pub target: u32,
    pub victim: u16,
    pub day: u32,
    pub hour: u64,
    pub outcome: String,
    pub chances: [f64; 3],
    pub target_leader: Option<u32>,
    pub target_capture: Option<u64>,
    pub source_ship: Option<u64>,
}
#[derive(Clone, Debug)]
pub struct CapturedLeaderRaidTargetView {
    pub character: u32,
    pub capture_id: u64,
    pub name: String,
    pub province: u32,
    pub captor: u16,
}
#[derive(Clone, Debug)]
pub struct RaidCandidateView {
    pub source: u32,
    pub unit_kind: String,
    pub unit: u32,
    pub source_ship: Option<u64>,
    pub name: String,
    pub blocked: Option<String>,
    pub travel: Option<RaidTravelView>,
    pub route: Option<RaidRouteView>,
}
