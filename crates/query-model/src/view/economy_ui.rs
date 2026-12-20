//! Narrow, asset-free facts for economy and state panels.

use aoww_logistics::equipment_types::EquipmentType;

#[derive(Clone, Debug, Default)]
pub struct EquipmentMarketPanel {
    pub owner: u16,
    pub revision: u64,
    pub open: bool,
    pub free_factories: i64,
    pub max_factories: u8,
    pub inventory: Vec<MarketInventoryView>,
    pub offers: Vec<EquipmentOfferView>,
    pub contracts: Vec<EquipmentContractView>,
}

#[derive(Clone, Debug)]
pub struct MarketInventoryView {
    pub kind: EquipmentType,
    pub model: u32,
    pub model_name: Option<String>,
    pub equipment: Option<String>,
    pub stock: i64,
    pub offered: u32,
    pub price: u8,
    /// A row of captured stock, sold at its own (lower) price.
    pub captured: bool,
}

#[derive(Clone, Debug)]
pub struct EquipmentOfferView {
    pub seller: u16,
    pub seller_tag: String,
    pub kind: EquipmentType,
    pub model: u32,
    pub model_name: Option<String>,
    pub equipment: Option<String>,
    pub amount: u32,
    pub price: u8,
    pub unit_price: u32,
    pub blocked: Option<String>,
    pub captured: bool,
}

#[derive(Clone, Debug)]
pub struct EquipmentContractView {
    pub id: u32,
    pub seller: String,
    pub buyer: String,
    pub kind: EquipmentType,
    pub model: u32,
    pub model_name: Option<String>,
    pub equipment: Option<String>,
    pub unit_price: u32,
    pub remaining: u32,
    pub delivered: u64,
    pub sunk: u64,
    pub factories: u8,
    pub next_delivery: u32,
    pub cancellable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NavalPolicyPanel {
    pub owner: u16,
    pub revision: u64,
    pub ports: Vec<NavalPortPolicyView>,
    pub fleets: Vec<NavalFleetPolicyView>,
    pub scuttle_refits: Vec<(u64, String)>,
}

#[derive(Clone, Debug)]
pub struct NavalPortPolicyView {
    pub port: u32,
    pub priority: u8,
    pub enabled: bool,
}
#[derive(Clone, Debug)]
pub struct NavalFleetPolicyView {
    pub fleet: u32,
    pub priority: u8,
    pub split: bool,
    pub aggression: u8,
    pub aggression_error: Option<String>,
    pub readiness_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductionCategory {
    Infantry,
    Armor,
    Air,
}

impl ProductionCategory {
    pub fn for_equipment(t: EquipmentType) -> Self {
        match t {
            EquipmentType::Tanks | EquipmentType::ArmoredCar | EquipmentType::LandCruiser => Self::Armor,
            EquipmentType::Fighter
            | EquipmentType::Cas
            | EquipmentType::Bomber
            | EquipmentType::Transport
            | EquipmentType::Scout
            | EquipmentType::GuidedMissile
            | EquipmentType::BallisticMissile
            | EquipmentType::NuclearMissile
            | EquipmentType::SamMissile => Self::Air,
            _ => Self::Infantry,
        }
    }

    pub fn equipment(self) -> &'static [EquipmentType] {
        use EquipmentType::*;
        match self {
            Self::Infantry => &[
                InfantryWeapons,
                SupportEquipment,
                Artillery,
                Motorized,
                AntiTank,
                AntiAir,
                RocketArtillery,
                Mechanized,
                Train,
                ArmoredSupportVehicle,
                Helicopter,
                Motorbike,
                SelfPropelledSuperHeavyArtillery,
                SuperHeavyArtillery,
                RailwayGun,
            ],
            Self::Armor => &[Tanks, ArmoredCar, LandCruiser],
            Self::Air => &[Fighter, Cas, Bomber, Transport, Scout, GuidedMissile, BallisticMissile, NuclearMissile, SamMissile],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Default(EquipmentType),
    Model(u32),
}

pub struct ProductionOption {
    pub choice: Choice,
    pub model: Option<ProductionModel>,
    pub error: Option<String>,
    pub cost: i64,
    pub selected: bool,
}

pub struct ProductionModel {
    pub id: u32,
    pub name: String,
    pub version: u32,
    pub equipment: String,
}

pub struct ProductionRow {
    pub id: u32,
    pub priority: usize,
    pub equipment_type: EquipmentType,
    pub factories: u32,
    pub efficiency: u16,
    pub model_name: Option<String>,
    pub daily_output: f32,
    pub stock: i64,
    pub train_need: Option<f32>,
    pub convertible: bool,
    pub conversion_source: Option<String>,
}

pub struct ConversionOption {
    pub source: u32,
    pub name: String,
    pub stock: i64,
    pub captured: i64,
    pub ic_cost: i64,
    pub resources: [f64; aoww_world::res::N],
    pub selected: bool,
}

pub struct ProductionPanel {
    pub air_designer_available: bool,
    pub energy_policy: Result<serde_json::Value, String>,
    pub lines: Vec<ProductionRow>,
    pub picker: Vec<ProductionOption>,
    pub conversion_options: Vec<ConversionOption>,
    pub conversion_line: Option<u32>,
    pub revision: u64,
}

pub struct ProductionSummary {
    pub military: i32,
    pub used: u32,
    pub category_factories: [u32; 3],
    pub output_ic: f32,
    pub efficiency_cap: u16,
}

#[derive(Debug, PartialEq)]
pub struct StateDetails {
    pub state: usize,
    pub id: u32,
    pub province: u32,
    pub province_count: usize,
    pub owner: u16,
    pub capital_controller: u16,
    pub province_controller: u16,
    pub controllers: Vec<(u16, usize)>,
    pub cores: Vec<u16>,
    pub claims: Vec<u16>,
    pub terrain: String,
    pub province_vp: i32,
    pub manpower: Option<i64>,
    pub victory_points: i32,
    pub compliance: Option<u16>,
    pub factories: [aoww_intel::visibility::IntelCount; 3],
    pub deposits: Option<Vec<(usize, i32)>>,
}

pub struct LogisticsEquipment {
    pub produced_weekly: f64,
    pub need: i64,
    pub stock: i64,
    pub field: i64,
    pub training: i64,
    pub deficit: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResearchState {
    Researched,
    Researching,
    Available,
    Unavailable,
}

pub struct ResearchStatus {
    pub state: ResearchState,
    pub eligibility: aoww_types::outcomes::ResearchEligibility,
    pub preview_days: Option<u32>,
    pub bonus_hint: Option<String>,
}

pub struct ProductionFactoryAdjustment {
    pub equipment_type: EquipmentType,
    pub factories: u32,
    pub requested: u32,
    pub previous: u32,
}

pub struct TradeOfferView {
    pub seller: u16,
    pub offer: i32,
    pub bought: i32,
    pub convoys: f32,
}

/// One military industrial organization of a country, for its list.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct MioRowView {
    pub token: String,
    pub size: u16,
    pub funds: f64,
    pub size_up_cost: f64,
    pub points: u16,
    /// Unlocked trait tokens, in unlock order.
    pub traits: Vec<String>,
    /// Production line ids it manufactures for.
    pub lines: Vec<u32>,
    /// Visible and available.
    pub enabled: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct MioOrganizationView {
    #[serde(flatten)]
    pub summary: MioRowView,
    pub name: String,
    pub policy: Option<String>,
    pub tasks: u32,
    pub task_capacity: u32,
    pub task_capacity_enabled: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct MioTraitView {
    pub token: String,
    pub name: String,
    pub parents: Vec<String>,
    pub parents_needed: u32,
    pub mutually_exclusive: Vec<String>,
    pub unlocked: bool,
    pub available: bool,
    pub blocked: Option<String>,
    pub equipment_bonus: Vec<(String, f32)>,
    pub production_bonus: Vec<(String, f32)>,
    pub organization_modifier: Vec<(String, f32)>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct MioPolicyView {
    /// None is the explicit remove-policy choice.
    pub token: Option<String>,
    pub name: String,
    pub selected: bool,
    pub cost_hundredths: Option<i32>,
    pub cooldown_remaining_days: Option<u32>,
    pub available: bool,
    pub blocked: Option<String>,
    pub equipment_bonus: Vec<(String, Vec<(String, f32)>)>,
    pub production_bonus: Vec<(String, Vec<(String, f32)>)>,
    pub organization_modifier: Vec<(String, f32)>,
}

pub struct MioManagementPanel {
    pub country: u16,
    pub revision: u64,
    pub organizations: Vec<MioOrganizationView>,
    pub selected: Option<String>,
    pub traits: Vec<MioTraitView>,
    pub policies: Vec<MioPolicyView>,
    pub assignment_line: Option<u32>,
    pub assignments: Vec<MioAssignmentView>,
}

pub struct MioAssignmentView {
    pub organization: Option<String>,
    pub name: String,
    pub selected: bool,
    pub blocked: Option<String>,
}
