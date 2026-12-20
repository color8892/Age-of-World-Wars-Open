//! Data-backed peace conference costs and turn distribution (vanilla 1.19.3).
use crate::pdx::{self, Script};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Native metadata; unknown action tokens and trigger predicates remain intact.
#[derive(Debug, Clone)]
pub struct PeaceCostModifier {
    pub actions: Vec<String>,
    pub category: Option<String>,
    pub faction: bool,
    pub enable: Option<Script>,
    pub multiplier: f64,
}
#[derive(Debug, Clone)]
pub struct PeaceRules {
    pub values: BTreeMap<String, f64>,
    pub modifiers: BTreeMap<String, f64>,
    pub cost_modifiers: BTreeMap<String, PeaceCostModifier>,
    pub distribution: Vec<f64>,
    pub refunds: Vec<f64>,
}
impl Default for PeaceRules {
    fn default() -> Self {
        // Synthetic worlds use the installed version's documented defaults; real worlds load their files.
        let mut values = BTreeMap::new();
        for (k, v) in [
            ("STATE_VALUE_BASE", 10.),
            ("STATE_VALUE_BUILDING_SLOTS_MULT", 4.),
            ("STATE_VALUE_MANPOWER_FACTOR", 0.1),
            ("PEACE_SCORE_SCALE_FACTOR", 1.35),
            ("PEACE_SCORE_MINOR_BOOST_FRACTION", 0.05),
            ("PEACE_COST_FACTOR_UNCONTESTED_BID_MIN", 1.15),
            ("PEACE_COST_FACTOR_UNCONTESTED_BID_MAX", 1.60),
            ("PEACE_COST_FACTOR_UNCONTESTED_BID_STEP", 0.15),
            ("PEACE_COST_FACTOR_UNCONTESTED_MAX", 15.),
            ("PEACE_COST_FACTOR_CONTESTED_BID", 1.2),
            ("PEACE_COST_FACTOR_CONTESTED_MAX", 15.),
            ("PEACE_ACTION_MAX_COST", 9999.),
            ("BASE_PEACE_PUPPET_FACTOR", 100.),
            ("BASE_PEACE_LIBERATE_FACTOR", 100.),
            ("WAR_SCORE_LOSSES_RATIO", 0.5),
            ("WAR_SCORE_LAND_DAMAGE_FACTOR", 0.1),
            ("WAR_SCORE_LAND_IC_LOSS_FACTOR", 0.08),
            ("WAR_SCORE_PROVINCE_FACTOR", 4.),
            ("WAR_SCORE_AIR_IC_LOSS_FACTOR", 0.08),
            ("WAR_SCORE_STRATEGIC_BOMBING_FACTOR", 0.02),
            ("WAR_SCORE_STRAT_BOMBING_DECAY_PER_CIVILIAN_FACTORY", 0.10),
            ("WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR", 0.004),
            ("WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR", 0.05),
            ("WAR_SCORE_GAIN_FOR_SUNK_CONVOY", 0.05),
            ("WAR_SCORE_LEND_LEASE_GIVEN_IC_FACTOR", 0.003),
            ("WAR_SCORE_LEND_LEASE_RECEIVED_IC_FACTOR", 0.002),
            ("WAR_SCORE_LEND_LEASE_GIVEN_FUEL_FACTOR", 0.003),
            ("WAR_SCORE_LEND_LEASE_RECEIVED_FUEL_FACTOR", 0.002),
            ("VICTORY_POINT_WORTH_FACTOR_WARSCORE", 0.2),
            ("PROVINCE_WORTH_FROM_STATE_VALUE_FACTOR_WARSCORE", 0.2),
        ] {
            values.insert(k.into(), v);
        }
        Self {
            values,
            modifiers: BTreeMap::new(),
            cost_modifiers: BTreeMap::new(),
            distribution: vec![0.2; 5],
            refunds: vec![1., 0.92, 0.84, 0.76],
        }
    }
}
impl PeaceRules {
    pub fn value(&self, key: &str) -> f64 {
        self.values.get(key).copied().unwrap_or(0.)
    }
    pub fn load(root: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(root.join("common/defines/00_defines.lua")).map_err(|e| e.to_string())?;
        let mut rules = Self::default();
        let required: Vec<String> = rules.values.keys().cloned().collect();
        rules.values.clear();
        rules.distribution.clear();
        rules.refunds.clear();
        for line in text.lines() {
            let line = line.split("--").next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim().trim_end_matches(',');
            if value.starts_with('{') && (key == "PEACE_SCORE_DISTRIBUTION" || key == "PEACE_CONTEST_REFUND_FACTOR") {
                let list = value
                    .trim_matches(|c| c == '{' || c == '}' || c == ' ')
                    .split(',')
                    .map(|x| x.trim().parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                if key == "PEACE_SCORE_DISTRIBUTION" {
                    rules.distribution = list;
                } else {
                    rules.refunds = list;
                }
            } else if let Ok(v) = value.parse::<f64>() {
                rules.values.insert(key.into(), v);
            }
        }
        for key in required {
            let value = rules.values.get(&key).ok_or_else(|| format!("missing required peace define {key}"))?;
            if !value.is_finite() || *value <= 0.0 {
                return Err(format!("invalid peace define {key}"));
            }
        }
        if rules.distribution.is_empty()
            || rules.refunds.is_empty()
            || rules.distribution.iter().any(|v| !v.is_finite() || *v < 0.0)
            || rules.refunds.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0)
        {
            return Err("invalid peace turn rules".into());
        }
        if (rules.distribution.iter().sum::<f64>() - 1.0).abs() > 0.000001 {
            return Err("peace distribution must sum to one".into());
        }
        rules.load_cost_modifiers(&root.join("common/peace_conference/cost_modifiers"))?;
        for key in [
            "generic_is_core",
            "generic_is_core_of_puppet",
            "generic_is_not_losers_core",
            "generic_has_claim",
            "generic_occupies_state",
            "fascism_take_state",
            "fascism_puppet",
            "fascism_liberate",
            "communism_take_state",
            "communism_puppet",
            "communism_liberate",
            "democracy_take_state",
            "democracy_puppet",
            "democracy_liberate",
        ] {
            if !rules.modifiers.contains_key(key) {
                return Err(format!("missing required generic peace modifier {key}"));
            }
        }
        Ok(rules)
    }
    fn load_cost_modifiers(&mut self, dir: &Path) -> Result<(), String> {
        let mut files = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        files.retain(|p| p.extension().is_some_and(|e| e == "txt"));
        files.sort();
        for file in files {
            let source = pdx::read_text(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let (tree, warnings) = pdx::parse(&source);
            let root = match tree.items.as_slice() {
                [root] if warnings.is_empty() && root.key == Some("peace_action_modifiers") && root.op == pdx::Op::Eq => root,
                _ => return Err(format!("{}: malformed peace_action_modifiers", file.display())),
            };
            let pdx::Value::Block(block) = &root.value else {
                return Err(format!("{}: peace_action_modifiers must be a block", file.display()));
            };
            for item in &block.items {
                let Some(id) = item.key.filter(|id| !id.is_empty()) else {
                    return Err(format!("{}: missing peace modifier identity", file.display()));
                };
                let pdx::Value::Block(b) = &item.value else {
                    return Err(format!("invalid peace modifier {id}"));
                };
                if item.op != pdx::Op::Eq {
                    return Err(format!("invalid peace modifier {id}"));
                }
                let mut fields = BTreeSet::new();
                for field in &b.items {
                    let Some(key) = field.key else {
                        return Err(format!("unnamed field in peace modifier {id}"));
                    };
                    if !fields.insert(key)
                        || field.op != pdx::Op::Eq
                        || !matches!(key, "peace_action_type" | "category" | "faction_modifier" | "enable" | "cost_multiplier")
                    {
                        return Err(format!("invalid or duplicate peace modifier field {id}.{key}"));
                    }
                }
                let actions = parse_action_tokens(b.get("peace_action_type").ok_or_else(|| format!("missing action for {id}"))?, id)?;
                let category = b
                    .get("category")
                    .map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned).ok_or_else(|| format!("invalid category for {id}")))
                    .transpose()?;
                let faction = match b.get("faction_modifier") {
                    None => false,
                    Some(v) => match v.as_str() {
                        Some("yes") => true,
                        Some("no") => false,
                        _ => return Err(format!("invalid faction_modifier for {id}")),
                    },
                };
                let enable = b
                    .get("enable")
                    .map(|v| match v {
                        pdx::Value::Block(b) => Ok(Script::from_block(b, &Default::default())),
                        _ => Err(format!("invalid enable for {id}")),
                    })
                    .transpose()?;
                let multiplier = b
                    .get_f64("cost_multiplier")
                    .filter(|v| v.is_finite() && *v > 0.)
                    .ok_or_else(|| format!("invalid peace multiplier {id}"))?;
                // Sorted later files replace both representations together.
                self.modifiers.insert(id.into(), multiplier);
                self.cost_modifiers.insert(id.into(), PeaceCostModifier { actions, category, faction, enable, multiplier });
            }
        }
        Ok(())
    }
}

fn parse_action_tokens(value: &pdx::Value<'_>, id: &str) -> Result<Vec<String>, String> {
    let values = match value {
        pdx::Value::Scalar(s) | pdx::Value::Quoted(s) => vec![*s],
        pdx::Value::Block(b) => b
            .items
            .iter()
            .map(|i| {
                if i.key.is_some() || i.op != pdx::Op::None {
                    return Err(format!("invalid action list for {id}"));
                }
                i.value.as_str().ok_or_else(|| format!("invalid action token for {id}"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(format!("invalid action for {id}")),
    };
    let mut seen = BTreeSet::new();
    if values.is_empty() || values.iter().any(|v| v.is_empty() || !seen.insert(*v)) {
        return Err(format!("empty or duplicate action token for {id}"));
    }
    Ok(values.into_iter().map(str::to_owned).collect())
}
#[cfg(test)]
#[path = "peace_data_unit_tests.rs"]
mod tests;
