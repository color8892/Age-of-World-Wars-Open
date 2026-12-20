//! Loads `common/doctrines/` grand doctrines and tracks.
//! Doctrine nodes contribute flat modifier maps when unlocked.
use aoww_types::cast;

use crate::pdx;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// One doctrine node (grand doctrine or sub-doctrine node).
#[derive(Debug, Clone, Default)]
pub struct DoctrineNode {
    pub tactics: Vec<String>,
    pub id: String,
    /// Top-level folder this belongs to: land, air, naval, special_forces.
    pub folder: String,
    /// Modifiers granted when this node is active.
    pub modifiers: BTreeMap<String, f32>,
    /// Preserve top-level and explicit modifier blocks separately. Their raw
    /// source identity must survive before country aggregation is evaluated.
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: Vec<crate::modifiers::FixedModifiers>,
    /// Sub-unit / category modifiers granted when this node is active.
    pub sub_unit_modifiers: BTreeMap<String, crate::units_data::SubUnitModifier>,
    /// XP cost to unlock.
    pub xp_cost: i32,
    /// XP type: army, air, navy.
    pub xp_type: String,
    /// Localisation key of the node's name.
    pub name_key: String,
    /// Sprite of the node's icon, if defined.
    pub icon: Option<String>,
    pub tracks: Vec<String>,
    pub track: String,
    /// Subdoctrines may belong to several tracks; `track` retains the first
    /// value for callers that display one track.
    pub sub_tracks: Vec<String>,
    pub allow_in_multiple_tracks: bool,
    /// Replaces all track-level unit mastery matching when present.
    pub mastery: Option<MasteryRule>,
    pub rewards: Vec<DoctrineReward>,
    pub milestones: Vec<DoctrineReward>,
    pub available: Option<pdx::Script>,
    pub ai_will_do: Option<pdx::Script>,
    pub effect: Option<pdx::Script>,
    pub xor: Vec<String>,
}

impl DoctrineNode {
    pub fn supports_track(&self, track: &str) -> bool {
        self.track == track || self.sub_tracks.iter().any(|t| t == track)
    }
}

/// Unit sources specified by `tracks/_documentation.md`; the selectors are
/// alternatives, so a matching battalion contributes only once.
#[derive(Debug, Clone)]
pub struct MasteryRule {
    pub multiplier: f64,
    pub sub_units: Vec<String>,
    pub categories: Vec<String>,
    pub equipment: Vec<String>,
}

impl Default for MasteryRule {
    fn default() -> Self {
        Self { multiplier: 1.0, sub_units: Vec::new(), categories: Vec::new(), equipment: Vec::new() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DoctrineTrack {
    pub id: String,
    pub active: Option<pdx::Script>,
    pub mastery: Option<MasteryRule>,
}

#[derive(Debug, Clone, Default)]
pub struct DoctrineReward {
    pub tactics: Vec<String>,
    pub mastery: u32,
    pub modifiers: BTreeMap<String, f32>,
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: Vec<crate::modifiers::FixedModifiers>,
    pub sub_unit_modifiers: BTreeMap<String, crate::units_data::SubUnitModifier>,
    pub effect: Option<pdx::Script>,
}

#[derive(Debug, Default, Clone)]
pub struct DoctrineData {
    pub nodes: BTreeMap<String, DoctrineNode>,
    pub tracks: HashMap<String, DoctrineTrack>,
    /// Dynamic sources retain their variable expressions and enable trigger.
    /// Only definitions containing a doctrine mastery key are included.
    pub dynamic_mastery_modifiers: BTreeMap<String, pdx::Script>,
}

impl DoctrineData {
    /// Generated names are determined by the installed folder/node/track IDs.
    /// Other suffix-shaped strings do not become supported country modifiers.
    pub fn supports_mastery_gain_modifier(&self, key: &str) -> bool {
        if let Some(id) = key.strip_suffix("_track_mastery_gain_factor") {
            self.tracks.contains_key(id) || self.nodes.values().any(|n| n.folder == id)
        } else if let Some(id) = key.strip_suffix("_mastery_gain_factor") {
            self.nodes.contains_key(id) || self.nodes.values().any(|n| n.folder == id)
        } else {
            false
        }
    }

    /// Aggregate modifiers for a set of unlocked doctrine node ids.
    pub fn aggregate_modifiers(&self, unlocked: &[String]) -> HashMap<String, f32> {
        let mut out: HashMap<String, f32> = HashMap::new();
        for id in unlocked {
            if let Some(node) = self.nodes.get(id.as_str()) {
                for (k, v) in &node.modifiers {
                    *out.entry(k.clone()).or_default() += v;
                }
            }
        }
        out
    }
}

pub fn load(dir: &Path) -> DoctrineData {
    let mut data = DoctrineData::default();
    load_dir(dir, &mut data);
    if let Some(common) = dir.parent() {
        let directory = common.join("dynamic_modifiers");
        if let Ok(entries) = std::fs::read_dir(directory) {
            let mut files: Vec<_> =
                entries.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|x| x.to_str()) == Some("txt")).collect();
            files.sort();
            for path in files {
                if let Ok(text) = pdx::read_text(&path) {
                    let (block, _) = pdx::parse(&text);
                    for item in &block.items {
                        if let (Some(id), Some(body)) = (item.key, item.value.as_block())
                            && body.items.iter().any(|i| i.key.is_some_and(|k| k.ends_with("_mastery_gain_factor")))
                        {
                            data.dynamic_mastery_modifiers.insert(id.into(), pdx::Script::from_block(body, &HashMap::new()));
                        }
                    }
                }
            }
        }
    }
    data
}

fn load_dir(dir: &Path, data: &mut DoctrineData) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            load_dir(&p, data);
        } else if p.extension().and_then(|s| s.to_str()) == Some("txt")
            && let Ok(src) = pdx::read_text(&p)
        {
            let (block, _) = pdx::parse(&src);
            parse_nodes(&block, data);
        }
    }
}

fn parse_nodes(block: &crate::pdx::Block, data: &mut DoctrineData) {
    let raw_constants = crate::modifiers::FixedModifiers::constants_from_block(block);
    for item in &block.items {
        let Some(name) = item.key else { continue };
        let Some(b) = item.value.as_block() else { continue };

        // Skip non-doctrine blocks (folders, tracks, etc.)
        // Doctrine nodes have either `folder =` or `xp_cost =`
        let has_folder = b.get("folder").is_some();
        let has_xp = b.get("xp_cost").is_some();
        if !has_folder && !has_xp {
            if b.get_block("mastery").is_some() {
                data.tracks.insert(
                    name.to_owned(),
                    DoctrineTrack {
                        id: name.to_owned(),
                        active: b.get_block("active").map(|b| pdx::Script::from_block(b, &HashMap::new())),
                        mastery: b.get_block("mastery").map(parse_mastery),
                    },
                );
            }
            continue;
        }

        let mut node = DoctrineNode {
            id: name.to_string(),
            tactics: b.get_all("enable_tactic").filter_map(|v| v.as_str().map(str::to_owned)).collect(),
            ..Default::default()
        };
        node.ideology_acceptance.push(crate::modifiers::FixedModifiers::native_from_block(b, &raw_constants));
        if let Some(modifiers) = b.get_block("modifiers") {
            node.ideology_acceptance.push(crate::modifiers::FixedModifiers::native_from_block(modifiers, &raw_constants));
        }

        if let Some(v) = b.get("folder")
            && let Some(s) = v.as_str()
        {
            node.folder = s.to_string();
        }
        if let Some(v) = b.get("xp_cost")
            && let Some(i) = v.as_i64()
        {
            node.xp_cost = cast::wrap_i64_to_i32(i);
        }
        if let Some(v) = b.get("xp_type")
            && let Some(s) = v.as_str()
        {
            node.xp_type = s.to_string();
        }
        if let Some(s) = b.get("name").and_then(|v| v.as_str()) {
            node.name_key = s.to_string();
        }
        if let Some(s) = b.get("icon").and_then(|v| v.as_str()) {
            node.icon = Some(s.to_string());
        }
        node.sub_tracks = string_list(b, "track");
        node.track = node.sub_tracks.first().cloned().unwrap_or_default();
        node.allow_in_multiple_tracks = b.get_str("allow_in_multiple_tracks") == Some("yes");
        node.mastery = b.get_block("mastery").map(parse_mastery);
        if let Some(tracks) = b.get_block("tracks") {
            node.tracks = tracks.items.iter().filter_map(|i| i.value.as_str().map(str::to_owned)).collect();
        }
        node.available = b.get_block("available").map(|b| pdx::Script::from_block(b, &HashMap::new()));
        node.ai_will_do = b.get_block("ai_will_do").map(|b| pdx::Script::from_block(b, &HashMap::new()));
        node.effect = b.get_block("effect").map(|b| pdx::Script::from_block(b, &HashMap::new()));
        if let Some(list) = b.get_block("xor") {
            node.xor = list.items.iter().filter_map(|i| i.value.as_str().map(str::to_owned)).collect();
        }
        for (key, out) in [("rewards", &mut node.rewards), ("milestones", &mut node.milestones)] {
            if let Some(list) = b.get_block(key) {
                for reward in &list.items {
                    if let Some(rb) = reward.value.as_block() {
                        let mut r = DoctrineReward {
                            tactics: rb.get_all("enable_tactic").filter_map(|v| v.as_str().map(str::to_owned)).collect(),
                            // NDoctrines.DEFAULT_REWARD_MASTERY in the shipped data.
                            mastery: cast::f64_to_u32(
                                (rb.get("mastery").and_then(|v| v.as_f64()).unwrap_or(100.0) * 1000.0).round().max(1.0),
                            ),
                            effect: rb.get_block("effect").map(|b| pdx::Script::from_block(b, &HashMap::new())),
                            ..Default::default()
                        };
                        r.ideology_acceptance.push(crate::modifiers::FixedModifiers::native_from_block(rb, &raw_constants));
                        if let Some(modifiers) = rb.get_block("modifiers") {
                            r.ideology_acceptance.push(crate::modifiers::FixedModifiers::native_from_block(modifiers, &raw_constants));
                        }
                        collect_modifiers(rb, &["mastery"], &mut r.modifiers);
                        if let Some(mods) = rb.get_block("modifiers") {
                            collect_modifiers(mods, &[], &mut r.modifiers);
                        }
                        collect_sub_unit_modifiers(rb, &mut r.sub_unit_modifiers);
                        out.push(r);
                    }
                }
            }
        }

        // Collect all flat key=numeric pairs as modifiers (skip known structural keys).
        const SKIP: &[&str] = &[
            "folder",
            "xp_cost",
            "xp_type",
            "name",
            "description",
            "icon",
            "available",
            "ai_will_do",
            "tracks",
            "milestones",
            "effect",
            "max_track_rows",
            "max_track_columns",
        ];
        collect_modifiers(b, SKIP, &mut node.modifiers);

        // The documented explicit country-modifier block is equivalent to
        // top-level modifiers. Milestone rewards require separate unlocks;
        // choosing the grand doctrine must not grant them automatically.
        if let Some(mods) = b.get_block("modifiers") {
            collect_modifiers(mods, &[], &mut node.modifiers);
        }

        // Collect sub-unit and category modifiers (including those inside rewards)
        collect_sub_unit_modifiers(b, &mut node.sub_unit_modifiers);

        data.nodes.insert(name.to_string(), node);
    }
}

fn string_list(block: &crate::pdx::Block, key: &str) -> Vec<String> {
    if let Some(value) = block.get_str(key) {
        return vec![value.to_owned()];
    }
    let mut out: Vec<_> = block.get_block(key).into_iter().flat_map(|b| b.values()).filter_map(|v| v.as_str().map(str::to_owned)).collect();
    out.sort();
    out.dedup();
    out
}

fn parse_mastery(block: &crate::pdx::Block) -> MasteryRule {
    MasteryRule {
        multiplier: block.get_f64("multiplier").unwrap_or(1.0),
        sub_units: string_list(block, "sub_units"),
        categories: string_list(block, "categories"),
        equipment: string_list(block, "equipment"),
    }
}

fn collect_sub_unit_modifiers(b: &crate::pdx::Block, out: &mut BTreeMap<String, crate::units_data::SubUnitModifier>) {
    for item in &b.items {
        let Some(k) = item.key else { continue };
        if matches!(k, "rewards" | "milestones" | "effect" | "available" | "mastery" | "ai_will_do") {
            continue;
        }
        if let Some(sub_b) = item.value.as_block() {
            if let Some(m) = crate::units_data::parse_sub_unit_modifier(sub_b) {
                out.entry(k.to_string()).or_default().add(&m);
            }
            crate::units_data::collect_battalion_mults(k, sub_b, out);
        }
    }
}

fn collect_modifiers(b: &crate::pdx::Block, skip: &[&str], out: &mut BTreeMap<String, f32>) {
    for item in &b.items {
        let Some(k) = item.key else { continue };
        if skip.contains(&k) {
            continue;
        }
        if let Some(f) = item.value.as_f64() {
            *out.entry(k.to_string()).or_default() += cast::f64_to_f32(f);
        }
    }
}

#[cfg(test)]
#[path = "doctrines_unit_tests.rs"]
mod tests;
