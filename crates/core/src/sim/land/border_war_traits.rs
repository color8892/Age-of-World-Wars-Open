//! Land commander trait modifiers consumed by border wars and naval landings. The source is
//! common/unit_leader, distinct from country leader and operative traits.
use std::path::Path;

pub use aoww_world::{BorderWarTraitCatalog, BorderWarTraitDef};

fn supported(key: &str) -> bool {
    matches!(
        key,
        "attack"
            | "defence"
            | "army_attack_factor"
            | "army_defence_factor"
            | "army_infantry_attack_factor"
            | "army_infantry_defence_factor"
            | "army_armor_attack_factor"
            | "army_armor_defence_factor"
            | "army_artillery_attack_factor"
            | "army_artillery_defence_factor"
            | "cavalry_attack_factor"
            | "cavalry_defence_factor"
            | "motorized_attack_factor"
            | "motorized_defence_factor"
            | "mechanized_attack_factor"
            | "mechanized_defence_factor"
            | "planning_speed"
            | "max_planning"
            | "max_planning_factor"
            | "supply_consumption_factor"
            | "max_dig_in"
            | "max_dig_in_factor"
            | "dig_in_speed_factor"
            | "out_of_supply_factor"
            | "terrain_penalty_reduction"
            | "amphibious_invasion"
            | "amphibious_invasion_defence"
            | "naval_invasion_penalty"
            | "invasion_preparation"
            | "naval_invasion_prep_speed"
            | "paratrooper_weight_factor"
            | "extra_paratrooper_supply_grace"
            | "paradrop_organization_factor"
            | "air_invasion_preparation"
            | "paratrooper_aa_defense"
            | "command_abilities_cost_factor"
            | "recon_factor"
            | "recon_factor_while_entrenched"
    ) || (key.starts_with("modifier_army_sub_unit_") && (key.ends_with("_attack_factor") || key.ends_with("_defence_factor")))
}

pub fn load(game_dir: &Path) -> Result<BorderWarTraitCatalog, String> {
    let dir = game_dir.join("common/unit_leader");
    // A pack without leader traits has no border commanders: no files, not an error.
    let mut files: Vec<_> = if dir.exists() {
        std::fs::read_dir(&dir)
            .map_err(|e| format!("border commander traits {}: {e}", dir.display()))?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<Result<_, _>>()
            .map_err(|e| format!("border commander trait directory: {e}"))?
    } else {
        Vec::new()
    };
    files.retain(|p| p.extension().is_some_and(|e| e == "txt"));
    files.sort();
    let mut out = BorderWarTraitCatalog {
        sickness: crate::sim::leader_sickness::load_rules(game_dir)?,
        abilities: crate::sim::army_ability_data::load(game_dir)?,
        ..Default::default()
    };
    for path in files {
        let text = crate::pdx::read_text(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (root, errors) = crate::pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed commander traits {}", path.display()));
        }
        let Some(traits) = root.get_block("leader_traits") else { continue };
        for item in &traits.items {
            let (Some(id), Some(body)) = (item.key, item.value.as_block()) else { continue };
            if !matches!(body.get_str("type"), Some("corps_commander" | "field_marshal" | "land" | "all")) {
                continue;
            }
            let mut def = BorderWarTraitDef::default();
            for enabled in body.items.iter().filter(|i| i.key == Some("enable_ability")) {
                if let Some(id) = enabled.value.as_str() {
                    def.enabled_abilities.insert(id.into());
                } else {
                    return Err(format!("invalid commander ability unlock {id}"));
                }
            }
            if let Some(personal) = body.get_block("non_shared_modifier") {
                for item in &personal.items {
                    if let (Some(key), Some(value)) = (item.key, item.value.as_f64()) {
                        if !value.is_finite() {
                            return Err(format!("nonfinite personal commander modifier {id}.{key}"));
                        }
                        *def.personal_modifiers.entry(key.into()).or_default() += value;
                    }
                }
            }
            let marshal_only = body.get_str("type") == Some("field_marshal");
            // Keep command scopes distinct. non_shared_modifier remains
            // personal XP/skill data and is not applied to divisions.
            for container in ["modifier", "corps_commander_modifier", "field_marshal_modifier"] {
                let Some(mods) = body.get_block(container) else { continue };
                for modifier in &mods.items {
                    let Some(key) = modifier.key else { continue };
                    if let Some(value) = modifier.value.as_f64() {
                        if !value.is_finite() {
                            return Err(format!("nonfinite commander modifier {id}.{key}"));
                        }
                        if container == "field_marshal_modifier" || marshal_only && container == "modifier" {
                            *def.marshal_modifiers.entry(key.to_owned()).or_default() += value;
                        } else {
                            *def.modifiers.entry(key.to_owned()).or_default() += value;
                            if container == "modifier" {
                                *def.shared_modifiers.entry(key.to_owned()).or_default() += value;
                            }
                        }
                        if !supported(key) {
                            def.unsupported.push(key.to_owned());
                        }
                    } else if let Some(terrain) = modifier.value.as_block()
                        && crate::sim::LAND_TERRAINS.contains(&key)
                    {
                        if container == "field_marshal_modifier" || marshal_only {
                            def.unsupported.push(format!("{container}.{key}"));
                            continue;
                        }
                        let target = def.terrain.entry(key.to_owned()).or_default();
                        for effect in &terrain.items {
                            let Some(effect_key) = effect.key else { continue };
                            match (effect_key, effect.value.as_f64()) {
                                ("attack", Some(v)) if v.is_finite() => target.attack += v,
                                ("defence", Some(v)) if v.is_finite() => target.defense += v,
                                _ => def.unsupported.push(format!("{key}.{effect_key}")),
                            }
                        }
                    } else {
                        def.unsupported.push(key.to_owned());
                    }
                }
            }
            if body.get_block("field_marshal_modifier").is_some() {
                def.unsupported.push("field_marshal_modifier (not a corps commander modifier)".into());
            }
            def.unsupported.sort();
            def.unsupported.dedup();
            out.traits.insert(id.to_owned(), def);
        }
    }
    if out.sickness.is_some() && !out.traits.contains_key("sick") {
        return Err("native sickness hook lacks sick trait definition".into());
    }
    Ok(out)
}
