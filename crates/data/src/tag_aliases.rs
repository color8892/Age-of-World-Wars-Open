//! Country tag aliases (`common/country_tag_aliases`): a three-letter tag that stands for whichever
//! country fits, such as `SPA` = Spain while it holds the nationalist flag. Scripts use them like
//! any tag; `World::tag_index` resolves them (see docs/scripting.md#script-tag-aliases).
use crate::pdx::{self, Script};
use std::{collections::HashMap, path::Path};

/// Keys that say where to look, not what must hold; everything else is a trigger.
const RESERVED: [&str; 7] = ["original_tag", "targets", "target_array", "variable", "global_event_target", "event_target", "fallback"];

#[derive(Debug, Clone, Default)]
pub struct TagAlias {
    /// Only the country with this original tag can match.
    pub original_tag: Option<String>,
    /// `variable = TAG.name` or `variable = name`: the country the variable holds.
    pub variable: Option<String>,
    /// Used when nothing matches.
    pub fallback: Option<String>,
    /// The triggers the country must pass, with the caller as `PREV`.
    pub triggers: Script,
    /// Has a `country_score`. A tag names one country here, so any country that passes scores at
    /// least the base of 1 and the highest-score search reduces to "that country exists".
    pub scored: bool,
}

pub fn load(dir: &Path) -> HashMap<String, TagAlias> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    paths.sort();
    for path in paths {
        let Ok(text) = pdx::read_text(&path) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let (Some(tag), Some(block)) = (item.key, item.value.as_block()) else { continue };
            if tag.len() != 3 {
                continue;
            }
            let script = Script::from_block(block, &Default::default());
            let text = |key: &str| script.get_str(key).map(str::to_owned);
            let triggers = Script {
                items: script
                    .items
                    .iter()
                    .filter(|i| !RESERVED.contains(&i.key.as_deref().unwrap_or("")) && i.key.as_deref() != Some("country_score"))
                    .cloned()
                    .collect(),
            };
            // `targets`, `target_array` and event targets name other searches this does not model.
            if ["targets", "target_array", "global_event_target", "event_target"].iter().any(|k| script.get(k).is_some()) {
                continue;
            }
            out.insert(
                tag.to_owned(),
                TagAlias {
                    original_tag: text("original_tag"),
                    variable: text("variable"),
                    fallback: text("fallback"),
                    triggers,
                    scored: script.get("country_score").is_some(),
                },
            );
        }
    }
    out
}

#[cfg(test)]
#[path = "tag_aliases_unit_tests.rs"]
mod tests;
