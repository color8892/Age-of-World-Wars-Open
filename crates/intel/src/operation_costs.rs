//! Native operation/phase preparation equipment, refundable phases and repeat multipliers.
use aoww_script as pdx;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
#[derive(Debug, Clone, Default)]
pub struct FactoryCost {
    pub amount: u32,
    pub days: u32,
}
#[derive(Debug, Clone, Default)]
pub struct CostEquipment {
    pub equipment: BTreeMap<String, u32>,
    pub factories: Vec<FactoryCost>,
    pub return_on_complete: bool,
}
#[derive(Debug, Clone, Default)]
pub struct PhaseOption {
    pub id: String,
    pub weight: pdx::Script,
}
#[derive(Debug, Clone, Default)]
pub struct OperationCosts {
    pub equipment: CostEquipment,
    pub phases: Vec<Vec<PhaseOption>>,
    pub modifiers: Vec<String>,
    pub multiplier: Option<f64>,
}
#[derive(Debug, Clone, Default)]
pub struct OperationPhase {
    pub equipment: CostEquipment,
    pub requirements: Option<pdx::Script>,
}
#[derive(Debug, Clone)]
pub struct OperationCostRules {
    pub default_multiplier: f64,
    pub hostile_defense_factor: f64,
}
impl Default for OperationCostRules {
    fn default() -> Self {
        Self { default_multiplier: 0.15, hostile_defense_factor: 0.2 }
    }
}
impl OperationCostRules {
    pub fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Self, String> {
        let mut rules = Self::default();
        for (key, value) in [
            ("DEFAULT_OPERATION_COST_MULTIPLIER", &mut rules.default_multiplier),
            ("AGENCY_DEFENSE_EFFECT_ON_HOSTILE_ACTION_COST", &mut rules.hostile_defense_factor),
        ] {
            if let Some(raw) = sections.get("NOPERATIVES").and_then(|s| s.get(key)) {
                let parsed: f64 = raw.parse().map_err(|_| format!("numeric operation cost rule {key}"))?;
                if !parsed.is_finite() || parsed < 0.0 {
                    return Err(format!("invalid operation cost rule {key}"));
                }
                *value = parsed;
            }
        }
        Ok(rules)
    }
}
fn positive(value: Option<i64>, field: &str) -> Result<u32, String> {
    value.and_then(|v| u32::try_from(v).ok()).filter(|&n| n > 0).ok_or_else(|| format!("invalid {field}"))
}
fn equipment(body: &pdx::Block) -> Result<CostEquipment, String> {
    let mut result = CostEquipment { return_on_complete: body.get_str("return_on_complete") == Some("yes"), ..Default::default() };
    if let Some(block) = body.get_block("equipment") {
        for item in &block.items {
            let Some(id) = item.key else {
                continue;
            };
            if id == "civilian_factories" {
                let b = item.value.as_block().ok_or("factory preparation cost needs a block")?;
                result.factories.push(FactoryCost {
                    amount: positive(b.get_i64("amount"), "positive factory amount")?,
                    days: positive(b.get_i64("days"), "positive factory days")?,
                });
            } else {
                let amount = positive(item.value.as_i64(), "positive operation equipment quantity")?;
                let quantity = result.equipment.entry(id.into()).or_default();
                *quantity = quantity.checked_add(amount).ok_or("operation equipment quantity overflow")?;
            }
        }
    }
    Ok(result)
}
pub fn read_operation(body: &pdx::Block) -> Result<OperationCosts, String> {
    let multiplier = body.get_f64("cost_multiplier");
    if !multiplier.is_none_or(|n| n.is_finite() && n >= 0.0) {
        return Err("invalid operation repeat multiplier".into());
    }
    let modifiers = body
        .get_block("cost_modifiers")
        .map(|b| b.values().map(|v| v.as_str().map(str::to_owned).ok_or_else(|| "operation cost modifier key".to_owned())).collect())
        .transpose()?
        .unwrap_or_default();
    let mut phases = Vec::new();
    for v in body.get_all("phases") {
        let block = v.as_block().ok_or("operation phase group")?;
        let mut group = Vec::with_capacity(block.items.len());
        for item in &block.items {
            let id = item.key.ok_or("operation phase id")?.to_owned();
            let weight_block = item.value.as_block().ok_or("phase weight block")?;
            group.push(PhaseOption { id, weight: pdx::Script::from_block(weight_block, &HashMap::new()) });
        }
        phases.push(group);
    }
    Ok(OperationCosts { equipment: equipment(body)?, multiplier, modifiers, phases })
}
pub fn load_phases(dir: &Path) -> Result<BTreeMap<String, OperationPhase>, String> {
    let path = dir.join("common/operation_phases");
    let mut result = BTreeMap::new();
    let entries = match std::fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(_) => return Ok(result),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry_path = entry.map_err(|e| format!("read operation phase entry in {}: {e}", path.display()))?.path();
        if entry_path.extension().is_some_and(|e| e == "txt") {
            files.push(entry_path);
        }
    }
    files.sort();
    for file in files {
        let text = pdx::read_text(&file).map_err(|e| format!("read operation phases {}: {e}", file.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed operation phases {}", file.display()));
        }
        for item in &root.items {
            let (Some(id), Some(body)) = (item.key, item.value.as_block()) else {
                continue;
            };
            result.insert(
                id.to_owned(),
                OperationPhase {
                    equipment: equipment(body)?,
                    requirements: body.get_block("requirements").map(|b| pdx::Script::from_block(b, &HashMap::new())),
                },
            );
        }
    }
    Ok(result)
}
#[cfg(test)]
#[path = "operation_costs_unit_tests.rs"]
mod tests;
