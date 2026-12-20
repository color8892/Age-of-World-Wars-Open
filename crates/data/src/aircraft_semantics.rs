//! Data-defined aircraft roles, mission loadouts and thrust/weight rules.
//! The public defines supply the excess-thrust agility coefficient and the
//! single naval armament rule; no excess-thrust speed formula is invented.

use super::{AircraftCatalog, RawStat, ResolvedAirframe, ResolvedModule, StatPreview};
use crate::pdx::{Op, Script};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct AircraftSemantics {
    pub base: StatPreview,
    pub missions: BTreeMap<String, BTreeMap<String, f64>>,
    pub allowed_missions: Vec<String>,
    /// The main weapon determines production identity. Auxiliary modules
    /// may allow additional missions without changing that identity.
    pub types: Vec<String>,
}

fn names(script: &Script) -> Result<Vec<String>, String> {
    script
        .items
        .iter()
        .map(|i| {
            if i.key.is_some() || i.op != Op::None {
                return Err("expected a list of names".into());
            }
            i.value.as_str().map(str::to_owned).ok_or("expected a scalar name".into())
        })
        .collect()
}

fn blocks<'a>(cat: &'a AircraftCatalog, m: &ResolvedModule, key: &str) -> Vec<&'a Script> {
    for id in &m.chain {
        let Some(def) = cat.modules.get(id) else { continue };
        let selected: Vec<_> = def.restrictions.iter().filter(|b| b.name == key).map(|b| &b.script).collect();
        if !selected.is_empty() {
            return selected;
        }
    }
    Vec::new()
}

fn module_names(cat: &AircraftCatalog, m: &ResolvedModule, key: &str) -> Result<Vec<String>, String> {
    let found = blocks(cat, m, key);
    if !found.is_empty() {
        return found.into_iter().try_fold(Vec::new(), |mut out, s| {
            out.extend(names(s)?);
            Ok(out)
        });
    }
    Ok(m.stats.get(key).map(|s| vec![s.clone()]).unwrap_or_default())
}

fn airframe_names(cat: &AircraftCatalog, a: &ResolvedAirframe, key: &str) -> Result<Vec<String>, String> {
    for id in &a.chain {
        let Some(def) = cat.airframes.get(id) else { continue };
        if let Some(b) = def.restrictions.iter().find(|b| b.name == key) {
            return names(&b.script);
        }
        if let Some(s) = def.stats.get(key) {
            return Ok(vec![s.clone()]);
        }
    }
    Ok(Vec::new())
}

fn number(value: &str, key: &str) -> Result<f64, String> {
    value.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("invalid aircraft {key}: {value}"))
}

fn read_stats(s: &Script) -> Result<BTreeMap<String, f64>, String> {
    let mut out = BTreeMap::new();
    for i in &s.items {
        let k = i.key.as_deref().ok_or("stat block contains a bare value")?;
        if i.op != Op::Eq {
            return Err(format!("unsupported aircraft stat operator for {k}"));
        }
        let value = i.value.as_str().ok_or_else(|| format!("aircraft stat {k} is not scalar"))?;
        if out.insert(k.to_owned(), number(value, k)?).is_some() {
            return Err(format!("duplicate aircraft stat {k}"));
        }
    }
    Ok(out)
}

#[derive(Default)]
struct MissionDelta {
    add: BTreeMap<String, f64>,
    multiply: BTreeMap<String, f64>,
    average: BTreeMap<String, f64>,
}

fn mission_delta(cat: &AircraftCatalog, module: &ResolvedModule, mission: &str) -> Result<MissionDelta, String> {
    let mut out = MissionDelta::default();
    for s in blocks(cat, module, "mission_type_stats") {
        if s.items.iter().filter(|i| i.key.as_deref() == Some("limit")).count() != 1 {
            return Err("mission_type_stats must have exactly one mission list".into());
        }
        let limit = s
            .items
            .iter()
            .find(|i| i.key.as_deref() == Some("limit"))
            .and_then(|i| i.value.as_block())
            .ok_or("mission_type_stats lacks a mission list")?;
        let applies = names(limit)?.iter().any(|m| m == mission);
        for i in &s.items {
            let key = i.key.as_deref().ok_or("mission_type_stats contains a bare value")?;
            if key == "limit" {
                continue;
            }
            let target = match key {
                "add_stats" => &mut out.add,
                "multiply_stats" => &mut out.multiply,
                "add_average_stats" => &mut out.average,
                _ => return Err(format!("unsupported mission_type_stats field {key}")),
            };
            let stats = read_stats(i.value.as_block().ok_or("mission stats are not a block")?)?;
            if !applies {
                continue;
            }
            for (k, v) in stats {
                *target.entry(k).or_default() += v;
            }
        }
    }
    // Unconditional averages are uncommon in the current vanilla file but
    // follow the same contributing-module average as mission-specific ones.
    for s in blocks(cat, module, "add_average_stats") {
        for (k, v) in read_stats(s)? {
            *out.average.entry(k).or_default() += v;
        }
    }
    Ok(out)
}

fn physical_stat(a: &ResolvedAirframe, modules: &[(String, ResolvedModule)], key: &str) -> Result<RawStat, String> {
    let base = a.stats.get(key).map(|v| number(v, key)).transpose()?;
    let (mut add, mut multiply) = (0.0, 0.0);
    for (_, m) in modules {
        if let Some(v) = m.add_stats.get(key) {
            add += number(v, key)?;
        }
        if let Some(v) = m.multiply_stats.get(key) {
            multiply += number(v, key)?;
        }
    }
    Ok(RawStat { base, add, multiply })
}

fn finish(raw: &BTreeMap<String, RawStat>, factor: f64) -> Result<BTreeMap<String, f64>, String> {
    let mut totals = BTreeMap::new();
    for (key, r) in raw {
        let value = (r.base.unwrap_or(0.0) + r.add) * (1.0 + r.multiply) * crate::defines::aircraft_stat_factor(key);
        if !value.is_finite() {
            return Err(format!("aircraft {key} overflow"));
        }
        totals.insert(key.clone(), value);
    }
    let thrust = totals.get("thrust").copied().unwrap_or(0.0);
    let weight = totals.get("weight").copied().unwrap_or(0.0);
    if thrust < 0.0 || weight < 0.0 {
        return Err("negative aircraft thrust or weight".into());
    }
    if thrust > weight {
        *totals.entry("air_agility".into()).or_default() += (thrust - weight) * factor;
    }
    if totals.values().any(|v| !v.is_finite()) {
        return Err("aircraft derived stat overflow".into());
    }
    // Aircraft combat attributes cannot be negative, even when a module
    // reduces a weak airframe below zero. Costs retain their separate checks.
    for key in ["air_attack", "air_defence", "air_agility", "maximum_speed", "air_range", "air_ground_attack", "air_bombing", "reliability"]
    {
        if let Some(v) = totals.get_mut(key) {
            *v = v.max(0.0);
        }
    }
    Ok(totals)
}

impl AircraftCatalog {
    /// Native mission declarations for fixed/legacy fits, without reconstructing
    /// or changing their frozen physical stat snapshot.
    pub fn mission_capabilities(&self, airframe: &str, slots: &BTreeMap<String, String>) -> Result<Vec<String>, String> {
        let a = self.resolve_airframe(airframe).map_err(|e| e.to_string())?;
        let mut fitted = match &a.default_modules {
            super::DefaultsSpec::Block(m) => m.clone(),
            _ => BTreeMap::new(),
        };
        fitted.extend(slots.iter().map(|(s, m)| (s.clone(), m.clone())));
        let modules = fitted
            .values()
            .filter(|id| id.as_str() != "empty")
            .map(|id| self.resolve_module(id).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut allowed: BTreeSet<_> = airframe_names(self, &a, "allow_mission_type")?.into_iter().collect();
        let mut forbidden: BTreeSet<_> = airframe_names(self, &a, "forbid_mission_type")?.into_iter().collect();
        for module in modules {
            allowed.extend(module_names(self, &module, "allow_mission_type")?);
            forbidden.extend(module_names(self, &module, "forbid_mission_type")?);
        }
        allowed.retain(|m| !forbidden.contains(m));
        Ok(allowed.into_iter().collect())
    }

    /// Full loadout semantics for a model, extending the shared module/stat preview.
    pub fn semantics(
        &self,
        airframe: &str,
        slots: &BTreeMap<String, String>,
        thrust_factor: f64,
        single_naval: bool,
    ) -> Result<AircraftSemantics, String> {
        if !thrust_factor.is_finite() || thrust_factor < 0.0 {
            return Err("invalid aircraft thrust rule".into());
        }
        let mut base = self.preview(airframe, slots).map_err(|e| e.to_string())?;
        let a = self.resolve_airframe(airframe).map_err(|e| e.to_string())?;
        let modules: Vec<_> = base
            .fitted
            .iter()
            .map(|(slot, id)| self.resolve_module(id).map(|m| (slot.clone(), m)).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        for key in ["thrust", "weight"] {
            base.raw.insert(key.into(), physical_stat(&a, &modules, key)?);
        }
        let mut allowed: BTreeSet<String> = airframe_names(self, &a, "allow_mission_type")?.into_iter().collect();
        for (_, m) in &modules {
            allowed.extend(module_names(self, m, "allow_mission_type")?);
        }
        // `type_override` identifies the weapon slot whose data, rather than
        // names containing "bomb", establishes the production category.
        let main_slot = a.stats.get("type_override");
        let mut types = a.types.clone();
        if let Some(slot) = main_slot {
            let main = modules.iter().find(|(s, _)| s == slot).ok_or("type_override weapon slot is empty")?;
            let assigned = module_names(self, &main.1, "add_equipment_type")?;
            if assigned.is_empty() {
                return Err("main weapon does not declare an equipment type".into());
            }
            let valid = airframe_names(self, &a, "allowed_types")?;
            types = assigned.into_iter().filter(|t| valid.is_empty() || valid.contains(t)).collect();
            if types.is_empty() {
                return Err("main weapon type is not allowed by airframe".into());
            }
        }
        let categories: BTreeSet<_> = modules.iter().filter_map(|(_, m)| m.category.as_deref()).collect();
        for (_, m) in &modules {
            for forbidden in module_names(self, m, "forbid_module_categories")? {
                if categories.contains(forbidden.as_str()) {
                    return Err(format!("module {} forbids category {forbidden}", m.id));
                }
            }
            for s in blocks(self, m, "forbid_equipment_type_exact_match_for_category") {
                for i in &s.items {
                    let category = i.key.as_deref().ok_or("typed category restriction lacks category")?;
                    let forbidden = i.value.as_str().ok_or("typed category restriction lacks type")?;
                    if matches!(types.as_slice(), [only] if only == forbidden) && categories.contains(category) {
                        return Err(format!("module {} forbids exact type {forbidden} with {category}", m.id));
                    }
                }
            }
        }
        base.totals = finish(&base.raw, thrust_factor)?;
        for key in ["air_range", "air_defence", "air_agility", "maximum_speed", "thrust", "weight"] {
            if !base.totals.contains_key(key) {
                return Err(format!("aircraft lacks required {key}"));
            }
        }
        let mut missions = BTreeMap::new();
        for mission in &allowed {
            let deltas: Vec<_> = modules.iter().map(|(_, m)| mission_delta(self, m, mission)).collect::<Result<_, _>>()?;
            let mut selected_category = None;
            if single_naval && matches!(mission.as_str(), "naval_bomber" | "port_strike") {
                let mut damage: BTreeMap<&str, f64> = BTreeMap::new();
                for ((_, m), delta) in modules.iter().zip(&deltas) {
                    if let (Some(category), Some(&attack), Some(&targetting)) =
                        (m.category.as_deref(), delta.add.get("naval_strike_attack"), delta.average.get("naval_strike_targetting"))
                    {
                        *damage.entry(category).or_default() += attack * targetting;
                    }
                }
                selected_category =
                    damage.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0))).map(|(category, _)| category);
            }
            let mut raw = base.raw.clone();
            let mut average: BTreeMap<String, (f64, u32)> = BTreeMap::new();
            for ((_, m), delta) in modules.iter().zip(deltas) {
                let armament = delta.add.contains_key("naval_strike_attack") && delta.average.contains_key("naval_strike_targetting");
                // Only competing armament's naval attack/targetting is excluded;
                // payload weight and agility still apply during the mission.
                let excluded = armament && selected_category.is_some_and(|c| m.category.as_deref() != Some(c));
                for (key, value) in delta.add {
                    if excluded && key == "naval_strike_attack" {
                        continue;
                    }
                    raw.entry(key).or_insert(RawStat { base: None, add: 0.0, multiply: 0.0 }).add += value;
                }
                for (key, value) in delta.multiply {
                    raw.entry(key).or_insert(RawStat { base: None, add: 0.0, multiply: 0.0 }).multiply += value;
                }
                for (key, value) in delta.average {
                    if excluded && key == "naval_strike_targetting" {
                        continue;
                    }
                    let a = average.entry(key).or_default();
                    a.0 += value;
                    a.1 += 1;
                }
            }
            for (key, (sum, count)) in average {
                raw.entry(key).or_insert(RawStat { base: None, add: 0.0, multiply: 0.0 }).add += sum / count as f64;
            }
            missions.insert(mission.clone(), finish(&raw, thrust_factor)?);
        }
        // A loaded mission must be flyable. Equality is legal: the game's
        // actual blocker says weight "exceeds" thrust, including per mission.
        if base.totals.get("thrust").copied().unwrap_or(0.0) < base.totals.get("weight").copied().unwrap_or(0.0) {
            return Err("aircraft weight exceeds thrust".into());
        }
        for (mission, stats) in &missions {
            if stats.get("thrust").copied().unwrap_or(0.0) < stats.get("weight").copied().unwrap_or(0.0) {
                return Err(format!("aircraft weight exceeds thrust for mission {mission}"));
            }
        }
        base.incomplete_features.retain(|s| {
            !(s.starts_with("thrust")
                || s.starts_with("weight")
                || s.starts_with("mission_type_stats")
                || s.starts_with("module_role_changes"))
        });
        base.production_cost_ic = base.totals.get("build_cost_ic").copied();
        Ok(AircraftSemantics { base, missions, allowed_missions: allowed.into_iter().collect(), types })
    }
}
