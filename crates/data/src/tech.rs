//! Technology trees and research from `common/technologies/*.txt`.
//!
//! Technologies have research costs (base days ~ cost x 100), start years
//! (ahead-of-time penalties), dependency paths (`leads_to_tech`), sub-technologies,
//! mutual exclusions (`XOR`), folders, categories, and bonuses.

use crate::pdx::{self, Block};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Technology {
    pub tactics: Vec<String>,
    pub id: String,
    pub folder: String,
    /// Name of the loaded `common/technologies` file; static classification
    /// evidence for technologies whose native definition has no folder.
    pub source_file: String,
    /// `sub_technologies` parents, kept separate from research prerequisites.
    pub sub_technology_parents: Vec<u16>,
    pub x: i32,
    pub y: i32,
    pub start_year: i32,
    pub research_cost: f32,
    /// Technologies that must be researched before this one can be started.
    pub prerequisites: Vec<u16>,
    /// Technologies unlocked for research by completing this one.
    pub leads_to: Vec<u16>,
    /// Technologies mutually exclusive with this one.
    pub xor: Vec<u16>,
    pub ai_weight: f32,
    /// The `ai_will_do` block: `factor` is the base, each `modifier` scales or adds while its conditions hold.
    pub ai_will_do: Option<crate::pdx::Script>,
    pub categories: Vec<String>,
    pub allow: Option<crate::pdx::Script>,

    // Stat bonuses:
    pub research_speed: f32,
    pub factory_output: f32,
    pub civ_speed: f32,
    pub soft_attack: f32,
    pub hard_attack: f32,
    pub defense: f32,
    /// Equipment this technology unlocks (`enable_equipments`).
    pub enables: Vec<String>,
    /// Battalion and support company types unlocked by `enable_subunits`.
    pub enables_subunits: Vec<String>,
    /// Installed modules unlocked by enable_equipment_modules.
    pub enables_modules: Vec<String>,
    /// Technology-specific building level caps (`enable_building`).
    pub enables_buildings: Vec<(String, u8)>,
    /// Rubber this technology adds to each synthetic refinery level (`modify_building_resources`).
    pub refinery_rubber: i32,
    /// Sub-unit or category modifiers granted by this technology.
    pub sub_unit_modifiers: std::collections::BTreeMap<String, crate::units_data::SubUnitModifier>,
    /// Country-scoped invasion modifiers, kept separate from battalion bonuses.
    pub country_modifiers: crate::modifiers::CountryMods,
    /// Original ordinary acceptance inputs, separate from the f32 whitelist.
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: crate::modifiers::FixedModifiers,
    pub special_project_speed_modifiers: std::collections::BTreeMap<String, f64>,
    /// Specializations whose breakthroughs researching it advances (`special_project_specialization`).
    pub special_project_specialization: Vec<String>,
}

impl Default for Technology {
    fn default() -> Self {
        Self {
            tactics: Vec::new(),
            id: String::new(),
            folder: String::new(),
            source_file: String::new(),
            sub_technology_parents: Vec::new(),
            x: 0,
            y: 0,
            start_year: 0,
            research_cost: 0.0,
            prerequisites: Vec::new(),
            leads_to: Vec::new(),
            xor: Vec::new(),
            ai_weight: 0.0,
            ai_will_do: None,
            categories: Vec::new(),
            allow: None,
            research_speed: 0.0,
            factory_output: 0.0,
            civ_speed: 0.0,
            soft_attack: 0.0,
            hard_attack: 0.0,
            defense: 0.0,
            enables: Vec::new(),
            enables_subunits: Vec::new(),
            enables_modules: Vec::new(),
            enables_buildings: Vec::new(),
            refinery_rubber: 0,
            sub_unit_modifiers: std::collections::BTreeMap::new(),
            country_modifiers: Default::default(),
            ideology_acceptance: Default::default(),
            special_project_speed_modifiers: Default::default(),
            special_project_specialization: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TechData {
    pub techs: Vec<Technology>,
    pub id_to_index: HashMap<String, u16>,
}

/// Derived country totals, accumulated once per researched catalog entry in a
/// fixed order. Acquisition order and duplicate history names are not state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResearchBonuses {
    pub research_speed: f32,
    pub factory_output: f32,
    pub civ_speed: f32,
    pub soft_attack: f32,
    pub hard_attack: f32,
    pub defense: f32,
}

impl crate::aircraft_data::TechUnlockSource for TechData {
    fn for_each_unlock(&self, f: &mut dyn FnMut(u16, &[String], &[String])) {
        for (i, t) in self.techs.iter().enumerate() {
            f(aoww_types::cast::to_u16(i), &t.enables, &t.enables_modules);
        }
    }
}

impl crate::units_data::SubUnitUnlockSource for TechData {
    fn subunit_unlocked(&self, researched: &[bool], name: &str) -> bool {
        TechData::subunit_unlocked(self, researched, name)
    }

    fn subunit_explicitly_enabled(&self, researched: &[bool], name: &str) -> bool {
        self.techs.iter().zip(researched).any(|(t, &done)| done && t.enables_subunits.iter().any(|s| s == name))
    }
}

impl TechData {
    pub fn researched_bonuses(&self, researched: &[bool]) -> ResearchBonuses {
        let mut result = ResearchBonuses::default();
        for (tech, &done) in self.techs.iter().zip(researched) {
            if !done {
                continue;
            }
            result.research_speed += tech.research_speed;
            result.factory_output += tech.factory_output;
            result.civ_speed += tech.civ_speed;
            result.soft_attack += tech.soft_attack;
            result.hard_attack += tech.hard_attack;
            result.defense += tech.defense;
        }
        result
    }

    /// A declared building gate starts locked; researched alternatives raise
    /// it to their highest level, never past the building's own source cap.
    pub fn building_level_cap(&self, researched: &[bool], name: &str, source_cap: u8) -> u8 {
        let mut gated = false;
        let mut cap = 0;
        for (i, tech) in self.techs.iter().enumerate() {
            for (building, level) in &tech.enables_buildings {
                if building != name {
                    continue;
                }
                gated = true;
                if researched.get(i).copied().unwrap_or(false) {
                    cap = cap.max(*level);
                }
            }
        }
        if gated { cap.min(source_cap) } else { source_cap }
    }
    /// A type with no technology prerequisite in the loaded scripts remains
    /// available; otherwise at least one unlocking technology is required.
    pub fn subunit_unlocked(&self, researched: &[bool], name: &str) -> bool {
        let mut has_unlock = false;
        for (index, tech) in self.techs.iter().enumerate() {
            if tech.enables_subunits.iter().any(|unit| unit == name) {
                has_unlock = true;
                if researched.get(index).copied().unwrap_or(false) {
                    return true;
                }
            }
        }
        !has_unlock
    }

    /// Modules without a declared research gate are available by default.
    /// Alternative technologies unlock the exact module independently.
    pub fn module_unlocked(&self, researched: &[bool], name: &str) -> bool {
        let mut gated = false;
        for (index, tech) in self.techs.iter().enumerate() {
            if tech.enables_modules.iter().any(|m| m == name) {
                gated = true;
                if researched.get(index).copied().unwrap_or(false) {
                    return true;
                }
            }
        }
        !gated
    }

    pub fn index(&self, id: &str) -> Option<u16> {
        self.id_to_index.get(id).copied()
    }

    pub fn get(&self, idx: u16) -> Option<&Technology> {
        self.techs.get(idx as usize)
    }

    /// Whether technology `idx` can be researched given the country's researched list.
    pub fn available(&self, researched: &[bool], idx: u16) -> bool {
        let Some(t) = self.get(idx) else { return false };
        if researched.get(idx as usize).copied().unwrap_or(false) {
            return false;
        }
        if t.xor.iter().any(|&x| researched.get(x as usize).copied().unwrap_or(false)) {
            return false;
        }
        if !t.prerequisites.is_empty() && !t.prerequisites.iter().all(|&p| researched.get(p as usize).copied().unwrap_or(false)) {
            return false;
        }
        true
    }

    /// Calculates required research days considering ahead-of-time penalty and speed bonuses.
    pub fn research_days(&self, idx: u16, current_year: i32, bonus_speed: f32) -> u32 {
        let Some(t) = self.get(idx) else { return 100 };
        let base_days = (t.research_cost * 100.0).max(30.0);
        let aot_penalty = if t.start_year > current_year { 1.0 + 2.0 * (t.start_year - current_year) as f32 } else { 1.0 };
        let speed = (1.0 + bonus_speed).max(0.1);
        aoww_types::cast::f32_to_u32(((base_days * aot_penalty) / speed).max(15.0).round())
    }
}

/// A raw parsed tech before indices are linked.
struct RawTech {
    tactics: Vec<String>,
    id: String,
    folder: String,
    source_file: String,
    sub_tech_ids: Vec<String>,
    x: i32,
    y: i32,
    start_year: i32,
    research_cost: f32,
    leads_to_ids: Vec<String>,
    xor_ids: Vec<String>,
    ai_weight: f32,
    ai_will_do: Option<pdx::Script>,
    categories: Vec<String>,
    allow: Option<crate::pdx::Script>,
    research_speed: f32,
    factory_output: f32,
    civ_speed: f32,
    soft_attack: f32,
    hard_attack: f32,
    defense: f32,
    enables: Vec<String>,
    enables_subunits: Vec<String>,
    enables_modules: Vec<String>,
    enables_buildings: Vec<(String, u8)>,
    refinery_rubber: i32,
    sub_unit_modifiers: std::collections::BTreeMap<String, crate::units_data::SubUnitModifier>,
    country_modifiers: crate::modifiers::CountryMods,
    ideology_acceptance: crate::modifiers::FixedModifiers,
    special_project_speed_modifiers: std::collections::BTreeMap<String, f64>,
    special_project_specialization: Vec<String>,
}

fn constants<'a>(root: &Block<'a>) -> HashMap<&'a str, f64> {
    let mut map = crate::numeric_constants::numeric_constants(root);
    if let Some(tech_blk) = root.get_block("technologies") {
        crate::numeric_constants::extend_numeric_constants(tech_blk, &mut map);
    }
    map
}

fn number(v: &pdx::Value, consts: &HashMap<&str, f64>) -> Option<f64> {
    let s = v.as_str()?;
    s.parse().ok().or_else(|| consts.get(s).copied())
}

fn parse_tech_block(id: &str, blk: &Block, consts: &HashMap<&str, f64>) -> Result<RawTech, String> {
    let start_year = aoww_types::cast::f64_to_i32(blk.get("start_year").and_then(|v| number(v, consts)).unwrap_or(1936.0));
    let research_cost = aoww_types::cast::f64_to_f32(blk.get("research_cost").and_then(|v| number(v, consts)).unwrap_or(1.5));

    let mut folder = String::new();
    let (mut x, mut y) = (0, 0);
    if let Some(f) = blk.get_block("folder") {
        folder = f.get_str("name").unwrap_or_default().to_owned();
        if let Some(pos) = f.get_block("position") {
            x = aoww_types::cast::f64_to_i32(pos.get("x").and_then(|v| number(v, consts)).unwrap_or(0.0));
            y = aoww_types::cast::f64_to_i32(pos.get("y").and_then(|v| number(v, consts)).unwrap_or(0.0));
        }
    }

    let mut leads_to_ids = Vec::new();
    let mut sub_tech_ids = Vec::new();
    for p in blk.get_all("path").filter_map(|v| v.as_block()) {
        if let Some(target) = p.get_str("leads_to_tech") {
            leads_to_ids.push(target.to_owned());
        }
    }
    if let Some(subs) = blk.get_block("sub_technologies") {
        for item in &subs.items {
            if let Some(key) = item.key {
                leads_to_ids.push(key.to_owned());
                sub_tech_ids.push(key.to_owned());
            } else if let Some(s) = item.value.as_str() {
                leads_to_ids.push(s.to_owned());
                sub_tech_ids.push(s.to_owned());
            }
        }
    }

    let mut xor_ids = Vec::new();
    for xor_blk in blk.get_all("xor").chain(blk.get_all("XOR")).filter_map(|v| v.as_block()) {
        for item in &xor_blk.items {
            if let Some(k) = item.key {
                xor_ids.push(k.to_owned());
            } else if let Some(s) = item.value.as_str() {
                xor_ids.push(s.to_owned());
            }
        }
    }

    let mut categories = Vec::new();
    if let Some(cat) = blk.get_block("categories") {
        for item in &cat.items {
            if let Some(k) = item.key {
                categories.push(k.to_owned());
            } else if let Some(s) = item.value.as_str() {
                categories.push(s.to_owned());
            }
        }
    }

    let ai_weight = aoww_types::cast::f64_to_f32(
        blk.get_block("ai_will_do").and_then(|b| b.get("factor").or_else(|| b.get("base"))).and_then(|v| number(v, consts)).unwrap_or(1.0),
    );

    let research_speed = aoww_types::cast::f64_to_f32(blk.get_f64("research_speed_factor").unwrap_or(0.0));
    let factory_output = aoww_types::cast::f64_to_f32(
        blk.get_f64("industrial_capacity_factory").unwrap_or(0.0)
            + blk.get_f64("production_factory_max_efficiency_factor").unwrap_or(0.0) * 0.5,
    );
    let civ_speed = aoww_types::cast::f64_to_f32(blk.get_f64("production_speed_industrial_complex_factor").unwrap_or(0.0));
    let soft_attack = aoww_types::cast::f64_to_f32(
        blk.get_f64("army_infantry_attack_factor").unwrap_or(0.0)
            + blk.get_f64("army_attack_factor").unwrap_or(0.0)
            + blk.get_f64("soft_attack").unwrap_or(0.0),
    );
    let hard_attack = aoww_types::cast::f64_to_f32(blk.get_f64("hard_attack").unwrap_or(0.0) + blk.get_f64("ap_attack").unwrap_or(0.0));
    let defense = aoww_types::cast::f64_to_f32(
        blk.get_f64("army_infantry_defence_factor").unwrap_or(0.0)
            + blk.get_f64("army_defence_factor").unwrap_or(0.0)
            + blk.get_f64("defense").unwrap_or(0.0),
    );

    let mut country_modifiers = crate::modifiers::CountryMods::default();
    // These are independent top-level modifiers in both naval technology trees.
    // Do not reinterpret the existing research/output/battalion bonus paths.
    for key in [
        "land_reinforce_rate",
        "conscription",
        "global_building_slots_factor",
        "industry_repair_factor",
        "production_factory_efficiency_gain_factor",
        "production_factory_start_efficiency_factor",
        "line_change_production_efficiency_factor",
        "transport_capacity",
        "naval_invasion_capacity",
        "naval_invasion_division_cap",
        "naval_invasion_plan_cap",
        "naval_invasion_prep_days",
        "naval_invasion_prep_speed",
        "naval_invasion_penalty",
        "invasion_preparation",
        "amphibious_invasion",
        "amphibious_invasion_defence",
        "naval_invasion_planning_bonus_speed",
        "static_anti_air_hit_chance_factor",
        "static_anti_air_damage_factor",
        "air_detection",
        "equipment_conversion_speed",
        "industrial_capacity_dockyard",
        // Native modifier_stat support capacities consume these country axes
        // only after a true physical supplier is present (MTG_naval rewards).
        "naval_general_support_factor",
        "naval_general_support_value_factor",
        "naval_repair_support_factor",
        "naval_repair_support_value_factor",
        "nuclear_production",
        "thermonuclear_production",
        "nuclear_production_factor",
        "thermonuclear_production_factor",
        // Special forces capacity (e.g. infantry.txt improved_special_forces = +0.10).
        "special_forces_cap",
        "special_forces_min",
        "special_forces_cap_flat",
        "refit_ic_cost",
        "air_advisor_cost_factor",
        "army_advisor_cost_factor",
        "navy_advisor_cost_factor",
        "air_strategic_bomber_bombing_factor",
        "industry_air_damage_factor",
        "mines_planting_by_air_factor",
        "mines_sweeping_by_air_factor",
        "mines_planting_by_fleets_factor",
        "mines_sweeping_by_fleets_factor",
        "naval_mines_effect_reduction",
        "air_carrier_night_penalty_reduction_factor",
        "naval_retreat_speed",
        "naval_retreat_chance",
        "sub_retreat_speed",
        "operative_slot",
        "enemy_operative_capture_chance_factor",
        "party_popularity_stability_factor",
        "send_volunteer_divisions_required",
        "send_volunteer_size",
        "send_volunteer_factor",
        "trade_opinion_factor",
        "war_stability_factor",
        "defensive_war_stability_factor",
        "offensive_war_stability_factor",
        "weekly_casualties_war_support",
        "army_leader_cost_factor",
        "annex_cost_factor",
        "puppet_cost_factor",
        "supply_node_range",
        "supply_combat_penalties_on_core_factor",
        "extra_marine_supply_grace",
        "special_forces_out_of_supply_factor",
        "naval_coordination",
        "screening_efficiency",
        "positioning",
        "convoy_retreat_speed",
        "naval_critical_score_chance_factor",
        // The excavation technologies.
        "local_resources_factor",
        "local_resources_oil_factor",
        "local_resources_aluminium_factor",
        "local_resources_rubber_factor",
        "local_resources_tungsten_factor",
        "local_resources_steel_factor",
        "local_resources_chromium_factor",
        "local_resources_coal_factor",
    ] {
        if let Some(raw) = blk.get(key) {
            let value = number(raw, consts)
                .filter(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
                .ok_or_else(|| format!("technology {id} has invalid {key}"))?;
            country_modifiers.add(key, aoww_types::cast::f64_to_f32(value));
        }
    }

    let mut sub_unit_modifiers: std::collections::BTreeMap<String, crate::units_data::SubUnitModifier> = std::collections::BTreeMap::new();
    const STRUCTURAL: &[&str] = &[
        "folder",
        "path",
        "ai_will_do",
        "categories",
        "enable_equipments",
        "enable_equipment_modules",
        "enable_subunits",
        "enable_building",
        "xor",
        "XOR",
        "sub_technologies",
        "dependencies",
        "on_research_complete",
        "start_year",
        "research_cost",
        "allow",
        "special_project_specialization",
    ];
    for item in &blk.items {
        if let Some(key) = item.key {
            if STRUCTURAL.contains(&key) {
                continue;
            }
            if let Some(sub_b) = item.value.as_block() {
                if let Some(m) = crate::units_data::parse_sub_unit_modifier(sub_b) {
                    sub_unit_modifiers.entry(key.to_string()).or_default().add(&m);
                }
                crate::units_data::collect_battalion_mults(key, sub_b, &mut sub_unit_modifiers);
            }
        }
    }

    let enables_buildings = blk
        .get_all("enable_building")
        .map(|value| {
            let b = value.as_block().ok_or_else(|| format!("technology {id}: invalid enable_building block"))?;
            let name = b
                .get_str("building")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("technology {id}: enable_building missing building"))?;
            let level = b
                .get("level")
                .and_then(|v| number(v, consts))
                .filter(|v| v.is_finite() && v.fract() == 0.0 && (1.0..=15.0).contains(v))
                .ok_or_else(|| format!("technology {id}: invalid enable_building level"))?;
            Ok((name.to_owned(), aoww_types::cast::f64_to_u8(level)))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut special_project_speed_modifiers = std::collections::BTreeMap::new();
    for item in &blk.items {
        let Some(key) = item.key else { continue };
        if !(key.starts_with("sp_") || key.starts_with("specialization_")) || !key.ends_with("_speed_factor") {
            continue;
        }
        let value = number(&item.value, consts).filter(|v| v.is_finite()).ok_or_else(|| format!("technology {id} has invalid {key}"))?;
        special_project_speed_modifiers.insert(key.to_owned(), value);
    }

    Ok(RawTech {
        id: id.to_owned(),
        folder,
        source_file: String::new(),
        sub_tech_ids,
        x,
        y,
        start_year,
        research_cost,
        leads_to_ids,
        xor_ids,
        ai_weight,
        ai_will_do: blk.get_block("ai_will_do").map(|b| pdx::Script::from_block(b, consts)),
        categories,
        allow: blk.get_block("allow").map(|b| pdx::Script::from_block(b, consts)),
        research_speed,
        factory_output,
        civ_speed,
        soft_attack,
        hard_attack,
        defense,
        enables: blk
            .get_block("enable_equipments")
            .map(|b| b.items.iter().filter(|i| i.key.is_none()).filter_map(|i| i.value.as_str()).map(str::to_owned).collect())
            .unwrap_or_default(),
        tactics: blk.get_all("enable_tactic").filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        enables_modules: blk
            .get_all("enable_equipment_modules")
            .filter_map(|v| v.as_block())
            .flat_map(|b| b.values())
            .filter_map(|v| v.as_str())
            .map(str::to_owned)
            .collect(),
        enables_buildings,
        refinery_rubber: blk
            .get_all("on_research_complete")
            .filter_map(|v| v.as_block())
            .flat_map(|b| b.get_all("modify_building_resources"))
            .filter_map(|v| v.as_block())
            .filter(|b| b.get_str("building") == Some("synthetic_refinery") && b.get_str("resource") == Some("rubber"))
            .filter_map(|b| b.get_f64("amount"))
            .map(aoww_types::cast::f64_to_i32)
            .sum(),
        enables_subunits: blk
            .get_all("enable_subunits")
            .filter_map(|v| v.as_block())
            .flat_map(|b| b.items.iter())
            .filter(|i| i.key.is_none())
            .filter_map(|i| i.value.as_str())
            .map(str::to_owned)
            .collect(),
        sub_unit_modifiers,
        country_modifiers,
        ideology_acceptance: crate::modifiers::FixedModifiers::native_from_block(blk, &HashMap::new()),
        special_project_speed_modifiers,
        special_project_specialization: blk
            .get_block("special_project_specialization")
            .map(|b| b.values().filter_map(|v| v.as_str()).map(str::to_owned).collect())
            .unwrap_or_default(),
    })
}

pub fn load(game_dir: &Path) -> Result<TechData, String> {
    let dir = game_dir.join("common/technologies");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();

    let raw_techs: Vec<RawTech> = files
        .iter()
        .map(|f| -> Result<Vec<RawTech>, String> {
            let Ok(text) = pdx::read_text(f) else { return Ok(Vec::new()) };
            let (root, _) = pdx::parse(&text);
            let consts = constants(&root);
            let raw_constants = crate::modifiers::FixedModifiers::constants_from_block(&root);
            let tech_blk = root.get_block("technologies").unwrap_or(&root);
            let mut list = Vec::new();
            for item in &tech_blk.items {
                let Some(id) = item.key else { continue };
                if id.starts_with('@') || id == "technologies" {
                    continue;
                }
                let Some(b) = item.value.as_block() else { continue };
                let mut tech = parse_tech_block(id, b, &consts)?;
                tech.ideology_acceptance = crate::modifiers::FixedModifiers::native_from_block(b, &raw_constants);
                tech.source_file = f.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
                list.push(tech);
            }
            Ok(list)
        })
        .collect::<Result<Vec<_>, String>>()?
        .into_iter()
        .flatten()
        .collect();

    let mut id_to_index = HashMap::new();
    for (i, r) in raw_techs.iter().enumerate() {
        id_to_index.insert(r.id.clone(), aoww_types::cast::to_u16(i));
    }

    let mut techs: Vec<Technology> = raw_techs
        .iter()
        .map(|r| {
            let leads_to: Vec<u16> = r.leads_to_ids.iter().filter_map(|id| id_to_index.get(id).copied()).collect();
            let xor: Vec<u16> = r.xor_ids.iter().filter_map(|id| id_to_index.get(id).copied()).collect();
            Technology {
                tactics: r.tactics.clone(),
                id: r.id.clone(),
                folder: r.folder.clone(),
                source_file: r.source_file.clone(),
                sub_technology_parents: Vec::new(),
                x: r.x,
                y: r.y,
                start_year: r.start_year,
                research_cost: r.research_cost,
                prerequisites: Vec::new(),
                leads_to,
                xor,
                ai_weight: r.ai_weight,
                ai_will_do: r.ai_will_do.clone(),
                categories: r.categories.clone(),
                allow: r.allow.clone(),
                research_speed: r.research_speed,
                factory_output: r.factory_output,
                civ_speed: r.civ_speed,
                soft_attack: r.soft_attack,
                hard_attack: r.hard_attack,
                defense: r.defense,
                enables: r.enables.clone(),
                enables_subunits: r.enables_subunits.clone(),
                enables_modules: r.enables_modules.clone(),
                enables_buildings: r.enables_buildings.clone(),
                refinery_rubber: r.refinery_rubber,
                sub_unit_modifiers: r.sub_unit_modifiers.clone(),
                country_modifiers: r.country_modifiers,
                ideology_acceptance: r.ideology_acceptance.clone(),
                special_project_speed_modifiers: r.special_project_speed_modifiers.clone(),
                special_project_specialization: r.special_project_specialization.clone(),
            }
        })
        .collect();

    // Invert leads_to to build prerequisites
    for i in 0..techs.len() {
        let Some(children) = techs.get(i).map(|t| t.leads_to.clone()) else {
            continue;
        };
        for ch in children {
            if let Some(target) = techs.get_mut(ch as usize) {
                target.prerequisites.push(aoww_types::cast::to_u16(i));
            }
        }
    }

    // The source marks these as children of a technology-tree entry. Keep the
    // link for classification without changing the existing research gates.
    for (parent, raw) in raw_techs.iter().enumerate() {
        for child in &raw.sub_tech_ids {
            if let Some(&index) = id_to_index.get(child)
                && let Some(t) = techs.get_mut(index as usize)
            {
                t.sub_technology_parents.push(aoww_types::cast::to_u16(parent));
            }
        }
    }

    for t in &mut techs {
        t.prerequisites.sort_unstable();
        t.prerequisites.dedup();
        t.leads_to.sort_unstable();
        t.leads_to.dedup();
        t.xor.sort_unstable();
        t.xor.dedup();
        t.sub_technology_parents.sort_unstable();
        t.sub_technology_parents.dedup();
    }

    Ok(TechData { techs, id_to_index })
}

#[cfg(test)]
#[path = "tech_unit_tests.rs"]
mod tests;
