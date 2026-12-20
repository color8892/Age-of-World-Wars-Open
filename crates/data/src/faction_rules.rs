//! Native faction rule definitions and template defaults; no AI rule selection.
use crate::pdx::{self, Script};
use std::{collections::BTreeMap, path::Path};
#[derive(Clone, Debug, Default)]
pub struct FactionRuleDef {
    pub kind: String,
    pub dismiss: Option<Script>,
    pub joining: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub can_remove: Option<Script>,
    /// Native peace_conference_rules references; activation bypasses modifier enable.
    pub peace_action_modifiers: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct FactionRulesData {
    pub rules: BTreeMap<String, FactionRuleDef>,
    pub templates: BTreeMap<String, Vec<String>>,
    /// Rule -> mutually exclusive rule group.
    pub groups: BTreeMap<String, String>,
}
pub fn load(dir: &Path) -> Result<FactionRulesData, String> {
    let mut result = FactionRulesData::default();
    for (relative, kind) in [("common/factions/rules", 0), ("common/factions/rules/groups", 1), ("common/factions/templates", 2)] {
        let path = dir.join(relative);
        if !path.exists() {
            continue;
        }
        let mut files = std::fs::read_dir(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        files.retain(|p| p.extension().is_some_and(|e| e == "txt"));
        files.sort();
        for file in files {
            let text = pdx::read_text(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let (root, warnings) = pdx::parse(&text);
            if !warnings.is_empty() {
                return Err(format!("{}: malformed faction rules", file.display()));
            }
            let constants = Default::default();
            for item in &root.items {
                let (Some(id), Some(block)) = (item.key, item.value.as_block()) else { continue };
                let script = |key| block.get_block(key).map(|b| Script::from_block(b, &constants));
                let names = |key| {
                    block
                        .get_block(key)
                        .map(|b| b.values().filter_map(|v| v.as_str().map(str::to_owned)).collect::<Vec<_>>())
                        .unwrap_or_default()
                };
                match kind {
                    0 => {
                        let references: Vec<_> = block.items.iter().filter(|i| i.key == Some("peace_action_modifiers")).collect();
                        if references.len() > 1 {
                            return Err(format!("duplicate peace_action_modifiers in faction rule {id}"));
                        }
                        let peace_action_modifiers = references
                            .first()
                            .map(|item| {
                                if item.op != pdx::Op::Eq {
                                    return Err(format!("invalid peace references for {id}"));
                                }
                                peace_references(&item.value, id)
                            })
                            .transpose()?
                            .unwrap_or_default();
                        if !peace_action_modifiers.is_empty() && block.get_str("type") != Some("peace_conference_rules") {
                            return Err(format!("peace references outside peace_conference_rules in {id}"));
                        }
                        result.rules.insert(
                            id.into(),
                            FactionRuleDef {
                                peace_action_modifiers,
                                kind: block.get_str("type").unwrap_or("").into(),
                                dismiss: script("dismiss_member_trigger"),
                                joining: script("trigger"),
                                visible: script("visible"),
                                available: script("available"),
                                can_remove: script("can_remove"),
                            },
                        );
                    }
                    1 => {
                        for rule in names("rules") {
                            result.groups.insert(rule, id.into());
                        }
                    }
                    _ => {
                        let defaults = names("default_rules");
                        result.templates.insert(id.into(), defaults.clone());
                        if let Some(name) = block.get_str("name") {
                            result.templates.insert(name.into(), defaults);
                        }
                    }
                }
            }
        }
    }
    Ok(result)
}

// Preserve unknown reference identities for the consumer to resolve, rather than dropping them.
fn peace_references(value: &pdx::Value<'_>, id: &str) -> Result<Vec<String>, String> {
    let values = match value {
        pdx::Value::Scalar(s) | pdx::Value::Quoted(s) => vec![*s],
        pdx::Value::Block(block) => block
            .items
            .iter()
            .map(|item| {
                if item.key.is_some() || item.op != pdx::Op::None {
                    return Err(format!("invalid peace reference list in {id}"));
                }
                item.value.as_str().ok_or_else(|| format!("invalid peace reference in {id}"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(format!("invalid peace references in {id}")),
    };
    let mut seen = std::collections::BTreeSet::new();
    if values.is_empty() || values.iter().any(|v| v.is_empty() || !seen.insert(*v)) {
        return Err(format!("empty or duplicate peace reference in {id}"));
    }
    Ok(values.into_iter().map(str::to_owned).collect())
}
