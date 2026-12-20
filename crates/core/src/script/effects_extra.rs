//! More effects: state claims, compliance and resistance, white peace, military access, leaving a
//! faction, removing a leader role, the capital, un-completing a focus and changing who controls a
//! state. See docs/scripting.md.
use super::{EffectCtx, Op, Scope, ScriptValue, World, audit_detail_print, audit_unsupported, stable_roll, wargoal_effect_args, yes};
use crate::country_ai::diplomacy_war::leave_faction;
use crate::script::effect_dispatch::effects_with_previous;
use crate::script::flag_name;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::faction_influence::add_faction_influence_ratio;
use crate::sim::faction_influence::add_faction_influence_score;
use crate::sim::faction_membership::change_faction_membership;
use crate::sim::faction_membership::set_faction_rule;
use crate::sim::faction_theaters::add_faction_initiative;
use crate::sim::value_flags::modify_flag_value;
use crate::sim::wargoals::remove_wargoal_kind;
use crate::sim::world_autonomy::is_faction_leader;
use crate::sim::world_autonomy::is_in_faction;
use crate::sim::world_autonomy::is_puppet_of;
use crate::sim::world_autonomy::set_subject_autonomy;

pub(super) fn effect_extra(w: &mut World, ctx: &EffectCtx) {
    match ctx.lk {
        "add_faction_influence_score"
        | "add_faction_influence_ratio"
        | "add_faction_initiative"
        | "set_faction_rule"
        | "start_peace_conference"
        | "white_peace"
        | "give_military_access"
        | "remove_from_faction"
        | "leave_faction"
        | "end_puppet"
        | "set_truce"
        | "remove_wargoal"
        | "dismantle_faction" => effect_extra_factions_and_peace(w, ctx),
        "add_claim_by"
        | "remove_claim_by"
        | "add_compliance"
        | "set_compliance"
        | "add_resistance"
        | "set_resistance"
        | "set_capital"
        | "set_state_controller"
        | "set_state_controller_to"
        | "set_state_owner_to"
        | "damage_building"
        | "remove_building"
        | "add_victory_points"
        | "add_resistance_target"
        | "remove_resistance_target"
        | "force_enable_resistance"
        | "force_disable_resistance"
        | "start_resistance" => effect_extra_states_and_buildings(w, ctx),
        "remove_country_leader_role"
        | "set_nationality"
        | "add_skill_level"
        | "add_attack"
        | "add_defense"
        | "add_logistics"
        | "retire"
        | "remove_advisor_role"
        | "create_intelligence_agency"
        | "upgrade_intelligence_agency"
        | "create_operative_leader" => effect_extra_characters_and_intel(w, ctx),
        "set_cosmetic_tag"
        | "drop_cosmetic_tag"
        | "uncomplete_national_focus"
        | "set_popularities"
        | "remove_mission"
        | "add_days_mission_timeout"
        | "activate_decision"
        | "remove_decision"
        | "remove_decision_on_cooldown"
        | "set_stability"
        | "set_war_support"
        | "unlock_national_focus"
        | "set_political_party" => effect_extra_politics_and_decisions(w, ctx),
        "save_event_target_as"
        | "save_global_event_target_as"
        | "clear_global_event_target"
        | "clr_event_target"
        | "random"
        | "every_subject_country"
        | "random_subject_country"
        | "every_enemy_country"
        | "random_enemy_country"
        | "every_faction_member"
        | "every_allied_country"
        | "for_each_scope_loop"
        | "modify_country_flag"
        | "modify_state_flag" => effect_extra_scopes_and_vars(w, ctx),
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// The scope saved under `name`, if there is one that still exists.
pub(super) fn event_target_scope(w: &World, name: &str) -> Option<Scope> {
    let &(kind, _, id) = w.script_vars.event_targets.iter().find(|(_, n, _)| n == name)?;
    match kind {
        0 if (id as usize) < w.st.n_countries => Some(Scope::Country(aoww_types::cast::to_u16(id))),
        1 if (id as usize) < w.st.states.len() => Some(Scope::State(id as usize)),
        2 if (id as usize) < w.people.character_data.characters.len() => Some(Scope::Character(id)),
        3 if (id as usize) < w.production.mio.mios.len() => Some(Scope::Mio(id)),
        _ => None,
    }
}

/// The saved event targets.
pub(crate) fn state_event_targets(w: &mut World, b: &mut crate::save::Bin) {
    b.vec(&mut w.script_vars.event_targets);
    if w.script_vars.event_targets.iter().any(|(kind, name, _)| *kind > 3 || name.is_empty())
        || w.script_vars
            .event_targets
            .iter()
            .enumerate()
            .any(|(i, a)| w.script_vars.event_targets.get(i + 1..).unwrap_or(&[]).iter().any(|c| c.1 == a.1))
    {
        b.fail("invalid event targets");
    }
}

fn effect_extra_factions_and_peace(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state: _, num, country, .. } = *ctx;
    let tag = |w: &World, s: &str| tag_index(w, s, root, scope);
    match lk {
        "add_faction_influence_score" | "add_faction_influence_ratio" => match (num, lk) {
            (Some(x), "add_faction_influence_score") => add_faction_influence_score(world, CountryId(country), x),
            (Some(x), _) => add_faction_influence_ratio(world, CountryId(country), x),
            _ => audit_unsupported("effect", key),
        },
        "add_faction_initiative" => {
            if !num.is_some_and(|amount| add_faction_initiative(world, CountryId(country), amount).is_ok()) {
                audit_unsupported("effect", key);
            }
        }
        "set_faction_rule" => {
            if !v.as_str().is_some_and(|id| set_faction_rule(world, CountryId(country), id)) {
                audit_unsupported("effect", key);
            }
        }
        // The scoped country and `target` stop fighting each other, with a truce.
        "start_peace_conference" => {
            let Scope::Country(c) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            if b.items.iter().any(|i| {
                !matches!(i.key.as_deref(), Some("tag" | "score_factor" | "winner_scope" | "loser_scope" | "message"))
                    || i.op != Op::Eq
                    || i.value.as_str().is_none()
            }) || ["tag", "score_factor"].iter().any(|field| b.items.iter().filter(|i| i.key.as_deref() == Some(*field)).count() != 1)
                || ["winner_scope", "loser_scope", "message"]
                    .iter()
                    .any(|field| b.items.iter().filter(|i| i.key.as_deref() == Some(*field)).count() > 1)
            {
                audit_unsupported("effect", key);
                return;
            }
            let Some(target) = b.get_str("tag").and_then(|s| tag(world, s)) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(factor) = b.get("score_factor").and_then(|v| script_number(world, v, root, scope)) else {
                audit_unsupported("effect", key);
                return;
            };
            // Native callers specify the factor; no undocumented default.
            // message is a localization key, with popup audience still unknown.
            if let Err(reason) = crate::sim::peace::limited::start_script_peace_conference(
                world,
                c,
                target,
                factor,
                b.get_str("winner_scope").unwrap_or("LIMITED_FACTION"),
                b.get_str("loser_scope").unwrap_or("LIMITED_FACTION"),
            ) {
                audit_unsupported("effect", key);
                audit_detail_print(key, &reason);
            }
        }
        "white_peace" => {
            if !matches!(scope, Scope::Country(_)) {
                audit_unsupported("effect", key);
                return;
            }
            let token = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => Some(s.as_str()),
                ScriptValue::Block(b) => {
                    if b.items
                        .iter()
                        .any(|i| !matches!(i.key.as_deref(), Some("tag" | "message")) || i.op != Op::Eq || i.value.as_str().is_none())
                        || b.items.iter().filter(|i| i.key.as_deref() == Some("tag")).count() != 1
                        || b.items.iter().filter(|i| i.key.as_deref() == Some("message")).count() > 1
                    {
                        audit_unsupported("effect", key);
                        return;
                    }
                    // Native message is a localization key, not a country event.
                    // Its notification presentation is not yet rendered.
                    b.get_str("tag")
                }
            };
            let Some(target) = token.and_then(|s| tag(world, s)).filter(|&t| t != country) else {
                audit_unsupported("effect", key);
                return;
            };
            if crate::sim::peace::lifecycle::make_white_peace(world, country, target).is_err() {
                audit_unsupported("effect", key);
            }
        }
        // The scoped country lets `target` move through its land.
        "give_military_access" => {
            let Some(target) = v.as_str().and_then(|s| tag(world, s)).filter(|&t| t != country) else {
                audit_unsupported("effect", key);
                return;
            };
            if !world.diplomacy.military_access.contains(&(country, target)) {
                world.diplomacy.military_access.push((country, target));
            }
        }
        // `target` leaves the faction (the leader cannot be removed this way).
        "remove_from_faction" => {
            let Some(target) = v.as_str().and_then(|s| tag(world, s)) else {
                audit_unsupported("effect", key);
                return;
            };
            if crate::sim::world_autonomy::same_faction(world, country, target)
                && world.diplomacy.factions.leader.get(target as usize).copied().flatten() != Some(target)
            {
                change_faction_membership(world, target, None);
                if let Some(slot) = world.diplomacy.factions.joined_day.get_mut(target as usize) {
                    *slot = None;
                }
            } else if target != country && !crate::sim::world_autonomy::same_faction(world, country, target) {
                // Not in that faction: nothing to do.
            } else {
                audit_unsupported("effect", key);
            }
        }
        // Native scripts can dissolve a faction even during war.
        "leave_faction" => {
            if !yes(v) {
                return;
            }
            leave_faction(world, CountryId(country));
        }
        // `end_puppet = TAG`: that subject of the scoped country becomes free.
        "end_puppet" => {
            let Some(t) = v.as_str().and_then(|s| tag(world, s)) else {
                audit_unsupported("effect", key);
                return;
            };
            if world.diplomacy.subjects.overlord.get(t as usize).copied().flatten() == Some(country) {
                set_subject_autonomy(world, CountryId(t), CountryId(country), "autonomy_free", 1.0);
            }
        }
        // `set_truce = { target = TAG days = N }`.
        "set_truce" => {
            if !matches!(scope, Scope::Country(_)) {
                audit_unsupported("effect", key);
                return;
            }
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            if b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("target" | "days")) || i.op != Op::Eq || i.value.as_str().is_none())
                || ["target", "days"].iter().any(|key| b.items.iter().filter(|i| i.key.as_deref() == Some(*key)).count() != 1)
            {
                audit_unsupported("effect", key);
                return;
            }
            let (Some(t), Some(days)) = (b.get_str("target").and_then(|s| tag(world, s)), b.get("days").and_then(|d| d.as_f64())) else {
                audit_unsupported("effect", key);
                return;
            };
            if t == country {
                return;
            }
            if crate::sim::peace::lifecycle::set_script_truce(world, country, t, days).is_err() {
                audit_unsupported("effect", key);
            }
        }
        // A named type only cancels that right. Native `type = all` and
        // a legacy omitted type cancel every right against the target.
        "remove_wargoal" => {
            let Scope::Country(c) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let Some((target, kind)) = wargoal_effect_args(v) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(t) = tag(world, target) else {
                audit_unsupported("effect", key);
                return;
            };
            remove_wargoal_kind(world, CountryId(c), t, kind.filter(|kind| *kind != "all"));
        }
        // The faction the scoped country leads ends: every member leaves.
        "dismantle_faction" => {
            if !yes(v) || !is_faction_leader(world, country) {
                return;
            }
            let members = world
                .diplomacy
                .factions
                .leader
                .iter()
                .enumerate()
                .filter_map(|(c, leader)| (*leader == Some(country)).then_some(aoww_types::cast::to_u16(c)))
                .collect::<Vec<_>>();
            for member in members {
                change_faction_membership(world, member, None);
                if let Some(slot) = world.diplomacy.factions.joined_day.get_mut(member as usize) {
                    *slot = None;
                }
            }
        }
        _ => unreachable!("routed by `World::effect_extra`"),
    }
}

mod world_mutations;
use world_mutations::*;

fn effect_extra_scopes_and_vars(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state, num: _, country, .. } = *ctx;
    match lk {
        // The scope the effect runs in is kept under a name for later `event_target:name` scopes.
        "save_event_target_as" | "save_global_event_target_as" => {
            let Some(name) = v.as_str().filter(|n| !n.is_empty()) else {
                audit_unsupported("effect", key);
                return;
            };
            let (kind, id) = match scope {
                Scope::Country(c) => (0, c as u32),
                Scope::State(i) => (1, aoww_types::cast::to_u32(i)),
                Scope::Character(ch) => (2, ch),
                Scope::Mio(m) => (3, m),
                Scope::Unit(_) => {
                    audit_unsupported("effect", key);
                    return;
                }
            };
            world.script_vars.event_targets.retain(|(_, n, _)| n != name);
            world.script_vars.event_targets.push((kind, name.to_owned(), id));
            world.script_vars.event_targets.sort();
        }
        "clear_global_event_target" | "clr_event_target" => {
            if let Some(name) = v.as_str() {
                world.script_vars.event_targets.retain(|(_, n, _)| n != name);
            }
        }
        // `random = { chance = N ... }`: the effects run with that chance (percent).
        "random" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let chance = b.get("chance").and_then(|c| c.as_f64()).unwrap_or(100.0);
            // A stable roll from the day, the country and what the block holds, so two blocks of
            // one script roll apart and a replay or a loaded save rolls the same.
            let block = b.items.iter().fold(0, |h, i| aoww_types::rng::mix64(h ^ aoww_types::rng::str_key(i.key.as_deref().unwrap_or(""))));
            let keys = [u64::from(world.day), u64::from(country), block, chance.to_bits()];
            let roll = aoww_types::rng::below(aoww_types::rng::Stream::ScriptEffect, &keys, 10_000);
            if (roll as f64) < chance * 100.0 {
                effects_with_previous(world, b, root, scope, previous_state);
            }
        }
        // Country loops: the scoped country's subjects, enemies, faction members or allies, in tag order.
        "every_subject_country"
        | "random_subject_country"
        | "every_enemy_country"
        | "random_enemy_country"
        | "every_faction_member"
        | "every_allied_country" => {
            let Some(b) = v.as_block() else { return };
            let member = |w: &World, c: u16| match lk {
                "every_subject_country" | "random_subject_country" => {
                    w.diplomacy.subjects.overlord.get(c as usize).copied().flatten() == Some(country)
                }
                "every_enemy_country" | "random_enemy_country" => w.wars.at_war(country, c),
                "every_faction_member" => is_in_faction(w, country) && crate::sim::world_autonomy::same_faction(w, country, c),
                _ => {
                    c != country
                        && (crate::sim::world_autonomy::same_faction(w, country, c)
                            || is_puppet_of(w, country, c)
                            || is_puppet_of(w, c, country))
                }
            };
            let ok = |w: &World, c: u16| {
                b.get("limit")
                    .and_then(|l| l.as_block())
                    .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::Country(c)).unwrap_or(false))
            };
            let picked: Vec<u16> = (0..aoww_types::cast::to_u16(world.st.n_countries))
                .filter(|&c| world.alive.get(c as usize).copied().unwrap_or(false) && member(world, c) && ok(world, c))
                .collect();
            if lk.starts_with("random") {
                if !picked.is_empty() {
                    let idx = aoww_types::cast::to_usize(stable_roll(world.day, CountryId(country), 0x05ab_ec70)) % picked.len();
                    if let Some(&c) = picked.get(idx) {
                        effects_with_previous(world, b, root, Scope::Country(c), ctx.nested_previous_state);
                    }
                }
            } else {
                for c in picked {
                    effects_with_previous(world, b, root, Scope::Country(c), ctx.nested_previous_state);
                }
            }
        }
        // `for_each_scope_loop = { array = [TAG.]name ... }`: the block runs in the scope of each element
        // (a state id or a country tag), in array order; a non-zero temporary `break` stops it.
        "for_each_scope_loop" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(spec) = b.get_str("array") else {
                audit_unsupported("effect", key);
                return;
            };
            let list = crate::script::mio_and_arrays::scoped_temp_array(world, spec, root, scope).or_else(|| {
                let (owner, name) = crate::script::script_array_owner(world, spec, root, scope)?;
                owner.get(world, name).cloned()
            });
            let Some(list) = list else { return };
            let stop = b.get_str("break").unwrap_or("break");
            let stop = stop.strip_prefix("var:").unwrap_or(stop);
            if stop.is_empty() || stop.contains('.') || b.get("break").is_some_and(|v| v.as_str().is_none()) {
                audit_unsupported("effect", key);
                return;
            }
            let body = super::Script {
                items: b.items.iter().filter(|item| !matches!(item.key.as_deref(), Some("array" | "break"))).cloned().collect(),
            };
            super::variables::store_temp(stop, Some(0.0));
            for element in list {
                if !super::variables::take_loop_iteration() {
                    super::audit_count("loop_iteration_limit", key);
                    break;
                }
                let target = match element.parse::<u32>() {
                    Ok(id) => crate::script::state_by_id(world, id).map(Scope::State),
                    Err(_) => tag_index(world, &element, root, scope).map(Scope::Country),
                };
                let Some(target) = target else { continue };
                effects_with_previous(world, &body, root, target, ctx.nested_previous_state);
                if super::variables::temp(stop).is_some_and(|v| v != 0.0) {
                    break;
                }
            }
        }
        // `modify_country_flag = { flag = X value = N }`: adds N to the value of a flag that exists.
        "modify_country_flag" | "modify_state_flag" => {
            use crate::sim::value_flags::{COUNTRY, STATE};
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let (Some(raw), Some(amount)) = (b.get_str("flag"), b.get("value").and_then(|x| x.as_f64())) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(name) = flag_name(world, raw, root, scope).map(|n| n.into_owned()) else {
                audit_unsupported("effect", key);
                return;
            };
            match (lk, scope) {
                ("modify_country_flag", _) => modify_flag_value(world, COUNTRY, country as u32, &name, amount),
                (_, Scope::State(i)) => modify_flag_value(world, STATE, aoww_types::cast::to_u32(i), &name, amount),
                _ => audit_unsupported("effect", key),
            }
        }
        _ => unreachable!("routed by `World::effect_extra`"),
    }
}
