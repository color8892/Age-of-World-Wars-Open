//! Static named canal/strait policies read from the installed map files.
use crate::pdx::Script;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Passage {
    pub name: String,
    /// None means a named CSV policy could not be resolved: fail closed.
    pub rule: Option<Script>,
}

pub fn load(game_dir: &Path) -> Result<BTreeMap<(u32, u32), Passage>, String> {
    let mut rules = BTreeMap::new();
    let policy_path = game_dir.join("map/adjacency_rules.txt");
    if policy_path.exists() {
        let text = crate::pdx::read_text(&policy_path).map_err(|e| format!("{}: {e}", policy_path.display()))?;
        let (root, warnings) = crate::pdx::parse(&text);
        if !warnings.is_empty() {
            return Err(format!("{}: malformed passage policies: {warnings:?}", policy_path.display()));
        }
        for value in root.get_all("adjacency_rule") {
            let block = value.as_block().ok_or("passage policy must be a block")?;
            let name = block.get_str("name").filter(|n| !n.is_empty()).ok_or("passage policy has no name")?;
            if rules.insert(name.to_owned(), Script::from_block(block, &Default::default())).is_some() {
                return Err(format!("duplicate passage policy: {name}"));
            }
        }
    }
    let mut passages = BTreeMap::new();
    let edges_path = game_dir.join("map/adjacencies.csv");
    if edges_path.exists() {
        let text = crate::pdx::read_text(&edges_path).map_err(|e| format!("{}: {e}", edges_path.display()))?;
        for (line_number, line) in text.lines().enumerate().skip(1) {
            if line.trim_start().starts_with('#') {
                continue;
            }
            let f: Vec<_> = line.split(';').collect();
            // The installed CSV ends with a -1 sentinel and a commented header.
            if f.first().is_some_and(|s| s.trim() == "-1") && f.get(1).is_some_and(|s| s.trim() == "-1") {
                break;
            }
            let (Some(col0), Some(col1), Some(col2), Some(col8)) = (f.first(), f.get(1), f.get(2), f.get(8)) else {
                continue;
            };
            if col8.trim().is_empty() || col2.trim() == "impassable" {
                continue;
            }
            let (Ok(a), Ok(b)) = (col0.trim().parse::<u32>(), col1.trim().parse::<u32>()) else {
                return Err(format!("{}:{}: invalid passage endpoints", edges_path.display(), line_number + 1));
            };
            let name = col8.trim().to_owned();
            let rule = rules.get(&name).cloned();
            let key = (a.min(b), a.max(b));
            if a == b || passages.get(&key).is_some_and(|p: &Passage| p.name != name) {
                return Err(format!("{}:{}: conflicting passage edge", edges_path.display(), line_number + 1));
            }
            passages.insert(key, Passage { name, rule });
        }
    }
    Ok(passages)
}

#[cfg(test)]
#[path = "sea_passage_unit_tests.rs"]
mod tests;
