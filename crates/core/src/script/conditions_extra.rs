//! More trigger keywords: subject loops, focus tree, country rules, faction and army counts,
//! resistance, island states and what a character is. Tried last by `World::condition`, so a
//! keyword another method already answers keeps its answer. See docs/scripting.md.
use super::{ConditionResult, Op, Scope, ScriptValue, World, cmp, continent_id, yes};
use crate::script::conditions::condition;
use crate::script::effects_extra::event_target_scope;
use crate::script::navy_leaders::script_navy_quantifier;
use crate::script::navy_leaders::script_navy_role;
use crate::script::tag_index;
use crate::sim::CountryId;
use crate::sim::leaders::leader_level;
use crate::sim::navy_leader_progress::navy_leader_level;
use crate::sim::world_autonomy::is_in_faction;
use crate::sim::world_country::political_power_daily;

pub(crate) fn eval_tech_allow(w: &World, allow: &crate::pdx::Script, root: u16, country: CountryId) -> Option<bool> {
    crate::script::conditions::all(w, allow, root, Scope::Country(country.raw()))
}

pub(super) fn condition_extra(w: &World, _key: &str, lk: &str, op: Op, v: &ScriptValue, _root: u16, scope: Scope) -> ConditionResult {
    if let res @ ConditionResult::Handled(_) = condition_extra_diplomacy_and_tech(w, lk, op, v, _root, scope) {
        return res;
    }
    if let res @ ConditionResult::Handled(_) = condition_extra_characters(w, lk, op, v, _root, scope) {
        return res;
    }
    if let res @ ConditionResult::Handled(_) = condition_extra_states(w, lk, op, v, _root, scope) {
        return res;
    }
    condition_extra_economy_and_counts(w, lk, op, v, _root, scope)
}

fn condition_extra_diplomacy_and_tech(world: &World, lk: &str, op: Op, v: &ScriptValue, _root: u16, scope: Scope) -> ConditionResult {
    let num = || v.as_f64();
    match (lk, scope) {
        ("has_faction_rule", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|id| {
            world.diplomacy.factions.leader.get(c as usize).copied().flatten().is_some_and(|leader| {
                world.diplomacy.factions.rules.get(leader as usize).is_some_and(|rules| rules.iter().any(|r| r == id))
            })
        })),
        ("has_offensive_war_without_friend", Scope::Country(c)) => ConditionResult::handled(|| {
            let ally = tag_index(world, v.as_str()?, _root, scope)?;
            Some(world.war.war_log.iter().any(|war| war.a == c && world.wars.at_war(c, war.b) && !world.wars.at_war(ally, war.b)))
        }),
        // The subjects of the country: those whose overlord it is.
        ("any_subject_country" | "all_subject_country", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let any = lk.starts_with("any");
            let mut unknown = false;
            for s in 0..aoww_types::cast::to_u16(world.st.n_countries) {
                if !world.alive.get(s as usize).copied().unwrap_or(false)
                    || world.diplomacy.subjects.overlord.get(s as usize).copied().flatten() != Some(c)
                {
                    continue;
                }
                match crate::script::conditions::all(world, b, _root, Scope::Country(s)) {
                    Some(true) if any => return Some(true),
                    Some(false) if !any => return Some(false),
                    None => unknown = true,
                    _ => {}
                }
            }
            if unknown { None } else { Some(!any) }
        }),
        ("is_researching_technology", Scope::Country(c)) => ConditionResult::handled(|| {
            let tech = world.st.tech.index(v.as_str()?)?;
            Some(world.research.current_research.get(c as usize).is_some_and(|row| row.iter().flatten().any(|r| r.0 == tech)))
        }),
        ("has_truce_with", Scope::Country(c)) => ConditionResult::handled(|| {
            let t = tag_index(world, v.as_str()?, _root, scope)?;
            Some(crate::sim::peace::lifecycle::has_truce(world, c, t))
        }),
        // `can_research = tech`: not researched, not shut out by an alternative, prerequisites done, and allow holds.
        ("can_research", Scope::Country(c)) => ConditionResult::handled(|| {
            let idx = world.st.tech.index(v.as_str()?)?;
            match crate::sim::research_eligibility::research_eligibility_in_scope(world, _root, CountryId(c), idx) {
                crate::sim::ResearchEligibility::Allowed => Some(true),
                crate::sim::ResearchEligibility::AlreadyResearched
                | crate::sim::ResearchEligibility::PrerequisiteMissing
                | crate::sim::ResearchEligibility::XorBlocked
                | crate::sim::ResearchEligibility::AllowDenied => Some(false),
                crate::sim::ResearchEligibility::AllowUnknown | crate::sim::ResearchEligibility::Invalid => None,
            }
        }),
        ("has_event_target" | "has_global_event_target", _) => {
            ConditionResult::Handled(v.as_str().map(|name| event_target_scope(world, name).is_some()))
        }
        ("has_focus_tree", Scope::Country(c)) => ConditionResult::handled(|| {
            let wanted = v.as_str()?;
            Some(
                world
                    .focus
                    .tree
                    .get(c as usize)
                    .copied()
                    .flatten()
                    .is_some_and(|t| world.st.focus.trees.get(t).is_some_and(|tr| tr.id == wanted)),
            )
        }),
        // `has_rule = can_join_factions`: the rule is in force. A rule nobody gave a value is not
        // a restriction: the `can_` rules hold, `can_not_declare_war` does not.
        ("has_rule", Scope::Country(c)) => ConditionResult::handled(|| {
            let rule = v.as_str()?;
            if !["can_create_factions", "can_join_factions", "can_not_declare_war", "can_use_kamikaze_pilots"].contains(&rule) {
                return None;
            }
            let default = !matches!(rule, "can_not_declare_war" | "can_use_kamikaze_pilots");
            Some(crate::sim::rules::country_rule(world, c, rule).unwrap_or(default))
        }),
        ("num_faction_members", Scope::Country(c)) => ConditionResult::Handled(num().map(|n| {
            let members = (0..aoww_types::cast::to_u16(world.st.n_countries))
                .filter(|&x| {
                    world.alive.get(x as usize).copied().unwrap_or(false)
                        && is_in_faction(world, c)
                        && crate::sim::world_autonomy::same_faction(world, c, x)
                })
                .count();
            cmp(members as f64, op, n)
        })),
        ("num_researched_technologies", Scope::Country(c)) => ConditionResult::Handled(num().map(|n| {
            let count = world.research.researched.get(c as usize).map_or(0, |row| row.iter().filter(|&&r| r).count());
            cmp(count as f64, op, n)
        })),
        _ => ConditionResult::Unhandled,
    }
}

fn condition_extra_characters(world: &World, lk: &str, op: Op, v: &ScriptValue, _root: u16, scope: Scope) -> ConditionResult {
    let num = || v.as_f64();
    match (lk, scope) {
        // A unit leader's overall skill level.
        ("skill", Scope::Character(ch)) => ConditionResult::handled(|| {
            let c = world.people.character_data.characters.get(ch as usize)?;
            let level = match (c.leader.is_some(), c.navy_leader.is_some()) {
                (true, false) => leader_level(world, ch),
                (false, true) => navy_leader_level(world, ch)?,
                (true, true) if script_navy_role(world, ch) => navy_leader_level(world, ch)?,
                _ => return None,
            };
            num().map(|n| cmp(level as f64, op, n))
        }),
        // The country's unit leaders (or all its characters) that meet the block.
        ("any_navy_leader" | "all_navy_leader" | "any_unit_leader", Scope::Country(c)) => {
            ConditionResult::handled(|| script_navy_quantifier(world, lk, v.as_block()?, _root, CountryId(c)))
        }
        ("any_army_leader" | "any_character", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let data = &*world.people.character_data;
            let mut unknown = false;
            for id in world.people.characters.get(c as usize).into_iter().flatten() {
                let Some(&ch) = data.by_id.get(id) else { continue };
                if lk != "any_character" && data.characters.get(ch as usize).is_none_or(|c| c.leader.is_none()) {
                    continue;
                }
                match crate::script::conditions::all(world, b, _root, Scope::Character(ch)) {
                    Some(true) => return Some(true),
                    None => unknown = true,
                    Some(false) => {}
                }
            }
            if unknown { None } else { Some(false) }
        }),
        // Leads an army (not an army group).
        ("is_leading_army", Scope::Character(ch)) => {
            ConditionResult::Handled(Some(world.army_command.armies.iter().any(|a| a.general == Some(ch)) == yes(v)))
        }
        // The country leader role's ideology group (`has_ideology_group = communism`).
        ("has_ideology_group", Scope::Character(ch)) => ConditionResult::handled(|| {
            let group = v.as_str()?;
            let country = crate::script::character_country(world, ch);
            let id = &world.people.character_data.characters.get(ch as usize)?.id;
            Some(
                world
                    .people
                    .leader_roster
                    .get(country as usize)
                    .is_some_and(|r| r.iter().any(|e| &e.leader.character == id && e.group == group)),
            )
        }),
        ("agency_upgrade_number", Scope::Country(c)) => ConditionResult::handled(|| {
            let n: u32 =
                world.people.agency.get(c as usize).and_then(Option::as_ref).map_or(0, |a| a.upgrades.iter().map(|&(_, l)| l as u32).sum());
            Some(cmp(n as f64, op, v.as_f64()?))
        }),
        // Every operative of the agency, captured ones included (they stay this country's).
        ("num_of_operatives", Scope::Country(c)) => ConditionResult::handled(|| {
            let n = world.people.agency.get(c as usize).and_then(Option::as_ref).map_or(0, |a| a.operatives.len());
            Some(cmp(n as f64, op, v.as_f64()?))
        }),
        // Office definitions are separate from recruitment and fleet assignment.
        ("is_army_leader", Scope::Character(ch)) => ConditionResult::Handled(Some(
            world.people.character_data.characters.get(ch as usize).is_some_and(|c| c.leader.is_some()) == yes(v),
        )),
        ("is_navy_leader", Scope::Character(ch)) => ConditionResult::Handled(
            v.as_str()
                .filter(|s| ["yes", "no"].contains(s))
                .map(|s| world.people.character_data.characters.get(ch as usize).is_some_and(|c| c.navy_leader.is_some()) == (s == "yes")),
        ),
        ("is_advisor", Scope::Character(ch)) => ConditionResult::Handled(Some(
            world.people.character_data.characters.get(ch as usize).is_some_and(|c| !c.advisors.is_empty()) == yes(v),
        )),
        // `not_already_hired_except_as = slot`: any advisor office they hold is that slot's.
        ("not_already_hired_except_as", Scope::Character(ch)) => ConditionResult::Handled(v.as_str().map(|slot| {
            let country = crate::script::character_country(world, ch);
            let data = &*world.people.character_data;
            world.politics.ideas.get(country as usize).into_iter().flatten().all(|token| {
                data.by_token.get(token).is_none_or(|&(person, role)| {
                    let held = data.characters.get(person as usize).and_then(|c| c.advisors.get(role as usize));
                    person != ch || held.is_some_and(|a| a.slot == slot)
                })
            })
        })),
        ("is_hired_as_advisor", Scope::Character(ch)) => ConditionResult::Handled({
            let country = crate::script::character_country(world, ch);
            let data = &*world.people.character_data;
            let hired = world
                .politics
                .ideas
                .get(country as usize)
                .is_some_and(|ideas| ideas.iter().any(|token| data.by_token.get(token).is_some_and(|&(c, _)| c == ch)));
            Some(hired == yes(v))
        }),
        _ => ConditionResult::Unhandled,
    }
}

fn condition_extra_states(world: &World, lk: &str, _op: Op, v: &ScriptValue, _root: u16, scope: Scope) -> ConditionResult {
    let num = || v.as_f64();
    match (lk, scope) {
        // A state's resistance and its target, in percent.
        ("resistance", Scope::State(i)) => ConditionResult::Handled(
            num().map(|n| cmp(world.occupation.state_resistance.get(i).copied().unwrap_or(0) as f64 / 100.0, _op, n)),
        ),
        ("resistance_target", Scope::State(i)) => ConditionResult::Handled(
            num().map(|n| cmp(world.occupation.state_resistance_target.get(i).copied().unwrap_or(0) as f64 / 100.0, _op, n)),
        ),
        ("has_active_resistance", Scope::State(i)) => {
            ConditionResult::Handled(Some((world.occupation.state_resistance.get(i).copied().unwrap_or(0) > 0) == yes(v)))
        }
        ("any_country_with_core", Scope::State(i)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let mut unknown = false;
            for &c in world.state_grid.state_cores.get(i).into_iter().flatten() {
                match crate::script::conditions::all(world, b, _root, Scope::Country(c)) {
                    Some(true) => return Some(true),
                    None => unknown = true,
                    Some(false) => {}
                }
            }
            if unknown { None } else { Some(false) }
        }),
        // `has_resources_amount = { resource = steel amount > 10 [state = N] }`: the state's deposits.
        // `delivered = yes` (what actually reaches the controller) is not modelled.
        ("has_resources_amount", _) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            if b.get_str("delivered") == Some("yes") {
                return None;
            }
            let i = match (b.get("state").and_then(|s| s.as_f64()), scope) {
                (Some(id), _) => crate::script::state_by_id(world, aoww_types::cast::f64_to_u32(id))?,
                (None, Scope::State(i)) => i,
                _ => return None,
            };
            let r = crate::sim::res::NAMES.iter().position(|&n| Some(n) == b.get_str("resource"))?;
            let amount = b.items.iter().find(|x| x.key.as_deref() == Some("amount"))?;
            let val = crate::sim::resource_effects::state_resource_deposits(world, i).get(r).copied().unwrap_or(0);
            Some(cmp(val as f64, amount.op, amount.value.as_f64()?))
        }),
        // Country and global arrays share the state ID lookup. A valid
        // empty array has no matches. AI areas remain unsupported.
        ("any_state_in", _) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let build_inner = || crate::pdx::Script {
                items: b
                    .items
                    .iter()
                    .filter(|x| !matches!(x.key.as_deref(), Some("array" | "strategic_region" | "continent" | "ai_area" | "tooltip")))
                    .cloned()
                    .collect(),
            };
            let eval_states = |mut iter: Box<dyn Iterator<Item = usize> + '_>| -> Option<bool> {
                let inner = build_inner();
                let mut unknown = false;
                for i in &mut iter {
                    match crate::script::conditions::all(world, &inner, _root, Scope::State(i)) {
                        Some(true) => return Some(true),
                        None => unknown = true,
                        Some(false) => {}
                    }
                }
                if unknown { None } else { Some(false) }
            };
            if let Some(spec) = b.get_str("array") {
                if let Some(values) = crate::script::mio_and_arrays::scoped_temp_array(world, spec, _root, scope) {
                    return eval_states(Box::new(values.iter().filter_map(|x| crate::script::state_by_id(world, x.parse().ok()?))));
                }
                let (owner, name) = crate::script::script_array_owner(world, spec, _root, scope)?;
                let Some(list) = owner.get(world, name) else {
                    return Some(false);
                };
                eval_states(Box::new(list.iter().filter_map(|x| crate::script::state_by_id(world, x.parse().ok()?))))
            } else if let Some(region) = b.get("strategic_region").and_then(|x| x.as_f64()) {
                let zone = world.st.region_ids.iter().position(|&id| id as f64 == region)?;
                let zone_u16 = aoww_types::cast::to_u16(zone);
                eval_states(Box::new((0..world.st.states.len()).filter(move |&i| {
                    world
                        .st
                        .states
                        .get(i)
                        .is_some_and(|st| st.provinces.iter().any(|&p| world.st.prov_air_zone.get(p as usize) == Some(&zone_u16)))
                })))
            } else {
                let name = b.get_str("continent")?;
                let id = continent_id(name)?;
                eval_states(Box::new((0..world.st.states.len()).filter(move |&i| {
                    world.st.states.get(i).is_some_and(|st| {
                        st.provinces.iter().any(|&p| world.st.map.defs.get(p as usize).is_some_and(|d| d.continent == id))
                    })
                })))
            }
        }),
        ("has_resistance", Scope::State(i)) => ConditionResult::Handled(Some(if yes(v) {
            world.occupation.state_resistance.get(i).copied().unwrap_or(0) > 0
        } else {
            world.occupation.state_resistance.get(i).copied().unwrap_or(0) == 0
        })),
        // An island state touches no land of another state.
        ("is_island_state", Scope::State(i)) => ConditionResult::Handled(world.st.states.get(i).map(|state| {
            let touches = state.provinces.iter().filter(|&&p| world.st.is_land(p as usize)).any(|&p| {
                world
                    .st
                    .map
                    .neighbors(p as usize)
                    .iter()
                    .any(|&q| world.st.is_land(q as usize) && crate::sim::world_map_state::state_of_province(world, q) != Some(i))
            });
            if yes(v) { !touches } else { touches }
        })),
        _ => ConditionResult::Unhandled,
    }
}

fn condition_extra_economy_and_counts(world: &World, lk: &str, op: Op, v: &ScriptValue, _root: u16, scope: Scope) -> ConditionResult {
    let num = || v.as_f64();
    match (lk, scope) {
        ("political_power_growth" | "political_power_daily", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|n| cmp(political_power_daily(world, c) as f64, op, n)))
        }
        // `count_triggers = { amount = 2 <trigger> <trigger> ... }`: at least that many hold. A
        // condition the engine cannot decide makes the count unknown unless it cannot matter.
        ("count_triggers", _) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let amount = aoww_types::cast::f64_to_usize(b.get("amount").and_then(|a| a.as_f64())?);
            let (mut yes_n, mut unknown_n) = (0usize, 0usize);
            for item in b.items.iter().filter(|i| i.key.as_deref() != Some("amount")) {
                match condition(world, item.key.as_deref().unwrap_or(""), item.op, &item.value, _root, scope) {
                    Some(true) => yes_n += 1,
                    None => unknown_n += 1,
                    Some(false) => {}
                }
            }
            if yes_n >= amount {
                Some(true)
            } else if yes_n + unknown_n < amount {
                Some(false)
            } else {
                None
            }
        }),
        ("has_template_containing_unit", Scope::Country(c)) => ConditionResult::handled(|| {
            let unit = v.as_str()?;
            Some(
                world
                    .training_state
                    .templates
                    .get(c as usize)
                    .is_some_and(|ts| ts.iter().any(|t| t.sub_units().iter().any(|&(name, n)| name == unit && n > 0))),
            )
        }),
        ("fuel_ratio", Scope::Country(c)) => ConditionResult::Handled({
            let max = world.pools.max_fuel.get(c as usize).copied().unwrap_or(0);
            let fuel = world.pools.fuel.get(c as usize).copied().unwrap_or(0);
            num().map(|n| cmp(if max > 0 { fuel as f64 / max as f64 } else { 0.0 }, op, n))
        }),
        ("num_of_available_civilian_factories", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|n| cmp(crate::sim::trade::free_civ_factories(world, c) as f64, op, n)))
        }
        // `army_manpower_in_state = { state = N amount < M }`: the men of the country's divisions standing
        // in the state (each division's template manpower at its present strength). `type` is not modelled.
        ("army_manpower_in_state", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            if b.get("type").is_some() {
                return None;
            }
            let i = crate::script::state_by_id(world, aoww_types::cast::f64_to_u32(b.get("state")?.as_f64()?))?;
            let amount = b.items.iter().find(|x| x.key.as_deref() == Some("amount"))?;
            let men: i64 = world
                .divisions
                .iter()
                .filter(|d| d.owner == c && d.strength > 0 && crate::sim::world_map_state::state_of_province(world, d.loc) == Some(i))
                .map(|d| {
                    crate::sim::template_of(&world.training_state.templates, d).map_or(0, |t| t.manpower_cost_from(&world.st.unit_data))
                        * d.strength as i64
                        / 1000
                })
                .sum();
            Some(cmp(men as f64, amount.op, amount.value.as_f64()?))
        }),
        // `amount_taken_ideas = { amount > N [slots = { ... }] [categories = { ... }] }`: ideas the country
        // picked, without national spirits, hidden ideas and laws; advisors count in their slot.
        ("amount_taken_ideas", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let amount = b.items.iter().find(|x| x.key.as_deref() == Some("amount"))?;
            let slots = b.get("slots").and_then(|x| x.as_block());
            let categories = b.get("categories").and_then(|x| x.as_block());
            let block_has = |blk: Option<&crate::pdx::Script>, target: &str| {
                blk.is_none_or(|l| l.items.iter().any(|i| i.value.as_str().or(i.key.as_deref()) == Some(target)))
            };
            let data = &*world.people.character_data;
            let n = world.politics.ideas.get(c as usize).map_or(0, |ideas| {
                ideas
                    .iter()
                    .filter(|token| {
                        if let Some((_, advisor)) = data.advisor(token) {
                            return block_has(slots, &advisor.slot) && categories.is_none();
                        }
                        let Some(idea) = world.st.idea_data.ideas.get(token.as_str()) else { return false };
                        if idea.law || idea.category == "country" || idea.category == "hidden_ideas" {
                            return false;
                        }
                        block_has(slots, &idea.category) && block_has(categories, &idea.category)
                    })
                    .count()
            });
            Some(cmp(n as f64, amount.op, amount.value.as_f64()?))
        }),
        // `stockpile_ratio = { archetype = X ratio < R }`: the stockpile of the archetype's kind against
        // what the field divisions and the training queue hold of it.
        ("stockpile_ratio", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let k = crate::sim::equipment_slot_of(b.get_str("archetype")?)?;
            let ratio = b.items.iter().find(|x| x.key.as_deref() == Some("ratio"))?;
            let fielded: i64 = world
                .divisions
                .iter()
                .filter(|d| d.owner == c && d.strength > 0)
                .map(|d| crate::sim::equipment_readiness::division_equipment_held(world, d).get(k).copied().unwrap_or(0))
                .sum::<i64>()
                + world
                    .training_state
                    .training
                    .get(c as usize)
                    .into_iter()
                    .flatten()
                    .map(|t| t.equipment.get(k).copied().unwrap_or(0))
                    .sum::<i64>();
            if fielded <= 0 {
                return None;
            }
            let stock = world.equipment.stockpiles.get(c as usize).and_then(|s| s.get(k)).copied().unwrap_or(0);
            Some(cmp(stock as f64 / fielded as f64, ratio.op, ratio.value.as_f64()?))
        }),
        ("num_divisions", Scope::Country(c)) => ConditionResult::Handled({
            num().map(|n| cmp(world.divisions.iter().filter(|d| d.owner == c && d.strength > 0).count() as f64, op, n))
        }),
        ("num_of_naval_factories", Scope::Country(c)) => ConditionResult::Handled(num().map(|n| {
            let docks: i64 = (0..world.st.states.len())
                .filter(|&i| world.state_owner.get(i).is_some_and(|&owner| owner == c))
                .map(|i| world.buildings.state_dock.get(i).copied().unwrap_or(0) as i64)
                .sum();
            cmp(docks as f64, op, n)
        })),
        // `divisions_in_state = { size > 2 state = 64 }`: the country's divisions standing in the state.
        ("divisions_in_state", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = v.as_block()?;
            let state = match b.get_str("state")? {
                "THIS" => None,
                id => Some(crate::script::state_by_id(world, id.parse().ok()?)?),
            };
            let i = state?;
            let (size_op, size) =
                b.items.iter().find(|x| x.key.as_deref() == Some("size")).and_then(|x| Some((x.op, x.value.as_f64()?)))?;
            let here = world
                .divisions
                .iter()
                .filter(|d| d.owner == c && d.strength > 0 && crate::sim::world_map_state::state_of_province(world, d.loc) == Some(i))
                .count();
            Some(cmp(here as f64, size_op, size))
        }),
        _ => ConditionResult::Unhandled,
    }
}
