//! National focus trees from `common/national_focus/*.txt`: layout (grid
//! position, possibly relative to another focus), prerequisites, mutual
//! exclusions, cost, and the completion rewards the simulation understands.
//!
//! The `available` and `bypass` triggers and the `completion_reward` are kept as
//! scripts and run by `script.rs`. For tooltips, rewards are also summarised
//! into a few effect kinds; entries the interpreter cannot run are listed by
//! name.
use aoww_types::cast;

use crate::numeric_constants::numeric_constants as constants;
use crate::pdx::{self, Block};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Political power, in hundredths.
    PoliticalPower(i32),
    /// Stability and war support, in thousandths.
    Stability(i32),
    WarSupport(i32),
    /// Factories built in a state (the game's state id), or in the owner's
    /// best state when `None`.
    Factories {
        military: bool,
        count: i32,
        state: Option<u32>,
    },
    /// New ruling party; a national spirit; war goal / war / annexation
    /// against a country (tag); a state (id) handed to a country (tag, or
    /// the focus's owner when `None`).
    SetPolitics(String),
    AddIdea(String),
    Wargoal(String),
    DeclareWar(String),
    Annex(String),
    TransferState(u32, Option<String>),
}

#[derive(Debug, Clone)]
pub struct Focus {
    pub id: String,
    pub shared: bool,
    pub icon: String,
    /// Absolute grid position.
    pub x: i32,
    pub y: i32,
    /// Days to complete (cost in weeks x 7).
    pub days: u32,
    /// All groups must be satisfied; a group is satisfied by any one of its focuses.
    pub prerequisites: Vec<Vec<u16>>,
    pub exclusive: Vec<u16>,
    pub effects: Vec<Effect>,
    /// Reward entries not simulated (effect names).
    pub unsupported: Vec<String>,
    /// The base factor of its `ai_will_do`: the AI prefers weighty focuses.
    pub ai_weight: f32,
    /// The full `ai_will_do` block (including modifiers), evaluated by AI focus picker.
    pub ai_will_do: Option<pdx::Script>,
    /// The scripts themselves: `available` / `bypass` triggers and the
    /// `completion_reward` effects, run by `script.rs`.
    pub available: Option<pdx::Script>,
    pub available_if_capitulated: bool,
    pub bypass: Option<pdx::Script>,
    pub reward: Option<pdx::Script>,
    pub select_effect: Option<pdx::Script>,
    pub cancel: Option<pdx::Script>,
    pub cancel_if_invalid: bool,
    pub continue_if_invalid: bool,
    pub bypass_effect: Option<pdx::Script>,
    pub automatic_bypass: bool,
    pub bypass_if_unavailable: bool,
}

#[derive(Debug, Clone)]
pub struct FocusTree {
    pub id: String,
    pub focuses: Vec<Focus>,
    /// Countries this tree is written for (from its `country` block).
    tags: Vec<String>,
    default: bool,
    country_weight: Result<Option<pdx::Script>, String>,
}

impl FocusTree {
    /// A one-country tree without a selection weight, for synthetic tests.
    /// Each entry is the body of one `focus = { ... }` block.
    pub fn synthetic(id: &str, tag: &str, focuses: &[&str]) -> Self {
        let focuses = focuses.iter().filter_map(|text| parse_focus(&pdx::parse(text).0, &Default::default()).map(|p| p.focus)).collect();
        FocusTree { id: id.into(), focuses, tags: vec![tag.into()], default: false, country_weight: Ok(None) }
    }

    /// Parses a single focus block for unit tests.
    pub fn parse_single_focus(block: &pdx::Block) -> Option<Focus> {
        parse_focus(block, &Default::default()).map(|p| p.focus)
    }
}

#[derive(Debug, Clone, Default)]
pub struct HistoricalFocusPlan {
    pub id: String,
    pub allowed: Option<pdx::Script>,
    pub enable: Option<pdx::Script>,
    pub abort: Option<pdx::Script>,
    pub focuses: Vec<String>,
}
#[derive(Debug, Clone, Default)]
pub struct FocusData {
    pub trees: Vec<FocusTree>,
    /// Ordered focus priorities from the game's historical AI strategy plans.
    pub historical_plans: HashMap<String, Vec<String>>,
    pub historical_plan_definitions: HashMap<String, Vec<HistoricalFocusPlan>>,
}

impl FocusData {
    /// Evaluate ordered country weights. Unknown or malformed potentially applicable
    /// conditions fail closed. The callback supplies the country-scoped trigger.
    pub fn select_tree(&self, mut eval: impl FnMut(&pdx::Script) -> Option<bool>) -> Result<Option<usize>, String> {
        let mut best: Option<(usize, f64)> = None;
        for (index, tree) in self.trees.iter().enumerate() {
            let country = tree.country_weight.as_ref().map_err(|e| format!("{}: {e}", tree.id))?;
            let Some(country) = country else { continue };
            let mut score = None;
            for item in &country.items {
                match item.key.as_deref() {
                    Some("base" | "factor") if score.is_none() => {
                        let n = item
                            .value
                            .as_f64()
                            .filter(|n| n.is_finite() && matches!(item.op, pdx::Op::Eq | pdx::Op::None))
                            .ok_or_else(|| format!("{}: invalid base", tree.id))?;
                        score = Some(n);
                    }
                    Some("modifier") => {
                        if !matches!(item.op, pdx::Op::Eq | pdx::Op::None) {
                            return Err(format!("{}: invalid modifier operator", tree.id));
                        }
                        let block = item.value.as_block().ok_or_else(|| format!("{}: invalid modifier", tree.id))?;
                        let mut condition = block.clone();
                        condition.items.retain(|x| !matches!(x.key.as_deref(), Some("add" | "factor")));
                        let active = if condition.items.is_empty() { Some(true) } else { eval(&condition) };
                        match active {
                            Some(false) => continue,
                            None => return Err(format!("{}: unknown country modifier", tree.id)),
                            Some(true) => {}
                        }
                        let mut ops = block.items.iter().filter(|x| matches!(x.key.as_deref(), Some("add" | "factor")));
                        let op = ops.next().ok_or_else(|| format!("{}: modifier missing operation", tree.id))?;
                        if ops.next().is_some() {
                            return Err(format!("{}: multiple modifier operations", tree.id));
                        }
                        let amount = op
                            .value
                            .as_f64()
                            .filter(|n| n.is_finite() && matches!(op.op, pdx::Op::Eq | pdx::Op::None))
                            .ok_or_else(|| format!("{}: invalid modifier value", tree.id))?;
                        let old = score.ok_or_else(|| format!("{}: modifier before base", tree.id))?;
                        let next = if op.key.as_deref() == Some("add") { old + amount } else { old * amount };
                        if !next.is_finite() {
                            return Err(format!("{}: nonfinite weight", tree.id));
                        }
                        score = Some(next);
                    }
                    _ => return Err(format!("{}: unsupported country weight item", tree.id)),
                }
            }
            let score = score.ok_or_else(|| format!("{}: missing country base", tree.id))?;
            if score > 0.0 && best.is_none_or(|(_, previous)| score > previous) {
                best = Some((index, score));
            }
        }
        Ok(best.map(|(index, _)| index).or_else(|| self.trees.iter().position(|t| t.default)))
    }

    /// Static bookmark lookup by tag, without live conditions. New games use
    /// select_tree with the actual country state and installed DLC instead.
    pub fn tree_for(&self, tag: &str) -> Option<usize> {
        self.trees.iter().position(|t| t.tags.iter().any(|x| x == tag)).or_else(|| self.trees.iter().position(|t| t.default))
    }
}

/// Positive tag predicates inside boolean groups still refer to the tree's
/// country. Tags in NOT or in other-country scopes are not candidates.
fn collect_country_tags(block: &pdx::Block, tags: &mut Vec<String>) {
    for item in &block.items {
        match item.key {
            Some("tag" | "original_tag") if matches!(item.op, pdx::Op::Eq | pdx::Op::EqEq | pdx::Op::None) => {
                if let Some(tag) = item.value.as_str()
                    && !tags.iter().any(|existing| existing == tag)
                {
                    tags.push(tag.to_owned());
                }
            }
            Some("OR" | "AND" | "or" | "and") => {
                if let Some(nested) = item.value.as_block() {
                    collect_country_tags(nested, tags);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
include!("focus_direct_tests.rs");

/// Whether focus `i` of a tree may be started: not completed or under way,
/// every prerequisite group has a completed member, no exclusive one completed.
pub fn available(focuses: &[Focus], done: &[bool], current: Option<(u16, u32)>, i: u16) -> bool {
    let Some(f) = focuses.get(i as usize) else { return false };
    let is_done = |j: u16| done.get(j as usize).copied().unwrap_or(false);
    !is_done(i)
        && current.is_none_or(|(c, _)| c != i)
        && f.prerequisites.iter().all(|g| g.iter().any(|&p| is_done(p)))
        && !f.exclusive.iter().any(|&e| is_done(e))
}

fn number(v: &pdx::Value, consts: &HashMap<&str, f64>) -> Option<f64> {
    let s = v.as_str()?;
    s.parse().ok().or_else(|| consts.get(s).copied())
}

/// Effects of a reward block. `state`: the state scope we are in, if any
/// (`Some(None)` = some state of the owner's choosing).
fn effects(b: &Block, consts: &HashMap<&str, f64>, state: Option<Option<u32>>, out: &mut Vec<Effect>, other: &mut Vec<String>) {
    for item in &b.items {
        let Some(key) = item.key else { continue };
        let num = || number(&item.value, consts);
        match key {
            "add_political_power" => {
                if let Some(v) = num() {
                    out.push(Effect::PoliticalPower(cast::f64_to_i32(v * 100.0)));
                }
            }
            "add_stability" => {
                if let Some(v) = num() {
                    out.push(Effect::Stability(cast::f64_to_i32(v * 1000.0)));
                }
            }
            "add_war_support" => {
                if let Some(v) = num() {
                    out.push(Effect::WarSupport(cast::f64_to_i32(v * 1000.0)));
                }
            }
            "set_politics" => {
                if let Some(p) = item.value.as_block().and_then(|b| b.get_str("ruling_party")) {
                    out.push(Effect::SetPolitics(p.to_owned()));
                }
            }
            "add_ideas" => match &item.value {
                pdx::Value::Block(b) => out.extend(b.values().filter_map(|v| v.as_str()).map(|s| Effect::AddIdea(s.to_owned()))),
                v => out.extend(v.as_str().map(|s| Effect::AddIdea(s.to_owned()))),
            },
            "create_wargoal" | "declare_war_on" | "annex_country" => {
                if let Some(t) = item.value.as_block().and_then(|b| b.get_str("target")) {
                    out.push(match key {
                        "create_wargoal" => Effect::Wargoal(t.to_owned()),
                        "declare_war_on" => Effect::DeclareWar(t.to_owned()),
                        _ => Effect::Annex(t.to_owned()),
                    });
                }
            }
            "transfer_state" => {
                if let Some(id) = item.value.as_str().and_then(|s| s.parse().ok()) {
                    out.push(Effect::TransferState(id, None));
                }
            }
            // Effects the interpreter runs but tooltips do not describe.
            "set_country_flag" | "clr_country_flag" | "remove_ideas" => {}
            k if k.len() == 3 && k.bytes().all(|b| b.is_ascii_uppercase()) => {
                // Another country's scope: e.g. `AUS = { transfer_state = 4 }`.
                if let Some(blk) = item.value.as_block() {
                    for i in &blk.items {
                        if i.key == Some("transfer_state")
                            && let Some(id) = i.value.as_str().and_then(|s| s.parse().ok())
                        {
                            out.push(Effect::TransferState(id, Some(k.to_owned())));
                        }
                    }
                }
            }
            "add_building_construction" => {
                let Some(blk) = item.value.as_block() else { continue };
                let military = match blk.get_str("type") {
                    Some("arms_factory") => true,
                    Some("industrial_complex") => false,
                    _ => {
                        other.push(key.to_owned());
                        continue;
                    }
                };
                let count = cast::f64_to_i32(blk.get("level").and_then(|v| number(v, consts)).unwrap_or(1.0));
                out.push(Effect::Factories { military, count, state: state.flatten() });
            }
            // Conditions and the branches not taken by default.
            "limit" | "else" | "else_if" | "tooltip" | "custom_effect_tooltip" | "prioritize" | "log" => {}
            // Blocks whose contents are effects in the same scope.
            "if" | "hidden_effect" | "effect_tooltip" => {
                if let Some(blk) = item.value.as_block() {
                    effects(blk, consts, state, out, other);
                }
            }
            // State scopes.
            "random_owned_controlled_state" | "random_owned_state" | "capital_scope" | "random_core_state" | "random_state" => {
                if let Some(blk) = item.value.as_block() {
                    effects(blk, consts, Some(None), out, other);
                }
            }
            k if k.bytes().all(|c| c.is_ascii_digit()) => {
                if let Some(blk) = item.value.as_block() {
                    effects(blk, consts, Some(k.parse().ok()), out, other);
                }
            }
            k => other.push(k.to_owned()),
        }
    }
}

/// A focus parsed from its block, with prerequisites still by name: a focus
/// can live in another file (`shared_focus`), so its index in a tree is only
/// known once every file's shared definitions have been read.
struct PendingFocus {
    focus: Focus,
    prerequisites: Vec<Vec<String>>,
    exclusive: Vec<String>,
    /// `relative_position_id`: the id its x/y are relative to.
    relative: Option<String>,
}

/// One file's worth of parsed focuses, waiting to be wired up.
struct PendingTree {
    id: String,
    tags: Vec<String>,
    default: bool,
    country_weight: Result<Option<pdx::Script>, String>,
    focuses: Vec<PendingFocus>,
    /// Shared focuses this tree pulls in (`shared_focus = NAME`), in order.
    shared_refs: Vec<String>,
}

/// The icon of a focus: a plain sprite name, or the first entry of the
/// tag-conditional `icon = { GFX_a = { original_tag = X } ... }` block (the
/// game picks per country; this engine takes the first and says so).
fn focus_icon(f: &Block) -> String {
    if let Some(name) = f.get_str("icon") {
        return name.to_owned();
    }
    f.get_block("icon").and_then(|b| b.items.iter().find_map(|i| i.key.map(str::to_owned))).unwrap_or_else(|| "GFX_goal_unknown".to_owned())
}

fn parse_focus(f: &Block, consts: &HashMap<&str, f64>) -> Option<PendingFocus> {
    let id = f.get_str("id")?.to_owned();
    let (mut eff, mut other) = (Vec::new(), Vec::new());
    if let Some(r) = f.get_block("completion_reward") {
        effects(r, consts, None, &mut eff, &mut other);
    }
    other.sort();
    other.dedup();
    let weeks = f.get("cost").and_then(|v| number(v, consts)).unwrap_or(10.0);
    let names = |key: &str| -> Vec<Vec<String>> {
        f.get_all(key)
            .filter_map(|v| v.as_block())
            .map(|b| b.get_all("focus").filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .collect()
    };
    // Prerequisites are groups (any one of a group satisfies it); mutual
    // exclusions are a flat list.
    let prerequisites = names("prerequisite");
    let exclusive: Vec<String> = f
        .get_all("mutually_exclusive")
        .filter_map(|v| v.as_block())
        .flat_map(|b| b.get_all("focus").filter_map(|v| v.as_str().map(str::to_owned)).collect::<Vec<String>>())
        .collect();
    let focus = Focus {
        id,
        shared: false,
        icon: focus_icon(f),
        x: cast::wrap_i64_to_i32(f.get_i64("x").unwrap_or(0)),
        y: cast::wrap_i64_to_i32(f.get_i64("y").unwrap_or(0)),
        days: cast::f64_to_u32((weeks * 7.0).round().max(1.0)),
        prerequisites: Vec::new(),
        exclusive: Vec::new(),
        effects: eff,
        unsupported: other,
        available: f.get_block("available").map(|b| pdx::Script::from_block(b, consts)),
        available_if_capitulated: f.get_str("available_if_capitulated") != Some("no"),
        bypass: f.get_block("bypass").map(|b| pdx::Script::from_block(b, consts)),
        reward: f.get_block("completion_reward").map(|b| pdx::Script::from_block(b, consts)),
        select_effect: f.get_block("select_effect").map(|b| pdx::Script::from_block(b, consts)),
        cancel: f.get_block("cancel").map(|b| pdx::Script::from_block(b, consts)),
        cancel_if_invalid: f.get_str("cancel_if_invalid") != Some("no"),
        continue_if_invalid: f.get_str("continue_if_invalid") == Some("yes"),
        bypass_effect: f.get_block("bypass_effect").map(|b| pdx::Script::from_block(b, consts)),
        automatic_bypass: f.get_str("enable_automatic_bypass") != Some("no"),
        bypass_if_unavailable: f.get_str("bypass_if_unavailable") == Some("yes"),
        ai_weight: cast::f64_to_f32(
            f.get_block("ai_will_do").and_then(|a| a.get("factor").or(a.get("base")).and_then(|v| number(v, consts))).unwrap_or(1.0),
        ),
        ai_will_do: f.get_block("ai_will_do").map(|b| pdx::Script::from_block(b, consts)),
    };
    Some(PendingFocus { focus, prerequisites, exclusive, relative: f.get_str("relative_position_id").map(str::to_owned) })
}

/// Everything one file contributes: its trees (with their own focuses) and the
/// shared focus definitions it holds.
type FileFoci = (Vec<PendingTree>, Vec<(String, PendingFocus)>);

fn parse_file(root: &Block, consts: &HashMap<&str, f64>) -> FileFoci {
    // `shared_focus` and `joint_focus = { id = X ... }` sit at the file's top
    // level and are pulled into trees by name; without this most of vanilla's
    // shared branches (290 definitions, 71 references) are invisible. Joint
    // focuses are the same shape, shared by several countries' trees (GoE
    // Saadabad branch, ABDA, Habsburg).
    let shared: Vec<(String, PendingFocus)> = root
        .get_all("shared_focus")
        .chain(root.get_all("joint_focus"))
        .filter_map(|v| v.as_block())
        .filter_map(|b| {
            parse_focus(b, consts).map(|mut p| {
                p.focus.shared = true;
                (p.focus.id.clone(), p)
            })
        })
        .collect();
    let trees = root
        .get_all("focus_tree")
        .filter_map(|v| v.as_block())
        .filter_map(|t| {
            let id = t.get_str("id")?.to_owned();
            let mut tags = Vec::new();
            if let Some(c) = t.get_block("country") {
                for m in c.get_all("modifier").filter_map(|v| v.as_block()) {
                    let add = m.get_f64("add").unwrap_or(0.0);
                    if add > 0.0 {
                        collect_country_tags(m, &mut tags);
                    }
                }
            }
            let countries: Vec<_> = t.get_all("country").collect();
            let country_weight = match countries.as_slice() {
                [] => Ok(None),
                [value] => {
                    value.as_block().map(|b| Some(pdx::Script::from_block(b, consts))).ok_or_else(|| "country must be a block".to_owned())
                }
                _ => Err("duplicate country block".to_owned()),
            };
            let focuses: Vec<PendingFocus> =
                t.get_all("focus").filter_map(|v| v.as_block()).filter_map(|f| parse_focus(f, consts)).collect();
            let shared_refs: Vec<String> = t.get_all("shared_focus").filter_map(|v| v.as_str().map(str::to_owned)).collect();
            Some(PendingTree { id, tags, default: t.get_str("default") == Some("yes"), country_weight, focuses, shared_refs })
        })
        .collect();
    (trees, shared)
}

/// The branch under every shared focus: referencing a root pulls in all
/// shared/joint focuses that (transitively) require it. Vanilla relies on
/// this — the Trial of Allegiance military branch defines 76 focuses while
/// its trees reference only the three roots, and Brazil's script triggers
/// on `has_completed_focus = SMB_motorized`, which is never referenced.
fn shared_children(shared: &HashMap<String, PendingFocus>) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut children: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    #[expect(clippy::iter_over_hash_type, reason = "each child list is sorted and deduplicated right after")]
    for (id, p) in shared {
        for group in &p.prerequisites {
            for name in group {
                if name != id && shared.contains_key(name) {
                    children.entry(name.clone()).or_default().push(id.clone());
                }
            }
        }
    }
    for list in children.values_mut() {
        list.sort();
        list.dedup();
    }
    children
}

/// Wires one tree up: its own focuses first, then the shared ones it pulls in
/// together with the branch under them, each with its prerequisites and
/// exclusions resolved to indices.
fn finish_tree(
    tree: PendingTree,
    shared: &HashMap<String, PendingFocus>,
    children: &std::collections::BTreeMap<String, Vec<String>>,
) -> FocusTree {
    let mut pending = tree.focuses;
    let inline: std::collections::BTreeSet<String> = pending.iter().map(|p| p.focus.id.clone()).collect();
    let mut visited: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut queue: std::collections::VecDeque<String> = tree.shared_refs.iter().cloned().collect();
    while let Some(name) = queue.pop_front() {
        if !visited.insert(name.clone()) {
            continue;
        }
        if let Some(p) = shared.get(&name) {
            pending.push(PendingFocus {
                focus: p.focus.clone(),
                prerequisites: p.prerequisites.clone(),
                exclusive: p.exclusive.clone(),
                relative: p.relative.clone(),
            });
            if let Some(kids) = children.get(&name) {
                queue.extend(kids.iter().cloned());
            }
        } else if !inline.contains(name.as_str()) {
            eprintln!("focus tree {}: shared_focus {name} is not defined (shared_focus/joint_focus), branch dropped", tree.id);
        }
    }
    let index: HashMap<String, u16> = pending.iter().enumerate().map(|(i, p)| (p.focus.id.clone(), aoww_types::cast::to_u16(i))).collect();
    let resolve = |groups: &[Vec<String>]| -> Vec<Vec<u16>> {
        groups.iter().map(|g| g.iter().filter_map(|n| index.get(n).copied()).collect::<Vec<u16>>()).filter(|g| !g.is_empty()).collect()
    };
    let relatives: Vec<Option<u16>> = pending.iter().map(|p| p.relative.as_ref().and_then(|r| index.get(r).copied())).collect();
    let mut focuses: Vec<Focus> = pending
        .into_iter()
        .map(|p| {
            let mut f = p.focus;
            f.prerequisites = resolve(&p.prerequisites);
            f.exclusive = p.exclusive.iter().filter_map(|n| index.get(n).copied()).collect();
            f
        })
        .collect();
    // Relative positions, resolved in dependency order (a few passes suffice).
    let mut done: Vec<bool> = relatives.iter().map(|r| r.is_none()).collect();
    for _ in 0..16 {
        let mut progress = false;
        for i in 0..focuses.len() {
            let (Some(false), Some(&Some(r))) = (done.get(i).copied(), relatives.get(i)) else { continue };
            let r = usize::from(r);
            if !done.get(r).copied().unwrap_or(false) {
                continue;
            }
            let Some((rx, ry)) = focuses.get(r).map(|f| (f.x, f.y)) else { continue };
            if let Some(f) = focuses.get_mut(i) {
                f.x += rx;
                f.y += ry;
            }
            if let Some(d) = done.get_mut(i) {
                *d = true;
            }
            progress = true;
        }
        if !progress {
            break;
        }
    }
    FocusTree { id: tree.id, focuses, tags: tree.tags, default: tree.default, country_weight: tree.country_weight }
}

pub fn load(game_dir: &Path) -> FocusData {
    let dir = game_dir.join("common/national_focus");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    // Pass one, in parallel: every file into focuses that still name their
    // prerequisites.
    let parsed: Vec<FileFoci> = files
        .iter()
        .map(|f| {
            let Ok(text) = pdx::read_text(f) else { return (Vec::new(), Vec::new()) };
            let (root, _) = pdx::parse(&text);
            let consts = constants(&root);
            parse_file(&root, &consts)
        })
        .collect();
    // Pass two, serial: shared definitions are global, so a tree can only
    // resolve its references once every file has been read.
    let mut shared: HashMap<String, PendingFocus> = HashMap::new();
    for (_, defs) in &parsed {
        for (id, p) in defs {
            shared.entry(id.clone()).or_insert_with(|| PendingFocus {
                focus: p.focus.clone(),
                prerequisites: p.prerequisites.clone(),
                exclusive: p.exclusive.clone(),
                relative: p.relative.clone(),
            });
        }
    }
    let mut trees = Vec::new();
    let children = shared_children(&shared);
    for (file_trees, _) in parsed {
        for t in file_trees {
            trees.push(finish_tree(t, &shared, &children));
        }
    }
    FocusData {
        trees,
        historical_plans: load_historical_plans(game_dir),
        historical_plan_definitions: load_historical_plan_definitions(game_dir),
    }
}

fn load_historical_plan_definitions(game_dir: &Path) -> HashMap<String, Vec<HistoricalFocusPlan>> {
    let mut result = HashMap::new();
    let mut files = std::fs::read_dir(game_dir.join("common/ai_strategy_plans"))
        .map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>())
        .unwrap_or_default();
    files.sort();
    for file in files {
        let Some(tag) = file.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix("_historical_strategy_plan.txt")) else {
            continue;
        };
        if tag.len() != 3 || !tag.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            continue;
        }
        let Ok(text) = pdx::read_text(&file) else {
            continue;
        };
        let (root, _) = pdx::parse(&text);
        let constants = root
            .items
            .iter()
            .filter_map(|i| {
                let key = i.key?;
                key.starts_with('@').then_some((key, i.value.as_f64()?))
            })
            .collect::<HashMap<_, _>>();
        let plans = root
            .items
            .iter()
            .filter_map(|item| {
                let (Some(id), Some(b)) = (item.key, item.value.as_block()) else {
                    return None;
                };
                let list = b.get_block("ai_national_focuses")?;
                let script = |key| b.get_block(key).map(|s| pdx::Script::from_block(s, &constants));
                Some(HistoricalFocusPlan {
                    id: id.into(),
                    allowed: script("allowed"),
                    enable: script("enable"),
                    abort: script("abort"),
                    focuses: list.values().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
                })
            })
            .collect::<Vec<_>>();
        if !plans.is_empty() {
            result.insert(tag.to_owned(), plans);
        }
    }
    result
}

pub fn load_historical_plans(game_dir: &Path) -> HashMap<String, Vec<String>> {
    let dir = game_dir.join("common/ai_strategy_plans");
    let mut files: Vec<_> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    files
        .iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            let tag = name.strip_suffix("_historical_strategy_plan.txt")?;
            if tag.len() != 3 || !tag.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
                return None;
            }
            let text = pdx::read_text(path).ok()?;
            let (root, _) = pdx::parse(&text);
            root.items.iter().filter_map(|item| item.value.as_block()).find_map(|plan| {
                (plan.get_block("allowed")?.get_str("original_tag")? == tag)
                    .then(|| plan.get_block("ai_national_focuses"))
                    .flatten()
                    .map(|list| (tag.to_owned(), list.values().filter_map(|v| v.as_str().map(str::to_owned)).collect()))
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "focus_tree_selection_tests.rs"]
mod focus_tree_selection_tests;
