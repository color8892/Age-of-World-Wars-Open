use crate::script::conditions::completed_focus;
use crate::script::is_tag;
use crate::script::occupation_thresholds::occupation_callback_active;
use crate::script::shares_border;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::script::{ConditionResult, Ideology, Op, Scope, ScriptValue, World, canonical_autonomy_id, cmp, wargoal_effect_args, yes};
use crate::sim::CountryId;
use crate::sim::border_war::border_war_between;
use crate::sim::border_war::country_has_border_war;
use crate::sim::border_war::has_border_war_with;
use crate::sim::border_war::state_has_border_war;
use crate::sim::civil_war::original_tag_of;
use crate::sim::exile::is_exile_host;
use crate::sim::lend_lease::game_rule;
use crate::sim::licenses::is_licensing_any_to;
use crate::sim::licenses::is_licensing_to;
use crate::sim::market::has_market_access_with;
use crate::sim::opinion_modifiers::diplomatic_opinion_milli;
use crate::sim::opinion_modifiers::has_script_opinion_modifier;
use crate::sim::relation_modifiers::has_relation_modifier;
use crate::sim::tech_sharing::in_tech_sharing_group;
use crate::sim::world_autonomy::autonomy_rank;
use crate::sim::world_autonomy::is_faction_leader;
use crate::sim::world_autonomy::is_in_faction;
use crate::sim::world_autonomy::is_puppet_of;
use crate::sim::world_technology::has_tech;

#[path = "relations_vars/flags.rs"]
mod flags;
#[path = "relations_vars/scopes.rs"]
mod scopes;

pub(in crate::script) use flags::condition_variables_and_flags;
pub(in crate::script) use scopes::condition_scope_changes_and_characters;

/// `condition`'s arms for country relations: tags, wars, subjects, factions, access; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_country_relations(
    world: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    let num = || v.as_f64();
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(world, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    match (lk, scope) {
        // Country scope.
        // A declared alias with no active target denotes no country. Missing
        // dynamic references still remain unknown, as in country-scope blocks.
        ("tag", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| t == c).or_else(|| v.as_str().filter(|s| is_tag(world, s)).map(|_| false)))
        }
        // `original_tag` counts a dynamic country as the country it stands
        // for (`World::original_tag_of`); a normal country is its own.
        ("original_tag" | "original_tag_to_check", Scope::Country(c)) => ConditionResult::Handled(
            tag(v)
                .map(|t| original_tag_of(world, t) == original_tag_of(world, c))
                .or_else(|| v.as_str().filter(|s| is_tag(world, s)).map(|_| false)),
        ),
        ("has_government", Scope::Country(c)) => ConditionResult::Handled(v.as_str().and_then(|g| {
            if crate::game_data::PARTIES.contains(&g) {
                Some(world.politics.ideology.get(c as usize).is_some_and(|&ideo| Ideology::parse(Some(g)) == ideo))
            } else {
                tag_index(world, g, root, scope)
                    .map(|other| world.politics.ideology.get(other as usize) == world.politics.ideology.get(c as usize))
            }
        })),
        // Party popularity: `communism > 0.35`.
        (k, Scope::Country(c)) if let Some(i) = crate::game_data::PARTIES.iter().position(|&x| x == k) => ConditionResult::Handled(
            num().map(|t| cmp(world.politics.popularity.get(c as usize).and_then(|p| p.get(i)).copied().unwrap_or_default(), op, t)),
        ),
        ("has_completed_focus", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|id| completed_focus(world, c, id))),
        ("has_tech", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|tech| has_tech(world, c, tech))),
        ("has_template", Scope::Country(c)) => ConditionResult::Handled(
            v.as_str().map(|name| world.training_state.templates.get(c as usize).is_some_and(|ts| ts.iter().any(|t| t.name == name))),
        ),
        ("has_war", Scope::Country(c)) => ConditionResult::Handled(wanted(world.wars.any(c))),
        ("has_war_with", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| world.wars.at_war(c, t))),
        ("has_war_with_wargoal_against", Scope::Country(c)) => ConditionResult::handled(|| {
            let (target, kind) = if let Some(target) = v.as_str() {
                (target, None)
            } else {
                let b = block()?;
                if b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("target" | "type"))) {
                    return None;
                }
                wargoal_effect_args(v)?
            };
            let target = tag_index(world, target, root, scope)?;
            crate::sim::war_goal_origins::has_war_with_wargoal_origin(world, CountryId(c), target, kind)
        }),
        ("has_offensive_war_with" | "has_defensive_war_with", Scope::Country(c)) => ConditionResult::handled(|| {
            let t = v.as_str().or_else(|| block().and_then(|b| b.get_str("target"))).and_then(|s| tag_index(world, s, root, scope))?;
            if !world.wars.at_war(c, t) {
                return Some(false);
            }
            // A war relation without a declaration record has no reliable side.
            world
                .war
                .war_log
                .iter()
                .find(|r| (r.a == c && r.b == t) || (r.a == t && r.b == c))
                .map(|r| if lk == "has_offensive_war_with" { r.a == c } else { r.b == c })
        }),
        ("has_offensive_war" | "has_defensive_war", Scope::Country(c)) => ConditionResult::handled(|| {
            if !world.wars.any(c) {
                return wanted(false);
            }
            let offensive = lk == "has_offensive_war";
            if world.war.war_log.iter().any(|r| world.wars.at_war(r.a, r.b) && if offensive { r.a == c } else { r.b == c }) {
                return wanted(true);
            }
            if world.wars.enemies(c).all(|enemy| world.war.war_log.iter().any(|r| (r.a == c && r.b == enemy) || (r.a == enemy && r.b == c)))
            {
                wanted(false)
            } else {
                None
            }
        }),
        ("has_wargoal_against", Scope::Country(c)) => ConditionResult::handled(|| {
            if op != Op::Eq {
                return None;
            }
            let (target, kind) = if let Some(target) = v.as_str() {
                (target, None)
            } else {
                if block()?.items.iter().any(|i| !matches!(i.key.as_deref(), Some("target" | "type"))) {
                    return None;
                }
                wargoal_effect_args(v)?
            };
            crate::sim::wargoals::usable_wargoal_kind_answer(world, CountryId(c), tag_index(world, target, root, scope)?, kind)
        }),
        ("is_justifying_wargoal_against", Scope::Country(c)) => ConditionResult::handled(|| {
            let t = v.as_str().or_else(|| block().and_then(|b| b.get_str("target"))).and_then(|s| tag_index(world, s, root, scope))?;
            Some(world.statecraft.war_goals.justifying.get(c as usize).copied().flatten().is_some_and(|(target, _)| target == t))
        }),
        ("is_in_faction", Scope::Country(c)) => ConditionResult::Handled(wanted(is_in_faction(world, c))),
        ("is_faction_leader", Scope::Country(c)) => ConditionResult::Handled(wanted(is_faction_leader(world, c))),
        ("is_puppet" | "is_subject", Scope::Country(c)) => {
            ConditionResult::Handled(wanted(crate::sim::world_autonomy::is_puppet(world, c)))
        }
        ("has_autonomy_state", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|requested| {
            let requested = canonical_autonomy_id(requested);
            world.diplomacy.subjects.autonomy_state.get(c as usize).is_some_and(|state| state == &requested)
        })),
        ("compare_autonomy_state", Scope::Country(c)) => ConditionResult::handled(|| {
            let current = world.diplomacy.subjects.autonomy_state.get(c as usize)?;
            let current_rank = autonomy_rank(world, current)?;
            let requested_rank = autonomy_rank(world, v.as_str()?)?;
            Some(cmp(current_rank, op, requested_rank))
        }),
        ("has_subject", Scope::Country(c)) => ConditionResult::Handled(wanted(world.diplomacy.subjects.overlord.contains(&Some(c)))),
        ("num_subjects", Scope::Country(c)) => ConditionResult::Handled({
            let count = (0..aoww_types::cast::to_u16(world.st.n_countries))
                .filter(|&other| {
                    world.alive.get(other as usize).copied().unwrap_or(false)
                        && world.diplomacy.subjects.overlord.get(other as usize).copied().flatten() == Some(c)
                })
                .count() as f64;
            num().map(|x| cmp(count, op, x))
        }),
        ("has_opinion", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            if !b.items.iter().all(|i| matches!(i.key.as_deref(), Some("target" | "value"))) {
                return None;
            }
            let target = tag_index(world, b.get_str("target")?, root, scope)?;
            let value = b.items.iter().find(|i| i.key.as_deref() == Some("value"))?;
            let threshold = script_number(world, &value.value, root, scope)?;
            threshold.is_finite().then_some(())?;
            diplomatic_opinion_milli(world, c, target).map(|n| cmp(n as f64 / 1000.0, value.op, threshold))
        }),
        ("has_relation_modifier", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v
                .as_block()
                .filter(|b| b.items.len() == 2 && b.items.iter().all(|i| matches!(i.key.as_deref(), Some("target" | "modifier"))))?;
            let target = tag_index(world, b.get_str("target")?, root, scope)?;
            has_relation_modifier(world, CountryId(c), target, b.get_str("modifier")?)
        }),
        ("has_opinion_modifier", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let target = tag_index(world, b.get_str("target")?, root, scope)?;
            let id = b.get_str("modifier")?;
            if !matches!(world.st.opinion_data.get(id), Some(Some(_))) {
                return None;
            }
            Some(has_script_opinion_modifier(world, c, target, id))
        }),
        ("has_elections", Scope::Country(c)) => {
            ConditionResult::Handled(wanted(world.countries.elections.get(c as usize).is_some_and(|e| e.allowed)))
        }
        // "Has access to that country": it granted access (a diplomatic
        // request), or shares a faction or an overlord link with it.
        ("has_military_access_to", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| {
            world.diplomacy.military_access.contains(&(t, c))
                || crate::sim::world_autonomy::same_faction(world, c, t)
                || is_puppet_of(world, c, t)
                || is_puppet_of(world, t, c)
        })),
        ("gives_military_access_to", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| {
            world.diplomacy.military_access.contains(&(c, t))
                || crate::sim::world_autonomy::same_faction(world, c, t)
                || is_puppet_of(world, c, t)
                || is_puppet_of(world, t, c)
        })),
        ("is_government_in_exile", Scope::Country(c)) => {
            ConditionResult::Handled(wanted(crate::sim::exile::exile_host(world, c).is_some()))
        }
        ("is_exile_host", Scope::Country(c)) => ConditionResult::Handled(wanted(is_exile_host(world, c))),
        // `is_hosting_exile = FRA`: this country hosts that government in exile.
        ("is_hosting_exile", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| crate::sim::exile::exile_host(world, t) == Some(c)))
        }
        // `has_attache_from = TAG`: this country hosts a military attaché from that country.
        ("has_attache_from", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| crate::sim::attache::has_attache_from(world, CountryId(c), CountryId(t))))
        }
        // `is_lend_leasing = TAG`: this country has a lend-lease running to that country.
        ("is_lend_leasing", Scope::Country(c)) => ConditionResult::Handled(
            tag(v).map(|t| crate::sim::lend_lease::is_lend_leasing(world, aoww_types::CountryId(c), aoww_types::CountryId(t))),
        ),
        // Production licenses this country grants.
        ("is_licensing_any_to", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| is_licensing_any_to(world, c, t))),
        ("is_licensing_to", Scope::Country(c)) => ConditionResult::handled(|| {
            v.as_block().and_then(|b| {
                let t = tag_index(world, b.get_str("target")?, root, scope)?;
                let equipment = b.get("equipment").and_then(|e| e.as_block()).and_then(|e| e.get_str("type"));
                Some(is_licensing_to(world, c, t, b.get_str("archetype"), equipment))
            })
        }),
        // Legitimacy 0..100; a country that is not in exile has none (0).
        ("has_legitimacy", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(crate::sim::exile::legitimacy(world, c), op, x)))
        }
        ("has_war_with_major", Scope::Country(c)) => {
            ConditionResult::Handled(wanted(world.wars.enemies(c).any(|e| world.st.major.get(e as usize).copied().unwrap_or(false))))
        }
        ("has_guaranteed", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| world.diplomacy.guarantees.get(c as usize).is_some_and(|g| g.contains(&t))))
        }
        ("is_guaranteed_by", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| world.diplomacy.guarantees.get(t as usize).is_some_and(|g| g.contains(&c))))
        }
        ("has_non_aggression_pact_with", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|target| crate::diplomacy::non_aggression_until(world, c, target).is_some()))
        }
        // The equipment market (docs/economy-supply.md#market).
        ("is_embargoed_by", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| crate::sim::market::is_embargoed_by(world, c, t)))
        }
        ("has_market_access_with", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| has_market_access_with(world, c, t))),
        ("has_border_war_with", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| has_border_war_with(world, c, t))),
        ("has_border_war_with", Scope::State(s)) => ConditionResult::Handled(tag(v).map(|t| {
            world.war.conflicts.border_wars.iter().any(|w| {
                (w.attacker.state as usize == s && w.defender.country == t) || (w.defender.state as usize == s && w.attacker.country == t)
            })
        })),
        ("has_border_war", Scope::Country(c)) => ConditionResult::Handled(wanted(country_has_border_war(world, c))),
        ("has_border_war", Scope::State(s)) => ConditionResult::Handled(wanted(state_has_border_war(world, aoww_types::cast::to_u32(s)))),
        ("has_border_war_between", _) => ConditionResult::handled(|| {
            v.as_block().and_then(|b| {
                let state = |k: &str| {
                    script_number(world, b.get(k)?, root, scope)
                        .and_then(|x| crate::script::state_by_id(world, aoww_types::cast::f64_to_u32(x)))
                };
                Some(
                    border_war_between(world, aoww_types::cast::to_u32(state("attacker")?), aoww_types::cast::to_u32(state("defender")?))
                        .is_some(),
                )
            })
        }),
        ("has_design_based_on", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|target| {
            world.equipment.equipment_designs.get(c as usize).is_some_and(|designs| {
                designs.iter().any(|d| {
                    !d.retired
                        && d.ready
                        && (d.plan.equipment == target || world.st.equipment.archetype_of(&d.plan.equipment) == Some(target))
                })
            }) || world.naval.designs.get(c as usize).is_some_and(|designs| {
                designs.iter().any(|d| !d.retired && (d.hull == target || world.st.naval_catalog.archetype_of(&d.hull) == Some(target)))
            }) || world.naval.historical_designs.get(c as usize).is_some_and(|designs| {
                designs
                    .iter()
                    .any(|d| !d.retired && !d.pending && (d.hull == target || world.st.naval_catalog.archetype_of(&d.hull) == Some(target)))
            })
        })),
        // Game rules answer from their setting (the default unless the player changed it),
        // the country AI behaviour rules included; an undefined rule is false.
        ("has_game_rule", _) => ConditionResult::Handled(v.as_block().map(|b| {
            let rule = b.get_str("rule").unwrap_or("");
            game_rule(world, rule) == b.get_str("option")
        })),
        ("has_shine_effect_on_focus", _) => ConditionResult::Handled(Some(false)),
        ("capital_scope" | "this.capital_scope" | "from.capital_scope" | "root.capital_scope", _) => ConditionResult::handled(|| {
            let country = match lk {
                "capital_scope" => match scope {
                    Scope::Country(c) => c,
                    _ => return None,
                },
                "this.capital_scope" => tag_index(world, "THIS", root, scope)?,
                "root.capital_scope" => root,
                _ if crate::script::current_from_state(world).is_some() => return None,
                _ => tag_index(world, "FROM", root, scope)?,
            };
            let cap = world.capital.get(country as usize).copied().filter(|&p| p != u32::MAX)?;
            let i = crate::sim::world_map_state::state_of_province(world, cap.raw())?;
            crate::script::conditions::all(world, block()?, root, Scope::State(i))
        }),
        // A government in exile that capitulated (no land of its own) has capitulated too.
        ("has_capitulated", Scope::Country(c)) => ConditionResult::Handled(wanted(
            !world.alive.get(c as usize).copied().unwrap_or(false) || crate::sim::exile::exile_capitulated(world, c),
        )),
        ("is_in_faction_with", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).map(|t| crate::sim::world_autonomy::same_faction(world, c, t)))
        }
        // `has_core_occupation_modifier = { occupied_country_tag = ITA modifier = compliance_80 }`:
        // Mounted World membership is authoritative. Until the scheduler
        // initializes that book, ordinary callers retain the explicitly
        // named legacy projection. Dedicated callbacks never use it.
        ("has_core_occupation_modifier", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = block()?;
            let occupied = b.get_str("occupied_country_tag").and_then(|t| tag_index(world, t, root, scope))?;
            let id = b.get_str("modifier")?;
            if world.occupation.occupation_runtime.groups.is_some() || occupation_callback_active(world) {
                // Dedicated threshold callbacks must observe the entire
                // World-owned membership or Unknown, never a stateless
                // approximation built from the current compliance value.
                return crate::sim::occupation_world_runtime::core_occupation_active(world, c, occupied, id);
            }
            crate::sim::occupation_world_runtime::legacy_core_occupation_projection(world, c, occupied, id)
        }),
        // Group ids keep their case; an undefined group has no members.
        ("is_in_tech_sharing_group", Scope::Country(c)) => {
            ConditionResult::Handled(v.as_str().map(|id| in_tech_sharing_group(world, c, id)))
        }
        ("is_puppet_of" | "is_subject_of", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| is_puppet_of(world, c, t))),
        ("is_ally_with", Scope::Country(c)) => ConditionResult::Handled(
            tag(v).map(|t| crate::sim::world_autonomy::same_faction(world, c, t) || is_puppet_of(world, c, t) || is_puppet_of(world, t, c)),
        ),
        ("is_neighbor_of", Scope::Country(c)) => ConditionResult::Handled(tag(v).map(|t| shares_border(world, c, t))),
        ("amount_research_slots", Scope::Country(c)) => ConditionResult::Handled(
            num().map(|x| cmp(world.research.research_slots.get(c as usize).copied().unwrap_or_default() as f64, op, x)),
        ),
        ("has_character", Scope::Country(c)) => ConditionResult::Handled(
            v.as_str()
                .map(|id| world.people.characters.get(c as usize).is_some_and(|chars| chars.iter().any(|ch| ch.eq_ignore_ascii_case(id)))),
        ),
        ("has_country_leader", Scope::Country(c)) => ConditionResult::Handled({
            let leader = world.people.country_leaders.get(c as usize).and_then(|l| l.as_ref());
            if let Some(b) = block() {
                let mut ok = true;
                if let Some(ch) = b.get_str("character") {
                    ok = ok && leader.is_some_and(|l| l.character == ch);
                }
                if let Some(name) = b.get_str("name") {
                    ok = ok && leader.is_some_and(|l| l.name == name);
                }
                if let Some(id) = b.get_str("id").and_then(|s| s.parse::<i64>().ok()) {
                    ok = ok && leader.is_some_and(|l| l.id == id);
                }
                Some(ok)
            } else {
                v.as_str().map(|s| leader.is_some_and(|l| l.character == s || l.name == s))
            }
        }),
        ("has_country_leader_ideology", Scope::Country(c)) => ConditionResult::Handled(
            v.as_str().map(|ideo| world.politics.ideology.get(c as usize).is_some_and(|&i| Ideology::parse(Some(ideo)) == i)),
        ),
        ("has_country_leader_with_trait", Scope::Country(c)) => ConditionResult::Handled({
            let leader = world.people.country_leaders.get(c as usize).and_then(|l| l.as_ref());
            v.as_str().map(|tr| leader.is_some_and(|l| l.traits.iter().any(|t| t == tr)))
        }),
        ("fighting_army_strength_ratio" | "strength_ratio", Scope::Country(c)) => ConditionResult::handled(|| {
            if let Some(b) = block() {
                let other = b.get_str("tag").and_then(|t| tag_index(world, t, root, scope))?;
                let (mut my_power, mut other_power) = (0_i32, 0_i32);
                for d in &world.divisions {
                    if d.owner == c {
                        my_power += d.combat_power();
                    }
                    if d.owner == other {
                        other_power += d.combat_power();
                    }
                }
                let ratio = if other_power <= 0 { 999.0 } else { my_power as f64 / other_power as f64 };
                for item in &b.items {
                    if item.key.as_deref() == Some("ratio") {
                        let target = item.value.as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(1.0);
                        return Some(cmp(ratio, item.op, target));
                    }
                }
                Some(ratio >= 1.0)
            } else {
                None
            }
        }),
        _ => ConditionResult::Unhandled,
    }
}
