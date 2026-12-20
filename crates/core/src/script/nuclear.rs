//! State nuclear production building effects; queued construction shares the player's
//! permissions and technology gates, while explicit instant script grants bypass research.
use super::{EffectCtx, Scope, ScriptValue, World, audit_unsupported};
use crate::country_ai::BuildingKind;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::nuclear::change_reactor_levels;
use crate::sim::nuclear::damage_reactor;
use crate::sim::nuclear_strikes::schedule_nuclear_strike;

pub(super) fn effect_launch_nuke(w: &mut World, ctx: &EffectCtx) -> bool {
    let &EffectCtx { key, lk, v, root, scope, country, .. } = ctx;
    if lk != "launch_nuke" {
        return false;
    }
    let result = (|| {
        let b = v.as_block()?;
        let kind = match if b.get("nuke_type").is_some() { b.get_str("nuke_type")? } else { "nuclear_bomb" } {
            "nuclear_bomb" => 0,
            "thermonuclear_bomb" => 1,
            _ => return None,
        };
        let consume = match if b.get("use_nuke").is_some() { b.get_str("use_nuke")? } else { "no" } {
            "yes" => true,
            "no" => false,
            _ => return None,
        };
        let number = |value: &ScriptValue| {
            script_number(w, value, root, scope)
                .filter(|v| v.is_finite() && (0.0..=u32::MAX as f64).contains(v) && v.fract() == 0.0)
                .map(aoww_types::cast::f64_to_u32)
        };
        let controller = if b.get("controller").is_some() { Some(tag_index(w, b.get_str("controller")?, root, scope)?) } else { None };
        let province = b.get("province").or_else(|| b.get("provinve"));
        if province.is_some() && b.get("state").is_some() {
            return None;
        }
        let target = if let Some(province) = province {
            let p = number(province)?;
            if controller.is_some_and(|c| w.controller.get(p as usize) != Some(&aoww_types::CountryId(c))) {
                return None;
            }
            p
        } else {
            let state = crate::script::state_by_id(w, number(b.get("state")?)?)?;
            w.st.states
                .get(state)?
                .provinces
                .iter()
                .copied()
                .filter(|&p| w.st.is_land(p as usize) && controller.is_none_or(|c| w.controller.get(p as usize).is_some_and(|&c2| c2 == c)))
                .min_by_key(|&p| (!w.wars.at_war(country, w.controller.get(p as usize).map_or(crate::sim::NONE, |c| c.raw())), p))?
        };
        schedule_nuclear_strike(w, country, target, kind, consume).ok()
    })();
    if result.is_none() {
        audit_unsupported("effect", key);
    }
    true
}

pub(super) fn effect_nuclear_buildings(w: &mut World, ctx: &EffectCtx) -> bool {
    let &EffectCtx { key, lk, v, root, scope, country, .. } = ctx;
    if !matches!(lk, "add_building_construction" | "set_building_level" | "damage_building" | "remove_building") {
        return false;
    }
    let Some(b) = v.as_block() else { return false };
    let Some(kind) = b.get_str("type").and_then(BuildingKind::reactor_from_id) else { return false };
    let state = if let Some(raw) = b.get("state") {
        script_number(w, raw, root, scope)
            .filter(|v| v.is_finite() && *v >= 0.0 && v.fract() == 0.0 && *v <= u32::MAX as f64)
            .and_then(|id| crate::script::state_by_id(w, aoww_types::cast::f64_to_u32(id)))
    } else {
        match scope {
            Scope::State(state) => Some(state),
            _ => w.capital.get(country as usize).and_then(|&p| crate::sim::world_map_state::state_of_province(w, p.raw())),
        }
    };
    let Some(state) = state else {
        audit_unsupported("effect", key);
        return true;
    };
    if lk == "damage_building" {
        let damage = b.get("damage").and_then(|v| script_number(w, v, root, scope)).filter(|v| v.is_finite() && *v > 0.0);
        if let Some(damage) = damage {
            damage_reactor(w, state, kind, damage);
        } else {
            audit_unsupported("effect", key);
        }
        return true;
    }
    let level = match b.get("level") {
        Some(value) => script_number(w, value, root, scope),
        None => Some(1.0),
    }
    .filter(|v| v.is_finite() && (0.0..=255.0).contains(v) && v.fract() == 0.0);
    let Some(level) = level.map(aoww_types::cast::f64_to_i32) else {
        audit_unsupported("effect", key);
        return true;
    };
    if lk == "remove_building" {
        change_reactor_levels(w, state, kind, -level);
    } else if lk == "set_building_level" {
        let before = w
            .strategic
            .nuclear_reactors
            .iter()
            .find(|r| r.state as usize == state && Some(r.kind) == kind.reactor_index())
            .map_or(0, |r| r.levels as i32);
        change_reactor_levels(w, state, kind, level - before);
    } else if b.get_str("instant_build") == Some("yes") {
        change_reactor_levels(w, state, kind, level);
    } else {
        let owner = crate::sim::world_map_state::state_holder(w, state);
        if owner != crate::sim::NONE {
            let outcome = crate::sim::world_commands::apply_commands(
                w,
                &[crate::sim::Command::Economy(crate::sim::EconomyCommand::Build {
                    owner: CountryId(owner),
                    state: aoww_types::cast::to_u32(state),
                    province: 0,
                    kind,
                    count: aoww_types::cast::to_u16(level),
                })],
            );
            if !outcome.rejected.is_empty() {
                audit_unsupported("effect", key);
            }
        }
    }
    true
}
