//! Player-facing special-project state. Renderers consume these values without accessing World.

#[derive(Debug, Clone, Default)]
pub struct SpecialProjectPanel {
    pub country: u16,
    pub breakthroughs: Vec<(String, f64)>,
    pub facilities: Vec<FacilityView>,
    pub support_targets: Vec<SupportTargetView>,
    pub supporting: Vec<SupportScientistView>,
    pub faction_sharing_bonus: f64,
    pub equipment_rewards: Vec<EquipmentRewardView>,
}

#[derive(Debug, Clone)]
pub struct EquipmentRewardView {
    pub id: u64,
    pub name: String,
    pub prefix: String,
    pub project: Option<String>,
    pub equipment: String,
    pub instant: bool,
    pub stats: Vec<(String, f64)>,
}

#[derive(Debug, Clone)]
pub struct FacilityView {
    pub id: u32,
    pub province: u32,
    pub specialization: u8,
    pub specialization_id: String,
    pub scientist: Option<String>,
    pub scientist_level: u8,
    pub injured_days: u32,
    pub damage: f64,
    pub supporters: u32,
    pub support_speed: f64,
    pub candidates: Vec<(u32, String, u8)>,
    pub recruit_cost: f64,
    pub can_recruit: bool,
    pub active_project: Option<String>,
    pub progress: f64,
    pub iteration_days: f64,
    pub prototype_time: u32,
    pub projects: Vec<ProjectView>,
}

#[derive(Debug, Clone)]
pub struct ProjectView {
    pub id: u16,
    pub token: String,
    pub completed: bool,
    pub progress: f64,
    pub blocked: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScientistView {
    pub id: String,
    pub name: String,
    pub skills: Vec<(String, u8)>,
    pub traits: Vec<String>,
    pub injured_days: u32,
    pub facility: Option<u32>,
    pub support_facility: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SupportTargetView {
    pub facility: u32,
    pub host: String,
    pub project: String,
    pub specialization: String,
    pub filled: u32,
    pub limit: u32,
    pub candidates: Vec<SupportCandidateView>,
}
#[derive(Debug, Clone)]
pub struct SupportCandidateView {
    pub scientist: u32,
    pub id: String,
    pub name: String,
    pub level: u8,
}
#[derive(Debug, Clone)]
pub struct SupportScientistView {
    pub scientist: u32,
    pub id: String,
    pub name: String,
    pub facility: u32,
    pub host: String,
    pub project: String,
    pub active: bool,
}
