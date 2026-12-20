use crate::script::conditions::completed_focus;
use crate::script::flag_name;
use crate::script::state_arg_in;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::script::{ConditionResult, NONE, Op, Scope, ScriptValue, World, cmp, yes};
use crate::sim::CountryId;
use crate::sim::intel_preparation::intel_cost_available;
use crate::sim::value_flags::flag_fields_hold;
use crate::sim::volunteers::active_volunteer_count;
use crate::sim::world_country::stability_eff;
use crate::sim::world_country::war_support_eff;

#[path = "stats_military/aircraft.rs"]
mod aircraft;
#[path = "stats_military/states.rs"]
mod states;

use aircraft::deployed_aircraft;
pub(in crate::script) use states::condition_state_scope;

/// `condition`'s arms for country statistics: political power, manpower, stability, factories, resources, tension; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_country_stats(
    world: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    // A literal, or a variable the game compares against (`command_power > GER_fort_construction_cp_cost`,
    // set in the country history); an unknown name stays unknown.
    let num = || v.as_f64().or_else(|| v.as_str().and_then(|_| script_number(world, v, root, scope)));
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(world, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    let resource_test = || {
        let b = block()?;
        let r_idx = match b.get("resource") {
            Some(value) => {
                let name = value.as_str()?;
                Some(crate::sim::res::NAMES.iter().position(|&n| n.eq_ignore_ascii_case(name))?)
            }
            None => None,
        };
        let (target, op_cmp) = match b.items.iter().find(|x| x.key.as_deref() == Some("amount")) {
            Some(item) => (item.value.as_f64().or_else(|| script_number(world, &item.value, root, scope))?, item.op),
            None => (0.0, op),
        };
        Some((r_idx, target, op_cmp))
    };
    match (lk, scope) {
        // The current campaign has one standard difficulty and no tutorial mode.
        ("difficulty", _) => ConditionResult::handled(|| Some(cmp(2.0, op, num()?))),
        ("is_tutorial", _) => ConditionResult::Handled(match v.as_str() {
            Some("yes") => Some(false),
            Some("no") => Some(true),
            _ => None,
        }),
        ("has_deployed_air_force_size", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = block()?;
            let size = b.items.iter().find(|x| x.key.as_deref() == Some("size"))?;
            let kind = match b.get("type") {
                Some(t) => Some(t.as_str()?),
                None => None,
            };
            let threshold = size.value.as_f64().or_else(|| script_number(world, &size.value, root, scope))?;
            Some(cmp(deployed_aircraft(world, CountryId(c), kind)? as f64, size.op, threshold))
        }),
        ("estimated_intel_max_armor", Scope::Country(c)) => ConditionResult::handled(|| {
            let b = block()?;
            let target = tag_index(world, b.get_str("tag")?, root, scope)?;
            let value = b.items.iter().find(|x| x.key.as_deref() == Some("value"))?;
            let threshold = value.value.as_f64().or_else(|| script_number(world, &value.value, root, scope))?;
            // No known design means no confirmed armor, not access to hidden enemy stats.
            let mut maximum = 0u8;
            if c == target || crate::sim::intel_visibility::country_intel_capabilities(world, c, target).army_designs {
                for d in world.divisions.iter().filter(|d| d.owner == target && d.strength > 0) {
                    if let Some(stats) = crate::sim::equipment_combat::division_combat(world, d) {
                        maximum = maximum.max(stats.armor);
                    }
                }
            }
            Some(cmp(f64::from(maximum), value.op, threshold))
        }),
        ("has_template_majority_unit", Scope::Country(c)) => ConditionResult::handled(|| {
            let name = v.as_str()?;
            let index = crate::sim::DivisionTemplate::LINE_NAMES.iter().skip(1).position(|&unit| unit.eq_ignore_ascii_case(name))?;
            let templates = world.training_state.templates.get(usize::from(c))?;
            Some(templates.iter().any(|t| {
                let counts = t.battalion_counts();
                let total: u32 = counts.iter().copied().map(u32::from).sum();
                !t.is_army_hq && counts.get(index).is_some_and(|&count| u32::from(count) * 2 > total)
            }))
        }),
        ("convoy_threat", Scope::Country(c)) => ConditionResult::handled(|| {
            // Share lost since the last weekly reset. No traffic or losses means zero exposure.
            let lost = *world.countries.weekly_convoys_lost.get(usize::from(c))? as f64;
            let afloat = (*world.pools.convoys.get(usize::from(c))?).max(0) as f64;
            Some(cmp(lost / (afloat + lost).max(1.0), op, num()?))
        }),
        ("mine_threat", Scope::Country(c)) => ConditionResult::handled(|| {
            // Same per-zone hostile saturation as the movement simulation, taking
            // the highest exposure among this country's current fleet locations.
            let limit = aoww_navy::naval_mines::mine_daily_micro(world.st.defines.naval_mines.capacity);
            let mut totals = std::collections::BTreeMap::<u16, u64>::new();
            for field in &world.naval.mine_runtime.fields {
                if world.wars.at_war(c, field.owner) {
                    let total = totals.entry(field.zone).or_default();
                    *total = total.saturating_add(field.mines);
                }
            }
            let peak = if totals.is_empty() {
                0
            } else {
                world
                    .naval
                    .fleet_registry
                    .fleets
                    .iter()
                    .filter(|f| f.owner == c)
                    .filter_map(|f| crate::sim::naval_navigation::naval_order_zone(world, f))
                    .filter_map(|z| totals.get(&z).copied())
                    .max()
                    .unwrap_or(0)
            };
            Some(cmp((peak as f64 / limit.max(1) as f64).min(1.0), op, num()?))
        }),
        ("ai_wants_divisions", Scope::Country(c)) => ConditionResult::handled(|| {
            let i = usize::from(c);
            let factor = world.countries.country_mods.get(i)?.ai_desired_divisions_factor;
            // Recruitment is open-ended. Estimate the force target before equipment
            // selection so a shortage cannot recursively change the requested role.
            let manpower = if crate::sim::exile::exile_host(world, c).is_some() {
                *world.people.exile.veteran_manpower.get(i)?
            } else {
                *world.pools.manpower.get(i)?
            };
            let cost = world
                .training_state
                .templates
                .get(i)?
                .iter()
                .find(|t| !t.is_army_hq && t.battalion_counts().iter().any(|&n| n > 0))
                .map_or(aoww_sim_economy::recruitment::MANPOWER_PER_DIVISION, |template| template.manpower_cost_from(&world.st.unit_data));
            let deployed = world.divisions.iter().filter(|d| d.owner == c).count();
            let target = deployed as f64 + manpower.max(0).checked_div(cost)? as f64;
            Some(cmp((target * (1.0 + f64::from(factor)).max(0.0)).floor(), op, num()?))
        }),
        ("land_facility" | "air_facility" | "naval_facility" | "nuclear_facility", Scope::Country(_) | Scope::State(_)) => {
            ConditionResult::handled(|| {
                let spec = world.st.special_projects.facility_specialization(lk)?;
                let matches = |province: usize| match scope {
                    Scope::Country(c) => world.controller.get(province).is_some_and(|&owner| owner == c),
                    Scope::State(s) => world.st.state_for_province.get(province).is_some_and(|id| !id.is_none() && id.index() == s),
                    _ => false,
                };
                let count = world
                    .strategic
                    .special_projects
                    .sp_facilities
                    .iter()
                    .filter(|f| f.specialization == spec && matches(f.province as usize))
                    .count();
                Some(cmp(count as f64, op, num()?))
            })
        }
        ("has_state_flag", Scope::State(i)) => ConditionResult::handled(|| {
            let name = v.as_str().or_else(|| block().and_then(|b| b.get_str("flag")));
            let f = name.and_then(|f| flag_name(world, f, root, scope))?;
            if !world.script_vars.state_flags.get(i).is_some_and(|s| s.contains(f.as_ref())) {
                return Some(false);
            }
            block().map_or(Some(true), |b| flag_fields_hold(world, b, crate::sim::value_flags::STATE, aoww_types::cast::to_u32(i), &f))
        }),
        ("has_army_experience" | "has_navy_experience" | "has_air_experience", Scope::Country(c)) => ConditionResult::Handled({
            let pool = match lk {
                "has_army_experience" => &world.experience.army_experience,
                "has_navy_experience" => &world.experience.navy_experience,
                _ => &world.air.experience,
            };
            script_number(world, v, root, scope)
                .map(|amount| cmp(pool.get(c as usize).copied().unwrap_or_default() as f64 / 100.0, op, amount))
        }),
        ("has_idea", Scope::Country(c)) => ConditionResult::Handled(
            v.as_str().map(|i| world.politics.ideas.get(c as usize).is_some_and(|ideas| ideas.iter().any(|x| x == i))),
        ),
        ("has_idea_with_trait", Scope::Country(c)) => ConditionResult::Handled(v.as_str().map(|trait_name| {
            world.politics.ideas.get(c as usize).is_some_and(|ideas| {
                ideas.iter().any(|id| world.st.idea_data.ideas.get(id).is_some_and(|idea| idea.traits.iter().any(|t| t == trait_name)))
            })
        })),
        ("has_political_power", Scope::Country(c)) => ConditionResult::Handled(
            num().map(|x| cmp(world.politics.political_power.get(c as usize).copied().unwrap_or_default() as f64 / 100.0, op, x)),
        ),
        // The game's trigger is `command_power > 24` (decision costs, raids, abilities);
        // `has_command_power` is kept as an alias.
        ("command_power" | "has_command_power", Scope::Country(c)) => ConditionResult::Handled(
            num().map(|x| cmp(world.experience.command_power.get(c as usize).copied().unwrap_or_default() as f64 / 100.0, op, x)),
        ),
        ("has_equipment", Scope::Country(c)) => ConditionResult::handled(|| {
            if let Some(b) = block() {
                // Native operation requirements use equipment IDs as keys,
                // each with its own comparison operator. Unknown or malformed
                // inventory checks must not select a supposedly eligible phase.
                if b.get("type").is_none() {
                    if b.items.is_empty() {
                        return None;
                    }
                    let mut result = true;
                    for item in &b.items {
                        let id = item.key.as_deref()?;
                        let target = script_number(world, &item.value, root, scope)?;
                        if !target.is_finite() {
                            return None;
                        }
                        let held = if id == "convoy" {
                            world.pools.convoys.get(c as usize).copied().unwrap_or_default().max(0) as f64
                        } else {
                            intel_cost_available(world, CountryId(c), id).ok()? as f64
                        };
                        result &= cmp(held, item.op, target);
                    }
                    return Some(result);
                }
                let eq_type =
                    b.get_str("type").and_then(crate::sim::EquipmentType::from_id).unwrap_or(crate::sim::EquipmentType::InfantryWeapons);
                let target = b.get("amount").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let held = match eq_type {
                    crate::sim::EquipmentType::Train => world.equipment.train_stockpiles.get(c as usize).copied().unwrap_or_default(),
                    crate::sim::EquipmentType::Fighter => world.pools.fighters.get(c as usize).copied().unwrap_or_default() as i64,
                    crate::sim::EquipmentType::Cas => world.pools.cas.get(c as usize).copied().unwrap_or_default() as i64,
                    crate::sim::EquipmentType::Bomber => world.pools.bombers.get(c as usize).copied().unwrap_or_default() as i64,
                    crate::sim::EquipmentType::Transport => world.pools.transports.get(c as usize).copied().unwrap_or_default() as i64,
                    crate::sim::EquipmentType::Scout => world.pools.scouts.get(c as usize).copied().unwrap_or_default() as i64,
                    _ => world
                        .equipment
                        .stockpiles
                        .get(c as usize)
                        .and_then(|s| s.get(eq_type.stock_slot().unwrap_or(0)))
                        .copied()
                        .unwrap_or_default(),
                };
                Some(held as f64 >= target)
            } else {
                num().map(|x| {
                    cmp(world.equipment.stockpiles.get(c as usize).and_then(|s| s.first()).copied().unwrap_or_default() as f64, op, x)
                })
            }
        }),
        ("has_manpower", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(world.pools.manpower.get(c as usize).copied().unwrap_or_default() as f64, op, x)))
        }
        ("has_fuel", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(world.pools.fuel.get(c as usize).copied().unwrap_or_default() as f64, op, x)))
        }
        ("has_convoys", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(world.pools.convoys.get(c as usize).copied().unwrap_or_default() as f64, op, x)))
        }
        ("has_navy_size", Scope::Country(c)) => ConditionResult::Handled(num().map(|x| {
            cmp(
                (world.pools.ships.get(c as usize).copied().unwrap_or_default()
                    + world.pools.submarines.get(c as usize).copied().unwrap_or_default()) as f64,
                op,
                x,
            )
        })),
        ("has_weather", Scope::Country(c)) => ConditionResult::Handled({
            let cap = world.capital.get(c as usize).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
            if cap != u32::MAX { v.as_str().and_then(|w| world.state_grid.weather.get(cap.index()).map(|wx| wx.id() == w)) } else { None }
        }),
        ("has_conscription_law", Scope::Country(c)) => {
            ConditionResult::Handled(v.as_str().map(|law| world.pools.conscription_law.get(c as usize).is_some_and(|l| l.id() == law)))
        }
        ("faction_influence_score", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(crate::sim::faction_influence::faction_influence_score(world, CountryId(c)), op, x)))
        }
        ("faction_influence_ratio", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(crate::sim::faction_influence::faction_influence_ratio(world, CountryId(c)), op, x)))
        }
        ("faction_influence_rank", Scope::Country(c)) => ConditionResult::Handled(
            num().map(|x| cmp(crate::sim::faction_influence::faction_influence_rank(world, CountryId(c)) as f64, op, x)),
        ),
        ("has_stability", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(stability_eff(world, c) as f64 / 1000.0, op, x)))
        }
        ("has_war_support", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(war_support_eff(world, c) as f64 / 1000.0, op, x)))
        }
        (
            "num_of_factories"
            | "num_of_civilian_factories"
            | "num_of_military_factories"
            | "num_of_owned_factories"
            | "num_of_civilian_factories_available_for_projects",
            Scope::Country(c),
        ) => ConditionResult::Handled(num().map(|x| cmp(owned_state_factory_sum(world, c, lk) as f64, op, x))),
        ("num_of_controlled_factories", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(controlled_factories_count(world, c), op, x)))
        }
        ("oil" | "aluminium" | "rubber" | "tungsten" | "steel" | "chromium" | "coal", Scope::Country(c)) => {
            ConditionResult::handled(|| {
                let r = crate::sim::res::NAMES.iter().position(|&name| name == lk)?;
                Some(country_resources_hold(world, c, Some(r), op, num()?))
            })
        }
        ("has_resources_in_country", Scope::Country(c)) => ConditionResult::handled(|| {
            let (r_idx, target, op_cmp) = resource_test()?;
            Some(country_resources_hold(world, c, r_idx, op_cmp, target))
        }),
        ("has_resources_in_collection", Scope::Country(c)) => ConditionResult::handled(|| {
            let (r_idx, target, op_cmp) = resource_test()?;
            let total: i64 = (0..world.st.states.len())
                .filter(|&i| {
                    let owner = world.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE);
                    owner == c || (owner != NONE && crate::sim::world_autonomy::same_faction(world, c, owner.raw()))
                })
                .map(|i| {
                    if let Some(idx) = r_idx {
                        i64::from(crate::sim::resource_effects::state_resource_deposits(world, i).get(idx).copied().unwrap_or(0))
                    } else {
                        crate::sim::resource_effects::state_resource_deposits(world, i).iter().map(|&v| i64::from(v)).sum()
                    }
                })
                .sum();
            Some(cmp(total as f64, op_cmp, target))
        }),
        ("num_of_controlled_states", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| controlled_states_holds(world, c, op, x)))
        }
        ("surrender_progress", Scope::Country(c)) => {
            ConditionResult::Handled(num().map(|x| cmp(surrender_progress_value(world, c), op, x)))
        }
        ("has_added_tension_amount", Scope::Country(c)) => ConditionResult::Handled({
            let target = num()
                .or_else(|| block().and_then(|b| b.get("amount").or_else(|| b.get("tension"))).and_then(|x| x.as_f64()))
                .unwrap_or(0.0);
            let actual = world.countries.tension_generated.get(c as usize).copied().unwrap_or(0) as f64 / 1000.0;
            Some(cmp(actual, op, target))
        }),
        ("has_volunteers_amount_from", Scope::Country(receiver)) => ConditionResult::handled(|| {
            let b = block();
            let count_item = b.and_then(|blk| blk.items.iter().find(|x| x.key.as_deref() == Some("count")));
            let target = count_item.and_then(|x| x.value.as_f64()).or_else(num).unwrap_or(0.0);
            let op_cmp = count_item.map(|x| x.op).unwrap_or(op);
            let sender = tag_index(world, b?.get_str("tag")?, root, scope)?;
            Some(cmp(active_volunteer_count(world, CountryId(sender), CountryId(receiver)) as f64, op_cmp, target))
        }),
        ("focus_progress", Scope::Country(c)) => ConditionResult::handled(|| {
            let (focus_id, target, op_cmp) = if let Some(b) = block() {
                let fid = b.get_str("focus");
                let prog_item = b.items.iter().find(|x| x.key.as_deref() == Some("progress"));
                let target = prog_item.and_then(|x| x.value.as_f64()).unwrap_or(0.0);
                let op_cmp = prog_item.map(|x| x.op).unwrap_or(Op::Ge);
                (fid, target, op_cmp)
            } else {
                (None, num().unwrap_or(0.0), op)
            };
            let progress = if let Some(fid) = focus_id {
                if completed_focus(world, c, fid) {
                    1.0
                } else if let Some((cur_idx, days)) = world.focus.current.get(c as usize).copied().flatten() {
                    let Some(t) = world.focus.tree.get(c as usize).copied().flatten() else { return Some(false) };
                    let Some(tree) = world.st.focus.trees.get(t) else { return Some(false) };
                    if let Some(f) = tree.focuses.get(cur_idx as usize).filter(|f| f.id == fid) {
                        let total = f.days.max(1) as f64;
                        (days as f64 / total).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            } else if let Some((cur_idx, days)) = world.focus.current.get(c as usize).copied().flatten() {
                let Some(t) = world.focus.tree.get(c as usize).copied().flatten() else { return Some(false) };
                let Some(tree) = world.st.focus.trees.get(t) else { return Some(false) };
                let total = tree.focuses.get(cur_idx as usize).map(|f| f.days.max(1) as f64).unwrap_or(70.0);
                (days as f64 / total).clamp(0.0, 1.0)
            } else {
                0.0
            };
            Some(cmp(progress, op_cmp, target))
        }),
        ("controls_state" | "owns_state" | "has_full_control_of_state", Scope::Country(c)) => ConditionResult::handled(|| {
            let i = state_arg_in(world, v, root, scope)?;
            match lk {
                "owns_state" => known(world.state_owner.get(i).is_some_and(|&owner| owner == c)),
                "has_full_control_of_state" => known(world.st.states.get(i).is_some_and(|st| {
                    st.provinces
                        .iter()
                        .all(|&p| !world.st.is_land(p as usize) || world.controller.get(p as usize).is_some_and(|&ctrl| ctrl == c))
                })),
                _ => known(world.st.states.get(i).and_then(|st| world.controller.get(st.capital as usize)).is_some_and(|&ctrl| ctrl == c)),
            }
        }),
        _ => ConditionResult::Unhandled,
    }
}

// `condition`'s arms for military, buildings and air conditions; the arms keep their original order.

pub(crate) use super::stats_military_buildings::surrender_progress_value;
pub(in crate::script) use super::stats_military_buildings::{
    can_construct_building_in_state, condition_military_and_buildings, controlled_factories_count, controlled_states_holds,
    country_resources_hold, owned_state_factory_sum,
};
