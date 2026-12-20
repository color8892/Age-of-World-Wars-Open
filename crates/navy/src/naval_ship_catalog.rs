//! Ship catalog: hulls, ship modules, ship classes, named country variants and
//! the naval order of battle (see docs/navy.md#ship-ledger).
//!
//! A static-data layer over the game's real files, independent of `World`:
//! - `common/units/equipment/ship_hull_*.txt` ??hull archetypes, numbered
//!   MTG variants and the legacy pre-MTG hulls (`battleship_1`, `destroyer_2`...).
//! - `common/units/equipment/modules/00_ship_modules.txt` ??module stat blocks.
//! - `common/units/*.txt` ??sub-unit ship classes (`battleship = { type = { capital_ship } }`).
//! - `history/countries/TAG - Name.txt` ??`create_equipment_variant` named designs
//!   (the `version_name` the naval OOB files reference).
//! - `history/units/*naval*.txt` ??fleets, task forces and named ships.
//!
//! Resolution follows the engine's equipment semantics (`src/equipment.rs`): a
//! hull variant inherits every stat it does not set from its `parent` chain and
//! finally its `archetype`; the first setter down the chain wins. Modules sum
//! their `add_stats`, average their `add_average_stats`, and apply
//! `multiply_stats` multiplicatively (the multiplier base is a documented
//! approximation ??vanilla's exact base is not stated in the files). Unsupported
//! references are diagnosed and fail the design; a ship never silently becomes
//! another ship.

use crate::pdx::{self, Block};
use aoww_types::cast::f64_to_f32;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

// ---------------------------------------------------------------------------
// Stats
// ---------------------------------------------------------------------------

/// Raw numeric stats of a hull or design, keyed by the game's own stat names.
pub type StatMap = BTreeMap<String, f32>;

/// The naval stats a resolved design carries. Values are the game's own
/// (`NNavy` scale): `max_strength` is the ship's HP, attacks are per-shot
/// values from the fitted modules and hull.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShipStats {
    /// Light guns (`lg_attack`): anti-screen and anti-submarine gunfire.
    pub lg_attack: f32,
    /// Heavy guns (`hg_attack`): anti-capital gunfire.
    pub hg_attack: f32,
    pub lg_armor_piercing: f32,
    pub hg_armor_piercing: f32,
    pub torpedo_attack: f32,
    /// Depth-charge style attack against submarines (`sub_attack`).
    pub sub_attack: f32,
    pub anti_air_attack: f32,
    /// Actual fitted native mine modules; an absent capability remains zero.
    pub mines_planting: f32,
    pub mines_sweeping: f32,
    pub carrier_size: f32,
    /// Native submarine hangars use an independent stat and plane increment.
    pub submarine_carrier_size: f32,
    /// Full-load hangar detection; distinct from the ship's ordinary detection.
    pub carrier_surface_detection: f32,
    pub carrier_sub_detection: f32,
    pub armor_value: f32,
    pub naval_speed: f32,
    pub surface_detection: f32,
    pub sub_detection: f32,
    pub sub_visibility: f32,
    pub surface_visibility: f32,
    pub naval_range: f32,
    /// Hit points of the ship (`max_strength`).
    pub max_strength: f32,
    /// 0.0??.0.
    pub reliability: f32,
    pub build_cost_ic: f32,
    pub fuel_consumption: f32,
    pub manpower: f32,
    pub naval_dominance_factor: f32,
    /// Evasion, when a hull or module sets it (empty on most vanilla hulls).
    pub evasion: f32,
    /// Per-equipment percentage terms, distinct from the weapon's damage stat.
    pub naval_light_gun_hit_chance_factor: f32,
    pub naval_heavy_gun_hit_chance_factor: f32,
    pub naval_torpedo_hit_chance_factor: f32,
    pub naval_torpedo_damage_reduction_factor: f32,
    pub naval_torpedo_enemy_critical_chance_factor: f32,
    pub naval_weather_penalty_factor: f32,
    /// Native modifier_stat capacity points, resolved through the hull chain.
    pub naval_general_support: f32,
    pub naval_repair_support: f32,
    /// Situation-only support effect on excess critical damage.
    pub naval_critical_effect_factor: f32,
    /// Added by the country (`critical_receive_chance`): scales the chance of a critical hit on this ship.
    pub critical_receive_chance: f32,
}

impl ShipStats {
    /// The published linear model for a known, non-overloaded deck count.
    /// No assumption about airborne membership or overload saturation is made.
    /// This source-model primitive is not yet a live naval-search consumer.
    #[cfg(test)]
    pub fn published_carrier_detection(&self, planes: u32, capacity: u32) -> Option<(f32, f32)> {
        if capacity == 0
            || planes > capacity
            || [self.carrier_surface_detection, self.carrier_sub_detection].iter().any(|v| !v.is_finite() || *v < 0.0)
        {
            return None;
        }
        let ratio = planes as f64 / capacity as f64;
        Some(((self.carrier_surface_detection as f64 * ratio) as f32, (self.carrier_sub_detection as f64 * ratio) as f32))
    }
    /// Reads the recognised keys out of a raw stat map; unrecognised keys are
    /// ignored (see the module docs for the known-unsupported list).
    pub fn from_map(m: &StatMap) -> ShipStats {
        let g = |k: &str| m.get(k).copied().unwrap_or(0.0);
        ShipStats {
            lg_attack: g("lg_attack"),
            hg_attack: g("hg_attack"),
            lg_armor_piercing: g("lg_armor_piercing"),
            hg_armor_piercing: g("hg_armor_piercing"),
            torpedo_attack: g("torpedo_attack"),
            sub_attack: g("sub_attack"),
            anti_air_attack: g("anti_air_attack"),
            mines_planting: g("mines_planting"),
            mines_sweeping: g("mines_sweeping"),
            carrier_size: g("carrier_size"),
            submarine_carrier_size: g("submarine_carrier_size"),
            carrier_surface_detection: g("carrier_surface_detection"),
            carrier_sub_detection: g("carrier_sub_detection"),
            armor_value: g("armor_value"),
            naval_speed: g("naval_speed"),
            surface_detection: g("surface_detection"),
            sub_detection: g("sub_detection"),
            sub_visibility: g("sub_visibility"),
            surface_visibility: g("surface_visibility"),
            naval_range: g("naval_range"),
            max_strength: g("max_strength"),
            reliability: g("reliability"),
            build_cost_ic: g("build_cost_ic"),
            fuel_consumption: g("fuel_consumption"),
            manpower: g("manpower"),
            naval_dominance_factor: g("naval_dominance_factor"),
            evasion: g("evasion"),
            naval_light_gun_hit_chance_factor: g("naval_light_gun_hit_chance_factor"),
            naval_heavy_gun_hit_chance_factor: g("naval_heavy_gun_hit_chance_factor"),
            naval_torpedo_hit_chance_factor: g("naval_torpedo_hit_chance_factor"),
            naval_torpedo_damage_reduction_factor: g("naval_torpedo_damage_reduction_factor"),
            naval_torpedo_enemy_critical_chance_factor: g("naval_torpedo_enemy_critical_chance_factor"),
            naval_weather_penalty_factor: g("naval_weather_penalty_factor"),
            naval_general_support: g("naval_general_support"),
            naval_repair_support: g("naval_repair_support"),
            naval_critical_effect_factor: g("naval_critical_effect_factor"),
            critical_receive_chance: 0.0,
        }
    }

    /// Equipment multiplies the fitted speed and adds to the weather
    /// penalty. Keep those two operations shared with full stat assembly.
    pub fn apply_movement_equipment_bonus(&mut self, bonus: impl Fn(&str) -> f64) {
        self.naval_speed = f64_to_f32(f64::from(self.naval_speed) * (1.0 + bonus("naval_speed")).max(0.0));
        self.naval_weather_penalty_factor += f64_to_f32(bonus("naval_weather_penalty_factor"));
    }

    /// Frozen MIO equipment effects, applied to the fitted ship that received them.
    pub fn apply_equipment_bonus(&mut self, bonus: &BTreeMap<String, f64>) {
        self.apply_movement_equipment_bonus(|key| bonus.get(key).copied().unwrap_or_default());
        for (key, value) in [
            ("lg_attack", &mut self.lg_attack),
            ("hg_attack", &mut self.hg_attack),
            ("lg_armor_piercing", &mut self.lg_armor_piercing),
            ("hg_armor_piercing", &mut self.hg_armor_piercing),
            ("torpedo_attack", &mut self.torpedo_attack),
            ("sub_attack", &mut self.sub_attack),
            ("anti_air_attack", &mut self.anti_air_attack),
            ("carrier_size", &mut self.carrier_size),
            ("submarine_carrier_size", &mut self.submarine_carrier_size),
            ("carrier_surface_detection", &mut self.carrier_surface_detection),
            ("carrier_sub_detection", &mut self.carrier_sub_detection),
            ("mines_planting", &mut self.mines_planting),
            ("mines_sweeping", &mut self.mines_sweeping),
            ("armor_value", &mut self.armor_value),
            ("surface_detection", &mut self.surface_detection),
            ("sub_detection", &mut self.sub_detection),
            ("sub_visibility", &mut self.sub_visibility),
            ("surface_visibility", &mut self.surface_visibility),
            ("naval_range", &mut self.naval_range),
            ("max_strength", &mut self.max_strength),
            ("reliability", &mut self.reliability),
            ("build_cost_ic", &mut self.build_cost_ic),
            ("fuel_consumption", &mut self.fuel_consumption),
            ("manpower", &mut self.manpower),
            ("naval_dominance_factor", &mut self.naval_dominance_factor),
            ("evasion", &mut self.evasion),
        ] {
            *value = f64_to_f32(*value as f64 * (1.0 + bonus.get(key).copied().unwrap_or(0.0)).max(0.0));
        }
        for (key, value) in [
            ("naval_light_gun_hit_chance_factor", &mut self.naval_light_gun_hit_chance_factor),
            ("naval_heavy_gun_hit_chance_factor", &mut self.naval_heavy_gun_hit_chance_factor),
            ("naval_torpedo_hit_chance_factor", &mut self.naval_torpedo_hit_chance_factor),
            ("naval_torpedo_damage_reduction_factor", &mut self.naval_torpedo_damage_reduction_factor),
            ("naval_torpedo_enemy_critical_chance_factor", &mut self.naval_torpedo_enemy_critical_chance_factor),
        ] {
            *value += f64_to_f32(bonus.get(key).copied().unwrap_or(0.0));
        }
    }
}

fn stat_map_from_block(b: &Block) -> StatMap {
    let mut m = StatMap::new();
    for item in &b.items {
        if let (Some(k), Some(v)) = (item.key, item.value.as_f64()) {
            m.insert(k.to_owned(), f64_to_f32(v));
        }
    }
    for stat in b.get_all("modifier_stat").filter_map(|v| v.as_block()) {
        if stat.get_str("type") != Some("naval_support") {
            continue;
        }
        let Some(id) = stat.get_str("modifier").filter(|id| matches!(*id, "naval_general_support" | "naval_repair_support")) else {
            continue;
        };
        if let Some(value) = stat.get_f64("value") {
            m.insert(id.into(), f64_to_f32(value));
        }
    }
    m
}

// ---------------------------------------------------------------------------
// Roles
// ---------------------------------------------------------------------------

/// True / False / Unknown. `Unknown` never passes an eligibility gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tristate {
    True,
    False,
    Unknown,
}

/// How the engine answers `has_dlc = "X"` checks. The catalog never guesses:
/// an `Unknown` answer makes the gated variant unusable (fail closed).
pub trait DlcEligibility {
    fn has_dlc(&self, name: &str) -> Tristate;
}

/// No DLC at all: every `has_dlc` is false.
pub struct NoDlc;

impl DlcEligibility for NoDlc {
    fn has_dlc(&self, _name: &str) -> Tristate {
        Tristate::False
    }
}

/// A fixed DLC set; anything not listed is false. Enough for tests and for a
/// headless integration that knows its DLC state; the engine adapter can do
/// better.
pub struct DlcSet(pub std::collections::BTreeSet<String>);

impl DlcEligibility for DlcSet {
    fn has_dlc(&self, name: &str) -> Tristate {
        if self.0.contains(name) { Tristate::True } else { Tristate::False }
    }
}

/// The combat role of a ship, from its class's `type` list (or its hull's
/// `type` when the class is unknown). `carrier` classes set `capital_ship`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShipRole {
    Capital,
    Screen,
    Submarine,
    Other,
}

/// Maps a class/hull `type` list to a role. Unknown types are `Other`, never guessed.
pub fn role_of_categories(categories: &[String]) -> ShipRole {
    for c in categories {
        match c.as_str() {
            "capital_ship" | "carrier" => return ShipRole::Capital,
            "screen_ship" => return ShipRole::Screen,
            "submarine" => return ShipRole::Submarine,
            _ => {}
        }
    }
    ShipRole::Other
}

// ---------------------------------------------------------------------------
// Catalog entries
// ---------------------------------------------------------------------------

/// One module slot of a hull: the categories it accepts and whether a module
/// is required for a valid design.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlotDef {
    pub categories: Vec<String>,
    pub required: bool,
    /// `inherit` keeps the parent slot; another name copies that slot's rule.
    pub reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModuleCountLimit {
    pub category: String,
    pub comparison: pdx::Op,
    pub count: u32,
}

/// One hull definition: an archetype (`ship_hull_light`), a numbered MTG
/// variant (`ship_hull_light_1`) or a legacy hull (`battleship_1`).
#[derive(Debug, Clone, Default)]
pub struct HullDef {
    pub name: String,
    pub year: i64,
    pub archetype: Option<String>,
    pub parent: Option<String>,
    pub is_archetype: bool,
    /// The hull's own `type` (`capital_ship`, `screen_ship`, `submarine`,
    /// `carrier`); inherited from the chain when unset.
    pub ship_kind: Option<String>,
    /// `None` means the file wrote `module_slots = inherit`.
    pub slots: Option<BTreeMap<String, SlotDef>>,
    /// Slot ??module name (or `empty`). Inherited from the chain when empty.
    pub default_modules: BTreeMap<String, String>,
    /// Stats this definition sets itself (resolved down the chain on demand).
    pub stats: StatMap,
    pub resources: BTreeMap<String, i32>,
    /// Explicit source hull IDs allowed by this destination's can_convert_from.
    pub convert_from: Vec<String>,
    pub module_count_limits: Vec<ModuleCountLimit>,
    pub upgrades: Vec<String>,
}

/// One module from `00_ship_modules.txt`.
#[derive(Debug, Clone, Default)]
pub struct ModuleDef {
    pub name: String,
    pub resources: BTreeMap<String, i32>,
    pub dismantle_cost_ic: f32,
    pub conversions: Vec<(Option<String>, Option<String>, f32)>,
    pub category: Option<String>,
    pub add_equipment_type: Option<String>,
    /// Native missile families admitted by a fitted launcher module.
    pub allow_equipment_type: Vec<String>,
    /// Native platform flag; absence inherits through the module parent chain.
    pub mega_carrier: Option<String>,
    pub add_stats: StatMap,
    /// Vanilla averages these across the fitted modules instead of summing
    /// (used for armor piercing, so stacking guns does not stack piercing).
    pub add_average_stats: StatMap,
    /// Stat ??factor delta, applied as `(1 + v)` per fitted module.
    pub multiply_stats: StatMap,
    pub parent: Option<String>,
    pub forbid_categories: Vec<String>,
    pub xp_cost: Option<f32>,
}

/// Legacy equipment upgrades use the game's per-level deltas and requirements.
#[derive(Debug, Clone, Default)]
pub struct NavalUpgradeDef {
    pub max_level: u32,
    pub deltas: StatMap,
    pub level_requirements: BTreeMap<u32, pdx::Script>,
}

#[derive(Debug, Clone, Copy)]
pub struct NavalXpRules {
    pub add: i32,
    pub replace: i32,
    pub convert: i32,
    pub remove: i32,
    pub upgrade_base: i32,
    pub upgrade_ramp: i32,
}

/// One ship class (sub-unit) from `common/units/*.txt`, e.g. `battleship`,
/// `destroyer`. The OOB `definition` key names one of these.
#[derive(Debug, Clone, Default)]
pub struct ShipClass {
    pub name: String,
    /// The `type` list (`capital_ship`, `screen_ship`, `submarine`...).
    pub categories: Vec<String>,
    /// Precomputed `categories.iter().any(|v| v == "support_ship")`.
    pub is_support_ship: bool,
    /// The hull the class needs (`need` / `need_equipment`, first entry).
    pub hull_need: Option<String>,
    pub max_organisation: f32,
    pub hit_profile_mult: f32,
    pub priority: f32,
}

/// The `if = { limit = { has_dlc = ... } }` context a variant definition sits
/// in. `Unknown` means the loader saw a limit it does not model ??such
/// variants stay unusable instead of being quietly activated.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct VariantCondition {
    /// The conjunction of the limit's `has_dlc` / `not = { has_dlc }` terms
    /// (`None` = the limit modelled to "no condition"). A limit the loader
    /// does not model sets `unknown` instead of guessing.
    pub dlc: Option<Vec<(String, bool)>>,
    pub unknown: bool,
}

impl VariantCondition {
    pub const ALWAYS: VariantCondition = VariantCondition { dlc: None, unknown: false };
    fn unknown() -> VariantCondition {
        VariantCondition { dlc: None, unknown: true }
    }
    fn of(terms: Vec<(String, bool)>) -> VariantCondition {
        VariantCondition { dlc: Some(terms), unknown: false }
    }

    /// Whether the variant may be used under `dlc`. Unknown conditions never
    /// pass; a Tristate::Unknown answer never passes either.
    pub fn eligible(&self, dlc: &dyn DlcEligibility) -> bool {
        if self.unknown {
            return false;
        }
        match &self.dlc {
            None => true,
            Some(terms) => terms.iter().all(|(name, negated)| match dlc.has_dlc(name) {
                Tristate::True => !*negated,
                Tristate::False => *negated,
                Tristate::Unknown => false,
            }),
        }
    }
}

/// One named design from a country's history file
/// (`create_equipment_variant`): what the OOB's `version_name` refers to.
#[derive(Debug, Clone, Default)]
pub struct NamedVariant {
    /// The country the design belongs to (design source, not necessarily the
    /// holder of every ship built to it).
    pub owner: String,
    /// The hull the design is written on (`type`).
    pub hull: String,
    pub name: String,
    /// Original parent version, resolved against this hull's executed history.
    pub parent_version: u32,
    /// Assigned only while replaying active history; default hull is version 0.
    pub version: u32,
    pub execution_index: u32,
    /// Original typed MIO reference, not the organization of the current holder.
    pub design_team: Option<String>,
    /// Original effect default is no: create only after the concrete hull unlock.
    pub allow_without_tech: bool,
    /// Slot ??module (or `empty`).
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    pub obsolete: bool,
    pub name_group: Option<String>,
    /// The DLC condition the definition sits behind.
    pub condition: VariantCondition,
}

/// Load-time diagnostics: things the catalog noticed but did not guess around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    /// Two files define the same hull; the first loaded (sorted by path) wins.
    DuplicateHull,
    /// Two modules share a name; the first wins.
    DuplicateModule,
    /// A country history defines the same named variant twice.
    DuplicateVariant,
    /// A `create_equipment_variant` names a hull the catalog does not know.
    VariantOnUnknownHull,
    /// A file could not be read or parsed into the expected shape.
    UnreadableFile,
    /// Lenient country-history parser warning outside a malformed naval
    /// variant. Preserved with source and line; never silently discarded.
    CountryHistoryParseWarning,
    /// An original naval variant legally omits its name. The executed fit is
    /// retained for parent versions; the original generated name is unknown.
    UnnamedNavalVariant,
}

#[derive(Debug, Clone)]
pub struct CatalogDiagnostic {
    pub kind: DiagnosticKind,
    pub subject: String,
    pub detail: String,
}

// ---------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------

/// Why a design could not be resolved. Every variant of this means "no ship",
/// never "another ship".
#[derive(Debug, Clone, PartialEq)]
pub enum DesignIssue {
    /// The hull name is not in the catalog.
    UnknownHull(String),
    /// The named variant does not exist for this owner on this hull. Falling
    /// back to the hull's default modules would change the ship, so it is refused.
    UnknownVariant {
        owner: String,
        hull: String,
        name: String,
    },
    /// The variant exists, but its DLC condition is not active (or unknown) in
    /// the caller's DLC state ??same refusal, different diagnosis.
    VariantGated {
        owner: String,
        hull: String,
        name: String,
    },
    /// A fitted module is not defined in `00_ship_modules.txt`.
    UnknownModule {
        slot: String,
        module: String,
    },
    /// The hull chain is longer than the cycle guard allows (bad data).
    BrokenInheritance(String),
    BrokenSlotReference {
        slot: String,
        reference: String,
    },
    UnknownSlot(String),
    RequiredSlot(String),
    WrongCategory {
        slot: String,
        module: String,
        category: String,
    },
    ModuleCount {
        category: String,
        actual: u32,
        comparison: pdx::Op,
        limit: u32,
    },
    IncompatibleModules {
        module: String,
        forbidden: String,
    },
    UnknownUpgrade(String),
    UpgradeNotAllowed(String),
    UpgradeLevel {
        upgrade: String,
        level: u32,
        maximum: u32,
    },
    InvalidStat(String),
}

impl std::fmt::Display for DesignIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DesignIssue::UnknownHull(h) => write!(f, "unknown hull `{h}`"),
            DesignIssue::UnknownVariant { owner, hull, name } => {
                write!(f, "unknown variant `{name}` on `{hull}` for `{owner}`")
            }
            DesignIssue::VariantGated { owner, hull, name } => {
                write!(f, "variant `{name}` on `{hull}` for `{owner}` is behind an inactive or unknown DLC condition")
            }
            DesignIssue::UnknownModule { slot, module } => {
                write!(f, "unknown module `{module}` in slot `{slot}`")
            }
            DesignIssue::BrokenInheritance(h) => write!(f, "broken inheritance chain at `{h}`"),
            DesignIssue::BrokenSlotReference { slot, reference } => {
                write!(f, "slot `{slot}` has an unresolved or cyclic reference `{reference}`")
            }
            DesignIssue::UnknownSlot(s) => write!(f, "unknown module slot `{s}`"),
            DesignIssue::RequiredSlot(s) => write!(f, "required slot `{s}` is empty"),
            DesignIssue::WrongCategory { slot, module, category } => {
                write!(f, "module `{module}` category `{category}` is not allowed in `{slot}`")
            }
            DesignIssue::ModuleCount { category, actual, comparison, limit } => {
                write!(f, "module category `{category}` count {actual} does not satisfy {comparison:?} {limit}")
            }
            DesignIssue::IncompatibleModules { module, forbidden } => write!(f, "module `{module}` forbids fitted category `{forbidden}`"),
            DesignIssue::UnknownUpgrade(u) => write!(f, "unknown naval upgrade `{u}`"),
            DesignIssue::UpgradeNotAllowed(u) => write!(f, "upgrade `{u}` is not allowed by this hull"),
            DesignIssue::UpgradeLevel { upgrade, level, maximum } => {
                write!(f, "upgrade `{upgrade}` level {level} exceeds maximum {maximum}")
            }
            DesignIssue::InvalidStat(key) => write!(f, "invalid final naval stat `{key}`"),
        }
    }
}

/// A fully resolved design: hull + modules + final stats.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedDesign {
    /// The hull definition used (the OOB equipment key).
    pub hull: String,
    /// The hull's effective `type` after chain inheritance.
    pub ship_kind: Option<String>,
    /// `(design source country, version name)` when resolved from a named variant.
    pub variant: Option<(String, String)>,
    pub name_group: Option<String>,
    /// The version name a legacy hull's OOB reference named that no definition
    /// in the data provides (vanilla's own dangling references, e.g. JAP's
    /// "Kuma Class" on `light_cruiser_1`); the ship is registered with the
    /// hull's base fit, as vanilla does, and callers report it.
    pub dangling_variant: Option<String>,
    /// Fitted modules: slot ??module (only slots with a real module).
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    pub stats: ShipStats,
}

// The catalog
// ---------------------------------------------------------------------------

/// All static ship data loaded from the game files.
#[derive(Debug, Clone, Default)]
pub struct ShipNameGroup {
    pub countries: BTreeSet<String>,
    pub ship_types: BTreeSet<String>,
    pub prefix: String,
    pub fallback: String,
    pub ordered: BTreeMap<u32, Vec<String>>,
    pub unique: Vec<String>,
    pub linked: BTreeSet<String>,
    pub can_use: Option<pdx::Script>,
    /// Conditional definitions of the same theme retain one numbering identity.
    pub alternatives: Vec<ShipNameGroup>,
}

#[derive(Debug, Clone, Default)]
pub struct ShipCatalog {
    pub hulls: BTreeMap<String, HullDef>,
    pub modules: BTreeMap<String, ModuleDef>,
    pub upgrades: BTreeMap<String, NavalUpgradeDef>,
    pub classes: BTreeMap<String, ShipClass>,
    /// Keyed `(owner tag, hull, version name)`. One key may hold several
    /// variants when vanilla defines the MTG and the legacy set under
    /// exclusive `has_dlc` conditions; [`ShipCatalog::resolve`] picks the
    /// active one.
    pub variants: BTreeMap<(String, String, String), Vec<NamedVariant>>,
    /// One country's source program. AST order, dates and branches determine
    /// parent versions; the alphabetical variant index never does.
    pub histories: BTreeMap<String, pdx::Script>,
    pub name_groups: BTreeMap<String, ShipNameGroup>,
    pub diagnostics: Vec<CatalogDiagnostic>,
}

mod loader;
mod oob;
mod resolve;
pub use oob::*;

#[cfg(test)]
#[path = "naval_carrier_detection_tests.rs"]
mod carrier_detection_tests;
#[cfg(test)]
mod tests;

/// player/history/native candidate cannot be masked by an old cache entry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NavalDesignRecipe {
    pub hull: String,
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    pub strict: bool,
    pub variant: Option<(String, String)>,
    pub name_group: Option<String>,
    pub dangling_variant: Option<String>,
}

#[path = "naval_stats_projection.rs"]
mod naval_stats_projection;

#[cfg(test)]
#[path = "naval_support_catalog_tests.rs"]
mod support_stat_tests;
