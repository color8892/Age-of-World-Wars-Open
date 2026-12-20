//! Loads `common/units/*.txt` sub-unit definitions.
//! These define the base stats for every battalion and brigade type.
use aoww_types::cast;

use crate::pdx;
use aoww_types::equipment_stats::Stats;

/// A cheap hasher for the short ASCII script names that key the sub-unit table. The standard
/// hasher resists hostile keys and made name lookups a visible share of a day; these maps are
/// only looked up by name (never walked in hash order for a result), so the hasher cannot change one.
#[derive(Default, Clone, Copy)]
pub struct NameHasher(u64);

const NAME_SEED: u64 = 0x517c_c1b7_2722_0a95;

impl NameHasher {
    #[inline]
    fn mix(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(NAME_SEED);
    }
}

impl std::hash::Hasher for NameHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let Some((word, tail)) = rest.split_first_chunk::<8>() {
            self.mix(u64::from_le_bytes(*word));
            rest = tail;
        }
        if !rest.is_empty() {
            let mut tail = [0u8; 8];
            for (dst, src) in tail.iter_mut().zip(rest) {
                *dst = *src;
            }
            self.mix(u64::from_le_bytes(tail) ^ (u64::from(aoww_types::cast::to_u8(rest.len())) << 56));
        }
    }
    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }
}

/// Table of sub-units by script name.
pub type NameMap<V> = HashMap<String, V, std::hash::BuildHasherDefault<NameHasher>>;
pub type SubUnitMap = NameMap<SubUnit>;

/// Technology unlock view needed to evaluate sub-unit template availability.
pub trait SubUnitUnlockSource {
    fn subunit_unlocked(&self, researched: &[bool], name: &str) -> bool;
    fn subunit_explicitly_enabled(&self, researched: &[bool], name: &str) -> bool;
}

impl<T: SubUnitUnlockSource + ?Sized> SubUnitUnlockSource for std::sync::Arc<T> {
    fn subunit_unlocked(&self, researched: &[bool], name: &str) -> bool {
        (**self).subunit_unlocked(researched, name)
    }

    fn subunit_explicitly_enabled(&self, researched: &[bool], name: &str) -> bool {
        (**self).subunit_explicitly_enabled(researched, name)
    }
}

use std::collections::HashMap;
use std::path::Path;
#[path = "air_wing_sizes.rs"]
mod air_wing_sizes;
pub use air_wing_sizes::{AirWingBase, AirWingUnitSpec, AirWingUnits, EquipmentSelectorMatcher};

/// What a support company does for its whole division, besides adding its own battalion stats.
/// The factors add up over the division's support companies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SupportStats {
    /// `casualty_trickleback`: the share of casualties that returns to the manpower pool.
    pub casualty_trickleback: f32,
    /// `experience_loss_factor`: changes the experience lost with casualties (-0.15 = 15% less).
    pub experience_loss: f32,
    /// `reliability_factor`: added to the reliability of the division's equipment.
    pub reliability: f32,
    /// `equipment_capture_factor`: the share of an enemy's lost equipment the division captures.
    pub equipment_capture: f32,
    /// `suppression_factor`: more suppression when the division garrisons.
    pub suppression: f32,
    /// `fuel_consumption_factor`: changes the division's fuel use.
    pub fuel: f32,
}

impl SupportStats {
    pub fn add(&mut self, o: &SupportStats) {
        self.casualty_trickleback += o.casualty_trickleback;
        self.experience_loss += o.experience_loss;
        self.reliability += o.reliability;
        self.equipment_capture += o.equipment_capture;
        self.suppression += o.suppression;
        self.fuel += o.fuel;
    }

    /// Reads the six keys from a unit or technology block; None when it has none.
    pub fn parse(b: &crate::pdx::Block) -> Option<SupportStats> {
        let get = |k: &str| b.get(k).and_then(|v| v.as_f64()).map(cast::f64_to_f32);
        let mut s = SupportStats::default();
        let mut found = false;
        for (key, slot) in [
            ("casualty_trickleback", &mut s.casualty_trickleback),
            ("experience_loss_factor", &mut s.experience_loss),
            ("reliability_factor", &mut s.reliability),
            ("equipment_capture_factor", &mut s.equipment_capture),
            ("suppression_factor", &mut s.suppression),
            ("fuel_consumption_factor", &mut s.fuel),
        ] {
            if let Some(v) = get(key) {
                *slot += v;
                found = true;
            }
        }
        found.then_some(s)
    }
}

/// The stats a support company's `battalion_mult` gives each battalion of a category: a share of
/// the battalion's own value, or with `add = yes` a flat amount. `suppression`, `capture` and
/// `reliability` are division stats the battalions carry (see `SupportStats`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BattalionStats {
    pub soft_attack: f32,
    pub air_attack: f32,
    pub hard_attack: f32,
    pub defense: f32,
    pub breakthrough: f32,
    pub ap_attack: f32,
    pub max_organisation: f32,
    pub max_strength: f32,
    pub supply_consumption: f32,
    pub reliability: f32,
    pub equipment_capture: f32,
    pub suppression: f32,
    pub default_morale: f32,
    pub entrenchment: f32,
    pub maximum_speed: f32,
    pub initiative: f32,
}

impl BattalionStats {
    pub fn scaled(&self, f: f32) -> BattalionStats {
        let mut out = BattalionStats::default();
        out.add(self);
        for v in [
            &mut out.soft_attack,
            &mut out.air_attack,
            &mut out.hard_attack,
            &mut out.defense,
            &mut out.breakthrough,
            &mut out.ap_attack,
            &mut out.max_organisation,
            &mut out.max_strength,
            &mut out.supply_consumption,
            &mut out.reliability,
            &mut out.equipment_capture,
            &mut out.suppression,
            &mut out.default_morale,
            &mut out.entrenchment,
            &mut out.maximum_speed,
            &mut out.initiative,
        ] {
            *v *= f;
        }
        out
    }

    pub fn add(&mut self, o: &BattalionStats) {
        self.soft_attack += o.soft_attack;
        self.air_attack += o.air_attack;
        self.hard_attack += o.hard_attack;
        self.defense += o.defense;
        self.breakthrough += o.breakthrough;
        self.ap_attack += o.ap_attack;
        self.max_organisation += o.max_organisation;
        self.max_strength += o.max_strength;
        self.supply_consumption += o.supply_consumption;
        self.reliability += o.reliability;
        self.equipment_capture += o.equipment_capture;
        self.suppression += o.suppression;
        self.default_morale += o.default_morale;
        self.entrenchment += o.entrenchment;
        self.maximum_speed += o.maximum_speed;
        self.initiative += o.initiative;
    }

    /// Reads the supported stats of a `battalion_mult` block.
    pub fn parse(b: &crate::pdx::Block) -> BattalionStats {
        let get = |k: &str| cast::f64_to_f32(b.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0));
        BattalionStats {
            soft_attack: get("soft_attack"),
            air_attack: get("air_attack"),
            hard_attack: get("hard_attack"),
            defense: get("defense") + get("defence"),
            breakthrough: get("breakthrough"),
            ap_attack: get("ap_attack"),
            max_organisation: get("max_organisation"),
            max_strength: get("max_strength"),
            supply_consumption: get("supply_consumption"),
            reliability: get("reliability"),
            equipment_capture: get("equipment_capture_factor"),
            suppression: get("suppression_factor"),
            default_morale: get("default_morale"),
            entrenchment: get("entrenchment"),
            maximum_speed: get("maximum_speed"),
            initiative: get("initiative"),
        }
    }
}

/// A `battalion_mult` block: what the company gives the battalions of one category.
#[derive(Clone, Debug, PartialEq)]
pub struct BattalionMult {
    pub category: String,
    /// `add = yes`: the stats are flat amounts, not shares.
    pub add: bool,
    pub stats: BattalionStats,
}

impl BattalionMult {
    /// Every `battalion_mult` block inside `b`.
    pub fn parse_all(b: &crate::pdx::Block) -> Vec<BattalionMult> {
        b.get_all("battalion_mult")
            .filter_map(|v| v.as_block())
            .filter_map(|m| {
                Some(BattalionMult {
                    category: m.get_str("category")?.to_owned(),
                    add: m.get_str("add") == Some("yes"),
                    stats: BattalionStats::parse(m),
                })
            })
            .collect()
    }
}

/// The key a technology's or doctrine's `battalion_mult` of `container` (a company) on `category`
/// is kept under in the modifier map, with the stats in `SubUnitModifier::battalion`.
pub fn battalion_mult_key(container: &str, category: &str, add: bool) -> String {
    let mut key = String::new();
    write_battalion_mult_key(&mut key, container, category, add);
    key
}

/// `battalion_mult_key` into a reused buffer, for lookups in hot loops.
fn write_battalion_mult_key(key: &mut String, container: &str, category: &str, add: bool) {
    key.clear();
    key.push_str(container);
    key.push('>');
    key.push_str(category);
    if add {
        key.push_str("#add");
    }
}

/// Adds the `battalion_mult` blocks in `block` (the body of `container`) to a modifier map.
pub fn collect_battalion_mults(container: &str, block: &crate::pdx::Block, out: &mut std::collections::BTreeMap<String, SubUnitModifier>) {
    for m in BattalionMult::parse_all(block) {
        let e = out.entry(battalion_mult_key(container, &m.category, m.add)).or_default();
        e.battalion.add(&m.stats);
    }
}

/// Modifiers targeting a specific sub-unit or sub-unit category.
/// Terrain arrays use the same stable order as sim::LAND_TERRAINS.
pub const MODIFIER_TERRAINS: [&str; 8] = ["plains", "forest", "hills", "mountain", "marsh", "jungle", "desert", "urban"];

/// Situation names have their own slots; they are never map terrain indices.
pub const SPECIAL_MODIFIER_TERRAINS: [&str; 3] = ["river", "fort", "amphibious"];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SubUnitModifier {
    /// Set only on the `company>category` entries of `collect_battalion_mults`.
    pub battalion: BattalionStats,
    pub soft_attack: f32,
    pub air_attack: f32,
    pub hard_attack: f32,
    pub defense: f32,
    pub breakthrough: f32,
    pub max_organisation: f32,
    pub default_morale: f32,
    pub maximum_speed: f32,
    pub combat_width: f32,
    pub supply_consumption: f32,
    /// Additional share of the whole division's supply use, separate from this unit's own use.
    pub supply_factor: f32,
    /// Division-level support stats (`casualty_trickleback`, `experience_loss_factor`,
    /// `reliability_factor`, `equipment_capture_factor`, `suppression_factor`,
    /// `fuel_consumption_factor`); see `SupportStats`.
    pub support: SupportStats,
    pub ap_attack: f32,
    pub armor: f32,
    pub recon: f32,
    pub entrenchment: f32,
    pub initiative: f32,
    pub terrain_attack: [f32; 8],
    pub terrain_defense: [f32; 8],
    pub terrain_movement: [f32; 8],
    pub special_terrain_attack: [f32; 3],
    pub special_terrain_defense: [f32; 3],
    pub special_terrain_movement: [f32; 3],
}

impl SubUnitModifier {
    pub fn add(&mut self, other: &SubUnitModifier) {
        self.soft_attack += other.soft_attack;
        self.air_attack += other.air_attack;
        self.hard_attack += other.hard_attack;
        self.defense += other.defense;
        self.breakthrough += other.breakthrough;
        self.max_organisation += other.max_organisation;
        self.default_morale += other.default_morale;
        self.maximum_speed += other.maximum_speed;
        self.combat_width += other.combat_width;
        self.supply_consumption += other.supply_consumption;
        self.supply_factor += other.supply_factor;
        self.support.add(&other.support);
        self.battalion.add(&other.battalion);
        self.ap_attack += other.ap_attack;
        self.armor += other.armor;
        self.recon += other.recon;
        self.entrenchment += other.entrenchment;
        self.initiative += other.initiative;
        // Each terrain slot is summed independently, so per-array loops keep the same results.
        for (mine, theirs) in [
            (&mut self.terrain_attack, &other.terrain_attack),
            (&mut self.terrain_defense, &other.terrain_defense),
            (&mut self.terrain_movement, &other.terrain_movement),
        ] {
            for (a, b) in mine.iter_mut().zip(theirs) {
                *a += b;
            }
        }
        for (mine, theirs) in [
            (&mut self.special_terrain_attack, &other.special_terrain_attack),
            (&mut self.special_terrain_defense, &other.special_terrain_defense),
            (&mut self.special_terrain_movement, &other.special_terrain_movement),
        ] {
            for (a, b) in mine.iter_mut().zip(theirs) {
                *a += b;
            }
        }
    }
}

/// Base stats for one sub-unit type (infantry, artillery_brigade, etc.).
#[derive(Debug, Clone)]
pub struct SubUnit {
    /// Native declarations; absence is distinct from explicit `no`.
    pub active: Option<bool>,
    pub regimental: Option<bool>,
    pub affects_speed: Option<bool>,
    pub transport: Option<String>,
    pub allow_in_army_hq: Option<bool>,
    pub allow_in_non_army_hq: Option<bool>,
    pub required_dlc: Vec<String>,
    pub essential: Vec<String>,
    /// Raw leader effects require a deployed HQ runtime.
    pub deployed_leader_modifiers: std::collections::BTreeMap<String, f64>,
    /// Native `enable_ability` entries carried by this unit type. HQ support
    /// components unlock their abilities only while selected on a ready HQ.
    /// Keep source order and duplicates: the loader must not collapse repeated
    /// native entries before the runtime consumes them.
    pub enable_abilities: Vec<String>,
    /// Raw native inputs whose land-AA / acclimatization runtimes are not yet connected.
    pub air_attack: Option<f32>,
    pub reliability: Option<f32>,
    pub acclimatization_cold_climate_gain_factor: Option<f32>,
    pub acclimatization_hot_climate_gain_factor: Option<f32>,
    pub recon: f32,
    pub name: String,
    /// Group of the sub-unit (infantry, combat_support, support, armor, etc.).
    pub group: String,
    /// Categories this sub-unit belongs to (category_all_infantry, category_artillery, etc.).
    pub categories: Vec<String>,
    /// Combat width this sub-unit contributes (e.g. 2 for infantry, 3 for arty).
    pub combat_width: f32,
    /// Maximum HP strength (1–100 scale, ~25 for infantry).
    pub max_strength: f32,
    /// Maximum organisation (0–100, ~60 for infantry).
    pub max_organisation: f32,
    /// Default morale (0–1).
    pub default_morale: f32,
    pub entrenchment: f32,
    pub maximum_speed: f32,
    pub initiative: f32,
    pub manpower: i32,
    pub training_time: i32,
    pub supply_consumption: f32,
    /// `supply_consumption_factor`: a share of the whole division's supply use this unit adds
    /// (the logistics company's -0.1).
    pub supply_factor: f32,
    /// The division-level stats of a support company (zero for the rest).
    pub own_equipment_fuel_consumption_mult: f32,
    pub support: SupportStats,
    /// What the company gives the battalions of other categories in its division.
    pub battalion_mult: Vec<BattalionMult>,
    pub weight: f32,
    /// Points contributed by the battalion to an occupation garrison.
    pub suppression: f32,
    /// Equipment needs: equipment_type → quantity per sub-unit. Ordered, because
    /// the combat stats sum floats over these keys and the order must not vary
    /// from run to run.
    pub need: std::collections::BTreeMap<String, i32>,
    /// Terrain attack modifiers (e.g. forest → -0.2).
    pub terrain_attack: NameMap<f32>,
    /// Terrain movement modifiers.
    pub terrain_movement: NameMap<f32>,
    /// Terrain defence modifiers (e.g. mountaineers in mountains +0.1).
    pub terrain_defence: NameMap<f32>,
    /// `special_forces = yes`: counts against the special forces limit.
    pub special_forces: bool,
    /// `can_be_parachuted = yes` (paratroopers).
    pub can_be_parachuted: bool,
    /// `marines = yes` (marines, marine commandos).
    pub marines: bool,
    /// `can_exfiltrate_from_coast = yes` (marine commandos).
    pub can_exfiltrate_from_coast: bool,
    /// Sub-unit type tags (infantry, armor, motorized, …).
    pub unit_types: Vec<String>,
    /// True if this is a support company (goes in support slot, not main line).
    pub is_support: bool,
    /// Repeated `same_support_type` keys prohibit overlapping support roles.
    pub same_support_types: Vec<String>,
    /// Multipliers on the equipment's stats (-0.5 = half), e.g. support
    /// companies fight with part of their guns.
    pub stat_mult: Stats,
}

impl SubUnit {
    /// HQ-only types retain their native HQ restriction; declared technology
    /// enables and explicit DLC requirements gate additions. Existing component
    /// retention is handled by DivisionTemplate::newly_unavailable_subunit.
    pub fn hq_template_available(
        &self,
        tech: &dyn SubUnitUnlockSource,
        researched: &[bool],
        dlcs: &std::collections::HashSet<String>,
    ) -> bool {
        self.allow_in_army_hq == Some(true)
            && self.required_dlc.iter().all(|name| dlcs.contains(name))
            && tech.subunit_unlocked(researched, &self.name)
            && (self.allow_in_non_army_hq == Some(false) || self.ordinary_template_available(tech, researched, dlcs))
    }
    /// Ordinary template eligibility from the declared HQ restriction and real research.
    /// An explicitly inactive type without a researched enable is not made selectable merely
    /// because the technology catalog has no prerequisite for its name.
    pub fn ordinary_template_available(
        &self,
        tech: &dyn SubUnitUnlockSource,
        researched: &[bool],
        dlcs: &std::collections::HashSet<String>,
    ) -> bool {
        if self.required_dlc.iter().any(|name| !dlcs.contains(name)) {
            return false;
        }
        if self.allow_in_non_army_hq == Some(false) {
            return false;
        }
        let enabled = tech.subunit_explicitly_enabled(researched, &self.name);
        if self.active == Some(false) { enabled } else { tech.subunit_unlocked(researched, &self.name) }
    }
    /// Combines all modifiers matching this sub-unit by name, group, or categories.
    pub fn match_modifiers(&self, mods: &HashMap<String, SubUnitModifier>) -> SubUnitModifier {
        let mut total = SubUnitModifier::default();
        let mut seen = Vec::new();
        // Native infantry has identical name and group; repeated category
        // aliases also identify one source, not additional copies of it.
        for key in std::iter::once(self.name.as_str())
            .chain(std::iter::once(self.group.as_str()))
            .chain(self.categories.iter().map(String::as_str))
        {
            if key.is_empty() || seen.contains(&key) {
                continue;
            }
            seen.push(key);
            if let Some(m) = mods.get(key) {
                total.add(m);
            }
        }
        total
    }
}

impl Default for SubUnit {
    fn default() -> Self {
        SubUnit {
            active: None,
            regimental: None,
            affects_speed: None,
            transport: None,
            allow_in_army_hq: None,
            allow_in_non_army_hq: None,
            required_dlc: Vec::new(),
            essential: Vec::new(),
            deployed_leader_modifiers: Default::default(),
            enable_abilities: Vec::new(),
            air_attack: None,
            reliability: None,
            acclimatization_cold_climate_gain_factor: None,
            acclimatization_hot_climate_gain_factor: None,
            recon: 0.0,
            name: String::new(),
            group: String::new(),
            categories: Vec::new(),
            same_support_types: Vec::new(),
            combat_width: 2.0,
            max_strength: 25.0,
            max_organisation: 60.0,
            default_morale: 0.3,
            entrenchment: 0.0,
            maximum_speed: 0.0,
            initiative: 0.0,
            manpower: 1000,
            training_time: 90,
            supply_consumption: 0.06,
            supply_factor: 0.0,
            own_equipment_fuel_consumption_mult: 1.0,
            support: SupportStats::default(),
            battalion_mult: Vec::new(),
            suppression: 1.5,
            weight: 0.5,
            need: Default::default(),
            terrain_attack: NameMap::default(),
            terrain_movement: NameMap::default(),
            terrain_defence: NameMap::default(),
            special_forces: false,
            can_be_parachuted: false,
            marines: false,
            can_exfiltrate_from_coast: false,
            unit_types: vec!["infantry".to_string()],
            is_support: false,
            stat_mult: Default::default(),
        }
    }
}

/// All sub-unit definitions, keyed by their script name.
#[derive(Debug, Clone)]
pub struct UnitData {
    pub sub_units: SubUnitMap,
    pub air_wings: AirWingUnits,
    /// `ARMOR_VS_AVERAGE` and `PEN_VS_AVERAGE`: how much the best battalion's
    /// armour (piercing) counts against the division's average.
    pub armor_vs_average: f32,
    pub pen_vs_average: f32,
}

impl Default for UnitData {
    fn default() -> Self {
        UnitData { sub_units: SubUnitMap::default(), air_wings: AirWingUnits::default(), armor_vs_average: 0.4, pen_vs_average: 0.4 }
    }
}

impl UnitData {
    /// What the division's companies (`companies`, with their counts) give battalion `target` through
    /// `battalion_mult`, from their own definitions and from technologies and doctrines
    /// (`mods`): the shares of its own stats and the flat amounts (`add = yes`).
    pub fn battalion_bonus(
        &self,
        target: &SubUnit,
        companies: &[(&SubUnit, u32)],
        mods: &HashMap<String, SubUnitModifier>,
    ) -> (BattalionStats, BattalionStats) {
        let (mut share, mut flat) = (BattalionStats::default(), BattalionStats::default());
        let mut key = String::new();
        for &(company, n) in companies {
            let n = n as f32;
            for m in company.battalion_mult.iter().filter(|m| target.categories.contains(&m.category)) {
                if m.add { flat.add(&m.stats.scaled(n)) } else { share.add(&m.stats.scaled(n)) }
            }
            if mods.is_empty() {
                continue;
            }
            for category in &target.categories {
                for add in [false, true] {
                    write_battalion_mult_key(&mut key, &company.name, category, add);
                    if let Some(m) = mods.get(key.as_str()) {
                        if add { flat.add(&m.battalion.scaled(n)) } else { share.add(&m.battalion.scaled(n)) }
                    }
                }
            }
        }
        (share, flat)
    }

    pub fn get(&self, name: &str) -> Option<&SubUnit> {
        self.sub_units.get(name)
    }
}

pub fn load(dir: &Path) -> UnitData {
    let mut data = UnitData::default();

    // Only scan root .txt files — sub-folders (equipment/, names/) are different formats.
    let Ok(rd) = std::fs::read_dir(dir) else { return data };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            continue;
        }
        if p.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (block, _) = pdx::parse(&src);

        let Some(sub_units_block) = block.get_block("sub_units") else { continue };

        for item in &sub_units_block.items {
            let Some(name) = item.key else { continue };
            let Some(b) = item.value.as_block() else { continue };

            data.air_wings.record(name, b);

            // A unit that names no `supply_consumption` uses none (the logistics company), and one that names
            // no `suppression` adds none to a garrison (artillery, engineers, support companies).
            let mut su = SubUnit { name: name.to_string(), supply_consumption: 0.0, suppression: 0.0, ..Default::default() };
            let declared_bool = |key| match b.get_str(key) {
                Some("yes") => Some(true),
                Some("no") => Some(false),
                _ => None,
            };
            su.active = declared_bool("active");
            su.regimental = declared_bool("regimental");
            su.affects_speed = declared_bool("affects_speed");
            su.transport = b.get_str("transport").map(str::to_owned);
            su.allow_in_army_hq = declared_bool("allow_in_army_hq");
            su.allow_in_non_army_hq = declared_bool("allow_in_non_army_hq");
            let strings = |key| {
                b.get_block(key)
                    .map(|list| list.items.iter().filter_map(|item| item.value.as_str()).map(str::to_owned).collect())
                    .unwrap_or_default()
            };
            su.required_dlc = strings("required_dlc");
            su.essential = strings("essential");
            if let Some(effects) = b.get_block("deployed_leader_modifiers") {
                su.deployed_leader_modifiers =
                    effects.items.iter().filter_map(|item| Some((item.key?.to_owned(), item.value.as_f64()?))).collect();
            }
            su.enable_abilities = b
                .get_all("enable_ability")
                .flat_map(|value| {
                    let mut names = Vec::new();
                    if let Some(name) = value.as_str() {
                        names.push(name.to_owned());
                    }
                    if let Some(block) = value.as_block() {
                        names.extend(block.items.iter().filter_map(|item| item.value.as_str().or(item.key).map(str::to_owned)));
                    }
                    names
                })
                .collect();
            su.air_attack = b.get_f64("air_attack").map(cast::f64_to_f32);
            su.reliability = b.get_f64("reliability").map(cast::f64_to_f32);
            su.acclimatization_cold_climate_gain_factor = b.get_f64("acclimatization_cold_climate_gain_factor").map(cast::f64_to_f32);
            su.acclimatization_hot_climate_gain_factor = b.get_f64("acclimatization_hot_climate_gain_factor").map(cast::f64_to_f32);

            if let Some(v) = b.get("combat_width")
                && let Some(f) = v.as_f64()
            {
                su.combat_width = cast::f64_to_f32(f);
            }
            if let Some(v) = b.get("max_strength")
                && let Some(f) = v.as_f64()
            {
                su.max_strength = cast::f64_to_f32(f);
            }
            if let Some(v) = b.get("max_organisation")
                && let Some(f) = v.as_f64()
            {
                su.max_organisation = cast::f64_to_f32(f);
            }
            if let Some(v) = b.get("default_morale")
                && let Some(f) = v.as_f64()
            {
                su.default_morale = cast::f64_to_f32(f);
            }
            su.entrenchment = cast::f64_to_f32(b.get_f64("entrenchment").unwrap_or(0.0));
            su.maximum_speed = cast::f64_to_f32(b.get_f64("maximum_speed").unwrap_or(0.0));
            su.recon = cast::f64_to_f32(b.get_f64("recon").unwrap_or(0.0));
            su.initiative = cast::f64_to_f32(b.get_f64("initiative").unwrap_or(0.0));
            if let Some(v) = b.get("manpower")
                && let Some(i) = v.as_i64()
            {
                su.manpower = cast::wrap_i64_to_i32(i);
            }
            if let Some(v) = b.get("training_time")
                && let Some(i) = v.as_i64()
            {
                su.training_time = cast::wrap_i64_to_i32(i);
            }
            if let Some(v) = b.get("supply_consumption")
                && let Some(f) = v.as_f64()
            {
                su.supply_consumption = cast::f64_to_f32(f);
            }
            if let Some(v) = b.get("supply_consumption_factor")
                && let Some(f) = v.as_f64()
            {
                su.supply_factor = cast::f64_to_f32(f);
            }
            su.support = SupportStats::parse(b).unwrap_or_default();
            su.own_equipment_fuel_consumption_mult = cast::f64_to_f32(b.get_f64("own_equipment_fuel_consumption_mult").unwrap_or(1.0));
            assert!(
                su.own_equipment_fuel_consumption_mult.is_finite() && su.own_equipment_fuel_consumption_mult >= 0.0,
                "invalid sub-unit fuel multiplier"
            );
            su.battalion_mult = BattalionMult::parse_all(b);
            su.same_support_types = b.get_all("same_support_type").filter_map(|v| v.as_str()).map(str::to_owned).collect();
            if let Some(v) = b.get("weight")
                && let Some(f) = v.as_f64()
            {
                su.weight = cast::f64_to_f32(f);
            }
            if let Some(v) = b.get("suppression")
                && let Some(f) = v.as_f64()
            {
                su.suppression = cast::f64_to_f32(f);
            }

            // group = combat_support → support company
            if let Some(v) = b.get("group")
                && let Some(s) = v.as_str()
            {
                su.group = s.to_string();
                if s == "support" {
                    su.is_support = true;
                }
            }

            // categories = { category_front_line category_all_infantry ... }
            if let Some(cat_block) = b.get_block("categories") {
                for c in &cat_block.items {
                    if let Some(s) = c.value.as_str() {
                        su.categories.push(s.to_string());
                    } else if let Some(k) = c.key {
                        su.categories.push(k.to_string());
                    }
                }
            }

            su.special_forces = b.get_str("special_forces") == Some("yes");
            su.can_be_parachuted = b.get_str("can_be_parachuted") == Some("yes");
            su.marines = b.get_str("marines") == Some("yes");
            su.can_exfiltrate_from_coast = b.get_str("can_exfiltrate_from_coast") == Some("yes");
            let mult = |k: &str| cast::f64_to_f32(b.get_f64(k).unwrap_or(0.0));
            su.stat_mult = Stats {
                soft_attack: mult("soft_attack"),
                hard_attack: mult("hard_attack"),
                defense: mult("defense"),
                breakthrough: mult("breakthrough"),
                ap_attack: mult("ap_attack"),
                armor: mult("armor_value"),
                ..Default::default()
            };

            // type = { infantry armor ... }
            if let Some(type_block) = b.get_block("type") {
                su.unit_types.clear();
                for t in &type_block.items {
                    if t.key.is_none()
                        && let Some(s) = t.value.as_str()
                    {
                        su.unit_types.push(s.to_string());
                    }
                }
            }

            // need = { infantry_equipment = 100 }
            if let Some(need_block) = b.get_block("need") {
                for n in &need_block.items {
                    if let (Some(k), Some(v)) = (n.key, n.value.as_i64()) {
                        su.need.insert(k.to_string(), cast::wrap_i64_to_i32(v));
                    }
                }
            }

            // Terrain modifier sub-blocks: forest = { attack = -0.2 movement = -0.2 }
            const TERRAINS: &[&str] =
                &["plains", "forest", "hills", "mountain", "marsh", "jungle", "desert", "urban", "river", "amphibious", "fort"];
            for &terrain in TERRAINS {
                if let Some(tb) = b.get_block(terrain) {
                    if let Some(v) = tb.get("attack")
                        && let Some(f) = v.as_f64()
                    {
                        su.terrain_attack.insert(terrain.to_string(), cast::f64_to_f32(f));
                    }
                    if let Some(f) = tb.get("defence").or_else(|| tb.get("defense")).and_then(|v| v.as_f64()) {
                        su.terrain_defence.insert(terrain.to_string(), cast::f64_to_f32(f));
                    }
                    if let Some(v) = tb.get("movement")
                        && let Some(f) = v.as_f64()
                    {
                        su.terrain_movement.insert(terrain.to_string(), cast::f64_to_f32(f));
                    }
                }
            }

            data.sub_units.insert(name.to_string(), su);
        }
    }

    data
}

/// Parses a SubUnitModifier from a block if it contains combat or unit stat keys.
pub fn parse_sub_unit_modifier(b: &crate::pdx::Block) -> Option<SubUnitModifier> {
    let mut m = SubUnitModifier::default();
    let mut found = false;
    let get_num = |k: &str| -> Option<f32> { b.get(k).and_then(|v| v.as_f64()).map(cast::f64_to_f32) };
    if let Some(v) = get_num("soft_attack") {
        m.soft_attack += v;
        found = true;
    }
    if let Some(v) = get_num("air_attack") {
        m.air_attack += v;
        found = true;
    }
    if let Some(v) = get_num("hard_attack") {
        m.hard_attack += v;
        found = true;
    }
    if let Some(v) = get_num("defense").or_else(|| get_num("defence")) {
        m.defense += v;
        found = true;
    }
    if let Some(v) = get_num("breakthrough") {
        m.breakthrough += v;
        found = true;
    }
    if let Some(v) = get_num("max_organisation") {
        m.max_organisation += v;
        found = true;
    }
    if let Some(v) = get_num("default_morale") {
        m.default_morale += v;
        found = true;
    }
    if let Some(v) = get_num("maximum_speed") {
        m.maximum_speed += v;
        found = true;
    }
    if let Some(v) = get_num("combat_width") {
        m.combat_width += v;
        found = true;
    }
    if let Some(v) = get_num("supply_consumption") {
        m.supply_consumption += v;
        found = true;
    }
    if let Some(v) = get_num("supply_consumption_factor") {
        m.supply_factor += v;
        found = true;
    }
    if let Some(support) = SupportStats::parse(b) {
        m.support = support;
        found = true;
    }
    if let Some(v) = get_num("ap_attack") {
        m.ap_attack += v;
        found = true;
    }
    if let Some(v) = get_num("armor") {
        m.armor += v;
        found = true;
    }
    if let Some(v) = get_num("recon") {
        m.recon += v;
        found = true;
    }
    if let Some(v) = get_num("entrenchment") {
        m.entrenchment += v;
        found = true;
    }
    if let Some(v) = get_num("initiative") {
        m.initiative += v;
        found = true;
    }
    // Native infantry.txt training and militia technologies nest terrain
    // bonuses under a recipient sub-unit/category rather than country scope.
    let slots = m.terrain_attack.iter_mut().zip(m.terrain_movement.iter_mut()).zip(m.terrain_defense.iter_mut());
    for (((attack, movement), defense), terrain) in slots.zip(MODIFIER_TERRAINS.iter()) {
        for block in b.get_all(terrain).filter_map(|v| v.as_block()) {
            for (field, target) in [("attack", &mut *attack), ("movement", &mut *movement)] {
                if let Some(value) = block.get_f64(field) {
                    *target += cast::f64_to_f32(value);
                    found = true;
                }
            }
            if let Some(value) = block.get_f64("defense").or_else(|| block.get_f64("defence")) {
                *defense += cast::f64_to_f32(value);
                found = true;
            }
        }
    }
    let slots = m.special_terrain_attack.iter_mut().zip(m.special_terrain_movement.iter_mut()).zip(m.special_terrain_defense.iter_mut());
    for (((attack, movement), defense), terrain) in slots.zip(SPECIAL_MODIFIER_TERRAINS.iter()) {
        for block in b.get_all(terrain).filter_map(|v| v.as_block()) {
            for (field, target) in [("attack", &mut *attack), ("movement", &mut *movement)] {
                if let Some(value) = block.get_f64(field) {
                    *target += cast::f64_to_f32(value);
                    found = true;
                }
            }
            if let Some(value) = block.get_f64("defense").or_else(|| block.get_f64("defence")) {
                *defense += cast::f64_to_f32(value);
                found = true;
            }
        }
    }
    if found { Some(m) } else { None }
}

#[cfg(test)]
#[path = "units_data_unit_tests.rs"]
mod tests;
