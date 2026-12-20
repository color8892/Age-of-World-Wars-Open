//! Evaluation-local raid scopes, probability sampling and outcome effects.
use super::{CountryFrom, EffectCtx, Op, Scope, Script, ScriptValue, World, audit_unsupported, cmp};
use crate::raids::{ChanceModifier, FormulaScope, IntelSource, RaidOutcome};
use crate::script::isolated_country_frame;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::aircraft_designs::aircraft_batch_property;
use crate::sim::intel_visibility::country_intel_levels;
use crate::sim::raids::{ActiveRaid, RaidContext, RaidUnit};
thread_local! {
    static RAID_CONTEXT: std::cell::Cell<Option<(usize, RaidContext)>> = const { std::cell::Cell::new(None) };
}
struct Context(Option<(usize, RaidContext)>);
impl Context {
    fn enter(world: &World, ctx: RaidContext) -> Self {
        Self(RAID_CONTEXT.with(|slot| slot.replace(Some((world as *const World as usize, ctx)))))
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        RAID_CONTEXT.with(|slot| slot.set(self.0));
    }
}

pub fn raid_trigger(w: &World, script: &Script, ctx: RaidContext) -> Option<bool> {
    let _ctx = Context::enter(w, ctx);
    let _from = CountryFrom::enter(w, CountryId(ctx.victim));
    super::conditions::all(w, script, ctx.actor, Scope::Country(ctx.actor))
}
pub fn raid_chances(w: &World, raid: &ActiveRaid) -> Option<[f64; 3]> {
    let ctx = crate::sim::raids::setup::raid_context(w, raid);
    let _ctx = Context::enter(w, ctx);
    let _from = CountryFrom::enter(w, CountryId(ctx.victim));
    let def = w.st.raids.types.get(raid.raid_type as usize)?;
    let mut chances = [0.0; 3];
    for (slot, formula) in chances.iter_mut().zip(&def.chances) {
        let mut value = formula.base;
        for modifier in &formula.modifiers {
            let sample = raid_sample(w, raid, modifier)?;
            value += modifier.contribution(sample);
        }
        *slot = value.clamp(0.0, 1.0);
    }
    let risk_success = w.st.defines.raid_risk_success.get(raid.risk as usize).copied().unwrap_or_default() as f64;
    let risk_disaster = w.st.defines.raid_risk_disaster.get(raid.risk as usize).copied().unwrap_or_default() as f64;
    chances[0] = (chances[0] + risk_success).clamp(0.0, 1.0);
    chances[2] = (chances[2] + risk_disaster).clamp(0.0, 1.0);
    Some(chances)
}

pub(super) fn current_raid_context(w: &World) -> Option<RaidContext> {
    if isolated_country_frame(w).is_some() {
        return None;
    }
    RAID_CONTEXT.with(|slot| slot.get().filter(|&(world, _)| world == w as *const World as usize).map(|(_, ctx)| ctx))
}

pub(crate) fn raid_source_trigger(w: &World, script: &Script, ctx: RaidContext) -> Option<bool> {
    let _ctx = Context::enter(w, ctx);
    let _from = CountryFrom::enter(w, CountryId(ctx.victim));
    crate::script::conditions::all(
        w,
        script,
        ctx.actor,
        Scope::Country(if ctx.origin_ship.is_some() { ctx.actor } else { w.controller.get(ctx.source as usize)?.raw() }),
    )
}

pub(crate) fn raid_state_trigger(w: &World, script: &Script, ctx: RaidContext, state: usize) -> Option<bool> {
    let _ctx = Context::enter(w, ctx);
    let _from = CountryFrom::enter(w, CountryId(ctx.victim));
    crate::script::conditions::all(w, script, ctx.actor, Scope::State(state))
}

pub(super) fn script_unit(w: &World, id: u32) -> Option<&crate::sim::Division> {
    w.divisions
        .iter()
        .find(|d| d.id == id)
        .or_else(|| w.war.conflicts.active_raids.iter().filter_map(|r| r.division.as_ref()).find(|d| d.id == id))
}

pub(super) fn raid_variable(w: &World, name: &str) -> Option<f64> {
    let ctx = current_raid_context(w)?;
    let name = name.strip_prefix("var:").unwrap_or(name);
    let name = name.strip_prefix("ROOT.").or_else(|| name.strip_prefix("THIS.")).or_else(|| name.strip_prefix("FROM.")).unwrap_or(name);
    match name {
        "actor_country" => Some(ctx.actor as f64),
        "victim_country" => Some(ctx.victim as f64),
        "target_province" => Some(ctx.target as f64),
        "source_province" => Some(ctx.source as f64),
        "target_state" => {
            crate::sim::world_map_state::state_of_province(w, ctx.target).and_then(|s| w.st.states.get(s)).map(|s| s.id as f64)
        }
        _ => None,
    }
}

pub(super) fn raid_variable_scope(w: &World, key: &str) -> Option<Scope> {
    let ctx = current_raid_context(w)?;
    match key.strip_prefix("var:")?.strip_prefix("ROOT.").unwrap_or(key.strip_prefix("var:")?) {
        "actor_country" => Some(Scope::Country(ctx.actor)),
        "victim_country" => Some(Scope::Country(ctx.victim)),
        "target_state" => crate::sim::world_map_state::state_of_province(w, ctx.target).map(Scope::State),
        "target_leader" => ctx
            .target_leader
            .filter(|&character| {
                crate::sim::captured_army_leaders::captured_army_leader(w, character).is_some_and(|c| {
                    Some(c.id) == ctx.target_capture && c.owner == ctx.actor && c.captor == ctx.victim && c.province == ctx.target
                })
            })
            .map(Scope::Character),
        "unit" if ctx.unit.kind == RaidUnit::DIVISION => Some(Scope::Unit(ctx.unit.id)),
        _ => None,
    }
}

fn raid_formula(w: &World, formula: &Script, ctx: RaidContext, scope: Scope) -> Option<f64> {
    let mut value = formula.get("base").map(|v| script_number(w, v, ctx.actor, scope)).unwrap_or(Some(1.0))?;
    for modifier in formula.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block()) {
        let conditions =
            Script { items: modifier.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("add" | "factor"))).cloned().collect() };
        match crate::script::conditions::all(w, &conditions, ctx.actor, scope) {
            Some(false) => continue,
            None => return None,
            Some(true) => {}
        }
        if let Some(add) = modifier.get("add") {
            value += script_number(w, add, ctx.actor, scope)?;
        }
        if let Some(factor) = modifier.get("factor") {
            value *= script_number(w, factor, ctx.actor, scope)?;
        }
    }
    value.is_finite().then_some(value)
}

fn raid_air_property(world: &World, ctx: RaidContext, key: &str) -> Option<f64> {
    let wing = world.air.wings.iter().find(|w| w.id == ctx.unit.id && w.owner == ctx.actor && ctx.unit.kind == RaidUnit::WING)?;
    let sample = |model| aircraft_batch_property(world, wing, model, key);
    if let Some(assignment) = world.air.air_service.aircraft_service.wing_assignment(wing.id) {
        let mut weighted = 0.0;
        for (&model, &n) in &assignment.named {
            weighted += sample(Some(model))? * n as f64;
        }
        if assignment.anonymous > 0 {
            weighted += sample(None)? * assignment.anonymous as f64;
        }
        return (assignment.total() > 0).then(|| weighted / assignment.total() as f64);
    }
    sample(None)
}

fn raid_sample(world: &World, raid: &ActiveRaid, modifier: &ChanceModifier) -> Option<f64> {
    let ctx = crate::sim::raids::setup::raid_context(world, raid);
    let state = crate::sim::world_map_state::state_of_province(world, ctx.target)?;
    if let Some(formula) = &modifier.formula {
        let scope = match modifier.scope {
            FormulaScope::Country => Scope::Country(ctx.actor),
            FormulaScope::State => Scope::State(state),
            FormulaScope::Unit => Scope::Unit(crate::sim::raids::setup::raid_division(world, ctx)?.id),
            FormulaScope::Character => Scope::Character(
                crate::sim::raids::setup::raid_division(world, ctx)
                    .and_then(|d| world.army_command.armies.iter().find(|a| a.id == d.army as u32))
                    .and_then(|a| a.general)?,
            ),
        };
        return raid_formula(world, formula, ctx, scope);
    }
    let division = crate::sim::raids::setup::raid_division(world, ctx);
    let zone = world.st.prov_air_zone.get(ctx.target as usize).copied()?;
    match modifier.property.as_str() {
        "prep_time" => {
            let days = world.st.raids.types.get(raid.raid_type as usize)?.days_to_prepare;
            Some(if days == 0 { 1.0 } else { raid.preparation as f64 / days as f64 })
        }
        "experience" => Some(division.map_or_else(
            || crate::sim::air_training::air_wing_xp(world, ctx.unit.id) / world.st.defines.air_wing_xp_max as f64,
            |d| d.exp as f64 / 10_000.0,
        )),
        "anti_air" => Some(world.buildings.state_anti_air.get(state).copied().unwrap_or_default() as f64),
        "resistance" => Some(world.occupation.state_resistance.get(state).copied().unwrap_or_default() as f64 / 100.0),
        "enemy_units" => Some(
            world.divisions.iter().filter(|d| d.loc == ctx.target && d.strength > 0 && world.wars.at_war(d.owner.raw(), ctx.actor)).count()
                as f64,
        ),
        "interception" => Some(
            world
                .air
                .wings
                .iter()
                .filter(|w| {
                    w.target_zone == Some(zone)
                        && w.mission == crate::sim::AirMission::Interception
                        && world.wars.at_war(w.owner, ctx.actor)
                })
                .map(|w| w.count as u64)
                .sum::<u64>() as f64,
        ),
        "air_superiority" => {
            let mut friendly = 0u64;
            let mut enemy = 0u64;
            for w in &world.air.wings {
                if w.target_zone != Some(zone) || w.mission != crate::sim::AirMission::AirSuperiority {
                    continue;
                }
                if w.owner == ctx.actor || crate::sim::world_autonomy::same_faction(world, w.owner, ctx.actor) {
                    friendly += w.count as u64;
                } else if world.wars.at_war(w.owner, ctx.actor) {
                    enemy += w.count as u64;
                }
            }
            Some(if friendly + enemy == 0 { 0.0 } else { friendly as f64 / (friendly + enemy) as f64 })
        }
        "intel" => {
            let cat_idx = world.st.raids.types.get(raid.raid_type as usize)?.category as usize;
            let category = world.st.raids.categories.get(cat_idx)?.intel_source;
            let index = match category {
                IntelSource::Civilian => 0,
                IntelSource::Army => 1,
                IntelSource::Naval => 2,
                IntelSource::Air => 3,
            };
            Some(country_intel_levels(world, ctx.actor, ctx.victim).get(index).copied().unwrap_or(0.0))
        }
        "organisation" => division.map(|d| d.org as f64 / 1000.0 * crate::sim::raids::setup::raid_unit_profile(world, &d).org as f64),
        "strength" => division.map(|d| d.strength as f64 / 1000.0),
        "recon" => division.map(|d| crate::sim::raids::setup::raid_unit_recon(world, &d)),
        "air_defence" | "air_agility" | "reliability" => raid_air_property(world, ctx, &modifier.property),
        "strategic_bomber" => raid_air_property(world, ctx, "strategic_bombing"),
        _ => None,
    }
}

pub(crate) fn apply_raid_outcome(w: &mut World, output: &RaidOutcome, ctx: RaidContext) {
    let _ctx = Context::enter(w, ctx);
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = (ctx.victim, usize::MAX);
    // Both outcome blocks use the actor as ROOT; var:victim_country explicitly switches.
    for effects in [&output.actor_effects, &output.victim_effects].into_iter().flatten() {
        crate::script::effect_dispatch::effects(w, effects, ctx.actor, Scope::Country(ctx.actor));
    }
    if let Some(effects) = &output.division_effects
        && ctx.unit.kind == RaidUnit::DIVISION
    {
        crate::script::effect_dispatch::effects(w, effects, ctx.actor, Scope::Unit(ctx.unit.id));
    }
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
}

pub(super) fn condition_raids(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    value: &ScriptValue,
    root: u16,
    scope: Scope,
) -> Option<Option<bool>> {
    if let Some(scope) = raid_variable_scope(w, key) {
        return Some(crate::script::conditions::all(w, value.as_block()?, root, scope));
    }
    match (lk, scope) {
        ("num_of_nukes" | "num_of_thermonuclear_bombs", Scope::Country(c)) => Some(script_number(w, value, root, scope).map(|n| {
            let stock = w
                .strategic
                .nuclear_stock
                .get(c as usize)
                .and_then(|s| s.get(usize::from(lk == "num_of_thermonuclear_bombs")))
                .copied()
                .unwrap_or_default();
            cmp(stock as f64, op, n)
        })),
        ("num_nukes_being_dropped", Scope::Country(c)) => {
            let hour = crate::sim::nuclear_strikes::military_hour(w);
            let count = w.strategic.nuclear_strikes.iter().filter(|s| s.actor == c).count()
                + w.strategic.nuclear_history.iter().filter(|r| r.strike.actor == c && r.strike.due_hour == hour).count();
            Some(script_number(w, value, root, scope).map(|n| cmp(count as f64, op, n)))
        }
        ("strength" | "organisation" | "experience", Scope::Unit(id)) => Some(script_unit(w, id).and_then(|d| {
            script_number(w, value, root, scope).map(|n| {
                cmp(
                    match lk {
                        "strength" => d.strength as f64 / 1000.0,
                        "organisation" => d.org as f64 / 1000.0 * crate::sim::raids::setup::raid_unit_profile(w, d).org as f64,
                        _ => d.exp as f64 / 10_000.0,
                    },
                    op,
                    n,
                )
            })
        })),
        _ => None,
    }
}

pub(super) fn effect_raids(world: &mut World, ctx: &EffectCtx) -> bool {
    let EffectCtx { key, lk, v, root, scope, num, country, .. } = *ctx;
    if let Some(target) = raid_variable_scope(world, key) {
        if let Some(effects) = v.as_block() {
            crate::script::effect_dispatch::effects(world, effects, root, target);
        }
        return true;
    }
    match lk {
        "damage_building" => {
            let Some(block) = v.as_block() else { return false };
            let facility_tag = block.get_str("tags") == Some("facility")
                || block.get("tags").and_then(|v| v.as_block()).is_some_and(|b| b.values().any(|v| v.as_str() == Some("facility")));
            let specialization = block.get_str("type").and_then(|id| world.st.special_projects.facility_specialization(id));
            if !facility_tag && specialization.is_none() {
                return false;
            }
            let province = block
                .get("province")
                .and_then(|v| script_number(world, v, root, scope))
                .filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= u32::MAX as f64)
                .map(aoww_types::cast::f64_to_u32);
            if block.get("province").is_some() && province.is_none() {
                audit_unsupported("effect", key);
                return true;
            }
            let state = if let Some(value) = block.get("state") {
                script_number(world, value, root, scope)
                    .filter(|n| n.is_finite() && n.fract() == 0.0 && *n >= 0.0 && *n <= u32::MAX as f64)
                    .and_then(|n| crate::script::state_by_id(world, aoww_types::cast::f64_to_u32(n)))
            } else if let Scope::State(state) = scope {
                Some(state)
            } else {
                province.and_then(|p| crate::sim::world_map_state::state_of_province(world, p))
            };
            if state.is_none() {
                audit_unsupported("effect", key);
                return true;
            }
            let Some(damage) = block.get("damage").and_then(|v| script_number(world, v, root, scope)).filter(|n| *n > 0.0) else {
                audit_unsupported("effect", key);
                return true;
            };
            let modifier = block
                .get("repair_speed_modifier")
                .and_then(|v| script_number(world, v, root, scope))
                .map(|n| aoww_types::cast::f64_to_i32((n * 1000.0).round().clamp(-990.0, 100_000.0)));
            let provinces: Vec<_> = world
                .strategic
                .special_projects
                .sp_facilities
                .iter()
                .filter(|f| {
                    specialization.is_none_or(|s| s == f.specialization)
                        && province.is_none_or(|p| p == f.province)
                        && state.is_some_and(|s| crate::sim::world_map_state::state_of_province(world, f.province) == Some(s))
                })
                .map(|f| f.province)
                .collect();
            for f in world.strategic.special_projects.sp_facilities.iter_mut().filter(|f| provinces.contains(&f.province)) {
                f.damage = f.damage.saturating_add(aoww_types::cast::f64_to_u16((damage * 1000.0).round().clamp(0.0, 1000.0))).min(1000);
                if let Some(modifier) = modifier {
                    f.repair_speed_modifier = modifier;
                }
            }
            true
        }
        "add_nuke" | "add_thermonuclear_bomb" => {
            if let Some(n) = num.filter(|n| n.is_finite())
                && let Some(stock) = world
                    .strategic
                    .nuclear_stock
                    .get_mut(country as usize)
                    .and_then(|s| s.get_mut(usize::from(lk == "add_thermonuclear_bomb")))
            {
                *stock = aoww_types::cast::to_u32(
                    i64::from(*stock).saturating_add(aoww_types::cast::f64_to_i64(n.round())).clamp(0, i64::from(u32::MAX)),
                );
            }
            true
        }
        "raid_damage_units" => {
            let Some(raid_ctx) = current_raid_context(world) else {
                audit_unsupported("effect", key);
                return true;
            };
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return true;
            };
            let ratio = b.get_str("ratio") == Some("yes");
            let loss = |key: &str| {
                b.get(key)
                    .or_else(|| (key != "plane_loss").then(|| b.get("damage")).flatten())
                    .and_then(|v| script_number(world, v, root, scope))
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.0)
                    .max(0.0)
            };
            let (org, strength, planes) = (loss("org_damage"), loss("str_damage"), loss("plane_loss"));
            if raid_ctx.unit.kind == RaidUnit::WING {
                let count = world.air.wings.iter().find(|w| w.id == raid_ctx.unit.id && w.owner == raid_ctx.actor).map_or(0, |w| w.count);
                crate::sim::raids::execution::raid_damage_wing(
                    world,
                    raid_ctx.actor,
                    raid_ctx.unit.id,
                    if ratio {
                        aoww_types::cast::f64_to_u32((count as f64 * planes).round())
                    } else {
                        aoww_types::cast::f64_to_u32(planes.round())
                    },
                );
            } else {
                let profile = crate::sim::raids::setup::raid_division(world, raid_ctx)
                    .map(|d| crate::sim::raids::setup::raid_unit_profile(world, &d));
                let raid = world.war.conflicts.active_raids.iter_mut().find(|r| Some(r.id) == raid_ctx.id);
                if let (Some(d), Some(profile)) = (raid.and_then(|r| r.division.as_mut()), profile) {
                    d.org = d
                        .org
                        .saturating_sub(if ratio {
                            aoww_types::cast::f64_to_i32((d.org as f64 * org).round())
                        } else {
                            aoww_types::cast::f64_to_i32((org * 1000.0 / profile.org.max(0.01) as f64).round())
                        })
                        .max(0);
                    d.strength = d
                        .strength
                        .saturating_sub(if ratio {
                            aoww_types::cast::f64_to_i32((d.strength as f64 * strength).round())
                        } else {
                            aoww_types::cast::f64_to_i32((strength * 1000.0 / profile.hp.max(0.01) as f64).round())
                        })
                        .max(0);
                }
            }
            true
        }
        "raid_add_unit_experience" => {
            if let (Some(raid_ctx), Some(xp)) = (current_raid_context(world), num) {
                let gain = aoww_types::cast::f64_to_i32((xp * 10_000.0).round());
                if raid_ctx.unit.kind == RaidUnit::WING {
                    crate::sim::raids::setup::add_air_wing_experience(world, raid_ctx.unit.id, gain);
                } else if let Some(d) =
                    world.war.conflicts.active_raids.iter_mut().find(|r| Some(r.id) == raid_ctx.id).and_then(|r| r.division.as_mut())
                {
                    d.exp = aoww_types::cast::to_u16(i32::from(d.exp).saturating_add(gain).clamp(0, 10_000));
                }
            }
            true
        }
        "add_divisional_commander_xp" => {
            if let (Scope::Unit(id), Some(xp)) = (scope, num) {
                let leader = script_unit(world, id).and_then(|d| {
                    world
                        .army_command
                        .armies
                        .iter()
                        .find(|a| a.id == d.army as u32 && a.owner == d.owner)
                        .and_then(|a| a.general)
                        .map(|ch| (ch, d.owner))
                });
                if let Some((ch, owner)) = leader {
                    crate::sim::leaders::grant_leader_xp(world, ch, owner, aoww_types::cast::f64_to_i32(xp.round()));
                }
            }
            true
        }
        // Outcome history is recorded exactly once by the runtime before invoking scripts.
        "add_raid_history_entry" if current_raid_context(world).is_some() => true,
        _ => false,
    }
}
