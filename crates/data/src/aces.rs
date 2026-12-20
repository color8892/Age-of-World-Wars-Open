//! Air ace kinds (`common/aces`): for which plane types, how likely, and what each adds.
use crate::pdx;
use aoww_types::cast;
use std::path::Path;

/// One ace kind (`fighter_good`, `bomber_genius`, ...).
#[derive(Clone, Debug, Default)]
pub struct AceKind {
    pub tag: String,
    /// The plane types it flies (`fighter`, `cas`, `strategic_bomber`, ...).
    pub types: Vec<String>,
    /// Its weight when a new ace of these types is made.
    pub chance: f32,
    /// What it adds to its wing (`air_attack_factor`, ...).
    pub effect: Vec<(String, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct AceData {
    pub kinds: Vec<AceKind>,
}

impl AceData {
    pub fn kind(&self, tag: &str) -> Option<&AceKind> {
        self.kinds.iter().find(|k| k.tag == tag)
    }
}

pub fn load(game_dir: &Path) -> AceData {
    let Ok(rd) = std::fs::read_dir(game_dir.join("common/aces")) else { return AceData::default() };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    files.sort();
    let texts: Vec<String> = files.iter().filter_map(|p| pdx::read_text(p).ok()).collect();
    from_texts(&texts)
}

/// Later definitions of a tag replace earlier ones (as the file's header says).
pub fn from_texts(texts: &[String]) -> AceData {
    let mut data = AceData::default();
    for src in texts {
        let (root, _) = pdx::parse(src);
        let Some(mods) = root.get_block("modifiers") else { continue };
        for item in &mods.items {
            let (Some(tag), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let types = match b.get("type") {
                Some(v) => match v.as_block() {
                    Some(list) => list.values().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
                    None => v.as_str().map(|s| vec![s.to_owned()]).unwrap_or_default(),
                },
                None => Vec::new(),
            };
            let effect = b
                .get_block("effect")
                .map(|e| e.items.iter().filter_map(|i| Some((i.key?.to_owned(), cast::f64_to_f32(i.value.as_f64()?)))).collect())
                .unwrap_or_default();
            let kind = AceKind { tag: tag.to_owned(), types, chance: cast::f64_to_f32(b.get_f64("chance").unwrap_or(0.0)), effect };
            data.kinds.retain(|k| k.tag != kind.tag);
            data.kinds.push(kind);
        }
    }
    data
}

#[cfg(test)]
#[path = "aces_unit_tests.rs"]
mod tests;
