//! Native navy/unit leader quantifiers and effect loops. Selection uses the
//! existing deterministic engine roll, not a claim of native RNG replay.
use super::{EffectCtx, Scope, Script, ScriptValue, World, audit_unsupported, lower, stable_roll};
use crate::script::effect_dispatch::effects_with_previous;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::generated_navy_leaders::create_explicit_navy_leader;
use crate::sim::navy_leader_progress::add_navy_leader_level;
use crate::sim::navy_leader_progress::add_navy_leader_skill;
use crate::sim::navy_role_grants::add_explicit_navy_role;
thread_local! {
    static NAVY_SCOPE: std::cell::RefCell<Vec<(usize,u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// Keep caller-only leader roles out of an independent country trigger.
pub(super) struct IsolatedRoles(Vec<(usize, u32)>);
impl IsolatedRoles {
    pub(super) fn enter() -> Self {
        Self(NAVY_SCOPE.with(|s| std::mem::take(&mut *s.borrow_mut())))
    }
}
impl Drop for IsolatedRoles {
    fn drop(&mut self) {
        NAVY_SCOPE.with(|s| *s.borrow_mut() = std::mem::take(&mut self.0));
    }
}
// Synchronous interpreter context only; never persisted into deferred events.
struct NavyScope;
impl Drop for NavyScope {
    fn drop(&mut self) {
        NAVY_SCOPE.with(|s| {
            s.borrow_mut().pop();
        });
    }
}
fn enter_navy(world: &World, ch: u32, navy: bool) -> Option<NavyScope> {
    if !navy {
        return None;
    }
    NAVY_SCOPE.with(|s| s.borrow_mut().push((world as *const World as usize, ch)));
    Some(NavyScope)
}

fn metadata(key: Option<&str>) -> bool {
    key.is_some_and(|k| matches!(&*lower(k), "tooltip" | "include_invisible" | "display_individual_scopes" | "random_select_amount"))
}
fn include_invisible(b: &Script) -> Option<bool> {
    match b.get("include_invisible") {
        None => Some(false),
        Some(v) => match v.as_str()? {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        },
    }
}

pub(super) fn script_navy_role(w: &World, ch: u32) -> bool {
    NAVY_SCOPE.with(|s| s.borrow().last().copied() == Some((w as *const World as usize, ch)))
}

fn script_leader_eligibility(w: &World, country: CountryId, ch: u32, navy_only: bool, invisible: bool) -> Option<bool> {
    let character = w.people.character_data.characters.get(ch as usize)?;
    if !w.people.characters.get(country.index())?.contains(&character.id) {
        return Some(false);
    }
    let roles = [character.navy_leader.as_ref(), (!navy_only).then_some(character.leader.as_ref()).flatten()];
    let mut unknown = false;
    for role in roles.into_iter().flatten() {
        let visible = if invisible {
            Some(true)
        } else {
            role.visible.as_ref().map_or(Some(true), |s| crate::script::conditions::trigger(w, s, country.raw()))
        };
        match visible {
            Some(true) => return Some(true),
            None => unknown = true,
            Some(false) => {}
        }
    }
    if unknown { None } else { Some(false) }
}

pub(super) fn script_navy_quantifier(w: &World, key: &str, b: &Script, root: u16, country: CountryId) -> Option<bool> {
    let invisible = include_invisible(b)?;
    let navy_only = key != "any_unit_leader";
    let any = key != "all_navy_leader";
    let predicate = Script { items: b.items.iter().filter(|i| !metadata(i.key.as_deref())).cloned().collect() };
    let roster = w.people.characters.get(country.index())?;
    let mut unknown = false;
    for id in roster {
        let Some(&ch) = w.people.character_data.by_id.get(id) else {
            continue;
        };
        let eligible = script_leader_eligibility(w, country, ch, navy_only, invisible);
        if eligible == Some(false) {
            continue;
        }
        let _role = enter_navy(w, ch, navy_only);
        let result = crate::script::conditions::all(w, &predicate, root, Scope::Character(ch));
        // Eligibility Unknown cannot be silently converted into absence.
        let result = if eligible.is_none() { if result == Some(!any) { Some(!any) } else { None } } else { result };
        match result {
            Some(true) if any => return Some(true),
            Some(false) if !any => return Some(false),
            None => unknown = true,
            _ => {}
        }
    }
    // Same universal-empty convention as existing all_subject_country.
    if unknown { None } else { Some(!any) }
}

pub(super) fn effect_navy_leader_iteration(w: &mut World, ctx: &EffectCtx) -> bool {
    if !matches!(ctx.lk, "every_navy_leader" | "random_navy_leader" | "every_unit_leader" | "random_unit_leader") {
        return false;
    }
    let (Scope::Country(country), Some(b)) = (ctx.scope, ctx.v.as_block()) else {
        audit_unsupported("effect", ctx.key);
        return true;
    };
    let Some(invisible) = include_invisible(b) else {
        audit_unsupported("effect", ctx.key);
        return true;
    };
    let max = match b.get("random_select_amount") {
        None => None,
        Some(v) => match script_number(w, v, ctx.root, ctx.scope)
            .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n <= usize::MAX as f64)
        {
            Some(n) => Some(aoww_types::cast::f64_to_usize(n)),
            None => {
                audit_unsupported("effect", ctx.key);
                return true;
            }
        },
    };
    let navy_only = ctx.lk.ends_with("navy_leader");
    let limit = match b.get("limit") {
        None => None,
        Some(v) => match v.as_block() {
            Some(b) => Some(b),
            None => {
                audit_unsupported("effect", ctx.key);
                return true;
            }
        },
    };
    let mut chosen = w
        .people
        .character_data
        .characters
        .iter()
        .enumerate()
        .filter_map(|(i, _)| {
            let ch = aoww_types::cast::to_u32(i);
            let _role = enter_navy(w, ch, navy_only);
            (script_leader_eligibility(w, CountryId(country), ch, navy_only, invisible) == Some(true)
                && limit.is_none_or(|s| crate::script::conditions::all(w, s, ctx.root, Scope::Character(ch)) == Some(true)))
            .then_some(ch)
        })
        .collect::<Vec<_>>();
    if let Some(limit) = if ctx.lk.starts_with("random") { Some(1) } else { max } {
        // Sample without replacement. Ties use stable character identity.
        // Day/country hashing is the existing engine's replay policy.
        chosen.sort_by_key(|&ch| (stable_roll(w.day, CountryId(country), 0x4e41_5659 ^ ch), ch));
        chosen.truncate(limit);
    }
    let effects = Script {
        items: b
            .items
            .iter()
            .filter(|i| !metadata(i.key.as_deref()) && !i.key.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("limit")))
            .cloned()
            .collect(),
    };
    for ch in chosen {
        // An earlier child may retire or move another snapshotted person.
        if script_leader_eligibility(w, CountryId(country), ch, navy_only, invisible) == Some(true) {
            let _role = enter_navy(w, ch, navy_only);
            effects_with_previous(w, &effects, ctx.root, Scope::Character(ch), ctx.nested_previous_state);
        }
    }
    true
}

pub(super) fn effect_navy_skill(w: &mut World, ctx: &EffectCtx) -> bool {
    if !matches!(ctx.lk, "add_skill_level" | "add_attack" | "add_defense" | "add_maneuver" | "add_coordination") {
        return false;
    }
    let Scope::Character(ch) = ctx.scope else {
        return false;
    };
    let Some(c) = w.people.character_data.characters.get(ch as usize) else {
        return true;
    };
    let explicit = matches!(ctx.lk, "add_maneuver" | "add_coordination");
    if !explicit && c.navy_leader.is_none() {
        return false;
    } // Existing army path.
    if c.navy_leader.is_none() || (!explicit && c.leader.is_some() && !script_navy_role(w, ch)) {
        audit_unsupported("effect", ctx.key);
        return true;
    }
    let Some(n) = ctx.num.filter(|n| n.is_finite() && n.fract() == 0.0 && *n >= i32::MIN as f64 && *n <= i32::MAX as f64) else {
        audit_unsupported("effect", ctx.key);
        return true;
    };
    match ctx.lk {
        "add_skill_level" => {
            add_navy_leader_level(w, ch, aoww_types::cast::f64_to_i32(n));
        }
        "add_attack" => {
            add_navy_leader_skill(w, ch, 0, aoww_types::cast::f64_to_i32(n));
        }
        "add_defense" => {
            add_navy_leader_skill(w, ch, 1, aoww_types::cast::f64_to_i32(n));
        }
        "add_maneuver" => {
            add_navy_leader_skill(w, ch, 2, aoww_types::cast::f64_to_i32(n));
        }
        _ => {
            add_navy_leader_skill(w, ch, 3, aoww_types::cast::f64_to_i32(n));
        }
    }
    true
}

pub(super) fn effect_add_naval_commander_role(w: &mut World, ctx: &EffectCtx) -> bool {
    if ctx.lk != "add_naval_commander_role" {
        return false;
    }
    let Some(block) = ctx.v.as_block() else {
        audit_unsupported("effect", ctx.key);
        return true;
    };
    let selected = match ctx.scope {
        Scope::Country(c) => block.get_str("character").and_then(|id| w.people.character_data.by_id.get(id).copied()).map(|ch| (c, ch)),
        Scope::Character(ch) => Some((crate::script::character_country(w, ch), ch)),
        _ => None,
    };
    let Some((owner, ch)) = selected else {
        audit_unsupported("effect", ctx.key);
        return true;
    };
    let mut resolved = block.clone();
    for item in &mut resolved.items {
        if item
            .key
            .as_deref()
            .is_some_and(|k| matches!(k, "skill" | "attack_skill" | "defense_skill" | "maneuvering_skill" | "coordination_skill"))
        {
            let Some(n) = script_number(w, &item.value, ctx.root, ctx.scope)
                .filter(|n| n.is_finite() && n.fract() == 0.0 && (0.0..=10.0).contains(n))
            else {
                audit_unsupported("effect", ctx.key);
                return true;
            };
            item.value = ScriptValue::Scalar(n.to_string());
        }
    }
    if add_explicit_navy_role(w, CountryId(owner), ch, &resolved).is_err() {
        audit_unsupported("effect", ctx.key);
    }
    true
}

pub(super) fn effect_create_navy_leader(w: &mut World, ctx: &EffectCtx) -> bool {
    if ctx.lk != "create_navy_leader" {
        return false;
    }
    let (Scope::Country(c), Some(block)) = (ctx.scope, ctx.v.as_block()) else {
        audit_unsupported("effect", ctx.key);
        return true;
    };
    let mut resolved = block.clone();
    for item in &mut resolved.items {
        if item
            .key
            .as_deref()
            .is_some_and(|k| matches!(k, "skill" | "attack_skill" | "defense_skill" | "maneuvering_skill" | "coordination_skill"))
        {
            let Some(n) = script_number(w, &item.value, ctx.root, ctx.scope)
                .filter(|n| n.is_finite() && n.fract() == 0.0 && (0.0..=10.0).contains(n))
            else {
                audit_unsupported("effect", ctx.key);
                return true;
            };
            item.value = ScriptValue::Scalar(n.to_string());
        }
    }
    if create_explicit_navy_leader(w, CountryId(c), &resolved).is_err() {
        audit_unsupported("effect", ctx.key);
    }
    true
}
