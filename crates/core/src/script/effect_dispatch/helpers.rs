use super::{effect_inner, effects_with_previous};
use crate::script::captured_army_leaders::effect_captured_army_leaders;
use crate::script::effect_mio;
use crate::script::effects::scopes_misc::is_ignored_scope_effect;
use crate::script::is_tag;
use crate::script::navy_leaders::effect_add_naval_commander_role;
use crate::script::navy_leaders::effect_create_navy_leader;
use crate::script::navy_leaders::effect_navy_leader_iteration;
use crate::script::navy_leaders::effect_navy_skill;
use crate::script::nuclear::effect_launch_nuke;
use crate::script::nuclear::effect_nuclear_buildings;
use crate::script::raids::effect_raids;
use crate::script::scope_country;
use crate::script::script_mio_ref;
use crate::script::special_projects::effect_special_projects;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::script::variables::world::variable_country_ref;
use crate::script::{EffectCtx, Scope, ScriptValue, World, audit_count, audit_unsupported, stable_roll};
use crate::sim::air_navy::set_grand_doctrine;
use crate::sim::branch_doctrine_mastery::add_timed_doctrine_mastery;
use crate::sim::branch_doctrine_mastery::grant_script_doctrine_mastery;
use crate::sim::doctrine_progress::set_sub_doctrine;
use crate::sim::intel_networks::add_operation_token;
use crate::sim::intel_networks::remove_operation_token;
use crate::sim::mio::adjust_mio_policy;
use crate::sim::offsite_buildings::add_offsite_building;
use crate::sim::opinion_modifiers::change_opinion_modifier;
use crate::sim::relation_modifiers::change_relation_modifier;
use aoww_types::CountryId;

pub(super) fn try_early_intel_and_diplomacy_effect(
    world: &mut World,
    key: &str,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
    country: CountryId,
    before: Option<u64>,
) -> bool {
    if key.eq_ignore_ascii_case("add_decryption") {
        if let Some(b) = v.as_block()
            && let Some(target) = b.get_str("target").and_then(|t| tag_index(world, t, root, scope))
        {
            let amount = b
                .get("amount")
                .and_then(|v| v.as_f64())
                .or_else(|| {
                    b.get("ratio").and_then(|v| v.as_f64()).map(|r| r * crate::sim::cryptology::cipher_strength(world, target) as f64)
                })
                .unwrap_or(0.0);
            crate::sim::cryptology::add_cipher_points(world, country, target, amount);
        }
        return true;
    }
    if matches!(key.to_ascii_lowercase().as_str(), "add_operation_token" | "remove_operation_token") {
        if let Scope::Country(owner) = scope
            && let Some(b) =
                v.as_block().filter(|b| b.items.len() == 2 && b.items.iter().all(|i| matches!(i.key.as_deref(), Some("tag" | "token"))))
            && let Some(target) = b.get_str("tag").and_then(|t| tag_index(world, t, root, scope))
            && let Some(id) = b.get_str("token")
        {
            if key.eq_ignore_ascii_case("add_operation_token") {
                add_operation_token(world, CountryId(owner), target, id);
            } else {
                remove_operation_token(world, CountryId(owner), target, id);
            }
        }
        return true;
    }
    if matches!(key.to_ascii_lowercase().as_str(), "add_relation_modifier" | "remove_relation_modifier") {
        let parsed = v
            .as_block()
            .filter(|b| b.items.len() == 2 && b.items.iter().all(|i| matches!(i.key.as_deref(), Some("target" | "modifier"))))
            .and_then(|b| Some((tag_index(world, b.get_str("target")?, root, scope)?, b.get_str("modifier")?)));
        if let (Scope::Country(owner), Some((target, id))) = (scope, parsed) {
            if owner == target {
                return true;
            }
            if change_relation_modifier(world, CountryId(owner), target, id, key.eq_ignore_ascii_case("remove_relation_modifier")) {
                if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
                    audit_count("changed_effect", key);
                }
            } else {
                audit_unsupported("effect", key);
            }
        } else {
            audit_unsupported("effect", key);
        }
        return true;
    }
    if matches!(key.to_ascii_lowercase().as_str(), "add_opinion_modifier" | "reverse_add_opinion_modifier" | "remove_opinion_modifier") {
        let parsed = v
            .as_block()
            .filter(|b| b.items.iter().all(|i| matches!(i.key.as_deref(), Some("target" | "modifier"))))
            .and_then(|b| Some((tag_index(world, b.get_str("target")?, root, scope)?, b.get_str("modifier")?)));
        if let (Scope::Country(c), Some((target, id))) = (scope, parsed) {
            let (from, to) = if key.eq_ignore_ascii_case("reverse_add_opinion_modifier") { (target, c) } else { (c, target) };
            // A country has no opinion of itself: scripts that loop over every country reach this; it is a no-op.
            if from == to {
                return true;
            }
            if change_opinion_modifier(world, from, to, id, key.eq_ignore_ascii_case("remove_opinion_modifier")) {
                if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
                    audit_count("changed_effect", key);
                }
            } else {
                audit_unsupported("effect", key);
            }
        } else {
            audit_unsupported("effect", key);
        }
        return true;
    }
    false
}

pub(super) fn try_early_building_and_doctrine_effect(
    world: &mut World,
    key: &str,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
    country: CountryId,
    before: Option<u64>,
) -> bool {
    if key.eq_ignore_ascii_case("add_offsite_building") {
        if let Some(b) = v.as_block()
            && matches!(scope, Scope::Country(_))
            && let Some(kind) = b.get_str("type")
            && let Some(level) = b.get("level").and_then(|v| script_number(world, v, root, scope))
            && add_offsite_building(world, country, kind, level)
        {
            if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
                audit_count("changed_effect", key);
            }
        } else {
            audit_unsupported("effect", key);
        }
        return true;
    }
    if matches!(key.to_ascii_lowercase().as_str(), "add_daily_mastery" | "add_mastery_bonus") {
        let result = match (scope, v.as_block()) {
            (Scope::Country(owner), Some(block)) => {
                add_timed_doctrine_mastery(world, CountryId(owner), block, key.eq_ignore_ascii_case("add_mastery_bonus"))
            }
            _ => Err("mastery effects require country scope and a block".into()),
        };
        if result.is_err() {
            audit_unsupported("effect", key);
        } else if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if key.eq_ignore_ascii_case("add_mastery") {
        let result = match (scope, v.as_block()) {
            (Scope::Country(owner), Some(block)) => grant_script_doctrine_mastery(world, CountryId(owner), block),
            _ => Err("mastery effects require country scope and a block".into()),
        };
        if result.is_err() {
            audit_unsupported("effect", key);
        } else if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if key == "set_sub_doctrine" {
        let sub = v.as_str().or_else(|| v.as_block()?.get_str("sub_doctrine"));
        if let Some(sub) = sub
            && let Some(node) = world.st.doctrine_data.nodes.get(sub)
        {
            let track = node.track.clone();
            // Reject unsupported explicit folder/ordinal selectors rather than silently selecting another track.
            if v.as_block().is_none_or(|b| b.get("folder").is_none() && b.get("track").is_none()) {
                let _ = set_sub_doctrine(world, country, &track, sub, false);
            }
        }
        return true;
    }
    if key == "set_grand_doctrine" {
        if let Some(id) = v.as_str() {
            set_grand_doctrine(world, country, id);
        }
        return true;
    }
    false
}

pub(super) fn try_domain_effect(world: &mut World, ctx: &EffectCtx, before: Option<u64>) -> bool {
    let key = ctx.key;
    if effect_navy_leader_iteration(world, ctx)
        || effect_navy_skill(world, ctx)
        || effect_create_navy_leader(world, ctx)
        || effect_add_naval_commander_role(world, ctx)
    {
        if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if effect_launch_nuke(world, ctx) {
        if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if effect_nuclear_buildings(world, ctx) {
        if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if effect_special_projects(world, ctx) {
        if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if effect_raids(world, ctx) {
        if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    if effect_captured_army_leaders(world, ctx) {
        if before.is_some_and(|h| h != crate::sim::world_day::checksum(world)) {
            audit_count("changed_effect", key);
        }
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(super) fn try_scope_and_mio_effect(
    world: &mut World,
    key: &str,
    lk: &str,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
    previous_state: Option<u32>,
    country: CountryId,
) -> bool {
    if matches!(lk, "add_mio_policy_cost" | "add_mio_policy_cooldown") {
        let success = v
            .as_block()
            .and_then(|b| {
                Some((*world.st.mio.policy_by_token.get(b.get_str("policy")?)?, script_number(world, b.get("value")?, root, scope)?))
            })
            .is_some_and(|(p, value)| adjust_mio_policy(world, country, p, value, &*lk == "add_mio_policy_cost"));
        if !success {
            audit_unsupported("effect", key);
        }
        return true;
    }
    if (key.starts_with("var:") || key.starts_with("temp_var:"))
        && let (Some(m), Some(block)) = (script_mio_ref(world, key, root, scope), v.as_block())
    {
        effects_with_previous(world, block, root, Scope::Mio(m), previous_state);
        return true;
    }
    if matches!(
        lk,
        "random_state"
            | "random_owned_state"
            | "random_controlled_state"
            | "random_core_state"
            | "random_country"
            | "random_other_country"
            | "random_list"
    ) {
        audit_count("approximate_effect", key);
    }
    // `GER_some_character = { ... }`: the block runs in that character's scope.
    if let (Some(&ch), Some(block)) = (world.people.character_data.by_id.get(key), v.as_block()) {
        effects_with_previous(world, block, root, Scope::Character(ch), previous_state);
        return true;
    }
    // `mio:TOKEN = { ... }`: the block runs in the country's organization of that token.
    if let Some(token) = key.strip_prefix("mio:")
        && let Some(block) = v.as_block()
    {
        match scope_country(world, scope).and_then(|c| crate::sim::mio::mio_of(world, aoww_types::CountryId(c), token)) {
            Some(m) => effects_with_previous(world, block, root, Scope::Mio(m), previous_state),
            None => audit_unsupported("effect", "mio:"),
        }
        return true;
    }
    // `every_military_industrial_organization = { limit = { ... } ... }`: each of the country's
    // organizations the limit holds for.
    if matches!(lk, "every_military_industrial_organization" | "random_military_industrial_organization")
        && let (Scope::Country(c), Some(block)) = (scope, v.as_block())
    {
        let mine: Vec<u32> = world
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .filter(|(_, mio)| mio.country == c)
            .map(|(m, _)| aoww_types::cast::to_u32(m))
            .collect();
        let limit = block.get("limit").and_then(|l| l.as_block());
        let chosen: Vec<u32> = mine
            .into_iter()
            .filter(|&m| limit.is_none_or(|l| crate::script::conditions::all(world, l, root, Scope::Mio(m)) == Some(true)))
            .collect();
        let chosen = if lk == "random_military_industrial_organization" {
            chosen
                .get(aoww_types::cast::to_usize(stable_roll(world.day, CountryId(c), 0x3109)) % chosen.len().max(1))
                .copied()
                .into_iter()
                .collect()
        } else {
            chosen
        };
        for m in chosen {
            effects_with_previous(world, block, root, Scope::Mio(m), previous_state);
        }
        return true;
    }
    if let Scope::Mio(m) = scope {
        if effect_mio(world, lk, key, v, root, m) {
            return true;
        }
        let control = matches!(
            lk,
            "if" | "else"
                | "else_if"
                | "limit"
                | "hidden_effect"
                | "custom_override_tooltip"
                | "random_list"
                | "from.from"
                | "fromfrom"
                | "from"
                | "root"
                | "prev"
                | "this"
                | "custom_effect_tooltip"
                | "effect_tooltip"
                | "tooltip"
                | "log"
        );
        if !control && !key.starts_with("var:") && !is_tag(world, key) {
            let owner = crate::sim::mio::mio_country(world, m);
            effect_inner(world, key, v, root, Scope::Country(owner), previous_state);
            return true;
        }
    }
    // `var:SWI.some_country = { ... }`: the block runs in the country a variable holds.
    if key.starts_with("var:")
        && let Some(block) = v.as_block()
    {
        match variable_country_ref(world, key, root, scope).filter(|&c| world.alive.get(c as usize).copied().unwrap_or(false)) {
            Some(c) => effects_with_previous(world, block, root, Scope::Country(c), previous_state),
            None => crate::script::audit_rejected_effect(key),
        }
        return true;
    }
    // `overlord = { ... }`: the block runs in the scope country's overlord; a free country has none.
    if lk == "overlord"
        && let (Scope::Country(subject), Some(block)) = (scope, v.as_block())
    {
        if let Some(master) = world.diplomacy.subjects.overlord.get(subject as usize).copied().flatten() {
            effects_with_previous(world, block, root, Scope::Country(master), previous_state);
        }
        return true;
    }
    false
}

/// Effects routed to `effect_scopes`: the ones it ignores, and the scopes and loops it runs.
pub(super) fn is_scope_or_tooltip_effect(lk: &str) -> bool {
    is_ignored_scope_effect(lk)
        || matches!(
            lk,
            "hidden_effect"
                | "custom_override_tooltip"
                | "while_loop_effect"
                | "for_loop_effect"
                | "root"
                | "from"
                | "prev"
                | "from.from"
                | "fromfrom"
                | "controller"
                | "owner"
                | "set_occupation_law_where_available"
                | "from.owner"
                | "from.controller"
                | "this"
                | "capital_scope"
                | "random_owned_controlled_state"
                | "random_owned_state"
                | "random_controlled_state"
                | "random_core_state"
                | "random_state"
                | "every_owned_state"
                | "every_core_state"
                | "every_controlled_state"
                | "every_state"
                | "every_character"
                | "random_character"
                | "every_unit_leader"
                | "random_army_leader"
                | "every_army_leader"
                | "random_list"
                | "random_country"
                | "random_other_country"
                | "random_neighbor_state"
                | "every_country"
                | "every_other_country"
                | "every_possible_country"
                | "every_country_with_original_tag"
        )
}

pub(super) fn is_extra_effect(lk: &str) -> bool {
    matches!(
        lk,
        "set_nationality"
            | "leave_faction"
            | "random"
            | "set_popularities"
            | "remove_mission"
            | "add_days_mission_timeout"
            | "activate_decision"
            | "remove_decision"
            | "remove_decision_on_cooldown"
            | "every_subject_country"
            | "random_subject_country"
            | "every_enemy_country"
            | "random_enemy_country"
            | "every_faction_member"
            | "every_allied_country"
            | "add_skill_level"
            | "add_attack"
            | "add_defense"
            | "add_logistics"
            | "end_puppet"
            | "set_truce"
            | "set_state_owner_to"
            | "remove_building"
            | "set_stability"
            | "set_war_support"
            | "remove_wargoal"
            | "dismantle_faction"
            | "random_unit_leader"
            | "random_navy_leader"
            | "unlock_national_focus"
            | "for_each_scope_loop"
            | "retire"
            | "remove_advisor_role"
            | "set_political_party"
            | "set_cosmetic_tag"
            | "drop_cosmetic_tag"
            | "modify_country_flag"
            | "modify_state_flag"
            | "add_victory_points"
            | "add_resistance_target"
            | "remove_resistance_target"
            | "force_enable_resistance"
            | "force_disable_resistance"
            | "start_resistance"
            | "create_intelligence_agency"
            | "upgrade_intelligence_agency"
            | "create_operative_leader"
            | "save_event_target_as"
            | "save_global_event_target_as"
            | "clear_global_event_target"
            | "clr_event_target"
            | "add_claim_by"
            | "remove_claim_by"
            | "add_compliance"
            | "set_compliance"
            | "add_resistance"
            | "set_resistance"
            | "white_peace"
            | "start_peace_conference"
            | "give_military_access"
            | "remove_from_faction"
            | "remove_country_leader_role"
            | "set_capital"
            | "uncomplete_national_focus"
            | "set_state_controller"
            | "set_state_controller_to"
    )
}
