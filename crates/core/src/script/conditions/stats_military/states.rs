use super::can_construct_building_in_state;
use crate::script::conditions::condition;
use crate::script::peace_context::script_has_war_together;
use crate::script::raids::script_unit;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::script::{ConditionResult, NONE, OFFSITE_CIV, Op, Scope, ScriptValue, World, cmp, offsite_column, yes};
use crate::sim::CountryId;

/// `condition`'s arms for state-scope conditions; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_state_scope(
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
        // State scope.
        ("is_controlled_by", Scope::State(i)) => ConditionResult::Handled(
            tag(v).map(|t| w.st.states.get(i).and_then(|st| w.controller.get(st.capital as usize)).is_some_and(|&ctrl| ctrl == t)),
        ),
        ("is_owned_by", Scope::State(i)) => ConditionResult::Handled(tag(v).map(|t| w.state_owner.get(i).is_some_and(|&owner| owner == t))),
        ("is_fully_controlled_by", Scope::State(i)) => ConditionResult::Handled(tag(v).map(|t| {
            w.st.states.get(i).is_some_and(|st| {
                st.provinces.iter().all(|&p| !w.st.is_land(p as usize) || w.controller.get(p as usize).is_some_and(|&ctrl| ctrl == t))
            })
        })),
        ("is_core_of", Scope::State(i)) => {
            ConditionResult::Handled(tag(v).map(|t| crate::sim::world_map_state::state_has_core(w, CountryId(t), i)))
        }
        ("state", Scope::State(i)) => ConditionResult::Handled(
            v.as_str().and_then(|s| s.parse::<u32>().ok()).map(|id| w.st.states.get(i).is_some_and(|st| st.id == id)),
        ),
        ("has_state_category", Scope::State(i)) => {
            ConditionResult::Handled(v.as_str().map(|category| w.st.states.get(i).is_some_and(|st| st.category == category)))
        }
        ("compliance", Scope::State(i)) => ConditionResult::Handled({
            let actual = w.occupation.state_compliance.get(i).copied().unwrap_or_default() as f64 / 100.0;
            num().map(|target| cmp(actual, op, target))
        }),
        ("compliance", Scope::Country(c)) => ConditionResult::Handled({
            let mut sum = 0.0_f64;
            let mut count = 0usize;
            for (i, st) in w.st.states.iter().enumerate() {
                let cap = st.capital as usize;
                if w.controller.get(cap).is_some_and(|&ctrl| ctrl == c) && !crate::sim::world_map_state::state_has_core(w, CountryId(c), i)
                {
                    sum += w.occupation.state_compliance.get(i).copied().unwrap_or_default() as f64;
                    count += 1;
                }
            }
            let actual = if count == 0 { 100.0 } else { sum / count as f64 / 100.0 };
            num().map(|target| cmp(actual, op, target))
        }),
        ("region", Scope::State(i)) => {
            ConditionResult::Handled(num().map(|target| w.st.state_air_zone.get(i).copied().is_some_and(|z| z as f64 == target)))
        }
        ("region", Scope::Country(c)) => ConditionResult::Handled(num().map(|target| {
            (0..w.st.states.len()).any(|i| {
                w.state_owner.get(i).is_some_and(|&owner| owner == c)
                    && w.st.state_air_zone.get(i).copied().is_some_and(|z| z as f64 == target)
            })
        })),
        ("is_claimed_by", Scope::State(i)) => ConditionResult::Handled({
            tag(v).map(|t| {
                w.state_grid.state_claims.get(i).is_some_and(|claims| claims.binary_search(&t).is_ok())
                    || w.state_owner.get(i).is_some_and(|&owner| owner == t)
                    || crate::sim::world_map_state::state_has_core(w, CountryId(t), i)
            })
        }),
        ("infrastructure", Scope::State(i)) => {
            ConditionResult::Handled(num().map(|n| cmp(w.st.states.get(i).map_or(0, |st| st.infra) as f64, op, n)))
        }
        ("industrial_complex" | "arms_factory" | "dockyard", scope) => ConditionResult::handled(|| {
            let actual = match scope {
                Scope::State(i) => match lk {
                    "arms_factory" => w.buildings.state_mil.get(i).copied().unwrap_or_default() as f64,
                    "dockyard" => w.buildings.state_dock.get(i).copied().unwrap_or_default() as f64,
                    _ => w.buildings.state_civ.get(i).copied().unwrap_or_default() as f64,
                },
                Scope::Country(c) => {
                    (0..w.st.states.len())
                        .filter(|&i| w.state_owner.get(i).is_some_and(|&owner| owner == c))
                        .map(|i| match lk {
                            "arms_factory" => w.buildings.state_mil.get(i).copied().unwrap_or_default() as f64,
                            "dockyard" => w.buildings.state_dock.get(i).copied().unwrap_or_default() as f64,
                            _ => w.buildings.state_civ.get(i).copied().unwrap_or_default() as f64,
                        })
                        .sum::<f64>()
                        + w.buildings
                            .offsite_buildings
                            .get(c as usize)
                            .and_then(|o| o.get(offsite_column(lk).unwrap_or(OFFSITE_CIV)))
                            .copied()
                            .unwrap_or_default() as f64
                }
                Scope::Character(ch) => return condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => return condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => {
                    return script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw())));
                }
            };
            num().map(|n| cmp(actual, op, n))
        }),
        ("oil" | "aluminium" | "rubber" | "tungsten" | "steel" | "chromium" | "coal", Scope::State(i)) => ConditionResult::handled(|| {
            let r = crate::sim::res::NAMES.iter().position(|&name| name == lk)?;
            w.st.states.get(i)?;
            let actual = crate::sim::resource_effects::state_resource_deposits(w, i).get(r).copied()?;
            let threshold = v.as_f64().or_else(|| script_number(w, v, root, scope))?;
            Some(cmp(f64::from(actual), op, threshold))
        }),
        ("is_demilitarized_zone", Scope::State(i)) => {
            ConditionResult::Handled(wanted(w.state_grid.state_demilitarized.get(i).copied().unwrap_or_default()))
        }
        ("is_capital", Scope::State(i)) => ConditionResult::Handled({
            let owner = w.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE);
            let cap = if owner != NONE {
                w.capital.get(owner.index()).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX))
            } else {
                aoww_types::ProvinceId(u32::MAX)
            };
            wanted(w.st.states.get(i).is_some_and(|st| st.provinces.contains(&cap.raw())))
        }),
        ("is_coastal", Scope::State(i)) => ConditionResult::Handled({
            wanted(
                w.st.states.get(i).is_some_and(|st| st.provinces.iter().any(|&p| w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal))),
            )
        }),
        ("controls_province", Scope::State(i)) => ConditionResult::Handled(v.as_str().and_then(|s| s.parse::<u32>().ok()).map(|p| {
            w.st.states.get(i).is_some_and(|st| st.provinces.contains(&p))
                && w.state_owner.get(i).is_some_and(|&owner| w.controller.get(p as usize).copied() == Some(owner))
        })),
        ("controls_province", Scope::Country(c)) => ConditionResult::Handled({
            v.as_str().and_then(|s| s.parse::<usize>().ok()).map(|p| w.controller.get(p).copied() == Some(aoww_types::CountryId(c)))
        }),
        ("any_province_building_level", Scope::State(i)) => ConditionResult::handled(|| {
            let b = block()?;
            let building = b.get_str("building")?;
            let level_item = b.items.iter().find(|item| item.key.as_deref() == Some("level"))?;
            let target = level_item.value.as_f64()?;
            let prov_block = b.get("province").and_then(|p| p.as_block());
            let state = w.st.states.get(i)?;
            let explicit_id = prov_block.and_then(|pb| pb.get_str("id")).and_then(|s| s.parse::<u32>().ok());
            let all_provinces = prov_block.and_then(|pb| pb.get_str("all_provinces")).is_some_and(|s| s.eq_ignore_ascii_case("yes"));
            let coastal_only = prov_block.and_then(|pb| pb.get_str("limit_to_coastal")).is_some_and(|s| s.eq_ignore_ascii_case("yes"));
            let any_match = state.provinces.iter().any(|&p| {
                if let Some(id) = explicit_id
                    && p != id
                {
                    return false;
                }
                if coastal_only && !w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal) {
                    return false;
                }
                if explicit_id.is_none() && !all_provinces && !coastal_only && prov_block.is_some() {
                    // Support province = { <id> = yes } or explicit scalar list.
                    let listed = prov_block
                        .is_some_and(|pb| pb.items.iter().any(|it| it.key.as_deref().and_then(|k| k.parse::<u32>().ok()) == Some(p)));
                    if !listed {
                        return false;
                    }
                }
                let lvl: Option<i32> = match building {
                    "bunker" => Some(w.buildings.land_forts.get(p as usize).copied().unwrap_or(0) as i32),
                    "coastal_bunker" => Some(w.buildings.coastal_forts.get(p as usize).copied().unwrap_or(0) as i32),
                    "naval_base" => Some(crate::sim::nuclear_strikes::naval_base_level(w, p) as i32),
                    "supply_node" => Some(crate::sim::nuclear_strikes::supply_hub_level(w, p) as i32),
                    _ => None,
                };
                lvl.is_some_and(|l| cmp(l as f64, level_item.op, target))
            });
            Some(any_match)
        }),
        ("any_province_building_level", _) => ConditionResult::Handled(None),
        ("impassable", Scope::State(i)) => ConditionResult::handled(|| {
            if op != Op::Eq {
                return None;
            }
            let expected = match v.as_str()? {
                "yes" => true,
                "no" => false,
                _ => return None,
            };
            w.st.states.get(i).map(|s| s.impassable == expected)
        }),
        ("impassable", _) => ConditionResult::Handled(None),
        ("can_construct_building", scope) => ConditionResult::handled(|| {
            let (building, level, province) = if let Some(b) = block() {
                let building = b.get_str("building")?;
                let level = b
                    .items
                    .iter()
                    .find(|x| x.key.as_deref() == Some("level"))
                    .and_then(|x| x.value.as_f64())
                    .map_or(1, |n| aoww_types::cast::f64_to_i32(n.round()));
                let province = b.get_str("province").and_then(|s| s.parse::<u32>().ok());
                (building, level, province)
            } else {
                (v.as_str()?, 1, None)
            };
            match scope {
                Scope::State(i) => {
                    let s = aoww_types::cast::to_u32(i);
                    let builder = if root != NONE && crate::country_ai::master_build_allowed(w, root, s) {
                        root
                    } else {
                        crate::sim::world_map_state::state_holder(w, i)
                    };
                    Some(can_construct_building_in_state(w, CountryId(builder), i, building, level, province))
                }
                Scope::Country(c) => Some((0..w.st.states.len()).any(|i| {
                    crate::country_ai::master_build_allowed(w, c, aoww_types::cast::to_u32(i))
                        && can_construct_building_in_state(w, CountryId(c), i, building, level, province)
                })),
                _ => None,
            }
        }),
        ("has_war_together_with", Scope::Country(c)) => {
            ConditionResult::Handled(tag(v).and_then(|t| script_has_war_together(w, CountryId(c), t)))
        }
        ("ai_irrationality", _) => ConditionResult::Handled(Some(cmp(0.0, op, num().unwrap_or(0.0)))),
        ("naval_base" | "has_naval_base", scope) => ConditionResult::handled(|| {
            let lvl: i32 = match scope {
                Scope::State(i) => w.st.states.get(i).map_or(0, |st| {
                    st.provinces.iter().map(|&p| crate::sim::nuclear_strikes::naval_base_level(w, p) as i32).max().unwrap_or(0)
                }),
                Scope::Country(c) => {
                    w.st.states
                        .iter()
                        .enumerate()
                        .filter(|&(i, _)| crate::sim::world_map_state::state_holder(w, i) == c)
                        .flat_map(|(_, st)| st.provinces.iter())
                        .map(|&p| crate::sim::nuclear_strikes::naval_base_level(w, p) as i32)
                        .sum()
                }
                Scope::Character(ch) => return condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => return condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => {
                    return script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw())));
                }
            };
            num().map(|t| cmp(lvl as f64, op, t)).or_else(|| wanted(lvl > 0))
        }),
        _ => ConditionResult::Unhandled,
    }
}
