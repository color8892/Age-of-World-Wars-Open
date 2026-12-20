//! Occupation laws from the copied vanilla `common/occupation_laws` scripts.

use crate::pdx;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdDefinition {
    pub id: String,
    pub threshold_raw: Option<i64>,
    pub margin_raw: Option<i64>,
    pub is_dynamic: bool,
}

#[derive(Clone, Debug)]
pub struct OccupationLaw {
    pub id: String,
    /// Complete definition, including predicates and values not interpreted by this loader.
    pub script: pdx::Script,
    pub visible: Option<pdx::Script>,
    pub available: Option<pdx::Script>,
    pub state_modifier: Option<pdx::Script>,
    pub suppressed_state_modifier: Option<pdx::Script>,
    pub fallback_law: Option<String>,
    pub default_law: bool,
    pub main_fallback_law: bool,
    pub missing_garrison_law: bool,
    /// Whether the old catalog admitted this definition, before full script evaluation.
    pub legacy_visible: bool,
    pub icon: u16,
    pub order: i32,
    pub government: Option<String>,
    pub compliance_gain: f32,
    /// Percentage-point adjustment to the local resistance target.
    pub resistance_target: f32,
    /// Adjustment to the number of garrisons the state needs.
    pub required_garrison_factor: f32,
    /// Multiplier adjustment to losses suffered by garrisons.
    pub resistance_damage_to_garrison: f32,
    pub local_factories: f32,
    pub local_resources: f32,
    pub no_compliance_gain: bool,
    pub enemy_intel_network_gain_factor_over_occupied_tag: f32,
    /// Detection offset (percentage points) for enemy operatives in states under this law.
    pub enemy_operative_detection_chance_over_occupied_tag: f32,
}

impl OccupationLaw {
    #[cfg(test)]
    pub fn visible_for(&self, government: &str) -> bool {
        self.legacy_visible && self.government.as_deref().is_none_or(|g| g == government)
    }
}

#[derive(Clone, Debug, Default)]
pub struct ThresholdCandidatesCache {
    state_resistance: std::sync::OnceLock<Result<Vec<ThresholdDefinition>, String>>,
    state_compliance: std::sync::OnceLock<Result<Vec<ThresholdDefinition>, String>>,
    core_resistance: std::sync::OnceLock<Result<Vec<ThresholdDefinition>, String>>,
    core_compliance: std::sync::OnceLock<Result<Vec<ThresholdDefinition>, String>>,
}

#[derive(Clone, Debug, Default)]
pub struct OccupationLaws {
    pub laws: Vec<OccupationLaw>,
    pub default: u16,
    pub resistance_compliance: std::collections::BTreeMap<String, ResistanceComplianceModifier>,
    /// `core_compliance_modifier`s of `common/resistance_compliance_modifiers` by name, with their
    /// `threshold` (average compliance, in percent) — what `has_core_occupation_modifier` tests.
    pub core_compliance: std::collections::BTreeMap<String, f32>,
    #[doc(hidden)]
    pub threshold_candidates_cache: ThresholdCandidatesCache,
}

impl OccupationLaws {
    /// Ordinary templates in native raw-threshold order. Dynamic templates
    /// require actual instance attachments and are not ordinary candidates.
    /// Equal-threshold source order is not recoverable from this ID map, so
    /// refuse that ambiguous case instead of silently using ID ordering.
    pub fn threshold_candidates(&self, kind: &ResistanceComplianceKind) -> Result<Vec<ThresholdDefinition>, String> {
        self.threshold_candidates_slice(kind).map(|slice| slice.to_vec()).map_err(str::to_owned)
    }

    /// Zero-allocation borrow of [`Self::threshold_candidates`] for known kinds.
    pub fn threshold_candidates_slice(&self, kind: &ResistanceComplianceKind) -> Result<&[ThresholdDefinition], &str> {
        let slot = match kind {
            ResistanceComplianceKind::StateResistance => &self.threshold_candidates_cache.state_resistance,
            ResistanceComplianceKind::StateCompliance => &self.threshold_candidates_cache.state_compliance,
            ResistanceComplianceKind::CoreResistance => &self.threshold_candidates_cache.core_resistance,
            ResistanceComplianceKind::CoreCompliance => &self.threshold_candidates_cache.core_compliance,
            ResistanceComplianceKind::Other(_) => return Err("unknown occupation threshold kind"),
        };
        match slot.get_or_init(|| self.compute_threshold_candidates(kind)) {
            Ok(candidates) => Ok(candidates.as_slice()),
            Err(message) => Err(message.as_str()),
        }
    }

    fn compute_threshold_candidates(&self, kind: &ResistanceComplianceKind) -> Result<Vec<ThresholdDefinition>, String> {
        if matches!(kind, ResistanceComplianceKind::Other(_)) {
            return Err("unknown occupation threshold kind".into());
        }
        let mut candidates = Vec::new();
        for definition in self.resistance_compliance.values().filter(|d| d.kind.as_ref() == Some(kind) && !d.is_dynamic) {
            if definition.threshold_raw.is_none() {
                return Err(format!("unresolved occupation threshold: {}", definition.id));
            }
            candidates.push(ThresholdDefinition {
                id: definition.id.clone(),
                threshold_raw: definition.threshold_raw,
                margin_raw: definition.margin_raw,
                is_dynamic: false,
            });
        }
        candidates.sort_by_key(|d| d.threshold_raw.unwrap_or(0));
        if let Some([first, second]) = candidates.windows(2).find(|pair| match pair {
            [a, b] => a.threshold_raw == b.threshold_raw,
            _ => false,
        }) {
            return Err(format!("unresolved equal-threshold publication order: {}, {}", first.id, second.id));
        }
        Ok(candidates)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResistanceComplianceKind {
    StateResistance,
    CoreResistance,
    StateCompliance,
    CoreCompliance,
    Other(String),
}

/// Source metadata only: scope, activation, hysteresis and effects need runtime evaluation.
#[derive(Clone, Debug)]
pub struct ResistanceComplianceModifier {
    pub id: String,
    pub kind: Option<ResistanceComplianceKind>,
    /// Display projections of the exact raw fields. Missing fields default to
    /// zero; unsupported source remains unresolved, with its text in `script`.
    pub threshold: Option<f64>,
    pub margin: Option<f64>,
    /// Native signed fixed /100000 scalars, retained before any float parsing.
    pub threshold_raw: Option<i64>,
    pub margin_raw: Option<i64>,
    pub is_dynamic: bool,
    pub visible: Option<pdx::Script>,
    pub enabled: Option<pdx::Script>,
    pub on_enable: Option<pdx::Script>,
    pub on_disable: Option<pdx::Script>,
    pub state_modifier: Option<pdx::Script>,
    pub script: pdx::Script,
}

fn owned_script(block: &pdx::Block<'_>) -> pdx::Script {
    // Retain unresolved tokens rather than assigning meaning to script variables here.
    pdx::Script::from_block(block, &std::collections::HashMap::new())
}

fn script_field(block: &pdx::Block<'_>, key: &str) -> Option<pdx::Script> {
    block.get_block(key).map(owned_script)
}

fn text_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect::<Vec<_>>();
    files.sort();
    files
}

fn threshold_scalar(block: &pdx::Block<'_>, key: &str) -> Option<i64> {
    let mut raw = 0;
    let mut supported = true;
    for field in block.items.iter().filter(|field| field.key == Some(key)) {
        let parsed = (field.op == pdx::Op::Eq).then(|| field.value.as_str().and_then(crate::modifiers::ordinary_constant_raw)).flatten();
        if let Some(value) = parsed {
            raw = value;
        } else {
            supported = false;
        }
    }
    // Ordinary duplicate fields overwrite in source order. A malformed field
    // makes the definition unresolved even if a later token is valid: native
    // whole-file error recovery is outside this metadata loader's contract.
    supported.then_some(raw)
}

pub fn load_resistance_compliance(dir: &Path) -> std::collections::BTreeMap<String, ResistanceComplianceModifier> {
    let mut out = std::collections::BTreeMap::new();
    for file in text_files(dir) {
        let Ok(text) = pdx::read_text(&file) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let (Some(id), Some(block)) = (item.key, item.value.as_block()) else { continue };
            let kind = block.get_str("type").map(|s| match s {
                "state_resistance_modifier" => ResistanceComplianceKind::StateResistance,
                "core_resistance_modifier" => ResistanceComplianceKind::CoreResistance,
                "state_compliance_modifier" => ResistanceComplianceKind::StateCompliance,
                "core_compliance_modifier" => ResistanceComplianceKind::CoreCompliance,
                other => ResistanceComplianceKind::Other(other.to_owned()),
            });
            let threshold_raw = threshold_scalar(block, "threshold");
            let margin_raw = threshold_scalar(block, "margin");
            out.insert(
                id.to_owned(),
                ResistanceComplianceModifier {
                    id: id.to_owned(),
                    kind,
                    threshold: threshold_raw.map(|raw| raw as f64 / 100_000.0),
                    margin: margin_raw.map(|raw| raw as f64 / 100_000.0),
                    threshold_raw,
                    margin_raw,
                    is_dynamic: block.get_str("is_dynamic") == Some("yes"),
                    visible: script_field(block, "visible"),
                    enabled: script_field(block, "enabled"),
                    on_enable: script_field(block, "on_enable"),
                    on_disable: script_field(block, "on_disable"),
                    state_modifier: script_field(block, "state_modifier"),
                    script: owned_script(block),
                },
            );
        }
    }
    out
}

/// The `core_compliance_modifier` thresholds (`compliance_15` … `compliance_80`). Other modifier
/// types and their effects are not read here.
pub fn load_core_compliance(dir: &Path) -> std::collections::BTreeMap<String, f32> {
    load_resistance_compliance(dir)
        .into_iter()
        .filter_map(|(id, definition)| {
            (definition.kind == Some(ResistanceComplianceKind::CoreCompliance))
                .then_some(definition.threshold_raw)
                .flatten()
                .map(|raw| (id, aoww_types::cast::f64_to_f32(raw as f64 / 100_000.0)))
        })
        .collect()
}

pub fn load(dir: &Path) -> OccupationLaws {
    let mut out = OccupationLaws::default();
    let mut default_id = None;
    let mut appended = Vec::new();
    for path in text_files(dir) {
        let Ok(src) = pdx::read_text(&path) else { continue };
        let (root, _) = pdx::parse(&src);
        for item in &root.items {
            let (Some(id), Some(law)) = (item.key, item.value.as_block()) else { continue };
            // Reproduce the old visibility filter only to preserve its numeric
            // namespace and legacy helper behavior. All definitions are retained.
            let visible = law.get_block("visible");
            let government = visible.and_then(|v| if v.items.len() == 1 { v.get_str("has_government").map(str::to_owned) } else { None });
            // A conditional `if` inside `visible` only adds a restriction
            // when its limit holds. The base `no_garrison` law uses this to
            // hide itself for one DLC country, but remains available to
            // everyone else. Do not drop the entire law at load time.
            let conditional_only = visible.is_some_and(|v| !v.items.is_empty() && v.items.iter().all(|item| item.key == Some("if")));
            let legacy_visible = visible.is_none() || government.is_some() || conditional_only;
            let state = law.get_block("state_modifier");
            let def = OccupationLaw {
                id: id.to_owned(),
                script: owned_script(law),
                visible: script_field(law, "visible"),
                available: script_field(law, "available"),
                state_modifier: script_field(law, "state_modifier"),
                suppressed_state_modifier: script_field(law, "suppressed_state_modifier"),
                fallback_law: law.get_str("fallback_law").map(str::to_owned),
                default_law: law.get_str("default_law") == Some("yes"),
                main_fallback_law: law.get_str("main_fallback_law") == Some("yes"),
                missing_garrison_law: law.get_str("missing_garrison_law") == Some("yes"),
                legacy_visible,
                icon: aoww_types::cast::to_u16(law.get_i64("icon").unwrap_or(1).clamp(1, i64::from(u16::MAX))),
                order: aoww_types::cast::wrap_i64_to_i32(law.get_i64("gui_order").unwrap_or(0)),
                government,
                compliance_gain: aoww_types::cast::f64_to_f32(state.and_then(|s| s.get_f64("compliance_gain")).unwrap_or(0.0)),
                resistance_target: aoww_types::cast::f64_to_f32(state.and_then(|s| s.get_f64("resistance_target")).unwrap_or(0.0)),
                required_garrison_factor: aoww_types::cast::f64_to_f32(
                    state.and_then(|s| s.get_f64("required_garrison_factor")).unwrap_or(0.0),
                ),
                resistance_damage_to_garrison: aoww_types::cast::f64_to_f32(
                    state.and_then(|s| s.get_f64("resistance_damage_to_garrison")).unwrap_or(0.0),
                ),
                local_factories: aoww_types::cast::f64_to_f32(state.and_then(|s| s.get_f64("local_factories")).unwrap_or(0.0)),
                local_resources: aoww_types::cast::f64_to_f32(state.and_then(|s| s.get_f64("local_resources")).unwrap_or(0.0)),
                no_compliance_gain: state.and_then(|s| s.get_str("no_compliance_gain")) == Some("1"),
                enemy_intel_network_gain_factor_over_occupied_tag: aoww_types::cast::f64_to_f32(
                    state.and_then(|s| s.get_f64("enemy_intel_network_gain_factor_over_occupied_tag")).unwrap_or(0.0),
                ),
                enemy_operative_detection_chance_over_occupied_tag: aoww_types::cast::f64_to_f32(
                    state.and_then(|s| s.get_f64("enemy_operative_detection_chance_over_occupied_tag")).unwrap_or(0.0),
                ),
            };
            // Preserve the old default and stable order in the old numeric namespace.
            if legacy_visible {
                if def.default_law {
                    default_id = Some(id.to_owned());
                }
                out.laws.push(def);
            } else {
                appended.push(def);
            }
        }
    }
    out.laws.sort_by_key(|law| law.order);
    // New definitions keep sorted-file/source order; GUI order is a separate concern.
    out.laws.extend(appended);
    if let Some(id) = default_id {
        out.default = aoww_types::cast::to_u16(out.laws.iter().position(|law| law.id == id).unwrap_or(0));
    }
    out
}

#[cfg(test)]
#[path = "occupation_laws_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "occupation_threshold_definition_tests.rs"]
mod threshold_definition_tests;
