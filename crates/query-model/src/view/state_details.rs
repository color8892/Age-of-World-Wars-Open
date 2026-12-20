//! Owned state operations and physical building conditions, projected for clients.
use aoww_country::ai::BuildingKind;
use aoww_types::WeatherCondition;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildingCondition {
    pub kind: BuildingKind,
    /// Operational levels. A partially damaged facility is inactive; reactor
    /// fractional carry does not disable an entire level until it accumulates.
    pub working_thousandths: u32,
    /// Physical damage records, including fractional facility/reactor damage.
    pub damaged_thousandths: u32,
    pub queued_repairs: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateOccupation {
    pub country: u16,
    pub law_key: String,
    pub template_name: Option<String>,
    pub compliance: u16,
    pub resistance: u16,
    pub resistance_target: u16,
    pub garrison_coverage: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateLiveDetails {
    /// Runtime state index for commands; id is the source game's state id.
    pub state: u16,
    pub id: u32,
    pub province: u32,
    pub state_controlled: bool,
    /// The selected province's current simulated condition, never a terrain guess.
    pub weather: Option<WeatherCondition>,
    /// State buildings require capital control; provincial totals cover only
    /// provinces controlled by the player. Foreign damage is not revealed.
    pub buildings: Option<Vec<BuildingCondition>>,
    pub repair_error: Option<String>,
    pub occupation: Option<StateOccupation>,
    /// Current holder only. Entitlement is not an immediately free reserve;
    /// mobilized includes people already in the field.
    pub recruitment: Option<aoww_world::state::state_recruitment::StateRecruitmentReport>,
    pub recruitment_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawChoice {
    pub index: u16,
    pub name_key: String,
    pub selected: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GarrisonChoice {
    pub index: u8,
    pub template_id: u32,
    pub name: String,
    pub selected: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OccupationOptions {
    pub target: Option<u16>,
    pub target_tag: Option<String>,
    pub laws: Vec<LawChoice>,
    pub templates: Vec<GarrisonChoice>,
}
