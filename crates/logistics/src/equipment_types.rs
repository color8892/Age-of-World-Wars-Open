//! Stable equipment production/save kinds and armour families, with the
//! land kit-slot mapping. Core reads archetype resource costs and catalogs.

use aoww_save::{Bin, Saveable};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum EquipmentType {
    #[default]
    InfantryWeapons = 0,
    SupportEquipment = 1,
    Artillery = 2,
    Tanks = 3,
    Motorized = 4,
    /// Aircraft: made on lines like equipment, but they join the country's
    /// `fighters` / `cas` instead of the stockpile.
    Fighter = 5,
    Cas = 6,
    /// Trains have their own national stockpile and limit railway supply.
    Train = 7,
    /// Strategic bombers (`large_plane_airframe`): join the country's `bombers`.
    Bomber = 8,
    /// Transport planes (`transport_plane_equipment`): join the country's `transports`.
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
    /// Railway guns: heavy guns with their own stockpile slot, built into railway gun divisions.
    RailwayGun = 26,
}

/// Land kit slots are independent of stable production/save type IDs.
pub use crate::lots::KINDS;

/// The first five kit slots: infantry weapons, support equipment, artillery, tanks and motorized.
pub const BASIC_KINDS: usize = 5;

impl EquipmentType {
    pub const ALL: [EquipmentType; 27] = [
        EquipmentType::InfantryWeapons,
        EquipmentType::SupportEquipment,
        EquipmentType::Artillery,
        EquipmentType::Tanks,
        EquipmentType::Motorized,
        EquipmentType::Fighter,
        EquipmentType::Cas,
        EquipmentType::Train,
        EquipmentType::Bomber,
        EquipmentType::Transport,
        EquipmentType::AntiTank,
        EquipmentType::AntiAir,
        EquipmentType::RocketArtillery,
        EquipmentType::Mechanized,
        EquipmentType::Scout,
        EquipmentType::GuidedMissile,
        EquipmentType::BallisticMissile,
        EquipmentType::NuclearMissile,
        EquipmentType::ArmoredCar,
        EquipmentType::ArmoredSupportVehicle,
        EquipmentType::Helicopter,
        EquipmentType::LandCruiser,
        EquipmentType::Motorbike,
        EquipmentType::SelfPropelledSuperHeavyArtillery,
        EquipmentType::SuperHeavyArtillery,
        EquipmentType::SamMissile,
        EquipmentType::RailwayGun,
    ];
    pub const LAND: [EquipmentType; KINDS] = [
        Self::InfantryWeapons,
        Self::SupportEquipment,
        Self::Artillery,
        Self::Tanks,
        Self::Motorized,
        Self::AntiTank,
        Self::AntiAir,
        Self::RocketArtillery,
        Self::Mechanized,
        Self::ArmoredCar,
        Self::ArmoredSupportVehicle,
        Self::Helicopter,
        Self::LandCruiser,
        Self::Motorbike,
        Self::SelfPropelledSuperHeavyArtillery,
        Self::SuperHeavyArtillery,
        Self::RailwayGun,
    ];

    pub fn requires_native_land_model(self) -> bool {
        (self as u8) >= 18 && self != Self::SamMissile
    }

    pub fn name(self) -> &'static str {
        match self {
            EquipmentType::SamMissile => "地对空导弹",
            EquipmentType::RailwayGun => "铁道炮",
            EquipmentType::InfantryWeapons => "步兵裝備",
            EquipmentType::SupportEquipment => "支援裝備",
            EquipmentType::Artillery => "火炮",
            EquipmentType::Tanks => "坦克",
            EquipmentType::Motorized => "摩托化裝備",
            EquipmentType::Fighter => "戰鬥機",
            EquipmentType::Cas => "近距空中支援机",
            EquipmentType::Train => "列车",
            EquipmentType::Bomber => "战略轰炸机",
            EquipmentType::Transport => "運輸機",
            EquipmentType::AntiTank => "反坦克炮",
            EquipmentType::AntiAir => "防空炮",
            EquipmentType::RocketArtillery => "火箭炮",
            EquipmentType::Mechanized => "機械化裝備",
            EquipmentType::Scout => "偵察機",
            EquipmentType::GuidedMissile => "制导导弹",
            EquipmentType::BallisticMissile => "弹道导弹",
            EquipmentType::NuclearMissile => "核导弹",
            EquipmentType::ArmoredCar => "装甲车",
            EquipmentType::ArmoredSupportVehicle => "装甲支援车辆",
            EquipmentType::Helicopter => "直升机",
            EquipmentType::LandCruiser => "陆地巡洋舰",
            EquipmentType::Motorbike => "摩托车",
            EquipmentType::SelfPropelledSuperHeavyArtillery => "自行超重火炮",
            EquipmentType::SuperHeavyArtillery => "超重火炮",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            EquipmentType::SamMissile => "sam_missile_equipment",
            EquipmentType::RailwayGun => "railway_gun_equipment",
            EquipmentType::InfantryWeapons => "infantry_weapons",
            EquipmentType::SupportEquipment => "support_equipment",
            EquipmentType::Artillery => "artillery",
            EquipmentType::Tanks => "tanks",
            EquipmentType::Motorized => "motorized",
            EquipmentType::Fighter => "fighter",
            EquipmentType::Cas => "cas",
            EquipmentType::Train => "train_equipment",
            EquipmentType::Bomber => "strategic_bomber",
            EquipmentType::Transport => "transport_plane",
            EquipmentType::AntiTank => "anti_tank_equipment",
            EquipmentType::AntiAir => "anti_air_equipment",
            EquipmentType::RocketArtillery => "rocket_artillery_equipment",
            EquipmentType::Mechanized => "mechanized_equipment",
            EquipmentType::Scout => "scout_plane",
            EquipmentType::GuidedMissile => "guided_missile_equipment",
            EquipmentType::BallisticMissile => "ballistic_missile_equipment",
            EquipmentType::NuclearMissile => "nuclear_missile_equipment",
            EquipmentType::ArmoredCar => "armored_car_equipment",
            EquipmentType::ArmoredSupportVehicle => "armored_support_vehicle",
            EquipmentType::Helicopter => "helicopter_equipment",
            EquipmentType::LandCruiser => "land_cruiser_chassis",
            EquipmentType::Motorbike => "motorbike_equipment",
            EquipmentType::SelfPropelledSuperHeavyArtillery => "self_propelled_super_heavy_artillery_equipment",
            EquipmentType::SuperHeavyArtillery => "super_heavy_artillery_equipment",
        }
    }

    /// Production cost in hundredths of IC, from the game's 1936 equipment
    /// (`build_cost_ic`): rifles 0.5, support 4, artillery 3.5, a light tank
    /// with its default modules and gun about 6, trucks 1.5, a fighter 22,
    /// a close air support plane (with its bomb bay) about 24. A strategic
    /// bomber is 36: the airframe (`large_plane_airframe_1`, 18) plus the
    /// 17 of engine and weapons the fighter's 22 adds to its 5; the
    /// game's own commented-out bomber lists 36.
    pub fn ic_cost(self) -> i64 {
        match self {
            EquipmentType::SamMissile => 3000,
            EquipmentType::InfantryWeapons => 50,
            EquipmentType::SupportEquipment => 400,
            EquipmentType::Artillery => 350,
            EquipmentType::Tanks => 600,
            EquipmentType::Motorized => 150,
            EquipmentType::Fighter => 2200,
            EquipmentType::Cas => 2400,
            EquipmentType::Train => 7000,
            EquipmentType::Bomber => 3600,
            // `transport_plane_equipment`: build_cost_ic = 38.
            EquipmentType::Transport => 3800,
            EquipmentType::AntiTank | EquipmentType::AntiAir | EquipmentType::RocketArtillery => 400,
            EquipmentType::Mechanized => 800,
            // Fixed 1936 scout_plane_equipment_1: build_cost_ic = 20.
            EquipmentType::Scout => 2000,
            // Archetype costs from the installed native missile definitions.
            // Actual missile production requires a real model and its resolved cost.
            EquipmentType::GuidedMissile => 3600,
            EquipmentType::BallisticMissile => 5000,
            EquipmentType::NuclearMissile => 80_000,
            // A sentinel only: new land kinds require a resolved, unlocked native model.
            // equipment_designs::line_profile uses that model's real cost; missing plans are unready.
            EquipmentType::ArmoredCar
            | EquipmentType::ArmoredSupportVehicle
            | EquipmentType::Helicopter
            | EquipmentType::LandCruiser
            | EquipmentType::Motorbike
            | EquipmentType::SelfPropelledSuperHeavyArtillery
            | EquipmentType::SuperHeavyArtillery
            | EquipmentType::RailwayGun => i64::MAX,
        }
    }

    /// Index in the division-equipment stockpile, None for aircraft and trains.
    pub fn stock_slot(self) -> Option<usize> {
        self.kit_slot()
    }
    pub fn kit_slot(self) -> Option<usize> {
        Self::LAND.iter().position(|t| *t == self)
    }
    pub fn is_missile(self) -> bool {
        matches!(self, Self::GuidedMissile | Self::BallisticMissile | Self::NuclearMissile | Self::SamMissile)
    }

    pub fn from_u8(v: u8) -> Option<EquipmentType> {
        match v {
            0 => Some(EquipmentType::InfantryWeapons),
            1 => Some(EquipmentType::SupportEquipment),
            2 => Some(EquipmentType::Artillery),
            3 => Some(EquipmentType::Tanks),
            4 => Some(EquipmentType::Motorized),
            5 => Some(EquipmentType::Fighter),
            6 => Some(EquipmentType::Cas),
            7 => Some(EquipmentType::Train),
            8 => Some(EquipmentType::Bomber),
            9 => Some(EquipmentType::Transport),
            10 => Some(EquipmentType::AntiTank),
            11 => Some(EquipmentType::AntiAir),
            12 => Some(EquipmentType::RocketArtillery),
            13 => Some(EquipmentType::Mechanized),
            14 => Some(EquipmentType::Scout),
            15 => Some(EquipmentType::GuidedMissile),
            16 => Some(EquipmentType::BallisticMissile),
            17 => Some(EquipmentType::NuclearMissile),
            18 => Some(EquipmentType::ArmoredCar),
            19 => Some(EquipmentType::ArmoredSupportVehicle),
            20 => Some(EquipmentType::Helicopter),
            21 => Some(EquipmentType::LandCruiser),
            22 => Some(EquipmentType::Motorbike),
            23 => Some(EquipmentType::SelfPropelledSuperHeavyArtillery),
            24 => Some(EquipmentType::SuperHeavyArtillery),
            25 => Some(EquipmentType::SamMissile),
            26 => Some(EquipmentType::RailwayGun),
            _ => None,
        }
    }

    pub fn from_id(s: &str) -> Option<EquipmentType> {
        match s {
            "infantry_weapons" | "infantry" | "weapons" | "infantry_equipment" => Some(EquipmentType::InfantryWeapons),
            "support_equipment" | "support" => Some(EquipmentType::SupportEquipment),
            "artillery" | "artillery_equipment" => Some(EquipmentType::Artillery),
            "tanks" | "tank" | "armor" | "light_tank_chassis" | "medium_tank_chassis" | "heavy_tank_chassis" | "modern_tank_chassis" => {
                Some(EquipmentType::Tanks)
            }
            "motorized" | "trucks" | "motorized_equipment" => Some(EquipmentType::Motorized),
            "anti_tank" | "anti_tank_equipment" => Some(EquipmentType::AntiTank),
            "anti_air" | "anti_air_equipment" => Some(EquipmentType::AntiAir),
            "rocket_artillery" | "rocket_artillery_equipment" | "motorized_rocket_equipment" => Some(EquipmentType::RocketArtillery),
            "mechanized" | "mechanized_equipment" | "amphibious_mechanized_equipment" => Some(EquipmentType::Mechanized),
            "fighter" | "fighters" => Some(EquipmentType::Fighter),
            "cas" | "CAS" => Some(EquipmentType::Cas),
            "train" | "trains" | "train_equipment" | "train_equipment_1" | "train_equipment_2" | "train_equipment_3" => {
                Some(EquipmentType::Train)
            }
            "strategic_bomber" | "bomber" | "bombers" => Some(EquipmentType::Bomber),
            "scout_plane" | "scout" | "scout_plane_equipment" => Some(EquipmentType::Scout),
            "transport_plane"
            | "transport"
            | "transports"
            | "transport_plane_equipment"
            | "transport_plane_equipment_1"
            | "transport_plane_equipment_2"
            | "transport_plane_equipment_3" => Some(EquipmentType::Transport),
            "guided_missile_equipment" | "guided_missile" => Some(EquipmentType::GuidedMissile),
            "ballistic_missile_equipment" | "ballistic_missile" => Some(EquipmentType::BallisticMissile),
            "nuclear_missile_equipment" | "nuclear_missile" => Some(EquipmentType::NuclearMissile),
            "armored_car_equipment" => Some(EquipmentType::ArmoredCar),
            "armored_support_vehicle" => Some(EquipmentType::ArmoredSupportVehicle),
            "helicopter_equipment" => Some(EquipmentType::Helicopter),
            "land_cruiser_chassis" => Some(EquipmentType::LandCruiser),
            "motorbike_equipment" => Some(EquipmentType::Motorbike),
            "self_propelled_super_heavy_artillery_equipment" => Some(EquipmentType::SelfPropelledSuperHeavyArtillery),
            "super_heavy_artillery_equipment" => Some(EquipmentType::SuperHeavyArtillery),
            "railway_gun_equipment" | "super_heavy_railway_gun_equipment" => Some(EquipmentType::RailwayGun),
            _ => None,
        }
    }

    /// The equipment archetype whose resource cost stands for this line
    /// kind: the base-game's starting model (a light tank chassis, a small
    /// airframe), since the sim's lines are per kind, not per design.
    pub fn archetype(self) -> &'static str {
        match self {
            EquipmentType::SamMissile => "sam_missile_equipment",
            EquipmentType::RailwayGun => "railway_gun_equipment",
            EquipmentType::InfantryWeapons => "infantry_equipment",
            EquipmentType::SupportEquipment => "support_equipment",
            EquipmentType::Artillery => "artillery_equipment",
            EquipmentType::Tanks => "light_tank_chassis",
            EquipmentType::Motorized => "motorized_equipment",
            EquipmentType::Fighter | EquipmentType::Cas => "small_plane_airframe",
            EquipmentType::Train => "train_equipment",
            EquipmentType::Bomber => "large_plane_airframe",
            EquipmentType::Transport => "transport_plane_equipment",
            EquipmentType::AntiTank => "anti_tank_equipment",
            EquipmentType::AntiAir => "anti_air_equipment",
            EquipmentType::RocketArtillery => "rocket_artillery_equipment",
            EquipmentType::Mechanized => "mechanized_equipment",
            EquipmentType::Scout => "medium_plane_scout_plane_airframe",
            EquipmentType::GuidedMissile => "guided_missile_equipment",
            EquipmentType::BallisticMissile => "ballistic_missile_equipment",
            EquipmentType::NuclearMissile => "nuclear_missile_equipment",
            EquipmentType::ArmoredCar => "armored_car_equipment",
            EquipmentType::ArmoredSupportVehicle => "armored_support_vehicle",
            EquipmentType::Helicopter => "helicopter_equipment",
            EquipmentType::LandCruiser => "land_cruiser_chassis",
            EquipmentType::Motorbike => "motorbike_equipment",
            EquipmentType::SelfPropelledSuperHeavyArtillery => "self_propelled_super_heavy_artillery_equipment",
            EquipmentType::SuperHeavyArtillery => "super_heavy_artillery_equipment",
        }
    }
}

/// One armour family per aggregate template; mixed-family battalions need
/// per-battalion inventory accounting and are not represented here yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TankClass {
    #[default]
    Light,
    Medium,
    Heavy,
    LightSpg,
    MediumSpg,
    HeavySpg,
    LightTd,
    MediumTd,
    HeavyTd,
}

impl TankClass {
    pub fn unit(self) -> &'static str {
        match self {
            Self::Light => "light_armor",
            Self::Medium => "medium_armor",
            Self::Heavy => "heavy_armor",
            Self::LightSpg => "light_sp_artillery_brigade",
            Self::MediumSpg => "medium_sp_artillery_brigade",
            Self::HeavySpg => "heavy_sp_artillery_brigade",
            Self::LightTd => "light_tank_destroyer_brigade",
            Self::MediumTd => "medium_tank_destroyer_brigade",
            Self::HeavyTd => "heavy_tank_destroyer_brigade",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
            Self::LightSpg => "light-spg",
            Self::MediumSpg => "medium-spg",
            Self::HeavySpg => "heavy-spg",
            Self::LightTd => "light-td",
            Self::MediumTd => "medium-td",
            Self::HeavyTd => "heavy-td",
        }
    }
    pub fn code(self) -> u8 {
        Self::ALL.iter().position(|&v| v == self).map_or(0, aoww_save::cast::to_u8)
    }
    pub const ALL: [Self; 9] = [
        Self::Light,
        Self::Medium,
        Self::Heavy,
        Self::LightSpg,
        Self::MediumSpg,
        Self::HeavySpg,
        Self::LightTd,
        Self::MediumTd,
        Self::HeavyTd,
    ];
    pub fn parse(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.label() == label)
    }
    pub fn from_unit(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.unit() == name)
    }
}

impl Saveable for EquipmentType {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[cfg(test)]
#[path = "equipment_types_unit_tests.rs"]
mod tests;
