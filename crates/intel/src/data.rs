//! Intelligence data from `common/`: the agencies a country can create, the
//! upgrade branches an agency can spend factories on, and the operations
//! operatives can run (`common/intelligence_agencies`,
//! `intelligence_agency_upgrades`, `operations`).

use crate::operation_costs;
use aoww_script as pdx;
use aoww_script::Script;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// An agency's identity: logo, possible names, and which country it is the
/// default for. Vanilla gates the rest behind `available` triggers this
/// engine does not evaluate; the `default` tag still picks the historical
/// agency for the big countries.
#[derive(Debug, Clone, Default)]
pub struct AgencyDef {
    /// `GFX_intelligence_agency_logo_*`.
    pub picture: String,
    /// Possible names; the first is used (the game rolls randomly).
    pub names: Vec<String>,
    /// The country this agency is the default for, if any.
    pub default_tag: Option<String>,
}

/// One upgrade: what it costs per day while being built and what its
/// completion grants. Only the modifiers the simulation consumes are read.
#[derive(Debug, Clone, Default)]
pub struct UpgradeDef {
    pub id: String,
    pub branch: String,
    /// Civilian factories occupied while the level is being built.
    pub factories_per_day: i32,
    /// Levels, in order; each level's `new_operative_slot_bonus` summed up to
    /// it gives the operative slots the agency has at that point.
    pub new_operative_slots: Vec<i32>,
    pub level_modifiers: Vec<HashMap<String, f32>>,
    /// Native source tokens per level, retained before conversion to f32.
    pub level_native_modifiers: Vec<aoww_data::modifiers::FixedModifiers>,
    pub available: Option<pdx::Script>,
}

impl UpgradeDef {
    /// Cumulative operative slots granted after finishing `level` levels of
    /// this upgrade (0-based `level` = none finished).
    pub fn slots_after(&self, level: usize) -> i32 {
        self.new_operative_slots.iter().take(level).sum()
    }
}

#[doc(hidden)]
pub fn upgrade_native_levels(block: &pdx::Block, constants: &HashMap<&str, &str>) -> Vec<aoww_data::modifiers::FixedModifiers> {
    block
        .items
        .iter()
        .filter(|item| item.key == Some("level"))
        .filter_map(|item| item.value.as_block())
        .map(|level| {
            level
                .get_block("modifier")
                .map(|modifier| aoww_data::modifiers::FixedModifiers::native_from_block(modifier, constants))
                .unwrap_or_default()
        })
        .collect()
}

/// The operations the simulation carries out; the others in the data are
/// listed nowhere until their effects exist.
pub fn supported(id: &str) -> bool {
    matches!(
        id,
        "operation_make_resistance_contacts"
            | "operation_boost_resistance"
            | "operation_infiltrate_civilian"
            | "operation_infiltrate_armed_forces_army"
            | "operation_infiltrate_armed_forces_navy"
            | "operation_infiltrate_armed_forces_airforce"
            | "operation_targeted_sabotage_industry"
            | "operation_targeted_sabotage_infrastructure"
            | "operation_targeted_sabotage_resources"
            | "operation_steal_tech_civilian"
            | "operation_steal_tech_army"
            | "operation_steal_tech_navy"
            | "operation_steal_tech_airforce"
            | "operation_rescue_operative"
            | "operation_collaboration_government"
            | "operation_capture_cipher"
            | "operation_coordinated_strike"
            | "operation_coup_government"
    )
}

/// Operations that need a state of the target's that is in resistance
/// (the data's `requirements`: an occupied state with resistance).
pub fn needs_resistance(id: &str) -> bool {
    matches!(
        id,
        "operation_boost_resistance"
            | "operation_targeted_sabotage_industry"
            | "operation_targeted_sabotage_infrastructure"
            | "operation_targeted_sabotage_resources"
    )
}

/// The technology folders a steal-technology operation draws from
/// (its `steal_random_tech_bonus` `folder =` lines).
pub fn stolen_folders(id: &str) -> &'static [&'static str] {
    match id {
        "operation_steal_tech_civilian" => &["electronics_folder", "industry_folder"],
        "operation_steal_tech_army" => &["armour_folder", "nsb_armour_folder", "artillery_folder", "infantry_folder", "support_folder"],
        "operation_steal_tech_navy" => &["naval_folder", "mtgnavalfolder"],
        "operation_steal_tech_airforce" => &["air_techs_folder", "bba_air_techs_folder"],
        _ => &[],
    }
}

/// One operation: what it costs to run and what it grants.
#[derive(Debug, Clone, Default)]
pub struct OperationDef {
    /// The script id, e.g. `operation_boost_resistance`.
    pub id: String,
    /// Days of preparation before execution.
    pub days: u32,
    /// Intel network strength required against the target.
    pub network_strength: u16,
    /// Native display trigger is independent of the hard preparation cost.
    pub visible: Option<Script>,
    /// Operatives required.
    pub operatives: u8,
    /// Tokens the operation needs beforehand (`has_operation_token`).
    pub required_tokens: Vec<String>,
    /// Direct native `visible` NOT token gates against FROM (the operation target).
    pub forbidden_tokens: Vec<String>,
    /// Tokens it grants on execution.
    pub awarded_tokens: Vec<String>,
    /// Tokens it uses up on execution (`remove_operation_token`).
    pub consumed_tokens: Vec<String>,
    /// Chance of the bonus outcome (`outcome_extra_chance`).
    pub extra_chance: f32,
    /// Preserved native tree consumed by the cipher reward resolver.
    pub extra_outcome: Option<Script>,
    /// Native coordinated-strike simulation count.
    pub covert_attacks: u16,
    /// `GFX_operations_*` icon.
    pub icon: String,
    /// Chance (0..1) that the operation is blown when it executes: no effect,
    /// and its operatives are lost.
    pub risk_chance: f32,
    /// Native rescue operations suspend the execution deadline of their captives.
    pub prevents_captive_death: bool,
    pub costs: operation_costs::OperationCosts,
}

#[derive(Debug, Clone, Default)]
pub struct IntelData {
    /// Static operative traits, including modifiers not yet consumed by the simulation.
    pub operative_traits: BTreeMap<String, OperativeTraitDef>,
    /// Native costs are retained verbatim. No cumulative/incremental XP semantics are inferred.
    pub operative_skills: BTreeMap<u8, OperativeSkillDef>,
    pub lifecycle_rules: OperativeLifecycleRules,
    pub cost_rules: operation_costs::OperationCostRules,
    pub mission_rules: aoww_data::operative_mission_rules::OperativeMissionRules,
    pub phase_defs: BTreeMap<String, operation_costs::OperationPhase>,
    pub visibility: crate::visibility_rules::IntelVisibilityRules,
    pub network_rules: IntelNetworkRules,
    /// IDs, categories and bonuses remain attached to their native definitions.
    pub token_defs: BTreeMap<String, OperationTokenDef>,
    pub active_cipher_modifiers: HashMap<String, f32>,
    /// `attache_sent` (`00_static_modifiers.txt`): what a country that keeps military attachés abroad gets.
    pub attache_sent_modifiers: Vec<(String, f32)>,
    /// Every block of `00_static_modifiers.txt` with its numeric modifiers, for province modifiers.
    pub static_modifiers: HashMap<String, Vec<(String, f32)>>,
    /// Retain unresolved/non-numeric keys for strict targeted token diagnostics.
    pub static_modifier_scripts: HashMap<String, pdx::Script>,
    /// Original file-local constant tokens, independent of float/script expansion.
    pub static_native_modifiers: HashMap<String, aoww_data::modifiers::FixedModifiers>,
    /// Exact original constants for the complete native numeric payload.
    pub static_modifier_constants: HashMap<String, HashMap<String, String>>,
    pub agencies: Vec<AgencyDef>,
    /// The default agency per country tag index into `agencies`.
    pub default_by_tag: HashMap<String, usize>,
    pub upgrades: Vec<UpgradeDef>,
    pub operations: Vec<OperationDef>,
    /// Operation and token ids by name, for the scripted lookups.
    pub operation_index: HashMap<String, usize>,
}

#[derive(Debug, Clone, Default)]
pub struct OperativeSkillDef {
    pub cost: f64,
    pub modifiers: BTreeMap<String, f32>,
}

fn load_operative_skills(game_dir: &Path) -> Result<BTreeMap<u8, OperativeSkillDef>, String> {
    let path = game_dir.join("common/unit_leader/00_skills.txt");
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = pdx::read_text(&path).map_err(|e| format!("read operative skills {}: {e}", path.display()))?;
    let (root, errors) = pdx::parse(&text);
    if !errors.is_empty() {
        return Err("malformed operative skills".into());
    }
    let Some(skills) = root.get_block("leader_skills") else { return Err("missing leader_skills".to_owned()) };
    let mut out = BTreeMap::new();
    for item in &skills.items {
        let Some(block) = item.value.as_block() else {
            continue;
        };
        if block.get_str("type") != Some("operative") {
            continue;
        }
        let Some(key) = item.key else {
            continue;
        };
        let level = key.parse::<u8>().map_err(|_| format!("numeric operative skill level {key}"))?;
        if level == 0 {
            return Err("zero operative skill level".into());
        }
        let cost = block.get_f64("cost").ok_or("numeric operative skill cost")?;
        if !cost.is_finite() || cost < 0.0 {
            return Err("invalid operative skill cost".into());
        }
        if cost * 1000.0 >= u64::MAX as f64 {
            return Err("operative skill cost cannot be represented".into());
        }
        let mut modifiers = BTreeMap::new();
        if let Some(m) = block.get_block("modifier") {
            for i in &m.items {
                let mod_key = i.key.ok_or("operative skill modifier key")?;
                let value = i.value.as_f64().ok_or_else(|| format!("numeric operative skill modifier {mod_key}"))?;
                if !value.is_finite() || value.abs() > f32::MAX as f64 {
                    return Err(format!("invalid operative skill modifier {mod_key}"));
                }
                modifiers.insert(mod_key.to_owned(), aoww_types::cast::f64_to_f32(value));
            }
        }
        out.insert(level, OperativeSkillDef { cost, modifiers });
    }
    Ok(out)
}

#[derive(Debug, Clone, Default)]
pub struct OperationTokenDef {
    pub name: String,
    pub category: Option<crate::visibility_rules::IntelCategory>,
    pub intel_gain: f64,
    pub targeted_modifiers: Vec<String>,
}

const NETWORK_RULES: &[(&str, f64)] = &[
    ("BASE_COUNTER_INTELLIGENCE_RATING", 0.0),
    ("INTEL_NETWORK_GAIN_RATE_ON_WRONG_CONTROLLER", -10.0),
    ("INTEL_NETWORK_GAIN_RATE_ON_OUT_OF_RANGE", -1.75),
    ("INTEL_NETWORK_GAIN_FROM_ADJACENCY_FACTOR", 0.5),
    ("INTEL_NETWORK_GAIN_DECAY_PER_STEP_FACTOR", 0.5),
    ("INTEL_NETWORK_STRENGTH_TARGET_OFFSET_PER_OPERATIVE", 15.0),
    ("INTEL_NETWORK_STRENGTH_DECAY_WHEN_ABOVE_TARGET", -2.5),
    ("INTEL_NETWORK_BASE_STRENGTH_TARGET_COUNTERINTELLIGENCE_FACTOR", -10.0),
    ("INTEL_NETWORK_BASE_STRENGTH_TARGET_COUNTERINTELLIGENCE_OFFSET", 90.0),
    ("INTEL_NETWORK_MIN_VP_TO_TARGET", 15.0),
    ("INTEL_NETWORK_MIN_STRENGTH_TO_TARGET", 101.0),
    ("INTEL_NETWORK_MIN_STRENGTH_TO_LINK_SUBNETWORKS", 0.0),
    ("INTEL_NETWORK_OPERATIVE_GAIN_STACKING_FACTOR", 0.5),
    ("INTEL_NETWORK_MIN_STRENGTH_FOR_STATE_TO_COUNT_TOWARD_NATIONAL_COVERAGE", 0.0),
    ("INTEL_NETWORK_NATIONAL_COVERAGE_CONTROLLED_STATES_WEIGHT", 0.2),
    ("INTEL_NETWORK_NATIONAL_COVERAGE_CORE_STATES_WEIGHT", 0.6),
    ("INTEL_NETWORK_NATIONAL_COVERAGE_OWNED_WORTH_WEIGHT", 0.2),
    ("INTEL_NETWORK_OCCUPIED_TAG_STATES_WEIGHT", 0.5),
    ("INTEL_NETWORK_OCCUPIED_TAG_WORTH_WEIGHT", 0.5),
    ("INTEL_NETWORK_STATE_MODIFIER_STRENGTH_THRESHOLD", 10.0),
    ("INTEL_NETWORK_MIN_DEFAULT_FOR_SHOWING", 25.0),
    ("OPERATIVE_BASE_INTEL_NETWORK_GAIN", 0.4),
    ("OPERATIVE_MAX_INTEL_NETWORK_GAIN", -1.0),
];
#[derive(Debug, Clone)]
pub struct IntelNetworkRules {
    pub values: BTreeMap<String, f64>,
}
impl Default for IntelNetworkRules {
    fn default() -> Self {
        Self { values: NETWORK_RULES.iter().map(|&(k, v)| (k.into(), v)).collect() }
    }
}
impl IntelNetworkRules {
    pub fn number(&self, key: &str) -> f64 {
        self.values.get(key).copied().unwrap_or(0.0)
    }
    pub fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Self, String> {
        let mut rules = Self::default();
        if let Some(section) = sections.get("NOPERATIVES") {
            for &(key, default) in NETWORK_RULES {
                let Some(raw) = section.get(key) else {
                    continue;
                };
                let value: f64 = raw.parse().map_err(|_| format!("numeric operative network define {key}"))?;
                if !value.is_finite() {
                    return Err(format!("nonfinite operative network define {key}"));
                }
                if key == "OPERATIVE_MAX_INTEL_NETWORK_GAIN" { /* Any negative cap means unlimited in native data. */
                } else if default < 0.0 {
                    if value > 0.0 {
                        return Err(format!("positive network decay {key}"));
                    }
                } else if value < 0.0 {
                    return Err(format!("negative network rule {key}"));
                }
                if key.ends_with("WEIGHT") && value > 1.0 {
                    return Err(format!("network fraction exceeds one {key}"));
                }
                rules.values.insert(key.into(), value);
            }
        }
        Ok(rules)
    }
}

#[derive(Debug, Clone, Default)]
pub struct OperativeTraitDef {
    pub modifiers: BTreeMap<String, f32>,
    pub unsupported: Vec<String>,
    pub trait_type: String,
    /// Trait experience cost, in thousandths of a point; absent costs are not guessed.
    pub cost_milli: Option<u64>,
    pub gain_xp_leader: Option<pdx::Script>,
    pub new_commander_weight: Option<pdx::Script>,
}

/// Source-backed constants for operative recruitment and experience.
#[derive(Debug, Clone)]
pub struct OperativeLifecycleRules {
    pub max_recruited: u8,
    pub network_daily_xp_milli: u64,
    pub quiet_network_daily_xp_milli: u64,
    pub operation_completion_xp_milli: u64,
    pub personality_chances: Vec<f64>,
    pub basic_chances: Vec<f64>,
    pub status_chances: Vec<f64>,
    pub rescue_escape_chance: f64,
    pub linguist_nationality_chance: f64,
}
impl Default for OperativeLifecycleRules {
    fn default() -> Self {
        Self {
            max_recruited: 10,
            network_daily_xp_milli: 1000,
            quiet_network_daily_xp_milli: 0,
            operation_completion_xp_milli: 18_000,
            personality_chances: vec![0.5, 0.1],
            basic_chances: vec![0.25, 0.05],
            status_chances: Vec::new(),
            rescue_escape_chance: 0.15,
            linguist_nationality_chance: 0.2,
        }
    }
}

fn operation_completed_trait_chance(root: &pdx::Block, effect: &str, value: &str) -> Result<Option<f64>, String> {
    for item in &root.items {
        let Some(block) = item.value.as_block() else {
            continue;
        };
        if item.key == Some("random_list")
            && block.items.iter().any(|i| i.value.as_block().is_some_and(|b| b.get_str(effect) == Some(value)))
        {
            let mut total = 0.0;
            let mut matching = 0.0;
            for branch in &block.items {
                if branch.key == Some("log") {
                    continue;
                }
                let Some(key) = branch.key else {
                    return Err("missing operative reward weight".into());
                };
                let weight: f64 = key.parse().map_err(|_| format!("numeric operative reward weight {key}"))?;
                if !weight.is_finite() || weight < 0.0 {
                    return Err("invalid operative reward weight".into());
                }
                let body = branch.value.as_block().ok_or("operative reward weight has a block")?;
                if body.get("modifier").is_some() {
                    return Err("conditional operative reward weight is unsupported".into());
                }
                total += weight;
                if body.get_str(effect) == Some(value) {
                    matching += weight;
                }
            }
            if !total.is_finite() || total <= 0.0 {
                return Err("empty operative reward weights".into());
            }
            return Ok(Some(matching / total));
        }
        if let Some(chance) = operation_completed_trait_chance(block, effect, value)? {
            return Ok(Some(chance));
        }
    }
    Ok(None)
}
impl OperativeLifecycleRules {
    fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Self, String> {
        let mut rules = Self::default();
        if let Some(m) = sections.get("NOPERATIVES") {
            if let Some(raw) = m.get("MAX_RECRUITED_OPERATIVES") {
                let value: u8 = raw.parse().map_err(|_| "integer MAX_RECRUITED_OPERATIVES")?;
                if value == 0 {
                    return Err("MAX_RECRUITED_OPERATIVES must be positive".into());
                }
                rules.max_recruited = value;
            }
            for (key, field) in [
                ("BUILD_INTEL_NETWORK_DAILY_XP_GAIN", &mut rules.network_daily_xp_milli),
                ("QUIET_INTEL_NETWORK_DAILY_XP_GAIN", &mut rules.quiet_network_daily_xp_milli),
                ("OPERATION_COMPLETION_XP", &mut rules.operation_completion_xp_milli),
            ] {
                if let Some(raw) = m.get(key) {
                    let value: f64 = raw.parse().map_err(|_| format!("numeric operative XP define {key}"))?;
                    if !value.is_finite() || value < 0.0 || value * 1000.0 >= u64::MAX as f64 {
                        return Err(format!("invalid operative XP define {key}"));
                    }
                    *field = aoww_types::cast::f64_to_u64((value * 1000.0).round());
                }
            }
        }
        if let Some(m) = sections.get("NMILITARY") {
            for (key, field) in [
                ("NEW_OPERATIVE_RANDOM_PERSONALITY_TRAIT_CHANCES", &mut rules.personality_chances),
                ("NEW_OPERATIVE_RANDOM_BASIC_TRAIT_CHANCES", &mut rules.basic_chances),
                ("NEW_OPERATIVE_RANDOM_STATUS_TRAIT_CHANCES", &mut rules.status_chances),
            ] {
                if let Some(raw) = m.get(key) {
                    let values: Vec<f64> = if raw.is_empty() {
                        Vec::new()
                    } else {
                        raw.split(',')
                            .map(str::parse)
                            .collect::<Result<_, _>>()
                            .map_err(|_| format!("numeric operative trait chances {key}"))?
                    };
                    if values.len() > 32 || !values.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
                        return Err(format!("invalid operative trait chances {key}"));
                    }
                    *field = values;
                }
            }
        }
        Ok(rules)
    }
}

/// Deliberately limited to the existing operation execution model.
pub fn operative_modifier_supported(key: &str) -> bool {
    matches!(
        key,
        "intel_network_gain"
            | "intel_network_gain_factor"
            | "operation_infiltrate_risk"
            | "operation_infiltrate_outcome"
            | "operation_steal_tech_risk"
            | "operation_steal_tech_outcome"
            | "operation_capture_cipher_risk"
            | "operation_capture_cipher_outcome"
            | "operation_rescue_operative_risk"
            | "operation_rescue_operative_outcome"
            | "target_sabotage_risk"
            | "target_sabotage_factor"
            | "boost_resistance_factor"
            | "enemy_operative_intel_extraction_rate"
            | "target_sabotage_cost"
            | "operation_rescue_operative_cost"
            | "operation_coup_government_cost"
            | "operation_coup_government_risk"
            | "own_operative_detection_chance_factor"
            | "intelligence_agency_defense"
            | "control_trade_mission_factor"
            | "diplomatic_pressure_mission_factor"
            | "boost_ideology_mission_factor"
    )
}

pub fn operative_modifier_prefix(operation: &str) -> Option<&'static str> {
    match operation {
        "operation_infiltrate_civilian"
        | "operation_infiltrate_armed_forces_army"
        | "operation_infiltrate_armed_forces_navy"
        | "operation_infiltrate_armed_forces_airforce" => Some("operation_infiltrate"),
        "operation_steal_tech_civilian" | "operation_steal_tech_army" | "operation_steal_tech_navy" | "operation_steal_tech_airforce" => {
            Some("operation_steal_tech")
        }
        "operation_capture_cipher" => Some("operation_capture_cipher"),
        "operation_rescue_operative" => Some("operation_rescue_operative"),
        "operation_coup_government" => Some("operation_coup_government"),
        "operation_targeted_sabotage_industry" | "operation_targeted_sabotage_infrastructure" | "operation_targeted_sabotage_resources" => {
            Some("target_sabotage")
        }
        _ => None,
    }
}

#[doc(hidden)]
pub fn read_operative_traits(root: &pdx::Block, data: &mut IntelData) -> Result<(), String> {
    let Some(traits) = root.get_block("leader_traits") else { return Ok(()) };
    for item in &traits.items {
        let (Some(id), Some(body)) = (item.key, item.value.as_block()) else { continue };
        if body.get_str("type") != Some("operative") {
            continue;
        }
        let mut def = OperativeTraitDef { trait_type: body.get_str("trait_type").unwrap_or_default().to_owned(), ..Default::default() };
        if let Some(raw) = body.get("cost") {
            let value = raw.as_f64().ok_or_else(|| format!("numeric operative trait cost {id}"))?;
            if !value.is_finite() || value <= 0.0 || value * 1000.0 >= u64::MAX as f64 {
                return Err(format!("invalid operative trait cost {id}"));
            }
            def.cost_milli = Some(aoww_types::cast::f64_to_u64((value * 1000.0).round()));
        }
        def.gain_xp_leader = body.get_block("gain_xp_leader").map(|b| pdx::Script::from_block(b, &HashMap::new()));
        def.new_commander_weight = body.get_block("new_commander_weight").map(|b| pdx::Script::from_block(b, &HashMap::new()));
        if let Some(modifiers) = body.get_block("modifier") {
            for modifier in &modifiers.items {
                let Some(key) = modifier.key else { continue };
                if let Some(value) = modifier.value.as_f64().filter(|v| v.is_finite() && v.abs() <= f32::MAX as f64) {
                    def.modifiers.insert(key.to_owned(), aoww_types::cast::f64_to_f32(value));
                    if operative_modifier_supported(key) {
                        continue;
                    }
                }
                def.unsupported.push(key.to_owned());
            }
        }
        def.unsupported.sort();
        def.unsupported.dedup();
        data.operative_traits.insert(id.to_owned(), def);
    }
    Ok(())
}

impl IntelData {
    /// Visible coverage diagnostics; an empty modifier block grants no numeric bonus.
    pub fn operative_trait_diagnostics(&self, traits: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for id in traits {
            match self.operative_traits.get(id) {
                None => out.push(format!("unknown operative trait: {id}")),
                Some(def) => {
                    for key in &def.unsupported {
                        out.push(format!("unsupported operative modifier: {id}.{key}"));
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
    /// The upgrade with this id, if any.
    pub fn upgrade(&self, id: &str) -> Option<&UpgradeDef> {
        self.upgrades.iter().find(|u| u.id == id)
    }

    /// The operation with this script id, if any.
    pub fn operation(&self, id: &str) -> Option<&OperationDef> {
        self.operation_index.get(id).and_then(|&i| self.operations.get(i))
    }

    /// The agency a country would get: its `default` agency if one names the
    /// tag, else the first agency without an `available` block (the generic
    /// ones at the end of the file).
    pub fn agency_for(&self, tag: &str) -> Option<&AgencyDef> {
        self.default_by_tag.get(tag).and_then(|&i| self.agencies.get(i)).or_else(|| self.agencies.iter().find(|a| a.default_tag.is_none()))
    }
}

/// Only an absent native display trigger may use the default UI estimate.
/// Present malformed/duplicate definitions follow the loader's hard-failure policy.
#[doc(hidden)]
pub fn read_extra_outcome(block: &pdx::Block, id: &str) -> Result<Option<Script>, String> {
    let mut rows = block.items.iter().filter(|i| i.key == Some("outcome_extra_execute"));
    let Some(first) = rows.next() else {
        return Ok(None);
    };
    if rows.next().is_some() {
        return Err(format!("operation {id}: duplicate extra outcome"));
    }
    let extra = first.value.as_block().ok_or_else(|| format!("operation {id}: extra outcome must be a block"))?;
    Ok(Some(Script::from_block(extra, &Default::default())))
}
#[doc(hidden)]
pub fn read_operation_visible(block: &pdx::Block, id: &str) -> Result<Option<Script>, String> {
    let mut fields = block.items.iter().filter(|item| item.key == Some("visible"));
    let Some(field) = fields.next() else {
        return Ok(None);
    };
    if fields.next().is_some() {
        return Err(format!("duplicate operation visible definition {id}"));
    }
    let visible = field.value.as_block().ok_or_else(|| format!("operation visible must be a trigger block {id}"))?;
    Ok(Some(Script::from_block(visible, &Default::default())))
}

/// Walks an operation block (recursively — `visible` nests) and resolves
/// every token it requires or grants. A check inside a `NOT` is a
/// "must not have" gate (the first link of a chain hides itself once its
/// token is held), not a requirement.
fn collect_tokens(b: &pdx::Block, required: &mut Vec<String>, awarded: &mut Vec<String>, consumed: &mut Vec<String>) -> Result<(), String> {
    walk_tokens(b, required, awarded, consumed, false)
}

fn walk_tokens(
    b: &pdx::Block,
    required: &mut Vec<String>,
    awarded: &mut Vec<String>,
    consumed: &mut Vec<String>,
    negated: bool,
) -> Result<(), String> {
    for item in &b.items {
        match item.key {
            Some("has_operation_token") if !negated => {
                // The reference is the token block's own id.
                let t = item
                    .value
                    .as_block()
                    .and_then(|x| x.get_str("token"))
                    .filter(|t| !t.is_empty())
                    .ok_or("operation token trigger needs a non-empty token id")?;
                required.push(t.to_owned());
            }
            Some("add_operation_token") => {
                let t = item
                    .value
                    .as_block()
                    .and_then(|x| x.get_str("token"))
                    .filter(|t| !t.is_empty())
                    .ok_or("operation token grant needs a non-empty token id")?;
                awarded.push(t.to_owned());
            }
            Some("remove_operation_token") => {
                let t = item
                    .value
                    .as_block()
                    .and_then(|x| x.get_str("token"))
                    .filter(|t| !t.is_empty())
                    .ok_or("operation token removal needs a non-empty token id")?;
                consumed.push(t.to_owned());
            }
            _ => {}
        }
        if let Some(child) = item.value.as_block() {
            if item.key == Some("outcome_execute") {
                // The outcome's grants, walked separately so a `visible` scan
                // does not pick them up.
                collect_tokens(child, &mut Vec::new(), awarded, consumed)?;
            } else {
                walk_tokens(child, required, awarded, consumed, negated || item.key == Some("NOT"))?;
            }
        }
    }
    Ok(())
}

pub fn load(game_dir: &Path) -> Result<IntelData, String> {
    // Targeted combat bonuses live in static modifiers, not agency upgrades.
    let mut data = IntelData {
        operative_skills: load_operative_skills(game_dir)?,
        cost_rules: operation_costs::OperationCostRules::from_sections(&aoww_data::defines::read_sections(
            &game_dir.join("common/defines"),
        ))?,
        phase_defs: operation_costs::load_phases(game_dir)?,
        mission_rules: aoww_data::operative_mission_rules::OperativeMissionRules::load(game_dir)?,
        lifecycle_rules: OperativeLifecycleRules::from_sections(&aoww_data::defines::read_sections(&game_dir.join("common/defines")))?,
        visibility: crate::visibility_rules::load(game_dir)?,
        network_rules: IntelNetworkRules::from_sections(&aoww_data::defines::read_sections(&game_dir.join("common/defines")))?,
        ..Default::default()
    };
    let on_actions = game_dir.join("common/on_actions/05_lar_on_actions.txt");
    if on_actions.exists() {
        let text = pdx::read_text(&on_actions).map_err(|e| format!("read {}: {e}", on_actions.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err("malformed operative on-actions".into());
        }
        let completed = root
            .get_block("on_actions")
            .and_then(|b| b.get_block("on_operation_completed"))
            .and_then(|b| b.get_block("effect"))
            .ok_or("missing operative completion effects")?;
        data.lifecycle_rules.rescue_escape_chance =
            operation_completed_trait_chance(completed, "add_unit_leader_trait", "operative_escape_artist")?
                .ok_or("missing native rescue trait reward weights")?;
        data.lifecycle_rules.linguist_nationality_chance = operation_completed_trait_chance(completed, "add_nationality", "FROM")?
            .ok_or("missing native linguist nationality reward weights")?;
    }
    let mut trait_files: Vec<_> =
        std::fs::read_dir(game_dir.join("common/unit_leader")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    trait_files.sort();
    for file in trait_files {
        let Ok(src) = pdx::read_text(&file) else { continue };
        read_operative_traits(&pdx::parse(&src).0, &mut data)?;
    }
    if let Ok(src) = pdx::read_text(&game_dir.join("common/modifiers/00_static_modifiers.txt")) {
        let (root, _) = pdx::parse(&src);
        let native_constants = aoww_data::modifiers::FixedModifiers::constants_from_block(&root);
        if let Some(b) = root.get_block("active_decryption_modifier") {
            data.active_cipher_modifiers =
                b.items.iter().filter_map(|i| Some((i.key?.to_owned(), aoww_types::cast::f64_to_f32(i.value.as_f64()?)))).collect();
        }
        if let Some(b) = root.get_block("attache_sent") {
            data.attache_sent_modifiers =
                b.items.iter().filter_map(|i| Some((i.key?.to_owned(), aoww_types::cast::f64_to_f32(i.value.as_f64()?)))).collect();
        }
        for item in &root.items {
            let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let values: Vec<(String, f32)> =
                b.items.iter().filter_map(|i| Some((i.key?.to_owned(), aoww_types::cast::f64_to_f32(i.value.as_f64()?)))).collect();
            data.static_modifiers.insert(name.to_owned(), values);
            data.static_modifier_scripts.insert(name.to_owned(), pdx::Script::from_block(b, &Default::default()));
            data.static_native_modifiers
                .insert(name.to_owned(), aoww_data::modifiers::FixedModifiers::native_from_block(b, &native_constants));
            data.static_modifier_constants
                .insert(name.to_owned(), native_constants.iter().map(|(&key, &value)| (key.to_owned(), value.to_owned())).collect());
        }
    }

    // Parsed per call site below (each site owns its text).

    // Agencies.
    let dir = game_dir.join("common/intelligence_agencies");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    for f in files {
        let Ok(text) = pdx::read_text(&f) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let Some(b) = item.value.as_block() else { continue };
            if item.key != Some("intelligence_agency") {
                continue;
            }
            let mut names: Vec<String> =
                b.get_block("names").map(|n| n.values().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
            if names.is_empty()
                && let Some(n) = b.get_str("names")
            {
                names.push(n.to_owned());
            }
            let default_tag = b.get_block("default").and_then(|d| d.get_str("tag")).map(str::to_owned);
            let picture = b.get_str("picture").unwrap_or_default().to_owned();
            let idx = data.agencies.len();
            data.agencies.push(AgencyDef { picture, names, default_tag: default_tag.clone() });
            // A default gated on a government (`has_government = communism`, the
            // Stasi) is not the historical 1936 agency: the ungated one is.
            let gated = b.get_block("default").is_some_and(|d| d.get_str("has_government").is_some());
            if let Some(tag) = default_tag.filter(|_| !gated) {
                data.default_by_tag.insert(tag, idx);
            }
        }
    }

    // Upgrades: `branch_<name> = { upgrade_<id> = { ... } }`.
    let dir = game_dir.join("common/intelligence_agency_upgrades");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    for f in files {
        let Ok(text) = pdx::read_text(&f) else { continue };
        let (root, _) = pdx::parse(&text);
        let native_constants = aoww_data::modifiers::FixedModifiers::constants_from_block(&root);
        for item in &root.items {
            let Some(branch) = item.key else { continue };
            let Some(branch_block) = item.value.as_block() else { continue };
            for up in &branch_block.items {
                let Some(b) = up.value.as_block() else { continue };
                let Some(id) = up.key else { continue };
                let factories = aoww_types::cast::to_i32(
                    b.get_block("modifiers_during_progress")
                        .and_then(|m| m.get_i64("civilian_factory_use"))
                        .unwrap_or(5)
                        .clamp(i32::MIN as i64, i32::MAX as i64),
                );
                let new_operative_slots: Vec<i32> = b
                    .get_all("level")
                    .filter_map(|l| l.as_block())
                    .map(|l| {
                        aoww_types::cast::to_i32(
                            l.get_block("modifier")
                                .and_then(|m| m.get_i64("new_operative_slot_bonus"))
                                .unwrap_or(0)
                                .clamp(i32::MIN as i64, i32::MAX as i64),
                        )
                    })
                    .collect();
                let level_modifiers = b
                    .items
                    .iter()
                    .filter(|i| i.key == Some("level"))
                    .filter_map(|i| i.value.as_block())
                    .map(|level| {
                        level
                            .get_block("modifier")
                            .map(|m| {
                                m.items
                                    .iter()
                                    .filter_map(|i| Some((i.key?.to_owned(), aoww_types::cast::f64_to_f32(i.value.as_f64()?))))
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect();
                let available = b.get_block("available").map(|b| pdx::Script::from_block(b, &HashMap::new()));
                let level_native_modifiers = upgrade_native_levels(b, &native_constants);
                data.upgrades.push(UpgradeDef {
                    id: id.to_owned(),
                    branch: branch.to_owned(),
                    factories_per_day: factories,
                    new_operative_slots,
                    level_modifiers,
                    level_native_modifiers,
                    available,
                });
            }
        }
    }

    // Operations, and the tokens they gate on or grant.
    let dir = game_dir.join("common/operation_tokens");
    let mut files: Vec<_> = if dir.exists() {
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("read operation tokens directory {}: {e}", dir.display()))?;
        let mut out = Vec::new();
        for entry in entries {
            out.push(entry.map_err(|e| format!("read operation token file in {}: {e}", dir.display()))?.path());
        }
        out
    } else {
        Vec::new()
    };
    files.sort();
    for f in files {
        if !f.extension().is_some_and(|e| e == "txt") {
            continue;
        }
        let text = pdx::read_text(&f).map_err(|e| format!("read operation tokens {}: {e}", f.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed operation tokens {}", f.display()));
        }
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else {
                continue;
            };
            if b.items.iter().filter(|i| i.key == Some("intel_source")).count() > 1
                || b.items.iter().filter(|i| i.key == Some("intel_gain")).count() > 1
            {
                return Err(format!("duplicate operation token source or gain {id}"));
            }
            let category = b
                .get("intel_source")
                .map(|v| match v.as_str() {
                    Some("civilian") => Ok(crate::visibility_rules::IntelCategory::Civilian),
                    Some("army") => Ok(crate::visibility_rules::IntelCategory::Army),
                    Some("navy") => Ok(crate::visibility_rules::IntelCategory::Navy),
                    Some("airforce") => Ok(crate::visibility_rules::IntelCategory::Air),
                    _ => Err(format!("invalid operation token intel source {id}")),
                })
                .transpose()?;
            let gain = match b.get("intel_gain") {
                Some(v) => v.as_f64().ok_or_else(|| format!("numeric operation token gain {id}"))?,
                None => 0.0,
            };
            if !gain.is_finite() || gain < 0.0 || (gain != 0.0 && category.is_none()) {
                return Err(format!("invalid operation token gain {id}"));
            }
            let targeted_modifiers = b
                .items
                .iter()
                .filter(|i| i.key == Some("targeted_modifier"))
                .map(|i| i.value.as_str().map(str::to_owned).ok_or_else(|| format!("operation token targeted modifier id in {id}")))
                .collect::<Result<Vec<_>, _>>()?;
            data.token_defs.insert(
                id.into(),
                OperationTokenDef { name: b.get_str("name").unwrap_or(id).into(), category, intel_gain: gain, targeted_modifiers },
            );
        }
    }
    let dir = game_dir.join("common/operations");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    for f in files {
        let Ok(text) = pdx::read_text(&f) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let Some(b) = item.value.as_block() else { continue };
            if !item.key.is_some_and(|k| k.starts_with("operation_")) {
                continue;
            }
            let id = item.key.unwrap_or_default().to_owned();
            let visible = read_operation_visible(b, &id)?;
            // The data expresses tokens in `visible`
            // (`has_operation_token = { token = X }`) and in `outcome_execute`
            // (`add_operation_token = { token = X }`); both name the token by
            // its native block id, scoped to the operation's target.
            let mut required: Vec<String> = Vec::new();
            let mut awarded: Vec<String> = Vec::new();
            let mut consumed: Vec<String> = Vec::new();
            collect_tokens(b, &mut required, &mut awarded, &mut consumed)?;
            let mut forbidden = Vec::new();
            if let Some(visible) = b.get_block("visible") {
                for gate in visible.items.iter().filter(|i| i.key == Some("NOT")) {
                    if let Some(not) = gate.value.as_block().filter(|b| b.items.len() == 1)
                        && let Some(token) = not.get_block("has_operation_token").filter(|b| b.get_str("tag") == Some("FROM"))
                    {
                        forbidden.push(token.get_str("token").ok_or("negative operation token gate id")?.to_owned());
                    }
                }
            }
            for list in [&mut required, &mut awarded, &mut consumed, &mut forbidden] {
                list.sort();
                list.dedup();
                if !list.iter().all(|id| data.token_defs.contains_key(id)) {
                    return Err(format!("operation {id} references an unknown token"));
                }
            }
            data.operations.push(OperationDef {
                id: id.clone(),
                days: aoww_types::cast::to_u32(b.get_i64("days").unwrap_or(30).clamp(1, 3650)),
                network_strength: aoww_types::cast::to_u16(b.get_i64("network_strength").unwrap_or(0).clamp(0, 100)),
                visible,
                operatives: aoww_types::cast::to_u8(b.get_i64("operatives").unwrap_or(1).clamp(1, 10)),
                required_tokens: required,
                forbidden_tokens: forbidden,
                awarded_tokens: awarded,
                consumed_tokens: consumed,
                extra_outcome: read_extra_outcome(b, &id)?,
                covert_attacks: aoww_types::cast::to_u16(
                    b.get_block("outcome_execute")
                        .and_then(|tree| tree.get_block("execute_operation_coordinated_strike"))
                        .and_then(|tree| tree.get_i64("amount"))
                        .unwrap_or(0)
                        .clamp(0, u16::MAX as i64),
                ),
                extra_chance: aoww_types::cast::f64_to_f32(b.get_f64("outcome_extra_chance").unwrap_or(0.0).clamp(0.0, 1.0)),
                icon: b.get_str("icon").unwrap_or_default().to_owned(),
                risk_chance: aoww_types::cast::f64_to_f32(b.get_f64("risk_chance").unwrap_or(0.0).clamp(0.0, 1.0)),
                prevents_captive_death: b.get_str("prevent_captured_operative_to_die") == Some("yes"),
                costs: operation_costs::read_operation(b)?,
            });
            data.operation_index.insert(id.clone(), data.operations.len() - 1);
        }
    }
    Ok(data)
}
