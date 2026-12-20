//! Military industrial organizations (`common/military_industrial_organization/organizations`)
//! and the MIO equipment groups (`common/equipment_groups`): each organization's equipment and
//! research categories and its tree of traits with their bonuses, with `include`,
//! `override_trait`, `add_trait`, `remove_trait` and `delete_included_values` resolved. See
//! docs/equipment.md#military-industrial-organizations.

use crate::pdx::{self, Block, Script};
use std::collections::HashMap;
use std::path::Path;

/// One trait of an organization's tree (or its initial trait).
#[derive(Clone, Debug, Default)]
pub struct MioTrait {
    pub token: String,
    pub name: Option<String>,
    pub icon: Option<String>,
    /// Parent traits and how many of them must be unlocked first (0: a root of the tree).
    pub parents: Vec<String>,
    pub parents_needed: u32,
    pub mutually_exclusive: Vec<String>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub on_complete: Option<Script>,
    /// Equipment types the bonuses are limited to (empty: the organization's own).
    pub limit_to_equipment_type: Vec<String>,
    pub equipment_bonus: Vec<(String, f32)>,
    pub production_bonus: Vec<(String, f32)>,
    pub organization_modifier: Vec<(String, f32)>,
    pub position: (f32, f32),
    pub relative_position_id: Option<String>,
    pub special: bool,
}

/// One organization as the game files define it.
#[derive(Clone, Debug, Default)]
pub struct MioDef {
    pub token: String,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub equipment_type: Vec<String>,
    pub research_categories: Vec<String>,
    pub research_bonus: Option<f32>,
    /// Optional replacement for DEFAULT_INITIAL_TASK_CAPACITY.
    pub task_capacity: Option<i32>,
    /// Optional effects in this MIO's scope, with FROM its owning country.
    pub on_design_team_assigned_to_tech: Option<Script>,
    pub on_design_team_assigned_to_variant: Option<Script>,
    pub on_industrial_manufacturer_assigned: Option<Script>,
    pub on_industrial_manufacturer_unassigned: Option<Script>,
    pub on_tech_research_cancelled: Option<Script>,
    pub on_tech_research_completed: Option<Script>,
    pub initial_trait: Option<MioTrait>,
    pub traits: Vec<MioTrait>,
}

/// A policy's typed equipment/production bonuses. `same_as_mio` uses the organization's types.
#[derive(Clone, Debug, Default)]
pub struct MioPolicy {
    pub token: String,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub cost: Option<f32>,
    pub cooldown: Option<u32>,
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub equipment_bonus: Vec<(String, Vec<(String, f32)>)>,
    pub production_bonus: Vec<(String, Vec<(String, f32)>)>,
    pub organization_modifier: Vec<(String, f32)>,
    pub on_add: Option<Script>,
    pub on_remove: Option<Script>,
}

impl MioDef {
    /// The index of the trait `token` in `traits`.
    pub fn trait_index(&self, token: &str) -> Option<usize> {
        self.traits.iter().position(|t| t.token == token)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MioData {
    /// Organizations in file order (files sorted by name).
    pub organizations: Vec<MioDef>,
    pub by_token: HashMap<String, u16>,
    /// `common/equipment_groups`: a group's equipment types (archetypes, categories or groups).
    pub groups: HashMap<String, Vec<String>>,
    pub policies: Vec<MioPolicy>,
    pub policy_by_token: HashMap<String, u16>,
}

impl MioData {
    pub fn load_policy_texts(&mut self, texts: &[String]) {
        for text in texts {
            let root = parsed_with_numeric_constants(text);
            for item in &root.items {
                let (Some(token), Some(b)) = (item.key, item.value.as_block()) else { continue };
                let typed = |key| {
                    b.get_block(key)
                        .map(|l| {
                            l.items
                                .iter()
                                .filter_map(|item| {
                                    Some((
                                        item.key?.to_owned(),
                                        item.value
                                            .as_block()?
                                            .items
                                            .iter()
                                            .filter_map(|n| Some((n.key?.to_owned(), aoww_types::cast::f64_to_f32(n.value.as_f64()?))))
                                            .collect(),
                                    ))
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let policy = MioPolicy {
                    token: token.to_owned(),
                    name: b.get_str("name").map(str::to_owned),
                    icon: b.get_str("icon").map(str::to_owned),
                    cost: b.get_f64("cost").map(aoww_types::cast::f64_to_f32),
                    cooldown: b.get_i64("cooldown").and_then(|v| u32::try_from(v).ok()),
                    allowed: script(b, "allowed"),
                    visible: script(b, "visible"),
                    available: script(b, "available"),
                    equipment_bonus: typed("equipment_bonus"),
                    production_bonus: typed("production_bonus"),
                    organization_modifier: numbers(b, "organization_modifier").unwrap_or_default(),
                    on_add: script(b, "on_add"),
                    on_remove: script(b, "on_remove"),
                };
                if let Some(&id) = self.policy_by_token.get(token) {
                    if let Some(slot) = self.policies.get_mut(id as usize) {
                        *slot = policy;
                    }
                } else if let Ok(id) = u16::try_from(self.policies.len()) {
                    self.policy_by_token.insert(token.to_owned(), id);
                    self.policies.push(policy);
                }
            }
        }
    }

    /// `tokens` with every equipment group replaced by its members, recursively.
    pub fn expand(&self, tokens: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack: Vec<(String, u32)> = tokens.iter().rev().map(|t| (t.clone(), 0)).collect();
        while let Some((t, depth)) = stack.pop() {
            match self.groups.get(&t) {
                Some(members) if depth < 8 => stack.extend(members.iter().rev().map(|m| (m.clone(), depth + 1))),
                _ => {
                    if !out.contains(&t) {
                        out.push(t);
                    }
                }
            }
        }
        out
    }
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    out.sort();
    out
}

fn words(b: &Block, key: &str) -> Option<Vec<String>> {
    b.get_block(key).map(|l| l.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
}

fn numbers(b: &Block, key: &str) -> Option<Vec<(String, f32)>> {
    b.get_block(key)
        .map(|l| l.items.iter().filter_map(|i| Some((i.key?.to_owned(), aoww_types::cast::f64_to_f32(i.value.as_f64()?)))).collect())
}

fn script(b: &Block, key: &str) -> Option<Script> {
    b.get_block(key).map(|x| Script::from_block(x, &HashMap::new()))
}

/// Numeric file constants also appear in native MIO bonuses and positions.
/// Substitute AST scalars using borrowed numeric literals before include/override
/// resolution, so each file retains its own environment and script callbacks.
fn parsed_with_numeric_constants(text: &str) -> Block<'_> {
    let mut root = pdx::parse(text).0;
    let declared: HashMap<&str, &str> =
        root.items.iter().filter_map(|item| Some((item.key.filter(|key| key.starts_with('@'))?, item.value.as_str()?))).collect();
    let resolved: HashMap<&str, &str> = declared
        .iter()
        .filter_map(|(&key, &initial)| {
            let mut value = initial;
            for _ in 0..=declared.len() {
                if value.parse::<f64>().ok().is_some_and(f64::is_finite) {
                    return Some((key, value));
                }
                value = *declared.get(value)?;
            }
            None
        })
        .collect();
    fn visit<'a>(block: &mut Block<'a>, resolved: &HashMap<&'a str, &'a str>) {
        for item in &mut block.items {
            match &mut item.value {
                pdx::Value::Scalar(value) => {
                    if let Some(&literal) = resolved.get(*value) {
                        *value = literal;
                    }
                }
                pdx::Value::Block(child) | pdx::Value::Tagged(_, child) => visit(child, resolved),
                pdx::Value::Quoted(_) => {}
            }
        }
    }
    visit(&mut root, &resolved);
    root
}

/// Applies the keys present in `b` to `t` (a new trait, or one being overridden). Keys listed in
/// `delete_included_values` are reset first.
fn patch_trait(t: &mut MioTrait, b: &Block) {
    for key in words(b, "delete_included_values").unwrap_or_default() {
        match key.as_str() {
            "name" => t.name = None,
            "icon" => t.icon = None,
            "parent" | "any_parent" | "all_parents" => {
                t.parents.clear();
                t.parents_needed = 0;
            }
            "mutually_exclusive" => t.mutually_exclusive.clear(),
            "visible" => t.visible = None,
            "available" => t.available = None,
            "on_complete" => t.on_complete = None,
            "limit_to_equipment_type" => t.limit_to_equipment_type.clear(),
            "equipment_bonus" => t.equipment_bonus.clear(),
            "production_bonus" => t.production_bonus.clear(),
            "organization_modifier" => t.organization_modifier.clear(),
            "relative_position_id" => t.relative_position_id = None,
            "special_trait_background" => t.special = false,
            _ => {}
        }
    }
    if let Some(v) = b.get_str("token") {
        t.token = v.to_owned();
    }
    if let Some(v) = b.get_str("name") {
        t.name = Some(v.to_owned());
    }
    if let Some(v) = b.get_str("icon") {
        t.icon = Some(v.to_owned());
    }
    if let Some(p) = words(b, "any_parent") {
        t.parents = p;
        t.parents_needed = 1;
    }
    if let Some(p) = words(b, "all_parents") {
        t.parents_needed = aoww_types::cast::to_u32(p.len());
        t.parents = p;
    }
    if let Some(p) = b.get_block("parent") {
        t.parents = words(p, "traits").unwrap_or_default();
        t.parents_needed = p
            .get_i64("num_parents_needed")
            .map_or(1, |n| aoww_types::cast::to_u32(n.max(0)))
            .min(aoww_types::cast::to_u32(t.parents.len()));
    }
    if let Some(v) = words(b, "mutually_exclusive") {
        t.mutually_exclusive = v;
    }
    for (key, slot) in [("visible", &mut t.visible), ("available", &mut t.available), ("on_complete", &mut t.on_complete)] {
        if let Some(s) = script(b, key) {
            *slot = Some(s);
        }
    }
    if let Some(v) = words(b, "limit_to_equipment_type") {
        t.limit_to_equipment_type = v;
    }
    for (key, slot) in [
        ("equipment_bonus", &mut t.equipment_bonus),
        ("production_bonus", &mut t.production_bonus),
        ("organization_modifier", &mut t.organization_modifier),
    ] {
        if let Some(v) = numbers(b, key) {
            *slot = v;
        }
    }
    if let Some(p) = b.get_block("position") {
        t.position =
            (aoww_types::cast::f64_to_f32(p.get_f64("x").unwrap_or(0.0)), aoww_types::cast::f64_to_f32(p.get_f64("y").unwrap_or(0.0)));
    }
    if let Some(v) = b.get_str("relative_position_id") {
        t.relative_position_id = Some(v.to_owned());
    }
    if let Some(v) = b.get_str("special_trait_background") {
        t.special = v == "yes";
    }
}

/// Resolves organization `token`, following `include` (at most 8 deep).
fn resolve(token: &str, blocks: &HashMap<&str, &Block>, done: &mut HashMap<String, MioDef>, depth: u32) -> Option<MioDef> {
    if let Some(d) = done.get(token) {
        return Some(d.clone());
    }
    let b = *blocks.get(token)?;
    let included = b.get_str("include");
    let mut d = match included {
        Some(inc) if depth < 8 => resolve(inc, blocks, done, depth + 1)?,
        Some(_) => return None,
        None => MioDef::default(),
    };
    d.token = token.to_owned();
    for key in words(b, "delete_included_values").unwrap_or_default() {
        match key.as_str() {
            "name" => d.name = None,
            "icon" => d.icon = None,
            "allowed" => d.allowed = None,
            "visible" => d.visible = None,
            "available" => d.available = None,
            "equipment_type" => d.equipment_type.clear(),
            "research_categories" => d.research_categories.clear(),
            "research_bonus" => d.research_bonus = None,
            "task_capacity" => d.task_capacity = None,
            "on_design_team_assigned_to_tech" => d.on_design_team_assigned_to_tech = None,
            "on_design_team_assigned_to_variant" => d.on_design_team_assigned_to_variant = None,
            "on_industrial_manufacturer_assigned" => d.on_industrial_manufacturer_assigned = None,
            "on_industrial_manufacturer_unassigned" => d.on_industrial_manufacturer_unassigned = None,
            "on_tech_research_cancelled" => d.on_tech_research_cancelled = None,
            "on_tech_research_completed" => d.on_tech_research_completed = None,
            "initial_trait" => d.initial_trait = None,
            _ => {}
        }
    }
    if let Some(v) = b.get_str("name") {
        d.name = Some(v.to_owned());
    }
    if let Some(v) = b.get_str("icon") {
        d.icon = Some(v.to_owned());
    }
    for (key, slot) in [
        ("allowed", &mut d.allowed),
        ("visible", &mut d.visible),
        ("available", &mut d.available),
        ("on_design_team_assigned_to_tech", &mut d.on_design_team_assigned_to_tech),
        ("on_design_team_assigned_to_variant", &mut d.on_design_team_assigned_to_variant),
        ("on_industrial_manufacturer_assigned", &mut d.on_industrial_manufacturer_assigned),
        ("on_industrial_manufacturer_unassigned", &mut d.on_industrial_manufacturer_unassigned),
        ("on_tech_research_cancelled", &mut d.on_tech_research_cancelled),
        ("on_tech_research_completed", &mut d.on_tech_research_completed),
    ] {
        if let Some(s) = script(b, key) {
            *slot = Some(s);
        }
    }
    if let Some(v) = words(b, "equipment_type") {
        d.equipment_type = v;
    }
    if let Some(v) = words(b, "research_categories") {
        d.research_categories = v;
    }
    if let Some(v) = b.get_f64("research_bonus") {
        d.research_bonus = Some(aoww_types::cast::f64_to_f32(v));
    }
    if let Some(v) = b.get_i64("task_capacity") {
        d.task_capacity = i32::try_from(v).ok();
    }
    if let Some(it) = b.get_block("initial_trait") {
        let t = d.initial_trait.get_or_insert_with(|| MioTrait { token: "initial_trait".into(), ..Default::default() });
        patch_trait(t, it);
    }
    for item in &b.items {
        let (Some(key), Some(tb)) = (item.key, item.value.as_block()) else {
            if item.key == Some("remove_trait")
                && let Some(t) = item.value.as_str()
            {
                d.traits.retain(|x| x.token != t);
            }
            continue;
        };
        match key {
            "trait" | "add_trait" => {
                let mut t = MioTrait::default();
                patch_trait(&mut t, tb);
                if !t.token.is_empty() {
                    d.traits.retain(|x| x.token != t.token);
                    d.traits.push(t);
                }
            }
            "remove_trait" => {
                let gone: Vec<String> = tb.values().filter_map(|v| v.as_str().map(str::to_owned)).collect();
                d.traits.retain(|x| !gone.contains(&x.token));
            }
            "override_trait" => {
                if let Some(t) = tb.get_str("token").and_then(|tok| d.traits.iter_mut().find(|x| x.token == tok)) {
                    patch_trait(t, tb);
                }
            }
            _ => {}
        }
    }
    done.insert(token.to_owned(), d.clone());
    Some(d)
}

/// Loads the organizations and the equipment groups. A missing folder means none.
pub fn load(game_dir: &Path) -> MioData {
    let read = |dir: &str| -> Vec<String> { files(&game_dir.join(dir)).iter().filter_map(|p| pdx::read_text(p).ok()).collect() };
    let mut data = from_texts(&read("common/equipment_groups"), &read("common/military_industrial_organization/organizations"));
    data.load_policy_texts(&read("common/military_industrial_organization/policies"));
    data
}

/// Builds the data from the texts of equipment group files and organization files (in load order).
pub fn from_texts(group_texts: &[String], org_texts: &[String]) -> MioData {
    let mut data = MioData::default();
    for src in group_texts {
        let root = parsed_with_numeric_constants(src);
        for item in &root.items {
            if let (Some(name), Some(b)) = (item.key, item.value.as_block())
                && let Some(types) = words(b, "equipment_type")
            {
                data.groups.insert(name.to_owned(), types);
            }
        }
    }
    let roots: Vec<Block> = org_texts.iter().map(|t| parsed_with_numeric_constants(t)).collect();
    let mut order: Vec<&str> = Vec::new();
    let mut blocks: HashMap<&str, &Block> = HashMap::new();
    for root in &roots {
        for item in &root.items {
            if let (Some(name), Some(b)) = (item.key, item.value.as_block())
                && blocks.insert(name, b).is_none()
            {
                order.push(name);
            }
        }
    }
    let mut done = HashMap::new();
    for token in order {
        if let Some(d) = resolve(token, &blocks, &mut done, 0) {
            data.by_token.insert(d.token.clone(), aoww_types::cast::to_u16(data.organizations.len()));
            data.organizations.push(d);
        }
    }
    data
}

#[cfg(test)]
#[path = "mio_unit_tests.rs"]
mod tests;
