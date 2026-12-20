//! Special project triggers and effects (`is_special_project_completed`, `has_scientist_level`,
//! `complete_special_project`, `add_breakthrough_progress`, `add_scientist_xp`, ...), as the
//! game's documentation gives them, and the scope project outputs run in (`FROM` the project's
//! country, `var:scientist`, `var:facility_state`). The simulation is in `sim/special_projects.rs`.
use super::{BTreeMap, CountryFrom, EffectCtx, NONE, Op, Scope, Script, ScriptValue, World, audit_unsupported, cmp, stable_roll, yes};
use crate::script::effect_dispatch::effects_with_previous;
use crate::script::isolated_country_frame;
use crate::script::navy_leaders::script_navy_role;
use crate::script::scope_country;
use crate::script::trigger_with_country_from;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::design_template_bonuses::grant_design_template_bonus;
use crate::sim::equipment_bonuses::grant_equipment_rewards;
use crate::sim::navy_character_traits::navy_leader_has_trait;
use crate::sim::special_projects::add_breakthrough;
use crate::sim::special_projects::add_scientist_level;
use crate::sim::special_projects::add_scientist_record;
use crate::sim::special_projects::add_scientist_xp;
use crate::sim::special_projects::add_special_project_facility;
use crate::sim::special_projects::apply_prototype_reward;
use crate::sim::special_projects::complete_special_project;
use crate::sim::special_projects::facility_build_location_allowed;
use crate::sim::special_projects::generate_scientist;
use crate::sim::special_projects::grant_special_project_tech;
use crate::sim::special_projects::project_state_mut;
use crate::sim::special_projects::remove_special_project_facility;
use crate::sim::special_projects::scientist_of_character;
use crate::sim::special_projects::special_project_active;
use crate::sim::special_projects::{PERCENT, SpCtx};
use crate::sim::supportive_scientists::can_support_faction_specialization;
use crate::sim::supportive_scientists::reconcile_supportive_scientists;

thread_local! {
    static PROJECT_CONTEXT: std::cell::Cell<Option<(usize, SpCtx)>> = const { std::cell::Cell::new(None) };
}

/// Bind a project for read-only evaluations, including nested project scopes, without cloning
/// the world or changing the simulation state. Restore the outer binding on every exit path.
struct ProjectContext(Option<(usize, SpCtx)>);

impl ProjectContext {
    fn enter(world: &World, ctx: SpCtx) -> Self {
        Self(PROJECT_CONTEXT.with(|slot| slot.replace(Some((world as *const World as usize, ctx)))))
    }
}

impl Drop for ProjectContext {
    fn drop(&mut self) {
        PROJECT_CONTEXT.with(|slot| slot.set(self.0));
    }
}

pub fn sp_trigger(w: &World, script: &Script, ctx: SpCtx) -> Option<bool> {
    let _project = ProjectContext::enter(w, ctx);
    trigger_with_country_from(w, script, ctx.country, ctx.country)
}

pub(super) fn current_sp_context(w: &World) -> Option<SpCtx> {
    if isolated_country_frame(w).is_some() {
        return None;
    }
    PROJECT_CONTEXT
        .with(|slot| slot.get().filter(|&(world, _)| world == w as *const World as usize).map(|(_, ctx)| ctx))
        .or(w.strategic.special_projects.sp_ctx)
}

pub(crate) fn sp_weight(w: &World, script: &Script, ctx: SpCtx) -> f64 {
    let _project = ProjectContext::enter(w, ctx);
    let _from = CountryFrom::enter(w, CountryId(ctx.country));
    crate::script::event_dispatch::weight(w, script, ctx.country)
}

/// Runs a project or reward output: `country_effects` for the country (with `FROM` = its
/// project, which here means the country with the project in context), `facility_state_effects`
/// in the facility's state and `scientist_effects` on the scientist when there are those, then
/// grants the output's hidden technology.
pub(crate) fn sp_apply_output(w: &mut World, out: &crate::special_projects::SpOutput, ctx: SpCtx) -> Result<(), String> {
    let saved = (w.strategic.special_projects.sp_ctx.replace(ctx), w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = (ctx.country, usize::MAX);
    let c = ctx.country;
    if let Some(bonus) = &out.equipment_bonus {
        let result = sp_output_equipment_rewards(w, bonus, ctx)
            .and_then(|rewards| if rewards.is_empty() { Ok(()) } else { grant_equipment_rewards(w, CountryId(c), rewards) });
        if let Err(error) = result {
            audit_unsupported("effect", "special_project_equipment_bonus");
            (w.strategic.special_projects.sp_ctx, w.event_queue.script_from, w.event_queue.script_from_state) = saved;
            return Err(format!("project {} equipment bonus: {error}", ctx.project));
        }
    }
    if let Some(e) = &out.country_effects {
        crate::script::effect_dispatch::effects(w, e, c, Scope::Country(c));
    }
    if let (Some(e), Some(state)) = (&out.facility_state_effects, ctx.state) {
        crate::script::effect_dispatch::effects(w, e, c, Scope::State(state));
    }
    if let (Some(e), Some(s)) = (&out.scientist_effects, ctx.scientist)
        && let Some(ch) = w.strategic.special_projects.sp_scientists.get(s as usize).map(|x| x.character)
    {
        crate::script::effect_dispatch::effects(w, e, c, Scope::Character(ch));
    }
    if let Some(t) = out.tech {
        grant_special_project_tech(w, c, t);
    }
    (w.strategic.special_projects.sp_ctx, w.event_queue.script_from, w.event_queue.script_from_state) = saved;
    Ok(())
}

fn sp_output_equipment_rewards(
    w: &World,
    block: &Script,
    ctx: SpCtx,
) -> Result<Vec<crate::sim::equipment_bonuses::EquipmentReward>, String> {
    let instant = match block.get("instant").and_then(ScriptValue::as_str) {
        None if block.get("instant").is_none() => false,
        Some("yes") => true,
        Some("no") => false,
        _ => return Err("invalid project equipment bonus instant flag".into()),
    };
    let mut rewards = Vec::new();
    for item in &block.items {
        let selector = item.key.as_ref().ok_or("project equipment bonus selector missing")?;
        if selector == "instant" {
            continue;
        }
        let values = item.value.as_block().ok_or("project equipment bonus must be a stat block")?;
        let mut stats = BTreeMap::new();
        for stat in &values.items {
            let key = stat.key.as_ref().ok_or("project equipment bonus stat missing")?;
            let value = sp_number(w, &stat.value, ctx.country, Scope::Country(ctx.country))
                .filter(|v| v.is_finite())
                .ok_or("project equipment bonus stat unresolved")?;
            if stats.insert(key.clone(), value).is_some() {
                return Err("duplicate project equipment bonus stat".into());
            }
        }
        rewards.push(crate::sim::equipment_bonuses::EquipmentReward {
            selector: selector.clone(),
            bonus: stats,
            instant,
            project: Some(ctx.project),
            ..Default::default()
        });
    }
    Ok(rewards)
}

fn sp_number(w: &World, v: &ScriptValue, root: u16, scope: Scope) -> Option<f64> {
    v.as_str().and_then(|s| w.st.special_projects.number(s)).or_else(|| script_number(w, v, root, scope))
}

pub(super) fn sp_project_ref(w: &World, v: &ScriptValue) -> Option<u16> {
    match v {
        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => match s.as_str() {
            "THIS" | "ROOT" | "FROM" | "PREV" => current_sp_context(w).map(|x| x.project),
            s => w.st.special_projects.project(s),
        },
        ScriptValue::Block(b) => b.get("project").and_then(|p| sp_project_ref(w, p)),
    }
}

fn sp_scientists_of(w: &World, c: u16, active_only: bool) -> Vec<u32> {
    w.strategic
        .special_projects
        .sp_scientists
        .iter()
        .enumerate()
        .filter(|&(s, sc)| !sc.removed && crate::sim::special_projects::scientist_country(w, s) == c)
        .filter(|&(s, _)| {
            !active_only
                || crate::sim::special_projects::scientist_facility(w, s)
                    .and_then(|f| w.strategic.special_projects.sp_facilities.get(f))
                    .is_some_and(|fac| fac.project.is_some())
                || crate::sim::supportive_scientists::scientist_support(w, s)
                    .is_some_and(|s| crate::sim::supportive_scientists::supportive_binding_active(w, s))
        })
        .map(|(_, sc)| sc.character)
        .collect()
}

fn sp_spec(w: &World, b: &Script) -> Option<Option<u8>> {
    match b.get_str("specialization")? {
        "all" => Some(None),
        s => Some(Some(w.st.special_projects.specialization(s)?)),
    }
}

/// A special project trigger; None when `key` is not one.
pub(super) fn condition_special_projects(
    w: &World,
    key: &str,
    lk: &str,
    _op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> Option<Option<bool>> {
    if key.starts_with("sp:") {
        let p = w.st.special_projects.project(key)?;
        let c = scope_country(w, scope)?;
        let f = w.strategic.special_projects.sp_facilities.iter().position(|f| f.country == c && f.project == Some(p));
        let _project = ProjectContext::enter(w, crate::sim::special_projects::sp_context(w, c, p, f));
        return Some(crate::script::conditions::all(w, v.as_block()?, root, scope));
    }
    if lk == "has_trait"
        && let Scope::Character(ch) = scope
    {
        return Some(v.as_str().and_then(|trait_id| {
            let c = w.people.character_data.characters.get(ch as usize)?;
            let scientist = scientist_of_character(w, ch).is_some_and(|s| {
                w.st.special_projects
                    .trait_index
                    .get(trait_id)
                    .is_some_and(|t| w.strategic.special_projects.sp_scientists.get(s).is_some_and(|sc| sc.traits.contains(t)))
            });
            if script_navy_role(w, ch) {
                return Some(navy_leader_has_trait(w, ch, trait_id));
            }
            if scientist {
                return Some(true);
            }
            match (c.leader.is_some(), c.navy_leader.is_some()) {
                (true, true) => None,
                (false, true) => Some(navy_leader_has_trait(w, ch, trait_id)),
                _ => Some(crate::sim::character_traits::unit_leader_has_trait(w, ch, trait_id)),
            }
        }));
    }
    if let Some(ctx) = current_sp_context(w) {
        match key {
            "var:scientist" => {
                return Some(match ctx.scientist.and_then(|s| w.strategic.special_projects.sp_scientists.get(s as usize)) {
                    Some(s) => crate::script::conditions::all(w, v.as_block()?, root, Scope::Character(s.character)),
                    None => Some(false),
                });
            }
            "var:facility_state" => {
                return Some(match ctx.state {
                    Some(state) => crate::script::conditions::all(w, v.as_block()?, root, Scope::State(state)),
                    None => Some(false),
                });
            }
            _ => {}
        }
        if lk == "has_project_flag" {
            let flags =
                crate::sim::special_projects::project_state(w, ctx.country, ctx.project).map(|s| s.flags.as_slice()).unwrap_or_default();
            return Some(match v {
                ScriptValue::Scalar(name) | ScriptValue::OriginalScalar(name) => Some(flags.iter().any(|f| &f.name == name)),
                ScriptValue::Block(b) => {
                    let Some(f) = b.get_str("flag").and_then(|n| flags.iter().find(|f| f.name == n)) else { return Some(Some(false)) };
                    let mut ok = true;
                    for i in &b.items {
                        let Some(target) = i.value.as_f64() else { continue };
                        ok &= match i.key.as_deref() {
                            Some("value") => cmp(f.value as f64, i.op, target),
                            Some("days") => cmp(w.day.saturating_sub(f.day) as f64, i.op, target),
                            _ => true,
                        };
                    }
                    Some(ok)
                }
            });
        }
    }
    if !matches!(
        lk,
        "is_special_project_completed"
            | "is_special_project_being_researched"
            | "has_breakthrough_points"
            | "has_facility_specialization"
            | "has_scientist_specialization"
            | "has_scientist_level"
            | "is_active_scientist"
            | "is_scientist_active"
            | "is_scientist_injured"
            | "any_scientist"
            | "all_scientists"
            | "any_active_scientist"
            | "all_active_scientist"
            | "all_active_scientists"
            | "can_assign_supportive_scientist_to_faction"
    ) {
        return None;
    }
    let sp = &w.st.special_projects;
    Some(match (lk, scope) {
        ("is_special_project_completed", _) => {
            let c = scope_country(w, scope)?;
            Some(sp_project_ref(w, v).is_some_and(|p| crate::sim::special_projects::special_project_completed(w, c, p)))
        }
        ("is_special_project_being_researched", _) => {
            let c = scope_country(w, scope)?;
            Some(sp_project_ref(w, v).is_some_and(|p| special_project_active(w, c, p)))
        }
        ("has_breakthrough_points", _) => {
            let (c, b) = (scope_country(w, scope)?, v.as_block()?);
            let item = b.items.iter().find(|i| i.key.as_deref() == Some("value"))?;
            let target = sp_number(w, &item.value, root, scope)?;
            let op = if item.op == Op::Eq { Op::Ge } else { item.op };
            match sp_spec(w, b)? {
                Some(s) => Some(cmp(crate::sim::special_projects::breakthrough_points(w, c, s), op, target)),
                None => Some(
                    (0..aoww_types::cast::to_u8(sp.specializations.len()))
                        .all(|s| cmp(crate::sim::special_projects::breakthrough_points(w, c, s), op, target)),
                ),
            }
        }
        ("has_facility_specialization", _) => {
            let (c, s) = (scope_country(w, scope)?, sp.specialization(v.as_str()?)?);
            Some(w.strategic.special_projects.sp_facilities.iter().any(|f| f.country == c && f.specialization == s))
        }
        ("has_scientist_specialization", _) => {
            let (c, s) = (scope_country(w, scope)?, sp.specialization(v.as_str()?)?);
            Some(
                sp_scientists_of(w, c, false)
                    .iter()
                    .any(|&ch| scientist_of_character(w, ch).is_some_and(|x| crate::sim::special_projects::scientist_level(w, x, s) >= 1)),
            )
        }
        ("has_scientist_level", Scope::Character(ch)) => {
            let b = v.as_block()?;
            let item = b.items.iter().find(|i| i.key.as_deref() == Some("level"))?;
            let target = sp_number(w, &item.value, root, scope)?;
            let spec = sp_spec(w, b)??;
            match scientist_of_character(w, ch) {
                Some(s) => Some(cmp(crate::sim::special_projects::scientist_level(w, s, spec) as f64, item.op, target)),
                None => Some(false),
            }
        }
        ("is_active_scientist" | "is_scientist_active", Scope::Character(ch)) => {
            let active = scientist_of_character(w, ch).is_some_and(|s| {
                crate::sim::special_projects::scientist_facility(w, s)
                    .and_then(|f| w.strategic.special_projects.sp_facilities.get(f))
                    .is_some_and(|fac| fac.project.is_some())
                    || crate::sim::supportive_scientists::scientist_support(w, s)
                        .is_some_and(|s| crate::sim::supportive_scientists::supportive_binding_active(w, s))
            });
            Some(active == yes(v))
        }
        ("is_scientist_injured", Scope::Character(ch)) => {
            let injured = scientist_of_character(w, ch)
                .and_then(|s| w.strategic.special_projects.sp_scientists.get(s))
                .is_some_and(|sc| sc.injured_until > w.day);
            Some(injured == yes(v))
        }
        ("any_scientist" | "all_scientists" | "any_active_scientist" | "all_active_scientist" | "all_active_scientists", _) => {
            let c = scope_country(w, scope)?;
            let b = v.as_block()?;
            let body = Script { items: b.items.iter().filter(|i| i.key.as_deref() != Some("tooltip")).cloned().collect() };
            let results: Vec<Option<bool>> = sp_scientists_of(w, c, lk.contains("active"))
                .into_iter()
                .map(|ch| crate::script::conditions::all(w, &body, root, Scope::Character(ch)))
                .collect();
            if lk.starts_with("any") {
                if results.contains(&Some(true)) {
                    Some(true)
                } else if results.contains(&None) {
                    None
                } else {
                    Some(false)
                }
            } else if results.contains(&Some(false)) {
                Some(false)
            } else if results.contains(&None) {
                None
            } else {
                Some(true)
            }
        }
        ("can_assign_supportive_scientist_to_faction", _) => {
            let country = scope_country(w, scope)?;
            let specialization = v.as_str().and_then(|s| w.st.special_projects.specialization(s))?;
            Some(can_support_faction_specialization(w, CountryId(country), specialization))
        }
        _ => None,
    })
}

/// A special project effect; false when `ctx.key` is not one.
pub(super) fn effect_special_projects(w: &mut World, ctx: &EffectCtx) -> bool {
    let &EffectCtx { key, lk, v, root, scope, previous_state, country, .. } = ctx;
    if lk == "add_design_template_bonus" {
        let result = (|| -> Result<(), String> {
            let country = scope_country(w, scope).ok_or("design bonus requires country scope")?;
            let b = v.as_block().ok_or("design bonus requires a block")?;
            let uses = aoww_types::cast::f64_to_u32(
                b.get("uses")
                    .and_then(|v| sp_number(w, v, root, scope))
                    .filter(|n| n.is_finite() && *n > 0.0 && n.fract() == 0.0 && *n <= u32::MAX as f64)
                    .ok_or("invalid design bonus uses")?,
            );
            let factor = b.get("cost_factor").and_then(|v| sp_number(w, v, root, scope)).ok_or("unresolved design bonus discount")?;
            let equipment = b
                .items
                .iter()
                .filter(|i| i.key.as_deref() == Some("equipment"))
                .map(|i| i.value.as_str().map(str::to_owned).ok_or("invalid design bonus equipment"))
                .collect::<Result<Vec<_>, _>>()?;
            grant_design_template_bonus(w, CountryId(country), b.get_str("name").unwrap_or_default().into(), equipment, uses, factor)?;
            Ok(())
        })();
        if let Err(error) = result {
            audit_unsupported("effect", key);
            diag!("design template bonus refused: {error}");
        }
        return true;
    }
    if matches!(lk, "add_building_construction" | "set_building_level")
        && let Some(b) = v.as_block()
        && let Some(kind) = b.get_str("type").and_then(crate::country_ai::BuildingKind::facility_from_id)
    {
        let state = match scope {
            Scope::State(state) => Some(state),
            _ => w.capital.get(country as usize).and_then(|&p| crate::sim::world_map_state::state_of_province(w, p.raw())),
        };
        let Some(state) = state else {
            audit_unsupported("effect", key);
            return true;
        };
        let explicit = b.get("province").and_then(|v| sp_number(w, v, root, scope));
        let state_provinces = w.st.states.get(state).map(|s| s.provinces.as_slice()).unwrap_or(&[]);
        let province = explicit
            .filter(|v| v.is_finite() && *v >= 0.0 && v.fract() == 0.0 && *v <= u32::MAX as f64)
            .map(aoww_types::cast::f64_to_u32)
            .or_else(|| state_provinces.iter().copied().find(|&p| facility_build_location_allowed(w, p, kind)));
        let level = b.get("level").and_then(|v| sp_number(w, v, root, scope)).unwrap_or(1.0);
        let Some(province) = province.filter(|p| state_provinces.contains(p)) else {
            audit_unsupported("effect", key);
            return true;
        };
        if !(0.0..=1.0).contains(&level) || level.fract() != 0.0 {
            audit_unsupported("effect", key);
            return true;
        }
        if lk == "set_building_level" && level == 0.0 {
            remove_special_project_facility(w, province, kind);
        } else if level > 0.0 {
            if lk == "set_building_level" || b.get_str("instant_build") == Some("yes") {
                add_special_project_facility(w, province, kind);
            } else {
                let owner = w.controller.get(province as usize).copied().unwrap_or(CountryId(NONE));
                let outcome = crate::sim::world_commands::apply_commands(
                    w,
                    &[crate::sim::Command::Economy(crate::sim::EconomyCommand::Build {
                        owner,
                        state: aoww_types::cast::to_u32(state),
                        province,
                        kind,
                        count: 1,
                    })],
                );
                for (_, error) in outcome.rejected {
                    audit_unsupported("effect", key);
                    diag!("special project facility construction refused: {error}");
                }
            }
        }
        return true;
    }
    if key.starts_with("sp:") {
        let (Some(p), Some(c), Some(block)) = (w.st.special_projects.project(key), scope_country(w, scope), v.as_block()) else {
            audit_unsupported("effect", key);
            return true;
        };
        let f = w.strategic.special_projects.sp_facilities.iter().position(|f| f.country == c && f.project == Some(p));
        let saved = w.strategic.special_projects.sp_ctx.replace(crate::sim::special_projects::sp_context(w, c, p, f));
        effects_with_previous(w, block, root, scope, previous_state);
        w.strategic.special_projects.sp_ctx = saved;
        return true;
    }
    if let Some(sp_ctx) = w.strategic.special_projects.sp_ctx
        && let Some(block) = v.as_block()
    {
        match key {
            "var:scientist" => {
                if let Some(ch) =
                    sp_ctx.scientist.and_then(|s| w.strategic.special_projects.sp_scientists.get(s as usize)).map(|s| s.character)
                {
                    effects_with_previous(w, block, root, Scope::Character(ch), previous_state);
                }
                return true;
            }
            "var:facility_state" => {
                if let Some(state) = sp_ctx.state {
                    effects_with_previous(w, block, root, Scope::State(state), previous_state);
                }
                return true;
            }
            _ => {}
        }
    }
    let sp = w.st.special_projects.clone();
    match (lk, scope) {
        ("add_breakthrough_progress" | "add_breakthrough_points", _) => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return true;
            };
            let value = b.get("value").and_then(|x| sp_number(w, x, root, scope));
            match (scope_country(w, scope), sp_spec(w, b), value) {
                (Some(c), Some(spec), Some(value)) => add_breakthrough(w, c, spec, value),
                _ => audit_unsupported("effect", key),
            }
        }
        ("complete_special_project", _) => {
            let (Some(c), Some(p)) = (scope_country(w, scope), sp_project_ref(w, v)) else {
                audit_unsupported("effect", key);
                return true;
            };
            let facility = w.strategic.special_projects.sp_facilities.iter().position(|f| f.country == c && f.project == Some(p));
            if !complete_special_project(w, c, p, facility, true) {
                return true;
            }
            // Listed iteration rewards: `reward` (its default option) or `reward = option`.
            if let Some(rewards) = v.as_block().and_then(|b| b.get("iteration_output")).and_then(|x| x.as_block()) {
                for item in &rewards.items {
                    let (name, option) = match (&item.key, &item.value) {
                        (Some(k), ScriptValue::Scalar(o) | ScriptValue::OriginalScalar(o)) => (k.as_str(), Some(o.as_str())),
                        (None, ScriptValue::Scalar(r) | ScriptValue::OriginalScalar(r)) => (r.as_str(), None),
                        _ => continue,
                    };
                    let Some(&r) = sp.reward_index.get(name) else { continue };
                    let Some(reward) = sp.rewards.get(r as usize) else { continue };
                    let o = option.and_then(|o| reward.options.iter().position(|x| x.token == o)).unwrap_or(reward.default_option());
                    let out_ctx = crate::sim::special_projects::sp_context(w, c, p, None);
                    apply_prototype_reward(w, out_ctx, r, o);
                }
            }
        }
        (
            "add_project_progress_ratio"
            | "set_project_flag"
            | "clr_project_flag"
            | "modify_project_flag"
            | "complete_prototype_reward_option",
            _,
        ) => {
            let Some(pc) = w.strategic.special_projects.sp_ctx else {
                audit_unsupported("effect", key);
                return true;
            };
            match lk {
                "add_project_progress_ratio" => match sp_number(w, v, root, scope) {
                    Some(r) => {
                        let state = project_state_mut(w, pc.country, pc.project);
                        state.progress = (state.progress + aoww_types::cast::f64_to_i64((r * 100.0 * PERCENT as f64).round())).max(0);
                    }
                    None => audit_unsupported("effect", key),
                },
                "set_project_flag" | "modify_project_flag" => {
                    let (name, value) = match v {
                        ScriptValue::Scalar(n) | ScriptValue::OriginalScalar(n) => (n.clone(), 1),
                        ScriptValue::Block(b) => (
                            b.get_str("flag").unwrap_or_default().to_owned(),
                            aoww_types::cast::f64_to_i64(b.get("value").and_then(|x| x.as_f64()).unwrap_or(1.0)),
                        ),
                    };
                    let day = w.day;
                    let state = project_state_mut(w, pc.country, pc.project);
                    match state.flags.iter_mut().find(|f| f.name == name) {
                        Some(f) => {
                            f.value = if lk == "modify_project_flag" { f.value + value } else { value };
                            f.day = day;
                        }
                        None if lk == "set_project_flag" && !name.is_empty() => {
                            state.flags.push(crate::sim::special_projects::ProjectFlag { name, value, day })
                        }
                        None => {}
                    }
                }
                "clr_project_flag" => {
                    let name = v.as_str().unwrap_or_default().to_owned();
                    project_state_mut(w, pc.country, pc.project).flags.retain(|f| f.name != name);
                }
                _ => {
                    let Some(b) = v.as_block() else { return true };
                    let Some(&r) = b.get_str("prototype_reward").and_then(|n| sp.reward_index.get(n)) else {
                        audit_unsupported("effect", key);
                        return true;
                    };
                    let Some(reward) = sp.rewards.get(r as usize) else {
                        audit_unsupported("effect", key);
                        return true;
                    };
                    let o = b
                        .get_str("prototype_reward_option")
                        .or_else(|| b.get_str("prototyp_reward_option"))
                        .and_then(|o| reward.options.iter().position(|x| x.token == o))
                        .unwrap_or(reward.default_option());
                    apply_prototype_reward(w, pc, r, o);
                }
            }
        }
        ("raid_reduce_project_progress_ratio", Scope::State(i)) => {
            let Some(r) = sp_number(w, v, root, scope) else {
                audit_unsupported("effect", key);
                return true;
            };
            let targets: Vec<(u16, u16)> = w
                .strategic
                .special_projects
                .sp_facilities
                .iter()
                .filter(|f| crate::sim::world_map_state::state_of_province(w, f.province) == Some(i))
                .filter_map(|f| Some((f.country, f.project?)))
                .collect();
            for (c, p) in targets {
                let state = project_state_mut(w, c, p);
                state.progress = (state.progress - aoww_types::cast::f64_to_i64((r * 100.0 * PERCENT as f64).round())).max(0);
            }
        }
        ("add_scientist_xp" | "add_scientist_level", Scope::Character(ch)) => {
            let (Some(s), Some(b)) = (scientist_of_character(w, ch), v.as_block()) else {
                audit_unsupported("effect", key);
                return true;
            };
            let amount = b.get(if lk == "add_scientist_xp" { "experience" } else { "level" }).and_then(|x| sp_number(w, x, root, scope));
            match (sp_spec(w, b).flatten(), amount) {
                (Some(spec), Some(n)) if lk == "add_scientist_xp" => add_scientist_xp(w, s, spec, n),
                (Some(spec), Some(n)) => add_scientist_level(w, s, spec, aoww_types::cast::f64_to_i64(n.round())),
                _ => audit_unsupported("effect", key),
            }
        }
        ("add_scientist_trait", Scope::Character(ch)) => {
            match (scientist_of_character(w, ch), v.as_str().and_then(|t| sp.trait_index.get(t))) {
                (Some(s), Some(&t)) => {
                    if let Some(sc) = w.strategic.special_projects.sp_scientists.get_mut(s)
                        && !sc.traits.contains(&t)
                    {
                        sc.traits.push(t);
                    }
                }
                _ => audit_unsupported("effect", key),
            }
        }
        ("injure_scientist_for_days", Scope::Character(ch)) => match (scientist_of_character(w, ch), sp_number(w, v, root, scope)) {
            (Some(s), Some(days)) => {
                let until = w.day.saturating_add(aoww_types::cast::f64_to_u32(days.max(0.0)));
                if let Some(x) = w.strategic.special_projects.sp_scientists.get_mut(s) {
                    x.injured_until = x.injured_until.max(until);
                }
            }
            _ => audit_unsupported("effect", key),
        },
        ("add_scientist_role" | "remove_scientist_role", _) => {
            let ch = match (scope, v.as_block().and_then(|b| b.get_str("character"))) {
                (_, Some(id)) => w.people.character_data.by_id.get(id).copied(),
                (Scope::Character(ch), None) => Some(ch),
                _ => None,
            };
            let Some(ch) = ch else {
                audit_unsupported("effect", key);
                return true;
            };
            if lk == "remove_scientist_role" {
                if let Some(s) = scientist_of_character(w, ch) {
                    if let Some(sc) = w.strategic.special_projects.sp_scientists.get_mut(s) {
                        sc.removed = true;
                    }
                    for f in
                        w.strategic.special_projects.sp_facilities.iter_mut().filter(|f| f.scientist == Some(aoww_types::cast::to_u32(s)))
                    {
                        f.scientist = None;
                        f.project = None;
                    }
                    reconcile_supportive_scientists(w);
                }
            } else {
                let role = v.as_block().and_then(|b| b.get("scientist")).and_then(|x| x.as_block()).map(sp_role).unwrap_or_default();
                add_scientist_record(w, ch, &role, 0, None);
            }
        }
        ("generate_scientist_character", _) => {
            let Some(c) = scope_country(w, scope).filter(|&c| c != NONE) else {
                audit_unsupported("effect", key);
                return true;
            };
            let role = v.as_block().map(sp_role).unwrap_or_default();
            generate_scientist(w, c, &role);
        }
        ("every_scientist" | "random_scientist" | "every_active_scientist" | "random_active_scientist", _) => {
            let Some(b) = v.as_block() else { return true };
            let c = scope_country(w, scope).unwrap_or(country);
            let people = sp_scientists_of(w, c, lk.contains("active"));
            let fits: Vec<u32> = people
                .into_iter()
                .filter(|&ch| {
                    b.get("limit")
                        .and_then(|l| l.as_block())
                        .is_none_or(|l| crate::script::conditions::all(w, l, root, Scope::Character(ch)) == Some(true))
                })
                .collect();
            if fits.is_empty() {
                return true;
            }
            let chosen: Vec<u32> = if lk.starts_with("random") {
                let roll = stable_roll(w.day, CountryId(c), 0x5C1E);
                let pick = aoww_types::cast::to_usize(u64::from_ne_bytes(roll.to_ne_bytes())) % fits.len();
                fits.get(pick).copied().into_iter().collect()
            } else {
                let n = b
                    .get("random_select_amount")
                    .and_then(|x| x.as_f64())
                    .map_or(usize::MAX, |n| aoww_types::cast::f64_to_usize(n.max(0.0)));
                fits.into_iter().take(n).collect()
            };
            for ch in chosen {
                effects_with_previous(w, b, root, Scope::Character(ch), previous_state);
            }
        }
        _ => return false,
    }
    true
}

/// `scientist = { skills = { ... } traits = { ... } }` from a script block.
fn sp_role(b: &Script) -> crate::characters::ScientistRole {
    crate::characters::ScientistRole {
        skills: b
            .get("skills")
            .and_then(|s| s.as_block())
            .map(|s| {
                s.items
                    .iter()
                    .filter_map(|i| Some((i.key.clone()?, aoww_types::cast::f64_to_u8(i.value.as_f64()?.clamp(0.0, 10.0)))))
                    .collect()
            })
            .unwrap_or_default(),
        traits: b
            .get("traits")
            .and_then(|t| t.as_block())
            .map(|t| t.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
    }
}
