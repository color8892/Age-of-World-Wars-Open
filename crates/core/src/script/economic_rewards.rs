//! Validated building, inventory transfer and resource-right rewards.
use super::{EffectCtx, Op, Scope, ScriptValue, World, audit_count};
use crate::script::country_script_number;
use crate::script::note_reward_failure;
use crate::script::tag_index;
use crate::sim::CountryId;
use crate::sim::catalog_buildings::scripted_catalog_construction;
use crate::sim::production::send_named_model_stock;
use crate::sim::production::send_planes;
use crate::sim::production::send_stock_equipment;
use crate::sim::resource_effects::grant_resource_rights;

pub(super) fn effect_economic_rewards(w: &mut World, ctx: &EffectCtx) {
    if economic_reward(w, ctx).is_none() {
        note_reward_failure(w, CountryId(ctx.country), ctx.key);
    }
}

fn economic_reward(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let number = |v: &ScriptValue| {
        country_script_number(w, v, CountryId(ctx.country))
            .filter(|n| n.is_finite() && n.fract() == 0.0 && *n >= 0.0 && *n <= i32::MAX as f64)
    };
    if ctx.lk == "remove_resource_rights" {
        let Scope::Country(receiver) = ctx.scope else {
            return None;
        };
        let id = aoww_types::cast::f64_to_u32(number(ctx.v)?);
        let state = w.st.states.iter().position(|s| s.id == id)?;
        w.resources.resource_rights.retain(|r| !(r.receiver == receiver && r.state as usize == state));
        w.commerce.trade.res_production = crate::sim::trade::resource_production(w);
        return Some(());
    }
    let b = ctx.v.as_block()?;
    let allowed: &[&str] = match ctx.lk {
        "give_resource_rights" => &["receiver", "state", "resources"],
        "send_equipment" => &["target", "amount", "equipment", "type"],
        "set_building_level" => &["type", "level", "instant_build", "province"],
        _ => return None,
    };
    if b.items.iter().any(|i| i.key.as_deref().is_none_or(|k| !allowed.contains(&k))) {
        return None;
    }
    match ctx.lk {
        "give_resource_rights" => {
            let Scope::Country(grantor) = ctx.scope else {
                return None;
            };
            let receiver = tag_index(w, b.get_str("receiver")?, ctx.root, ctx.scope)?;
            let id = aoww_types::cast::f64_to_u32(number(b.get("state")?)?);
            let state = w.st.states.iter().position(|s| s.id == id)?;
            let mut resources = (1u8 << crate::sim::res::N) - 1;
            if let Some(v) = b.get("resources") {
                resources = 0;
                for item in &v.as_block()?.items {
                    let r = crate::sim::res::NAMES.iter().position(|name| *name == item.value.as_str().unwrap_or(""))?;
                    resources |= 1 << r;
                }
            }
            grant_resource_rights(w, grantor, CountryId(receiver), state, resources).ok()?;
        }
        "send_equipment" => {
            let Scope::Country(source) = ctx.scope else {
                return None;
            };
            let target = tag_index(w, b.get_str("target")?, ctx.root, ctx.scope)?;
            let amount = aoww_types::cast::f64_to_i64(number(b.get("amount")?)?);
            let id = b.get_str("equipment").or_else(|| b.get_str("type"))?;
            // Category totals cannot faithfully select an individual unnamed model.
            let plane = crate::sim::EquipmentType::from_id(id).filter(|k| k.stock_slot().is_none()).or_else(|| crate::sim::plane_kind(id));
            if let Some(kind) = plane {
                send_planes(w, source, target, kind, amount).ok()?;
            } else if let Some(kind) = crate::sim::EquipmentType::from_id(id) {
                send_stock_equipment(w, source, target, kind, amount).ok()?;
            } else {
                send_named_model_stock(w, source, target, id, amount).ok()?;
            }
        }
        "set_building_level" => {
            let Scope::State(state) = ctx.scope else {
                return None;
            };
            let level = aoww_types::cast::f64_to_i32(number(b.get("level")?)?);
            if b.get_str("instant_build").is_some_and(|s| s != "yes") {
                return None;
            }
            let id = b.get_str("type")?;
            if crate::sim::catalog_buildings::typed_catalog_kind(id).is_none() && w.st.buildings.defs.contains_key(id) {
                let province = b.get("province").map(|value| number(value).map(aoww_types::cast::f64_to_u32)).unwrap_or(Some(0))?;
                let before = crate::sim::catalog_buildings::catalog_existing_levels(w, state, province, id);
                let owner = crate::sim::world_map_state::state_holder(w, state);
                scripted_catalog_construction(w, CountryId(owner), state, province, id, level - before, true).ok()?;
                return Some(());
            }
            if let Some(kind) = crate::sim::catalog_buildings::typed_catalog_kind(id)
                && b.get("province").is_none()
                && level > crate::sim::catalog_buildings::catalog_existing_levels(w, state, 0, id)
                && level
                    > crate::sim::catalog_buildings::catalog_building_limit(
                        w,
                        state,
                        0,
                        id,
                        match kind {
                            crate::country_ai::BuildingKind::AirBase => 10,
                            _ => i32::MAX / 2,
                        },
                    )
            {
                return None;
            }
            match id {
                "arms_factory" if b.get("province").is_none() => *w.buildings.state_mil.get_mut(state)? = level,
                "industrial_complex" if b.get("province").is_none() => *w.buildings.state_civ.get_mut(state)? = level,
                "dockyard" if b.get("province").is_none() => *w.buildings.state_dock.get_mut(state)? = level,
                "air_base" if b.get("province").is_none() && level <= 10 => {
                    *w.buildings.state_air_base.get_mut(state)? = aoww_types::cast::to_u8(level)
                }
                "bunker" | "coastal_bunker" if level <= 10 => {
                    let state_provinces = &w.st.states.get(state)?.provinces;
                    let v = b.get("province")?;
                    let mut selected = Vec::new();
                    if let Some(p) = v.as_f64() {
                        if p.fract() != 0.0 || p < 0.0 || p > u32::MAX as f64 {
                            return None;
                        }
                        selected.push(aoww_types::cast::f64_to_u32(p));
                    } else {
                        let filter = v.as_block()?;
                        if filter.items.iter().any(|i| !matches!(i.key.as_deref(), Some("all_provinces" | "id" | "level"))) {
                            return None;
                        }
                        if filter.get_str("all_provinces") == Some("yes") {
                            selected = state_provinces.clone();
                        }
                        for item in filter.items.iter().filter(|i| i.key.as_deref() == Some("id")) {
                            selected.push(aoww_types::cast::f64_to_u32(number(&item.value)?));
                        }
                        if selected.is_empty() {
                            return None;
                        }
                        if selected.iter().any(|p| !state_provinces.contains(p)) {
                            return None;
                        }
                        let forts = if b.get_str("type") == Some("bunker") { &w.buildings.land_forts } else { &w.buildings.coastal_forts };
                        for item in filter.items.iter().filter(|i| i.key.as_deref() == Some("level")) {
                            let n = aoww_types::cast::f64_to_i32(number(&item.value)?);
                            selected.retain(|p| {
                                forts.get(*p as usize).is_some_and(|old| {
                                    let old = i32::from(*old);
                                    match item.op {
                                        Op::Gt => old > n,
                                        Op::Lt => old < n,
                                        Op::Ge => old >= n,
                                        Op::Le => old <= n,
                                        Op::Ne => old != n,
                                        _ => old == n,
                                    }
                                })
                            });
                        }
                    }
                    if selected.iter().any(|p| !state_provinces.contains(p)) {
                        return None;
                    }
                    if selected.is_empty() {
                        audit_count("intentional_noop_effect", ctx.key);
                        return Some(());
                    }
                    if selected.iter().any(|&p| {
                        level > crate::sim::catalog_buildings::catalog_existing_levels(w, state, p, id)
                            && level > crate::sim::catalog_buildings::catalog_building_limit(w, state, p, id, 10)
                    }) {
                        return None;
                    }
                    let forts =
                        if b.get_str("type") == Some("bunker") { &mut w.buildings.land_forts } else { &mut w.buildings.coastal_forts };
                    for p in selected {
                        if let Some(slot) = forts.get_mut(p as usize) {
                            *slot = aoww_types::cast::to_u8(level);
                        }
                    }
                }
                _ => return None,
            }
        }
        _ => return None,
    }
    Some(())
}
