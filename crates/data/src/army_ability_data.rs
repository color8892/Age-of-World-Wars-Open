//! Native army-leader ability definitions; availability never invents a missing ability.
use crate::pdx::Script;
use aoww_types::cast;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct ArmyAbilityDef {
    pub name: String,
    pub description: String,
    pub allowed: Script,
    /// Native command power per battalion, before the owner's ability-cost factor.
    pub cost: f64,
    /// Absolute native hours; -1 denotes an indefinite ability, not currently executable.
    pub duration: i64,
    pub cooldown: u64,
    pub requires_deployed_hq: bool,
    pub cancelable: bool,
    pub modifiers: BTreeMap<String, f64>,
    pub unsupported_modifiers: Vec<String>,
    pub has_one_time_effect: bool,
    /// Hours of `one_time_effect = { supply_units = N }`: the scope is kept
    /// supplied for that long from activation (docs/land.md#ability-modifiers).
    pub supply_hours: u64,
}

impl ArmyAbilityDef {
    /// Every modifier must have a consumer; country variants use the same keys.
    /// A deployed-HQ requirement is checked at activation. Open-ended
    /// cancelable abilities and other one-time effects remain unsupported.
    pub fn runtime_supported(&self, _id: &str) -> bool {
        (self.duration > 0 && !self.cancelable || self.is_toggle()) && !self.has_one_time_effect && self.unsupported_modifiers.is_empty()
    }
    /// Engine rule (docs/land.md#toggle-abilities): open-ended and cancelable.
    pub fn is_toggle(&self) -> bool {
        self.duration == -1 && self.cancelable
    }
}

pub fn load(game_dir: &Path) -> Result<BTreeMap<String, ArmyAbilityDef>, String> {
    let dir = game_dir.join("common/abilities");
    if !dir.exists() {
        return Ok(BTreeMap::new());
    }
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    paths.retain(|p| p.extension().is_some_and(|e| e == "txt"));
    paths.sort();
    let mut definitions = BTreeMap::new();
    for path in paths {
        let text = crate::pdx::read_text(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (root, errors) = crate::pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed army abilities {}", path.display()));
        }
        for container in root.items.iter().filter(|i| i.key == Some("ability")).filter_map(|i| i.value.as_block()) {
            for item in &container.items {
                let (Some(id), Some(body)) = (item.key, item.value.as_block()) else { continue };
                if body.get_str("type") != Some("army_leader") {
                    continue;
                }
                let number = |key: &str, default: f64| -> Result<f64, String> {
                    let value = body.get(key).map_or(Some(default), |v| v.as_f64()).ok_or_else(|| format!("invalid ability {id}.{key}"))?;
                    if !value.is_finite() {
                        return Err(format!("nonfinite ability {id}.{key}"));
                    }
                    Ok(value)
                };
                let cost = number("cost", 0.0)?;
                let duration = number("duration", -1.0)?;
                let cooldown = number("cooldown", 0.0)?;
                if cost < 0.0
                    || duration < -1.0
                    || duration.fract() != 0.0
                    || duration > i64::MAX as f64
                    || cooldown < 0.0
                    || cooldown.fract() != 0.0
                    || cooldown > u64::MAX as f64
                {
                    return Err(format!("invalid army ability cost/duration {id}"));
                }
                let mut definition = ArmyAbilityDef {
                    name: body.get_str("name").unwrap_or(id).into(),
                    description: body.get_str("desc").unwrap_or("").into(),
                    allowed: body.get_block("allowed").map(|b| Script::from_block(b, &Default::default())).unwrap_or_default(),
                    cost,
                    duration: cast::f64_to_i64(duration),
                    cooldown: cast::f64_to_u64(cooldown),
                    requires_deployed_hq: body.get_str("requires_deployed_hq") == Some("yes"),
                    cancelable: body.get_str("cancelable") == Some("yes"),
                    has_one_time_effect: body.get_block("one_time_effect").is_some(),
                    ..Default::default()
                };
                // A lone `supply_units = N` is the only one-time effect with a consumer.
                if let Some(once) = body.get_block("one_time_effect") {
                    let hours = once.items.iter().map(|i| (i.key, i.value.as_f64())).collect::<Vec<_>>();
                    if let [(Some("supply_units"), Some(h))] = hours.as_slice()
                        && h.is_finite()
                        && *h >= 0.0
                        && h.fract() == 0.0
                    {
                        definition.supply_hours = cast::f64_to_u64(*h);
                        definition.has_one_time_effect = false;
                    }
                }
                if let Some(mods) = body.get_block("unit_modifiers") {
                    for modifier in &mods.items {
                        let Some(key) = modifier.key else {
                            definition.unsupported_modifiers.push("unnamed modifier".into());
                            continue;
                        };
                        // Terrain blocks: `river = { attack = x }` and `fort = { attack = x }`.
                        if let (Some(block), "river" | "fort") = (modifier.value.as_block(), key) {
                            for inner in &block.items {
                                match (inner.key, inner.value.as_f64()) {
                                    (Some("attack"), Some(value)) if value.is_finite() => {
                                        *definition.modifiers.entry(format!("{key}_attack")).or_default() += value;
                                    }
                                    _ => definition.unsupported_modifiers.push(format!("{key}.{}", inner.key.unwrap_or("?"))),
                                }
                            }
                            continue;
                        }
                        if let Some(value) = modifier.value.as_f64() {
                            if !value.is_finite() {
                                return Err(format!("nonfinite army ability modifier {id}.{key}"));
                            }
                            *definition.modifiers.entry(key.into()).or_default() += value;
                            if !matches!(
                                key,
                                "paratrooper_weight_factor" | "paradrop_organization_factor" | "paratrooper_aa_defense" | "naval_invasion_prep_speed" | "air_invasion_preparation" | "planning_speed" | "offence" | "defence" | "breakthrough_factor" | "combat_entrenchment" | "org_damage_multiplier" | "str_damage_multiplier" | "cannot_retreat_while_attacking" | "cannot_retreat_while_defending" | "land_reinforce_rate" | "casualty_trickleback"
                                // Engine rules (docs/land.md#ability-modifiers); sickness feeds the real commander daily exposure rule.
                                | "dig_in_speed" | "dont_lose_dig_in_on_attack" | "no_supply_grace" | "org_loss_when_moving" | "planning_decay_rate_factor"
                                | "heat_attrition_factor" | "attrition" | "sickness_chance" | "war_support_reduction_on_damage"
                                | "max_planning" | "max_dig_in" | "river_crossing_factor" | "fortification_damage" | "fortification_collateral_chance"
                            ) {
                                definition.unsupported_modifiers.push(key.into());
                            }
                        } else {
                            definition.unsupported_modifiers.push(key.into());
                        }
                    }
                }
                definition.unsupported_modifiers.sort();
                definition.unsupported_modifiers.dedup();
                definitions.insert(id.into(), definition);
            }
        }
    }
    Ok(definitions)
}
