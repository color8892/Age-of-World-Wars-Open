use super::SkipKeys;
use crate::script::border_countries;
use crate::script::collaboration::trigger_collaboration;
use crate::script::conditions::all_items;
use crate::script::conditions::condition;
use crate::script::raids::script_unit;
use crate::script::tag_index;
use crate::script::variables::world::condition_temp_variable;
use crate::script::{ConditionResult, NONE, Op, Scope, ScriptValue, World, cmp, date_day, yes};
use crate::sim::CountryId;
use crate::sim::civil_war::in_civil_war;
use crate::sim::civil_war::original_tag_of;
use crate::sim::world_autonomy::is_in_faction;
use crate::sim::world_autonomy::is_puppet_of;

/// `condition`'s arms for doctrine, cipher and logic conditions (`OR`, `AND`, `NOT` ...); the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_doctrine_cipher_and_logic(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    let num = || v.as_f64();
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(w, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    match (lk, scope) {
        ("has_collaboration", _) => ConditionResult::Handled(if op == Op::Eq { trigger_collaboration(w, v, root, scope) } else { None }),
        ("has_operation_token", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = block()?;
            if b.items.len() != 2 || b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("tag" | "token"))) {
                return None;
            }
            let target = tag(b.get("tag")?)?;
            let id = b.get_str("token")?;
            if !w.st.intel_data.token_defs.contains_key(id) {
                return None;
            }
            Some(crate::sim::intel_networks::has_operation_token(w, CountryId(c), target, id))
        }),
        ("network_strength" | "network_national_coverage", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = block()?;
            if b.items.len() != 2 || b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("target" | "value"))) {
                return None;
            }
            let target = tag(b.get("target")?)?;
            let value = b.items.iter().find(|i| i.key.as_deref() == Some("value"))?;
            let threshold = value.value.as_f64().filter(|v| v.is_finite())?;
            let actual = if lk == "network_strength" {
                crate::sim::intel_networks::network_operation_strength_exact(w, CountryId(c), target)
            } else {
                crate::sim::intel_networks::intel_network_coverage(w, CountryId(c), target)
            };
            Some(cmp(actual, value.op, threshold))
        }),
        ("has_captured_operative", Scope::Country(c)) => ConditionResult::handled(|| {
            let owner = tag(v)?;
            Some(
                w.people
                    .agency
                    .get(owner as usize)
                    .and_then(Option::as_ref)
                    .is_some_and(|a| a.operatives.iter().any(|o| o.captured == Some(c))),
            )
        }),
        ("is_fully_decrypted", Scope::Country(c)) => ConditionResult::handled(|| {
            let target = tag(v)?;
            Some(crate::sim::cryptology::cipher_fully_decrypted(w, CountryId(c), target))
        }),
        ("decryption_progress", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = block()?;
            let target = tag(b.get("target")?)?;
            let item = b.items.iter().find(|i| i.key.as_deref() == Some("value"))?;
            let limit = crate::sim::cryptology::cipher_strength(w, target) as f64 * 2.0;
            let progress = w.people.agency.get(c as usize).and_then(Option::as_ref).map_or(0.0, |a| {
                a.ciphers.iter().find(|p| p.target == target).map_or_else(
                    || a.decryption.iter().find(|(t, _)| *t == target).map_or(0.0, |(_, v)| *v as f64 / 1000.0),
                    |p| (p.points as f64 / limit).min(1.0),
                )
            });
            Some(cmp(progress, item.op, item.value.as_f64()?))
        }),
        ("has_done_agency_upgrade", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|id| {
            w.people.agency.get(c as usize).and_then(Option::as_ref).is_some_and(|a| {
                a.upgrades.iter().any(|&(i, level)| level > 0 && w.st.intel_data.upgrades.get(i as usize).is_some_and(|u| u.id == id))
            })
        })),
        ("has_tactic", Scope::Country(c)) => {
            ConditionResult::Handled(v.as_str().map(|id| crate::sim::land_tactics::unlocked_tactics(w, c).contains(id)))
        }
        ("has_doctrine", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|id| {
            w.research.doctrines.grand_doctrines.get(c as usize).is_some_and(|g| g.iter().any(|d| d == id))
                || w.research.doctrines.doctrine_progress.get(c as usize).is_some_and(|p| p.iter().any(|p| p.sub == id))
        })),
        ("has_completed_track", Scope::Country(c)) => ConditionResult::Handled({
            v.as_str().map(|track| {
                w.research.doctrines.doctrine_progress.get(c as usize).is_some_and(|ps| ps.iter().any(|p| p.track == track && p.milestone))
            })
        }),
        ("has_completed_subdoctrine", Scope::Country(c)) => ConditionResult::Handled(
            v.as_str()
                .map(|id| w.research.doctrines.completed_subdoctrines.get(c as usize).is_some_and(|subs| subs.iter().any(|sub| sub == id))),
        ),
        ("has_subdoctrine_in_track", Scope::Country(c)) => ConditionResult::Handled(
            v.as_str()
                .map(|track| w.research.doctrines.doctrine_progress.get(c as usize).is_some_and(|ps| ps.iter().any(|p| p.track == track))),
        ),
        ("has_mastery_level", Scope::Country(c)) => ConditionResult::handled(|| {
            block().and_then(|b| Some((b.get_str("sub_doctrine")?, b.get("amount")?.as_f64()?))).map(|(sub, amount)| {
                w.research
                    .doctrines
                    .doctrine_progress
                    .get(c as usize)
                    .is_some_and(|ps| ps.iter().any(|p| p.sub == sub && p.unlocked as f64 >= amount))
            })
        }),
        ("has_mastery", Scope::Country(c)) => ConditionResult::handled(|| {
            block().and_then(|b| Some((b.get_str("track")?, b.get("amount")?.as_f64()?))).map(|(track, amount)| {
                w.research.doctrines.doctrine_progress.get(c as usize).is_some_and(|ps| {
                    ps.iter().any(|p| {
                        let earned: u64 =
                            w.st.doctrine_data
                                .nodes
                                .get(&p.sub)
                                .map_or(0, |n| n.rewards.iter().take(p.unlocked as usize).map(|r| r.mastery as u64).sum());
                        p.track == track && (earned + p.mastery as u64) as f64 / 1000.0 >= amount
                    })
                })
            })
        }),
        ("not", _) => {
            ConditionResult::Handled(block().map_or(Some(true), |b| crate::script::conditions::any(w, b, root, scope).map(|x| !x)))
        }
        ("or", _) => ConditionResult::Handled(block().map_or(Some(true), |b| crate::script::conditions::any(w, b, root, scope))),
        ("and" | "hidden_trigger" | "custom_trigger_tooltip" | "custom_override_tooltip", _) => {
            ConditionResult::Handled(block().map_or(Some(true), |b| {
                // A tooltip wrapper: its conditions, minus the tooltip key.
                all_items(w, &b.items, SkipKeys::Tooltip, root, scope)
            }))
        }
        ("any_country_with_original_tag", _) => ConditionResult::handled(|| {
            let b = block()?;
            let orig = b.get_str("original_tag_to_check").or_else(|| b.get_str("tag"));
            let mut unknown = false;
            for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
                // A dynamic country counts as the country it stands for.
                if w.alive.get(c as usize).copied().unwrap_or(false)
                    && orig.is_none_or(|t| w.st.tags.get(original_tag_of(w, c) as usize).is_some_and(|tag| tag == t))
                {
                    match all_items(w, &b.items, SkipKeys::OriginalTagToCheck, root, Scope::Country(c)) {
                        Some(true) => return Some(true),
                        None => unknown = true,
                        Some(false) => {}
                    }
                }
            }
            if unknown { None } else { Some(false) }
        }),
        _ => ConditionResult::Unhandled,
    }
}

/// `condition`'s arms for `any_*`, `all_*` and `every_*` iteration scopes; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_iteration_scopes(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    let num = || v.as_f64();
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(w, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    match (lk, scope) {
        (
            "any_other_country"
            | "all_other_country"
            | "any_country"
            | "all_country"
            | "any_enemy_country"
            | "all_enemy_country"
            | "any_allied_country"
            | "all_allied_country"
            | "any_neighbor_country"
            | "all_neighbor_country"
            | "any_home_area_neighbor_country",
            _,
        ) => ConditionResult::handled(|| {
            let b = block()?;
            let me = match scope {
                Scope::Country(c) => Some(c),
                Scope::State(_) => None,
                Scope::Character(ch) => return condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => return condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => {
                    return script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw())));
                }
            };
            let any = lk.starts_with("any");
            let is_neighbor =
                matches!(lk, "any_neighbor_country" | "all_neighbor_country").then(|| me.map(|my_c| border_countries(w, my_c))).flatten();
            let mut unknown = false;
            for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
                if !w.alive.get(c as usize).copied().unwrap_or(false) {
                    continue;
                }
                let selected = match lk {
                    "any_enemy_country" | "all_enemy_country" => me.is_some_and(|my_c| w.wars.at_war(my_c, c)),
                    "any_allied_country" | "all_allied_country" => me.is_some_and(|my_c| {
                        c != my_c
                            && (crate::sim::world_autonomy::same_faction(w, my_c, c)
                                || is_puppet_of(w, my_c, c)
                                || is_puppet_of(w, c, my_c))
                    }),
                    "any_neighbor_country" | "all_neighbor_country" => {
                        me.is_some_and(|my_c| c != my_c)
                            && is_neighbor.as_ref().is_some_and(|n| n.get(c as usize).copied().unwrap_or(false))
                    }
                    _ => Some(c) != me || (lk.ends_with("_country") && !lk.contains("other")),
                };
                if !selected {
                    continue;
                }
                match crate::script::conditions::all(w, b, root, Scope::Country(c)) {
                    Some(true) if any => return Some(true),
                    Some(false) if !any => return Some(false),
                    None => unknown = true,
                    _ => {}
                }
            }
            if unknown { None } else { Some(!any) }
        }),
        (
            "any_owned_state"
            | "all_owned_state"
            | "any_controlled_state"
            | "all_controlled_state"
            | "any_core_state"
            | "all_core_state"
            | "any_state"
            | "all_state",
            Scope::Country(c),
        ) => ConditionResult::handled(|| {
            let b = block()?;
            let any = lk.starts_with("any");
            let mut unknown = false;
            for (i, st) in w.st.states.iter().enumerate() {
                let selected = match lk {
                    "any_owned_state" | "all_owned_state" => w.state_owner.get(i).is_some_and(|&owner| owner == c),
                    "any_controlled_state" | "all_controlled_state" => w.controller.get(st.capital as usize).is_some_and(|&ctrl| ctrl == c),
                    "any_core_state" | "all_core_state" => crate::sim::world_map_state::state_has_core(w, CountryId(c), i),
                    _ => true,
                };
                if !selected {
                    continue;
                }
                match crate::script::conditions::all(w, b, root, Scope::State(i)) {
                    Some(true) if any => return Some(true),
                    Some(false) if !any => return Some(false),
                    None => unknown = true,
                    _ => {}
                }
            }
            if unknown { None } else { Some(!any) }
        }),
        ("any_neighbor_state" | "all_neighbor_state", scope) => ConditionResult::handled(|| {
            let b = block()?;
            let any = lk.starts_with("any");
            let mut neighbor_states = std::collections::BTreeSet::new();
            match scope {
                Scope::State(i) => {
                    if let Some(st) = w.st.states.get(i) {
                        for &p in &st.provinces {
                            if !w.st.is_land(p as usize) {
                                continue;
                            }
                            for &q in w.st.map.neighbors(p as usize) {
                                if !w.st.is_land(q as usize) || crate::sim::world_map_state::state_of_province(w, q) == Some(i) {
                                    continue;
                                }
                                if let Some(other_state) = crate::sim::world_map_state::state_of_province(w, q) {
                                    neighbor_states.insert(other_state);
                                }
                            }
                        }
                    }
                }
                Scope::Country(c) => {
                    for (i, &owner) in w.state_owner.iter().enumerate() {
                        if owner != c {
                            continue;
                        }
                        let Some(st) = w.st.states.get(i) else { continue };
                        for &p in &st.provinces {
                            if !w.st.is_land(p as usize) {
                                continue;
                            }
                            for &q in w.st.map.neighbors(p as usize) {
                                if !w.st.is_land(q as usize) || crate::sim::world_map_state::state_of_province(w, q) == Some(i) {
                                    continue;
                                }
                                if let Some(other_state) = crate::sim::world_map_state::state_of_province(w, q)
                                    && w.state_owner.get(other_state).is_some_and(|&other| other != c)
                                {
                                    neighbor_states.insert(other_state);
                                }
                            }
                        }
                    }
                }
                Scope::Character(ch) => return condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => return condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => {
                    return script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw())));
                }
            }
            let mut unknown = false;
            for ns in neighbor_states {
                match crate::script::conditions::all(w, b, root, Scope::State(ns)) {
                    Some(true) if any => return Some(true),
                    Some(false) if !any => return Some(false),
                    None => unknown = true,
                    _ => {}
                }
            }
            if unknown { None } else { Some(!any) }
        }),
        _ => ConditionResult::Unhandled,
    }
}

/// `condition`'s arms for country basics: existence, manpower, DLC, difficulty flags; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_country_basics(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    let num = || v.as_f64();
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(w, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    match (lk, scope) {
        ("exists", Scope::Country(c)) => ConditionResult::Handled(wanted(w.alive.get(c as usize).copied().unwrap_or(false))),
        ("has_army_size", Scope::Country(c)) => ConditionResult::handled(|| {
            let size = block()?.items.iter().find(|x| x.key.as_deref() == Some("size"))?;
            let n = w.divisions.iter().filter(|d| d.owner == c).count() as f64;
            size.value.as_f64().map(|x| cmp(n, size.op, x))
        }),
        ("has_civil_war", Scope::Country(c)) => ConditionResult::Handled(wanted(in_civil_war(w, c))),
        ("is_spymaster", Scope::Country(c)) => {
            ConditionResult::Handled(wanted(crate::sim::intelligence_coordination::faction_spymaster(w, c) == Some(c)))
        }
        // Army manpower: ~10,000 men per division in the field.
        ("has_army_manpower", Scope::Country(c)) => ConditionResult::handled(|| {
            let size = block()?.items.iter().find(|x| x.key.as_deref() == Some("size"))?;
            let n = w.divisions.iter().filter(|d| d.owner == c).count() as f64 * 10_000.0;
            size.value.as_f64().map(|x| cmp(n, size.op, x))
        }),
        // OWNER changes only the current scope. ROOT and the existing FROM
        // binding remain the caller's, including in a nested ability allowed block.
        ("owner", Scope::Character(ch)) => ConditionResult::handled(|| {
            let country = crate::script::character_country(w, ch);
            if country == NONE { Some(false) } else { crate::script::conditions::all(w, block()?, root, Scope::Country(country)) }
        }),
        ("controller" | "owner", Scope::State(i)) => ConditionResult::handled(|| {
            let c = if lk == "owner" {
                w.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE)
            } else {
                w.st.states.get(i).and_then(|st| w.controller.get(st.capital as usize)).copied().unwrap_or(aoww_types::CountryId::NONE)
            };
            if c == NONE { Some(false) } else { crate::script::conditions::all(w, block()?, root, Scope::Country(c.raw())) }
        }),
        // `if = { limit = { .. } rest }`: the rest must hold when the limit does.
        ("if", _) => ConditionResult::handled(|| {
            let Some(b) = block() else { return Some(true) };
            let limit = b.get("limit").and_then(|l| l.as_block()).map_or(Some(true), |l| crate::script::conditions::all(w, l, root, scope));
            match limit {
                Some(false) => Some(true),
                Some(true) => all_items(w, &b.items, SkipKeys::Limit, root, scope),
                None => all_items(w, &b.items, SkipKeys::Limit, root, scope).filter(|&x| x).or(None),
            }
        }),
        ("always", _) => ConditionResult::Handled(known(yes(v))),
        ("date", _) => ConditionResult::Handled(v.as_str().and_then(date_day).map(|d| cmp(w.day as f64, op, d as f64))),
        ("has_start_date", _) => ConditionResult::Handled(v.as_str().and_then(date_day).map(|d| cmp(0.0, op, d as f64))),
        ("has_resources_rights", _) => ConditionResult::handled(|| {
            if let Some(b) = block() {
                let receiver = b.get_str("receiver").and_then(|t| tag_index(w, t, root, scope));
                let state = b.get_str("state").and_then(|s| s.parse::<u32>().ok()).and_then(|id| crate::script::state_by_id(w, id));
                return match scope {
                    Scope::State(i) => Some(w.resources.resource_rights.iter().any(|r| {
                        r.state as usize == i && receiver.is_none_or(|t| r.receiver == t) && state.is_none_or(|s| r.state as usize == s)
                    })),
                    Scope::Country(c) => Some(
                        w.resources
                            .resource_rights
                            .iter()
                            .any(|r| r.receiver == receiver.unwrap_or(c) && state.is_none_or(|s| r.state as usize == s)),
                    ),
                    _ => None,
                };
            }
            match scope {
                Scope::State(i) => {
                    if let Some(t) = tag(v) {
                        Some(w.resources.resource_rights.iter().any(|r| r.state as usize == i && r.receiver == t))
                    } else {
                        let expected = yes(v);
                        Some(w.resources.resource_rights.iter().any(|r| r.state as usize == i) == expected)
                    }
                }
                Scope::Country(c) => {
                    let expected = yes(v);
                    Some(w.resources.resource_rights.iter().any(|r| r.receiver == c) == expected)
                }
                _ => None,
            }
        }),
        ("has_cosmetic_tag", Scope::Country(c)) => {
            ConditionResult::Handled(v.as_str().map(|tag| crate::sim::cosmetic_tags::cosmetic_tag(w, CountryId(c)) == Some(tag)))
        }
        ("has_intelligence_agency", Scope::Country(c)) => {
            ConditionResult::Handled(wanted(w.people.agency.get(c as usize).and_then(Option::as_ref).is_some_and(|a| a.created)))
        }
        ("is_ironman", _) => ConditionResult::Handled(Some(false)),
        (
            "set_temp_variable"
            | "multiply_temp_variable"
            | "divide_temp_variable"
            | "add_to_temp_variable"
            | "subtract_from_temp_variable"
            | "clamp_temp_variable"
            | "round_temp_variable"
            | "clear_temp_variable",
            _,
        ) => ConditionResult::Handled(condition_temp_variable(w, lk, v, root, scope)),
        ("threat", _) => ConditionResult::Handled(num().map(|t| cmp(w.statecraft.world_tension.tension as f64 / 1000.0, op, t))),
        // The local data copy's DLC descriptors select available content.
        ("has_dlc", _) => ConditionResult::Handled(v.as_str().map(|dlc| w.st.installed_dlcs.contains(dlc))),
        // No debug mode; the player's countries are those with manual focus.
        ("is_debug", _) => ConditionResult::Handled(wanted(false)),
        ("is_ai", Scope::Country(c)) => ConditionResult::Handled(wanted(!w.focus.manual.get(c as usize).copied().unwrap_or(false))),
        ("has_decision", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|id| {
            let ds = &w.st.decision_data.decisions;
            w.statecraft
                .decisions
                .decisions_active
                .get(c as usize)
                .is_some_and(|list| list.iter().any(|&(d, _)| ds.get(d as usize).is_some_and(|dec| dec.id == id)))
        })),
        ("has_active_mission", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|id| {
            let ms = &w.st.decision_data.missions;
            let in_missions = w
                .statecraft
                .missions
                .active_missions
                .get(c as usize)
                .is_some_and(|list| list.iter().any(|am| ms.get(am.mission_idx as usize).is_some_and(|m| m.id == id)));
            let ds = &w.st.decision_data.decisions;
            let in_decisions = w
                .statecraft
                .decisions
                .decisions_active
                .get(c as usize)
                .is_some_and(|list| list.iter().any(|&(d, _)| ds.get(d as usize).is_some_and(|dec| dec.id == id)));
            in_missions || in_decisions
        })),
        ("has_faction_template", Scope::Country(c)) => ConditionResult::Handled(Some(is_in_faction(w, c))),
        ("is_historical_focus_on", _) => ConditionResult::Handled(wanted(true)),
        ("country_exists", _) => ConditionResult::Handled(tag(v).map(|t| w.alive.get(t as usize).copied().unwrap_or(false))),
        _ => ConditionResult::Unhandled,
    }
}
