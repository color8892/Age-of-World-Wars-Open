//! Decisions from `common/decisions`: categories (with their `allowed` and
//! `visible` / `available` triggers) and the decisions in them, with cost, triggers,
//! effects, how long they stay active and when they can be taken again.
//!
//! Targeted decisions still need target scopes. Untargeted decisions and
//! missions retain their cancellation, removal and custom-cost conditions.
use aoww_types::cast;

use crate::numeric_constants::numeric_constants as constants;
use crate::pdx::{self, Script, ScriptItem, ScriptValue};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct Category {
    pub id: String,
    /// `GFX_decision_category_<icon>` in the interface files.
    pub icon: Option<String>,
    pub picture: Option<String>,
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    /// Native category availability (731490 evaluates in a fresh owner scope).
    pub available: Option<Script>,
    pub priority: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Decision {
    /// Preserve the scripted preference. An absent or unsupported weight
    /// is not authorization for the automated cabinet to spend power.
    pub ai_will_do: Option<Script>,
    pub id: String,
    pub category: u16,
    /// `GFX_decision_<icon>`.
    pub icon: Option<String>,
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub custom_cost_trigger: Option<Script>,
    pub cancel_trigger: Option<Script>,
    pub remove_trigger: Option<Script>,
    pub cancel_effect: Option<Script>,
    pub cancel_if_not_visible: bool,
    /// Political power (whole points).
    pub cost: i32,
    pub cost_variable: Option<String>,
    pub fire_only_once: bool,
    /// Days it stays active after being taken (0: done at once).
    pub days_remove: u32,
    pub remove_days_variable: Option<String>,
    /// Days before it can be taken again.
    pub days_re_enable: u32,
    pub reenable_days_variable: Option<String>,
    pub complete_effect: Option<Script>,
    pub remove_effect: Option<Script>,
    /// Active only while the decision's removal timer runs.
    pub modifier: Option<Script>,
    /// Raw acceptance inputs retained before Script's float constant substitution.
    /// None denotes a legacy/synthetic definition without source metadata.
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: Option<crate::modifiers::FixedModifiers>,
    /// Ordered raw targeted_modifier blocks. Script scalar tokens are retained
    /// unexpanded; each row carries the source-file @constant table.
    pub targeted_modifiers: Vec<crate::ideas_data::TargetedModifierSource>,
}

#[derive(Clone, Debug, Default)]
pub struct Mission {
    pub id: String,
    pub category: u16,
    pub icon: Option<String>,
    pub allowed: Option<Script>,
    pub activation: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub cancel_trigger: Option<Script>,
    pub cancel_effect: Option<Script>,
    pub cancel_if_not_visible: bool,
    /// Selectable missions require a player command; never complete automatically.
    pub selectable: bool,
    pub days_mission_timeout: u32,
    pub timeout_variable: Option<String>,
    pub fire_only_once: bool,
    pub timeout_effect: Option<Script>,
    pub complete_effect: Option<Script>,
}

#[derive(Clone, Debug, Default)]
pub struct DecisionData {
    pub categories: Vec<Category>,
    pub decisions: Vec<Decision>,
    pub missions: Vec<Mission>,
    /// `common/scripted_triggers`: named conditions used by decisions and
    /// other scripts (`is_literally_china = yes`).
    pub scripted_triggers: HashMap<String, Script>,
    /// Source-order overrides for `should_initiate_resistance_STATEID_...`.
    /// Names point into `scripted_triggers`; GUI or HashMap iteration order must
    /// never choose which definition controls a state.
    pub resistance_state_triggers: std::collections::BTreeMap<u32, String>,
    /// `common/scripted_effects`: named effects the same way
    /// (`ger_modify_industrial_modifier = yes`). The vanilla data references
    /// these thousands of times from focuses, events and decisions; without
    /// the table those bodies were dropped silently.
    pub scripted_effects: HashMap<String, Script>,
    /// `common/scripted_localisation`: dynamic texts (`[ROOT.GetX]`), each
    /// a list of (trigger, localisation key); the first whose trigger holds
    /// is shown.
    pub defined_texts: Vec<(String, Vec<(Option<Script>, String)>)>,
    /// What `mission_facts` reports, computed on first use.
    facts: std::sync::OnceLock<Vec<MissionFacts>>,
}

/// Per mission, worked out once from its scripts.
#[derive(Clone, Debug, Default)]
pub struct MissionFacts {
    /// Whether its category, visibility or activation conditions can read the
    /// country's active missions (`has_active_mission`, also through scripted
    /// triggers): its activation must be judged after the earlier missions'
    /// activations of the same day.
    pub reads_active: bool,
    /// The one country tag whose missions these are, when the scripts name it.
    pub direct_tag: Option<String>,
    /// Whether the mission's category, allowed, visible, or activation
    /// triggers are statically unsatisfiable (e.g. `always = no`).
    pub always_false: bool,
    /// Country tags that can possibly satisfy the mission's triggers (when
    /// statically constrained via `AND`/`OR` over `tag`/`original_tag`).
    pub allowed_tags: Option<Vec<String>>,
}

impl DecisionData {
    /// Register a named trigger and its state-specific resistance keys. Each
    /// numeric suffix is indexed separately and takes precedence over the
    /// default `should_initiate_resistance` body.
    pub fn register_scripted_trigger(&mut self, id: &str, script: Script) {
        self.facts = std::sync::OnceLock::new();
        let id = id.to_ascii_lowercase();
        if let Some(suffix) = id.strip_prefix("should_initiate_resistance_") {
            for state in suffix.split('_').filter_map(|value| value.parse::<u32>().ok()).filter(|&id| id > 0) {
                self.resistance_state_triggers.insert(state, id.clone());
            }
        }
        self.scripted_triggers.insert(id, script);
    }

    pub fn resistance_trigger_for_state(&self, state: u32) -> Option<&Script> {
        match self.resistance_state_triggers.get(&state) {
            Some(key) => self.scripted_triggers.get(key),
            None => self.scripted_triggers.get("should_initiate_resistance"),
        }
    }

    pub fn mission_facts(&self) -> &[MissionFacts] {
        self.facts.get_or_init(|| {
            let mut memo: HashMap<String, bool> = HashMap::new();
            let no_script: Option<Script> = None;
            let mut reads = |s: &Option<Script>| s.as_ref().is_some_and(|s| self.script_reads_active(s, &mut memo, 0));
            let is_false = |s: &Option<Script>| s.as_ref().is_some_and(|s| self.script_always_false(s, 0));
            let merge_and = |acc: &mut Option<Vec<String>>, next: Option<Vec<String>>| {
                if let Some(next_tags) = next {
                    match acc {
                        Some(cur) => cur.retain(|t| next_tags.iter().any(|n| n == t)),
                        None => *acc = Some(next_tags),
                    }
                }
            };
            self.missions
                .iter()
                .map(|m| {
                    // Loaded missions always name a loaded category; a missing one reads as no scripts.
                    let (cat_allowed, cat_visible) =
                        self.categories.get(usize::from(m.category)).map_or((&no_script, &no_script), |c| (&c.allowed, &c.visible));
                    let reads_active =
                        reads(cat_allowed) | reads(cat_visible) | reads(&m.allowed) | reads(&m.visible) | reads(&m.activation);
                    let direct_tag = m
                        .allowed
                        .as_ref()
                        .and_then(|s| s.get_str("tag"))
                        .or_else(|| m.allowed.as_ref().and_then(|s| s.get_str("original_tag")))
                        .or_else(|| m.activation.as_ref().and_then(|s| s.get_str("tag")))
                        .or_else(|| m.activation.as_ref().and_then(|s| s.get_str("original_tag")))
                        .or_else(|| cat_allowed.as_ref().and_then(|s| s.get_str("tag")))
                        .or_else(|| cat_allowed.as_ref().and_then(|s| s.get_str("original_tag")))
                        .map(str::to_owned);
                    let mut allowed_tags: Option<Vec<String>> = None;
                    for script in [cat_allowed, cat_visible, &m.allowed, &m.visible, &m.activation].into_iter().flatten() {
                        merge_and(&mut allowed_tags, self.script_allowed_tags(script, 0));
                    }
                    if let Some(tags) = &mut allowed_tags {
                        tags.sort_unstable();
                        tags.dedup();
                    }
                    let always_false = is_false(cat_allowed)
                        || is_false(cat_visible)
                        || is_false(&m.allowed)
                        || is_false(&m.visible)
                        || is_false(&m.activation)
                        || allowed_tags.as_ref().is_some_and(Vec::is_empty);
                    MissionFacts { reads_active, direct_tag, always_false, allowed_tags }
                })
                .collect()
        })
    }

    fn script_always_false(&self, script: &Script, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        script.items.iter().any(|item| self.item_always_false(item, depth))
    }

    fn item_always_false(&self, item: &ScriptItem, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        let Some(key) = item.key.as_deref() else {
            return false;
        };
        if key.eq_ignore_ascii_case("always") {
            return item.value.as_str().is_some_and(|s| s.eq_ignore_ascii_case("no") || s.eq_ignore_ascii_case("false"));
        }
        if key.eq_ignore_ascii_case("and") {
            return item.value.as_block().is_some_and(|b| self.script_always_false(b, depth));
        }
        if key.eq_ignore_ascii_case("or") {
            return item
                .value
                .as_block()
                .is_some_and(|b| !b.items.is_empty() && b.items.iter().all(|sub| self.item_always_false(sub, depth)));
        }
        if item.value.as_str().is_some_and(|s| s.eq_ignore_ascii_case("yes"))
            && let Some(body) = self.scripted_triggers.get(&key.to_ascii_lowercase())
        {
            return self.script_always_false(body, depth + 1);
        }
        false
    }

    fn script_allowed_tags(&self, script: &Script, depth: u32) -> Option<Vec<String>> {
        if depth > 32 {
            return None;
        }
        let mut acc: Option<Vec<String>> = None;
        for item in &script.items {
            if let Some(next) = self.item_allowed_tags(item, depth) {
                match &mut acc {
                    Some(cur) => cur.retain(|t| next.iter().any(|n| n == t)),
                    None => acc = Some(next),
                }
            }
        }
        acc
    }

    fn item_allowed_tags(&self, item: &ScriptItem, depth: u32) -> Option<Vec<String>> {
        if depth > 32 {
            return None;
        }
        let key = item.key.as_deref()?;
        if key.eq_ignore_ascii_case("tag") || key.eq_ignore_ascii_case("original_tag") {
            return item.value.as_str().map(|t| vec![t.to_owned()]);
        }
        if key.eq_ignore_ascii_case("and") {
            return item.value.as_block().and_then(|b| self.script_allowed_tags(b, depth));
        }
        if key.eq_ignore_ascii_case("or") {
            let b = item.value.as_block()?;
            if b.items.is_empty() {
                return None;
            }
            let mut union = Vec::new();
            for sub in &b.items {
                let sub_tags = self.item_allowed_tags(sub, depth)?;
                for t in sub_tags {
                    if !union.contains(&t) {
                        union.push(t);
                    }
                }
            }
            return Some(union);
        }
        if item.value.as_str().is_some_and(|s| s.eq_ignore_ascii_case("yes"))
            && let Some(body) = self.scripted_triggers.get(&key.to_ascii_lowercase())
        {
            return self.script_allowed_tags(body, depth + 1);
        }
        None
    }

    fn script_reads_active(&self, script: &Script, memo: &mut HashMap<String, bool>, depth: u32) -> bool {
        // Scripted triggers may nest; a cycle or a very deep chain is treated as reading.
        if depth > 32 {
            return true;
        }
        for item in &script.items {
            if let Some(key) = item.key.as_deref() {
                let lower = key.to_ascii_lowercase();
                if lower == "has_active_mission" {
                    return true;
                }
                if let Some(body) = self.scripted_triggers.get(&lower) {
                    let hit = match memo.get(&lower) {
                        Some(&h) => h,
                        None => {
                            let h = self.script_reads_active(body, memo, depth + 1);
                            memo.insert(lower, h);
                            h
                        }
                    };
                    if hit {
                        return true;
                    }
                }
            }
            if let ScriptValue::Block(b) = &item.value
                && self.script_reads_active(b, memo, depth)
            {
                return true;
            }
        }
        false
    }
}

/// Keys that make a decision targeted (not loaded yet).
const TARGETED_UNSUPPORTED: &[&str] = &["target_trigger", "targets", "target_array", "state_target", "target_root_trigger"];

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    files_ext(dir, "txt")
}

fn files_ext(dir: &Path, ext: &str) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == ext)).collect();
    out.sort();
    out
}

pub fn load(game_dir: &Path) -> DecisionData {
    let mut data = DecisionData::default();
    for p in files(&game_dir.join("common/scripted_effects")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        let consts = constants(&root);
        for item in &root.items {
            if let (Some(id), Some(b)) = (item.key, item.value.as_block()) {
                data.scripted_effects.insert(id.to_ascii_lowercase(), Script::from_block(b, &consts));
            }
        }
    }
    for p in files(&game_dir.join("common/scripted_triggers")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        let consts = constants(&root);
        for item in &root.items {
            if let (Some(id), Some(b)) = (item.key, item.value.as_block()) {
                data.register_scripted_trigger(id, Script::from_block(b, &consts));
            }
        }
    }
    let mut index: HashMap<String, u16> = HashMap::new();
    for p in files(&game_dir.join("common/decisions/categories")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        let consts = constants(&root);
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
            if id.starts_with('@') || index.contains_key(id) {
                continue;
            }
            let script = |k: &str| b.get_block(k).map(|x| Script::from_block(x, &consts));
            index.insert(id.to_owned(), aoww_types::cast::to_u16(data.categories.len()));
            data.categories.push(Category {
                id: id.to_owned(),
                icon: b.get_str("icon").map(str::to_owned),
                picture: b.get_str("picture").map(str::to_owned),
                allowed: script("allowed"),
                visible: script("visible"),
                available: script("available"),
                priority: cast::wrap_i64_to_i32(b.get_i64("priority").unwrap_or(0)),
            });
        }
    }
    for p in files(&game_dir.join("common/decisions")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        let raw_constants = crate::modifiers::FixedModifiers::constants_from_block(&root);
        let consts = constants(&root);
        for cat in &root.items {
            let (Some(cat_id), Some(cb)) = (cat.key, cat.value.as_block()) else { continue };
            let Some(&category) = index.get(cat_id) else { continue };
            for item in &cb.items {
                let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
                if TARGETED_UNSUPPORTED.iter().any(|k| b.get(k).is_some()) {
                    continue;
                }
                let script = |k: &str| b.get_block(k).map(|x| Script::from_block(x, &consts));
                let number =
                    |k: &str| b.get(k).and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok().or_else(|| consts.get(s).copied()));
                if let Some(timeout) = number("days_mission_timeout") {
                    data.missions.push(Mission {
                        id: id.to_owned(),
                        category,
                        icon: b.get_str("icon").map(str::to_owned),
                        allowed: script("allowed"),
                        activation: script("activation"),
                        visible: script("visible"),
                        available: script("available"),
                        cancel_trigger: script("cancel_trigger"),
                        cancel_effect: script("cancel_effect"),
                        cancel_if_not_visible: b.get_str("cancel_if_not_visible") == Some("yes"),
                        selectable: b.get_str("selectable_mission") == Some("yes"),
                        days_mission_timeout: cast::f64_to_u32(timeout.max(0.0)),
                        timeout_variable: None,
                        fire_only_once: b.get_str("fire_only_once") == Some("yes"),
                        timeout_effect: script("timeout_effect"),
                        complete_effect: script("complete_effect"),
                    });
                } else if b.get("days_mission_timeout").is_some() {
                    let timeout = b
                        .get_block("days_mission_timeout")
                        .and_then(|db| db.get("days").or_else(|| db.get("base")).and_then(|v| v.as_f64()))
                        .unwrap_or(180.0);
                    data.missions.push(Mission {
                        id: id.to_owned(),
                        category,
                        icon: b.get_str("icon").map(str::to_owned),
                        allowed: script("allowed"),
                        activation: script("activation"),
                        visible: script("visible"),
                        available: script("available"),
                        cancel_trigger: script("cancel_trigger"),
                        cancel_effect: script("cancel_effect"),
                        cancel_if_not_visible: b.get_str("cancel_if_not_visible") == Some("yes"),
                        selectable: b.get_str("selectable_mission") == Some("yes"),
                        days_mission_timeout: cast::f64_to_u32(timeout.max(0.0)),
                        timeout_variable: b.get_str("days_mission_timeout").map(str::to_owned),
                        fire_only_once: b.get_str("fire_only_once") == Some("yes"),
                        timeout_effect: script("timeout_effect"),
                        complete_effect: script("complete_effect"),
                    });
                } else {
                    if b.get("activation").is_some() {
                        continue;
                    }
                    data.decisions.push(Decision {
                        ai_will_do: script("ai_will_do"),
                        id: id.to_owned(),
                        category,
                        icon: b.get_str("icon").map(str::to_owned),
                        allowed: script("allowed"),
                        visible: script("visible"),
                        available: script("available"),
                        custom_cost_trigger: script("custom_cost_trigger"),
                        cancel_trigger: script("cancel_trigger"),
                        remove_trigger: script("remove_trigger"),
                        cancel_effect: script("cancel_effect"),
                        cancel_if_not_visible: b.get_str("cancel_if_not_visible") == Some("yes"),
                        cost: cast::f64_to_i32(number("cost").unwrap_or(0.0).max(0.0)),
                        cost_variable: number("cost").is_none().then(|| b.get_str("cost").map(str::to_owned)).flatten(),
                        fire_only_once: b.get_str("fire_only_once") == Some("yes"),
                        days_remove: number("days_remove").map_or(0, |n| if n == -1.0 { u32::MAX } else { cast::f64_to_u32(n.max(0.0)) }),
                        days_re_enable: cast::f64_to_u32(number("days_re_enable").unwrap_or(0.0).max(0.0)),
                        remove_days_variable: number("days_remove")
                            .is_none()
                            .then(|| b.get_str("days_remove").map(str::to_owned))
                            .flatten(),
                        reenable_days_variable: number("days_re_enable")
                            .is_none()
                            .then(|| b.get_str("days_re_enable").map(str::to_owned))
                            .flatten(),
                        complete_effect: script("complete_effect"),
                        remove_effect: script("remove_effect"),
                        modifier: script("modifier"),
                        ideology_acceptance: Some(
                            b.get_block("modifier")
                                .map(|block| crate::modifiers::FixedModifiers::native_from_block(block, &raw_constants))
                                .unwrap_or_default(),
                        ),
                        targeted_modifiers: b
                            .get_all("targeted_modifier")
                            .filter_map(|value| value.as_block())
                            .enumerate()
                            .map(|(ordinal, block)| {
                                crate::ideas_data::TargetedModifierSource::from_block(
                                    id,
                                    &crate::ideas_data::source_file_label("common/decisions", &p),
                                    ordinal,
                                    block,
                                    &raw_constants,
                                )
                            })
                            .collect(),
                    });
                }
            }
        }
    }
    // Only the dynamic texts the loaded names reference are parsed and kept:
    // `scripted_localisation` also holds bulk name tables (tens of megabytes
    // from fan translations) that no decision ever quotes.
    let used = referenced_texts(game_dir, &data);
    for p in files(&game_dir.join("common/scripted_localisation")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        if !defines_any(&src, &used) {
            continue;
        }
        let (root, _) = pdx::parse(&src);
        for b in root.get_all("defined_text").filter_map(|v| v.as_block()) {
            let Some(name) = b.get_str("name") else { continue };
            if !used.contains(name) {
                continue;
            }
            let texts = b
                .get_all("text")
                .filter_map(|v| v.as_block())
                .filter_map(|t| {
                    Some((
                        t.get_block("trigger").map(|x| Script::from_block(x, &HashMap::new())),
                        t.get_str("localization_key")?.to_owned(),
                    ))
                })
                .collect();
            data.defined_texts.push((name.to_owned(), texts));
        }
    }
    data
}

/// The dynamic texts (`[ROOT.GetX]`) quoted by the names of the loaded
/// categories and decisions, from the English localisation — the same
/// references appear in every language.
fn referenced_texts(game_dir: &Path, data: &DecisionData) -> HashSet<String> {
    let keys: HashSet<&str> = data
        .categories
        .iter()
        .map(|c| c.id.as_str())
        .chain(data.decisions.iter().map(|d| d.id.as_str()))
        .chain(data.missions.iter().map(|m| m.id.as_str()))
        .collect();
    let mut used = HashSet::new();
    for p in files_ext(&game_dir.join("localisation/english"), "yml") {
        let Ok(src) = pdx::read_text(&p) else { continue };
        for line in src.lines() {
            let line = line.trim_start();
            let Some((key, rest)) = line.split_once(':') else { continue };
            if !keys.contains(key) {
                continue;
            }
            let (Some(open), Some(close)) = (rest.find('"'), rest.rfind('"')) else { continue };
            if close <= open {
                continue;
            }
            used.extend(bracket_names(&rest[open + 1..close]));
        }
    }
    used
}

/// The names inside every `[...]` of `text`, the part after the last dot
/// (`[ROOT.GetX]` and `[GER.GetX]` both name `GetX`), as the interface
/// resolves them.
fn bracket_names(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut rest = text;
    std::iter::from_fn(move || {
        let open = rest.find('[')?;
        let close = rest[open..].find(']')? + open;
        let inside = &rest[open + 1..close];
        let name = inside.rsplit('.').next().unwrap_or(inside).to_owned();
        rest = &rest[close + 1..];
        Some(name).filter(|n| !n.is_empty())
    })
}

/// Whether `src` defines any of `used`: a scan over the raw text so files of
/// unrelated bulk are never parsed.
fn defines_any(src: &str, used: &HashSet<String>) -> bool {
    if used.is_empty() {
        return false;
    }
    let bytes = src.as_bytes();
    let mut at = 0;
    while let Some(found) = src[at..].find("name") {
        let start = at + found;
        at = start + 4;
        // A word of its own, not the tail of `has_war_name` and the like.
        if start.checked_sub(1).and_then(|before| bytes.get(before)).is_some_and(|&b| b == b'_' || b.is_ascii_alphanumeric()) {
            continue;
        }
        let Some(eq) = src[at..].trim_start().strip_prefix('=') else { continue };
        let name: String = eq.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if used.contains(&name) {
            return true;
        }
    }
    false
}
