//! Loads `common/defines/*.lua` and exposes typed game constants.
//! Falls back to hardcoded defaults so the engine runs without game files.
use aoww_types::cast;
use aoww_types::slice::Pairs;

use std::collections::HashMap;
use std::path::Path;

/// Multiplier on every aircraft's `air_attack` stat, applied where the aircraft stats are built
/// (own design, docs/air.md#air-attack-factor). Air-combat damage is proportional to the attack
/// stat, so combat shoots down a hundred times as many planes as the game's own numbers do; in a
/// Historical run the world lost under 100 planes to combat in 1,400 days without it.
pub const AIR_ATTACK_FACTOR: f64 = 100.0;

/// Multiplier on an aircraft's strike stats `air_ground_attack` (close air support, logistics
/// strikes), `air_bombing` and `naval_strike_attack`, applied where the aircraft stats are built
/// (own design, docs/air.md#air-strike-factor). The cap `AIR_WING_MAX_STATS_BOMBING` on the
/// bombing stat is multiplied by the same factor when read, so the stat is not clamped back.
pub const AIR_STRIKE_STAT_FACTOR: f64 = 10.0;

/// The factor on aircraft stat `key` (1 for every other stat).
pub fn aircraft_stat_factor(key: &str) -> f64 {
    match key {
        "air_attack" => AIR_ATTACK_FACTOR,
        "air_ground_attack" | "air_bombing" | "naval_strike_attack" => AIR_STRIKE_STAT_FACTOR,
        _ => 1.0,
    }
}

/// Multiplier on the game's `NMilitary.ENEMY_AIR_SUPERIORITY_IMPACT` (-0.35, the defence penalty of
/// divisions under enemy air superiority) and `ENEMY_AIR_SUPERIORITY_SPEED_IMPACT` (-0.3, the speed
/// penalty), applied where the defines are read (own design, docs/air.md#air-influence-factor).
/// The penalties become -0.525 and -0.45 at full superiority and no anti-air.
pub const AIR_INFLUENCE_FACTOR: f32 = 1.5;

/// A define, table or transport/weather modifier file that is present but malformed.
/// The message names the offending key or file so the player can fix the local data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinesError(String);

impl DefinesError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub(crate) fn from_args(args: std::fmt::Arguments<'_>) -> Self {
        Self(args.to_string())
    }

    pub fn message(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DefinesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DefinesError {}

/// `Option`/`Result` to a [`DefinesError`] carrying a fixed description of what was expected.
pub(crate) trait Need<T> {
    fn need(self, what: &str) -> Result<T, DefinesError>;
}

impl<T> Need<T> for Option<T> {
    fn need(self, what: &str) -> Result<T, DefinesError> {
        self.ok_or_else(|| DefinesError::new(what))
    }
}

impl<T, E> Need<T> for Result<T, E> {
    fn need(self, what: &str) -> Result<T, DefinesError> {
        self.map_err(|_| DefinesError::new(what))
    }
}

/// Returns a [`DefinesError`] built from the format arguments unless the condition holds.
macro_rules! ensure {
    ($cond:expr, $($arg:tt)+) => {
        let holds: bool = $cond;
        if !holds {
            return Err($crate::defines::DefinesError::from_args(format_args!($($arg)+)));
        }
    };
}

/// One air weather condition's static modifiers: `efficiency` and `targetting`
/// are multipliers (1 + modifier), `detection` and `accidents` raw modifiers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirWeatherEffect {
    pub efficiency: f32,
    pub detection: f32,
    pub accidents: f32,
    pub targetting: f32,
}

impl AirWeatherEffect {
    pub const CLEAR: AirWeatherEffect = AirWeatherEffect { efficiency: 1.0, detection: 0.0, accidents: 0.0, targetting: 1.0 };
}
#[path = "defines_navy_experience.rs"]
mod navy_experience;
pub use navy_experience::NavyShipExperienceRules;
#[path = "defines_carrier_battle.rs"]
mod carrier_battle;
pub use carrier_battle::CarrierBattleRules;
#[path = "defines_supply.rs"]
mod supply_routing;
pub use supply_routing::SupplyRoutingRules;
#[path = "defines_naval_search.rs"]
mod naval_search;
pub use naval_search::NavalSearchRules;
#[path = "defines_army_hq.rs"]
mod army_hq;
pub use army_hq::ArmyHqRules;
#[path = "defines_naval_condition.rs"]
mod naval_condition;
pub use naval_condition::NavalConditionRules;
#[path = "defines_naval_position.rs"]
mod naval_position;
pub use naval_position::{NavalPositionRules, PositioningEffects, PositioningSide};
#[path = "defines_naval_mines.rs"]
mod naval_mines;
pub use naval_mines::NavalMineRules;
#[path = "defines_naval_shore.rs"]
mod naval_shore;
pub use naval_shore::ShoreBombardmentRules;
#[path = "defines_bombing.rs"]
mod bombing;
pub use bombing::BombingRules;
#[path = "defines_cas_aa.rs"]
mod cas_aa;
#[path = "defines_faction_theaters.rs"]
mod faction_theaters;
pub use faction_theaters::FactionTheaterRules;
#[path = "defines_intelligence_coordination.rs"]
mod intelligence_coordination;
pub use intelligence_coordination::SpymasterRules;
#[path = "defines_decision_runtime.rs"]
mod decision_runtime;
#[path = "defines_resistance_target.rs"]
/// Resistance target calculation shared with simulation consumers.
pub mod resistance_target;
pub use decision_runtime::DecisionRuntimeRules;

/// Region weather effects from `common/modifiers`, before equipment mitigation.
#[derive(Debug, Clone, Copy, Default)]
pub struct NavalWeatherModifiers {
    pub hit_chance: f32,
    pub speed: f32,
    pub detection: f32,
}

/// Per-wing experience endpoints from common/modifiers, before country bonuses.
#[derive(Debug, Clone, Copy, Default)]
pub struct AirWingExperienceModifiers {
    pub attack: f32,
    pub agility: f32,
    pub night_penalty: f32,
    pub accidents: f32,
}

/// Native land piercing bands, paired by index rather than interpolated.
#[derive(Debug, Clone)]
pub struct LandPiercingRules {
    thresholds: Vec<f32>,
    damage: Vec<f32>,
}
/// NNavy aggression values and scoring weights read by the engine's naval
/// engagement rule (docs/navy.md#naval-engagement). The retreat hysteresis has
/// no native define.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavalAggression {
    /// `AGGRESSION_SETTINGS_VALUES`: one value per aggression level, 0 (avoid combat) to 4 (maximum).
    pub values: [f32; 5],
    /// `AGGRESSION_LEVEL_BY_MISSION_WEAKER` / `_STRONGER_OR_EQUAL`, by mission index; −1 = built-in.
    pub weaker: [i8; 10],
    pub stronger: [i8; 10],
    /// `AGGRESSION_ARMOR_EFFICIENCY_MULTIPLIER` and its `MIN`/`MAX` caps.
    pub armor_mult: f32,
    pub armor_min: f32,
    pub armor_max: f32,
    /// `AGGRESSION_{LIGHT_GUN,HEAVY_GUN,TORPEDO}_EFFICIENCY_ON_{LIGHT,HEAVY}_SHIPS`.
    pub light_on_light: f32,
    pub heavy_on_light: f32,
    pub torpedo_on_light: f32,
    pub light_on_heavy: f32,
    pub heavy_on_heavy: f32,
    pub torpedo_on_heavy: f32,
    /// Engine rule: a side retreats once its strength × aggression × this < the enemy's.
    pub retreat_hysteresis: f32,
}
impl Default for NavalAggression {
    fn default() -> Self {
        Self {
            values: [0.0, 0.6, 1.25, 2.0, 10000.0],
            weaker: [-1, 0, 3, 2, 1, -1, -1, -1, -1, 2],
            stronger: [-1, 0, 4, 2, 2, -1, -1, -1, -1, 3],
            armor_mult: 1.0,
            armor_min: 0.5,
            armor_max: 1.5,
            light_on_light: 1.0,
            heavy_on_light: 0.25,
            torpedo_on_light: 0.2,
            light_on_heavy: 0.1,
            heavy_on_heavy: 1.0,
            torpedo_on_heavy: 1.5,
            retreat_hysteresis: 0.8,
        }
    }
}
impl NavalAggression {
    fn load(&mut self, m: &HashMap<String, String>) {
        let list = |key: &str| m.get(key).and_then(|s| s.split(',').map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().ok());
        if let Some(v) = list("AGGRESSION_SETTINGS_VALUES")
            .and_then(|v| <[f32; 5]>::try_from(v).ok())
            .filter(|v| v.iter().all(|x| x.is_finite() && *x >= 0.0))
        {
            self.values = v;
        }
        for (key, slot) in [
            ("AGGRESSION_LEVEL_BY_MISSION_WEAKER", &mut self.weaker),
            ("AGGRESSION_LEVEL_BY_MISSION_STRONGER_OR_EQUAL", &mut self.stronger),
        ] {
            if let Some(v) = list(key)
                .and_then(|v| <[f32; 10]>::try_from(v).ok())
                .filter(|v| v.iter().all(|x| x.fract() == 0.0 && (-1.0..=4.0).contains(x)))
            {
                *slot = v.map(|x| cast::f64_to_i8(f64::from(x)));
            }
        }
        for (key, slot) in [
            ("AGGRESSION_ARMOR_EFFICIENCY_MULTIPLIER", &mut self.armor_mult),
            ("AGGRESSION_MIN_ARMOR_EFFICIENCY", &mut self.armor_min),
            ("AGGRESSION_MAX_ARMOR_EFFICIENCY", &mut self.armor_max),
            ("AGGRESSION_LIGHT_GUN_EFFICIENCY_ON_LIGHT_SHIPS", &mut self.light_on_light),
            ("AGGRESSION_HEAVY_GUN_EFFICIENCY_ON_LIGHT_SHIPS", &mut self.heavy_on_light),
            ("AGGRESSION_TORPEDO_EFFICIENCY_ON_LIGHT_SHIPS", &mut self.torpedo_on_light),
            ("AGGRESSION_LIGHT_GUN_EFFICIENCY_ON_HEAVY_SHIPS", &mut self.light_on_heavy),
            ("AGGRESSION_HEAVY_GUN_EFFICIENCY_ON_HEAVY_SHIPS", &mut self.heavy_on_heavy),
            ("AGGRESSION_TORPEDO_EFFICIENCY_ON_HEAVY_SHIPS", &mut self.torpedo_on_heavy),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0) {
                *slot = cast::f64_to_f32(v);
            }
        }
    }
}

impl LandPiercingRules {
    fn from_section(section: &HashMap<String, String>) -> Result<Option<Self>, DefinesError> {
        let thresholds = section.get("PIERCING_THRESHOLDS");
        let damage = section.get("PIERCING_THRESHOLD_DAMAGE_VALUES");
        if thresholds.is_none() && damage.is_none() {
            return Ok(None);
        }
        let parse = |raw: Option<&String>| -> Result<Vec<f32>, DefinesError> {
            raw.need("land piercing requires both arrays")?
                .split(',')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .need("numeric land piercing array")
        };
        let thresholds = parse(thresholds)?;
        let damage = parse(damage)?;
        ensure!(thresholds.len() >= 2 && thresholds.len() == damage.len(), "land piercing arrays require matching lengths of at least two");
        ensure!(
            thresholds.iter().chain(&damage).all(|v| v.is_finite() && *v >= 0.0)
                && thresholds.pairs().all(|v| v[0] > v[1])
                && thresholds.last() == Some(&0.0),
            "land piercing thresholds must descend to zero with finite nonnegative damage"
        );
        Ok(Some(Self { thresholds, damage }))
    }

    pub fn damage_factor(&self, piercing: f32, armor: f32) -> f32 {
        // The native comment specifies full damage against zero armour,
        // including when a mod's first band grants overmatching damage.
        if armor <= 0.0 {
            return 1.0;
        }
        let ratio = piercing.max(0.0) / armor;
        // `from_section` guarantees the table ends at threshold zero, so a band is always found.
        self.thresholds.iter().position(|&threshold| ratio >= threshold).and_then(|index| self.damage.get(index)).copied().unwrap_or(1.0)
    }
}

/// NIntel / NAir reconnaissance inputs; aggregation timing is documented in air.md.
#[derive(Debug, Clone, Copy)]
pub struct AirReconRules {
    pub flat_decay: f64,
    pub mult_decay: f64,
    pub log_factor: f64,
    pub divisor: f64,
    pub maximums: [f64; 4],
    pub absolute_maximums: [f64; 4],
    pub intel_base: f64,
    pub land_distribution: [f64; 4],
    pub sea_distribution: [f64; 4],
    pub land_spot_decay: f64,
    pub naval_spot_decay: f64,
    pub land_spot_chance: f64,
    pub naval_detection_balance: f64,
    pub naval_spot_drop_hours: u32,
    pub naval_normalized_airwing_size: f64,
    /// Original mission indices 14 (recon) and 15 (naval patrol).
    pub naval_mission_spotting: [f64; 2],
}
impl Default for AirReconRules {
    fn default() -> Self {
        Self {
            flat_decay: 0.0,
            mult_decay: 0.995,
            log_factor: 0.05,
            divisor: 200.0,
            maximums: [25.0, 20.0, 30.0, 20.0],
            absolute_maximums: [30.0, 25.0, 35.0, 25.0],
            intel_base: 0.02,
            land_distribution: [10.0, 6.0, 0.0, 3.0],
            sea_distribution: [0.0, 0.0, 10.0, 0.0],
            land_spot_decay: 0.05,
            naval_spot_decay: 1.0,
            land_spot_chance: 0.02,
            naval_detection_balance: 0.5,
            naval_spot_drop_hours: 12,
            naval_normalized_airwing_size: 100.0,
            naval_mission_spotting: [1.0, 1.5],
        }
    }
}

mod schema;
mod sections;
pub use schema::Defines;
#[cfg(test)]
mod table_tests;

impl Defines {
    /// River class of a palette index: Some(0) small, Some(1) large, None
    /// outside the river ranges (docs/land.md#river-crossing).
    pub fn river_class(&self, index: Option<u8>) -> Option<usize> {
        let i = index?;
        if (self.river_small_start..=self.river_small_stop).contains(&i) {
            Some(0)
        } else if i > self.river_small_stop && i <= self.river_large_stop {
            Some(1)
        } else {
            None
        }
    }

    /// Engine rule (docs/air.md#air-weather): the static modifiers a coarse
    /// weather condition stands for. Mud is light rain, monsoon rain heavy
    /// rain, deep snow a blizzard, desert heat a sandstorm (desert heat only
    /// arises on desert provinces).
    pub fn air_weather(&self, weather: aoww_types::WeatherCondition) -> AirWeatherEffect {
        use aoww_types::WeatherCondition as W;
        match weather {
            W::MonsoonRain => AirWeatherEffect {
                efficiency: self.air_rain_efficiency,
                detection: self.air_rain_detection,
                accidents: self.air_rain_accidents,
                targetting: self.bombing.rain_targetting,
            },
            W::DeepSnow => AirWeatherEffect {
                efficiency: self.air_blizzard_efficiency,
                detection: self.air_blizzard_detection,
                accidents: self.air_blizzard_accidents,
                targetting: self.bombing.blizzard_targetting,
            },
            W::Mud => self.air_light_rain,
            W::DesertHeat => self.air_sandstorm,
            _ => AirWeatherEffect::CLEAR,
        }
    }

    /// `LICENSE_ACCEPTANCE_OPINION_FACTOR` as a script number (1/100,000 units), the weight of
    /// the opinion term of licence acceptance (engine rule, docs/equipment.md#licence-acceptance-rule).
    /// The define is held as f32; its shortest round-trip decimal recovers the content literal
    /// when f32 represents it (about seven significant digits), and is then read by the script-number parser (five places, further digits truncated
    /// toward zero). Nonfinite or out-of-range values are unknown.
    pub fn license_opinion_factor_raw(&self) -> Option<i64> {
        let source = self.license_accept_opinion;
        if !source.is_finite() {
            return None;
        }
        if source == 0.0 {
            return Some(0);
        }
        crate::modifiers::ordinary_constant_raw(&source.to_string())
    }

    /// Per-factory IC/CP between the unpowered and powered defines. The common country
    /// coverage is an engine approximation; vanilla's category allocation is not verified.
    pub fn factory_speeds_at_energy(&self, coverage: f32) -> [f64; 3] {
        let ratio = coverage.max(0.0).clamp(0.0, 1.0) as f64;
        let mut speeds = [0.0; 3];
        for ((speed, base), powered) in speeds.iter_mut().zip(self.factory_speed).zip(self.powered_factory_speed) {
            let base = base.max(0.0) as f64;
            let powered = powered.max(0.0) as f64;
            *speed = base + (powered - base) * ratio;
        }
        speeds
    }

    /// Industrial capacity, in hundredths, a military factory yields a day at full efficiency:
    /// the powered `NProduction.POWERED_FACTORY_SPEED_MIL` (4.5).
    pub fn mil_ic_per_factory_day(&self) -> i64 {
        cast::f64_to_i64((self.powered_factory_speed[1] as f64 * 100.0).round())
    }

    /// Military IC interpolation uses rounded hundredth-IC endpoints, matching the
    /// established powered rate even for f32 defines such as 4.6 (460 IC units).
    pub fn mil_ic_per_factory_at_energy(&self, coverage: f32) -> f64 {
        let ratio = coverage.max(0.0).clamp(0.0, 1.0) as f64;
        let base = (self.factory_speed[1].max(0.0) as f64 * 100.0).round();
        let powered = self.mil_ic_per_factory_day().max(0) as f64;
        base + (powered - base) * ratio
    }

    /// Construction points a civilian factory gives a day: `POWERED_FACTORY_SPEED` (5).
    #[cfg(test)]
    pub fn cp_per_factory_day(&self) -> f64 {
        self.powered_factory_speed[0] as f64
    }
}

// ─── Lua parser ─────────────────────────────────────────────────────────────

/// Values by section and key, both upper-cased: `NMILITARY` → `MAX_COMMAND_POWER` → `"200.0"`.
type Sections = HashMap<String, HashMap<String, String>>;

/// Lua source as tokens: names (dotted paths stay one token), numbers,
/// strings (without quotes), and the punctuation `{ } = , ;`.
fn tokenize(src: &str) -> (Vec<String>, Vec<usize>) {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut quoted = Vec::new();
    let mut i = 0;
    // Byte offsets only ever stop on ASCII delimiters, so every `src.get` below is on a
    // char boundary; `get` keeps the tokenizer total instead of panicking on odd input.
    let rest = |i: usize| b.get(i..).unwrap_or_default();
    while let Some(&c) = b.get(i) {
        if c.is_ascii_whitespace() {
            i += 1;
        } else if rest(i).starts_with(b"--[[") {
            i = src.get(i..).and_then(|r| r.find("]]")).map_or(b.len(), |e| i + e + 2);
        } else if rest(i).starts_with(b"--") {
            i = src.get(i..).and_then(|r| r.find('\n')).map_or(b.len(), |e| i + e);
        } else if c == b'"' || c == b'\'' {
            let end = src.get(i + 1..).and_then(|r| r.find(c as char)).map_or(b.len(), |e| i + 1 + e);
            quoted.push(out.len());
            out.push(src.get(i + 1..end).unwrap_or_default().to_string());
            i = end + 1;
        } else if b"{}=,;".contains(&c) {
            out.push((c as char).to_string());
            i += 1;
        } else {
            let start = i;
            while b.get(i).is_some_and(|&d| !d.is_ascii_whitespace() && !b"{}=,;\"'".contains(&d)) && !rest(i).starts_with(b"--") {
                i += 1;
            }
            out.push(src.get(start..i).unwrap_or_default().to_string());
        }
    }
    (out, quoted)
}

/// Reads every scalar in a defines file, in both the game's nested form
/// (`NDefines = { NMilitary = { KEY = 1, }, }`) and the dotted form mods use
/// (`NDefines.NMilitary.KEY = 1`). A value's section is the second part of
/// its path (`NMilitary`); direct `NDefines` scalars and selected arrays are
/// also retained, while other arrays and deeper tables are skipped.
fn parse_defines(src: &str, out: &mut Sections) {
    let (tokens, quoted) = tokenize(src);
    let mut path: Vec<String> = Vec::new();
    // Per open table: how many path parts it pushed (0 for an array element).
    let mut open: Vec<usize> = Vec::new();
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        match t.as_str() {
            "}" => {
                let pushed = open.pop().unwrap_or(0);
                path.truncate(path.len().saturating_sub(pushed));
                i += 1;
            }
            "{" => {
                // An array element that is itself a table.
                open.push(0);
                i += 1;
            }
            "," | ";" | "=" => i += 1,
            name if tokens.get(i + 1).is_some_and(|n| n == "=") => {
                let parts: Vec<String> = name.split('.').map(|p| p.to_ascii_uppercase()).collect();
                match tokens.get(i + 2).map(String::as_str) {
                    Some("{") => {
                        let full: Vec<String> = path.iter().chain(&parts).cloned().collect();
                        let table_key = match full.as_slice() {
                            [_, section, key] => Some((section.as_str(), key.as_str())),
                            _ => None,
                        };
                        if let Some((section, key)) = table_key
                            && section == "NGAME"
                            && key == decision_runtime::INTERFACE_KEY
                        {
                            out.entry(section.to_owned()).or_default().insert(key.to_owned(), "invalid_scalar_table".into());
                        }
                        // This key is scalar: retain malformed tables so the strict loader
                        // rejects them instead of mistaking a present bad value for absence.
                        if let Some((section, key)) = table_key
                            && section == "NAIR"
                            && matches!(key, "AIR_WING_MAX_SIZE" | "CARRIER_SIZE_STAT_INCREMENT" | "SUBMARINE_CARRIER_SIZE_STAT_INCREMENT")
                        {
                            out.entry(section.to_owned()).or_default().insert(key.to_owned(), "invalid_scalar_table".into());
                        }
                        let array = table_key.is_some_and(|(section, key)| {
                            (section == "NRESISTANCE"
                                && matches!(key, "RESISTANCE_TARGET_MODIFIER_STATE_VP" | "RESISTANCE_DECAY_MODIFIER_FACTORS"))
                                || (section == "NMILITARY"
                                    && matches!(
                                        key,
                                        "PIERCING_THRESHOLDS"
                                            | "PIERCING_THRESHOLD_DAMAGE_VALUES"
                                            | "UNIT_EXP_LEVELS"
                                            | "NEW_OPERATIVE_RANDOM_PERSONALITY_TRAIT_CHANCES"
                                            | "NEW_OPERATIVE_RANDOM_BASIC_TRAIT_CHANCES"
                                            | "NEW_OPERATIVE_RANDOM_STATUS_TRAIT_CHANCES"
                                    ))
                                || (section == "NNAVY"
                                    && matches!(
                                        key,
                                        "BASE_GUN_COOLDOWNS"
                                            | "NAVY_PIERCING_THRESHOLDS"
                                            | "AGGRESSION_SETTINGS_VALUES"
                                            | "AGGRESSION_LEVEL_BY_MISSION_WEAKER"
                                            | "AGGRESSION_LEVEL_BY_MISSION_STRONGER_OR_EQUAL"
                                            | "NAVY_PIERCING_THRESHOLD_DAMAGE_VALUES"
                                            | "NAVY_PIERCING_THRESHOLD_CRITICAL_VALUES"
                                            | "AIR_MISSION_SPOTTING_FACTORS"
                                            | "MISSION_EXP_RATIOS"
                                            | "MISSION_FUEL_COSTS"
                                            | "CARRIER_OFFENSIVE_STANCE_SORTIE_RATIO"
                                    ))
                                || (section == "NDOCTRINES" && key == "NAVAL_MISSION_MASTERY_GAIN_FACTORS")
                                || (section == "NOPERATIVES"
                                    && matches!(
                                        key,
                                        "OPERATIVE_MISSION_DETECTION_CHANCE_FACTOR" | "OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER"
                                    ))
                                || (section == "NINTEL"
                                    && matches!(
                                        key,
                                        "DYNAMIC_INTEL_SOURCE_AIR_RECON_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_AIR_RECON_ABSOLUTE_MAXIMUMS"
                                            | "RECON_PLANE_LAND_DISTRIBUTION"
                                            | "RECON_PLANE_SEA_DISTRIBUTION"
                                            | "COUNTRY_LEVEL_INTEL_MAXIMUMS"
                                            | "STATIC_INTEL_SOURCE_BROKEN_CYPHER_MAXIMUMS"
                                            | "ENCRYPTION_DECRYPTION_INTEL_FACTORS"
                                            | "STATIC_INTEL_SOURCE_RADAR_MAXIMUMS"
                                            | "STATIC_INTEL_SOURCE_INTEL_NETWORK_MAXIMUMS"
                                            | "STATIC_INTEL_SOURCE_OPERATIONS_TOKEN_MAXIMUMS"
                                            | "AIR_MAPICON_MISSION_COUNT_INTEL_MIN"
                                            | "AIR_MAPICON_MISSION_COUNT_INTEL_MAX"
                                            | "AIR_MAPICON_MISSION_COUNT_INTEL_RANGE_AT_LOWEST_INTEL"
                                            | "RADAR_BASE_INTEL_VALUES_FOR_COUNTRY_COVERAGE_PERCENTAGE"
                                            | "RADAR_BASE_INTEL_VALUES_FOR_COVERED_LAND_PROVINCES"
                                            | "RADAR_BASE_INTEL_VALUES_FOR_COVERED_SEA_PROVINCES"
                                            | "RADAR_NAVY_INTEL_FACTOR_PER_SHIP_TYPE"
                                            | "CAPTURED_OPERATIVE_INTEL_YIELD"
                                            | "DYNAMIC_INTEL_SOURCE_LAND_COMBAT_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_LAND_COMBAT_ABSOLUTE_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_NAVAL_COMBAT_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_NAVAL_COMBAT_ABSOLUTE_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_AIR_COMBAT_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_AIR_COMBAT_ABSOLUTE_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_CAPTURED_OPERATIVE_MAXIMUMS"
                                            | "DYNAMIC_INTEL_SOURCE_CAPTURED_OPERATIVE_ABSOLUTE_MAXIMUMS"
                                            | "INTEL_TO_SHOW_TECH_COUNT"
                                            | "INTEL_TO_SHOW_PREVIOUSLY_RESEARCHED"
                                            | "INTEL_TO_SHOW_CURRENTLY_RESEARCHED"
                                            | "INTEL_TO_SHOW_GRAND_DOCTRINE"
                                            | "INTEL_TO_SHOW_SUBDOCTRINES"
                                            | "INTEL_TO_SHOW_MASTERY"
                                            | "INTEL_TO_SHOW_IDEAS"
                                            | "MAP_INTEL_VISIBILITY_CUTOFFS"
                                            | "NAVY_MAPICON_NAVAL_PORT_VISIBILITY_DETAIL_THRESHOLDS"
                                            | "AIR_MAPICON_AIR_PORT_VISIBILITY_DETAIL_THRESHOLDS"
                                    ))
                                || (section == "NPROJECT"
                                    && matches!(
                                        key,
                                        "RECRUIT_SCIENTIST_COST"
                                            | "SCIENTIST_SKILL_LEVEL_THRESHOLDS"
                                            | "SCIENTIST_SKILL_LEVEL_SPEED_MODIFIER"
                                    ))
                                || (section == "NAIR"
                                    && matches!(key, "MISSION_COMMAND_POWER_COSTS" | "MISSION_FUEL_COSTS" | "AIR_WING_XP_LEVELS"))
                        });
                        if let Some((section, key)) = table_key.filter(|_| array) {
                            let piercing_array =
                                section == "NMILITARY" && matches!(key, "PIERCING_THRESHOLDS" | "PIERCING_THRESHOLD_DAMAGE_VALUES");
                            let mission_array = piercing_array
                                || matches!(section, "NAIR" | "NDOCTRINES" | "NINTEL" | "NOPERATIVES")
                                || section == "NNAVY"
                                    && matches!(
                                        key,
                                        "AIR_MISSION_SPOTTING_FACTORS"
                                            | "MISSION_EXP_RATIOS"
                                            | "MISSION_FUEL_COSTS"
                                            | "CARRIER_OFFENSIVE_STANCE_SORTIE_RATIO"
                                    )
                                || section == "NMILITARY" && key.starts_with("NEW_OPERATIVE_RANDOM_");
                            let mut values = Vec::new();
                            let mut depth = 1usize;
                            let mut end = i + 3;
                            while let Some(token) = tokens.get(end) {
                                match token.as_str() {
                                    "{" => {
                                        depth += 1;
                                        if mission_array {
                                            values.push("invalid_nested_array".into());
                                        }
                                    }
                                    "}" => {
                                        depth -= 1;
                                        if depth == 0 {
                                            break;
                                        }
                                    }
                                    value if depth == 1 && value.parse::<f32>().is_ok() => values.push(value.to_owned()),
                                    value if mission_array && depth == 1 && !matches!(value, "," | ";") => values.push(value.to_owned()),
                                    _ => {}
                                }
                                end += 1;
                            }
                            if depth == 0 {
                                out.entry(section.to_owned()).or_default().insert(key.to_owned(), values.join(","));
                                i = end + 1;
                            } else {
                                if piercing_array {
                                    out.entry(section.to_owned()).or_default().insert(key.to_owned(), "invalid_unclosed_array".into());
                                }
                                i += 3;
                            }
                        } else {
                            open.push(parts.len());
                            path.extend(parts);
                            i += 3;
                        }
                    }
                    Some(value) => {
                        let full: Vec<&String> = path.iter().chain(&parts).collect();
                        match full.as_slice() {
                            [root, name] if *root == "NDEFINES" => {
                                out.entry("NDEFINES".to_owned()).or_default().insert((*name).clone(), value.to_string());
                            }
                            [root, section, key] => {
                                let value = if *section == "NGAME"
                                    && *key == decision_runtime::INTERFACE_KEY
                                    && (*root != "NDEFINES" || !decision_runtime::plain_scalar(&tokens, &quoted, i + 2))
                                {
                                    "invalid_native_lua_scalar"
                                } else {
                                    value
                                };
                                out.entry((*section).clone()).or_default().insert((*key).clone(), value.to_string());
                            }
                            _ => {}
                        }
                        i += 3;
                    }
                    None => i += 2,
                }
            }
            _ => i += 1,
        }
    }
}

fn get_f(m: &HashMap<String, String>, key: &str) -> Option<f64> {
    m.get(key)?.parse().ok()
}

#[cfg(test)]
include!("defines_direct_tests.rs");
fn get_i(m: &HashMap<String, String>, key: &str) -> Option<i64> {
    let s = m.get(key)?;
    s.parse::<i64>().ok().or_else(|| s.parse::<f64>().ok().map(cast::f64_to_i64))
}

fn get_pairs(m: &HashMap<String, String>, key: &str) -> Option<Vec<(f32, f32)>> {
    let values: Vec<f32> = m.get(key)?.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
    if !values.len().is_multiple_of(2) {
        return None;
    }
    Some(values.as_chunks::<2>().0.iter().map(|pair| (pair[0], pair[1])).collect())
}

fn get_mission_costs(m: &HashMap<String, String>, key: &str) -> Option<Vec<f32>> {
    let values: Vec<f32> = m.get(key)?.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
    // Keep the entire source table, including missions added after air supply.
    // Reject a malformed entry without shifting every subsequent mission index.
    (values.len() >= 11 && values.len() <= 64 && values.iter().all(|v| v.is_finite() && *v >= 0.0)).then_some(values)
}

fn pct_to_i(m: &HashMap<String, String>, key: &str) -> Option<i32> {
    Some(cast::f64_to_i32((get_f(m, key)? * 100.0).round()))
}
fn pct1000(m: &HashMap<String, String>, key: &str) -> Option<i32> {
    Some(cast::f64_to_i32((get_f(m, key)? * 1000.0).round()))
}

/// Every scalar define in the `.lua` files of `dir`, later files (by name)
/// overriding earlier ones, as the game loads them.
pub fn read_sections(dir: &Path) -> Sections {
    let mut sections = Sections::new();
    for entry in walkdir(dir) {
        if let Ok(src) = std::fs::read_to_string(&entry) {
            parse_defines(&src, &mut sections);
        }
    }
    sections
}

pub fn load(dir: &Path) -> Result<Defines, DefinesError> {
    let mut d = from_sections(&read_sections(dir))?;
    if let Some(common) = dir.parent() {
        let equipment_path = common.join("units/equipment/quad_engine_airframe.txt");
        if equipment_path.is_file() {
            let text = crate::pdx::read_text(&equipment_path).need("present transport equipment must be readable")?;
            let (root, warnings) = crate::pdx::parse(&text);
            ensure!(warnings.is_empty(), "malformed transport equipment {}", equipment_path.display());
            if let Some(value) = root
                .get("equipments")
                .and_then(|v| v.as_block())
                .and_then(|b| b.get("transport_plane_equipment"))
                .and_then(|v| v.as_block())
                .and_then(|b| b.get("fuel_consumption"))
            {
                let fuel: f32 = value.as_str().need("scalar transport fuel")?.parse().need("numeric transport fuel")?;
                ensure!(fuel.is_finite() && fuel >= 0.0, "invalid transport fuel in {}", equipment_path.display());
                d.transport_plane_fuel = fuel;
            }
        }
        let modifiers = common.join("modifiers");
        let mut files: Vec<_> = std::fs::read_dir(modifiers)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect();
        files.sort();
        for path in files {
            let src = std::fs::read_to_string(&path).need("present static modifier file must be readable")?;
            let (root, warnings) = crate::pdx::parse(&src);
            ensure!(warnings.is_empty(), "malformed static modifier file {}", path.display());
            navy_experience::load_modifiers(&root, &mut d.navy_ship_experience)?;
            for item in &root.items {
                if matches!(item.key, Some("air_wing_experience_malus_min" | "air_wing_experience_bonus_max")) {
                    ensure!(item.value.as_block().is_some(), "air experience modifier requires a block in {}", path.display());
                }
                let Some(b) = item.value.as_block() else { continue };
                for (block, key, target) in [
                    ("weather_rain_heavy", "air_mission_efficiency", &mut d.air_rain_efficiency),
                    ("weather_blizzard", "air_mission_efficiency", &mut d.air_blizzard_efficiency),
                    ("night", "air_attack_factor", &mut d.air_attack_night_factor),
                    ("night", "air_bombing_targetting", &mut d.air_bombing_night_factor),
                ] {
                    if item.key != Some(block) {
                        continue;
                    }
                    if let Some(value) = b.items.iter().rev().find(|i| i.key == Some(key)) {
                        let n: f32 = value.value.as_str().need("scalar air modifier")?.parse().need("numeric air modifier")?;
                        ensure!(n.is_finite(), "nonfinite air modifier in {}", path.display());
                        *target = (1.0 + n).clamp(0.0, 1.0);
                    }
                }
                for (block, target) in
                    [("weather_rain_heavy", &mut d.air_rain_accidents), ("weather_blizzard", &mut d.air_blizzard_accidents)]
                {
                    if item.key == Some(block)
                        && let Some(value) = b.get("air_accidents")
                    {
                        let value: f32 = value.as_str().need("scalar weather accidents")?.parse().need("numeric weather accidents")?;
                        ensure!(value.is_finite(), "invalid weather accidents in {}", path.display());
                        *target = value;
                    }
                }
                for (block, target) in [("weather_rain_light", &mut d.air_light_rain), ("weather_sandstorm", &mut d.air_sandstorm)] {
                    if item.key != Some(block) {
                        continue;
                    }
                    for (key, field) in
                        [("air_mission_efficiency", &mut target.efficiency), ("air_bombing_targetting", &mut target.targetting)]
                    {
                        if let Some(value) = b.items.iter().rev().find(|i| i.key == Some(key)) {
                            let n: f32 =
                                value.value.as_str().need("scalar air weather modifier")?.parse().need("numeric air weather modifier")?;
                            ensure!(n.is_finite(), "invalid air weather modifier in {}", path.display());
                            *field = (1.0 + n).clamp(0.0, 1.0);
                        }
                    }
                    for (key, field) in [("air_detection", &mut target.detection), ("air_accidents", &mut target.accidents)] {
                        if let Some(value) = b.get(key) {
                            let n: f32 =
                                value.as_str().need("scalar air weather modifier")?.parse().need("numeric air weather modifier")?;
                            ensure!(n.is_finite(), "invalid air weather modifier in {}", path.display());
                            *field = n;
                        }
                    }
                }
                for (block, target) in
                    [("weather_rain_heavy", &mut d.air_rain_detection), ("weather_blizzard", &mut d.air_blizzard_detection)]
                {
                    if item.key == Some(block)
                        && let Some(value) = b.get("air_detection")
                    {
                        let value: f32 = value.as_str().need("scalar weather detection")?.parse().need("numeric weather detection")?;
                        ensure!(value.is_finite(), "invalid weather detection in {}", path.display());
                        *target = value;
                    }
                }
                for (block, target) in
                    [("weather_rain_heavy", &mut d.bombing.rain_targetting), ("weather_blizzard", &mut d.bombing.blizzard_targetting)]
                {
                    if item.key != Some(block) {
                        continue;
                    }
                    if let Some(value) = b.items.iter().rev().find(|i| i.key == Some("air_bombing_targetting")) {
                        let n: f32 = value
                            .value
                            .as_str()
                            .need("scalar bombing weather targeting")?
                            .parse()
                            .need("numeric bombing weather targeting")?;
                        ensure!(n.is_finite(), "invalid bombing weather targeting in {}", path.display());
                        *target = (1.0 + n).max(0.0);
                    }
                }
                for (block, target) in
                    [("weather_rain_heavy", &mut d.naval_rain_weather), ("weather_blizzard", &mut d.naval_blizzard_weather)]
                {
                    if item.key != Some(block) {
                        continue;
                    }
                    for (key, field) in [
                        ("naval_hit_chance", &mut target.hit_chance),
                        ("naval_speed_factor", &mut target.speed),
                        ("naval_detection", &mut target.detection),
                    ] {
                        if let Some(value) = b.get(key) {
                            let n: f32 =
                                value.as_str().need("scalar naval weather modifier")?.parse().need("numeric naval weather modifier")?;
                            ensure!(n.is_finite(), "nonfinite naval weather modifier in {}", path.display());
                            *field = n;
                        }
                    }
                }
                for (block, target) in [
                    ("air_wing_experience_malus_min", &mut d.air_wing_experience_min),
                    ("air_wing_experience_bonus_max", &mut d.air_wing_experience_max),
                ] {
                    if item.key != Some(block) {
                        continue;
                    }
                    for (key, field) in [
                        ("air_attack_factor", &mut target.attack),
                        ("air_agility_factor", &mut target.agility),
                        ("air_night_penalty", &mut target.night_penalty),
                        ("air_accidents_factor", &mut target.accidents),
                    ] {
                        if let Some(value) = b.get(key) {
                            let n: f32 =
                                value.as_str().need("scalar air experience modifier")?.parse().need("numeric air experience modifier")?;
                            ensure!(n.is_finite(), "nonfinite air experience modifier in {}", path.display());
                            *field = n;
                        }
                    }
                }
            }
        }
    }
    Ok(d)
}

/// `Defines` from parsed sections; missing values keep their defaults.
pub fn from_sections(sections: &Sections) -> Result<Defines, DefinesError> {
    sections::from_sections(sections)
}

fn walkdir(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) == Some("lua") {
            out.push(p);
        }
    }
    out.sort();
    out
}

#[cfg(test)]
#[path = "defines_goal_2039_tests.rs"]
mod goal_2039_tests;

#[cfg(test)]
#[path = "defines_license_inputs_tests.rs"]
mod license_inputs_tests;
#[cfg(test)]
#[path = "defines_license_opinion_tests.rs"]
mod license_opinion_tests;
#[cfg(test)]
#[path = "defines_opinion_trust_tests.rs"]
mod opinion_trust_tests;

#[cfg(test)]
#[path = "defines_tests.rs"]
mod tests;
