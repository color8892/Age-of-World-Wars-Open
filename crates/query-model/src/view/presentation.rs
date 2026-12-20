//! Narrow display data for country appearance and military overviews.

#[derive(Clone, Debug)]
pub struct CountryAppearance {
    pub country: u16,
    pub original_tag: String,
    pub cosmetic_tag: Option<String>,
    pub party: String,
    pub name_keys: Vec<String>,
    pub flag_paths: Vec<String>,
    pub flag_cache_key: String,
    pub ui_color: [u8; 3],
}

pub struct FleetView {
    pub id: u32,
    pub name: Option<String>,
    pub mission: aoww_world::types::NavalMission,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
}

pub struct WingView {
    pub id: u32,
    pub name: Option<String>,
    pub wing_type: aoww_world::types::AirWingType,
    pub count: u32,
}

pub struct NavyAirView {
    pub fleets: Vec<FleetView>,
    pub wings: Vec<WingView>,
    pub planes: u32,
}

pub struct NavalDesignView {
    pub hull: String,
    pub variant: Option<String>,
    pub name: String,
    pub cost: f32,
    pub max_dockyards: u32,
}
pub struct NavalWorkView {
    pub id: u64,
    pub ship: Option<u64>,
    pub hull: String,
    pub variant: Option<String>,
    pub name: String,
    pub port: u32,
    pub dockyards: u32,
    pub allocated: u32,
    pub progress: f32,
    pub cost: f32,
    pub paused: bool,
    pub status: String,
}
#[derive(Default)]
pub struct NavalShipSupportView {
    pub organisation: Option<(f32, f32)>,
    pub sources: Vec<u64>,
    pub general_ratio: f64,
    pub repair_ratio: f64,
    pub recovery_refusal: Option<String>,
    pub source_refusal: Option<String>,
    pub general_capacity: f32,
    pub repair_capacity: f32,
    pub crew: Option<(u32, u32)>,
}
pub struct NavalShipView {
    pub id: u64,
    pub name: String,
    pub hull: String,
    pub variant: Option<String>,
    pub hp: f32,
    pub hp_max: f32,
    pub port: Option<u32>,
    pub status: String,
    pub repair_paused: bool,
    pub repair_dockyards: u32,
    /// Saved per-ship factor, threshold-derived level 0..4, and training cap.
    pub experience: f32,
    pub experience_level: u8,
    pub training_max: f32,
    pub support: NavalShipSupportView,
}
pub struct NavalYardView {
    pub dockyards: u32,
    pub daily_used: u32,
    pub repair_limit: u32,
    pub ports: Vec<(u32, u32)>,
    pub designs: Vec<NavalDesignView>,
    pub work: Vec<NavalWorkView>,
    pub ships: Vec<NavalShipView>,
}

pub struct DoctrineNodeView {
    pub id: String,
    pub name_key: String,
    pub icon: Option<String>,
    pub chosen: bool,
}

pub struct DoctrineView {
    pub adopted: Vec<Option<DoctrineNodeView>>,
    pub folder: usize,
    pub choices: Vec<DoctrineNodeView>,
    pub banks: Vec<DoctrineBankView>,
    pub sub_choices: Vec<DoctrineSubView>,
}
#[derive(Clone)]
pub struct DoctrineSubView {
    pub track: String,
    pub doctrine: String,
    pub name_key: String,
    pub chosen: bool,
    pub selectable: bool,
    pub xp_cost: i32,
    pub xp_type: String,
    pub mastery_milli: u32,
    pub unlocked: u16,
    pub rewards: usize,
    pub completed: bool,
}
#[derive(Clone)]
pub struct DoctrineBankView {
    pub track: String,
    pub reserve_milli: u32,
    pub withdrawable_milli: u32,
}

pub struct PeaceStateView {
    pub index: usize,
    pub state_id: u32,
    pub civilian: i32,
    pub military: i32,
    pub dockyards: i32,
    pub demands: Vec<PeaceDemandView>,
    pub bids: Vec<PeaceBidView>,
    pub can_withdraw: bool,
}

pub struct PeaceDemandView {
    pub recipient: u16,
    pub recipient_tag: String,
    pub action: aoww_world::state::peace::PeaceAction,
    pub cost: f64,
    pub reason: Option<String>,
}

pub struct PeaceBidView {
    pub bidder: String,
    pub recipient: String,
    pub action: aoww_world::state::peace::PeaceAction,
    pub cost: f64,
    pub contests: u32,
    pub settled: bool,
}

pub struct PeaceParticipantView {
    pub country: String,
    pub contribution: f64,
    pub allocation: f64,
    pub granted: f64,
    pub spent: f64,
    pub available: f64,
    pub submitted: bool,
    pub done: bool,
}

pub struct PeaceView {
    pub defeated: u16,
    pub appearance: Option<CountryAppearance>,
    pub remaining_days: u32,
    pub states: Vec<PeaceStateView>,
    pub turn: u32,
    pub participants: Vec<PeaceParticipantView>,
    pub submit_reason: Option<String>,
    pub done_reason: Option<String>,
}

pub struct CountryMilitaryView {
    pub appearance: CountryAppearance,
    pub divisions: aoww_intel::visibility::IntelCount,
    pub factories: aoww_intel::visibility::IntelCount,
}

pub struct FactionView {
    pub leader: u16,
    pub appearance: Option<CountryAppearance>,
    pub history_name: Option<String>,
    pub members: Vec<CountryMilitaryView>,
    pub theater_management: Option<FactionTheaterManagementView>,
}

#[derive(Clone, Debug)]
pub struct FactionTheaterManagementView {
    pub initiative: f64,
    pub commanders: Vec<(u32, String)>,
    pub regions: Vec<(u16, String)>,
    pub appointments: Vec<(u32, u32, Vec<u16>, Vec<u16>)>,
}

pub struct WarView {
    pub first_enemy: Option<CountryAppearance>,
    pub enemy_count: usize,
    pub own: Vec<CountryMilitaryView>,
    pub enemies: Vec<CountryMilitaryView>,
    pub own_divisions: aoww_intel::visibility::IntelCount,
    pub enemy_divisions: aoww_intel::visibility::IntelCount,
}

pub struct LabelRegion {
    pub country: usize,
    pub provinces: Vec<u32>,
}

pub struct CounterView {
    /// Uniform stack kind only when existing local-contact/template visibility
    /// authorizes every member. Mixed/unknown stacks expose no guessed kind.
    pub kind: Option<aoww_world::types::DivisionKind>,
    pub province: usize,
    pub country: u16,
    pub count: aoww_intel::visibility::IntelCount,
    pub strength: Option<f32>,
    pub org: Option<f32>,
}

pub struct AirWingOrders {
    pub id: u32,
    pub name: Option<String>,
    pub count: u32,
    pub wing_type: aoww_world::types::AirWingType,
    pub mission: aoww_world::types::AirMission,
    pub target_zone: Option<u16>,
    pub missions: Vec<(u8, aoww_world::types::AirMission)>,
    pub assessment: AirOperationAssessment,
    pub models: Vec<(u32, String, u32)>,
    pub named_model_kinds: Option<usize>,
    pub carrier: Option<CarrierAirBaseView>,
    pub carrier_choices: Vec<CarrierAirBaseView>,
    pub airborne_planes: u32,
    pub recovery_hour: Option<u64>,
    pub airport_fuel: Option<crate::view::airport_fuel::AirportFuelView>,
    pub experience: f64,
    pub experience_level: u8,
    pub training_max: f64,
    pub training_fuel_estimate: Option<f64>,
    pub training_fuel_used: Option<i64>,
    pub training_settled_day: Option<u32>,
    pub mission_fuel_estimate: Option<f64>,
    pub mission_fuel_used: Option<i64>,
    pub flight_settled_day: Option<u32>,
    pub flight_settled_mission: Option<aoww_world::types::AirMission>,
    pub fuel_shortfall: bool,
    pub completion_day: Option<u32>,
    pub completed_sorties: f64,
}

#[derive(Clone, Debug)]
pub struct CarrierAirBaseView {
    /// Regional aircraft base can exist without naval-battle aviation capability.
    pub naval_combat_air: bool,
    pub mega_carrier: bool,
    pub generic_sortie: Option<aoww_types::outcomes::CarrierSortieModifiers>,
    pub fighter_sortie: Option<aoww_types::outcomes::CarrierSortieModifiers>,
    pub ship: u64,
    pub name: String,
    pub capacity: u32,
    pub planes: u64,
    pub province: Option<u32>,
    pub available: bool,
    /// Only populated when previewing this particular wing's embark order.
    pub embark_blocked: Option<String>,
    pub offensive_stance: u8,
    pub stance_choices: Vec<(u8, f32)>,
    pub last_cycle_hour: Option<u64>,
    pub cycle_hours: u32,
    pub last_sorties: u32,
    pub last_air_losses: u32,
    pub last_fuel_used: i64,
    /// Actual accepted aviation damage and sinking credits in the current report window.
    pub air_damage: f32,
    pub air_sunk: Vec<(u64, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirOperationAssessment {
    pub blocked: Option<aoww_types::outcomes::AirMissionBlock>,
    pub coverage: f64,
    pub weather: f64,
    pub night_fraction: f64,
    pub night_effect: f64,
    pub efficiency: u8,
    pub sorties: u32,
}

pub struct ShipOrders {
    pub id: u64,
    pub name: String,
    pub hp: f32,
    pub hp_max: f32,
}

pub struct FleetOrders {
    pub id: u32,
    pub base_prov: u32,
    pub target_zone: Option<u16>,
    pub mission: aoww_world::types::NavalMission,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
    pub ships: Vec<ShipOrders>,
    pub has_named_fleet: bool,
    /// Exact original split selection, including the legacy fleet count limit.
    pub split_ships: Option<Vec<u64>>,
    pub hold: Option<FleetHoldOrders>,
}

/// Copied owner-only intent; a return destination does not imply arrival.
pub struct FleetHoldOrders {
    pub stay: bool,
    pub port: Option<u32>,
    pub blocked: bool,
}

pub struct ProvinceDescription {
    pub terrain_key: String,
    pub state_id: Option<u32>,
    pub controller_tag: Option<String>,
    pub divisions: aoww_intel::visibility::IntelCount,
}

pub enum SelectionOrderTarget {
    Front { enemy: u16, country_tag: String },
    Move { state_id: Option<u32> },
}

pub enum MapContextAction {
    State,
    Select,
    Build,
    DeletePlan,
    Country,
    Declare,
    Center,
}

pub struct BorderPreview {
    pub enemy: u16,
    pub path: Option<Vec<u32>>,
}

/// A country a bookmark offers, as the bookmark describes it.
#[derive(Clone)]
pub struct BookmarkCountry {
    pub tag: String,
    pub minor: bool,
    /// Localisation key of its history text.
    pub history: String,
    /// National spirits and focuses the bookmark shows for it.
    pub ideas: Vec<String>,
    pub focuses: Vec<String>,
}

/// A start date from `common/bookmarks`.
pub struct Bookmark {
    pub name: String,
    pub desc: String,
    pub date: (u32, u32, u32),
    pub picture: String,
    /// Majors first, as listed.
    pub countries: Vec<BookmarkCountry>,
    pub default_country: String,
}

/// What the country selection shows about a country.
#[derive(Clone, Default)]
pub struct CountryInfo {
    /// Leader's localisation key and portrait (a sprite or a texture path).
    pub leader: Option<(String, String)>,
    /// Ruling party (e.g. `fascism`) and its sub-ideology (`nazism`).
    pub party: String,
    pub ideology: String,
    pub elections: bool,
}
