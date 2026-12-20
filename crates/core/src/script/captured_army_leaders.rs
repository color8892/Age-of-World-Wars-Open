//! Native army-leader captivity effects and owner-visible identity checks.
use super::{EffectCtx, Op, Scope, ScriptValue, World, audit_unsupported};
use crate::script::character_scope_trigger;
use crate::script::event_timing::schedule_country_event;
use crate::script::is_tag;
use crate::script::raids::raid_variable_scope;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::captured_army_leaders::capture_army_leader;
use crate::sim::captured_army_leaders::release_captured_army_leader;
use crate::sim::captured_army_leaders::release_captured_army_leaders_from;
thread_local! {static DEFEATED_HQ:std::cell::Cell<Option<(usize,u32,u32)>>=const {std::cell::Cell::new(None)};}
/// A defeated leader's event location is not part of a country-only invocation.
pub(super) struct IsolatedDefeat(Option<(usize, u32, u32)>);
impl IsolatedDefeat {
    pub(super) fn enter() -> Self {
        Self(DEFEATED_HQ.with(|slot| slot.replace(None)))
    }
}
impl Drop for IsolatedDefeat {
    fn drop(&mut self) {
        DEFEATED_HQ.with(|slot| slot.set(self.0));
    }
}

/// Native hook owns the capture decision (the shipped script deliberately has no random roll).
pub(crate) fn settle_army_hq_defeat(w: &mut World, receipt: (u16, u32, u16, u32, u64)) {
    let (owner, character, captor, province, hour) = receipt;
    if crate::script::character_country(w, character) != owner
        || !crate::sim::captured_army_leaders::army_leader_available(w, CountryId(owner), character)
    {
        return;
    }
    let Some(action) = w.st.on_actions.get("on_deployed_leader_defeated").cloned() else {
        return;
    };
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state, w.event_queue.script_military_hour);
    let previous_hq = DEFEATED_HQ.with(|slot| slot.replace(Some((w as *const World as usize, character, province))));
    w.event_queue.script_from = captor;
    w.event_queue.script_from_state = usize::MAX;
    w.event_queue.script_military_hour = Some(hour);
    for effect in &action.effects {
        crate::script::effect_dispatch::effects(w, effect, owner, Scope::Character(character));
    }
    // Scalar ids and delayed blocks both go through the scheduler: a
    // zero-delay reference lands on the current hour exactly like the
    // direct push used to.
    for value in &action.events {
        schedule_country_event(w, value, captor, CountryId(owner));
    }
    (w.event_queue.script_from, w.event_queue.script_from_state, w.event_queue.script_military_hour) = previous;
    DEFEATED_HQ.with(|slot| slot.set(previous_hq));
}

pub(crate) fn army_leader_visible(w: &World, owner: CountryId, character: u32) -> Option<bool> {
    let Some(ch) = w.people.character_data.characters.get(character as usize) else { return Some(false) };
    let Some(leader) = ch.leader.as_ref() else { return Some(false) };
    if w.alive.get(owner.index()) != Some(&true) || !w.people.characters.get(owner.index()).is_some_and(|r| r.contains(&ch.id)) {
        return Some(false);
    }
    leader.visible.as_ref().map_or(Some(true), |s| character_scope_trigger(w, s, owner.raw(), character))
}

fn captive_script_character(w: &World, value: &ScriptValue, scope: Scope) -> Option<u32> {
    let token = value.as_str()?;
    if token == "THIS"
        && let Scope::Character(c) = scope
    {
        return Some(c);
    }
    if token.starts_with("var:") {
        if let Scope::Character(c) = raid_variable_scope(w, token)? {
            return Some(c);
        }
        return None;
    }
    w.people.character_data.by_id.get(token).copied()
}

pub(super) fn condition_captured_army_leaders(
    w: &World,
    key: &str,
    op: Op,
    value: &ScriptValue,
    root: u16,
    scope: Scope,
) -> Option<Option<bool>> {
    match (key, scope) {
        ("can_be_captured", Scope::Character(c)) => Some(value.as_str().filter(|v| ["yes", "no"].contains(v)).map(|v| {
            let capturable =
                crate::sim::captured_army_leaders::army_leader_available(w, CountryId(crate::script::character_country(w, c)), c)
                    && w.people.character_data.characters.get(c as usize).is_some_and(|ch| !ch.country_leader);
            capturable == (v == "yes")
        })),
        ("is_in_state", Scope::Character(c)) => Some(value.as_f64().filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0).map(|id| {
            let defeated = DEFEATED_HQ
                .with(|slot| slot.get())
                .filter(|&(world, ch, _)| world == w as *const World as usize && ch == c)
                .map(|(_, _, p)| p);
            defeated
                .and_then(|p| crate::sim::world_map_state::state_of_province(w, p))
                .is_some_and(|s| w.st.states.get(s).is_some_and(|st| st.id as f64 == id))
                || w.army_command.army_hq_deployments.iter().filter(|r| r.commander == c).any(|r| {
                    w.divisions
                        .iter()
                        .find(|d| d.id == r.division)
                        .and_then(|d| crate::sim::world_map_state::state_of_province(w, d.loc))
                        .is_some_and(|s| w.st.states.get(s).is_some_and(|st| st.id as f64 == id))
                })
        })),
        ("is_character", Scope::Character(c)) if value.as_str().is_some_and(|v| v != "yes" && v != "no") => {
            Some(value.as_str().map(|id| w.people.character_data.characters.get(c as usize).is_some_and(|ch| ch.id == id)))
        }
        // Native rescue show_target enters var:target_leader before tag=ROOT.
        // Captivity keeps this character's nationality, not its captor's tag.
        // As in a country's scope, a declared alias with no active country denotes no one.
        ("tag", Scope::Character(character)) => Some(
            tag_index(w, value.as_str()?, root, scope)
                .map(|country| crate::script::character_country(w, character) == country)
                .or_else(|| value.as_str().filter(|s| is_tag(w, s)).map(|_| false)),
        ),
        ("has_any_captured_general", Scope::Country(owner)) => Some(
            value
                .as_str()
                .filter(|v| ["yes", "no"].contains(v))
                .map(|v| w.people.captured_army_leaders.iter().any(|c| c.owner == owner) == (v == "yes")),
        ),
        ("has_any_general_captured_by", Scope::Country(owner)) => Some(
            tag_index(w, value.as_str()?, root, scope)
                .map(|captor| w.people.captured_army_leaders.iter().any(|c| c.owner == owner && c.captor == captor)),
        ),
        ("is_general_captured", Scope::Character(c)) => Some(
            value
                .as_str()
                .filter(|v| ["yes", "no"].contains(v))
                .map(|v| crate::sim::captured_army_leaders::captured_army_leader(w, c).is_some() == (v == "yes")),
        ),
        ("is_leader_visible", Scope::Country(owner)) => {
            Some(captive_script_character(w, value, scope).and_then(|c| army_leader_visible(w, CountryId(owner), c)))
        }
        _ => {
            let _ = op;
            None
        }
    }
}

pub(super) fn effect_captured_army_leaders(w: &mut World, ctx: &EffectCtx) -> bool {
    let EffectCtx { key, lk, v, root, scope, .. } = *ctx;
    match lk {
        "capture_by" => {
            let Scope::Character(character) = scope else {
                audit_unsupported("effect", key);
                return true;
            };
            let (target, province_value) =
                if let Some(block) = v.as_block() { (block.get_str("country"), block.get("province")) } else { (v.as_str(), None) };
            let Some(captor) = target.and_then(|tag| tag_index(w, tag, root, scope)) else {
                audit_unsupported("effect", key);
                return true;
            };
            let province = province_value
                .and_then(|p| script_number(w, p, root, scope))
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0)
                .map(aoww_types::cast::f64_to_u32);
            if province_value.is_some() && province.is_none() || capture_army_leader(w, character, captor, province).is_err() {
                audit_unsupported("effect", key);
            }
            true
        }
        "release_from_captivity" => {
            if let Scope::Character(character) = scope {
                if v.as_str() == Some("yes") {
                    release_captured_army_leader(w, character);
                }
            } else {
                audit_unsupported("effect", key);
            }
            true
        }
        "release_captured_generals_from" => {
            let Scope::Country(captor) = scope else {
                audit_unsupported("effect", key);
                return true;
            };
            let (target, province_value) =
                if let Some(block) = v.as_block() { (block.get_str("target"), block.get("province")) } else { (v.as_str(), None) };
            let Some(owner) = target.and_then(|tag| tag_index(w, tag, root, scope)) else {
                audit_unsupported("effect", key);
                return true;
            };
            let province = province_value
                .and_then(|p| script_number(w, p, root, scope))
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0)
                .map(aoww_types::cast::f64_to_u32);
            if province_value.is_some() && province.is_none() {
                audit_unsupported("effect", key);
                return true;
            }
            release_captured_army_leaders_from(w, captor, CountryId(owner), province);
            true
        }
        _ => false,
    }
}
