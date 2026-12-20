//! Loads `common/buildings/*.txt` building type definitions.
use aoww_types::cast;

use crate::pdx;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The scripts do not specify a damage factor for most buildings. A repeated
/// key is kept distinct: the shipped dam and canal definitions contain both
/// zero and -1, and the game's duplicate-key rule is not documented here.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BuildingDamageFactor {
    #[default]
    Unspecified,
    Explicit(f32),
    Ambiguous(Vec<f32>),
}

impl BuildingDamageFactor {
    /// Preserve the existing target set for unspecified factors. An explicit
    /// zero or ambiguous script never becomes an ordinary bombing target.
    pub fn permits_regular_strategic_bombing(&self) -> bool {
        match self {
            Self::Unspecified => true,
            Self::Explicit(value) => *value > 0.0,
            Self::Ambiguous(_) => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BuildingDef {
    pub name: String,
    /// File name from `common/buildings`; absent for synthetic fallbacks.
    pub source_file: Option<String>,
    pub damage_factor: BuildingDamageFactor,
    /// Native `value`; v165 user policy uses it for strategic target weighting,
    /// while each building level has a separate selected 100 HP budget.
    pub value: f64,
    pub base_cost: i32,
    pub base_cost_known: bool,
    pub is_buildable: bool,
    pub spawn_point: Option<String>,
    pub repair_speed_factor: f64,
    pub building_prerequisite: Option<pdx::Script>,
    pub enabled_controllers: Vec<String>,
    /// Extra construction cost for each already controlled building of this type.
    pub per_controlled_building_extra_cost: i32,
    pub is_civ_factory: bool,
    pub is_mil_factory: bool,
    pub is_dockyard: bool,
    pub is_air_base: bool,
    pub is_rocket_site: bool,
    pub rocket_launch_capacity: u32,
    pub rocket_production: u32,
    pub is_infrastructure: bool,
    pub is_supply_node: bool,
    pub is_naval_base: bool,
    pub is_bunker: bool,
    pub is_coastal_bunker: bool,
    pub is_refinery: bool,
    pub is_anti_air: bool,
    pub is_radar: bool,
    pub is_nuclear_reactor: bool,
    pub shares_slots: bool,
    pub hide_if_missing_tech: bool,
    pub infrastructure_construction_effect: bool,
    pub icon_frame: u32,
    pub dlc_allowed: Option<pdx::Script>,
    pub country_modifiers: BTreeMap<String, f64>,
    pub state_modifiers: BTreeMap<String, f64>,
    /// Static AA strength per completed level (`air_defence`).
    pub air_defence: f32,
    pub is_provincial: bool,
    pub state_max: i32,
    pub state_cap_known: bool,
    pub province_cap_known: bool,
    pub province_max: i32,
    pub level_cap_group: String,
    pub exclusive_with: String,
    pub only_coastal: bool,
    pub disabled_in_dmz: bool,
    pub tags: Vec<String>,
}

impl Default for BuildingDef {
    fn default() -> Self {
        BuildingDef {
            name: String::new(),
            source_file: None,
            damage_factor: BuildingDamageFactor::Unspecified,
            value: 1.0,
            base_cost: 5000,
            base_cost_known: false,
            is_buildable: true,
            spawn_point: None,
            repair_speed_factor: 1.0,
            building_prerequisite: None,
            enabled_controllers: Vec::new(),
            per_controlled_building_extra_cost: 0,
            is_civ_factory: false,
            is_mil_factory: false,
            is_dockyard: false,
            is_air_base: false,
            is_rocket_site: false,
            rocket_launch_capacity: 0,
            rocket_production: 0,
            is_infrastructure: false,
            is_supply_node: false,
            is_naval_base: false,
            is_bunker: false,
            is_coastal_bunker: false,
            is_refinery: false,
            is_anti_air: false,
            is_radar: false,
            is_nuclear_reactor: false,
            shares_slots: false,
            hide_if_missing_tech: false,
            infrastructure_construction_effect: false,
            icon_frame: 1,
            dlc_allowed: None,
            country_modifiers: BTreeMap::new(),
            state_modifiers: BTreeMap::new(),
            air_defence: 0.0,
            is_provincial: false,
            state_max: 20,
            state_cap_known: false,
            province_cap_known: false,
            province_max: 1,
            level_cap_group: String::new(),
            exclusive_with: String::new(),
            only_coastal: false,
            disabled_in_dmz: false,
            tags: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct BuildingData {
    pub defs: BTreeMap<String, BuildingDef>,
}

pub fn load(dir: &Path) -> Result<BuildingData, String> {
    let mut data = BuildingData::default();
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(data) };
    let mut files: Vec<_> = rd.flatten().map(|entry| entry.path()).collect();
    files.sort();
    for p in files {
        if p.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let src = pdx::read_text(&p).map_err(|e| format!("present building file {} cannot be read: {e}", p.display()))?;
        let (block, warnings) = pdx::parse(&src);
        if !warnings.is_empty() {
            return Err(format!("malformed building file {}", p.display()));
        }
        let Some(buildings_block) = block.get_block("buildings") else { continue };

        for item in &buildings_block.items {
            let Some(name) = item.key else { continue };
            let Some(b) = item.value.as_block() else { continue };

            let mut def = BuildingDef {
                name: name.to_string(),
                source_file: p.file_name().map(|s| s.to_string_lossy().into_owned()),
                ..Default::default()
            };
            if let Some(v) = b.get("value") {
                def.value =
                    v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| format!("{}: building {name} has invalid value", p.display()))?;
            }

            let factors: Vec<f32> = b
                .get_all("damage_factor")
                .map(|value| {
                    value
                        .as_str()
                        .and_then(|text| text.parse::<f32>().ok())
                        .filter(|value| value.is_finite())
                        .ok_or_else(|| format!("{}: building {name} has invalid damage_factor", p.display()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            def.damage_factor = match factors.as_slice() {
                [] => BuildingDamageFactor::Unspecified,
                [value] => BuildingDamageFactor::Explicit(*value),
                _ => BuildingDamageFactor::Ambiguous(factors),
            };

            if let Some(v) = b.get("base_cost")
                && let Some(i) = v.as_i64()
            {
                def.base_cost = cast::wrap_i64_to_i32(i);
            }
            def.base_cost_known = b.get("base_cost").and_then(|v| v.as_i64()).is_some_and(|v| v > 0 && v <= i32::MAX as i64);
            def.is_buildable = match b.get_str("is_buildable") {
                None | Some("yes") => true,
                Some("no") => false,
                _ => return Err(format!("invalid is_buildable for {name}")),
            };
            def.spawn_point = b.get_str("spawn_point").map(str::to_owned);
            def.building_prerequisite = b.get_block("building_prerequisite").map(|b| pdx::Script::from_block(b, &HashMap::new()));
            def.enabled_controllers = b
                .get_block("country_modifiers")
                .and_then(|m| m.get_block("enable_for_controllers"))
                .map(|b| b.values().filter_map(|v| v.as_str()).map(str::to_owned).collect())
                .unwrap_or_default();
            if let Some(raw) = b.get("repair_speed_factor").and_then(|v| v.as_str()) {
                let raw = block.get(raw).and_then(|v| v.as_str()).unwrap_or(raw);
                def.repair_speed_factor = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| format!("invalid repair_speed_factor for {name}"))?;
            }
            def.per_controlled_building_extra_cost =
                cast::wrap_i64_to_i32(b.get("per_controlled_building_extra_cost").and_then(|v| v.as_i64()).unwrap_or(0));
            def.only_coastal = b.get_str("only_costal") == Some("yes") || b.get_str("only_coastal") == Some("yes");
            def.disabled_in_dmz = b.get_str("disabled_in_dmz") == Some("yes");
            def.tags = b.get_block("tags").map(|b| b.values().filter_map(|v| v.as_str()).map(str::to_owned).collect()).unwrap_or_default();

            // Classify by presence of special keys.
            def.is_civ_factory = b.get("general_production").is_some();
            def.is_mil_factory = b.get("military_production").is_some();
            def.is_dockyard = b.get("naval_production").is_some();
            def.is_infrastructure = b.get("infrastructure").is_some_and(|v| v.as_str() == Some("yes"));
            def.is_air_base = b.get("air_base").is_some_and(|v| v.as_str() == Some("yes"));
            def.is_rocket_site = b.get("rocket_launch_capacity").is_some();
            for (key, out) in
                [("rocket_launch_capacity", &mut def.rocket_launch_capacity), ("rocket_production", &mut def.rocket_production)]
            {
                if let Some(value) = b.get(key) {
                    *out =
                        value.as_i64().and_then(|v| u32::try_from(v).ok()).ok_or_else(|| format!("invalid {key} for building {name}"))?;
                }
            }
            def.is_naval_base = b.get_str("naval_base") == Some("yes") || b.get_str("is_port") == Some("yes");
            def.is_supply_node = b.get("supply_node").is_some_and(|v| v.as_str() == Some("yes")) || name == "supply_node";
            def.is_bunker = name == "bunker";
            def.is_coastal_bunker = name == "coastal_bunker";
            def.is_refinery = name == "synthetic_refinery" || name == "fuel_silo";
            def.is_anti_air = b.get_str("anti_air") == Some("yes");
            def.is_radar = b.get_str("radar") == Some("yes");
            def.is_nuclear_reactor = match b.get("nuclear_reactor") {
                None => false,
                Some(value) => match value.as_str() {
                    Some("yes") => true,
                    Some("no") => false,
                    _ => return Err(format!("{}: building {name} has invalid nuclear_reactor flag", p.display())),
                },
            };
            def.hide_if_missing_tech = b.get_str("hide_if_missing_tech") == Some("yes");
            def.infrastructure_construction_effect = b.get_str("infrastructure_construction_effect") == Some("yes");
            def.icon_frame = cast::wrap_i64_to_u32(b.get("icon_frame").and_then(|v| v.as_i64()).unwrap_or(1).max(1));
            def.dlc_allowed = b.get_block("dlc_allowed").map(|b| pdx::Script::from_block(b, &HashMap::new()));
            for (key, output) in [("country_modifiers", &mut def.country_modifiers), ("state_modifiers", &mut def.state_modifiers)] {
                if let Some(modifiers) = b.get_block(key) {
                    let modifiers = modifiers.get_block("modifiers").unwrap_or(modifiers);
                    for item in &modifiers.items {
                        let Some(key) = item.key else { continue };
                        if matches!(key, "enable" | "disable") {
                            continue;
                        }
                        let value = item
                            .value
                            .as_f64()
                            .filter(|v| v.is_finite())
                            .ok_or_else(|| format!("{}: building {name} has invalid {key} modifier", p.display()))?;
                        output.insert(key.to_owned(), value);
                    }
                }
            }
            if def.is_anti_air || def.is_radar || def.is_nuclear_reactor {
                let cost = b
                    .get("base_cost")
                    .and_then(|v| v.as_i64())
                    .filter(|v| *v > 0 && *v <= i32::MAX as i64)
                    .ok_or_else(|| format!("{}: building {name} has invalid base_cost", p.display()))?;
                def.base_cost = cast::wrap_i64_to_i32(cost);
            }
            if let Some(v) = b.get("air_defence") {
                let parsed = v.as_str().and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
                def.air_defence = parsed.ok_or_else(|| format!("{}: building {name} has invalid air_defence", p.display()))?;
            }
            def.state_cap_known = b.get_block("level_cap").and_then(|lc| lc.get("state_max")).is_some();
            def.province_cap_known =
                b.get("province_max").or_else(|| b.get_block("level_cap").and_then(|lc| lc.get("province_max"))).is_some();
            // provincial buildings have province_max
            def.is_provincial =
                b.get("province_max").is_some() || b.get_block("level_cap").is_some_and(|lc| lc.get("province_max").is_some());

            if let Some(lc) = b.get_block("level_cap")
                && let Some(v) = lc.get("state_max")
                && let Some(i) = v.as_i64()
            {
                def.state_max = cast::wrap_i64_to_i32(i);
            }
            if let Some(lc) = b.get_block("level_cap") {
                def.province_max = cast::wrap_i64_to_i32(lc.get("province_max").and_then(|v| v.as_i64()).unwrap_or(1));
                def.level_cap_group = lc.get_str("group_by").unwrap_or_default().to_owned();
                def.exclusive_with = lc.get_str("exclusive_with").unwrap_or_default().to_owned();
                def.shares_slots = lc.get_str("shares_slots") == Some("yes");
            }
            if (def.is_anti_air || def.is_radar) && !(1..=15).contains(&def.state_max) {
                return Err(format!("{}: building {name} has invalid state_max", p.display()));
            }
            if def.is_nuclear_reactor {
                def.state_max = cast::wrap_i64_to_i32(
                    b.get_block("level_cap")
                        .and_then(|lc| lc.get("state_max"))
                        .and_then(|v| v.as_i64())
                        .filter(|v| (1..=255).contains(v))
                        .ok_or_else(|| format!("{}: building {name} has invalid reactor state_max", p.display()))?,
                );
            }

            data.defs.insert(name.to_string(), def);
        }
    }

    // Hard fallbacks if file load failed.
    if data.defs.is_empty() {
        for (name, cost) in &[
            ("industrial_complex", 10800),
            ("arms_factory", 7200),
            ("dockyard", 6400),
            ("air_base", 1250),
            ("infrastructure", 6000),
            ("bunker", 500),
            ("coastal_bunker", 500),
            ("synthetic_refinery", 15000),
            ("anti_air_building", 2500),
            ("radar_station", 3375),
        ] {
            let mut def = BuildingDef { name: name.to_string(), base_cost: *cost, ..Default::default() };
            def.icon_frame = match *name {
                "industrial_complex" => 1,
                "arms_factory" => 2,
                "infrastructure" => 3,
                "dockyard" => 4,
                "air_base" => 5,
                "bunker" => 7,
                "coastal_bunker" => 8,
                "anti_air_building" => 9,
                "synthetic_refinery" => 10,
                "radar_station" => 11,
                _ => 1,
            };
            def.is_civ_factory = *name == "industrial_complex";
            def.is_mil_factory = *name == "arms_factory";
            def.is_dockyard = *name == "dockyard";
            def.is_air_base = *name == "air_base";
            def.is_infrastructure = *name == "infrastructure";
            def.is_bunker = *name == "bunker";
            def.is_coastal_bunker = *name == "coastal_bunker";
            def.is_refinery = *name == "synthetic_refinery";
            def.is_anti_air = *name == "anti_air_building";
            def.is_radar = *name == "radar_station";
            if def.is_anti_air {
                def.state_max = 5;
                def.air_defence = 1.0;
            }
            if def.is_radar {
                def.state_max = 6;
            }
            data.defs.insert(name.to_string(), def);
        }
    }

    Ok(data)
}

#[cfg(test)]
#[path = "buildings_damage_factor_tests.rs"]
mod damage_factor_tests;
