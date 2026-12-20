use crate::script::tag_index;
use crate::script::{EffectCtx, NONE, Scope, World, audit_unsupported};
use crate::sim::CountryId;
use crate::sim::captured_army_leaders::reconcile_captured_army_leaders;
use crate::sim::value_flags::add_resistance_rule;
use crate::sim::value_flags::add_victory_points;
use crate::sim::value_flags::start_resistance;

#[path = "world_mutations/characters.rs"]
mod characters;
#[path = "world_mutations/politics.rs"]
mod politics;

pub(in crate::script) use characters::effect_extra_characters_and_intel;
pub(in crate::script) use politics::effect_extra_politics_and_decisions;

pub(in crate::script) fn effect_extra_states_and_buildings(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state: _, num, country, .. } = *ctx;
    let tag = |w: &World, s: &str| tag_index(w, s, root, scope);
    match lk {
        // In a state scope: another country claims the state, or stops.
        "add_claim_by" | "remove_claim_by" => {
            let (Scope::State(i), Some(by)) = (scope, v.as_str().and_then(|s| tag(world, s))) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(claims) = world.state_grid.state_claims.get_mut(i) else { return };
            if lk == "add_claim_by" {
                if let Err(at) = claims.binary_search(&by) {
                    claims.insert(at, by);
                }
            } else {
                claims.retain(|&c| c != by);
            }
        }
        // Percentage points of the state's compliance or resistance (stored in hundredths of a percent).
        "add_compliance" | "set_compliance" | "add_resistance" | "set_resistance" => {
            let (Scope::State(i), Some(points)) = (scope, num.filter(|n| n.is_finite())) else {
                audit_unsupported("effect", key);
                return;
            };
            let slot = if lk.ends_with("compliance") {
                world.occupation.state_compliance.get_mut(i)
            } else {
                world.occupation.state_resistance.get_mut(i)
            };
            let Some(slot) = slot else { return };
            let hundredths = aoww_types::cast::f64_to_i64((points * 100.0).round());
            let value = if lk.starts_with("add") { *slot as i64 + hundredths } else { hundredths };
            *slot = aoww_types::cast::to_u16(value.clamp(0, 10_000));
        }
        // `set_capital = { state = N }` or `set_capital = N`.
        "set_capital" => {
            let id = v.as_block().and_then(|b| b.get("state")).and_then(|x| x.as_f64()).or(num).filter(|n| *n >= 0.0 && n.fract() == 0.0);
            let Some(state) = id.and_then(|n| crate::script::state_by_id(world, aoww_types::cast::f64_to_u32(n))) else {
                audit_unsupported("effect", key);
                return;
            };
            if let Some(cap) = world.st.states.get(state).map(|s| s.capital)
                && let Some(slot) = world.capital.get_mut(country as usize)
            {
                *slot = aoww_types::ProvinceId(cap);
            }
        }
        // In a state scope: who controls the state's land (the owner stays).
        "set_state_controller" | "set_state_controller_to" => {
            let (Scope::State(i), Some(to)) = (scope, v.as_str().and_then(|s| tag(world, s))) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(provinces) = world.st.states.get(i).map(|s| s.provinces.clone()) else { return };
            for p in provinces {
                if world.st.is_land(p as usize)
                    && let Some(slot) = world.controller.get_mut(p as usize)
                {
                    *slot = aoww_types::CountryId(to);
                }
            }
            reconcile_captured_army_leaders(world);
        }
        // In a state scope: the state's owner changes; who controls its land does not.
        "set_state_owner_to" => {
            let (Scope::State(i), Some(t)) = (scope, v.as_str().and_then(|s| tag(world, s))) else {
                audit_unsupported("effect", key);
                return;
            };
            if let Some(slot) = world.state_owner.get_mut(i) {
                *slot = aoww_types::CountryId(t);
            }
        }
        // `damage_building = { type = arms_factory damage = 0.75 [state = N] }`: fractions of a level
        // add up as sabotage does (the repair speed modifier is not modelled). `remove_building`
        // takes whole levels away for good.
        "damage_building" | "remove_building" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            // State-control events replace a catalog landmark at an exact
            // site. Remove the old stock through the same ledger as grants.
            if lk == "remove_building"
                && let Some(id) = b.get_str("type")
                && world.st.buildings.defs.contains_key(id)
                && crate::sim::catalog_buildings::typed_catalog_kind(id).is_none()
            {
                if let Err(error) = crate::script::catalog_buildings::effect_catalog_building(world, ctx) {
                    crate::script::note_reward_failure(world, CountryId(country), &format!("{key}:{error}"));
                }
                return;
            }
            let state = match (b.get("state").and_then(|s| s.as_f64()), scope) {
                (Some(id), _) => crate::script::state_by_id(world, aoww_types::cast::f64_to_u32(id)),
                (None, Scope::State(i)) => Some(i),
                _ => None,
            };
            let kind = match b.get_str("type") {
                Some("arms_factory") => 0,
                Some("industrial_complex") => 1,
                Some("infrastructure") if lk == "damage_building" => 2,
                Some("dockyard") => 3,
                Some("air_base") => 4,
                _ => usize::MAX,
            };
            let (Some(i), true) = (state, kind != usize::MAX) else {
                audit_unsupported("effect", key);
                return;
            };
            if lk == "damage_building" {
                let Some(damage) = b.get("damage").and_then(|d| d.as_f64()).filter(|d| *d > 0.0) else {
                    audit_unsupported("effect", key);
                    return;
                };
                crate::sim::occupation::damage_state_building(world, i, kind, aoww_types::cast::f64_to_u32((damage * 100.0).round()));
            } else {
                let levels = aoww_types::cast::f64_to_i32(b.get("level").and_then(|l| l.as_f64()).unwrap_or(1.0).max(0.0));
                let slot = match kind {
                    0 => world.buildings.state_mil.get_mut(i),
                    1 => world.buildings.state_civ.get_mut(i),
                    3 => world.buildings.state_dock.get_mut(i),
                    _ => {
                        if let Some(a) = world.buildings.state_air_base.get_mut(i) {
                            *a = aoww_types::cast::to_u8((*a as i32 - levels).max(0));
                        }
                        return;
                    }
                };
                if let Some(slot) = slot {
                    *slot = (*slot - levels).max(0);
                }
            }
        }
        // `add_victory_points = { province = P value = N }`: the sum with the game's points is held at zero or more.
        "add_victory_points" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let (Some(p), Some(n)) = (b.get("province").and_then(|x| x.as_f64()), b.get("value").and_then(|x| x.as_f64())) else {
                audit_unsupported("effect", key);
                return;
            };
            add_victory_points(world, aoww_types::cast::f64_to_u32(p), aoww_types::cast::f64_to_i32(n));
        }
        // `add_resistance_target = N` or `{ id amount occupied occupier days }` in a state: the target moves by
        // `amount` points where the filters match, for `days` days if given. The tooltip is ignored.
        "add_resistance_target" => {
            let Scope::State(i) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let b = v.as_block();
            let amount = b.and_then(|b| b.get("amount")).or(Some(v)).and_then(|x| x.as_f64());
            let Some(amount) = amount else {
                audit_unsupported("effect", key);
                return;
            };
            let tag_of = |name: &str| b.and_then(|b| b.get_str(name)).and_then(|t| tag(world, t));
            let (occupied, occupier) = (tag_of("occupied"), tag_of("occupier"));
            let named = |name: &str| b.is_some_and(|b| b.get_str(name).is_some());
            if (named("occupied") && occupied.is_none()) || (named("occupier") && occupier.is_none()) {
                audit_unsupported("effect", key);
                return;
            }
            let days = b.and_then(|b| b.get("days")).and_then(|x| x.as_f64());
            world.occupation.resistance_mods.push(crate::sim::value_flags::ResistanceMod {
                id: aoww_types::cast::f64_to_i32(b.and_then(|b| b.get("id")).and_then(|x| x.as_f64()).unwrap_or(0.0)),
                state: aoww_types::cast::to_u32(i),
                amount: aoww_types::cast::f64_to_i32((amount * 100.0).round()),
                occupied: occupied.unwrap_or(NONE),
                occupier: occupier.unwrap_or(NONE),
                expires: days.map_or(u32::MAX, |d| world.day.saturating_add(aoww_types::cast::f64_to_u32(d.max(0.0)))),
            });
        }
        "remove_resistance_target" => {
            let Scope::State(i) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let id = v.as_f64().or_else(|| v.as_block().and_then(|b| b.get("id")).and_then(|x| x.as_f64()));
            let Some(id) = id else {
                audit_unsupported("effect", key);
                return;
            };
            world.occupation.resistance_mods.retain(|m| !(m.state as usize == i && m.id == aoww_types::cast::f64_to_i32(id)));
        }
        // `force_enable_resistance = TAG` (the occupier) or `{ clear occupier occupied }`; the disable twin.
        "force_enable_resistance" | "force_disable_resistance" => {
            let Scope::State(i) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let b = v.as_block();
            let pick = |name: &str| -> Option<u16> {
                match b {
                    Some(b) => match b.get(name) {
                        None => Some(NONE),
                        Some(value) => {
                            let t = value.as_str()?;
                            tag(world, t).or_else(|| match crate::script::effects_extra::event_target_scope(world, t)? {
                                Scope::Country(c) => Some(c),
                                _ => None,
                            })
                        }
                    },
                    None if name == "occupier" => tag(world, v.as_str()?),
                    None => Some(NONE),
                }
            };
            let (Some(occupier), Some(occupied)) = (pick("occupier"), pick("occupied")) else {
                audit_unsupported("effect", key);
                return;
            };
            let clear = b.and_then(|b| b.get_str("clear")) == Some("yes");
            add_resistance_rule(
                world,
                crate::sim::value_flags::ResistanceRule {
                    state: aoww_types::cast::to_u32(i),
                    enable: lk == "force_enable_resistance",
                    occupier,
                    occupied,
                },
                clear,
            );
        }
        // `start_resistance = TAG | yes`.
        "start_resistance" => {
            let Scope::State(i) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(s) = v.as_str() else {
                audit_unsupported("effect", key);
                return;
            };
            let country = match s {
                "yes" => None,
                "no" => return,
                t => match tag(world, t) {
                    Some(c) => Some(c),
                    None => {
                        audit_unsupported("effect", key);
                        return;
                    }
                },
            };
            if start_resistance(world, i, country).is_err() {
                audit_unsupported("effect", key);
            }
        }
        _ => unreachable!("routed by `World::effect_extra`"),
    }
}
