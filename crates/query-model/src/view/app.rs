//! Application query replies: semantics and copied command previews, without a World.

/// Assigned mission counts, with no hidden original count beside the guard.
#[derive(Clone, Debug)]
pub struct ZoneMissionIntel {
    pub owner: u16,
    /// Runtime AirMission/NavalMission discriminant, not the native array index.
    pub mission: u8,
    pub count: aoww_intel::visibility::IntelCount,
}
#[derive(Clone, Debug, Default)]
pub struct ZoneIntelView {
    pub zone: u16,
    pub own_assigned_planes: u64,
    pub own_assigned_ships: u64,
    pub own_based_planes: u64,
    pub own_based_ships: u64,
    pub mission_counts: Vec<ZoneMissionIntel>,
    /// Exact identities from still-valid individual observations only.
    pub observed_ships: Vec<u64>,
    /// Proven activity, without claiming a strength ratio or supremacy winner.
    pub activity_countries: Vec<u16>,
}

/// A focus catalog selected by the player's current world, with snapshot progress.
pub struct FocusPanelView<'a> {
    pub bypass: Vec<bool>,
    pub tree: &'a aoww_data::focus::FocusTree,
    pub done: &'a [bool],
    pub current: Option<(u16, u32)>,
    pub allowed: &'a [bool],
}

pub struct ActiveFocusView {
    pub name_key: String,
    pub icon_key: String,
    pub days_left: u32,
}

pub struct OccupationLawChoice {
    pub index: usize,
    pub name_key: String,
    pub selected: bool,
    pub error: Option<String>,
}

/// Conditions in the same order as the application's alert strip.
pub enum AlertCondition {
    Diplomacy { from: u16, kind: u8, country_key: String, kind_key: &'static str, days_left: u32 },
    LosingWar { lost: i64, wars: u16 },
    War { wars: u16 },
    Equipment { divisions: u32, strength_percent: u32 },
    Supply { disconnected_hubs: usize },
}

/// Preview of adding the selected divisions to an existing army.
pub enum ArmyAddition {
    MissingArmy,
    EmptySelection,
    NoEligibleDivisions,
    AlreadyMembers,
    Capacity { after: usize, capacity: usize, added: usize },
    Ready { divisions: Vec<u32>, added: usize },
}

pub enum ArmyGroupJoin {
    MissingArmy,
    Rejected,
    AlreadyMember,
    Ready,
}

pub enum GeneralAppointment {
    Invalid,
    Capacity { current: usize, capacity: usize },
    Ready,
}

/// The line data needed to draw a player's saved battle plans.
pub struct BattlePlanLineView {
    pub id: u32,
    pub kind: aoww_world::state::battle_plan::LineKind,
    pub active: bool,
    pub path: Vec<u32>,
    pub border_enemy: Option<u16>,
}

pub struct BattlePlanForecastView {
    pub root_path: Vec<u32>,
    pub layers: Vec<Vec<u32>>,
}

pub struct HubMotorizationPreview {
    pub next_level: u8,
    pub cost_delta: i64,
    pub trucks: i64,
    pub affordable: bool,
}

pub struct RailwayBuildPreview {
    pub levels: u8,
    pub projects: usize,
}

pub enum MapBuildingPreview {
    NoState,
    NotAllowed,
    Available { state: u32, levels: i32 },
}
