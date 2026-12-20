//! Loads `common/ideas/*.txt` idea and law definitions.
//! Each idea has a `modifier = { }` block whose keys we map to f32 values.
use aoww_types::cast;

use crate::pdx;
use std::collections::HashMap;
use std::path::Path;

/// One source `targeted_modifier` block, retained without scalar or
/// @constant substitution. The block items themselves remain in source order;
/// `constants` preserves the source file's exact @constant tokens separately.
#[derive(Debug, Clone, Default)]
pub struct TargetedModifierSource {
    pub source_id: String,
    pub source_file: String,
    pub ordinal: u32,
    pub block: pdx::Script,
    pub constants: HashMap<String, String>,
}

/// Game-relative label for a loaded file, e.g. `common/ideas/00_x.txt`;
/// falls back to the full path when the file name is not UTF-8.
pub fn source_file_label(game_subdir: &str, path: &Path) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .map(|name| format!("{game_subdir}/{name}"))
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

impl TargetedModifierSource {
    pub fn from_block(source_id: &str, source_file: &str, ordinal: usize, block: &pdx::Block<'_>, constants: &HashMap<&str, &str>) -> Self {
        Self {
            source_id: source_id.to_owned(),
            source_file: source_file.to_owned(),
            ordinal: aoww_types::cast::to_u32(ordinal),
            block: pdx::Script::from_block(block, &HashMap::new()),
            constants: constants.iter().map(|(&key, &value)| (key.to_owned(), value.to_owned())).collect(),
        }
    }
}

/// One idea or national spirit.
#[derive(Debug, Clone, Default)]
pub struct IdeaDef {
    /// Flat modifier values, e.g. `stability_factor` → 0.05.
    pub modifiers: std::collections::BTreeMap<String, f32>,
    /// Direct ordered targeted_modifier blocks from this idea definition.
    /// Kept separately from the ordinary country modifier map.
    pub targeted_modifiers: Vec<TargetedModifierSource>,
    /// Ordinary ideology acceptance source values before float conversion.
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: crate::modifiers::FixedModifiers,
    /// Allowed only for a specific original tag, empty means any.
    pub allowed_tag: Option<String>,
    /// Category the idea belongs to (country, hidden, law, …).
    pub category: String,
    /// Cost in days to remove (-1 = permanent).
    pub removal_cost: i32,
    /// Named traits (for leaders / laws).
    pub traits: Vec<String>,
    /// Exact advisor role whose base traits were folded into this generated idea.
    /// Shared idea tokens do not identify the role selected by a later appointment.
    pub generated_advisor: Option<(String, u32)>,
    /// Icon name (`picture`): the sprite is `GFX_idea_<picture>`.
    pub picture: Option<String>,
    /// A law (its category block says `law = yes`), its political power
    /// cost, whether it is the category's default, and the conditions for
    /// having it at all (`allowed`) and for adopting it now (`available`).
    pub law: bool,
    pub cost: i32,
    /// Exact source token; absent is distinct from explicit zero.
    pub cost_source: Option<String>,
    pub ledger: Option<String>,
    pub default: bool,
    pub allowed: Option<pdx::Script>,
    pub available: Option<pdx::Script>,
    /// Source-only visibility condition; unknown remains unknown at evaluation.
    pub visible: Option<pdx::Script>,
    /// Presence/shape of selector gates, independent of legacy law behavior.
    pub spirit_condition_invalid: bool,
    /// `rule = { can_join_factions = no ... }`: what the idea allows or forbids the country while it
    /// holds it, as (rule, value). `desc` and values other than yes/no are left out.
    pub rules: Vec<(String, bool)>,
    /// Effects run when the idea is added or removed after the game has started (never for the
    /// ideas history files give), and the condition that cancels the idea (which also removes it).
    pub on_add: Option<pdx::Script>,
    pub on_remove: Option<pdx::Script>,
    pub cancel: Option<pdx::Script>,
    /// Load order (files by name, then as written), for listing laws as
    /// the game does.
    pub order: u32,
}

/// Category metadata from common/idea_tags, retained separately from idea-level cost.
#[derive(Debug, Default, Clone)]
pub struct IdeaCategorySource {
    pub kind: Option<String>,
    pub slots: Vec<String>,
    pub cost: Option<i64>,
    pub removal_cost: Option<i64>,
    pub ambiguous: bool,
}

/// All idea definitions, keyed by idea id.
#[derive(Debug, Default, Clone)]
pub struct IdeaData {
    pub ideas: HashMap<String, IdeaDef>,
    /// Loaded source metadata; absent entries are not zero-cost authorization.
    pub categories: HashMap<String, IdeaCategorySource>,
}

impl IdeaData {
    /// Aggregate modifiers for a set of idea ids into a single modifier map.
    pub fn aggregate_modifiers(&self, ids: &[String]) -> HashMap<String, f32> {
        let mut out: HashMap<String, f32> = HashMap::new();
        for id in ids {
            if let Some(idea) = self.ideas.get(id.as_str()) {
                for (k, v) in &idea.modifiers {
                    *out.entry(k.clone()).or_default() += v;
                }
            }
        }
        out
    }
}

pub fn load_category_source(dir: &Path) -> HashMap<String, IdeaCategorySource> {
    let mut categories = HashMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return categories };
    let mut files = Vec::new();
    for entry in rd {
        let Ok(entry) = entry else { return HashMap::new() };
        files.push(entry.path());
    }
    files.sort();
    for path in files {
        if path.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let Ok(src) = pdx::read_text(&path) else { return HashMap::new() };
        let (root, errors) = pdx::parse(&src);
        if !errors.is_empty() {
            return HashMap::new();
        }
        let Some(rows) = root.get_block("idea_categories") else { continue };
        for row in &rows.items {
            let (Some(name), Some(block)) = (row.key, row.value.as_block()) else { continue };
            let duplicate = categories.contains_key(name);
            categories.insert(
                name.to_owned(),
                IdeaCategorySource {
                    kind: block.get_str("type").map(str::to_owned),
                    slots: block.get_all("slot").filter_map(|v| v.as_str().map(str::to_owned)).collect(),
                    cost: block.get_str("cost").and_then(|s| s.parse::<i64>().ok()),
                    removal_cost: block.get_str("removal_cost").and_then(|s| s.parse::<i64>().ok()),
                    ambiguous: duplicate || ["type", "cost", "removal_cost"].iter().any(|key| block.get_all(key).count() > 1),
                },
            );
        }
    }
    categories
}

pub fn load(dir: &Path) -> IdeaData {
    let mut data = IdeaData::default();
    if let Some(common) = dir.parent() {
        data.categories = load_category_source(&common.join("idea_tags"));
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return data };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    files.sort();
    for p in files {
        if p.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (block, _) = pdx::parse(&src);
        let raw_constants = crate::modifiers::FixedModifiers::constants_from_block(&block);
        let source_file = source_file_label("common/ideas", &p);
        let Some(ideas_block) = block.get_block("ideas") else { continue };

        // Each child of `ideas` is a category block: country, hidden_ideas, law, etc.
        for cat_item in &ideas_block.items {
            let Some(cat_name) = cat_item.key else { continue };
            let Some(cat_block) = cat_item.value.as_block() else { continue };

            for idea_item in &cat_block.items {
                let Some(idea_name) = idea_item.key else { continue };
                let Some(idea_block) = idea_item.value.as_block() else { continue };

                let script = |key: &str| idea_block.get_block(key).map(|b| pdx::Script::from_block(b, &HashMap::new()));
                let mut def = IdeaDef {
                    category: cat_name.to_string(),
                    removal_cost: -1,
                    law: cat_block.get_str("law") == Some("yes"),
                    cost: cast::wrap_i64_to_i32(idea_block.get_i64("cost").unwrap_or(0)),
                    cost_source: if idea_block.get_all("cost").count() > 1 {
                        Some(String::new())
                    } else {
                        idea_block.get("cost").map(|value| value.as_str().unwrap_or("").to_owned())
                    },
                    ledger: if idea_block.get_all("ledger").count() > 1 { None } else { idea_block.get_str("ledger").map(str::to_owned) },
                    default: idea_block.get_str("default") == Some("yes"),
                    allowed: script("allowed"),
                    available: script("available"),
                    visible: script("visible"),
                    spirit_condition_invalid: ["visible", "allowed", "available"].iter().any(|key| {
                        let values: Vec<_> = idea_block.get_all(key).collect();
                        values.len() > 1 || values.iter().any(|v| v.as_block().is_none())
                    }),
                    on_add: script("on_add"),
                    on_remove: script("on_remove"),
                    cancel: script("cancel"),
                    ..Default::default()
                };

                def.targeted_modifiers = idea_block
                    .get_all("targeted_modifier")
                    .filter_map(|value| value.as_block())
                    .enumerate()
                    .map(|(ordinal, row)| TargetedModifierSource::from_block(idea_name, &source_file, ordinal, row, &raw_constants))
                    .collect();

                if let Some(v) = idea_block.get("removal_cost")
                    && let Some(i) = v.as_i64()
                {
                    def.removal_cost = cast::wrap_i64_to_i32(i);
                }
                def.picture = idea_block.get_str("picture").map(str::to_owned);

                // allowed = { original_tag = GER }
                if let Some(allowed) = idea_block.get_block("allowed")
                    && let Some(v) = allowed.get("original_tag")
                    && let Some(s) = v.as_str()
                {
                    def.allowed_tag = Some(s.to_string());
                }

                // modifier = { stability_factor = 0.05 ... }
                if let Some(mod_block) = idea_block.get_block("modifier") {
                    def.ideology_acceptance = crate::modifiers::FixedModifiers::native_from_block(mod_block, &raw_constants);
                    for m in &mod_block.items {
                        if let (Some(k), Some(v)) = (m.key, m.value.as_f64()) {
                            def.modifiers.insert(k.to_string(), cast::f64_to_f32(v));
                        }
                    }
                }

                // rule = { can_join_factions = no }
                if let Some(rule_block) = idea_block.get_block("rule") {
                    for r in &rule_block.items {
                        let value = match r.value.as_str() {
                            Some("yes") => true,
                            Some("no") => false,
                            _ => continue,
                        };
                        if let Some(k) = r.key {
                            def.rules.push((k.to_string(), value));
                        }
                    }
                }

                // traits = { popular_figurehead }
                if let Some(traits_block) = idea_block.get_block("traits") {
                    for t in &traits_block.items {
                        if let Some(s) = t.value.as_str() {
                            def.traits.push(s.to_string());
                        }
                        if let Some(k) = t.key {
                            def.traits.push(k.to_string());
                        }
                    }
                }

                def.order = aoww_types::cast::to_u32(data.ideas.len());
                data.ideas.insert(idea_name.to_string(), def);
            }
        }
    }
    data
}
