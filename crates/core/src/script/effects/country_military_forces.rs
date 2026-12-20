use crate::script::catalog_buildings::effect_catalog_building;
use crate::script::effect_dispatch::build_railway;
use crate::script::flag_name;
use crate::script::note_reward_failure;
use crate::script::raids::script_unit;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::script::{EffectCtx, NONE, Op, Scope, ScriptValue, World, audit_unsupported};
use crate::sim::CountryId;
use crate::sim::aces::add_ace;
use crate::sim::air_navy::new_wing;
use crate::sim::equipment_designs::freeze_script_train_model;
use crate::sim::leader_sickness::clear_leader_sickness_immunity;
use crate::sim::production::draw_equipment;
use crate::sim::sea_refuel::reconcile_sea_refuel_stock_loss;
use crate::sim::value_flags::clear_flag_info;
use crate::sim::value_flags::set_flag_info;

/// Effects: buildings, production and equipment.
pub(in crate::script) fn effect_military(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, scope, num, country, .. } = *ctx;
    match lk {
        "build_railway" => {
            if let Some(block) = v.as_block() {
                build_railway(world, block);
            }
        }
        "add_building_construction" | "damage_building" => {
            if let Err(error) = effect_catalog_building(world, ctx) {
                // Keep the global counters and save-independent UI keys bounded.
                // Per-site counts belong only to the opt-in diagnostic sample.
                let (reason, detail) = error.split_once(" | ").unwrap_or((&error, ""));
                let category = format!("{key}:{reason}");
                if crate::script::audit_detail_wanted(key) {
                    crate::script::audit_detail_print(
                        &category,
                        &format!("day={} country={country} scope={scope:?} {detail} {v:?}", world.day),
                    );
                }
                note_reward_failure(world, CountryId(country), &category);
            }
        }
        "add_land_fort" => {
            let (prov, lvl) = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => (None, s.parse::<i32>().unwrap_or(1)),
                ScriptValue::Block(b) => {
                    let p = b.get("province").and_then(|x| x.as_f64()).map(aoww_types::cast::f64_to_u32);
                    let l = aoww_types::cast::f64_to_i32(b.get("level").and_then(|x| x.as_f64()).unwrap_or(1.0));
                    (p, l)
                }
            };
            let target_prov = prov.or_else(|| match scope {
                Scope::State(i) => world.st.states.get(i).map(|s| s.capital),
                Scope::Country(c) => world.capital.get(c as usize).map(|p| p.raw()).filter(|&p| p != u32::MAX),
                Scope::Character(ch) => {
                    world.capital.get(crate::script::character_country(world, ch) as usize).map(|p| p.raw()).filter(|&p| p != u32::MAX)
                }
                Scope::Mio(m) => {
                    world.capital.get(crate::sim::mio::mio_country(world, m) as usize).map(|p| p.raw()).filter(|&p| p != u32::MAX)
                }
                Scope::Unit(id) => script_unit(world, id).map(|d| d.loc),
            });
            if let Some(p) = target_prov
                && (p as usize) < world.buildings.land_forts.len()
                && let Some(state) = crate::sim::world_map_state::state_of_province(world, p)
            {
                let limit = crate::sim::catalog_buildings::catalog_building_limit(world, state, p, "bunker", 10);
                if let Some(fort) = world.buildings.land_forts.get_mut(p as usize) {
                    *fort = aoww_types::cast::to_u8((*fort as i32 + lvl).clamp(0, limit.max(*fort as i32)));
                }
            }
        }
        "add_coastal_fort" => {
            let (prov, lvl) = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => (None, s.parse::<i32>().unwrap_or(1)),
                ScriptValue::Block(b) => {
                    let p = b.get("province").and_then(|x| x.as_f64()).map(aoww_types::cast::f64_to_u32);
                    let l = aoww_types::cast::f64_to_i32(b.get("level").and_then(|x| x.as_f64()).unwrap_or(1.0));
                    (p, l)
                }
            };
            let target_prov = prov.or_else(|| match scope {
                Scope::State(i) => world.st.states.get(i).and_then(|s| {
                    s.provinces.iter().find(|&&p| world.st.map.defs.get(p as usize).is_some_and(|d| d.coastal)).copied().or(Some(s.capital))
                }),
                Scope::Country(c) => world.capital.get(c as usize).map(|p| p.raw()).filter(|&p| p != u32::MAX),
                Scope::Character(ch) => {
                    world.capital.get(crate::script::character_country(world, ch) as usize).map(|p| p.raw()).filter(|&p| p != u32::MAX)
                }
                Scope::Mio(m) => {
                    world.capital.get(crate::sim::mio::mio_country(world, m) as usize).map(|p| p.raw()).filter(|&p| p != u32::MAX)
                }
                Scope::Unit(id) => script_unit(world, id).map(|d| d.loc),
            });
            if let Some(p) = target_prov
                && (p as usize) < world.buildings.coastal_forts.len()
                && let Some(state) = crate::sim::world_map_state::state_of_province(world, p)
            {
                let limit = crate::sim::catalog_buildings::catalog_building_limit(world, state, p, "coastal_bunker", 10);
                if let Some(fort) = world.buildings.coastal_forts.get_mut(p as usize) {
                    *fort = aoww_types::cast::to_u8((*fort as i32 + lvl).clamp(0, limit.max(*fort as i32)));
                }
            }
        }
        "add_air_base" => {
            let (state_opt, lvl) = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => (None, s.parse::<i32>().unwrap_or(1)),
                ScriptValue::Block(b) => {
                    let st = b.get("state").and_then(|x| x.as_f64()).map(|x| aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(x)));
                    let l = aoww_types::cast::f64_to_i32(b.get("level").and_then(|x| x.as_f64()).unwrap_or(1.0));
                    (st, l)
                }
            };
            let target_state = state_opt.or_else(|| match scope {
                Scope::State(i) => Some(i),
                Scope::Country(c) => (0..world.st.states.len()).find(|&i| world.state_owner.get(i).is_some_and(|&owner| owner == c)),
                Scope::Character(ch) => {
                    let c = crate::script::character_country(world, ch);
                    (0..world.st.states.len()).find(|&i| world.state_owner.get(i).is_some_and(|&owner| owner == c))
                }
                Scope::Mio(m) => {
                    let c = crate::sim::mio::mio_country(world, m);
                    (0..world.st.states.len()).find(|&i| world.state_owner.get(i).is_some_and(|&owner| owner == c))
                }
                Scope::Unit(id) => script_unit(world, id).and_then(|d| crate::sim::world_map_state::state_of_province(world, d.loc)),
            });
            if let Some(s) = target_state
                && let Some(base) = world.buildings.state_air_base.get_mut(s)
            {
                *base = aoww_types::cast::to_u8((*base as i32 + lvl).clamp(0, 10));
            }
        }
        "add_air_wing" => {
            let (wtype_str, count) = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => (s.as_str(), 100),
                ScriptValue::Block(b) => {
                    let t = b.get("type").and_then(|x| x.as_str()).unwrap_or("fighter");
                    let c =
                        aoww_types::cast::f64_to_u32(b.get("count").or_else(|| b.get("amount")).and_then(|x| x.as_f64()).unwrap_or(100.0));
                    (t, c)
                }
            };
            let wtype = match wtype_str.to_lowercase().as_str() {
                "cas" => crate::sim::AirWingType::CAS,
                "bomber" | "strategic_bomber" => crate::sim::AirWingType::StrategicBomber,
                "transport" | "transport_plane" => crate::sim::AirWingType::Transport,
                "scout" | "scout_plane" => crate::sim::AirWingType::Scout,
                _ => crate::sim::AirWingType::Fighter,
            };
            let owner = match scope {
                Scope::Country(c) => c,
                Scope::State(i) => world.state_owner.get(i).map_or(NONE, |o| o.raw()),
                Scope::Character(ch) => crate::script::character_country(world, ch),
                Scope::Mio(m) => crate::sim::mio::mio_country(world, m),
                Scope::Unit(id) => script_unit(world, id).map_or(NONE, |d| d.owner.raw()),
            };
            if owner == NONE {
                return;
            }
            // New planes join the country's aircraft; they form a wing at
            // the state in scope if it has an air base, else at the
            // country's best air base, else they stay in the reserve.
            match wtype {
                crate::sim::AirWingType::Fighter => {
                    if let Some(slot) = world.pools.fighters.get_mut(owner as usize) {
                        *slot += aoww_types::cast::to_i32(count);
                    }
                }
                crate::sim::AirWingType::CAS => {
                    if let Some(slot) = world.pools.cas.get_mut(owner as usize) {
                        *slot += aoww_types::cast::to_i32(count);
                    }
                }
                crate::sim::AirWingType::StrategicBomber => {
                    if let Some(slot) = world.pools.bombers.get_mut(owner as usize) {
                        *slot += aoww_types::cast::to_i32(count);
                    }
                }
                crate::sim::AirWingType::Transport => {
                    if let Some(slot) = world.pools.transports.get_mut(owner as usize) {
                        *slot += aoww_types::cast::to_i32(count);
                    }
                }
                crate::sim::AirWingType::Scout => {
                    if let Some(slot) = world.pools.scouts.get_mut(owner as usize) {
                        *slot = slot.saturating_add(aoww_types::cast::to_i32(count.min(i32::MAX as u32)));
                    }
                }
            }
            let is_base = |w: &World, i: usize| {
                crate::sim::world_map_state::state_holder(w, i) == owner && w.buildings.state_air_base.get(i).copied().unwrap_or(0) > 0
            };
            let base = match scope {
                Scope::State(i) if is_base(world, i) => Some(i),
                _ => (0..world.st.states.len())
                    .filter(|&i| is_base(world, i))
                    .max_by_key(|&i| (world.buildings.state_air_base.get(i).copied().unwrap_or(0), std::cmp::Reverse(i))),
            };
            if let Some(b) = base {
                let wing = new_wing(world, CountryId(owner), aoww_types::cast::to_u16(b), wtype, count);
                world.air.wings.push(wing);
            }
        }
        "add_equipment" | "add_equipment_to_stockpile" => {
            if let Some(x) = v.as_str().and_then(|s| s.parse::<i64>().ok()) {
                if x < 0 {
                    draw_equipment(world, country as usize, 0, x.saturating_abs(), false);
                } else if let Some(slot) = world.equipment.stockpiles.get_mut(country as usize).and_then(|s| s.first_mut()) {
                    *slot = slot.saturating_add(x);
                }
            } else if let Some(b) = v.as_block() {
                // A number, or a scripted constant / variable (`heavy_fighter_buy_amount`).
                let amount = b
                    .get_str("amount")
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| {
                        b.get("amount").and_then(|x| script_number(world, x, ctx.root, ctx.scope)).map(aoww_types::cast::f64_to_i64)
                    })
                    .unwrap_or(0);
                let Some(eq_id) = b.get_str("type") else {
                    audit_unsupported("effect", ctx.key);
                    return;
                };
                // Native NOR (and other rewards) names its stock variant
                // with variant_name; version_name is the existing adapter.
                // Never erase a malformed/contradictory named identity by
                // falling through to an anonymous category grant.
                let mut version_name: Option<&str> = None;
                for item in b.items.iter().filter(|i| matches!(i.key.as_deref(), Some("variant_name" | "version_name"))) {
                    let Some(name) = item.value.as_str().filter(|name| !name.is_empty()) else {
                        audit_unsupported("effect", ctx.key);
                        return;
                    };
                    if item.op != Op::Eq || version_name.is_some_and(|prior| prior != name) {
                        audit_unsupported("effect", ctx.key);
                        return;
                    }
                    version_name = Some(name);
                }
                // Convoys (`type = convoy`, `convoy_1`) are the country's convoy count.
                if eq_id.starts_with("convoy") {
                    if let Some(c) = world.pools.convoys.get_mut(country as usize) {
                        *c = aoww_types::cast::to_i32((*c as i64).saturating_add(amount).clamp(0, i32::MAX as i64));
                    }
                    reconcile_sea_refuel_stock_loss(
                        world,
                        CountryId(country),
                        "explicit national convoy removal: missing physical boats/cargo lost",
                    );
                    return;
                }
                if let Some(name) = version_name {
                    let creator = match b.get("producer").or_else(|| b.get("creator")) {
                        None => Some(country),
                        Some(v) => v.as_str().and_then(|tag| tag_index(world, tag, ctx.root, ctx.scope)),
                    };
                    if creator.is_none_or(|c| {
                        crate::sim::equipment_inventory::change_named_stock(world, CountryId(country), CountryId(c), eq_id, name, amount)
                            .is_err()
                    }) {
                        audit_unsupported("effect", ctx.key);
                    }
                    return;
                }
                let eq_type = crate::sim::EquipmentType::from_id(eq_id).or_else(|| world.st.equipment.kind_of(eq_id)).or_else(|| {
                    if eq_id.starts_with("infantry_equipment_") {
                        Some(crate::sim::EquipmentType::InfantryWeapons)
                    } else if eq_id.starts_with("artillery_equipment_") {
                        Some(crate::sim::EquipmentType::Artillery)
                    } else if eq_id.starts_with("light_tank_equipment_")
                        || eq_id.starts_with("medium_tank_equipment_")
                        || eq_id.starts_with("heavy_tank_equipment_")
                    {
                        Some(crate::sim::EquipmentType::Tanks)
                    } else if eq_id.starts_with("fighter_equipment_") {
                        Some(crate::sim::EquipmentType::Fighter)
                    } else if eq_id.starts_with("CAS_equipment_") {
                        Some(crate::sim::EquipmentType::Cas)
                    } else {
                        crate::sim::plane_kind(eq_id)
                    }
                });
                let Some(eq_type) = eq_type else {
                    audit_unsupported("effect", ctx.key);
                    return;
                };
                match eq_type {
                    crate::sim::EquipmentType::Train => {
                        if !crate::sim::train_inventory::train_inventory_valid(world) {
                            audit_unsupported("effect", ctx.key);
                            return;
                        }
                        // Existing unversioned removals draw from the total
                        // category; only positive exact-model grants freeze
                        // a native identity. Historical Unknown stock stays Unknown.
                        let model = if amount > 0 && world.equipment.train_stockpiles.get(country as usize).copied().unwrap_or(0) < i64::MAX
                        {
                            match freeze_script_train_model(world, CountryId(country), eq_id) {
                                Ok(model) => model,
                                Err(_) => {
                                    audit_unsupported("effect", ctx.key);
                                    return;
                                }
                            }
                        } else {
                            None
                        };
                        if crate::sim::train_inventory::add_train_stock(world, CountryId(country), model, amount).is_err() {
                            audit_unsupported("effect", ctx.key);
                        }
                    }
                    crate::sim::EquipmentType::Fighter => {
                        let amount = aoww_types::cast::to_i32(amount.clamp(i32::MIN as i64, i32::MAX as i64));
                        if let Some(slot) = world.pools.fighters.get_mut(country as usize) {
                            *slot = slot.saturating_add(amount).max(0);
                        }
                    }
                    crate::sim::EquipmentType::Cas => {
                        let amount = aoww_types::cast::to_i32(amount.clamp(i32::MIN as i64, i32::MAX as i64));
                        if let Some(slot) = world.pools.cas.get_mut(country as usize) {
                            *slot = slot.saturating_add(amount).max(0);
                        }
                    }
                    crate::sim::EquipmentType::Bomber => {
                        let amount = aoww_types::cast::to_i32(amount.clamp(i32::MIN as i64, i32::MAX as i64));
                        if let Some(slot) = world.pools.bombers.get_mut(country as usize) {
                            *slot = slot.saturating_add(amount).max(0);
                        }
                    }
                    crate::sim::EquipmentType::Transport => {
                        let amount = aoww_types::cast::to_i32(amount.clamp(i32::MIN as i64, i32::MAX as i64));
                        if let Some(slot) = world.pools.transports.get_mut(country as usize) {
                            *slot = slot.saturating_add(amount).max(0);
                        }
                    }
                    crate::sim::EquipmentType::Scout => {
                        let amount = aoww_types::cast::to_i32(amount.clamp(i32::MIN as i64, i32::MAX as i64));
                        if let Some(slot) = world.pools.scouts.get_mut(country as usize) {
                            *slot = slot.saturating_add(amount).max(0);
                        }
                    }
                    _ => {
                        let slot = eq_type.stock_slot().unwrap_or(0);
                        if amount < 0 {
                            draw_equipment(world, country as usize, slot, amount.saturating_abs(), false);
                        } else if let Some(s) = world.equipment.stockpiles.get_mut(country as usize).and_then(|s| s.get_mut(slot)) {
                            *s = s.saturating_add(amount);
                        }
                    }
                }
            }
        }
        "add_extra_state_shared_building_slots" => {
            let n = aoww_types::cast::f64_to_i32(
                num.or_else(|| v.as_block().and_then(|b| b.get("slots")).and_then(|x| x.as_f64())).unwrap_or(1.0),
            );
            let i = match scope {
                Scope::State(i) => Some(i),
                Scope::Country(c) => (0..world.st.states.len())
                    .filter(|&i| world.state_owner.get(i).is_some_and(|&owner| owner == c))
                    .max_by_key(|&i| (world.st.states.get(i).map_or(0, |st| st.infra), std::cmp::Reverse(i))),
                Scope::Character(_) | Scope::Mio(_) | Scope::Unit(_) => None,
            };
            if let Some(i) = i
                && let Some(slot) = world.buildings.state_extra_slots.get_mut(i)
            {
                *slot += n;
            }
        }
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Effects: states, cores, claims and flags.
pub(in crate::script) fn effect_states(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state, num, country, .. } = *ctx;
    match lk {
        "add_state_claim" | "remove_state_claim" => {
            let Some(state_id) =
                num.filter(|n| n.is_finite() && *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0).map(aoww_types::cast::f64_to_u32)
            else {
                return;
            };
            let Some(state) = crate::script::state_by_id(w, state_id) else { return };
            let Scope::Country(owner) = scope else { return };
            let Some(claims) = w.state_grid.state_claims.get_mut(state) else { return };
            if lk == "add_state_claim" {
                if let Err(i) = claims.binary_search(&owner) {
                    claims.insert(i, owner);
                }
            } else {
                claims.retain(|&claimant| claimant != owner);
            }
        }
        "add_core_of" | "remove_core_of" => {
            let Scope::State(state) = scope else { return };
            let Some(tag) = v.as_str() else { return };
            let country = if tag.eq_ignore_ascii_case("controller") {
                w.st.states.get(state).and_then(|st| w.controller.get(st.capital as usize)).map(|c| c.raw()).filter(|&c| c != NONE)
            } else {
                tag_index(w, tag, root, scope)
            };
            if let Some(country) = country {
                crate::sim::world_map_state::set_state_core(w, state, CountryId(country), lk == "add_core_of");
            }
        }
        "add_state_core" | "remove_state_core" => {
            let state_id = v.as_str().and_then(|value| {
                value.parse::<u32>().ok().or_else(|| value.eq_ignore_ascii_case("PREV").then_some(previous_state).flatten())
            });
            let Some(state_id) = state_id else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(state) = crate::script::state_by_id(w, state_id) else { return };
            let owner = match scope {
                Scope::Country(c) => c,
                Scope::State(i) => w.state_owner.get(i).map_or(NONE, |o| o.raw()),
                Scope::Character(ch) => crate::script::character_country(w, ch),
                Scope::Mio(m) => crate::sim::mio::mio_country(w, m),
                Scope::Unit(id) => script_unit(w, id).map_or(NONE, |d| d.owner.raw()),
            };
            if owner != NONE {
                crate::sim::world_map_state::set_state_core(w, state, CountryId(owner), lk == "add_state_core");
            }
        }
        // `set_character_flag = X` / `clr_character_flag = X` on the
        // person in scope. A block form (`flag = X days = 90`) keeps the
        // flag without its timer.
        "set_character_flag"
        | "clr_character_flag"
        | "clr_character_flag_delayed"
        | "set_character_flag_delayed"
        | "set_unit_leader_flag"
        | "clr_unit_leader_flag" => {
            let Scope::Character(ch) = scope else { return };
            let flag = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => Some(s.as_str().to_owned()),
                ScriptValue::Block(b) => b.get_str("flag").map(str::to_owned),
            };
            let Some(flag) = flag else { return };
            let Some(set) = w.people.character_flags.get_mut(ch as usize) else { return };
            if lk.starts_with("set") {
                set.insert(flag);
            } else {
                set.remove(&flag);
                if flag == "recently_sick" {
                    clear_leader_sickness_immunity(w, ch);
                }
            }
        }
        "set_state_flag" | "clr_state_flag" => {
            let raw = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("flag")));
            let name = raw.and_then(|r| flag_name(w, r, root, scope)).map(|n| n.into_owned());
            if raw.is_some() && name.is_none() {
                audit_unsupported("effect", key);
            }
            if let (Scope::State(i), Some(f)) = (scope, name)
                && let Some(flags) = w.script_vars.state_flags.get_mut(i)
            {
                if lk == "set_state_flag" {
                    flags.insert(f.clone());
                    let b = v.as_block();
                    let value = b.and_then(|b| b.get("value")).and_then(|x| x.as_f64());
                    let days = b.and_then(|b| b.get("days")).and_then(|x| x.as_f64());
                    set_flag_info(w, crate::sim::value_flags::STATE, aoww_types::cast::to_u32(i), &f, value, days);
                } else {
                    flags.remove(&f);
                    clear_flag_info(w, crate::sim::value_flags::STATE, aoww_types::cast::to_u32(i), &f);
                }
            }
        }
        "set_demilitarized_zone" => {
            if let Scope::State(i) = scope
                && let Some(s) = v.as_str()
                && (s.eq_ignore_ascii_case("yes") || s.eq_ignore_ascii_case("no"))
                && let Some(slot) = w.state_grid.state_demilitarized.get_mut(i)
            {
                *slot = s.eq_ignore_ascii_case("yes");
            }
        }
        "set_country_flag" | "clr_country_flag" => {
            let raw = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("flag")));
            let name = raw.and_then(|r| flag_name(w, r, root, scope)).map(|n| n.into_owned());
            if raw.is_some() && name.is_none() {
                audit_unsupported("effect", key);
            }
            if let Some(f) = name {
                if lk == "set_country_flag" {
                    if let Some(flags) = w.script_vars.flags.get_mut(country as usize) {
                        flags.insert(f.clone());
                    }
                    let b = v.as_block();
                    let value = b.and_then(|b| b.get("value")).and_then(|x| x.as_f64());
                    let days = b.and_then(|b| b.get("days")).and_then(|x| x.as_f64());
                    set_flag_info(w, crate::sim::value_flags::COUNTRY, country as u32, &f, value, days);
                } else {
                    if let Some(flags) = w.script_vars.flags.get_mut(country as usize) {
                        flags.remove(&f);
                    }
                    clear_flag_info(w, crate::sim::value_flags::COUNTRY, country as u32, &f);
                }
            }
        }
        "set_global_flag" | "clr_global_flag" => {
            let name = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("flag")));
            if let Some(name) = name {
                if lk == "set_global_flag" {
                    let block = v.as_block();
                    let days = block.and_then(|b| b.get("days")).and_then(|v| v.as_f64());
                    let value = block.and_then(|b| b.get("value")).and_then(|v| v.as_f64()).unwrap_or(1.0);
                    w.script_vars.global_flags.insert(
                        name.to_owned(),
                        crate::sim::GlobalFlag {
                            set_day: w.day,
                            expires: days.map(|d| w.day.saturating_add(aoww_types::cast::f64_to_u32(d.max(0.0)))),
                            value,
                        },
                    );
                } else {
                    w.script_vars.global_flags.remove(name);
                }
            }
        }
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// `add_ace` and the border war effects (`start_border_war`, `set_border_war_data`,
/// `cancel_border_war`, `finalize_border_war`). States are given by id (numbers or
/// variables); what cannot be read or applied is audited and changes nothing.
pub(in crate::script) fn effect_aces_and_border_wars(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, .. } = *ctx;
    let done = (|| {
        let b = v.as_block()?;
        let state = |w: &World, b: &crate::pdx::Script, k: &str| -> Option<u32> {
            let id = script_number(w, b.get(k)?, root, scope)?;
            if !id.is_finite() || id.fract() != 0.0 || !(1.0..=u32::MAX as f64).contains(&id) {
                return None;
            }
            crate::script::state_by_id(w, aoww_types::cast::f64_to_u32(id)).map(|i| aoww_types::cast::to_u32(i))
        };
        let milli = |w: &World, b: &crate::pdx::Script, k: &str, default: f64| -> Option<i32> {
            let x = match b.get(k) {
                Some(x) => script_number(w, x, root, scope)?,
                None => default,
            };
            let value = (x * 1000.0).round();
            if !x.is_finite() || !(i32::MIN as f64..=i32::MAX as f64).contains(&value) {
                return None;
            }
            Some(aoww_types::cast::f64_to_i32(value))
        };
        let integer = |w: &World, b: &crate::pdx::Script, k: &str, default: f64, minimum: f64| -> Option<u32> {
            let x = match b.get(k) {
                Some(v) => script_number(w, v, root, scope)?,
                None => default,
            };
            (x.is_finite() && x.fract() == 0.0 && (minimum..=u32::MAX as f64).contains(&x)).then_some(aoww_types::cast::f64_to_u32(x))
        };
        let yes = |b: &crate::pdx::Script, k: &str| b.get_str(k) == Some("yes");
        match lk {
            "add_ace" => {
                let Scope::Country(c) = scope else { return None };
                add_ace(
                    world,
                    CountryId(c),
                    b.get_str("name").unwrap_or(""),
                    b.get_str("surname").unwrap_or(""),
                    b.get_str("callsign").unwrap_or(""),
                    b.get_str("type")?,
                )
                .then_some(())
            }
            "start_border_war" => {
                let side = |w: &World, s: &crate::pdx::Script| -> Option<crate::sim::BorderWarSide> {
                    let dig_in = milli(w, s, "dig_in_factor", 1.0)?;
                    let terrain = milli(w, s, "terrain_factor", 1.0)?;
                    if dig_in < 0 || terrain < 0 {
                        return None;
                    }
                    let st_idx = state(w, s, "state")?;
                    Some(crate::sim::BorderWarSide {
                        state: st_idx,
                        leader: crate::sim::border_war::select_border_war_leader(
                            w,
                            w.state_owner.get(st_idx as usize).map_or(CountryId(NONE), |o| *o),
                            s.get("leader_score").and_then(|v| v.as_block()),
                            root,
                        ),
                        num_provinces: integer(w, s, "num_provinces", 1.0, 1.0)?,
                        on_win: s.get_str("on_win").unwrap_or("").to_owned(),
                        on_lose: s.get_str("on_lose").unwrap_or("").to_owned(),
                        on_cancel: s.get_str("on_cancel").unwrap_or("").to_owned(),
                        modifier: milli(w, s, "modifier", 0.0)?,
                        dig_in,
                        terrain,
                        ..Default::default()
                    })
                };
                let war = crate::sim::BorderWar {
                    attacker: side(world, b.get("attacker")?.as_block()?)?,
                    defender: side(world, b.get("defender")?.as_block()?)?,
                    min_days: integer(world, b, "minimum_duration_in_days", 0.0, 0.0)?,
                    combat_width: integer(world, b, "combat_width", 0.0, 0.0)?,
                    change_state: b.get_str("change_state_after_war") != Some("no"),
                    ..Default::default()
                };
                crate::sim::border_war::start_border_war(world, war).then_some(())
            }
            "set_border_war_data" => {
                let (a, d) = (state(world, b, "attacker")?, state(world, b, "defender")?);
                let am = match b.get("attacker_modifier") {
                    Some(_) => Some(milli(world, b, "attacker_modifier", 0.0)?),
                    None => None,
                };
                let dm = match b.get("defender_modifier") {
                    Some(_) => Some(milli(world, b, "defender_modifier", 0.0)?),
                    None => None,
                };
                let width = match b.get("combat_width") {
                    Some(_) => Some(integer(world, b, "combat_width", 0.0, 0.0)?),
                    None => None,
                };
                crate::sim::border_war::set_border_war_data(world, a, d, am, dm, width).then_some(())
            }
            "cancel_border_war" | "finalize_border_war" => {
                let (a, d) = (state(world, b, "attacker")?, state(world, b, "defender")?);
                let end = if lk == "cancel_border_war" || yes(b, "cancel") {
                    crate::sim::BorderWarEnd::Cancel { events: !yes(b, "dont_fire_events") }
                } else if yes(b, "attacker_win") {
                    crate::sim::BorderWarEnd::AttackerWins
                } else if yes(b, "defender_win") {
                    crate::sim::BorderWarEnd::DefenderWins
                } else {
                    return None;
                };
                crate::sim::border_war::end_border_war(world, a, d, end).then_some(())
            }
            _ => None,
        }
    })();
    if done.is_none() {
        audit_unsupported("effect", key);
    }
}
