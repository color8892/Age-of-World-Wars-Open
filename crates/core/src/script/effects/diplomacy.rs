use crate::country_ai::diplomacy_war::declare_war;
use crate::country_ai::diplomacy_war::declare_war_with_generator;
use crate::script::navy_leaders::script_navy_role;
use crate::script::previous_scope;
use crate::script::state_arg_in;
use crate::script::tag_index;
use crate::script::territory::annex;
use crate::script::territory::release_country;
use crate::script::territory::transfer_state;
use crate::script::variables::world::script_number;
use crate::script::wargoal_effect_generator;
use crate::script::{
    EffectCtx, Scope, ScriptValue, World, audit_detail_print, audit_unsupported, canonical_autonomy_id, wargoal_effect_args,
    wargoal_effect_duration, yes,
};
use crate::sim::CountryId;
use crate::sim::attache::recall_attache;
use crate::sim::civil_war::create_dynamic_country_effect;
use crate::sim::civil_war::declare_script_civil_war_with_generator;
use crate::sim::civil_war::end_subject_script_wars;
use crate::sim::civil_war::reserve_dynamic_country;
use crate::sim::civil_war::set_civil_war_target;
use crate::sim::civil_war::start_civil_war;
use crate::sim::faction_membership::change_faction_membership;
use crate::sim::faction_membership::load_faction_template_rules;
use crate::sim::faction_membership::note_faction_join;
use crate::sim::licenses::license_versions::request_script_named_production_license;
use crate::sim::licenses::license_versions::resolve_script_license_equipment_selector;
use crate::sim::market::add_equipment_subsidy;
use crate::sim::market::give_market_access;
use crate::sim::market::set_embargo;
use crate::sim::navy_character_traits::navy_leader_has_trait;
use crate::sim::non_aggression::set_diplomatic_relation;
use crate::sim::rules::clear_country_rule;
use crate::sim::rules::set_country_rule;
use crate::sim::timed_leader_traits::add_timed_unit_leader_trait;
use crate::sim::timed_leader_traits::remove_timed_unit_leader_trait;
use crate::sim::wargoals::grant_wargoal_with_generator_duration;
use crate::sim::world_autonomy::autonomy_rank;
use crate::sim::world_autonomy::set_subject_autonomy;

/// Governments in exile (country scope): `become_exiled_in = { target = TAG legitimacy = N }`,
/// `end_exile = yes`, `add_legitimacy = N`.
pub(in crate::script) fn effect_exile(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, .. } = *ctx;
    let Scope::Country(c) = scope else {
        audit_unsupported("effect", key);
        return;
    };
    let ok = match lk {
        "become_exiled_in" => v.as_block().is_some_and(|b| {
            let host = b.get_str("target").and_then(|t| tag_index(w, t, root, scope));
            let legitimacy = match b.get("legitimacy") {
                Some(x) => script_number(w, x, root, scope),
                None => Some(0.0),
            };
            matches!((host, legitimacy), (Some(h), Some(l)) if crate::sim::exile::become_exiled_in(w, c, h, Some(l)))
        }),
        "end_exile" => yes(v) && crate::sim::exile::end_exile(w, c),
        _ => script_number(w, v, root, scope).is_some_and(|n| crate::sim::exile::add_legitimacy(w, c, n)),
    };
    if !ok {
        audit_unsupported("effect", key);
    }
}

/// `recall_attache = TAG`: the scope country brings its military attaché home from TAG.
pub(in crate::script) fn effect_recall_attache(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, v, root, scope, .. } = *ctx;
    let Scope::Country(c) = scope else {
        audit_unsupported("effect", key);
        return;
    };
    let target = v.as_str().and_then(|t| tag_index(w, t, root, scope));
    if !target.is_some_and(|t| recall_attache(w, CountryId(c), CountryId(t))) {
        audit_unsupported("effect", key);
    }
}

/// Script grants resolve exact seller-owned model selectors and atomically import
/// a frozen design. Unselected base-equipment grants retain the legacy path.
pub(in crate::script) fn effect_production_license(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, v, root, scope, .. } = *ctx;
    let created = (|| {
        let Scope::Country(c) = scope else { return None };
        let b = v.as_block()?;
        let target = tag_index(w, b.get_str("target")?, root, scope)?;
        let eq = b.get("equipment")?.as_block()?;
        let equipment = eq.get_str("type")?;
        let cost = match b.get("cost_factor") {
            Some(x) => x.as_f64()?,
            None => 1.0,
        };
        let new_prioritised = match b.get("new_prioritised") {
            Some(x) => match x.as_str()? {
                "yes" => true,
                "no" => false,
                _ => return None,
            },
            None => true,
        };
        let version = match eq.get("version").filter(|_| !new_prioritised) {
            Some(x) => {
                let n = x.as_f64()?;
                if !n.is_finite() || n.fract() != 0.0 || n < 0.0 || n > u32::MAX as f64 {
                    return None;
                }
                Some(aoww_types::cast::f64_to_u32(n))
            }
            None => None,
        };
        let name = match eq.get("name").or_else(|| eq.get("version_name")) {
            Some(x) => Some(x.as_str()?),
            None => None,
        };
        let source = resolve_script_license_equipment_selector(w, CountryId(c), equipment, version, name, new_prioritised).ok()?;
        if matches!(source, crate::sim::LicenseSource::BaseEquipment { .. }) {
            return crate::sim::licenses::create_license(w, c, target, equipment, cost).then_some(());
        }
        let request = request_script_named_production_license(w, CountryId(target), CountryId(c), source, cost).ok()?;
        if crate::sim::license_imports::reply_named_production_license(w, aoww_types::CountryId(c), request, true).is_err() {
            w.commerce.equipment_market.production_licensing.requests.pop();
            w.commerce.equipment_market.production_licensing.next_request = request;
            return None;
        }
        Some(())
    })();
    if created.is_none() {
        audit_unsupported("effect", key);
    }
}

/// The equipment market's effects: `send_embargo = TAG`, `break_embargo = TAG`,
/// `give_market_access = TAG` and `add_equipment_subsidy = { cic equipment_type seller_tags |
/// seller_trigger }`.
pub(in crate::script) fn effect_market(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, .. } = *ctx;
    let done = (|| {
        let Scope::Country(c) = scope else { return None };
        match lk {
            "send_embargo" | "break_embargo" => {
                let t = tag_index(w, v.as_str()?, root, scope)?;
                set_embargo(w, c, t, lk == "send_embargo");
                Some(())
            }
            "give_market_access" => {
                let t = tag_index(w, v.as_str()?, root, scope)?;
                give_market_access(w, c, t).then_some(())
            }
            _ => {
                let b = v.as_block()?;
                let cic = script_number(w, b.get("cic")?, root, scope)?;
                let kinds = crate::sim::market_kinds(b.get_str("equipment_type")?);
                let sellers: Vec<u16> = match b.get("seller_tags").and_then(|x| x.as_block()) {
                    Some(list) => list.values().filter_map(|x| x.as_str()).filter_map(|t| tag_index(w, t, root, scope)).collect(),
                    None => Vec::new(),
                };
                let trigger = b.get_str("seller_trigger").unwrap_or("").to_owned();
                add_equipment_subsidy(
                    w,
                    crate::sim::EquipmentSubsidy {
                        country: c,
                        kinds,
                        cic: aoww_types::cast::f64_to_i64((cic * 100.0).round()),
                        sellers,
                        trigger,
                    },
                )
                .then_some(())
            }
        }
    })();
    if done.is_none() {
        audit_unsupported("effect", key);
    }
}

pub(in crate::script) fn effect_diplomacy(w: &mut World, ctx: &EffectCtx) {
    match ctx.lk {
        "diplomatic_relation"
        | "create_wargoal"
        | "declare_war_on"
        | "add_to_war"
        | "annex_country"
        | "transfer_state"
        | "transfer_state_to" => effect_diplomacy_war_and_territory(w, ctx),
        "add_country_leader_role"
        | "promote_character"
        | "retire_country_leader"
        | "kill_country_leader"
        | "recruit_character"
        | "retire_character"
        | "create_country_leader" => effect_diplomacy_leaders(w, ctx),
        "add_country_leader_trait"
        | "remove_country_leader_trait"
        | "swap_ruler_traits"
        | "swap_country_leader_traits"
        | "add_random_trait"
        | "add_trait"
        | "remove_trait"
        | "add_unit_leader_trait"
        | "remove_unit_leader_trait"
        | "add_timed_unit_leader_trait"
        | "remove_timed_unit_leader_trait" => effect_diplomacy_traits(w, ctx),
        "clear_rule"
        | "set_rule"
        | "create_faction"
        | "create_faction_from_template"
        | "add_to_faction"
        | "puppet"
        | "set_autonomy"
        | "release"
        | "release_puppet"
        | "release_autonomy"
        | "give_guarantee"
        | "remove_guarantee" => effect_diplomacy_factions_and_subjects(w, ctx),
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Civil war and dynamic country effects: `start_civil_war`,
/// `create_dynamic_country`, `add_civil_war_target` and
/// `remove_civil_war_target`; the state and rules live in
/// `src/sim/civil_war.rs`. A refused start (country gone, already in a
/// civil war, no free dynamic tag, no state would go) is audited, never
/// silently rewritten into a different war.
pub(in crate::script) fn effect_civil_war(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, country, .. } = *ctx;
    match lk {
        "reserve_dynamic_country" => {
            let reserved = match v.as_str() {
                Some("yes") => true,
                Some("no") => false,
                _ => {
                    audit_unsupported("effect", key);
                    return;
                }
            };
            if !reserve_dynamic_country(w, country, reserved) {
                audit_unsupported("effect", key);
            }
        }
        "start_civil_war" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            if start_civil_war(w, country, b).is_none() {
                audit_unsupported("effect", key);
            }
        }
        "create_dynamic_country" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let original = b.get_str("original_tag").and_then(|t| tag_index(w, t, root, scope));
            let copy = b.get_str("copy_tag").and_then(|t| tag_index(w, t, root, scope));
            if create_dynamic_country_effect(w, b, original, copy).is_none() {
                audit_unsupported("effect", key);
            }
        }
        "add_civil_war_target" | "remove_civil_war_target" => {
            if let Some(t) = v.as_str().and_then(|s| tag_index(w, s, root, scope)) {
                set_civil_war_target(w, country, t, lk == "add_civil_war_target");
            } else {
                audit_unsupported("effect", key);
            }
        }
        _ => audit_unsupported("effect", key),
    }
}

fn effect_diplomacy_war_and_territory(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, country, .. } = *ctx;
    let target = |w: &World, b: &crate::pdx::Script| b.get_str("target").and_then(|t| tag_index(w, t, root, scope));
    match lk {
        "diplomatic_relation" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let relation = b.get_str("relation").unwrap_or("");
            let t = b.get_str("country").and_then(|t| tag_index(world, t, root, scope));
            let active = b.get_str("active") != Some("no");
            if !t.is_some_and(|t| set_diplomatic_relation(world, CountryId(country), t, relation, active)) {
                audit_unsupported("effect", key);
            }
        }
        "create_wargoal" => {
            let Scope::Country(c) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let Some((target, kind)) = wargoal_effect_args(v) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(days) = wargoal_effect_duration(v) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(t) = tag_index(world, target, root, scope) else {
                audit_unsupported("effect", key);
                return;
            };
            let generator = match wargoal_effect_generator(world, v, root, scope) {
                Ok(states) => states,
                Err(reason) => {
                    audit_unsupported("effect", "create_wargoal.generator");
                    audit_detail_print("create_wargoal.generator", &reason);
                    return;
                }
            };
            if grant_wargoal_with_generator_duration(world, CountryId(c), t, kind, days, generator).is_err() {
                audit_unsupported("effect", key);
            }
        }
        "declare_war_on" => {
            let Scope::Country(country) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let generator = match wargoal_effect_generator(world, v, root, scope) {
                Ok(states) => states,
                Err(reason) => {
                    audit_unsupported("effect", "declare_war_on.generator");
                    audit_detail_print("declare_war_on.generator", &reason);
                    return;
                }
            };
            if let Some((target, kind)) = wargoal_effect_args(v)
                && let Some(t) = tag_index(world, target, root, scope)
                && t != country
            {
                if generator.is_some() && kind.is_none() {
                    audit_unsupported("effect", key);
                    return;
                }
                if kind == Some("civil_war") {
                    if !declare_script_civil_war_with_generator(world, country, t, generator) {
                        audit_unsupported("effect", key);
                    }
                } else if declare_war_with_generator(world, CountryId(country), CountryId(t), kind, generator).is_err() {
                    audit_unsupported("effect", key);
                }
            } else {
                audit_unsupported("effect", key);
            }
        }
        "add_to_war" => {
            if let Some(b) = v.as_block() {
                let enemy = b.get_str("enemy").and_then(|s| tag_index(world, s, root, scope));
                if let Some(t) = enemy
                    && t != country
                {
                    declare_war(world, CountryId(country), CountryId(t));
                }
            }
        }
        "annex_country" => {
            if let Some(t) = v.as_block().and_then(|b| target(world, b)) {
                annex(world, country, t);
            }
        }
        "transfer_state" => {
            // In a country scope: that state goes to the country.
            if let Some(i) = state_arg_in(world, v, root, scope) {
                transfer_state(world, i, country);
            }
        }
        "transfer_state_to" => {
            if let (Scope::State(i), Some(t)) = (scope, v.as_str().and_then(|s| tag_index(world, s, root, scope))) {
                transfer_state(world, i, t);
            }
        }
        _ => unreachable!("routed by `World::effect_diplomacy`"),
    }
}

fn effect_add_country_leader_role(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, v, scope, country, .. } = *ctx;
    let Some(b) = v.as_block() else {
        audit_unsupported("effect", key);
        return;
    };
    let scoped = match scope {
        Scope::Character(ch) => world.people.character_data.characters.get(ch as usize).map(|ch| ch.id.as_str()),
        _ => None,
    };
    let Some(character) = b.get_str("character").or(scoped) else {
        audit_unsupported("effect", key);
        return;
    };
    if scoped.is_some_and(|ch| ch != character) || country as usize >= world.st.n_countries {
        audit_unsupported("effect", key);
        return;
    }
    let role = b.get("country_leader").and_then(|r| r.as_block());
    let wanted = role.and_then(|r| r.get_str("ideology"));
    let own: Vec<_> = world
        .st
        .character_roles
        .get(character)
        .into_iter()
        .flatten()
        .filter(|r| wanted.is_none_or(|ideology| r.ideology == ideology))
        .collect();
    let own = if let [only] = own.as_slice() { Some((*only).clone()) } else { None };
    let Some(ideology) = wanted.map(str::to_owned).or_else(|| own.as_ref().map(|o| o.ideology.clone())) else {
        audit_unsupported("effect", key);
        return;
    };
    let group = crate::sim::leader_traits::ideology_group_of(world, &ideology);
    if !crate::game_data::PARTIES.contains(&group.as_str()) {
        audit_unsupported("effect", key);
        return;
    }
    let expiry = role.and_then(|r| r.get_str("expire")).or_else(|| b.get_str("expire"));
    let expiry = match expiry.map(crate::leader_expiry_data::date_hour).transpose() {
        Ok(expiry) => expiry,
        Err(_) => {
            audit_unsupported("effect", key);
            return;
        }
    };
    let leader = crate::game_data::LeaderInfo {
        character: character.to_owned(),
        name: own.as_ref().map_or_else(
            || {
                world
                    .people
                    .character_data
                    .by_id
                    .get(character)
                    .and_then(|&ch| world.people.character_data.characters.get(ch as usize))
                    .map_or(character, |ch| ch.name.as_str())
                    .to_owned()
            },
            |o| o.leader.name.clone(),
        ),
        id: role
            .and_then(|r| r.get("id"))
            .and_then(|x| x.as_f64())
            .map(aoww_types::cast::f64_to_i64)
            .or(own.as_ref().map(|o| o.leader.id))
            .unwrap_or(-1),
        traits: match role.and_then(|r| r.get("traits")).and_then(|x| x.as_block()) {
            Some(t) => t.items.iter().filter_map(|x| x.value.as_str().map(str::to_owned)).collect(),
            None => own.map(|o| o.leader.traits).unwrap_or_default(),
        },
    };
    let promote = b.get_str("promote_leader") == Some("yes");
    if !crate::sim::leader_traits::add_leader_role_timed(world, country, &group, &ideology, leader, promote, expiry) {
        audit_unsupported("effect", key);
    }
}

fn effect_diplomacy_leaders(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, scope, country, .. } = *ctx;
    match lk {
        "add_country_leader_role" => effect_add_country_leader_role(world, ctx),
        "promote_character" => {
            let scoped = match scope {
                Scope::Character(ch) => world.people.character_data.characters.get(ch as usize).map(|ch| ch.id.as_str()),
                _ => None,
            };
            let parsed = match (scoped, v) {
                (Some(ch), ScriptValue::Block(b)) => {
                    b.get_str("character").is_none_or(|id| id == ch).then_some((ch.to_owned(), b.get_str("ideology").map(str::to_owned)))
                }
                (Some(ch), ScriptValue::Scalar(value) | ScriptValue::OriginalScalar(value)) if value != "no" => {
                    Some((ch.to_owned(), (value != "yes").then(|| value.clone())))
                }
                (None, ScriptValue::Block(b)) => b.get_str("character").map(|ch| (ch.to_owned(), b.get_str("ideology").map(str::to_owned))),
                (None, ScriptValue::Scalar(ch) | ScriptValue::OriginalScalar(ch)) => Some((ch.clone(), None)),
                _ => None,
            };
            if !parsed.is_some_and(|(ch, ideology)| crate::sim::leader_traits::promote_leader(world, country, &ch, ideology.as_deref())) {
                audit_unsupported("effect", key);
            }
        }
        "retire_country_leader" | "kill_country_leader" => {
            if yes(v) && !crate::sim::leader_traits::retire_current_leader(world, country) {
                audit_unsupported("effect", key);
            }
        }
        "recruit_character" => {
            let (Scope::Country(owner), Some(id)) = (scope, v.as_str()) else {
                audit_unsupported("effect", key);
                return;
            };
            if crate::sim::leader_traits::recruit_existing_character(world, CountryId(owner), id).is_err() {
                audit_unsupported("effect", key);
            }
        }
        "retire_character" => {
            // `PREV = { retire_character = PREV }` (Soviet purges): the value can name the
            // character scope itself rather than a character id.
            let in_scope = match v.as_str() {
                Some("PREV") => previous_scope(world, scope),
                Some("THIS") => Some(scope),
                _ => None,
            };
            let ok = match in_scope {
                Some(Scope::Character(ch)) => {
                    world.people.character_data.characters.get(ch as usize).map(|c| c.id.clone()).is_some_and(|id| {
                        crate::sim::leader_traits::retire_character_fully(world, crate::script::character_country(world, ch), &id)
                    })
                }
                _ => v.as_str().is_some_and(|c| crate::sim::leader_traits::retire_character_fully(world, country, c)),
            };
            if !ok {
                audit_unsupported("effect", key);
            }
        }
        "create_country_leader" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let (Some(name), Some(ideology)) = (b.get_str("name"), b.get_str("ideology")) else {
                audit_unsupported("effect", key);
                return;
            };
            let expiry = match b.get_str("expire").map(crate::leader_expiry_data::date_hour).transpose() {
                Ok(expiry) => expiry,
                Err(_) => {
                    audit_unsupported("effect", key);
                    return;
                }
            };
            let group = crate::sim::leader_traits::ideology_group_of(world, ideology);
            let leader = crate::game_data::LeaderInfo {
                character: name.to_owned(),
                name: name.to_owned(),
                id: b.get("id").and_then(|x| x.as_f64()).map(aoww_types::cast::f64_to_i64).unwrap_or(-1),
                traits: b
                    .get("traits")
                    .and_then(|x| x.as_block())
                    .map(|t| t.items.iter().filter_map(|x| x.value.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default(),
            };
            if !crate::sim::leader_traits::add_leader_role_timed(world, country, &group, ideology, leader, false, expiry) {
                audit_unsupported("effect", key);
            }
        }
        _ => unreachable!("routed by `World::effect_diplomacy`"),
    }
}

fn effect_diplomacy_traits(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, country, .. } = *ctx;
    match lk {
        "add_country_leader_trait" | "remove_country_leader_trait" => {
            let name = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("trait")));
            let ideology = v.as_block().and_then(|b| b.get_str("ideology"));
            if !name.is_some_and(|n| {
                if let Scope::Character(ch) = scope {
                    crate::sim::leader_traits::change_character_political_trait(world, ch, ideology, n, key.starts_with("add"))
                } else {
                    crate::sim::leader_traits::change_leader_trait(world, country, n, key.starts_with("add"))
                }
            }) {
                audit_unsupported("effect", key);
            }
        }
        "swap_ruler_traits" | "swap_country_leader_traits" => {
            let parsed = v.as_block().and_then(|b| Some((b.get_str("remove")?, b.get_str("add")?, b.get_str("ideology"))));
            let ok = parsed.is_some_and(|(removed, added, ideology)| {
                if key == "swap_ruler_traits" {
                    crate::sim::leader_traits::swap_current_leader_traits(world, country, removed, added)
                } else if let Scope::Character(ch) = scope {
                    crate::sim::leader_traits::swap_character_leader_traits(world, ch, ideology, removed, added)
                } else {
                    false
                }
            });
            if !ok {
                audit_unsupported("effect", key);
            }
        }
        // `add_random_trait = { a b c }`: one of the listed unit leader traits the commander
        // lacks, picked by a repeatable roll of the day and the character.
        "add_random_trait" => {
            let Scope::Character(ch) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(role) = world.people.character_data.characters.get(ch as usize) else {
                return;
            };
            if role.leader.is_some() == role.navy_leader.is_some() && !script_navy_role(world, ch) {
                audit_unsupported("effect", key);
                return;
            }
            let navy = role.navy_leader.is_some();
            let options: Vec<String> =
                v.as_block().map(|b| b.values().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default();
            let open: Vec<&String> = options
                .iter()
                .filter(|t| {
                    !(if navy {
                        navy_leader_has_trait(world, ch, t)
                    } else {
                        crate::sim::character_traits::unit_leader_has_trait(world, ch, t)
                    })
                })
                .collect();
            if open.is_empty() {
                audit_unsupported("effect", key);
                return;
            }
            let roll = crate::script::stable_roll(world.day, CountryId(country), 0x7A17 ^ ch);
            let pick = aoww_types::cast::to_usize(u64::from_ne_bytes(roll.to_ne_bytes())) % open.len();
            let Some(name) = open.get(pick).cloned() else {
                return;
            };
            if !crate::sim::character_traits::change_character_trait(
                world,
                ch,
                name,
                true,
                if navy { Some("navy_leader") } else { None },
                None,
            ) {
                audit_unsupported("effect", key);
            }
        }
        "add_trait" | "remove_trait" | "add_unit_leader_trait" | "remove_unit_leader_trait" => {
            // In a country scope the block names the character: `add_trait = { character = X trait = Y slot = Z }`.
            let named = v.as_block().and_then(|b| b.get_str("character")).and_then(|id| world.people.character_data.by_id.get(id).copied());
            let ch = match (scope, named) {
                (Scope::Character(ch), _) => ch,
                (_, Some(ch)) => ch,
                _ => {
                    audit_unsupported("effect", key);
                    return;
                }
            };
            let (name, slot, ideology) = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => (Some(s.as_str()), None, None),
                ScriptValue::Block(b) => (b.get_str("trait"), b.get_str("slot"), b.get_str("ideology")),
            };
            let add = key.starts_with("add");
            let slot = slot.or_else(|| (ideology.is_none() && script_navy_role(world, ch)).then_some("navy_leader"));
            if slot.is_none()
                && ideology.is_none()
                && world.people.character_data.characters.get(ch as usize).is_some_and(|c| c.leader.is_some() && c.navy_leader.is_some())
            {
                audit_unsupported("effect", key);
                return;
            }
            if !name.is_some_and(|n| crate::sim::character_traits::change_character_trait(world, ch, n, add, slot, ideology)) {
                audit_unsupported("effect", key);
            }
        }
        "add_timed_unit_leader_trait" | "remove_timed_unit_leader_trait" => {
            // Native `add_timed_unit_leader_trait = { trait = wounded days = 90 }`.
            let named = v.as_block().and_then(|b| b.get_str("character")).and_then(|id| world.people.character_data.by_id.get(id).copied());
            let ch = match (scope, named) {
                (Scope::Character(ch), _) => ch,
                (_, Some(ch)) => ch,
                _ => {
                    audit_unsupported("effect", key);
                    return;
                }
            };
            if world.people.character_data.characters.get(ch as usize).is_some_and(|c| c.leader.is_some() && c.navy_leader.is_some()) {
                audit_unsupported("effect", key);
                return;
            }
            let (name, days) = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => (Some(s.as_str()), None),
                ScriptValue::Block(b) => (b.get_str("trait"), b.get("days")),
            };
            let hour = crate::sim::nuclear_strikes::military_hour(world);
            let done = if key.starts_with("add") {
                days.and_then(|d| script_number(world, d, root, scope))
                    .filter(|n| n.is_finite() && *n >= 0.0 && *n <= u32::MAX as f64)
                    .map(aoww_types::cast::f64_to_u32)
                    .is_some_and(|days| name.is_some_and(|n| add_timed_unit_leader_trait(world, ch, n, days, hour)))
            } else {
                name.is_some_and(|n| remove_timed_unit_leader_trait(world, ch, n))
            };
            if !done {
                audit_unsupported("effect", key);
            }
        }
        _ => unreachable!("routed by `World::effect_diplomacy`"),
    }
}

fn effect_diplomacy_factions_and_subjects(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, country, .. } = *ctx;
    match lk {
        "clear_rule" => {
            if let Some(block) = v.as_block() {
                for item in &block.items {
                    if let Some(rule) = item.key.as_deref() {
                        clear_country_rule(world, country, rule);
                    }
                }
            }
        }
        "set_rule" => {
            if let Some(block) = v.as_block() {
                for item in &block.items {
                    let value = match item.value.as_str() {
                        Some("yes") => Some(true),
                        Some("no") => Some(false),
                        _ => None,
                    };
                    let ok = item.key.as_deref().zip(value).is_some_and(|(rule, value)| set_country_rule(world, country, rule, value));
                    if !ok {
                        audit_unsupported("effect", &format!("set_rule:{}", item.key.as_deref().unwrap_or("?")));
                    }
                }
            }
        }
        "create_faction" | "create_faction_from_template" => {
            if lk == "create_faction_from_template" && !v.as_str().is_some_and(|id| world.st.faction_rule_defs.templates.contains_key(id)) {
                audit_unsupported("effect", key);
                return;
            }
            change_faction_membership(world, country, Some(country));
            note_faction_join(world, country);
            if let Some(rules) = world.diplomacy.factions.rules.get_mut(country as usize) {
                rules.clear();
            }
            if lk == "create_faction_from_template"
                && let Some(id) = v.as_str()
            {
                load_faction_template_rules(world, country, id);
            }
        }
        "add_to_faction" => {
            let leader = world.diplomacy.factions.leader.get(country as usize).copied().flatten().unwrap_or(country);
            let newly_created = world.diplomacy.factions.leader.get(country as usize).copied().flatten().is_none();
            change_faction_membership(world, country, Some(leader));
            if newly_created {
                note_faction_join(world, country);
            }
            if let Some(t) = v.as_str().and_then(|s| tag_index(world, s, root, scope)) {
                let newly_joined = world.diplomacy.factions.leader.get(t as usize).copied().flatten() != Some(leader);
                change_faction_membership(world, t, Some(leader));
                if newly_joined {
                    note_faction_join(world, t);
                }
            }
        }
        "puppet" | "set_autonomy" => {
            let block = v.as_block();
            let target = if lk == "puppet" {
                v.as_str().or_else(|| block.and_then(|b| b.get_str("target")))
            } else {
                block.and_then(|b| b.get_str("target").or_else(|| b.get_str("puppet")))
            };
            let Some(target) = target.and_then(|tag| tag_index(world, tag, root, scope)) else { return };
            let tier = if lk == "puppet" {
                "autonomy_puppet"
            } else {
                block.and_then(|b| b.get_str("autonomy_state").or_else(|| b.get_str("autonomous_state"))).unwrap_or("autonomy_puppet")
            };
            let tier = canonical_autonomy_id(tier);
            let freedom = block
                .and_then(|b| b.get("freedom_level"))
                .and_then(|value| value.as_f64())
                .or_else(|| autonomy_rank(world, &tier))
                .unwrap_or(0.0);
            let yes_no = |key: &str| match block.and_then(|b| b.get(key)) {
                None => Some(true),
                Some(v) => match v.as_str() {
                    Some("yes") => Some(true),
                    Some("no") => Some(false),
                    _ => None,
                },
            };
            let (Some(end_wars), Some(end_civil_wars)) = (yes_no("end_wars"), yes_no("end_civil_wars")) else {
                audit_unsupported("effect", key);
                return;
            };
            if !set_subject_autonomy(world, CountryId(target), CountryId(country), &tier, freedom) {
                audit_unsupported("effect", key);
            } else {
                end_subject_script_wars(world, CountryId(target), end_wars, end_civil_wars);
            }
        }
        "release" | "release_puppet" | "release_autonomy" => {
            let block = v.as_block();
            let tag = if lk == "release_autonomy" { block.and_then(|b| b.get_str("target")) } else { v.as_str() };
            let Some(target) = tag.and_then(|tag| tag_index(world, tag, root, scope)) else { return };
            if release_country(world, CountryId(country), target, lk == "release_puppet") && lk == "release_autonomy" {
                let tier = canonical_autonomy_id(block.and_then(|b| b.get_str("autonomous_state")).unwrap_or("autonomy_puppet"));
                let freedom = autonomy_rank(world, &tier).unwrap_or(0.0);
                set_subject_autonomy(world, CountryId(target), CountryId(country), &tier, freedom);
            }
        }
        "give_guarantee" | "remove_guarantee" => {
            let target =
                v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("target"))).and_then(|s| tag_index(world, s, root, scope));
            if let Some(t) = target
                && t != country
                && let Some(g) = world.diplomacy.guarantees.get_mut(country as usize)
            {
                if key == "give_guarantee" {
                    if !g.contains(&t) {
                        g.push(t);
                    }
                } else {
                    g.retain(|&x| x != t);
                }
            }
        }
        _ => unreachable!("routed by `World::effect_diplomacy`"),
    }
}
