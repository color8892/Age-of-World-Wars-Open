use crate::script::raids::script_unit;
use crate::script::tag_index;
use crate::script::technology::effect_technology_levels;
use crate::script::{ConscriptionLaw, EffectCtx, Ideology, NONE, Scope, ScriptValue, World, audit_unsupported, yes};
use crate::sim::CountryId;
use crate::sim::air_navy::add_tension_named;
use crate::sim::branch_experience::add_branch_experience;
use crate::sim::elections::hold_country_election;
use crate::sim::elections::set_election_politics;
use crate::sim::navy_role_removals::remove_only_navy_role;
use crate::sim::resource_effects::change_state_resource;
use crate::sim::sea_refuel::reconcile_sea_refuel_stock_loss;
use crate::sim::world_autonomy::add_autonomy_score;
use crate::sim::world_commands::set_conscription_law;

/// Effects: country stats, resources and technology.
pub(in crate::script) fn effect_country(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, num, country, .. } = *ctx;
    match lk {
        // Only synthetic refineries' rubber is modelled; the country keeps the raise.
        "modify_building_resources" => {
            let raise = v.as_block().and_then(|block| {
                (block.get_str("building") == Some("synthetic_refinery") && block.get_str("resource") == Some("rubber"))
                    .then(|| block.get("amount")?.as_f64())?
                    .filter(|n| n.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(n))
            });
            if let (Some(raise), Some(bonus)) = (raise, w.resources.refinery_rubber_bonus.get_mut(country as usize)) {
                *bonus = bonus.saturating_add(aoww_types::cast::f64_to_u32(raise).try_into().unwrap_or(u16::MAX));
            }
        }
        // Original state ids identify deposits; days optionally limits the change.
        "add_resource" => {
            let apply = |world: &mut World| -> Option<()> {
                let block = v.as_block()?;
                let resource = crate::sim::res::NAMES.iter().position(|r| r.eq_ignore_ascii_case(block.get_str("type").unwrap_or("")))?;
                let state = if let Some(value) = block.get("state") {
                    let id = value.as_f64()?;
                    if !id.is_finite() || id < 0.0 || id.fract() != 0.0 || id > u32::MAX as f64 {
                        return None;
                    }
                    world.st.states.iter().position(|s| s.id == aoww_types::cast::f64_to_u32(id))?
                } else {
                    match scope {
                        Scope::State(i) => i,
                        _ => return None,
                    }
                };
                let amount = block.get("amount")?.as_f64()?;
                if !amount.is_finite() || amount.fract() != 0.0 || amount < i32::MIN as f64 || amount > i32::MAX as f64 {
                    return None;
                }
                let days = match block.get("days") {
                    Some(d) => d.as_f64()?,
                    None => 0.0,
                };
                if !days.is_finite() || days < 0.0 || days.fract() != 0.0 || days > u32::MAX as f64 {
                    return None;
                }
                change_state_resource(world, state, resource, aoww_types::cast::f64_to_i32(amount), aoww_types::cast::f64_to_u32(days)).ok()
            };
            if apply(w).is_none() {
                audit_unsupported("effect", key);
            }
        }
        // World tension, in percent (`add_named_threat = { threat = 2 name = ... }`).
        "add_named_threat" | "add_threat" => {
            let t = num.or_else(|| v.as_block().and_then(|b| b.get("threat")).and_then(|x| x.as_f64()));
            if let Some(t) = t {
                let delta = aoww_types::cast::f64_to_i32(t * 10.0);
                // The game names these changes; the window shows that name.
                let label = v.as_block().and_then(|b| b.get("name")).and_then(|x| x.as_str()).unwrap_or("");
                add_tension_named(w, delta, crate::sim::TensionCause::Script, country, crate::sim::NONE, label);
                if let Some(slot) = w.countries.tension_generated.get_mut(country as usize) {
                    *slot += delta;
                }
            }
        }
        "add_political_power" => {
            if let Some(x) = num
                && let Some(p) = w.politics.political_power.get_mut(country as usize)
            {
                *p = p.saturating_add(aoww_types::cast::f64_to_i32(x * 100.0)).max(0);
            }
        }
        // Vanilla autonomy score points use AUTONOMOUS_TOTAL_SCORE as the
        // full scale; the world helper maps them to freedom_level's 0..=1.
        "add_autonomy_score" => {
            let score = num.or_else(|| v.as_block().and_then(|b| b.get("value")).and_then(ScriptValue::as_f64));
            if let Some(score) = score.filter(|score| score.is_finite()) {
                add_autonomy_score(w, CountryId(country), score);
            }
        }
        "enable_tactic" => {
            if let Some(id) = v.as_str().filter(|id| w.st.land_tactics.get(id).is_some())
                && let Some(tactics) = w.combat.tactics.enabled_tactics.get_mut(country as usize)
            {
                tactics.insert(id.to_owned());
            } else {
                audit_unsupported("effect", key);
            }
        }
        "add_command_power" => {
            if let Some(x) = num {
                let cap = crate::sim::world_country::command_power_cap(w, country as usize);
                if let Some(p) = w.experience.command_power.get_mut(country as usize) {
                    *p = p.saturating_add(aoww_types::cast::f64_to_i32(x * 100.0)).clamp(0, cap.max(*p));
                }
            }
        }
        "add_stability" => {
            if let Some(x) = num
                && let Some(p) = w.politics.stability.get_mut(country as usize)
            {
                *p = p.saturating_add(aoww_types::cast::f64_to_i32(x * 1000.0)).clamp(0, 1000);
            }
        }
        "add_war_support" => {
            if let Some(x) = num
                && let Some(p) = w.politics.war_support.get_mut(country as usize)
            {
                *p = p.saturating_add(aoww_types::cast::f64_to_i32(x * 1000.0)).clamp(0, 1000);
            }
        }
        // `add_popularity = { ideology = communism popularity = 0.25 }`: the
        // others shrink in proportion so the total stays 1.
        "add_popularity" => {
            let Some(b) = v.as_block() else { return };
            let i = b.get_str("ideology").and_then(|g| crate::game_data::PARTIES.iter().position(|&x| x == g));
            let add = b.get("popularity").and_then(|x| x.as_f64());
            if let (Some(i), Some(add)) = (i, add)
                && let Some(p) = w.politics.popularity.get_mut(country as usize)
            {
                let new = (p.get(i).copied().unwrap_or_default() + add).clamp(0.0, 1.0);
                let rest: f64 = p.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &val)| val).sum();
                for (j, slot) in p.iter_mut().enumerate() {
                    *slot = if j == i {
                        new
                    } else if rest > 0.0 {
                        *slot / rest * (1.0 - new)
                    } else {
                        (1.0 - new) / 3.0
                    };
                }
            }
        }
        "set_politics" => {
            if let Some(b) = v.as_block() {
                set_election_politics(w, CountryId(country), b);
            }
            if let Some(p) = v.as_block().and_then(|b| b.get_str("ruling_party"))
                && let Some(slot) = w.politics.ideology.get_mut(country as usize)
            {
                *slot = Ideology::parse(Some(p));
                crate::sim::leader_traits::sync_leader(w, country);
            }
        }
        "hold_election" => {
            if let Some(target) = v.as_str().and_then(|t| tag_index(w, t, root, scope)) {
                hold_country_election(w, CountryId(target));
            }
        }
        "add_manpower" => {
            if let Some(x) = num.map(aoww_types::cast::f64_to_i64)
                && let Some(slot) = w.pools.manpower.get_mut(country as usize)
            {
                *slot = slot.saturating_add(x).max(0);
            }
        }
        "add_fuel" => {
            if let Some(x) = num.map(aoww_types::cast::f64_to_i64) {
                let max_fuel = w.pools.max_fuel.get(country as usize).copied().unwrap_or_default();
                if let Some(slot) = w.pools.fuel.get_mut(country as usize) {
                    *slot = slot.saturating_add(x).clamp(0, max_fuel);
                }
            }
        }
        "add_convoys" => {
            if let Some(x) = num.map(aoww_types::cast::f64_to_i32) {
                if let Some(slot) = w.pools.convoys.get_mut(country as usize) {
                    *slot = slot.saturating_add(x).max(0);
                }
                reconcile_sea_refuel_stock_loss(
                    w,
                    CountryId(country),
                    "explicit national convoy removal: missing physical boats/cargo lost",
                );
            }
        }
        "set_conscription_law" => {
            if let Some(law) = v.as_str().and_then(ConscriptionLaw::from_id) {
                set_conscription_law(w, CountryId(country), law);
            }
        }
        "add_research_slot" => {
            if let Some(n) = v.as_str().and_then(|s| s.parse::<u8>().ok())
                && let Some(slot) = w.research.research_slots.get_mut(country as usize)
            {
                *slot = slot.saturating_add(n);
            }
        }
        "set_technology" => {
            effect_technology_levels(w, ctx);
        }
        "army_experience" => {
            if let (Some(amount), Some(experience)) =
                (num.filter(|n| n.is_finite()), w.experience.army_experience.get_mut(country as usize))
            {
                // The script value is expressed in whole XP; keep two
                // decimal places internally so small scripted values can
                // accumulate without floating-point save state.
                let delta = aoww_types::cast::f64_to_i32((amount * 100.0).round());
                *experience = experience.saturating_add(delta).clamp(0, 50_000);
            }
        }
        "navy_experience" | "air_experience" => {
            if let Some(amount) = num {
                add_branch_experience(w, CountryId(country), lk == "air_experience", amount);
            } else {
                audit_unsupported("effect", key);
            }
        }
        "add_tech_bonus" | "add_doctrine_cost_reduction" => {
            let Some(b) = v.as_block() else { return };
            let bonus = b.get("bonus").or_else(|| b.get("cost_reduction")).and_then(|x| x.as_f64()).unwrap_or(0.5);
            if let Some(pending) = w.research.research_bonuses.get_mut(country as usize) {
                let technologies = b
                    .items
                    .iter()
                    .filter(|i| i.key.as_deref() == Some("technology"))
                    .filter_map(|i| i.value.as_str().map(str::to_owned))
                    .collect();
                let categories = b
                    .items
                    .iter()
                    .filter(|i| i.key.as_deref() == Some("category"))
                    .filter_map(|i| i.value.as_str().map(str::to_owned))
                    .collect();
                pending.push(crate::sim::ResearchBonus {
                    bonus: bonus.max(0.0),
                    uses: aoww_types::cast::f64_to_u32(b.get("uses").and_then(|v| v.as_f64()).unwrap_or(1.0).max(1.0)),
                    technologies,
                    categories,
                });
            }
        }
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Effects: ideas and modifiers.
pub(in crate::script) fn effect_ideas(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state, country, .. } = *ctx;
    match lk {
        "add_ideas" | "remove_ideas" => {
            let names: Vec<String> = match v {
                ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => vec![s.clone()],
                ScriptValue::Block(b) => b.values().filter_map(|x| x.as_str()).map(str::to_owned).collect(),
            };
            if lk == "add_ideas" {
                // A law replaces the country's law of the same group.
                let st = w.st.clone();
                let law_group = |i: &str| st.idea_data.ideas.get(i).filter(|d| d.law).map(|d| d.category.clone());
                for n in names {
                    if let Some(law) = ConscriptionLaw::from_id(&n)
                        && !set_conscription_law(w, CountryId(country), law)
                    {
                        continue;
                    }
                    if w.politics.ideas.get(country as usize).is_some_and(|ideas| ideas.contains(&n)) {
                        continue;
                    }
                    if let Some(group) = law_group(&n) {
                        let replaced: Vec<String> = w
                            .politics
                            .ideas
                            .get(country as usize)
                            .map(|ideas| ideas.iter().filter(|i| law_group(i).as_ref() == Some(&group)).cloned().collect())
                            .unwrap_or_default();
                        for old in replaced {
                            crate::sim::idea_lifecycle::revoke_idea(w, country, &old);
                        }
                    }
                    crate::sim::idea_lifecycle::grant_idea(w, country, &n);
                }
            } else {
                for n in &names {
                    crate::sim::idea_lifecycle::revoke_idea(w, country, n);
                }
            }
            crate::sim::world_country::refresh_country_mods_of(w, country);
        }
        "add_dynamic_modifier" | "remove_dynamic_modifier" => {
            let mod_name = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("modifier"))).map(str::to_owned);
            let scope_override = v.as_block().and_then(|b| b.get_str("scope"));
            let target_scope = match scope_override {
                Some("FROM") => (w.event_queue.script_from != NONE).then_some(Scope::Country(w.event_queue.script_from)),
                Some("ROOT") => Some(Scope::Country(root)),
                _ => Some(scope),
            };
            if let (Some(m), Some(sc)) = (mod_name, target_scope) {
                match sc {
                    Scope::Character(ch) => crate::script::effect_dispatch::effect(
                        w,
                        key,
                        v,
                        root,
                        Scope::Country(crate::script::character_country(w, ch)),
                        previous_state,
                    ),
                    Scope::Mio(m) => crate::script::effect_dispatch::effect(
                        w,
                        key,
                        v,
                        root,
                        Scope::Country(crate::sim::mio::mio_country(w, m)),
                        previous_state,
                    ),
                    Scope::Unit(id) => {
                        if let Some(owner) = script_unit(w, id).map(|d| d.owner) {
                            crate::script::effect_dispatch::effect(w, key, v, root, Scope::Country(owner.raw()), previous_state);
                        }
                    }
                    Scope::Country(c) => {
                        if let Some(mods) = w.countries.country_dynamic_mods.get_mut(c as usize) {
                            if lk == "add_dynamic_modifier" {
                                mods.insert(m);
                            } else {
                                mods.remove(&m);
                            }
                        }
                    }
                    Scope::State(i) => {
                        if let Some(mods) = w.state_grid.state_dynamic_mods.get_mut(i) {
                            if lk == "add_dynamic_modifier" {
                                mods.insert(m);
                            } else {
                                mods.remove(&m);
                            }
                        }
                    }
                }
            }
        }
        "swap_ideas" => {
            if let Some(b) = v.as_block() {
                if let Some(rem) = b.get_str("remove_idea") {
                    crate::sim::idea_lifecycle::revoke_idea(w, country, rem);
                }
                if let Some(add) = b.get_str("add_idea") {
                    crate::sim::idea_lifecycle::grant_idea(w, country, add);
                }
                crate::sim::world_country::refresh_country_mods_of(w, country);
            }
        }
        "add_timed_idea" => {
            let idea_name = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("idea")));
            let days = v.as_block().map(|b| {
                let n = |k: &str| b.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
                n("days") + n("months") * 30.0 + n("years") * 365.0
            });
            match (idea_name, days) {
                (Some(id), Some(days)) if days.is_finite() && days > 0.0 && days < 1.0e6 => {
                    crate::sim::idea_lifecycle::add_timed_idea_for(w, country, id, aoww_types::cast::f64_to_u32(days))
                }
                _ => audit_unsupported("effect", key),
            }
        }
        _ => unreachable!("routed by `World::effect`"),
    }
}

/// Technology sharing groups (country scope only, as the game documents): joining, leaving and
/// `modify_tech_sharing_bonus`. An undefined group or another scope changes nothing.
pub(in crate::script) fn effect_tech_sharing(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, scope, .. } = *ctx;
    let Scope::Country(c) = scope else {
        audit_unsupported("effect", key);
        return;
    };
    let ok = match lk {
        "add_to_tech_sharing_group" => v.as_str().is_some_and(|id| crate::sim::tech_sharing::join_tech_sharing_group(w, c, id)),
        "remove_from_tech_sharing_group" => v.as_str().is_some_and(|id| crate::sim::tech_sharing::leave_tech_sharing_group(w, c, id)),
        _ => v.as_block().is_some_and(|b| {
            b.items.iter().all(|i| matches!(i.key.as_deref(), Some("id" | "bonus")))
                && b.get_str("id")
                    .zip(b.get("bonus").and_then(|x| x.as_f64()))
                    .is_some_and(|(id, bonus)| crate::sim::tech_sharing::modify_tech_sharing_bonus(w, c, id, bonus))
        }),
    };
    if !ok {
        audit_unsupported("effect", key);
    }
}

/// `promote_leader = yes` (corps commander to field marshal), `demote_leader = yes` and
/// `remove_unit_leader_role = yes`, in a character's scope.
pub(in crate::script) fn effect_leader_role(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, scope, .. } = *ctx;
    let role = match lk {
        "promote_leader" => 2,
        "demote_leader" => 1,
        _ => 0,
    };
    let ok = matches!(scope, Scope::Character(ch) if yes(v) && {
        if role == 0 {
            match w.people.character_data.characters.get(ch as usize).map(|c|(c.leader.is_some(),c.navy_leader.is_some())) {
                Some((false,true)) => remove_only_navy_role(w, ch),
                // Preserve the preexisting Army path for dual roles.
                // Native dual priority remains unknown; this batch adds
                // only the proven navy-only case.
                Some((true,_)) => crate::sim::leaders::set_leader_role(w, ch,0),
                _ => false,
            }
        } else {crate::sim::leaders::set_leader_role(w, ch,role)}
    });
    if !ok {
        audit_unsupported("effect", key);
    }
}

/// `add_province_modifier = { static_modifiers = { name } province = { id = N id = M } }` and
/// `remove_province_modifier` (`province = N` also).
pub(in crate::script) fn effect_province_modifier(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, .. } = *ctx;
    let add = lk == "add_province_modifier";
    let parsed = v.as_block().and_then(|b| {
        let names: Vec<String> = b.get("static_modifiers")?.as_block()?.values().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        let province = b.get("province")?;
        let ids: Vec<u32> = match province.as_block() {
            Some(p) => p.items.iter().filter(|i| i.key.as_deref() == Some("id")).filter_map(|i| i.value.as_str()?.parse().ok()).collect(),
            None => vec![province.as_str()?.parse().ok()?],
        };
        (!names.is_empty() && !ids.is_empty()).then_some((names, ids))
    });
    let Some((names, ids)) = parsed else {
        audit_unsupported("effect", key);
        return;
    };
    let mut ok = true;
    for p in ids {
        for name in &names {
            // Adding one that is there, or removing one that is not, changes nothing and is fine.
            let known = w.st.intel_data.static_modifiers.contains_key(name) && (p as usize) < w.controller.len();
            ok &= known;
            crate::sim::leaders::change_province_modifier(w, p, name, add);
        }
    }
    if !ok {
        audit_unsupported("effect", key);
    }
}

pub(in crate::script) use super::country_military_forces::*;
