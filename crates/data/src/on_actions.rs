//! Loads `common/on_actions/*.txt` action hooks:
//! e.g. on_startup, on_declare_war, on_capitulation, on_annex, etc.

use crate::pdx::{self, Block, Script, ScriptValue};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct OnActionDef {
    pub effects: Vec<Script>,
    /// `events = { X }` plus direct `country_event`/`news_event` keys. Each entry
    /// keeps its own delay fields; the definition decides news versus country.
    pub events: Vec<ScriptValue>,
    /// Direct `state_event` keys: FROM is the state, the recipient comes from
    /// `trigger_for` (delivered by `World::fire_state_on_action`).
    pub state_events: Vec<ScriptValue>,
    /// Direct `unit_leader_event` keys: delivered to the leader's owner country.
    pub leader_events: Vec<ScriptValue>,
    /// `random_events = { weight = id ... }`: exactly one entry wins per
    /// firing, weights are relative chances, and the vanilla `17000 = 0`
    /// idiom reserves a chance that nothing fires at all.
    pub random_events: Vec<(u32, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct OnActionsData {
    pub actions: HashMap<String, OnActionDef>,
}

impl OnActionsData {
    pub fn get(&self, name: &str) -> Option<&OnActionDef> {
        if name.is_ascii() && !name.bytes().any(|b| b.is_ascii_uppercase()) {
            self.actions.get(name)
        } else {
            self.actions.get(&name.to_lowercase())
        }
    }

    /// Look up an already-lowercase on-action name without allocating.
    pub fn get_lower(&self, name: &str) -> Option<&OnActionDef> {
        debug_assert!(name.bytes().all(|b| !b.is_ascii_uppercase()));
        self.actions.get(name)
    }
}

pub fn load(game_dir: &Path) -> OnActionsData {
    let mut data = OnActionsData::default();
    let dir = game_dir.join("common/on_actions");
    let Ok(entries) = std::fs::read_dir(dir) else { return data };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|ext| ext == "txt")).collect();
    paths.sort();

    for p in paths {
        let Ok(text) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&text);
        append_root(&mut data, &root);
    }
    data
}

fn append_root(data: &mut OnActionsData, root: &Block<'_>) {
    let consts = HashMap::new();
    let mut blocks: Vec<&Block> = root.get_all("on_actions").filter_map(|v| v.as_block()).collect();
    if blocks.is_empty() {
        blocks.push(root);
    }
    for blk in blocks {
        for item in &blk.items {
            let Some(name) = item.key else { continue };
            let Some(body) = item.value.as_block() else { continue };
            let parsed = Script::from_block(body, &consts);
            let entry = data.actions.entry(name.to_lowercase()).or_default();
            for eff in &parsed.items {
                if eff.key.as_deref() == Some("effect")
                    && let ScriptValue::Block(effects) = &eff.value
                {
                    entry.effects.push(effects.clone());
                }
                if eff.key.as_deref() == Some("events")
                    && let ScriptValue::Block(list) = &eff.value
                {
                    entry.events.extend(list.items.iter().map(|i| i.value.clone()));
                }
                match eff.key.as_deref() {
                    Some("country_event" | "news_event") => entry.events.push(eff.value.clone()),
                    Some("state_event") => entry.state_events.push(eff.value.clone()),
                    Some("unit_leader_event") => entry.leader_events.push(eff.value.clone()),
                    Some("random_events") => {
                        if let ScriptValue::Block(list) = &eff.value {
                            for item in &list.items {
                                let Some(weight) = item.key.as_deref().and_then(|k| k.parse::<u32>().ok()) else { continue };
                                let id = match &item.value {
                                    ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => s.clone(),
                                    ScriptValue::Block(b) => b.get_str("id").map(str::to_owned).unwrap_or_default(),
                                };
                                entry.random_events.push((weight, id));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "on_actions_unit_tests.rs"]
mod tests;
