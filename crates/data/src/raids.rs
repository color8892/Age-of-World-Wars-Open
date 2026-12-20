//! Raid categories and types from `common/raids`, including targeting, unit requirements,
//! probability formulas and scripted outcomes. The runtime owns reservations and results.
use crate::pdx::{self, Block, Script, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntelSource {
    #[default]
    Air,
    Naval,
    Army,
    Civilian,
}

#[derive(Clone, Debug, Default)]
pub struct RaidCategory {
    pub id: String,
    pub intel_source: IntelSource,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub free_targeting: bool,
    pub faction_influence: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: f64,
    pub max: Option<f64>,
}
impl Bounds {
    pub fn contains(self, n: f64) -> bool {
        n >= self.min && self.max.is_none_or(|max| n <= max)
    }
}
impl Default for Bounds {
    fn default() -> Self {
        Self { min: 0.0, max: None }
    }
}

#[derive(Clone, Debug)]
pub enum RaidTarget {
    /// An empty list means every land province.
    Province(Vec<u32>),
    Building {
        types: Vec<String>,
        tags: Vec<String>,
        levels: Bounds,
        coastal: Option<bool>,
    },
    State(Script),
    CapturedLeader,
}

#[derive(Clone, Debug, Default)]
pub struct UnitRequirement {
    pub battalions: Vec<(String, Bounds)>,
    pub equipment_types: Vec<String>,
    pub modules: Vec<String>,
    pub amount: Bounds,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormulaScope {
    #[default]
    Country,
    State,
    Character,
    Unit,
}

#[derive(Clone, Debug)]
pub struct ChanceModifier {
    pub property: String,
    pub weight: f64,
    pub reference: f64,
    pub start_weight: f64,
    pub start_reference: f64,
    pub formula: Option<Script>,
    pub scope: FormulaScope,
    pub actor_can_affect: bool,
    pub target_can_affect: bool,
}
impl ChanceModifier {
    pub fn contribution(&self, value: f64) -> f64 {
        let span = self.reference - self.start_reference;
        let ratio = if span == 0.0 {
            if value >= self.reference { 1.0 } else { 0.0 }
        } else {
            ((value - self.start_reference) / span).clamp(0.0, 1.0)
        };
        self.start_weight + (self.weight - self.start_weight) * ratio
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChanceFormula {
    pub base: f64,
    pub modifiers: Vec<ChanceModifier>,
}

#[derive(Clone, Debug)]
pub struct RaidOutcome {
    pub actor_effects: Option<Script>,
    pub victim_effects: Option<Script>,
    pub division_effects: Option<Script>,
    pub destroy_additional_equipment: f64,
}
impl Default for RaidOutcome {
    fn default() -> Self {
        Self { actor_effects: None, victim_effects: None, division_effects: None, destroy_additional_equipment: 1.0 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RaidType {
    pub id: String,
    pub category: u16,
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    pub show_target: Option<Script>,
    pub available: Option<Script>,
    pub launchable: Option<Script>,
    pub launchable_from: Option<Script>,
    pub days_to_prepare: u32,
    pub command_power: f64,
    pub fire_only_once: bool,
    /// None uses NRAID.RAID_DEFAULT_TARGET_COOLDOWN_DAYS.
    pub cooldown_days: Option<u32>,
    pub speed_multiplier: f64,
    pub max_distance: Option<f64>,
    pub range_factor: f64,
    pub unlimited_ai_range: bool,
    pub ai_will_do: Option<Script>,
    pub ai_min_success_chance: Option<f64>,
    pub targets: Vec<RaidTarget>,
    pub starting_types: Vec<String>,
    pub starting_buildings: Vec<String>,
    pub allow_faction_buildings: bool,
    /// Repeated blocks are alternatives; everything within one block is required.
    pub unit_requirements: Vec<UnitRequirement>,
    pub essential_equipment: BTreeMap<String, u32>,
    pub additional_equipment: BTreeMap<String, u32>,
    pub thermonuclear: bool,
    /// Success, conditional critical success, and unconditional disaster.
    pub chances: [ChanceFormula; 3],
    /// Failure, limited success, success, critical success.
    pub outcomes: [RaidOutcome; 4],
    pub map_icon: String,
    pub target_icon: String,
    pub target_loc_key: String,
    pub arrow: String,
}
impl RaidType {
    pub fn equipment_needed(&self) -> BTreeMap<String, u32> {
        let mut result = self.essential_equipment.clone();
        for (id, &amount) in &self.additional_equipment {
            result.entry(id.clone()).and_modify(|n| *n = (*n).max(amount)).or_insert(amount);
        }
        result
    }
}

#[derive(Clone, Debug, Default)]
pub struct RaidData {
    pub categories: Vec<RaidCategory>,
    pub category_index: HashMap<String, u16>,
    pub types: Vec<RaidType>,
    pub type_index: HashMap<String, u16>,
}

fn script(b: &Block, key: &str) -> Option<Script> {
    b.get_block(key).map(|b| Script::from_block(b, &Default::default()))
}
fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Scalar(s) | Value::Quoted(s)) => vec![s.to_string()],
        Some(Value::Block(b) | Value::Tagged(_, b)) => b.values().filter_map(Value::as_str).map(str::to_owned).collect(),
        None => Vec::new(),
    }
}
fn number(b: &Block, key: &str, default: f64) -> Result<f64, String> {
    let Some(v) = b.get(key) else { return Ok(default) };
    let n = v.as_f64().ok_or_else(|| format!("{key} must be numeric"))?;
    if !n.is_finite() {
        return Err(format!("{key} must be finite"));
    }
    Ok(n)
}
fn integer(b: &Block, key: &str, default: u32) -> Result<u32, String> {
    let n = number(b, key, default as f64)?;
    if n < 0.0 || n > u32::MAX as f64 || n.fract() != 0.0 {
        return Err(format!("{key} must be a nonnegative integer"));
    }
    Ok(aoww_types::cast::f64_to_u32(n))
}
fn bounds(b: Option<&Block>) -> Result<Bounds, String> {
    let Some(b) = b else { return Ok(Bounds::default()) };
    let min = number(b, "min", 0.0)?;
    let max = b.get("max").map(|_| number(b, "max", 0.0)).transpose()?;
    if min < 0.0 || max.is_some_and(|max| max < min) {
        return Err("invalid minimum/maximum range".into());
    }
    Ok(Bounds { min, max })
}
fn equipment(b: &Block, key: &str) -> Result<BTreeMap<String, u32>, String> {
    let mut result = BTreeMap::new();
    if let Some(b) = b.get_block(key) {
        for item in &b.items {
            let id = item.key.ok_or_else(|| format!("unnamed {key} entry"))?;
            result.insert(id.to_string(), integer(b, id, 0)?);
        }
    }
    Ok(result)
}
fn chance(b: Option<&Block>) -> Result<ChanceFormula, String> {
    let Some(b) = b else { return Ok(ChanceFormula::default()) };
    let mut result = ChanceFormula { base: number(b, "base", 0.0)?, modifiers: Vec::new() };
    for item in &b.items {
        let Some(property) = item.key else { continue };
        if property == "base" {
            continue;
        }
        let m = item.value.as_block().ok_or_else(|| format!("chance modifier {property} must be a block"))?;
        let scope = match m.get_str("scope").unwrap_or("country") {
            "country" => FormulaScope::Country,
            "state" => FormulaScope::State,
            "character" => FormulaScope::Character,
            "unit" => FormulaScope::Unit,
            s => return Err(format!("unknown chance formula scope {s}")),
        };
        result.modifiers.push(ChanceModifier {
            property: property.to_string(),
            weight: number(m, "weight", 0.0)?,
            reference: number(m, "reference", 1.0)?,
            start_weight: number(m, "start_weight", 0.0)?,
            start_reference: number(m, "start_reference", 0.0)?,
            formula: script(m, "formula"),
            scope,
            actor_can_affect: m.get_str("can_actor_affect") == Some("yes"),
            target_can_affect: m.get_str("can_target_affect") == Some("yes"),
        });
    }
    Ok(result)
}
fn parse_type(id: &str, b: &Block, data: &RaidData) -> Result<RaidType, String> {
    let category_token = b.get_str("category").ok_or("missing category")?;
    let category = *data.category_index.get(category_token).ok_or_else(|| format!("unknown category {category_token}"))?;
    let mut targets = Vec::new();
    for t in b.get_all("target_type").chain(b.get_all("target_types")) {
        let t = t.as_block().ok_or("target_type must be a block")?;
        for item in &t.items {
            match item.key {
                Some("province") => {
                    let ids = strings(Some(&item.value));
                    let ids = if ids == ["any"] {
                        Vec::new()
                    } else {
                        ids.iter().map(|s| s.parse::<u32>().map_err(|_| format!("invalid province {s}"))).collect::<Result<Vec<_>, _>>()?
                    };
                    targets.push(RaidTarget::Province(ids));
                }
                Some("building") => {
                    let b = item.value.as_block().ok_or("building target must be a block")?;
                    targets.push(RaidTarget::Building {
                        types: strings(b.get("type")),
                        tags: strings(b.get("tags")),
                        levels: bounds(b.get_block("level"))?,
                        coastal: b.get_str("is_coastal").map(|s| s == "yes"),
                    });
                }
                Some("state") => targets.push(RaidTarget::State(Script::from_block(
                    item.value.as_block().ok_or("state target must be a block")?,
                    &Default::default(),
                ))),
                Some("captured_army_leader") if item.value.as_str() == Some("yes") => targets.push(RaidTarget::CapturedLeader),
                key => return Err(format!("unknown target type {key:?}")),
            }
        }
    }
    let mut requirements = Vec::new();
    for r in b.get_all("unit_requirements") {
        let r = r.as_block().ok_or("unit_requirements must be a block")?;
        let mut requirement = UnitRequirement::default();
        if let Some(types) = r.get_block("battalion_types") {
            for item in &types.items {
                requirement.battalions.push((item.key.ok_or("unnamed battalion requirement")?.to_string(), bounds(item.value.as_block())?));
            }
        }
        if let Some(e) = r.get_block("equipment") {
            requirement.equipment_types = strings(e.get("type"));
            requirement.modules = strings(e.get("modules"));
            requirement.amount = bounds(e.get_block("amount"))?;
        }
        requirements.push(requirement);
    }
    let starting = b.get_block("starting_point");
    let factors = b.get_block("success_factors");
    let levels = b.get_block("success_levels");
    let mut outcomes: [RaidOutcome; 4] = std::array::from_fn(|_| RaidOutcome::default());
    for (i, key) in ["failure", "limited_success", "success", "critical_success"].iter().enumerate() {
        if let Some(o) = levels.and_then(|b| b.get_block(key)) {
            let destroy = number(o, "destroy_additional_equipment", 1.0)?;
            if !(0.0..=1.0).contains(&destroy) {
                return Err("destroy_additional_equipment outside 0..1".into());
            }
            if let Some(slot) = outcomes.get_mut(i) {
                *slot = RaidOutcome {
                    actor_effects: script(o, "actor_effects"),
                    victim_effects: script(o, "victim_effects"),
                    division_effects: script(o, "division_effects"),
                    destroy_additional_equipment: destroy,
                };
            }
        }
    }
    let command_power = number(b, "command_power", number(b, "cost", 0.0)?)?;
    let speed_multiplier = number(b, "speed_multiplier", 1.0)?;
    let range_factor = number(b, "range_factor", 1.0)?;
    let max_distance = b.get("max_distance").map(|_| number(b, "max_distance", 0.0)).transpose()?;
    if command_power < 0.0 || speed_multiplier <= 0.0 || range_factor <= 0.0 || max_distance.is_some_and(|d| d < 0.0) {
        return Err("invalid raid cost, speed or distance".into());
    }
    let ai_min_success_chance = b.get("ai_min_success_chance").map(|_| number(b, "ai_min_success_chance", 0.0)).transpose()?;
    if ai_min_success_chance.is_some_and(|n| !(0.0..=1.0).contains(&n)) {
        return Err("ai_min_success_chance outside 0..1".into());
    }
    let nuke = b.get_str("nuke_type").unwrap_or("nuclear_bomb");
    if !["nuclear_bomb", "thermonuclear_bomb"].contains(&nuke) {
        return Err(format!("unknown nuke_type {nuke}"));
    }
    Ok(RaidType {
        id: id.to_owned(),
        category,
        allowed: script(b, "allowed"),
        visible: script(b, "visible"),
        show_target: script(b, "show_target"),
        available: script(b, "available"),
        launchable: script(b, "launchable"),
        launchable_from: script(b, "launchable_from"),
        days_to_prepare: integer(b, "days_to_prepare", integer(b, "preparation_time", 30)?)?,
        command_power,
        fire_only_once: b.get_str("fire_only_once") == Some("yes"),
        cooldown_days: b.get("days_re_enable").map(|_| integer(b, "days_re_enable", 0)).transpose()?,
        speed_multiplier,
        max_distance,
        range_factor,
        unlimited_ai_range: b.get_str("unlimited_ai_range") == Some("yes"),
        ai_will_do: script(b, "ai_will_do"),
        ai_min_success_chance,
        targets,
        starting_types: starting.map(|b| strings(b.get("types"))).unwrap_or_default(),
        starting_buildings: starting.map(|b| strings(b.get("building_types"))).unwrap_or_default(),
        allow_faction_buildings: starting.is_some_and(|b| b.get_str("allow_faction_buildings") == Some("yes")),
        unit_requirements: requirements,
        essential_equipment: equipment(b, "essential_equipment")?,
        additional_equipment: equipment(b, "additional_equipment")?,
        thermonuclear: nuke == "thermonuclear_bomb",
        chances: [
            chance(factors.and_then(|b| b.get_block("success")))?,
            chance(factors.and_then(|b| b.get_block("critical")))?,
            chance(factors.and_then(|b| b.get_block("disaster")))?,
        ],
        outcomes,
        map_icon: b.get_str("custom_map_icon").map(str::to_owned).unwrap_or_else(|| format!("GFX_raid_type_icon_{id}")),
        target_icon: b.get_str("target_icon").unwrap_or_default().to_owned(),
        target_loc_key: b.get_str("target_loc_key").unwrap_or_default().to_owned(),
        arrow: b.get_block("arrow").and_then(|b| b.get_str("type")).unwrap_or("line").to_owned(),
    })
}

impl RaidData {
    pub fn from_texts(categories: &[&str], types: &[&str]) -> Result<Self, String> {
        let mut data = Self::default();
        for text in categories {
            let (root, warnings) = pdx::parse(text);
            if !warnings.is_empty() {
                return Err(format!("malformed raid categories: {warnings:?}"));
            }
            let root = root.get_block("categories").unwrap_or(&root);
            for item in &root.items {
                let Some(id) = item.key.filter(|k| !k.starts_with('@')) else { continue };
                let b = item.value.as_block().ok_or_else(|| format!("category {id} must be a block"))?;
                let intel_source = match b.get_str("intel_source").unwrap_or("air") {
                    "air" => IntelSource::Air,
                    "naval" => IntelSource::Naval,
                    "army" => IntelSource::Army,
                    "civilian" => IntelSource::Civilian,
                    s => return Err(format!("category {id}: unknown intel_source {s}")),
                };
                let influence = number(b, "faction_influence_score_on_success", 0.0)?;
                if influence.abs() > i32::MAX as f64 || influence.fract() != 0.0 {
                    return Err(format!("category {id}: invalid influence score"));
                }
                let category = RaidCategory {
                    id: id.to_owned(),
                    intel_source,
                    visible: script(b, "visible"),
                    available: script(b, "available"),
                    free_targeting: b.get_str("free_targeting") == Some("yes"),
                    faction_influence: aoww_types::cast::f64_to_i32(influence),
                };
                if let Some(&index) = data.category_index.get(id) {
                    if let Some(slot) = data.categories.get_mut(index as usize) {
                        *slot = category;
                    }
                } else {
                    let index = u16::try_from(data.categories.len()).map_err(|_| "too many raid categories")?;
                    data.category_index.insert(id.to_owned(), index);
                    data.categories.push(category);
                }
            }
        }
        for text in types {
            let (root, warnings) = pdx::parse(text);
            if !warnings.is_empty() {
                return Err(format!("malformed raid types: {warnings:?}"));
            }
            let root = root.get_block("types").unwrap_or(&root);
            for item in &root.items {
                let Some(id) = item.key.filter(|k| !k.starts_with('@')) else { continue };
                let b = item.value.as_block().ok_or_else(|| format!("raid {id} must be a block"))?;
                let raid = parse_type(id, b, &data).map_err(|e| format!("raid {id}: {e}"))?;
                if let Some(&index) = data.type_index.get(id) {
                    if let Some(slot) = data.types.get_mut(index as usize) {
                        *slot = raid;
                    }
                } else {
                    let index = u16::try_from(data.types.len()).map_err(|_| "too many raid types")?;
                    data.type_index.insert(id.to_owned(), index);
                    data.types.push(raid);
                }
            }
        }
        Ok(data)
    }
    pub fn load(game_dir: &Path) -> Result<Self, String> {
        fn texts(dir: &Path) -> Result<Vec<String>, String> {
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(e) => return Err(format!("{}: {e}", dir.display())),
            };
            let mut files = Vec::new();
            for entry in entries {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.extension().is_some_and(|e| e == "txt") {
                    files.push(path);
                }
            }
            files.sort();
            files.into_iter().map(|p| pdx::read_text(&p).map_err(|e| format!("{}: {e}", p.display()))).collect()
        }
        let categories = texts(&game_dir.join("common/raids/categories"))?;
        let types = texts(&game_dir.join("common/raids"))?;
        Self::from_texts(&categories.iter().map(String::as_str).collect::<Vec<_>>(), &types.iter().map(String::as_str).collect::<Vec<_>>())
    }
}
