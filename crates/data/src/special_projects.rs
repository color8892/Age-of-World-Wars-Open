//! Special projects (`common/special_projects`): specializations, projects, prototype rewards,
//! the facility buildings that research them (`common/buildings`, `specialization = { ... }`),
//! scientist traits (`common/scientist_traits`) and the script constants their scripts use
//! (`common/script_constants`). See docs/scripting.md.
use crate::pdx::{self, Block, Script};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// What a project gives on completion (`project_output`) or a reward option on an iteration
/// (`iteration_output`). Equipment, module and battalion unlocks and the battalion bonuses live
/// in a hidden technology (`sp:<id>`), the container the game's design notes propose; it is
/// marked researched when the output fires.
#[derive(Clone, Debug, Default)]
pub struct SpOutput {
    pub country_effects: Option<Script>,
    pub facility_state_effects: Option<Script>,
    pub scientist_effects: Option<Script>,
    pub equipment_bonus: Option<Script>,
    pub tech: Option<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct RewardOption {
    pub token: String,
    pub default: bool,
    pub ai_chance: Option<Script>,
    pub output: SpOutput,
}

/// A prototype reward: generic (`prototype_rewards`) or a project's own (`unique_prototype_rewards`).
#[derive(Clone, Debug, Default)]
pub struct PrototypeReward {
    pub id: String,
    pub fire_only_once: bool,
    /// `threshold = { min max }` on the prototype progress, (min, max] in percent.
    pub threshold: Option<(f64, f64)>,
    pub weight: Option<Script>,
    pub allowed: Option<Script>,
    pub options: Vec<RewardOption>,
}

impl PrototypeReward {
    /// The option taken when nobody chooses: the one marked `default`, else the first.
    pub fn default_option(&self) -> usize {
        self.options.iter().position(|o| o.default).unwrap_or(0)
    }
}

#[derive(Clone, Debug)]
pub enum Cost {
    Fixed(f64),
    /// `{ base modifier = { add ... } }`, evaluated like an `ai_will_do` block.
    Scripted(Script),
}

#[derive(Clone, Debug, Default)]
pub struct ProjectDef {
    pub id: String,
    pub specialization: u8,
    pub allowed: Option<Script>,
    pub available: Option<Script>,
    pub visible: Option<Script>,
    pub breakthrough_cost: Vec<(u8, Cost)>,
    /// Days per prototype iteration.
    pub prototype_time: u32,
    /// Progress (percent) one iteration gains, drawn between these.
    pub complexity: (f64, f64),
    /// Daily resources (`resource_cost`), as (index into `sim::res`, amount).
    pub resources: Vec<(usize, f64)>,
    pub parents: Vec<u16>,
    pub output: SpOutput,
    pub rewards: Vec<u16>,
    pub ai_will_do: Option<Script>,
    pub empty_reward_weight: Option<Script>,
    pub tags: Vec<String>,
}

/// A scientist trait's modifiers (`modifier = { ... }`).
#[derive(Clone, Debug, Default)]
pub struct ScientistTrait {
    pub id: String,
    /// Empty: every specialization.
    pub specializations: Vec<u8>,
    pub special_project_speed_factor: f64,
    pub scientist_xp_gain_factor: f64,
    pub scientist_breakthrough_bonus_factor: f64,
    pub scientist_research_bonus_factor: f64,
    pub facility_supply_consumption_factor: f64,
    pub speed_modifiers: HashMap<String, f64>,
    pub available: Option<Script>,
}

#[derive(Clone, Debug, Default)]
pub struct SpecialProjectData {
    pub specializations: Vec<String>,
    /// Facility building -> specialization.
    pub facilities: Vec<(String, u8)>,
    pub projects: Vec<ProjectDef>,
    pub project_index: HashMap<String, u16>,
    pub rewards: Vec<PrototypeReward>,
    /// Generic and named unique rewards by token.
    pub reward_index: HashMap<String, u16>,
    pub traits: Vec<ScientistTrait>,
    pub trait_index: HashMap<String, u16>,
    /// `common/script_constants`, flattened: `sp_time.prototype.short` -> 45.
    pub constants: HashMap<String, f64>,
    /// Constants with `min`/`max`: `sp_complexity.small` -> (15, 25).
    pub ranges: HashMap<String, (f64, f64)>,
    /// Per technology: a bit per specialization its `special_project_specialization` names.
    pub tech_specializations: Vec<u32>,
}

impl SpecialProjectData {
    pub fn specialization(&self, id: &str) -> Option<u8> {
        self.specializations.iter().position(|s| s == id).map(|i| aoww_types::cast::to_u8(i))
    }
    pub fn project(&self, id: &str) -> Option<u16> {
        self.project_index.get(id.strip_prefix("sp:").unwrap_or(id)).copied()
    }
    pub fn facility_specialization(&self, building: &str) -> Option<u8> {
        self.facilities.iter().find(|(b, _)| b == building).map(|&(_, s)| s)
    }
    /// A number written directly or as a script constant (`constant:sp_progress.gain.low`,
    /// `sp_breakthrough_progress.medium`).
    pub fn number(&self, s: &str) -> Option<f64> {
        s.parse().ok().or_else(|| self.constants.get(s.strip_prefix("constant:").unwrap_or(s)).copied())
    }
}

fn texts(dir: &Path) -> Result<Vec<String>, String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(Vec::new()) };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    files.sort();
    files
        .iter()
        .map(|p| {
            let text = pdx::read_text(p).map_err(|e| format!("cannot read special-project data {}: {e}", p.display()))?;
            let (_, warnings) = pdx::parse(&text);
            if !warnings.is_empty() {
                return Err(format!("malformed special-project data {}: {warnings:?}", p.display()));
            }
            Ok(text)
        })
        .collect()
}

fn at_constants<'a>(root: &Block<'a>) -> HashMap<&'a str, f64> {
    root.items.iter().filter_map(|i| Some((i.key.filter(|k| k.starts_with('@'))?, i.value.as_str()?.parse().ok()?))).collect()
}

fn flatten(prefix: &str, b: &Block, constants: &mut HashMap<String, f64>, ranges: &mut HashMap<String, (f64, f64)>) {
    if let (Some(min), Some(max)) = (b.get_f64("min"), b.get_f64("max")) {
        ranges.insert(prefix.to_owned(), (min, max));
    }
    for item in &b.items {
        let Some(k) = item.key.filter(|&k| k != "schema") else { continue };
        let key = format!("{prefix}.{k}");
        if let Some(sub) = item.value.as_block() {
            flatten(&key, sub, constants, ranges);
        } else if let Some(v) = item.value.as_f64() {
            constants.insert(key, v);
        }
    }
}

/// `limit = { has_dlc = ... }` on an unlock: only DLC checks are allowed there.
fn dlc_limit(limit: &Block, dlcs: &HashSet<String>) -> bool {
    crate::characters::instance_dlc_allowed(limit, dlcs) == Some(true)
}

fn unlocks(b: &Block, key: &str, dlcs: &HashSet<String>) -> Vec<String> {
    b.get_all(key)
        .filter_map(|v| v.as_block())
        .filter(|l| l.get_block("limit").is_none_or(|limit| dlc_limit(limit, dlcs)))
        .flat_map(|l| l.items.iter().filter(|i| i.key.is_none()).filter_map(|i| i.value.as_str()).map(str::to_owned))
        .collect()
}

/// The hidden technology for an output's unlocks and battalion bonuses, if it has any.
fn output_tech(id: &str, b: &Block, dlcs: &HashSet<String>, tech: &mut crate::tech::TechData) -> Option<u16> {
    let enables = unlocks(b, "enable_equipments", dlcs);
    let enables_modules = unlocks(b, "enable_equipment_modules", dlcs);
    let enables_subunits = unlocks(b, "enable_subunits", dlcs);
    let mut sub_unit_modifiers: BTreeMap<String, crate::units_data::SubUnitModifier> = BTreeMap::new();
    for bonus in b.get_all("sub_unit_bonus").chain(b.get_all("unit_bonus")).filter_map(|v| v.as_block()) {
        for item in &bonus.items {
            let (Some(key), Some(sub)) = (item.key, item.value.as_block()) else { continue };
            if let Some(m) = crate::units_data::parse_sub_unit_modifier(sub) {
                sub_unit_modifiers.entry(key.to_owned()).or_default().add(&m);
            }
            crate::units_data::collect_battalion_mults(key, sub, &mut sub_unit_modifiers);
        }
    }
    if enables.is_empty() && enables_modules.is_empty() && enables_subunits.is_empty() && sub_unit_modifiers.is_empty() {
        return None;
    }
    let index = aoww_types::cast::to_u16(tech.techs.len());
    let never = Script::from_block(&pdx::parse("always = no").0, &HashMap::new());
    tech.techs.push(crate::tech::Technology {
        id: format!("sp:{id}"),
        allow: Some(never),
        start_year: 1936,
        enables,
        enables_modules,
        enables_subunits,
        sub_unit_modifiers,
        ..Default::default()
    });
    tech.id_to_index.insert(format!("sp:{id}"), index);
    Some(index)
}

fn output(id: &str, b: Option<&Block>, consts: &HashMap<&str, f64>, dlcs: &HashSet<String>, tech: &mut crate::tech::TechData) -> SpOutput {
    let Some(b) = b else { return SpOutput::default() };
    let script = |k: &str| b.get_block(k).map(|x| Script::from_block(x, consts));
    SpOutput {
        country_effects: script("country_effects"),
        facility_state_effects: script("facility_state_effects"),
        scientist_effects: script("scientist_effects"),
        equipment_bonus: script("equipment_bonus"),
        tech: output_tech(id, b, dlcs, tech),
    }
}

fn reward(id: &str, b: &Block, consts: &HashMap<&str, f64>, dlcs: &HashSet<String>, tech: &mut crate::tech::TechData) -> PrototypeReward {
    let script = |k: &str| b.get_block(k).map(|x| Script::from_block(x, consts));
    let mut options: Vec<RewardOption> = b
        .get_all("option")
        .filter_map(|v| v.as_block())
        .map(|o| {
            let token = o.get_str("token").unwrap_or(id).to_owned();
            RewardOption {
                output: output(&format!("{id}.{token}"), o.get_block("iteration_output"), consts, dlcs, tech),
                default: o.get_str("default") == Some("yes"),
                ai_chance: o.get_block("ai_chance").map(|x| Script::from_block(x, consts)),
                token,
            }
        })
        .collect();
    // The single-outcome form: `iteration_output` directly in the reward.
    if options.is_empty() {
        options.push(RewardOption {
            token: id.to_owned(),
            default: true,
            ai_chance: None,
            output: output(id, b.get_block("iteration_output"), consts, dlcs, tech),
        });
    }
    let number = |v: Option<&pdx::Value>| v.and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok().or_else(|| consts.get(s).copied()));
    PrototypeReward {
        id: id.to_owned(),
        fire_only_once: b.get_str("fire_only_once") == Some("yes"),
        threshold: b.get_block("threshold").map(|t| (number(t.get("min")).unwrap_or(0.0), number(t.get("max")).unwrap_or(100.0))),
        weight: script("weight"),
        allowed: script("allowed"),
        options,
    }
}

pub fn load(game_dir: &Path, dlcs: &HashSet<String>, tech: &mut crate::tech::TechData) -> Result<SpecialProjectData, String> {
    let texts_in = |sub: &str| texts(&game_dir.join(sub));
    let sources = Sources {
        constants: texts_in("common/script_constants")?,
        specializations: texts_in("common/special_projects/specialization")?,
        buildings: texts_in("common/buildings")?,
        traits: texts_in("common/scientist_traits")?,
        rewards: texts_in("common/special_projects/prototype_rewards")?,
        projects: texts_in("common/special_projects/projects")?,
    };
    from_texts(&sources, dlcs, tech)
}

/// The files' contents, by folder.
#[derive(Default)]
pub struct Sources {
    pub constants: Vec<String>,
    pub specializations: Vec<String>,
    pub buildings: Vec<String>,
    pub traits: Vec<String>,
    pub rewards: Vec<String>,
    pub projects: Vec<String>,
}

pub fn from_texts(src: &Sources, dlcs: &HashSet<String>, tech: &mut crate::tech::TechData) -> Result<SpecialProjectData, String> {
    let texts_in = |sub: &str| -> &Vec<String> {
        match sub {
            "common/script_constants" => &src.constants,
            "common/special_projects/specialization" => &src.specializations,
            "common/buildings" => &src.buildings,
            "common/scientist_traits" => &src.traits,
            "common/special_projects/prototype_rewards" => &src.rewards,
            _ => &src.projects,
        }
    };
    let mut data = SpecialProjectData::default();
    for text in texts_in("common/script_constants") {
        let (root, _) = pdx::parse(text);
        for item in &root.items {
            if let (Some(k), Some(b)) = (item.key, item.value.as_block()) {
                flatten(k, b, &mut data.constants, &mut data.ranges);
            }
        }
    }
    for text in texts_in("common/special_projects/specialization") {
        let (root, _) = pdx::parse(text);
        for item in &root.items {
            if let (Some(k), Some(_)) = (item.key, item.value.as_block())
                && !data.specializations.iter().any(|s| s == k)
            {
                data.specializations.push(k.to_owned());
            }
        }
    }
    for text in texts_in("common/buildings") {
        let (root, _) = pdx::parse(text);
        let all = root.get_block("buildings").unwrap_or(&root);
        for item in &all.items {
            let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let Some(spec) = b.get_block("specialization").and_then(|s| s.values().find_map(|v| v.as_str())) else { continue };
            if let Some(s) = data.specialization(spec) {
                data.facilities.push((name.to_owned(), s));
            }
        }
    }
    for text in texts_in("common/scientist_traits") {
        let (root, _) = pdx::parse(text);
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let m = b.get_block("modifier");
            let f = |k: &str| m.and_then(|m| m.get_f64(k)).unwrap_or(0.0);
            let t = ScientistTrait {
                id: id.to_owned(),
                specializations: b
                    .get_block("specialization")
                    .map(|s| s.values().filter_map(|v| data.specialization(v.as_str()?)).collect())
                    .unwrap_or_default(),
                special_project_speed_factor: f("special_project_speed_factor") + f("special_project_prototype_speed_factor"),
                scientist_xp_gain_factor: f("scientist_xp_gain_factor"),
                scientist_breakthrough_bonus_factor: f("scientist_breakthrough_bonus_factor"),
                scientist_research_bonus_factor: f("scientist_research_bonus_factor"),
                facility_supply_consumption_factor: f("special_project_facility_supply_consumption_factor"),
                speed_modifiers: m
                    .map(|m| {
                        m.items
                            .iter()
                            .filter_map(|i| {
                                let k = i.key?;
                                (k.starts_with("sp_tag_") || k.starts_with("specialization_"))
                                    .then(|| Some((k.to_owned(), i.value.as_str()?.parse::<f64>().ok()?)))
                                    .flatten()
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                available: b.get_block("available").map(|s| Script::from_block(s, &Default::default())),
            };
            data.trait_index.insert(t.id.clone(), aoww_types::cast::to_u16(data.traits.len()));
            data.traits.push(t);
        }
    }
    // Script constants appear as plain words in these files' values.
    let sc: HashMap<String, f64> = data.constants.iter().flat_map(|(k, &v)| [(k.clone(), v), (format!("constant:{k}"), v)]).collect();
    for text in texts_in("common/special_projects/prototype_rewards") {
        let (root, _) = pdx::parse(text);
        let mut consts = at_constants(&root);
        consts.extend(sc.iter().map(|(k, &v)| (k.as_str(), v)));
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
            if id.starts_with('@') {
                continue;
            }
            let r = reward(id, b, &consts, dlcs, tech);
            data.reward_index.insert(id.to_owned(), aoww_types::cast::to_u16(data.rewards.len()));
            data.rewards.push(r);
        }
    }
    let mut parents: Vec<Vec<String>> = Vec::new();
    let (specs, constants, ranges) = (data.specializations.clone(), data.constants.clone(), data.ranges.clone());
    let spec_of = |s: &str| specs.iter().position(|x| x == s).map(|i| aoww_types::cast::to_u8(i));
    for text in texts_in("common/special_projects/projects") {
        let (root, _) = pdx::parse(text);
        let mut consts = at_constants(&root);
        consts.extend(sc.iter().map(|(k, &v)| (k.as_str(), v)));
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
            if id.starts_with('@') {
                continue;
            }
            let Some(spec) = b.get_str("specialization").and_then(spec_of) else { continue };
            let script = |k: &str| b.get_block(k).map(|x| Script::from_block(x, &consts));
            let number = |s: &str| s.parse::<f64>().ok().or_else(|| constants.get(s).copied());
            let complexity = match b.get_str("complexity") {
                Some(s) => ranges.get(s).copied().or_else(|| number(s).map(|n| (n, n))),
                None => None,
            }
            .filter(|&(lo, hi)| lo > 0.0 && hi >= lo)
            .unwrap_or((100.0, 100.0));
            let breakthrough_cost = b
                .get_block("breakthrough_cost")
                .map(|c| {
                    c.items
                        .iter()
                        .filter_map(|i| {
                            let s = spec_of(i.key?)?;
                            Some((
                                s,
                                match &i.value {
                                    pdx::Value::Block(x) | pdx::Value::Tagged(_, x) => Cost::Scripted(Script::from_block(x, &consts)),
                                    v => Cost::Fixed(v.as_str().and_then(number)?),
                                },
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let resources = match b.get("resource_cost") {
                None => Vec::new(),
                Some(value) => {
                    let cost = value.as_block().ok_or_else(|| format!("{id}: resource_cost must be a block"))?;
                    let resources = cost.get_block("resources").ok_or_else(|| format!("{id}: resource_cost requires resources"))?;
                    let mut amounts = BTreeMap::new();
                    for item in &resources.items {
                        let name = item.key.ok_or_else(|| format!("{id}: unnamed project resource"))?;
                        let resource = aoww_types::res::NAMES
                            .iter()
                            .position(|&known| known == name)
                            .ok_or_else(|| format!("{id}: unknown project resource {name}"))?;
                        let amount = item
                            .value
                            .as_str()
                            .and_then(|s| number(s.strip_prefix("constant:").unwrap_or(s)).or_else(|| consts.get(s).copied()))
                            .filter(|amount| amount.is_finite() && *amount >= 0.0)
                            .ok_or_else(|| format!("{id}: invalid project resource amount for {name}"))?;
                        if amounts.insert(resource, amount).is_some() {
                            return Err(format!("{id}: duplicate project resource {name}"));
                        }
                    }
                    amounts.into_iter().collect()
                }
            };
            let mut rewards: Vec<u16> = Vec::new();
            if let Some(u) = b.get_block("unique_prototype_rewards") {
                for (n, item) in u.items.iter().enumerate() {
                    let Some(rb) = item.value.as_block() else { continue };
                    let rid = item.key.map_or_else(|| format!("{id}.unique_{n}"), str::to_owned);
                    let r = reward(&rid, rb, &consts, dlcs, tech);
                    let index = aoww_types::cast::to_u16(data.rewards.len());
                    if item.key.is_some() {
                        data.reward_index.insert(rid, index);
                    }
                    data.rewards.push(r);
                    rewards.push(index);
                }
            }
            if let Some(g) = b.get_block("generic_prototype_rewards") {
                rewards.extend(g.values().filter_map(|v| data.reward_index.get(v.as_str()?).copied()));
            }
            parents.push(
                b.get_block("special_project_parent")
                    .map(|p| p.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default(),
            );
            let p = ProjectDef {
                id: id.to_owned(),
                specialization: spec,
                allowed: script("allowed"),
                available: script("available"),
                visible: script("visible"),
                breakthrough_cost,
                prototype_time: aoww_types::cast::f64_to_u32(
                    b.get_str("prototype_time").and_then(number).filter(|&d| d >= 1.0).unwrap_or(1.0),
                ),
                complexity,
                resources,
                parents: Vec::new(),
                output: output(id, b.get_block("project_output"), &consts, dlcs, tech),
                rewards,
                ai_will_do: script("ai_will_do"),
                empty_reward_weight: script("empty_reward_weight"),
                tags: b
                    .get_all("project_tags")
                    .chain(b.get_all("tags"))
                    .flat_map(|value| {
                        if let Some(tag) = value.as_str() {
                            vec![tag.to_owned()]
                        } else {
                            value
                                .as_block()
                                .map_or_else(Vec::new, |tags| tags.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        }
                    })
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            };
            data.project_index.insert(p.id.clone(), aoww_types::cast::to_u16(data.projects.len()));
            data.projects.push(p);
        }
    }
    for (p, names) in data.projects.iter_mut().zip(parents) {
        p.parents = names.iter().filter_map(|n| data.project_index.get(n).copied()).collect();
    }
    data.tech_specializations = tech
        .techs
        .iter()
        .map(|t| t.special_project_specialization.iter().filter_map(|s| data.specialization(s)).fold(0u32, |m, s| m | 1 << s))
        .collect();
    Ok(data)
}

#[cfg(test)]
#[path = "special_projects_resource_tests.rs"]
mod resource_tests;
