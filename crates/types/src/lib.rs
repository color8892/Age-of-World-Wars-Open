//! Shared vocabulary with no data-loading, simulation or renderer dependencies.

/// Sentinel for a missing country or object slot.
pub const NONE: u16 = u16::MAX;

pub mod ai_rules;
pub mod cast;
pub mod command_error;
mod command_error_navair;
pub mod equipment_stats;
pub mod outcomes;
pub mod parallel;
pub mod slice;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AirWingRole {
    #[default]
    Fighter,
    CAS,
    StrategicBomber,
    Transport,
    Scout,
}

pub mod ids;
pub mod res;

pub use ids::{CountryId, ProvinceId, StateId};
pub use slice::{IdIndex, IdSlice, Pairs};
pub mod rng;

/// Country leader info from common/characters/*.txt and history/countries/*.txt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LeaderInfo {
    pub character: String,
    pub name: String,
    pub id: i64,
    pub traits: Vec<String>,
}

/// A country leader role and the ideology group (`democratic`, `fascism`, ...) it is for. A country
/// holds them in a line of succession per group: the first of a group is that party's leader.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RosterLeader {
    pub group: String,
    pub ideology: String,
    pub leader: LeaderInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(u8)]
pub enum WeatherCondition {
    #[default]
    Clear = 0,
    Mud = 1,
    DeepSnow = 2,
    DesertHeat = 3,
    MonsoonRain = 4,
}

impl WeatherCondition {
    pub fn name(self) -> &'static str {
        match self {
            WeatherCondition::Clear => "晴朗",
            WeatherCondition::Mud => "泥泞",
            WeatherCondition::DeepSnow => "暴雪严寒",
            WeatherCondition::DesertHeat => "沙漠酷暑",
            WeatherCondition::MonsoonRain => "热带雨季",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            WeatherCondition::Clear => "clear",
            WeatherCondition::Mud => "mud",
            WeatherCondition::DeepSnow => "deep_snow",
            WeatherCondition::DesertHeat => "desert_heat",
            WeatherCondition::MonsoonRain => "monsoon_rain",
        }
    }

    pub fn from_id(s: &str) -> Option<WeatherCondition> {
        match s {
            "clear" => Some(WeatherCondition::Clear),
            "mud" => Some(WeatherCondition::Mud),
            "deep_snow" => Some(WeatherCondition::DeepSnow),
            "desert_heat" => Some(WeatherCondition::DesertHeat),
            "monsoon_rain" => Some(WeatherCondition::MonsoonRain),
            _ => None,
        }
    }

    pub fn from_u8(v: u8) -> WeatherCondition {
        match v {
            1 => WeatherCondition::Mud,
            2 => WeatherCondition::DeepSnow,
            3 => WeatherCondition::DesertHeat,
            4 => WeatherCondition::MonsoonRain,
            _ => WeatherCondition::Clear,
        }
    }
}

/// Stable equipment category tag shared across data loading and logistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(u8)]
pub enum EquipmentKind {
    #[default]
    InfantryWeapons = 0,
    SupportEquipment = 1,
    Artillery = 2,
    Tanks = 3,
    Motorized = 4,
    Fighter = 5,
    Cas = 6,
    Train = 7,
    Bomber = 8,
    Transport = 9,
    AntiTank = 10,
    AntiAir = 11,
    RocketArtillery = 12,
    Mechanized = 13,
    Scout = 14,
    GuidedMissile = 15,
    BallisticMissile = 16,
    NuclearMissile = 17,
    ArmoredCar = 18,
    ArmoredSupportVehicle = 19,
    Helicopter = 20,
    LandCruiser = 21,
    Motorbike = 22,
    SelfPropelledSuperHeavyArtillery = 23,
    SuperHeavyArtillery = 24,
    SamMissile = 25,
    RailwayGun = 26,
}

impl EquipmentKind {
    /// Whether this equipment kind represents a consumable missile.
    pub const fn is_missile(self) -> bool {
        matches!(self, Self::GuidedMissile | Self::BallisticMissile | Self::NuclearMissile | Self::SamMissile)
    }
}

/// A resolved target identity. The two domains never mix in one value and
/// are never encoded as strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum TargetId {
    /// Vanilla country id (indexing is defined by the caller's table).
    Country(u16),
    /// Vanilla state id as written in `history/states`, not a World index.
    State(u32),
}

/// Why the player cannot complete a targeted mission now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetedMissionError {
    /// No such active mission instance for this country and target.
    NotActive,
    /// The record is not a mission, or not `selectable_mission = yes`.
    NotSelectable,
    /// Its timeout day has come.
    Expired,
    /// `cancel_trigger` holds (or `cancel_if_not_visible` and it is not visible).
    Cancelled,
    /// `available` is false, or cannot be decided.
    Unavailable,
    Unknown,
}

impl std::fmt::Display for TargetedMissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotActive => "the mission is not active for that target",
            Self::NotSelectable => "the mission cannot be completed by hand",
            Self::Expired => "the mission has timed out",
            Self::Cancelled => "the mission is cancelled",
            Self::Unavailable => "the mission's conditions are not met",
            Self::Unknown => "the mission's conditions cannot be decided",
        })
    }
}

/// One active targeted decision or mission of the player.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetedRow {
    pub category: String,
    pub decision: String,
    pub target: TargetId,
    /// The target's localisation key: a country's tag or `STATE_<id>`.
    pub target_key: String,
    /// Days left (`None`: no end).
    pub days_left: Option<u32>,
    pub mission: bool,
    /// For a selectable mission: whether it can be completed now. `None` for the rest.
    pub completion: Option<Result<(), TargetedMissionError>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParadropError {
    EmptySelection,
    DivisionCap,
    PlanCap,
    TargetNotLand,
    TargetNotOwnedOrEnemy,
    TargetOccupied,
    DivisionAtSea,
    DivisionAtSeaCreation,
    DivisionUnavailable,
    TemplateUnavailable,
    DivisionCannotParadrop,
    DivisionAssigned,
    PlanNotFound,
    Preparing,
    InsufficientTransport,
    NoAirSuperiority,
    NoFuel,
    InsufficientCommandPower,
    UnresolvedTargetModifiers,
}

impl ParadropError {
    /// The exact existing CLI rejection strings, retained byte for byte.
    pub fn command_message(self) -> &'static str {
        match self {
            Self::DivisionAtSea => "这个师正在海上航行，不能伞降",
            Self::DivisionUnavailable => "没有这个师",
            Self::TemplateUnavailable => "没有这个师的编制",
            Self::DivisionCannotParadrop => "伞降要求全部营和连都能空降",
            Self::TargetNotLand => "目标必须是陆地省份",
            Self::TargetNotOwnedOrEnemy => "目标省份必须是己方或敌方控制",
            Self::TargetOccupied => "目标省份有敌军，不能伞降",
            Self::NoAirSuperiority => "伞降航线制空不足或空域映射无效",
            Self::InsufficientTransport => "范围内待命的运输机不足",
            Self::EmptySelection => "计划没有师",
            Self::DivisionCap => "超过空降入侵的师数上限",
            Self::PlanCap => "超过空降入侵计划上限",
            Self::DivisionAtSeaCreation => "这个师正在海上航行，不能安排空降",
            Self::DivisionAssigned => "这个师已在另一个空降入侵计划中",
            Self::PlanNotFound => "没有这个空降入侵计划",
            Self::Preparing => "空降入侵还在准备中",
            Self::NoFuel => "空降任务燃油不足",
            Self::InsufficientCommandPower => "空降任务指挥点不足",
            Self::UnresolvedTargetModifiers => "空降目标州修正无法求值",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavalInvasionError {
    EmptySelection,
    DivisionCap,
    PlanCap,
    TargetNotCoastalLand,
    TargetNotOwnedOrEnemy,
    DivisionUnavailable,
    DivisionNotCoastal,
    DivisionAssigned,
    PlanNotFound,
    Preparing,
    SourceNotFriendly,
    TargetNoLongerLegal,
    NoRoute,
    NoSeaControl,
    NoLaunchableDivisions,
    InsufficientConvoys,
}

impl NavalInvasionError {
    /// Preserve the existing command rejection text; GUI uses the stable variant.
    pub fn command_message(self) -> &'static str {
        match self {
            Self::EmptySelection => "计划没有师",
            Self::DivisionCap => "超过海上登陆的师数上限",
            Self::PlanCap => "超过海上登陆计划上限",
            Self::TargetNotCoastalLand => "目标必须是沿海陆地省份",
            Self::TargetNotOwnedOrEnemy => "目标省份必须是己方或敌方控制",
            Self::DivisionUnavailable => "没有这个师",
            Self::DivisionNotCoastal => "师必须在沿海省份登船",
            Self::DivisionAssigned => "这个师已在海上登陆计划或航行中",
            Self::PlanNotFound => "没有这个海上登陆计划",
            Self::Preparing => "海上登陆还在准备中",
            Self::SourceNotFriendly => "出發海岸不再受友方控制",
            Self::TargetNoLongerLegal => "登陸目標不再合法",
            Self::NoRoute => "沒有可通航的海上路徑",
            Self::NoSeaControl => "沿途海域制海權不足",
            Self::NoLaunchableDivisions => "计划中没有可出发的师",
            Self::InsufficientConvoys => "运输船不足",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RouteView {
    pub source: u32,
    pub target: u32,
    pub distance_m: Option<u64>,
    pub sea_control: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct LeaderHealthView {
    pub status_traits: Vec<String>,
    pub checked_today: bool,
    pub eligibility: String,
    pub sick: bool,
    pub sick_hours_left: Option<u64>,
    pub immune_hours_left: Option<u64>,
    pub daily_probability: Option<f64>,
    pub exposure: Option<f64>,
    pub skill_bonus_factor: f64,
    pub cannot_use_abilities: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperativeEventChoiceView {
    pub index: u16,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperativeEventView {
    pub dispatch_id: u64,
    pub actor_id: u64,
    pub event_id: String,
    pub title: String,
    pub desc: String,
    pub picture: Option<String>,
    pub actor_name: String,
    pub actor_gender: Option<bool>,
    pub recipient: u16,
    pub originator: u16,
    pub root: Option<u16>,
    pub from: Option<u16>,
    pub from_from_country: Option<u16>,
    pub from_from_state: Option<u32>,
    pub from_agency: Option<String>,
    pub choices: Vec<OperativeEventChoiceView>,
}

impl OperativeEventView {
    /// Pure presentation: THIS comes from the frozen actor, never the recipient country.
    pub fn fill_text(&self, text: &str, country: &dyn Fn(u16, &str) -> String, state: &dyn Fn(u32) -> String) -> String {
        let mut result = String::new();
        let mut remaining = text;
        while let Some((head, tail)) = remaining.split_once('[') {
            result.push_str(head);
            let Some((token, rest)) = tail.split_once(']') else {
                result.push('[');
                result.push_str(tail);
                return result;
            };
            if let Some((scope, function)) = token.rsplit_once('.') {
                let binding = scope.to_ascii_uppercase();
                let value = if binding == "THIS" {
                    match function {
                        "GetName" | "GetNameDef" => {
                            if self.actor_name.is_empty() {
                                "Operative".into()
                            } else {
                                self.actor_name.clone()
                            }
                        }
                        "GetSheHe" => match self.actor_gender {
                            Some(true) => "she",
                            Some(false) => "he",
                            None => "they",
                        }
                        .into(),
                        "GetHerHim" => match self.actor_gender {
                            Some(true) => "her",
                            Some(false) => "him",
                            None => "them",
                        }
                        .into(),
                        "GetHerHis" => match self.actor_gender {
                            Some(true) => "her",
                            Some(false) => "his",
                            None => "their",
                        }
                        .into(),
                        "GetHerselfHimself" => match self.actor_gender {
                            Some(true) => "herself",
                            Some(false) => "himself",
                            None => "themselves",
                        }
                        .into(),
                        _ => format!("[{token}]"),
                    }
                } else if binding == "FROM" && function == "GetAgency" {
                    self.from_agency.clone().unwrap_or_else(|| format!("[{token}]"))
                } else {
                    let id = match binding.as_str() {
                        "ROOT" => self.root,
                        "FROM" => self.from,
                        "FROM.FROM" | "FROMFROM" => self.from_from_country,
                        _ => None,
                    };
                    if let Some(id) = id {
                        country(id, function)
                    } else if matches!(binding.as_str(), "FROM.FROM" | "FROMFROM")
                        && let Some(id) = self.from_from_state
                    {
                        state(id)
                    } else {
                        format!("[{token}]")
                    }
                };
                result.push_str(&value);
            } else {
                result.push_str(&format!("[{token}]"));
            }
            remaining = rest;
        }
        result.push_str(remaining);
        result
    }
}

#[cfg(test)]
#[path = "lib_unit_tests.rs"]
mod tests;
