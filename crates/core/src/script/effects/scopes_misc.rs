use crate::script::effect_dispatch::effects_with_previous;
use crate::script::effects_extra::event_target_scope;
use crate::script::event_dispatch::state_event_from;
use crate::script::event_timing::schedule_script_event;
use crate::script::is_tag;
use crate::script::loops::effect_for_loop;
use crate::script::loops::effect_while_loop;
use crate::script::previous_scope;
use crate::script::raids::script_unit;
use crate::script::script_array_edit;
use crate::script::script_array_owner;
use crate::script::tag_index;
use crate::script::targeted_runtime::effect_activate_targeted;
use crate::script::variables::world::script_number;
use crate::script::variables::world::variable_country_ref;
use crate::script::{EffectCtx, NONE, Scope, Script, ScriptValue, World, audit_unsupported, lower, stable_roll, variables};
use crate::sim::CountryId;
use crate::sim::national_politics::load_focus_tree;
use crate::sim::world_decisions::state_event_recipient;
use crate::sim::world_technology::complete_focus_by_id;

/// Effects: scopes, loops and control flow.
pub(in crate::script) fn effect_scopes(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state, nested_previous_state, country, .. } = *ctx;
    if is_ignored_scope_effect(lk) {
        return;
    }
    match lk {
        "hidden_effect" => {
            if let Some(b) = v.as_block() {
                effects_with_previous(w, b, root, scope, previous_state);
            }
        }
        // Native effects_documentation.md:3343: this is a transparent effect
        // wrapper; only its bindable localization is presentation metadata.
        "custom_override_tooltip" => {
            if let Some(b) = v.as_block() {
                let effects = Script {
                    items: b
                        .items
                        .iter()
                        .filter(|item| {
                            !item.key.as_deref().is_some_and(|key| matches!(&*lower(key), "tooltip" | "text" | "localization_key"))
                        })
                        .cloned()
                        .collect(),
                };
                effects_with_previous(w, &effects, root, scope, previous_state);
            }
        }
        "while_loop_effect" => effect_while_loop(w, ctx),
        "for_loop_effect" => effect_for_loop(w, ctx),
        "from.from" | "fromfrom" => {
            if let (Some(i), Some(b)) = (crate::script::current_from_from_state(w), v.as_block()) {
                effects_with_previous(w, b, root, Scope::State(i), nested_previous_state);
            }
        }
        "from" if crate::script::current_from_state(w).is_some() => {
            if let (Some(i), Some(b)) = (crate::script::current_from_state(w), v.as_block()) {
                effects_with_previous(w, b, root, Scope::State(i), nested_previous_state);
            }
        }
        "set_occupation_law_where_available" => {
            let Scope::Country(owner) = scope else { return crate::script::audit_rejected_effect(key) };
            let Some(law) =
                v.as_str().and_then(|name| w.st.occupation_laws.laws.iter().position(|l| l.id == name)).and_then(|n| u16::try_from(n).ok())
            else {
                return crate::script::audit_rejected_effect(key);
            };
            let eligible =
                |target| crate::sim::occupation_rules::occupation_law_check(w, aoww_types::CountryId(owner), target, law).is_ok();
            let default_allowed = eligible(None);
            let targets: Vec<_> = w
                .occupation
                .occupation_policies
                .iter()
                .enumerate()
                .filter_map(|(i, &(actor, target, _))| (actor == owner && eligible(Some(target))).then_some(i))
                .collect();
            if default_allowed && let Some(slot) = w.occupation.default_occupation_law.get_mut(usize::from(owner)) {
                *slot = law;
            }
            for i in targets {
                if let Some(policy) = w.occupation.occupation_policies.get_mut(i) {
                    policy.2 = u32::from(law);
                }
            }
        }
        "owner" | "controller" | "from.owner" | "from.controller" => {
            let i = if lk.starts_with("from.") {
                let Some(i) = crate::script::current_from_state(w) else { return };
                i
            } else if let Scope::State(i) = scope {
                i
            } else {
                return crate::script::audit_rejected_effect(key);
            };
            let c = if matches!(lk, "owner" | "from.owner") {
                w.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE)
            } else {
                aoww_types::CountryId(crate::sim::world_map_state::state_holder(w, i))
            };
            if let (true, Some(b)) = (c != NONE, v.as_block()) {
                effects_with_previous(w, b, root, Scope::Country(c.raw()), nested_previous_state);
            }
        }
        "root" | "from" => {
            let c = if key.eq_ignore_ascii_case("ROOT") { Some(root) } else { tag_index(w, key, root, scope) };
            if let (Some(c), Some(b)) = (c, v.as_block()) {
                effects_with_previous(w, b, root, Scope::Country(c), nested_previous_state);
            }
        }
        "this" => {
            if let Some(b) = v.as_block() {
                effects_with_previous(w, b, root, scope, previous_state);
            }
        }
        "prev" => {
            if let (Some(previous), Some(b)) = (previous_scope(w, scope), v.as_block()) {
                effects_with_previous(w, b, root, previous, nested_previous_state);
            } else {
                audit_unsupported("effect", key);
            }
        }
        "capital_scope" => {
            let cap = w.capital.get(country as usize).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
            let i = crate::sim::world_map_state::state_of_province(w, cap.raw());
            if let (Some(i), Some(b)) = (i, v.as_block()) {
                effects_with_previous(w, b, root, Scope::State(i), nested_previous_state);
            }
        }
        "random_owned_controlled_state"
        | "random_owned_state"
        | "random_controlled_state"
        | "random_core_state"
        | "random_state"
        | "every_owned_state"
        | "every_core_state"
        | "every_controlled_state"
        | "every_state" => effect_state_loops(w, ctx),
        "every_character" | "random_character" | "random_army_leader" | "every_army_leader" => effect_character_loops(w, ctx),
        "random_list" => effect_random_list(w, ctx),
        "random_country"
        | "random_other_country"
        | "every_country"
        | "every_other_country"
        | "every_possible_country"
        | "every_country_with_original_tag" => effect_country_loops(w, ctx),
        "random_neighbor_state" => effect_random_neighbor_state(w, ctx),
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Effects: variables and arrays.
pub(in crate::script) fn effect_variables(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, .. } = *ctx;
    match lk {
        "add_to_array" | "remove_from_array" | "add_to_temp_array" | "remove_from_temp_array" => {
            let Some(b) = v.as_block() else {
                crate::script::audit_rejected_effect(key);
                return;
            };
            let adding = matches!(lk, "add_to_array" | "add_to_temp_array");
            let Some((name, edit)) = script_array_edit(w, b, adding, root, scope) else {
                crate::script::audit_rejected_effect(key);
                return;
            };
            let valid = if matches!(lk, "add_to_temp_array" | "remove_from_temp_array") {
                crate::script::mio_and_arrays::temp_array_key(w, name, root, scope)
                    .is_some_and(|key| variables::edit_temp_array(&key, edit))
            } else {
                let Some((owner, name)) = script_array_owner(w, name, root, scope) else {
                    crate::script::audit_rejected_effect(key);
                    return;
                };
                owner.edit(w, name, edit)
            };
            if !valid {
                crate::script::audit_rejected_effect(key);
            }
        }
        "clear_temp_array" | "clear_array" => {
            let Some(name) = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("array"))) else {
                crate::script::audit_rejected_effect(key);
                return;
            };
            let valid = if lk == "clear_temp_array" {
                crate::script::mio_and_arrays::temp_array_key(w, name, root, scope)
                    .is_some_and(|key| variables::edit_temp_array(&key, variables::ArrayEdit::Clear))
            } else {
                let Some((owner, name)) = script_array_owner(w, name, root, scope) else {
                    crate::script::audit_rejected_effect(key);
                    return;
                };
                owner.edit(w, name, variables::ArrayEdit::Clear)
            };
            if !valid {
                crate::script::audit_rejected_effect(key);
            }
        }
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Effects: events, focuses and missions.
pub(in crate::script) fn effect_events(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, country, .. } = *ctx;
    match lk {
        "country_event" | "news_event" => {
            if !schedule_script_event(w, v, root, scope, CountryId(country)) {
                audit_unsupported("effect", key);
            }
        }
        // `state_event`: FROM is the state the script is running in, and the
        // recipient is that state's controller (`trigger_for = controller`, the
        // only spelling vanilla uses) or its owner.
        "state_event" => {
            let state = w.event_queue.script_from_state;
            let recipient = (state < w.st.states.len()).then(|| state_event_recipient(w, v, state));
            let scheduled = recipient
                .zip(state_event_from(w, state))
                .is_some_and(|(country, from)| schedule_script_event(w, v, from, Scope::State(state), CountryId(country)));
            if !scheduled {
                audit_unsupported("effect", key);
            }
        }
        // `unit_leader_event` is written in a character scope and shown for that
        // leader's country. The leader itself is not carried into FROM: vanilla
        // uses FROM in 6 of 33 bodies and none of them is verified here.
        "unit_leader_event" => {
            let recipient = match scope {
                Scope::Character(ch) => crate::script::character_country(w, ch),
                _ => country,
            };
            if !schedule_script_event(w, v, recipient, scope, CountryId(recipient)) {
                audit_unsupported("effect", key);
            }
        }
        "load_focus_tree" => {
            let parsed = v.as_block().and_then(|b| {
                if b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("tree" | "keep_completed" | "copy_completed_from"))) {
                    return None;
                }
                let keep = match b.get("keep_completed") {
                    None => false,
                    Some(v) => match v.as_str() {
                        Some("no") => false,
                        Some("yes") => true,
                        _ => return None,
                    },
                };
                let copy = match b.get("copy_completed_from") {
                    None => None,
                    Some(v) => Some(tag_index(w, v.as_str()?, root, scope)?),
                };
                Some((b.get_str("tree")?, keep, copy))
            });
            if !parsed.is_some_and(|(tree, keep, copy)| load_focus_tree(w, CountryId(country), tree, keep, copy).is_ok()) {
                audit_unsupported("effect", key);
            }
        }
        "activate_targeted_decision" => effect_activate_targeted(w, ctx),
        "activate_mission" => {
            let mission_id = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => s.as_str(),
                ScriptValue::Block(b) => b.get_str("mission").or_else(|| b.get_str("id")).unwrap_or(""),
            };
            crate::sim::world_decisions::activate_mission(w, CountryId(country), mission_id);
        }
        "complete_national_focus" => {
            if let Some(focus_id) = v.as_str() {
                complete_focus_by_id(w, country, focus_id);
            }
        }
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Effects: names and prefixes that are not fixed keywords, and scripted effects.
pub(in crate::script) fn effect_other(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state, nested_previous_state, .. } = *ctx;
    match lk {
        // `event_target:name = { ... }` runs the block in the scope a script saved under that name.
        _k if key.starts_with("event_target:") => {
            if let (Some(target), Some(b)) = (event_target_scope(w, key.strip_prefix("event_target:").unwrap_or("")), v.as_block()) {
                effects_with_previous(w, b, root, target, nested_previous_state);
            } else {
                audit_unsupported("effect", key);
            }
        }
        _k if key.starts_with("var:") => {
            // `var:name = { ... }` runs the block for the country the variable holds.
            if let (Some(c), Some(b)) = (variable_country_ref(w, key, root, scope), v.as_block()) {
                effects_with_previous(w, b, root, Scope::Country(c), nested_previous_state);
            } else {
                crate::script::audit_rejected_effect(key);
            }
        }
        _k if is_tag(w, key) => {
            if let (Some(c), Some(b)) = (tag_index(w, key, root, scope), v.as_block()) {
                effects_with_previous(w, b, root, Scope::Country(c), nested_previous_state);
            }
        }
        k if !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) => {
            if let (Some(i), Some(b)) = (k.parse().ok().and_then(|id| crate::script::state_by_id(w, id)), v.as_block()) {
                effects_with_previous(w, b, root, Scope::State(i), nested_previous_state);
            }
        }
        _ => {
            // `common/scripted_effects`: a named effect used as
            // `name = yes` (or with a block of arguments). Vanilla leans
            // on these heavily — focuses, events and decisions reference
            // them thousands of times — and an unknown name is still
            // audited, so nothing is silently swallowed.
            let named = w.st.decision_data.scripted_effects.get(lk).cloned();
            match named {
                Some(script) => {
                    let empty = Script::default();
                    let args = v.as_block().unwrap_or(&empty);
                    if let Some(bound) = crate::script::variables::bind_script(&script, args) {
                        effects_with_previous(w, &bound, root, scope, previous_state);
                    } else {
                        audit_unsupported("effect", key);
                    }
                }
                // A character used as a scope (`TUR_mustafa_kemal_ataturk
                // = { ... }`) is a system this engine does not have; it is
                // skipped without noise, like the other unsupported scopes.
                None if w.people.character_data.by_id.contains_key(key) => {}
                None => audit_unsupported("effect", key),
            }
        }
    }
}

pub(in crate::script) fn is_ignored_scope_effect(lk: &str) -> bool {
    matches!(
        lk,
        "limit"
            | "tooltip"
            | "custom_effect_tooltip"
            | "show_ideas_tooltip"
            | "unlock_decision_tooltip"
            | "unlock_decision_category_tooltip"
            | "activate_mission_tooltip"
            | "effect_tooltip"
            | "log"
            | "prioritize"
            | "random_select_amount"
            | "add_opinion_modifier"
            | "mark_focus_tree_layout_dirty"
            | "set_party_name"
            | "add_ai_strategy"
            | "SPA_garrison_control_cost_calculation"
            | "DEN_improve_industrial_capabilities_NS"
            | "JAP_add_or_modify_early_industrialization"
            | "BUL_bs_low_loyalty_decrease_effect"
            | "BUL_bzns_low_loyalty_decrease_effect"
            | "BUL_nsm_low_loyalty_increase_effect"
            | "BUL_zveno_low_loyalty_decrease_effect"
            | "DEN_bop_low_decrease_effect"
            | "ETH_BOP_decentralization_small_effect"
            | "ARG_roberto_maria_ortiz"
            | "TUR_mustafa_kemal_ataturk"
            | "alter_subsistence_economy_modifier_industrialize"
            | "event_option_tooltip"
            | "CHI_hyper_inflation_level_up"
            | "GER_add_replacing_advisor_effects"
            | "GER_inner_circle_set_ascension_cd"
            | "GER_modify_army_modifier"
            | "POL_april_constitution_up"
            | "POL_sanation_left_opposition_down"
            | "SOV_paranoia_high_increase_effect"
            | "SOV_trigger_great_purge_moscow_trial_effect"
            | "SWI_update_councilors"
            | "activate_shine_on_focus"
            | "add_autonomy_ratio"
            | "add_mastery_bonus"
            | "reduce_focus_completion_cost"
            | "BRA_remove_economy_modifier"
            | "BUL_bzns_low_loyalty_increase_effect"
            | "DEN_trade_deal_effects"
            | "GER_add_or_modify_wehrwirtschaft"
            | "GER_remove_replaced_advisor_3_effects"
            | "GER_seize_gold_reserves_in_europe_peacefully"
            | "IRQ_modify_army_modifier_version"
            | "JAP_add_or_modify_imperial_army"
            | "JAP_small_army_faction_gain"
            | "JAP_small_naval_faction_gain"
            | "JAP_small_zaibatsu_faction_gain"
            | "POL_sanation_right_opposition_remove"
            | "original_tag_to_check"
            | "SWI_find_democratic_planes_seller"
            | "increase_state_category"
            | "set_state_category"
            | "upgrade_economy_law"
            | "play_song"
            | "show_effect_tooltip"
            | "show_modifiers"
            | "show_mio_tooltip"
            | "unlock_mio_trait_tooltip"
            | "unlock_military_industrial_organization_tooltip"
            | "show_state_in_tooltip"
            | "set_province_name"
            | "set_state_name"
            | "set_portraits"
            | "show_unit_leaders_tooltip"
            | "character_list_tooltip"
            | "PHI_central_focuses_done_T1"
            | "POL_sanation_left_opposition_up"
            | "SWI_find_best_democratic_ally"
            | "SWI_update_neighbor_opinion_balance"
            | "reverse_add_opinion_modifier"
            | "SIA_increase_military_approval"
            | "SWI_find_biggest_fascist_neighbor"
            | "add_fascist_influence"
            | "GER_modify_industrial_modifier"
            | "POL_sanation_right_opposition_down"
            | "POL_sanation_right_opposition_up"
            | "SIA_decrease_civilian_approval"
            | "SOV_paranoia_low_decrease_effect"
            | "HOL_de_crisisjaren_level_down"
            | "JAP_add_or_modify_showa_statism"
            | "PRC_modify_industrial_modifier"
            | "SIA_decrease_military_approval"
            | "SIA_increase_civilian_approval"
            | "SWI_fortify_border_with_country_opinion_fallout"
            | "add_corps_commander_role"
    )
}

fn effect_state_loops(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { lk: key, v, root, nested_previous_state, country, .. } = *ctx;
    let Some(b) = v.as_block() else { return };
    // Candidates: the country's states, best infrastructure first
    // (deterministic stand-in for the game's random pick).
    let mut states: Vec<usize> = (0..world.st.states.len())
        .filter(|&i| {
            let held = world.st.states.get(i).and_then(|st| world.controller.get(st.capital as usize)).is_some_and(|&ctrl| ctrl == country);
            let owned = world.state_owner.get(i).is_some_and(|&owner| owner == country);
            let core = crate::sim::world_map_state::state_has_core(world, CountryId(country), i);
            match key {
                "random_core_state" | "every_core_state" => core,
                "random_state" | "every_state" => true,
                "random_owned_state" | "every_owned_state" => owned,
                "random_owned_controlled_state" => owned && held,
                _ => held,
            }
        })
        .collect();
    states.sort_by_key(|&i| (std::cmp::Reverse(world.st.states.get(i).map_or(0, |st| st.infra)), i));
    // A limit we cannot evaluate lets a random pick through, but not
    // an `every_` loop: applying it to every state is the worse
    // mistake (a focus meant for two states built in all of them).
    let every = key.starts_with("every");
    let ok = |w: &World, i: usize| {
        b.get("limit")
            .and_then(|l| l.as_block())
            .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::State(i)).unwrap_or(!every))
    };
    if key.starts_with("every") {
        let max_count = b.get("random_select_amount").and_then(|x| x.as_f64()).map_or(usize::MAX, aoww_types::cast::f64_to_usize);
        let mut count = 0;
        for i in states {
            if ok(world, i) {
                effects_with_previous(world, b, root, Scope::State(i), nested_previous_state);
                count += 1;
                if count >= max_count {
                    break;
                }
            }
        }
    } else if let Some(i) = states.into_iter().find(|&i| ok(world, i)) {
        effects_with_previous(world, b, root, Scope::State(i), nested_previous_state);
    }
}

fn effect_character_loops(world: &mut World, ctx: &EffectCtx) {
    // Character loops: the country's own people, in recruit order.
    // Navy and generic unit-leader loops use the shared role-aware
    // entry point before this character/army-only dispatch.
    let EffectCtx { lk: key, v, root, nested_previous_state, country, .. } = *ctx;
    let Some(b) = v.as_block() else { return };
    let leaders_only = key != "every_character" && key != "random_character";
    let mut people: Vec<u32> = Vec::new();
    for (i, c) in world.people.character_data.characters.iter().enumerate() {
        if !world.people.characters.get(country as usize).is_some_and(|r| r.contains(&c.id)) {
            continue;
        }
        if leaders_only && c.leader.is_none() {
            continue;
        }
        people.push(aoww_types::cast::to_u32(i));
    }
    if people.is_empty() {
        return;
    }
    let fits = |w: &World, ch: u32| {
        b.get("limit")
            .and_then(|l| l.as_block())
            .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::Character(ch)) == Some(true))
    };
    if key.starts_with("every") {
        let max_count = b.get("random_select_amount").and_then(|x| x.as_f64()).map_or(usize::MAX, aoww_types::cast::f64_to_usize);
        let mut count = 0;
        for ch in people {
            if fits(world, ch) {
                effects_with_previous(world, b, root, Scope::Character(ch), nested_previous_state);
                count += 1;
                if count >= max_count {
                    break;
                }
            }
        }
    } else {
        let fitting: Vec<u32> = people.into_iter().filter(|&ch| fits(world, ch)).collect();
        if fitting.is_empty() {
            return;
        }
        let Some(&pick) = fitting.get(aoww_types::cast::to_usize(stable_roll(world.day, CountryId(country), 0x1EAF)) % fitting.len())
        else {
            return;
        };
        effects_with_previous(world, b, root, Scope::Character(pick), nested_previous_state);
    }
}

fn effect_random_list(world: &mut World, ctx: &EffectCtx) {
    // `random_list = { 50 = { ... } 30 = { ... } }`: one branch by
    // weight. The engine has no RNG to save, so the pick is a hash
    // of the day and country — varied in play, identical on replay
    // and after loading.
    // A branch's `modifier = { factor = 0 has_trait = ranger }` (or `add = ...`) changes
    // its weight when its conditions hold; it is not an effect of the branch. Lists
    // whose weights stay whole keep the integer pick.
    let EffectCtx { v, root, scope, previous_state, country, .. } = *ctx;
    let Some(b) = v.as_block() else { return };
    let mut weighted: Vec<(f64, &crate::pdx::Script)> = Vec::new();
    for item in &b.items {
        let (Some(k), ScriptValue::Block(branch)) = (item.key.as_deref(), &item.value) else { continue };
        let Ok(mut weight) = k.trim().parse::<f64>() else { continue };
        for m in branch.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block()) {
            let conditions = crate::pdx::Script {
                items: m.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("factor" | "add"))).cloned().collect(),
            };
            if crate::script::conditions::all(world, &conditions, root, scope) != Some(true) {
                continue;
            }
            if let Some(f) = m.get("factor").and_then(|x| script_number(world, x, root, scope)) {
                weight *= f;
            }
            if let Some(a) = m.get("add").and_then(|x| script_number(world, x, root, scope)) {
                weight += a;
            }
        }
        if weight.is_finite() && weight > 0.0 {
            weighted.push((weight, branch));
        }
    }
    let scale = if weighted.iter().all(|(w, _)| w.fract() == 0.0) { 1.0 } else { 1000.0 };
    let mut total = 0i64;
    let entries: Vec<(i64, &crate::pdx::Script)> = weighted
        .into_iter()
        .map(|(w, s)| {
            total += aoww_types::cast::f64_to_i64((w * scale).round().max(1.0));
            (total, s)
        })
        .collect();
    if total <= 0 {
        return;
    }
    let roll = stable_roll(world.day, CountryId(country), 0x9E37) % total;
    if let Some(script) = entries.iter().find(|(upto, _)| roll < *upto).map(|(_, s)| *s) {
        let effects = crate::pdx::Script { items: script.items.iter().filter(|i| i.key.as_deref() != Some("modifier")).cloned().collect() };
        effects_with_previous(world, &effects, root, scope, previous_state);
    }
}

fn effect_country_loops(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { lk, v, root, scope, nested_previous_state, country, .. } = *ctx;
    let Some(b) = v.as_block() else { return };
    match lk {
        "random_country" | "random_other_country" => {
            let mut candidates: Vec<u16> = (0..aoww_types::cast::to_u16(world.st.n_countries))
                .filter(|&c| world.alive.get(c as usize).copied().unwrap_or(false) && (lk == "random_country" || c != country))
                .collect();
            candidates.sort_unstable();
            let mut fitting: Vec<u16> = Vec::new();
            for c in candidates {
                let ok = b
                    .get("limit")
                    .and_then(|l| l.as_block())
                    .is_none_or(|l| crate::script::conditions::all(world, l, root, Scope::Country(c)) == Some(true));
                if ok {
                    fitting.push(c);
                }
            }
            if fitting.is_empty() {
                return;
            }
            let Some(&pick) = fitting.get(aoww_types::cast::to_usize(stable_roll(world.day, CountryId(country), 0x51ED)) % fitting.len())
            else {
                return;
            };
            effects_with_previous(world, b, root, Scope::Country(pick), nested_previous_state);
        }
        "every_country" | "every_other_country" | "every_possible_country" => {
            let ok = |w: &World, c: u16| {
                b.get("limit")
                    .and_then(|l| l.as_block())
                    .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::Country(c)).unwrap_or(false))
            };
            for c in 0..aoww_types::cast::to_u16(world.st.n_countries) {
                if world.alive.get(c as usize).copied().unwrap_or(false) && (lk != "every_other_country" || c != country) && ok(world, c) {
                    effects_with_previous(world, b, root, Scope::Country(c), nested_previous_state);
                }
            }
        }
        "every_country_with_original_tag" => {
            let orig = match b.get_str("original_tag_to_check").or_else(|| b.get_str("tag")) {
                Some(value) => {
                    let Some(target) = tag_index(world, value, root, scope) else { return };
                    Some(crate::sim::civil_war::original_tag_of(world, target))
                }
                None => None,
            };
            let ok = |w: &World, c: u16| {
                b.get("limit")
                    .and_then(|l| l.as_block())
                    .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::Country(c)).unwrap_or(false))
            };
            for c in 0..aoww_types::cast::to_u16(world.st.n_countries) {
                if !world.alive.get(c as usize).copied().unwrap_or(false) {
                    continue;
                }
                if orig.is_none_or(|ot| crate::sim::civil_war::original_tag_of(world, c) == ot) && ok(world, c) {
                    effects_with_previous(world, b, root, Scope::Country(c), nested_previous_state);
                }
            }
        }
        _ => unreachable!("routed by `World::effect_scopes`"),
    }
}

fn effect_random_neighbor_state(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, v, root, scope, previous_state, nested_previous_state, .. } = *ctx;
    let Some(b) = v.as_block() else { return };
    let mut neighbor_states = Vec::new();
    match scope {
        Scope::State(i) => {
            for &p in world.st.states.get(i).into_iter().flat_map(|st| st.provinces.iter()) {
                if !world.st.is_land(p as usize) {
                    continue;
                }
                for &q in world.st.map.neighbors(p as usize) {
                    if !world.st.is_land(q as usize) || crate::sim::world_map_state::state_of_province(world, q) == Some(i) {
                        continue;
                    }
                    if let Some(other_state) = crate::sim::world_map_state::state_of_province(world, q)
                        && !neighbor_states.contains(&other_state)
                    {
                        neighbor_states.push(other_state);
                    }
                }
            }
        }
        Scope::Country(c) => {
            for (i, &owner) in world.state_owner.iter().enumerate() {
                if owner != c {
                    continue;
                }
                for &p in world.st.states.get(i).into_iter().flat_map(|st| st.provinces.iter()) {
                    if !world.st.is_land(p as usize) {
                        continue;
                    }
                    for &q in world.st.map.neighbors(p as usize) {
                        if !world.st.is_land(q as usize) || crate::sim::world_map_state::state_of_province(world, q) == Some(i) {
                            continue;
                        }
                        if let Some(other_state) = crate::sim::world_map_state::state_of_province(world, q)
                            && world.state_owner.get(other_state).is_some_and(|&other| other != c)
                            && !neighbor_states.contains(&other_state)
                        {
                            neighbor_states.push(other_state);
                        }
                    }
                }
            }
        }
        Scope::Character(ch) => {
            return crate::script::effect_dispatch::effect(
                world,
                key,
                v,
                root,
                Scope::Country(crate::script::character_country(world, ch)),
                previous_state,
            );
        }
        Scope::Mio(m) => {
            return crate::script::effect_dispatch::effect(
                world,
                key,
                v,
                root,
                Scope::Country(crate::sim::mio::mio_country(world, m)),
                previous_state,
            );
        }
        Scope::Unit(id) => {
            if let Some(owner) = script_unit(world, id).map(|d| d.owner) {
                crate::script::effect_dispatch::effect(world, key, v, root, Scope::Country(owner.raw()), previous_state);
            }
            return;
        }
    }
    let ok = |w: &World, i: usize| {
        b.get("limit")
            .and_then(|l| l.as_block())
            .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::State(i)).unwrap_or(true))
    };
    if let Some(ns) = neighbor_states.into_iter().find(|&s| ok(world, s)) {
        effects_with_previous(world, b, root, Scope::State(ns), nested_previous_state);
    }
}
