//! Native STATE/catalog building producers. Gameplay remains owned by sim domains.
use super::{EffectCtx, NONE, Op, Scope, World};
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::catalog_buildings::damage_catalog_stock;
use crate::sim::catalog_buildings::scripted_catalog_construction;
use crate::sim::nuclear_strikes::nuclear_damage_kind;
pub(super) fn effect_catalog_building(w: &mut World, ctx: &EffectCtx) -> Result<(), String> {
    let body = ctx.v.as_block().ok_or("building effect requires a block")?;
    let allowed: &[&str] = if ctx.lk == "damage_building" {
        &["type", "tags", "damage", "province", "state", "repair_speed_modifier"]
    } else {
        &["type", "level", "instant_build", "province", "state"]
    };
    if body.items.iter().any(|i| i.op != Op::Eq || i.key.as_deref().is_none_or(|key| !allowed.contains(&key))) {
        return Err("unknown building effect field/operator".into());
    }
    let number = |key: &str| body.get(key).and_then(|value| script_number(w, value, ctx.root, ctx.scope)).filter(|v| v.is_finite());
    // An id block is an exact location, just like its scalar equivalent.
    // Never turn an unknown selector into an unrestricted state-wide reward.
    let selector = body.get("province").and_then(|value| value.as_block());
    let mut sites = Vec::new();
    let mut all = false;
    let mut coastal = false;
    let mut ports = false;
    let mut border = false;
    let mut neighbor = None;
    let mut victory = None;
    let read_site = |value| {
        let id = script_number(w, value, ctx.root, ctx.scope)
            .filter(|v| *v > 0.0 && v.fract() == 0.0 && *v <= u32::MAX as f64)
            .ok_or("invalid exact building province")?;
        Ok::<_, String>(aoww_types::cast::f64_to_u32(id))
    };
    if let Some(filter) = selector {
        for item in filter.items.iter() {
            if item.key.as_deref() == Some("limit_to_victory_point") {
                if victory.is_some() || item.op == Op::None {
                    return Err("invalid victory point selector".into());
                }
                victory = Some(match (item.op, item.value.as_str()) {
                    (Op::Eq, Some("yes")) => (Op::Gt, 0.0),
                    (Op::Gt | Op::Ge | Op::Lt | Op::Le | Op::EqEq | Op::Ne, Some(value)) => {
                        let threshold = value.parse::<u32>().map_err(|_| "invalid victory point threshold")?;
                        (item.op, f64::from(threshold))
                    }
                    _ => return Err("invalid victory point selector".into()),
                });
                continue;
            }
            if item.op != Op::Eq {
                return Err("invalid province selector operator".into());
            }
            match (item.key.as_deref(), item.value.as_str()) {
                (Some("id"), _) => sites.push(read_site(&item.value)?),
                (Some("all_provinces"), Some("yes")) => all = true,
                (Some("limit_to_coastal"), Some("yes")) => coastal = true,
                (Some("limit_to_naval_base"), Some("yes")) => ports = true,
                (Some("limit_to_border"), Some("yes")) => border = true,
                (Some("limit_to_border_country"), Some(tag)) if neighbor.is_none() => {
                    let country = super::tag_index(w, tag, ctx.root, ctx.scope)
                        .filter(|&c| c != NONE && usize::from(c) < w.st.n_countries)
                        .ok_or("unknown border country")?;
                    neighbor = Some(CountryId(country));
                    border = true;
                }
                _ => return Err("unsupported province selector".into()),
            }
        }
        if all != sites.is_empty() || (!all && (coastal || ports || border || victory.is_some())) {
            return Err("ambiguous or empty province selector".into());
        }
    } else if let Some(value) = body.get("province") {
        sites.push(read_site(value)?);
    }
    let province = sites.first().copied();
    let state = if body.get("state").is_some() {
        let id = aoww_types::cast::f64_to_u32(
            number("state").filter(|v| *v > 0.0 && v.fract() == 0.0 && *v <= u32::MAX as f64).ok_or("invalid building state")?,
        );
        crate::script::state_by_id(w, id).ok_or("unknown building state id")?
    } else {
        match ctx.scope {
            Scope::State(state) => state,
            _ => province
                .and_then(|p| crate::sim::world_map_state::state_of_province(w, p))
                .ok_or("building effect requires an explicit STATE or province")?,
        }
    };
    // Two scalar sites in the original island rewards still name the
    // pre-split state. Preserve the exact province, never guess a new site.
    let state = if w.st.legacy_compatibility
        && ctx.lk == "add_building_construction"
        && body.get("state").is_none()
        && selector.is_none()
        && body.get_str("instant_build") == Some("yes")
        && matches!(body.get_str("type"), Some("coastal_bunker" | "bunker" | "naval_base"))
        && let Some(site) = body.get("province").and_then(|v| v.original_scalar()).and_then(|s| s.parse::<u32>().ok())
        && let Some(actual) = split_reward_state(w, state, site)
    {
        actual
    } else {
        state
    };
    let geography = w.st.states.get(state).ok_or("unknown building state")?;
    if all {
        sites.extend(geography.provinces.iter().copied().filter(|&p| {
            (!coastal || w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal))
                && (!ports || crate::sim::nuclear_strikes::naval_base_level(w, p) > 0)
                && victory.is_none_or(|(op, threshold)| {
                    let points = crate::sim::value_flags::vp_of(w, p as usize);
                    points > 0 && super::cmp(f64::from(points), op, threshold)
                })
                && (!border || borders_foreign_owner(w, state, p, neighbor))
        }));
    } else if let Some(&p) = sites.iter().find(|p| !geography.provinces.contains(p)) {
        let actual = crate::sim::world_map_state::state_of_province(w, p).and_then(|index| w.st.states.get(index)).map(|s| s.id);
        let owner = w.state_owner.get(state);
        let controller = w.controller.get(p as usize);
        return Err(format!(
            "building province is outside the target state | province={p} expected_state={} actual_state={actual:?} owner={owner:?} province_controller={controller:?}",
            geography.id
        ));
    }
    sites.sort_unstable();
    sites.dedup();
    if ctx.lk == "damage_building" && (all || sites.len() > 1) {
        return Err("damage requires a single target location".into());
    }
    let holder = crate::sim::world_map_state::state_holder(w, state);
    if holder == NONE {
        return Err("building state has no active controller".into());
    }
    if ctx.lk == "damage_building" {
        let amount = number("damage").filter(|v| *v >= 0.0 && *v <= u32::MAX as f64 / 1000.0).ok_or("invalid building damage")?;
        let damage = aoww_types::cast::f64_to_u32((amount * 1000.0).round());
        // Preserve the existing typed sabotage ledger's hundredth-level
        // rounding and accumulation; generic physical stock uses millis.
        let typed_hundredths = aoww_types::cast::f64_to_u32((amount * 100.0).round());
        let repair_speed_millionths = if body.get("repair_speed_modifier").is_some() {
            aoww_types::cast::f64_to_i32(
                (number("repair_speed_modifier").filter(|v| v.abs() <= 1000.0).ok_or("invalid finite repair speed carry")? * 1_000_000.0)
                    .round(),
            )
        } else {
            0
        };
        let mut ids = Vec::new();
        if let Some(id) = body.get_str("type") {
            ids.push(id.to_owned());
        }
        if let Some(tags) = body.get("tags") {
            let tags = if let Some(tag) = tags.as_str() {
                vec![tag.to_owned()]
            } else {
                tags.as_block().ok_or("invalid building tags")?.values().filter_map(|v| v.as_str()).map(str::to_owned).collect()
            };
            // A tag selects stock at this location. Absent sibling definitions
            // must not cancel damage to a present building. Explicit ids above
            // still require their own stock; typed counters use their domain.
            for (id, def) in &w.st.buildings.defs {
                if def.tags.iter().any(|tag| tags.contains(tag))
                    && (crate::sim::catalog_buildings::typed_catalog_kind(id).is_some()
                        || w.buildings.catalog_buildings.iter().any(|row| {
                            row.state as usize == state && row.id == *id && province.is_none_or(|p| row.province == p) && row.levels > 0
                        }))
                {
                    ids.push(id.clone());
                }
            }
        }
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Err("building damage has no exact target id/tag".into());
        }
        let mut candidate = w.clone();
        for id in ids {
            if let Some(kind) = crate::sim::catalog_buildings::typed_catalog_kind(&id) {
                if repair_speed_millionths != 0 {
                    return Err("typed damage repair-speed carry remains owned by its domain".into());
                }
                match kind {
                    crate::country_ai::BuildingKind::MilitaryFactory => {
                        crate::sim::occupation::damage_state_building(&mut candidate, state, 0, typed_hundredths)
                    }
                    crate::country_ai::BuildingKind::CivilFactory => {
                        crate::sim::occupation::damage_state_building(&mut candidate, state, 1, typed_hundredths)
                    }
                    crate::country_ai::BuildingKind::Infrastructure => {
                        crate::sim::occupation::damage_state_building(&mut candidate, state, 2, typed_hundredths)
                    }
                    crate::country_ai::BuildingKind::Dockyard => {
                        crate::sim::occupation::damage_state_building(&mut candidate, state, 3, typed_hundredths)
                    }
                    crate::country_ai::BuildingKind::AirBase => {
                        crate::sim::occupation::damage_state_building(&mut candidate, state, 4, typed_hundredths)
                    }
                    _ if nuclear_damage_kind(kind) => crate::sim::nuclear_strikes::damage_nuclear_building(
                        &mut candidate,
                        state,
                        province.unwrap_or(0),
                        kind,
                        damage.div_ceil(1000),
                    ),
                    _ => return Err("typed damage requires its exact domain counter".into()),
                }
            } else {
                damage_catalog_stock(&mut candidate, state, province, &id, damage, repair_speed_millionths)?;
            }
        }
        *w = candidate;
        return Ok(());
    }
    let id = body.get_str("type").ok_or("building effect needs an exact catalog id")?;
    let amount = if body.get("level").is_some() {
        aoww_types::cast::f64_to_i32(
            number("level").filter(|n| n.fract() == 0.0 && n.abs() <= u16::MAX as f64).ok_or("invalid building level change")?,
        )
    } else {
        1
    };
    if ctx.lk == "remove_building" {
        if amount <= 0 || all || sites.len() > 1 || body.get("instant_build").is_some() {
            return Err("catalog removal requires a positive level and a single location".into());
        }
        return scripted_catalog_construction(w, CountryId(holder), state, province.unwrap_or(0), id, -amount, true);
    }
    let instant = match body.get_str("instant_build") {
        None | Some("no") => false,
        Some("yes") => true,
        _ => return Err("invalid instant_build flag".into()),
    };
    if all || sites.len() > 1 {
        if !w.st.buildings.defs.get(id).is_some_and(|def| def.is_provincial) {
            return Err("multiple locations require a provincial building".into());
        }
        if sites.is_empty() {
            return Ok(());
        }
        // A late placement refusal must not leave a partially applied reward.
        let mut staged = w.clone();
        for site in sites {
            scripted_catalog_construction(&mut staged, CountryId(holder), state, site, id, amount, instant)?;
        }
        *w = staged;
        return Ok(());
    }
    // A control event can award a hub at a site that already has one.
    // Only an existing hub satisfies this exact single-level grant.
    if instant
        && id == "supply_node"
        && amount == 1
        && let Some(site) = province
        && w.controller.get(site as usize) == Some(&CountryId(holder))
        && crate::sim::catalog_buildings::catalog_existing_levels(w, state, site, id) == 1
    {
        return Ok(());
    }
    // A single instant site can only receive levels up to its local
    // terrain ceiling. Keep multi-site grants all-or-nothing above.
    let amount = if instant
        && amount > 0
        && let Some(site) = province
        && matches!(id, "bunker" | "coastal_bunker" | "naval_base")
        && w.controller.get(site as usize) == Some(&CountryId(holder))
        && (id == "bunker" || w.st.map.defs.get(site as usize).is_some_and(|d| d.coastal))
    {
        let limit = crate::sim::catalog_buildings::catalog_building_limit(w, state, site, id, 10);
        let existing = crate::sim::catalog_buildings::catalog_existing_levels(w, state, site, id);
        let queued =
            w.production.build_queue.iter().flatten().filter(|p| !p.repair && p.province == site && p.kind.vanilla_id() == id).count();
        let room = limit.saturating_sub(existing).saturating_sub(aoww_types::cast::to_i32(queued)).max(0);
        if room == 0 && limit > 0 {
            return Ok(());
        }
        if limit > 0 { amount.min(room) } else { amount }
    } else {
        amount
    };
    scripted_catalog_construction(w, CountryId(holder), state, province.unwrap_or(0), id, amount, instant).map_err(|error| {
        if !super::audit_detail_wanted(ctx.lk) || !error.contains(" | ") {
            return error;
        }
        let slots = crate::country_ai::state_building_slots(w, state);
        let used = crate::country_ai::state_used_slots(w, state);
        let reserved = crate::sim::catalog_buildings::catalog_reserved_slots(w, state);
        let queued_slots = w
            .production
            .build_queue
            .get(usize::from(holder))
            .into_iter()
            .flatten()
            .filter(|p| p.state as usize == state && p.kind.takes_slot() && !p.repair)
            .count();
        format!(
            "{error} state_id={} holder={holder} owner={:?} slots={slots} used={used} reserved={reserved} queued_slots={queued_slots}",
            w.st.states.get(state).map_or(0, |s| s.id),
            w.state_owner.get(state)
        )
    })
}

/// Legacy state, province and current state must all match. A change
/// of ownership or a split front invalidates this compatibility rule.
fn split_reward_state(w: &World, state: usize, site: u32) -> Option<usize> {
    let actual = crate::sim::world_map_state::state_of_province(w, site)?;
    if !matches!((w.st.states.get(state)?.id, site, w.st.states.get(actual)?.id), (335, 7381, 1058) | (335, 4608, 1051)) {
        return None;
    }
    let owner = *w.state_owner.get(state)?;
    (owner != NONE
        && w.state_owner.get(actual) == Some(&owner)
        && crate::sim::world_map_state::state_holder(w, state) == owner
        && crate::sim::world_map_state::state_holder(w, actual) == owner
        && w.controller.get(site as usize) == Some(&owner))
    .then_some(actual)
}

// As in the neighbouring-state scope, national boundaries follow ownership,
// not temporary front lines or coastlines.
fn borders_foreign_owner(w: &World, state: usize, province: u32, neighbor: Option<CountryId>) -> bool {
    let Some(&owner) = w.state_owner.get(state).filter(|&&owner| owner != NONE) else { return false };
    w.st.is_land(province as usize)
        && w.st.map.neighbors(province as usize).iter().any(|&q| {
            w.st.is_land(q as usize)
                && crate::sim::world_map_state::state_of_province(w, q)
                    .and_then(|other| w.state_owner.get(other))
                    .is_some_and(|&other| other != NONE && other != owner && neighbor.is_none_or(|target| target == other))
        })
}
