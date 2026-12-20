//! Source-backed country intelligence thresholds and public, read-only visibility values.
//! Fuzzy count interpolation is an estimate; absent provenance never supplies intelligence.
use aoww_types::slice::Pairs;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IntelCategory {
    Civilian,
    Army,
    Navy,
    Air,
}
impl IntelCategory {
    pub const ALL: [Self; 4] = [Self::Civilian, Self::Army, Self::Navy, Self::Air];
    pub const fn index(self) -> usize {
        match self {
            Self::Civilian => 0,
            Self::Army => 1,
            Self::Navy => 2,
            Self::Air => 3,
        }
    }
    pub const fn modifier_prefix(self) -> &'static str {
        match self {
            Self::Civilian => "civilian",
            Self::Army => "army",
            Self::Navy => "navy",
            Self::Air => "airforce",
        }
    }
}

/// This value carries no hidden exact count alongside an unknown or fuzzy result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum IntelCount {
    #[default]
    Unknown,
    Range {
        lower: u64,
        upper: u64,
    },
    Exact(u64),
}
impl std::fmt::Display for IntelCount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown => f.write_str("???"),
            Self::Range { lower, upper } => write!(f, "{lower}–{upper}"),
            Self::Exact(n) => write!(f, "{n}"),
        }
    }
}
impl IntelCount {
    /// A coalition total is unknown if any member's contribution is unknown.
    pub fn sum(values: impl IntoIterator<Item = Self>) -> Self {
        let mut lower = 0u64;
        let mut upper = 0u64;
        let mut fuzzy = false;
        for value in values {
            match value {
                Self::Unknown => return Self::Unknown,
                Self::Exact(n) => {
                    lower = lower.saturating_add(n);
                    upper = upper.saturating_add(n);
                }
                Self::Range { lower: lo, upper: hi } => {
                    lower = lower.saturating_add(lo);
                    upper = upper.saturating_add(hi);
                    fuzzy = true;
                }
            }
        }
        if fuzzy { Self::Range { lower, upper } } else { Self::Exact(lower) }
    }
}

pub use crate::sources::IntelPoolRule;

#[derive(Clone, Debug)]
pub struct IntelSourceRules {
    /// LAND_COMBAT, NAVAL_COMBAT, AIR_COMBAT, CAPTURED_OPERATIVE.
    pub pools: [IntelPoolRule; 4],
    pub radar_maximums: [f64; 4],
    pub radar_country_coverage: [f64; 4],
    pub radar_land_coverage: [f64; 4],
    pub radar_sea_coverage: [f64; 4],
    pub radar_ship_types: [f64; 4],
    pub radar_level_factor: f64,
    pub radar_stacking: f64,
    pub network_maximums: [f64; 4],
    pub network_values: [f64; 4],
    pub token_maximums: [f64; 4],
    pub network_coverage_factor: f64,
    pub network_naval_coverage_factor: f64,
    pub captured_factor: [f64; 2],
    pub captured_yield: [f64; 4],
    pub coefficients: BTreeMap<String, f64>,
}
const SOURCE_COEFFICIENTS: &[(&str, f64)] = &[
    ("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_INSTANCE", 1.0),
    ("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_COMITTED_DIVISIONS", 0.5),
    ("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RESERVE_DIVISIONS", 0.1),
    ("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RETREATING_DIVISIONS", 0.2),
    ("LAND_COMBAT_ARMY_INTEL_FACTOR", 0.01),
    ("LAND_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INSTANCE", 1.0),
    ("LAND_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_PLANE", 0.1),
    ("LAND_COMBAT_AIR_INTEL_FACTOR", 0.01),
    ("RECON_INTEL_BONUS", 0.075),
    ("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_INSTANCE", 1.0),
    ("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_SUBMARINE", 0.2),
    ("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_SCREEN_SHIP", 0.5),
    ("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_CAPITAL_SHIP", 1.0),
    ("NAVAL_COMBAT_NAVY_INTEL_OVER_OPPONENT_PER_INTERNAL_PLANES", 0.05),
    ("NAVAL_COMBAT_NAVY_INTEL_FACTOR", 1.0),
    ("NAVAL_COMBAT_CIVILIAN_INTEL_OVER_OPPONENT_PER_INSTANCE", 0.0),
    ("NAVAL_COMBAT_CIVILIAN_INTEL_OVER_OPPONENT_PER_TRADE_CONVOY", 1.0),
    ("NAVAL_COMBAT_CIVILIAN_INTEL_FACTOR", 1.0),
    ("NAVAL_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_INSTANCE", 0.0),
    ("NAVAL_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_TRANSFER_CONVOY", 1.0),
    ("NAVAL_COMBAT_ARMY_INTEL_FACTOR", 1.0),
    ("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INSTANCE", 1.0),
    ("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_INTERNAL_PLANES", 0.0),
    ("NAVAL_COMBAT_AIR_INTEL_OVER_OPPONENT_PER_EXTERNAL_PLANES", 0.01),
    ("NAVAL_COMBAT_AIR_INTEL_FACTOR", 1.0),
    ("AIR_COMBAT_AIR_INTEL_PER_INSTANCE", 1.0),
    ("AIR_COMBAT_AIR_INTEL_PER_OPPONENT_PLANE", 0.0),
    ("AIR_COMBAT_AIR_INTEL_FACTOR", 0.2),
];
impl Default for IntelSourceRules {
    fn default() -> Self {
        let pool = |mult_decay, log_factor, divisor, maximums, absolute| IntelPoolRule {
            flat_decay: 0.0,
            mult_decay,
            log_factor,
            divisor,
            maximums,
            absolute_maximums: Some(absolute),
        };
        Self {
            pools: [
                pool(0.985, 0.25, 10.0, [0.0, 30.0, 5.0, 10.0], [0.0, 40.0, 10.0, 15.0]),
                pool(0.985, 0.02, 200.0, [10.0, 0.0, 40.0, 20.0], [15.0, 0.0, 45.0, 25.0]),
                pool(0.985, 1.0, 2.0, [0.0, 0.0, 0.0, 25.0], [0.0, 0.0, 0.0, 30.0]),
                pool(0.95, 1.0, 2.0, [50.0, 40.0, 40.0, 30.0], [50.0, 40.0, 40.0, 30.0]),
            ],
            radar_maximums: [10.0, 10.0, 20.0, 20.0],
            radar_country_coverage: [9.0, 9.0, 0.0, 18.0],
            radar_land_coverage: [5.0, 5.0, 0.0, 12.0],
            radar_sea_coverage: [0.0, 0.0, 280.0, 0.0],
            radar_ship_types: [5.0, 10.0, 20.0, 30.0],
            radar_level_factor: 1.25,
            radar_stacking: 0.5,
            network_maximums: [30.0, 30.0, 40.0, 30.0],
            network_values: [20.0, 20.0, 25.0, 15.0],
            token_maximums: [100.0; 4],
            network_coverage_factor: 2.0,
            network_naval_coverage_factor: 15.0,
            captured_factor: [10.0, 35.0],
            captured_yield: [0.3; 4],
            coefficients: SOURCE_COEFFICIENTS.iter().map(|&(k, v)| (k.into(), v)).collect(),
        }
    }
}
impl IntelSourceRules {
    fn load_sections(&mut self, intel: &HashMap<String, String>, country_maximums: [f64; 4]) -> Result<(), String> {
        for (key, dest) in [
            ("STATIC_INTEL_SOURCE_RADAR_MAXIMUMS", &mut self.radar_maximums),
            ("STATIC_INTEL_SOURCE_INTEL_NETWORK_MAXIMUMS", &mut self.network_maximums),
            ("STATIC_INTEL_SOURCE_OPERATIONS_TOKEN_MAXIMUMS", &mut self.token_maximums),
            ("RADAR_BASE_INTEL_VALUES_FOR_COUNTRY_COVERAGE_PERCENTAGE", &mut self.radar_country_coverage),
            ("RADAR_BASE_INTEL_VALUES_FOR_COVERED_LAND_PROVINCES", &mut self.radar_land_coverage),
            ("RADAR_BASE_INTEL_VALUES_FOR_COVERED_SEA_PROVINCES", &mut self.radar_sea_coverage),
            ("RADAR_NAVY_INTEL_FACTOR_PER_SHIP_TYPE", &mut self.radar_ship_types),
            ("CAPTURED_OPERATIVE_INTEL_YIELD", &mut self.captured_yield),
        ] {
            if let Some(raw) = intel.get(key) {
                if raw.trim().is_empty() && key.starts_with("STATIC_") {
                    *dest = country_maximums;
                    continue;
                }
                let values = array(raw, key, 4)?;
                if !values.iter().all(|&v| v >= 0.0) {
                    return Err(format!("negative intel source {key}"));
                }
                dest.copy_from_slice(&values);
            }
        }
        for (key, dest) in [
            ("RADAR_LEVEL_INTEL_FACTOR", &mut self.radar_level_factor),
            ("RADAR_INTEL_STACKING_FACTOR", &mut self.radar_stacking),
            ("INTEL_NETWORK_NATIONAL_COVERAGE_FACTOR", &mut self.network_coverage_factor),
            ("INTEL_NETWORK_NATIONAL_COVERAGE_NAVAL_BASE_FACTOR", &mut self.network_naval_coverage_factor),
            ("CAPTURED_OPERATIVE_MIN_FACTOR", &mut self.captured_factor[0]),
        ] {
            if let Some(raw) = intel.get(key) {
                *dest = number(raw, key)?;
                if *dest < 0.0 {
                    return Err(format!("negative intel source {key}"));
                }
            }
        }
        if let Some(raw) = intel.get("CAPTURED_OPERATIVE_MAX_FACTOR") {
            self.captured_factor[1] = number(raw, "CAPTURED_OPERATIVE_MAX_FACTOR")?;
        }
        if self.captured_factor[1] < self.captured_factor[0] || self.radar_stacking > 1.0 {
            return Err("invalid intel source factors".into());
        }
        for (i, key) in [
            "INTEL_NETWORK_MAX_CIVILIAN_INTEL",
            "INTEL_NETWORK_MAX_ARMY_INTEL",
            "INTEL_NETWORK_MAX_NAVY_INTEL",
            "INTEL_NETWORK_MAX_AIRFORCE_INTEL",
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(raw) = intel.get(key) {
                let value = number(raw, key)?;
                if value < 0.0 {
                    return Err(format!("negative network intel {key}"));
                }
                if let Some(slot) = self.network_values.get_mut(i) {
                    *slot = value;
                }
            }
        }
        for (i, name) in ["LAND_COMBAT", "NAVAL_COMBAT", "AIR_COMBAT", "CAPTURED_OPERATIVE"].into_iter().enumerate() {
            let Some(r) = self.pools.get_mut(i) else { continue };
            for (suffix, dest) in [
                ("FLAT_DECAY", &mut r.flat_decay),
                ("MULT_DECAY", &mut r.mult_decay),
                ("AGGREGAT_LOG_FACTOR", &mut r.log_factor),
                ("AGGREGAT_DIVISOR", &mut r.divisor),
            ] {
                let key = format!("DYNAMIC_INTEL_SOURCE_{name}_{suffix}");
                if let Some(raw) = intel.get(&key) {
                    *dest = number(raw, &key)?;
                    if *dest < 0.0 {
                        return Err(format!("negative intel pool rule {key}"));
                    }
                }
            }
            if r.mult_decay > 1.0 {
                return Err("invalid intelligence decay".into());
            }
            let key = format!("DYNAMIC_INTEL_SOURCE_{name}_MAXIMUMS");
            if let Some(raw) = intel.get(&key) {
                let values = if raw.trim().is_empty() { country_maximums.to_vec() } else { array(raw, &key, 4)? };
                if !values.iter().all(|&v| v >= 0.0) {
                    return Err("negative intelligence maximum".into());
                }
                r.maximums.copy_from_slice(&values);
            }
            let key = format!("DYNAMIC_INTEL_SOURCE_{name}_ABSOLUTE_MAXIMUMS");
            if let Some(raw) = intel.get(&key) {
                r.absolute_maximums = if raw.trim().is_empty() {
                    None
                } else {
                    let values = array(raw, &key, 4)?;
                    if !values.iter().zip(r.maximums).all(|(&v, max)| v >= max) {
                        return Err("invalid absolute intelligence maximum".into());
                    }
                    Some(values.try_into().map_err(|_| format!("invalid intelligence maximum length {key}"))?)
                };
            }
            if !r.absolute_maximums.is_none_or(|caps| caps.into_iter().zip(r.maximums).all(|(absolute, maximum)| absolute >= maximum)) {
                return Err("invalid inherited absolute intelligence maximum".into());
            }
        }
        for &(key, _) in SOURCE_COEFFICIENTS {
            if let Some(raw) = intel.get(key) {
                let n = number(raw, key)?;
                if n < 0.0 {
                    return Err(format!("negative intelligence coefficient {key}"));
                }
                self.coefficients.insert(key.into(), n);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IntelCountKind {
    Production,
    Fuel,
    Manpower,
    Convoys,
    Trucks,
    Trains,
    Supply,
    Divisions,
    ArmyManpower,
    TemplateUnits,
    ArmyStockpile,
    Fleets,
    Taskforces,
    Ships,
    ShipTypes,
    NavyManpower,
    Airwings,
    AirwingTypes,
    AirManpower,
}
impl IntelCountKind {
    pub const fn category(self) -> IntelCategory {
        match self {
            Self::Production | Self::Fuel | Self::Manpower | Self::Convoys | Self::Trucks | Self::Trains | Self::Supply => {
                IntelCategory::Civilian
            }
            Self::Divisions | Self::ArmyManpower | Self::TemplateUnits | Self::ArmyStockpile => IntelCategory::Army,
            Self::Fleets | Self::Taskforces | Self::Ships | Self::ShipTypes | Self::NavyManpower => IntelCategory::Navy,
            Self::Airwings | Self::AirwingTypes | Self::AirManpower => IntelCategory::Air,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntelCountRule {
    pub minimum: f64,
    /// The installed convoy rules have no exact-count maximum; none is invented.
    pub exact: Option<f64>,
    pub range_at_lowest: f64,
}
impl IntelCountRule {
    pub fn project(self, intel_percent: f64, actual: u64) -> IntelCount {
        if !intel_percent.is_finite() || intel_percent < self.minimum * 100.0 {
            return IntelCount::Unknown;
        }
        if self.exact.is_some_and(|max| intel_percent >= max * 100.0) {
            return IntelCount::Exact(actual);
        }
        // The native data defines endpoints, but does not document the fuzzy
        // count algorithm. Use a deterministic symmetric linear uncertainty.
        let uncertainty =
            self.range_at_lowest * self.exact.map_or(1.0, |max| ((max - intel_percent / 100.0) / (max - self.minimum)).clamp(0.0, 1.0));
        let lower = aoww_types::cast::f64_to_u64((actual as f64 * (1.0 - uncertainty).max(0.0) + 1e-9).floor());
        let upper = aoww_types::cast::f64_to_u64((actual as f64 * (1.0 + uncertainty) - 1e-9).ceil());
        // A fuzzy zero remains a range rather than establishing exact absence.
        IntelCount::Range { lower, upper: upper.max(lower.saturating_add(1)) }
    }
}

#[derive(Clone, Debug)]
pub struct IntelVisibilityTables {
    pub sources: IntelSourceRules,
    pub country_maximums: [f64; 4],
    pub cipher_maximums: [f64; 4],
    pub legacy_crypto_factors: [f64; 4],
    pub passive_cipher: [f64; 4],
    pub active_cipher: [f64; 4],
    /// game_data::PARTIES order, each row in IntelCategory order.
    pub ideology_to_others: [[f64; 4]; 4],
    pub alliance_factor: f64,
    pub counts: BTreeMap<IntelCountKind, IntelCountRule>,
    pub thresholds: BTreeMap<String, f64>,
    pub array_thresholds: BTreeMap<String, Vec<f64>>,
    pub map_cutoffs: Vec<(f64, f64)>,
    /// Raw technology modifiers are otherwise lost by the limited CountryMods mapping.
    pub technology_modifiers: BTreeMap<String, BTreeMap<String, f64>>,
    /// Original file-local tokens, kept before Script/float normalization.
    pub dynamic_modifier_constants: BTreeMap<String, BTreeMap<String, String>>,
}

type CountRuleDef = (IntelCountKind, &'static str, &'static str, &'static str, f64, Option<f64>, f64);

/// Key names and defaults are the installed NIntel ledger definitions.
const COUNT_RULES: &[CountRuleDef] = &[
    (
        IntelCountKind::Production,
        "CIVILIAN_PRODUCTION_RANGE_INTEL_MIN",
        "CIVILIAN_PRODUCTION_RANGE_INTEL_MAX",
        "CIVILIAN_PRODUCTION_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.5),
        0.5,
    ),
    (
        IntelCountKind::Fuel,
        "CIVILIAN_FUEL_RANGE_INTEL_MIN",
        "CIVILIAN_FUEL_RANGE_INTEL_MAX",
        "CIVILIAN_FUEL_INTEL_RANGE_AT_LOWEST_INTEL",
        0.3,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::Manpower,
        "CIVILIAN_MANPOWER_RANGE_INTEL_MIN",
        "CIVILIAN_MANPOWER_RANGE_INTEL_MAX",
        "CIVILIAN_MANPOWER_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::Convoys,
        "CIVILIAN_CONVOYS_RANGE_INTEL_MIN",
        "CIVILIAN_CONVOYS_RANGE_INTEL_MAX",
        "CIVILIAN_CONVOYS_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        None,
        0.5,
    ),
    (
        IntelCountKind::Trucks,
        "CIVILIAN_TRUCKS_RANGE_INTEL_MIN",
        "CIVILIAN_TRUCKS_RANGE_INTEL_MAX",
        "CIVILIAN_TRUCKS_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.5),
        0.5,
    ),
    (
        IntelCountKind::Trains,
        "CIVILIAN_TRAINS_RANGE_INTEL_MIN",
        "CIVILIAN_TRAINS_RANGE_INTEL_MAX",
        "CIVILIAN_TRAINS_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.5),
        0.5,
    ),
    (
        IntelCountKind::Supply,
        "CIVILIAN_SUPPLY_RANGE_INTEL_MIN",
        "CIVILIAN_SUPPLY_RANGE_INTEL_MAX",
        "CIVILIAN_SUPPLY_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.5),
        0.5,
    ),
    (
        IntelCountKind::Divisions,
        "ARMY_ARMY_COUNT_RANGE_INTEL_MIN",
        "ARMY_ARMY_COUNT_RANGE_INTEL_MAX",
        "ARMY_ARMY_COUNT_RANGE_INTEL_RANGE_AT_LOWEST_INTEL",
        0.05,
        Some(0.7),
        0.8,
    ),
    (
        IntelCountKind::ArmyManpower,
        "ARMY_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_MIN",
        "ARMY_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_MAX",
        "ARMY_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::TemplateUnits,
        "ARMY_TEMPLATE_UNIT_COUNT_INTEL_MIN",
        "ARMY_TEMPLATE_UNIT_COUNT_INTEL_MAX",
        "ARMY_TEMPLATE_UNIT_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.5,
        Some(0.7),
        1.0,
    ),
    (
        IntelCountKind::ArmyStockpile,
        "ARMY_STOCKPILE_COUNT_INTEL_MIN",
        "ARMY_STOCKPILE_COUNT_INTEL_MAX",
        "ARMY_STOCKPILE_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.3,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::Fleets,
        "NAVY_FLEET_COUNT_INTEL_MIN",
        "NAVY_FLEET_COUNT_INTEL_MAX",
        "NAVY_FLEET_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.3),
        0.5,
    ),
    (
        IntelCountKind::Taskforces,
        "NAVY_TASKFORCE_COUNT_INTEL_MIN",
        "NAVY_TASKFORCE_COUNT_INTEL_MAX",
        "NAVY_TASKFORCE_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.3,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::Ships,
        "NAVY_SHIP_COUNT_INTEL_MIN",
        "NAVY_SHIP_COUNT_INTEL_MAX",
        "NAVY_SHIP_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.8),
        0.5,
    ),
    (
        IntelCountKind::ShipTypes,
        "NAVY_SHIP_TYPE_COUNT_INTEL_MIN",
        "NAVY_SHIP_TYPE_COUNT_INTEL_MAX",
        "NAVY_SHIP_TYPE_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.3,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::NavyManpower,
        "NAVY_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_MIN",
        "NAVY_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_MAX",
        "NAVY_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_RANGE_AT_LOWEST_INTEL",
        0.05,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::Airwings,
        "AIR_AIRWING_COUNT_INTEL_MIN",
        "AIR_AIRWING_COUNT_INTEL_MAX",
        "AIR_AIRWING_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.0,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::AirwingTypes,
        "AIR_WING_TYPE_COUNT_INTEL_MIN",
        "AIR_WING_TYPE_COUNT_INTEL_MAX",
        "AIR_WING_TYPE_COUNT_INTEL_RANGE_AT_LOWEST_INTEL",
        0.5,
        Some(0.7),
        0.5,
    ),
    (
        IntelCountKind::AirManpower,
        "AIR_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_MIN",
        "AIR_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_MAX",
        "AIR_DEPLOYED_MANPOWER_COUNT_RANGE_INTEL_RANGE_AT_LOWEST_INTEL",
        0.1,
        Some(0.7),
        0.5,
    ),
];
const THRESHOLDS: &[(&str, f64)] = &[
    ("CIVILIAN_TRADE_SHOW_TRADE_AMOUNTS", 0.0),
    ("CIVILIAN_TRADE_SHOW_TRADE_PARTNERS", 0.1),
    ("CIVILIAN_MIN_INTEL_FOR_RESOURCE_ROUTES_TOOLTIPS", 0.9),
    ("CIVILIAN_MIN_INTEL_FOR_TRADE_ROUTES", 0.7),
    ("CIVILIAN_MIN_INTEL_FOR_RESOURCE_ORIGIN_ROUTES", 0.5),
    ("ARMY_MIN_INTEL_FOR_SUPPLY_ROUTES", 0.5),
    ("ARMY_MIN_INTEL_FOR_SUPPLY_ROUTES_TOOLTIPS", 0.7),
    ("CIVILIAN_MIN_INTEL_TO_SHOW_RAIL_STAUS", 0.4),
    ("CIVILIAN_INTEL_NEEDED_TO_SHOW_ANTI_AIR_REDUCTION", 0.3),
    ("CIVILIAN_INTEL_NEEDED_TO_SHOW_FOCUS_TREE", 0.5),
    ("CIVILIAN_INTEL_NEEDED_TO_SHOW_CURRENT_FOCUS", 0.7),
    ("CIVILIAN_INTEL_NEEDED_TO_SHOW_CURRENT_FOCUS_PROGRESS", 0.7),
    ("ARMY_MIN_INTEL_TO_SHOW_BASIC_TEMPLATE_INFO", 0.3),
    ("ARMY_MIN_INTEL_TO_SHOW_EXACT_TEMPLATE_INFO", 0.8),
    ("ARMY_MIN_INTEL_TO_SHOW_EQUIPMENT_RATIO", 0.7),
    ("ARMY_MIN_INTEL_TO_SHOW_EQUIPMENT_DESIGN_DETAILS", 0.8),
    ("NAVY_MIN_INTEL_TO_SHOW_EXISTING_CATEGORY_TYPES", 0.1),
    ("NAVY_MIN_INTEL_TO_SHOW_SHIP_CLASSES", 0.5),
    ("NAVY_MIN_INTEL_TO_SHOW_SHIP_DESIGN_DETAILS", 0.8),
    ("NAVY_MAPICON_SHOW_ALL_NAVAL_PORTS", 0.3),
    ("AIR_MIN_INTEL_TO_SHOW_AIRWING_CLASSES", 0.3),
    ("AIR_MIN_INTEL_TO_SHOW_EQUIPMENT_DESIGN_DETAILS", 0.8),
    ("AIR_MAPICON_SHOW_ALL_AIR_PORTS", 0.3),
    ("RAID_MIN_INTEL_FOR_WARNING_ON_LAUNCH", 0.1),
    ("NAVY_MAPICON_MISSION_COUNT_INTEL_MIN", 0.5),
    ("NAVY_MAPICON_MISSION_COUNT_INTEL_MAX", 0.8),
];
const ARRAY_THRESHOLDS: &[(&str, &[f64])] = &[
    ("INTEL_TO_SHOW_TECH_COUNT", &[0.5, 0.3, 0.3, 0.3]),
    ("INTEL_TO_SHOW_PREVIOUSLY_RESEARCHED", &[0.7; 4]),
    ("INTEL_TO_SHOW_CURRENTLY_RESEARCHED", &[0.8; 4]),
    ("INTEL_TO_SHOW_GRAND_DOCTRINE", &[0.3; 3]),
    ("INTEL_TO_SHOW_SUBDOCTRINES", &[0.5; 3]),
    ("INTEL_TO_SHOW_MASTERY", &[0.7; 3]),
    ("INTEL_TO_SHOW_IDEAS", &[0.0; 4]),
    ("NAVY_MAPICON_NAVAL_PORT_VISIBILITY_DETAIL_THRESHOLDS", &[0.0, 0.1, 0.3, 0.7, 0.8]),
    ("AIR_MAPICON_AIR_PORT_VISIBILITY_DETAIL_THRESHOLDS", &[0.0, 0.3, 0.7, 0.8]),
    ("AIR_MAPICON_MISSION_COUNT_INTEL_MIN", &[0.3; 18]),
    ("AIR_MAPICON_MISSION_COUNT_INTEL_MAX", &[0.6; 18]),
    ("AIR_MAPICON_MISSION_COUNT_INTEL_RANGE_AT_LOWEST_INTEL", &[0.5; 18]),
];

impl Default for IntelVisibilityTables {
    fn default() -> Self {
        Self {
            sources: IntelSourceRules::default(),
            country_maximums: [100.0; 4],
            cipher_maximums: [60.0; 4],
            legacy_crypto_factors: [15.0; 4],
            passive_cipher: [10.0; 4],
            active_cipher: [50.0; 4],
            alliance_factor: 0.3,
            ideology_to_others: [[20.0, 5.0, 20.0, 5.0], [15.0, 10.0, 10.0, 10.0], [10.0, 7.5, 12.5, 7.5], [20.0, 10.0, 20.0, 10.0]],
            counts: COUNT_RULES
                .iter()
                .map(|&(kind, _, _, _, min, max, range)| (kind, IntelCountRule { minimum: min, exact: max, range_at_lowest: range }))
                .collect(),
            thresholds: THRESHOLDS.iter().map(|&(k, v)| (k.into(), v)).collect(),
            array_thresholds: ARRAY_THRESHOLDS.iter().map(|&(k, v)| (k.into(), v.to_vec())).collect(),
            map_cutoffs: vec![(0.1, -50.0), (0.4, 0.0), (0.6, 50.0), (1.0, 100.0)],
            technology_modifiers: BTreeMap::new(),
            dynamic_modifier_constants: BTreeMap::new(),
        }
    }
}

fn number(raw: &str, key: &str) -> Result<f64, String> {
    let value: f64 = raw.parse().map_err(|_| format!("numeric intelligence define {key}"))?;
    if !value.is_finite() {
        return Err(format!("nonfinite intelligence define {key}"));
    }
    Ok(value)
}
fn array(raw: &str, key: &str, length: usize) -> Result<Vec<f64>, String> {
    let values: Vec<_> = raw.split(',').map(|s| number(s.trim(), key)).collect::<Result<_, _>>()?;
    if values.len() != length {
        return Err(format!("intelligence define {key} length"));
    }
    Ok(values)
}
fn fraction(value: f64, key: &str) -> Result<f64, String> {
    if !(0.0..=1.0).contains(&value) {
        return Err(format!("invalid intelligence threshold {key}"));
    }
    Ok(value)
}
impl IntelVisibilityTables {
    pub fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Self, String> {
        let mut rules = Self::default();
        if let Some(country) = sections.get("NCOUNTRY")
            && let Some(raw) = country.get("INTEL_FROM_ALLIANCE_FACTOR")
        {
            rules.alliance_factor = fraction(number(raw, "INTEL_FROM_ALLIANCE_FACTOR")?, "INTEL_FROM_ALLIANCE_FACTOR")?;
        }
        let Some(intel) = sections.get("NINTEL") else {
            return Ok(rules);
        };
        for (key, dest) in [
            ("COUNTRY_LEVEL_INTEL_MAXIMUMS", &mut rules.country_maximums),
            ("ENCRYPTION_DECRYPTION_INTEL_FACTORS", &mut rules.legacy_crypto_factors),
        ] {
            if let Some(raw) = intel.get(key) {
                let values = array(raw, key, 4)?;
                if !values.iter().all(|&n| n >= 0.0) {
                    return Err(format!("negative intelligence source maximum {key}"));
                }
                dest.copy_from_slice(&values);
            }
        }
        if let Some(raw) = intel.get("STATIC_INTEL_SOURCE_BROKEN_CYPHER_MAXIMUMS") {
            // Native static-source maximums permit {} to inherit the country cap.
            if raw.trim().is_empty() {
                rules.cipher_maximums = rules.country_maximums;
            } else {
                let values = array(raw, "STATIC_INTEL_SOURCE_BROKEN_CYPHER_MAXIMUMS", 4)?;
                if !values.iter().all(|&n| n >= 0.0) {
                    return Err("negative cipher intelligence maximum".into());
                }
                rules.cipher_maximums.copy_from_slice(&values);
            }
        }
        for &(kind, min_key, max_key, range_key, _, _, _) in COUNT_RULES {
            let rule = rules.counts.get_mut(&kind).ok_or_else(|| format!("unknown intelligence count {kind:?}"))?;
            if let Some(raw) = intel.get(min_key) {
                rule.minimum = fraction(number(raw, min_key)?, min_key)?;
            }
            if let Some(raw) = intel.get(max_key) {
                rule.exact = Some(fraction(number(raw, max_key)?, max_key)?);
            }
            if let Some(raw) = intel.get(range_key) {
                rule.range_at_lowest = fraction(number(raw, range_key)?, range_key)?;
            }
            if !rule.exact.is_none_or(|max| max > rule.minimum) {
                return Err(format!("inverted intelligence count range {min_key}"));
            }
        }
        for &(key, _) in THRESHOLDS {
            if let Some(raw) = intel.get(key) {
                rules.thresholds.insert(key.into(), fraction(number(raw, key)?, key)?);
            }
        }
        for &(key, defaults) in ARRAY_THRESHOLDS {
            if let Some(raw) = intel.get(key) {
                let values = array(raw, key, defaults.len())?.into_iter().map(|v| fraction(v, key)).collect::<Result<Vec<_>, _>>()?;
                if key.ends_with("DETAIL_THRESHOLDS") && !values.pairs().all(|a| matches!(a, [x, y] if x <= y)) {
                    return Err(format!("unordered port intelligence details {key}"));
                }
                rules.array_thresholds.insert(key.into(), values);
            }
        }
        let mins =
            rules.array_thresholds.get("AIR_MAPICON_MISSION_COUNT_INTEL_MIN").ok_or("missing AIR_MAPICON_MISSION_COUNT_INTEL_MIN")?;
        let maxs =
            rules.array_thresholds.get("AIR_MAPICON_MISSION_COUNT_INTEL_MAX").ok_or("missing AIR_MAPICON_MISSION_COUNT_INTEL_MAX")?;
        if !mins.iter().zip(maxs).all(|(min, max)| min < max) {
            return Err("inverted air mission intelligence range".into());
        }
        let navy_min =
            rules.thresholds.get("NAVY_MAPICON_MISSION_COUNT_INTEL_MIN").ok_or("missing NAVY_MAPICON_MISSION_COUNT_INTEL_MIN")?;
        let navy_max =
            rules.thresholds.get("NAVY_MAPICON_MISSION_COUNT_INTEL_MAX").ok_or("missing NAVY_MAPICON_MISSION_COUNT_INTEL_MAX")?;
        if navy_min >= navy_max {
            return Err("inverted naval mission intelligence range".into());
        }
        if let Some(raw) = intel.get("MAP_INTEL_VISIBILITY_CUTOFFS") {
            let values = array(raw, "MAP_INTEL_VISIBILITY_CUTOFFS", 8)?;
            let pairs: Vec<_> = values
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[cutoff, mult]| Ok((fraction(cutoff, "MAP_INTEL_VISIBILITY_CUTOFFS")?, mult)))
                .collect::<Result<_, String>>()?;
            if !pairs.pairs().all(|v| matches!(v, [a, b] if a.0 < b.0)) {
                return Err("unordered map intelligence cutoffs".into());
            }
            rules.map_cutoffs = pairs;
        }
        rules.sources.load_sections(intel, rules.country_maximums)?;
        Ok(rules)
    }
    pub fn count(&self, kind: IntelCountKind, levels: [f64; 4], actual: u64) -> IntelCount {
        self.counts.get(&kind).map_or(IntelCount::Unknown, |rule| rule.project(level_of(levels, kind.category()), actual))
    }
    pub fn visible(&self, key: &str, category: IntelCategory, levels: [f64; 4]) -> bool {
        self.thresholds.get(key).is_some_and(|&v| level_of(levels, category).is_finite() && level_of(levels, category) >= v * 100.0)
    }
    pub fn array_visible(&self, key: &str, category: IntelCategory, element: usize, levels: [f64; 4]) -> bool {
        self.array_thresholds
            .get(key)
            .and_then(|v| v.get(element))
            .is_some_and(|&v| level_of(levels, category).is_finite() && level_of(levels, category) >= v * 100.0)
    }
    pub fn air_mission_count(&self, native_mission: usize, percent: f64, actual: u64) -> IntelCount {
        let field = |key: &str| self.array_thresholds.get(key).and_then(|a| a.get(native_mission)).copied();
        let (Some(minimum), Some(exact), Some(range_at_lowest)) = (
            field("AIR_MAPICON_MISSION_COUNT_INTEL_MIN"),
            field("AIR_MAPICON_MISSION_COUNT_INTEL_MAX"),
            field("AIR_MAPICON_MISSION_COUNT_INTEL_RANGE_AT_LOWEST_INTEL"),
        ) else {
            return IntelCount::Unknown;
        };
        IntelCountRule { minimum, exact: Some(exact), range_at_lowest }.project(percent, actual)
    }
    /// The cutoffs are native. Linear interpolation between them is an estimate;
    /// this value alone never establishes a contact or identifies a unit.
    pub fn map_bonus(&self, percent: f64) -> f64 {
        if !percent.is_finite() || self.map_cutoffs.is_empty() {
            return 0.0;
        }
        let x = percent / 100.0;
        if let Some(&(first_x, first_bonus)) = self.map_cutoffs.first()
            && x <= first_x
        {
            return first_bonus;
        }
        for pair in self.map_cutoffs.pairs() {
            if x <= pair[1].0 {
                return pair[0].1 + (pair[1].1 - pair[0].1) * (x - pair[0].0) / (pair[1].0 - pair[0].0);
            }
        }
        self.map_cutoffs.last().map_or(0.0, |&(_, bonus)| bonus)
    }
}

pub fn intelligence_modifier(key: &str) -> bool {
    matches!(
        key,
        "encryption"
            | "decryption"
            | "intel_from_combat_factor"
            | "intel_from_operatives_factor"
            | "intel_network_gain"
            | "intel_network_gain_factor"
    ) || IntelCategory::ALL.iter().any(|category| {
        let prefix = category.modifier_prefix();
        key.strip_prefix(prefix).is_some_and(|suffix| matches!(suffix, "_intel_to_others" | "_intel_factor"))
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CountryIntel {
    /// Unresolved active modifier expressions are not usable evidence for a category.
    pub modifier_valid: [bool; 4],
    pub levels: [f64; 4],
    pub direct: [f64; 4],
    pub alliance: [f64; 4],
    pub diplomatic: [f64; 4],
    pub cipher: [f64; 4],
    pub legacy_crypto: [f64; 4],
    pub air_recon: [f64; 4],
    pub radar: [f64; 4],
    pub combat: [f64; 4],
    pub captured_operative: [f64; 4],
    pub network: [f64; 4],
    pub operation_tokens: [f64; 4],
    pub operation_rewards: [f64; 4],
    /// Older agency token archives have no recoverable target identity.
    pub operation_token_targets_known: bool,
    /// Country-only network strength cannot prove its geographic coverage.
    pub network_coverage_known: bool,
}

#[derive(Clone, Debug, Default)]
pub struct IntelCapabilities {
    pub focus_tree: bool,
    pub current_focus: bool,
    pub focus_progress: bool,
    pub tech_counts: [bool; 4],
    pub previous_research: [bool; 4],
    pub current_research: [bool; 4],
    pub grand_doctrines: [bool; 3],
    pub subdoctrines: [bool; 3],
    pub mastery: [bool; 3],
    pub ideas: [bool; 4],
    pub basic_templates: bool,
    pub exact_templates: bool,
    pub equipment_ratio: bool,
    pub army_designs: bool,
    pub navy_classes: bool,
    pub navy_designs: bool,
    pub air_classes: bool,
    pub air_designs: bool,
    pub trade_partners: bool,
    pub trade_routes: bool,
    pub trade_amounts: bool,
    pub anti_air_reduction: bool,
    pub navy_categories: bool,
    /// Category order: civilian, army, navy, air. A raid uses its relevant category.
    pub raid_launch_warning: [bool; 4],
    pub resource_routes: bool,
    pub resource_tooltips: bool,
    pub supply_routes: bool,
    pub supply_tooltips: bool,
    pub railway_status: bool,
    pub naval_ports: bool,
    pub air_ports: bool,
    pub naval_port_detail: usize,
    pub air_port_detail: usize,
    pub map_bonus: f64,
}

/// Intel level of one category; the four-element array covers every category.
fn level_of(levels: [f64; 4], category: IntelCategory) -> f64 {
    levels.get(category.index()).copied().unwrap_or(0.0)
}

impl IntelVisibilityTables {
    pub fn capabilities(&self, levels: [f64; 4]) -> IntelCapabilities {
        use IntelCategory::{Air, Army, Civilian, Navy};
        let visible = |key, category| self.visible(key, category, levels);
        let categories = IntelCategory::ALL;
        let array = |key| std::array::from_fn(|i| categories.get(i).is_some_and(|&c| self.array_visible(key, c, i, levels)));
        let doctrines = |key| std::array::from_fn(|i| categories.get(i + 1).is_some_and(|&c| self.array_visible(key, c, i, levels)));
        let detail = |key: &str, category: IntelCategory| {
            self.array_thresholds
                .get(key)
                .map_or(0, |v| v.iter().take_while(|&&min| level_of(levels, category) >= min * 100.0).count().saturating_sub(1))
        };
        IntelCapabilities {
            trade_amounts: visible("CIVILIAN_TRADE_SHOW_TRADE_AMOUNTS", Civilian),
            anti_air_reduction: visible("CIVILIAN_INTEL_NEEDED_TO_SHOW_ANTI_AIR_REDUCTION", Civilian),
            navy_categories: visible("NAVY_MIN_INTEL_TO_SHOW_EXISTING_CATEGORY_TYPES", Navy),
            raid_launch_warning: std::array::from_fn(|i| {
                categories.get(i).is_some_and(|&c| visible("RAID_MIN_INTEL_FOR_WARNING_ON_LAUNCH", c))
            }),
            railway_status: visible("CIVILIAN_MIN_INTEL_TO_SHOW_RAIL_STAUS", Civilian),
            focus_tree: visible("CIVILIAN_INTEL_NEEDED_TO_SHOW_FOCUS_TREE", Civilian),
            current_focus: visible("CIVILIAN_INTEL_NEEDED_TO_SHOW_CURRENT_FOCUS", Civilian),
            focus_progress: visible("CIVILIAN_INTEL_NEEDED_TO_SHOW_CURRENT_FOCUS_PROGRESS", Civilian),
            tech_counts: array("INTEL_TO_SHOW_TECH_COUNT"),
            previous_research: array("INTEL_TO_SHOW_PREVIOUSLY_RESEARCHED"),
            current_research: array("INTEL_TO_SHOW_CURRENTLY_RESEARCHED"),
            grand_doctrines: doctrines("INTEL_TO_SHOW_GRAND_DOCTRINE"),
            subdoctrines: doctrines("INTEL_TO_SHOW_SUBDOCTRINES"),
            mastery: doctrines("INTEL_TO_SHOW_MASTERY"),
            ideas: array("INTEL_TO_SHOW_IDEAS"),
            basic_templates: visible("ARMY_MIN_INTEL_TO_SHOW_BASIC_TEMPLATE_INFO", Army),
            exact_templates: visible("ARMY_MIN_INTEL_TO_SHOW_EXACT_TEMPLATE_INFO", Army),
            equipment_ratio: visible("ARMY_MIN_INTEL_TO_SHOW_EQUIPMENT_RATIO", Army),
            army_designs: visible("ARMY_MIN_INTEL_TO_SHOW_EQUIPMENT_DESIGN_DETAILS", Army),
            navy_classes: visible("NAVY_MIN_INTEL_TO_SHOW_SHIP_CLASSES", Navy),
            navy_designs: visible("NAVY_MIN_INTEL_TO_SHOW_SHIP_DESIGN_DETAILS", Navy),
            air_classes: visible("AIR_MIN_INTEL_TO_SHOW_AIRWING_CLASSES", Air),
            air_designs: visible("AIR_MIN_INTEL_TO_SHOW_EQUIPMENT_DESIGN_DETAILS", Air),
            trade_partners: visible("CIVILIAN_TRADE_SHOW_TRADE_PARTNERS", Civilian),
            trade_routes: visible("CIVILIAN_MIN_INTEL_FOR_TRADE_ROUTES", Civilian),
            resource_routes: visible("CIVILIAN_MIN_INTEL_FOR_RESOURCE_ORIGIN_ROUTES", Civilian),
            resource_tooltips: visible("CIVILIAN_MIN_INTEL_FOR_RESOURCE_ROUTES_TOOLTIPS", Civilian),
            supply_routes: visible("ARMY_MIN_INTEL_FOR_SUPPLY_ROUTES", Army),
            supply_tooltips: visible("ARMY_MIN_INTEL_FOR_SUPPLY_ROUTES_TOOLTIPS", Army),
            naval_ports: visible("NAVY_MAPICON_SHOW_ALL_NAVAL_PORTS", Navy),
            air_ports: visible("AIR_MAPICON_SHOW_ALL_AIR_PORTS", Air),
            naval_port_detail: detail("NAVY_MAPICON_NAVAL_PORT_VISIBILITY_DETAIL_THRESHOLDS", Navy),
            air_port_detail: detail("AIR_MAPICON_AIR_PORT_VISIBILITY_DETAIL_THRESHOLDS", Air),
            map_bonus: self.map_bonus(levels[1]),
        }
    }
}
