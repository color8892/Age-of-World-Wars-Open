//! Semantic government-panel rows and permissions, independent of GUI assets.

use crate::view::presentation::CountryAppearance;

#[derive(Clone, Debug)]
pub struct SubjectView {
    pub appearance: CountryAppearance,
    pub autonomy_state: String,
    pub freedom: u16,
}

/// A government in exile in the manage-exiles window: one the viewer hosts, or the viewer itself.
#[derive(Clone, Debug)]
pub struct ExileView {
    pub appearance: CountryAppearance,
    pub host: u16,
    /// Legitimacy, 0..100.
    pub legitimacy: f64,
    pub manpower: i64,
    /// Holds no capital: it cannot be reinstated yet.
    pub capitulated: bool,
    /// All its states are back with it, its host or its faction: legitimacy falls daily to 0,
    /// where it is reinstated.
    pub liberated: bool,
    /// The countries at war with it that hold its core provinces.
    pub occupiers: Vec<CountryAppearance>,
    /// The viewer hosts it and may reinstate it now.
    pub can_reinstate: bool,
    /// The viewer hosts it.
    pub hosted_by_viewer: bool,
    /// The viewer hosts it and may send it equipment now (`DiplomacyCommand::EquipExile`).
    pub can_equip: bool,
    /// Legitimacy rewards reached: division recruitment, air wings, and each exiled army leader level.
    pub divisions_unlocked: bool,
    pub air_unlocked: bool,
    pub leaders_unlocked: Vec<bool>,
    /// Its divisions still on their way to the host.
    pub escaping_divisions: usize,
    pub air_recruitment: Vec<ExileAirRecruitmentChoice>,
}

#[derive(Clone, Debug)]
pub struct ExileAirRecruitmentChoice {
    pub base_state: u16,
    pub base_name: String,
    pub wing_type: aoww_world::types::AirWingType,
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct OccupationStateView {
    pub id: u32,
    pub compliance: u16,
    pub resistance: u16,
    pub resistance_target: u16,
    pub garrison_coverage: u16,
}

#[derive(Clone, Debug)]
pub struct OccupationCountryView {
    pub appearance: CountryAppearance,
    pub total: usize,
    pub states: Vec<OccupationStateView>,
    pub law_key: String,
    pub law_icon: u16,
}

#[derive(Clone, Debug, Default)]
pub struct OccupationView {
    pub entries: Vec<OccupationCountryView>,
    pub default_law_key: String,
    pub default_law_icon: u16,
    pub template_name: Option<String>,
    pub garrison_coverage: u16,
}

#[derive(Clone, Debug)]
pub struct CountryFindView {
    pub tag: String,
    pub capital: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct StateFindView {
    pub id: u32,
    pub capital: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct FindView {
    pub countries: Vec<CountryFindView>,
    pub states: Vec<StateFindView>,
}

#[derive(Clone, Debug)]
pub struct DiplomacyRequestView {
    pub kind: aoww_diplomacy::requests::RequestKind,
    pub allowed: bool,
    pub feedback: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct MissileLendLeaseView {
    pub model: u32,
    pub name: String,
    pub equipment: String,
    pub stock: u32,
    pub producing: bool,
    pub pending: u64,
    /// Actual cargo already debited at departure; arrival losses are not yet settled.
    pub sailing: u64,
    pub lend_lease_cost: Option<f64>,
    pub blocked: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MissileOriginView {
    pub chain: Vec<String>,
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct MissileHoldingView {
    pub model: u32,
    pub equipment: String,
    pub count: u32,
    pub launcher: Option<u32>,
    pub origins: Vec<MissileOriginView>,
}

#[derive(Clone, Debug)]
pub struct MissileShipmentView {
    pub sender: u16,
    pub receiver: u16,
    pub model: u32,
    pub equipment: String,
    pub count: u32,
    pub convoys: u32,
    pub sailed: u32,
    pub arrives: u32,
    pub origins: Vec<MissileOriginView>,
}

#[derive(Clone, Debug)]
pub struct DiplomacyView {
    pub justification_error: Option<String>,
    pub declaration_error: Option<String>,
    pub embargoed: bool,
    pub embargo_toggle: Result<(), String>,
    pub embargo_cost_hundredths: i32,
    pub improving_relations: bool,
    pub improve_relations_toggle: Result<(), String>,
    pub improve_relations_cost_hundredths: i32,
    pub improve_relations_daily_hundredths: i32,
    pub appearance: Option<CountryAppearance>,
    pub pact_until: Option<(u32, u32, u32)>,
    pub pact_break: Result<(), aoww_types::outcomes::NapBreakRefusal>,
    pub requests: Vec<DiplomacyRequestView>,
    pub incoming: Option<aoww_diplomacy::requests::RequestKind>,
    pub release_states: usize,
    /// The player keeps a military attach矇 with this country.
    pub attache_sent: bool,
    pub volunteer_limit: u32,
    pub volunteers_send_allowed: bool,
    pub volunteers_sent: bool,
    /// The wing the player would lend this country as air volunteers, and its planes.
    pub air_volunteer_wing: Option<u32>,
    pub air_volunteer_planes: Option<u32>,
    /// The player's wings on loan to this country.
    pub air_volunteers_lent: Vec<u32>,
    pub kick_faction: Result<(), String>,
    pub faction_sharing: Vec<(String, bool, Option<String>)>,
    pub faction_theaters: Vec<(u32, String)>,
    /// Whether the player may lend-lease to this country now, and whether it already does.
    pub lend_lease: Result<(), aoww_economy::lend_lease::LendLeaseError>,
    pub lend_leasing: bool,
    pub missile_lend_lease: Vec<MissileLendLeaseView>,
    pub guarantee_allowed: bool,
    pub guaranteed: bool,
    pub callable_enemy: Option<u16>,
    pub divisions: aoww_intel::visibility::IntelCount,
    pub spirit_keys: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ColonialRecruitmentChoice {
    pub subject: String,
    pub template: u8,
    pub template_id: u32,
    pub name: String,
    pub manpower_share: f64,
    pub manpower: i64,
    pub days: u16,
    pub blocked: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct ColonialRecruitmentPanel {
    pub country: u16,
    pub revision: u64,
    pub choices: Vec<ColonialRecruitmentChoice>,
}

#[derive(Clone, Debug)]
pub struct PoliticalAdvisorView {
    pub source_index: usize,
    pub character: u32,
    pub advisor: u32,
    pub name_key: String,
    pub portrait: Option<String>,
    pub cost: i32,
}

#[derive(Clone, Debug, Default)]
pub struct PoliticsView {
    pub spirits: Vec<String>,
    pub advisor_holders: Vec<Option<(String, Option<String>)>>,
    pub advisor_candidates: Vec<PoliticalAdvisorView>,
    pub current_laws: Vec<(String, Option<String>)>,
    pub law_groups: Vec<PoliticalLawGroupView>,
}

#[derive(Clone, Debug)]
pub struct PoliticalLawGroupView {
    pub key: String,
    pub options: Vec<PoliticalLawOptionView>,
}

#[derive(Clone, Debug)]
pub struct PoliticalLawOptionView {
    pub key: String,
    pub cost: i32,
    pub enabled: bool,
    pub current: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionRow {
    Header(u16),
    Item(u16, u8, u32),
    Mission(u16, u32, Result<(), aoww_types::outcomes::MissionCompletionError>),
    Targeted(usize),
    Offer(usize),
    End,
}

#[derive(Clone, Debug)]
pub enum OperativeStatus {
    Empty,
    Recruiting { name: String, days_left: u16 },
    Training(u16),
    Captured { captor: Option<CountryAppearance>, days_left: u16 },
    Network,
    Operation(String),
    Mission { key: String, target: u16, anchor: Option<u16> },
    Ready,
}

#[derive(Clone, Debug)]
pub struct OperativeView {
    pub slot: u8,
    pub name: Option<String>,
    pub status: OperativeStatus,
    pub can_recruit: bool,
    pub can_retire: bool,
    pub traits: Vec<String>,
    pub nationalities: Vec<String>,
    pub effects: Vec<OperativeModifierView>,
    pub diagnostics: Vec<String>,
    pub xp_milli: u64,
    pub skill_level: Option<u8>,
    /// Trait id, accumulated thousandths of XP, required thousandths of XP.
    pub trait_progress: Vec<(String, u64, u64)>,
    pub refresh_days: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct OperativeCandidateView {
    pub id: u64,
    pub name: String,
    pub traits: Vec<String>,
    pub can_hire: bool,
    pub recruitment_days: u16,
    pub nationalities: Vec<String>,
    pub effects: Vec<OperativeModifierView>,
    pub diagnostics: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct OperativeModifierView {
    pub trait_id: String,
    pub key: String,
    pub value: f32,
    pub supported: bool,
}

#[derive(Clone, Debug)]
pub struct OperativeDeathView {
    pub name: Option<String>,
    pub slot: u8,
    pub captor: Option<CountryAppearance>,
    pub date: (u32, u32, u32),
    pub suicide: bool,
}

#[derive(Clone, Debug)]
pub enum OperationBlocker {
    Token(String),
    AlreadyToken(String),
    Resistance,
}

#[derive(Clone, Debug)]
pub struct IntelligenceOperationView {
    pub index: usize,
    pub key: String,
    pub icon: String,
    pub network_required: u16,
    pub visibility_rule: &'static str,
    pub operatives_required: u8,
    pub risk_chance: f32,
    pub extra_chance: f32,
    pub operative_slots: Vec<u8>,
    pub reason: Option<String>,
    pub can_cancel: bool,
    pub days: u32,
    pub days_left: Option<u32>,
    pub blocker: Option<OperationBlocker>,
    pub can_prepare: bool,
    pub preparation: Option<IntelligencePreparationView>,
    pub preparation_error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct IntelligencePreparationView {
    pub factor: f64,
    pub phases: Vec<String>,
    pub equipment: Vec<(String, u32, u32, u32, bool)>,
    pub factory_work: Vec<(u32, u64, u64)>,
    pub allocated_factories: u32,
    pub started: bool,
    pub legacy_paid: bool,
    pub refund_all_on_cancel: bool,
    pub coup_ideology: Option<String>,
    pub coup_state: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct CipherView {
    pub points: u64,
    pub threshold: u64,
    pub daily_half_points: u64,
    pub active_days: u16,
    pub working: bool,
    pub allowed: [bool; 3],
}

#[derive(Clone, Debug)]
pub struct CryptoUpgradeView {
    pub index: usize,
    pub key: String,
    pub level: usize,
    pub levels: usize,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum AgencyStatus {
    Absent,
    Creating(u16),
    Created,
}

#[derive(Clone, Debug)]
pub struct IntelligenceView {
    pub coordinated_strike: Option<CoordinatedStrikeView>,
    pub coordination: IntelligenceCoordinationView,
    pub recon: Vec<ReconCountryView>,
    /// Total national intelligence uses diplomatic and shared sources as well as recon.
    pub country_intel: Option<CountryIntelView>,
    /// Foreign research is already filtered by the observer's four intel gates.
    pub foreign_research: Option<crate::view::client::ForeignResearchIntel>,
    pub agency_name: Option<String>,
    pub agency_picture: Option<String>,
    pub agency_status: AgencyStatus,
    pub free_factories: i64,
    pub creation_factories: i64,
    pub creation_days: u16,
    pub can_create: bool,
    pub operative_count: usize,
    pub operative_capacity: usize,
    pub recruitment_days: u16,
    pub slot_upgrade: Option<usize>,
    pub slot_upgraded: bool,
    pub slot_upgrade_factories: i64,
    pub slot_upgrade_allowed: bool,
    pub upgrade_days: u16,
    pub upgrading_days: Option<u16>,
    pub operatives: Vec<OperativeView>,
    pub candidates: Vec<OperativeCandidateView>,
    pub operative_deaths: Vec<OperativeDeathView>,
    pub target: Option<CountryAppearance>,
    pub crypto_target: Option<CountryAppearance>,
    pub targets: Vec<CountryAppearance>,
    pub idle_operatives: usize,
    pub network: u16,
    pub network_details: Option<IntelligenceNetworkView>,
    pub network_posted: bool,
    pub can_assign_network: bool,
    pub operations: Vec<IntelligenceOperationView>,
    pub crypto_upgrading_days: Option<u16>,
    pub crypto_department: bool,
    pub cipher: Option<CipherView>,
    pub crypto_upgrades: Vec<CryptoUpgradeView>,
}

#[derive(Clone, Debug)]
pub struct NetworkAnchorView {
    pub state: u16,
    pub id: u32,
    pub name: String,
    pub eligible: bool,
    pub strength: f64,
    pub slots: Vec<u8>,
}
#[derive(Clone, Debug)]
pub struct NetworkStateView {
    pub id: u32,
    pub name: String,
    pub strength: f64,
    pub target_controlled: bool,
}
#[derive(Clone, Debug)]
pub struct OperationTokenView {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub intel_gain: f64,
    pub targeted_modifiers: Vec<String>,
    pub targeted_modifier_error: Option<String>,
}
#[derive(Clone, Debug)]
pub struct IntelligenceNetworkView {
    pub quiet: bool,
    pub target: u16,
    pub strength: u16,
    pub coverage: f64,
    pub legacy_unlocated: bool,
    pub legacy_tokens: Vec<String>,
    pub anchors: Vec<NetworkAnchorView>,
    pub nodes: Vec<NetworkStateView>,
    pub tokens: Vec<OperationTokenView>,
}

#[derive(Clone, Debug)]
pub struct CountryIntelView {
    pub appearance: crate::view::presentation::CountryAppearance,
    pub intel: aoww_intel::visibility::CountryIntel,
    pub capabilities: aoww_intel::visibility::IntelCapabilities,
    pub factories: [aoww_intel::visibility::IntelCount; 3],
    pub fuel: aoww_intel::visibility::IntelCount,
    pub manpower: aoww_intel::visibility::IntelCount,
    pub convoys: aoww_intel::visibility::IntelCount,
    pub divisions: aoww_intel::visibility::IntelCount,
    pub ships: aoww_intel::visibility::IntelCount,
    pub airwings: aoww_intel::visibility::IntelCount,
    pub counts: CountryIntelCounts,
    pub trade_amounts: Option<CountryTradeAmounts>,
    pub anti_air_reduction: Option<Vec<(u32, f64)>>,
    pub navy_categories: Option<Vec<String>>,
    pub raid_in_flight_warning: bool,
}

/// Each count is filtered before leaving the query. Lists carry no hidden
/// names or ids; fixed equipment/air categories are public vocabulary.
#[derive(Clone, Debug)]
pub struct IntelTypeCount {
    pub key: String,
    pub name: String,
    pub count: aoww_intel::visibility::IntelCount,
}
#[derive(Clone, Debug)]
pub struct CountryIntelCounts {
    pub trucks: aoww_intel::visibility::IntelCount,
    pub trains: aoww_intel::visibility::IntelCount,
    /// Native Supply is fulfillment, not an inventory. Its aggregate formula
    /// has no supported mapping; do not publish a fabricated integer total.
    pub supply: aoww_intel::visibility::IntelCount,
    pub army_manpower: aoww_intel::visibility::IntelCount,
    pub template_units: Option<Vec<IntelTypeCount>>,
    pub army_stockpile: Vec<IntelTypeCount>,
    /// Runtime fleet records are task forces; their native parent hierarchy
    /// is not retained, so the parent fleet count remains Unknown.
    pub fleets: aoww_intel::visibility::IntelCount,
    pub taskforces: aoww_intel::visibility::IntelCount,
    pub ship_types: Option<Vec<IntelTypeCount>>,
    pub navy_manpower: aoww_intel::visibility::IntelCount,
    /// Physical planes of each engine wing type, not the number of types/wings.
    pub airwing_types: Vec<IntelTypeCount>,
    pub air_manpower: aoww_intel::visibility::IntelCount,
}
#[derive(Clone, Debug)]
pub struct CountryTradeAmounts {
    pub imported: [i32; aoww_world::res::N],
    pub exported: [i32; aoww_world::res::N],
}

#[derive(Clone, Debug)]
pub struct IntelStateInspection {
    pub index: usize,
    pub id: u32,
    pub owner: u16,
    pub holder: u16,
    pub factories: [aoww_intel::visibility::IntelCount; 3],
    pub anti_air_reduction: Option<f64>,
    /// Public map geometry does not carry foreign construction/order details.
    pub capital: u32,
    pub provinces: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct ForeignFocusIntel {
    pub tree: Option<String>,
    pub completed: Option<Vec<String>>,
    pub current: Option<String>,
    pub progress_days: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct ReconCountryView {
    pub appearance: crate::view::presentation::CountryAppearance,
    /// Civilian, army, navy, air percentages contributed by air reconnaissance.
    pub levels: [f64; 4],
    pub provinces: Vec<u32>,
    pub fleets: Vec<u32>,
    pub ships: Vec<ReconShipView>,
}
#[derive(Clone, Debug)]
pub struct ReconShipView {
    pub ship: u64,
    pub zone: u16,
    pub fleet: u32,
    pub observed_hour: u64,
    pub quality: f64,
}

#[derive(Clone, Debug)]
pub struct CoordinatedStrikeChoiceView {
    pub region: u16,
    pub wing: u32,
    pub mission: u8,
    pub planes: u32,
    pub reason: Option<String>,
}
#[derive(Clone, Debug)]
pub struct CoordinatedStrikeResultView {
    pub region: u16,
    pub wing: u32,
    pub mission: u8,
    pub remaining: u16,
    pub attacks: usize,
    pub fuel_micro: u64,
    pub hull_damage: f64,
    pub status: u8,
    pub failure: String,
}
#[derive(Clone, Debug)]
pub struct CoordinatedStrikeView {
    pub operation: usize,
    pub choices: Vec<CoordinatedStrikeChoiceView>,
    pub results: Vec<CoordinatedStrikeResultView>,
}

#[derive(Clone, Debug)]
pub struct SpymasterCandidateView {
    pub country: u16,
    pub name: String,
    pub upgrades: u32,
    pub available: bool,
    pub reason: Option<String>,
}
#[derive(Clone, Debug)]
pub struct IntelligenceCoordinationView {
    pub spymaster: Option<u16>,
    pub spymaster_name: Option<String>,
    pub cooldown_days: u32,
    pub bonus_slots: usize,
    pub pp_cost: Option<i32>,
    pub initiative_cost: Option<f64>,
    pub candidates: Vec<SpymasterCandidateView>,
    pub emblems: Vec<String>,
    pub selected_emblem: Option<String>,
    pub emblem_editable: bool,
    pub share_plans: bool,
    pub show_allied_plans: bool,
    pub shared_plan_count: usize,
}
