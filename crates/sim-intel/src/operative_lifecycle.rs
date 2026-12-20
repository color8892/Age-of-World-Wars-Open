//! Operative vacancy clocks, source-backed earned traits and captive execution.
use crate::IntelHost;
use crate::cryptology::agency_modifier;
use crate::intel_networks::{intel_network_quiet, network_operative_posted};
use crate::operative_events::{ensure_operative_actor, kill_operative_actor, operative_locked_slots};
use crate::operative_recruitment::operative_slot_capacity;
use aoww_intel::data::OperativeTraitDef;
pub use aoww_operatives::operative_recruitment_pool::CandidateId;
use aoww_operatives::operative_recruitment_pool::OperativeCandidateSpec;
pub use aoww_operatives::operative_recruitment_runtime::OperativeId;
use aoww_save::{Bin, Saveable};
use aoww_script::{Op, Script, ScriptItem, ScriptValue};
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::World;
use aoww_world::types::RunningOperation;
use std::collections::BTreeSet;

use aoww_intel::lifecycle::LifecycleBounds;
pub use aoww_intel::lifecycle::{
    GeneratedCandidate, OperativeDeath, OperativeLifecycle, OperativeProgress, OperativeRefresh, OperativeTraitProgress,
};

pub fn operative_progress(w: &World, owner: CountryId, slot: u8) -> Option<&OperativeProgress> {
    let live = w.people.agency.get(owner.index())?.as_ref()?.operatives.iter().find(|o| o.slot == slot)?;
    w.intel.operative_lifecycle.progress.iter().find(|p| p.owner == owner && p.slot == slot && p.identity == live.identity)
}
/// Raw scripted identity is an archive. Earned traits belong to the live operative.
pub fn operative_traits(w: &World, owner: CountryId, slot: u8) -> Vec<String> {
    let identity = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .and_then(|a| a.operatives.iter().find(|o| o.slot == slot))
        .and_then(|o| o.identity)
        .and_then(|id| w.intel.recruitment.get_delivered(owner.raw(), OperativeId(id)));
    let mut traits = identity.and_then(|id| id.spec.traits.as_ref()).cloned().unwrap_or_default();
    if let Some(p) = operative_progress(w, owner, slot) {
        traits.extend(p.earned_traits.iter().cloned());
    }
    traits.sort();
    traits.dedup();
    traits
}
pub fn operative_nationalities(w: &World, owner: CountryId, slot: u8) -> Vec<String> {
    let identity = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .and_then(|a| a.operatives.iter().find(|o| o.slot == slot))
        .and_then(|o| o.identity)
        .and_then(|id| w.intel.recruitment.get_delivered(owner.raw(), OperativeId(id)));
    let mut values = identity.and_then(|id| id.spec.nationalities.as_ref()).cloned().unwrap_or_default();
    if let Some(p) = operative_progress(w, owner, slot) {
        values.extend(p.added_nationalities.iter().cloned());
    }
    values.sort();
    values.dedup();
    values
}
pub fn generated_operative_candidate(w: &World, owner: CountryId, candidate: u64) -> bool {
    w.intel.operative_lifecycle.generated.iter().any(|r| r.owner == owner && r.candidate == candidate)
}

pub fn remove_operative_progress(w: &mut World, owner: CountryId, slot: u8) {
    w.intel.operative_lifecycle.progress.retain(|p| p.owner != owner || p.slot != slot);
}

pub fn reset_operative_lifecycle(w: &mut World, owner: CountryId) {
    w.intel.operative_lifecycle.refresh.retain(|p| p.owner != owner);
    w.intel.operative_lifecycle.generated.retain(|p| p.owner != owner);
    w.intel.operative_lifecycle.progress.retain(|p| p.owner != owner);
    w.intel.operative_lifecycle.deaths.retain(|p| p.owner != owner && p.captor != owner);
}

/// Native duration is an execution deadline. A rescue flagged by the data protects
/// all of this agency's captives in the target country while it remains active.
pub fn tick_operative_captivity(host: &dyn IntelHost, w: &mut World, owner: CountryId) {
    if w.alive.get(owner.index()) != Some(&true) {
        return;
    }
    let Some(agency) = w.people.agency.get(owner.index()).and_then(Option::as_ref).filter(|a| a.created) else {
        return;
    };
    let protected: BTreeSet<u16> = agency
        .operations
        .iter()
        .filter(|op| {
            op.days_left > 0
                && w.st
                    .intel_data
                    .operations
                    .get(op.def as usize)
                    .is_some_and(|d| d.prevents_captive_death && op.operatives.len() == d.operatives as usize)
                && op.operatives.iter().all(|slot| agency.operatives.iter().any(|o| o.slot == *slot && o.ready && o.captured.is_none()))
        })
        .map(|op| op.target)
        .collect();
    let pills = agency_modifier(w, owner, "operative_death_on_capture_chance").clamp(0.0, 1.0) as f64;
    let captives: Vec<_> = agency.operatives.iter().filter_map(|o| o.captured.map(|c| (o.slot, o.identity, c, o.days_left))).collect();
    for p in &mut w.intel.operative_lifecycle.progress {
        if p.owner == owner && !captives.iter().any(|(slot, _, _, _)| *slot == p.slot) {
            p.capture_checked = None;
        }
    }
    for (slot, identity, captor, remaining) in captives {
        if w.alive.get(captor as usize) != Some(&true) {
            if let Some(o) = w
                .people
                .agency
                .get_mut(owner.index())
                .and_then(Option::as_mut)
                .and_then(|a| a.operatives.iter_mut().find(|o| o.slot == slot))
            {
                o.captured = None;
                o.days_left = 0;
                o.ready = true;
            }
            if let Some(p) = w.intel.operative_lifecycle.progress.iter_mut().find(|p| p.owner == owner && p.slot == slot) {
                p.capture_checked = None;
            }
            continue;
        }
        // Directly seeded captives may lack the capture-time marker.
        // Apply their first-check roll once; new captures are already checked
        // synchronously, including ignore_death_chance overrides.
        let first_check = operative_progress(w, owner, slot).is_none_or(|p| p.capture_checked != Some(captor));
        if let Some(progress) = operative_progress_mut(w, owner, slot) {
            progress.capture_checked = Some(captor);
        }
        let suicide = first_check
            && remaining == w.st.defines.operative_capture_days
            && pills > 0.0
            && capture_suicide_roll(w.day, owner, slot, captor) < pills;
        if suicide || (remaining <= 1 && !protected.contains(&captor)) {
            w.intel.operative_lifecycle.deaths.push(OperativeDeath {
                owner: owner.raw(),
                slot,
                identity,
                captor,
                day: w.day,
                cause: u8::from(suicide),
            });
            if let Some(actor) = ensure_operative_actor(w, owner, slot) {
                kill_operative_actor(host, w, actor, Some(captor), u8::from(suicide));
            }
        } else if !protected.contains(&captor)
            && let Some(o) = w
                .people
                .agency
                .get_mut(owner.index())
                .and_then(Option::as_mut)
                .and_then(|a| a.operatives.iter_mut().find(|o| o.slot == slot))
        {
            o.days_left = o.days_left.saturating_sub(1);
        }
    }
}

/// One fresh candidate per uncovered vacancy after its native waiting period.
/// Pool size, male-name selection and owner-only nationality are documented
/// estimates; named script candidates retain their existing training contract.
pub fn tick_operative_candidates(host: &dyn IntelHost, w: &mut World, owner: CountryId) {
    let Some(agency) =
        w.people.agency.get(owner.index()).and_then(Option::as_ref).filter(|a| a.created && w.alive.get(owner.index()) == Some(&true))
    else {
        return;
    };
    let cap = operative_slot_capacity(w, owner.raw()).min(w.st.intel_data.lifecycle_rules.max_recruited as usize);
    let occupied: BTreeSet<u8> = agency
        .operatives
        .iter()
        .map(|o| o.slot)
        .chain(w.intel.recruitment.in_flight_slots(owner.raw()))
        .chain(operative_locked_slots(w, owner))
        .collect();
    let free: Vec<u8> = (0..aoww_types::cast::to_u8(cap)).filter(|slot| !occupied.contains(slot)).collect();
    w.intel.operative_lifecycle.refresh.retain(|r| r.owner != owner || free.contains(&r.slot));
    let pool = w.intel.recruitment.pool().candidate_count(owner.raw());
    let uncovered = free.len().saturating_sub(pool);
    if uncovered == 0 {
        w.intel.operative_lifecycle.refresh.retain(|r| r.owner != owner);
        return;
    }
    let selected: Vec<u8> = free.into_iter().take(uncovered).collect();
    w.intel.operative_lifecycle.refresh.retain(|r| r.owner != owner || selected.contains(&r.slot));
    for slot in selected {
        if !w.intel.operative_lifecycle.refresh.iter().any(|r| r.owner == owner && r.slot == slot) {
            w.intel.operative_lifecycle.refresh.push(OperativeRefresh {
                owner: owner.raw(),
                slot,
                days_left: w.st.defines.operative_recruitment_days,
            });
        }
    }
    w.intel.operative_lifecycle.refresh.sort_by_key(|r| (r.owner, r.slot));
    let mut ready = Vec::new();
    for r in &mut w.intel.operative_lifecycle.refresh {
        if r.owner != owner {
            continue;
        }
        r.days_left = r.days_left.saturating_sub(1);
        if r.days_left == 0 {
            ready.push(r.slot);
        }
    }
    for slot in ready {
        let Some(spec) = generated_operative_spec(host, w, owner, slot) else {
            continue;
        };
        if let Ok(id) = w.intel.recruitment.pool_mut().insert_candidate(owner.raw(), spec, None) {
            w.intel.operative_lifecycle.generated.push(GeneratedCandidate { owner: owner.raw(), candidate: id.0 });
            w.intel.operative_lifecycle.refresh.retain(|r| r.owner != owner || r.slot != slot);
        }
    }
    w.intel.operative_lifecycle.generated.sort_by_key(|r| r.candidate);
}

fn generated_operative_spec(host: &dyn IntelHost, w: &World, owner: CountryId, slot: u8) -> Option<OperativeCandidateSpec> {
    let tag = w.st.tags.get(owner.index())?;
    let (first, last) = w.people.character_data.names.get(tag)?;
    if first.is_empty() || last.is_empty() {
        return None;
    }
    let seed = aoww_types::cast::to_u32(w.intel.recruitment.pool().next_candidate_id().0) ^ ((slot as u32) << 16);
    let mut names = rng::StreamRng::new(Stream::Operatives, &[0, u64::from(w.day), u64::from(owner.raw()), u64::from(seed)]);
    let name = format!("{} {}", first.get(names.index(first.len()))?, last.get(names.index(last.len()))?);
    let traits = generated_operative_traits(host, w, owner, seed);
    let scalar = |key: &str, value: String| ScriptItem { key: Some(key.into()), op: Op::Eq, value: ScriptValue::Scalar(value) };
    let list = |key: &str, values: Vec<String>| ScriptItem {
        key: Some(key.into()),
        op: Op::Eq,
        value: ScriptValue::Block(Script {
            items: values.into_iter().map(|value| ScriptItem { key: None, op: Op::None, value: ScriptValue::Scalar(value) }).collect(),
        }),
    };
    let body = Script {
        items: vec![
            scalar("name", name),
            scalar("gender", "male".into()),
            list("traits", traits),
            list("nationalities", vec![tag.clone()]),
            scalar("bypass_recruitment", "no".into()),
        ],
    };
    Some(OperativeCandidateSpec::from_script(&body, Some(&format!("generated-operative:{owner}:{slot}:{}", w.day))))
}

pub fn generated_operative_traits(host: &dyn IntelHost, world: &World, owner: CountryId, seed: u32) -> Vec<String> {
    let rules = &world.st.intel_data.lifecycle_rules;
    let mut chosen = Vec::new();
    for (kind, chances, group) in [
        ("personality_trait", &rules.personality_chances, 0u64),
        ("basic_trait", &rules.basic_chances, 1),
        ("status_trait", &rules.status_chances, 2),
    ] {
        for (step, chance) in chances.iter().enumerate() {
            let keys = |draw: u64| [1, u64::from(world.day), u64::from(owner.raw()), u64::from(seed), group, step as u64, draw];
            if rng::unit(Stream::Operatives, &keys(0)) >= *chance {
                break;
            }
            let weighted: Vec<_> = world
                .st
                .intel_data
                .operative_traits
                .iter()
                .filter(|(id, t)| t.trait_type == kind && !chosen.contains(*id))
                .map(|(id, t)| (id, operative_recruit_weight(host, world, owner, t)))
                .filter(|(_, w)| *w > 0.0)
                .collect();
            let sum: f64 = weighted.iter().map(|(_, w)| w).sum();
            if sum <= 0.0 {
                break;
            }
            let mut roll = rng::unit(Stream::Operatives, &keys(1)) * sum;
            for (id, weight) in weighted {
                if roll < weight {
                    chosen.push(id.clone());
                    break;
                }
                roll -= weight;
            }
        }
    }
    chosen.sort();
    chosen
}

/// Supported native recruitment weights; unknown weight scripts cannot silently
/// grant a trait. Native commando temp-variable arithmetic is evaluated explicitly.
fn operative_recruit_weight(host: &dyn IntelHost, w: &World, owner: CountryId, def: &OperativeTraitDef) -> f64 {
    let Some(script) = &def.new_commander_weight else {
        return 1.0;
    };
    let mut weight = script.get("base").and_then(|v| v.as_f64()).unwrap_or(1.0);
    if let Some(factor) = script.get("factor").and_then(|v| v.as_f64()) {
        weight *= factor;
    }
    for item in &script.items {
        if !matches!(item.key.as_deref(), Some("base" | "factor" | "modifier")) {
            return 0.0;
        }
        if item.key.as_deref() != Some("modifier") {
            continue;
        }
        let Some(m) = item.value.as_block() else {
            return 0.0;
        };
        if let Some(temp) = m.get("set_temp_variable").and_then(|v| v.as_block()) {
            if temp.get_str("trait_chance") != Some("FROM.modifier@commando_trait_chance_factor")
                || m.get_str("factor") != Some("trait_chance")
            {
                return 0.0;
            }
            let Some(add) = m.get("add_to_temp_variable").and_then(|v| v.as_block()) else {
                return 0.0;
            };
            if add.get_str("var") != Some("trait_chance") {
                return 0.0;
            }
            let Some(value) = add.get("value").and_then(|v| v.as_f64()) else {
                return 0.0;
            };
            if !value.is_finite() {
                return 0.0;
            }
            weight *= (value + agency_modifier(w, owner, "commando_trait_chance_factor") as f64).max(0.0);
        } else {
            let condition = Script { items: m.items.iter().filter(|i| i.key.as_deref() != Some("factor")).cloned().collect() };
            let applies = if let Some(from) = condition.get("FROM").and_then(|v| v.as_block()) {
                host.script_trigger(w, from, owner)
            } else {
                host.script_trigger(w, &condition, owner)
            };
            if applies == Some(true) {
                weight *= m.get("factor").and_then(|v| v.as_f64()).unwrap_or(0.0);
            } else if applies.is_none() {
                return 0.0;
            }
        }
    }
    if weight.is_finite() { weight.max(0.0) } else { 0.0 }
}

pub fn tick_operative_mission_experience(host: &dyn IntelHost, w: &mut World, owner: CountryId) {
    let Some(a) = w.people.agency.get(owner.index()).and_then(Option::as_ref).filter(|a| a.created) else {
        return;
    };
    // In this engine only build-intel-network is currently a persistent mission.
    let assigned: Vec<_> = a
        .operations
        .iter()
        .filter(|op| op.def == u16::MAX)
        .flat_map(|op| op.operatives.iter().map(|&slot| (slot, op.target)))
        .filter(|&(slot, target)| network_operative_posted(w, owner, target, slot))
        .collect();
    for (slot, target) in assigned {
        let quiet = intel_network_quiet(w, owner, target);
        let rules = &w.st.intel_data.lifecycle_rules;
        let amount = if quiet { rules.quiet_network_daily_xp_milli } else { rules.network_daily_xp_milli };
        accrue_operative_experience(
            host,
            w,
            owner,
            slot,
            target,
            if quiet { "quiet_intel_network" } else { "build_intel_network" },
            None,
            amount,
        );
    }
}

pub fn complete_operative_experience(host: &dyn IntelHost, w: &mut World, owner: CountryId, op: &RunningOperation) {
    let Some(def) = w.st.intel_data.operations.get(op.def as usize) else {
        return;
    };
    let id = def.id.clone();
    let rescue = def.prevents_captive_death;
    let amount = w.st.intel_data.lifecycle_rules.operation_completion_xp_milli;
    if rescue {
        for p in &mut w.intel.operative_lifecycle.progress {
            if p.owner == owner
                && p.capture_checked == Some(op.target)
                && w.people
                    .agency
                    .get(owner.index())
                    .and_then(Option::as_ref)
                    .is_some_and(|a| a.operatives.iter().any(|o| o.slot == p.slot && o.captured.is_none()))
            {
                p.capture_checked = None;
            }
        }
    }
    for &slot in &op.operatives {
        accrue_operative_experience(host, w, owner, slot, op.target, "no_mission", Some(&id), amount);
    }
}

pub fn operative_progress_mut(w: &mut World, owner: CountryId, slot: u8) -> Option<&mut OperativeProgress> {
    let identity = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .and_then(|a| a.operatives.iter().find(|o| o.slot == slot))
        .and_then(|o| o.identity);
    let i = match w.intel.operative_lifecycle.progress.binary_search_by_key(&(owner, slot), |p| (CountryId(p.owner), p.slot)) {
        Ok(i) => {
            if let Some(entry) = w.intel.operative_lifecycle.progress.get_mut(i)
                && entry.identity != identity
            {
                *entry = OperativeProgress { owner: owner.raw(), slot, identity, ..Default::default() };
            }
            i
        }
        Err(i) => {
            w.intel.operative_lifecycle.progress.insert(i, OperativeProgress { owner: owner.raw(), slot, identity, ..Default::default() });
            i
        }
    };
    w.intel.operative_lifecycle.progress.get_mut(i)
}

pub fn accrue_operative_experience(
    host: &dyn IntelHost,
    w: &mut World,
    owner: CountryId,
    slot: u8,
    target: u16,
    mission: &str,
    operation: Option<&str>,
    amount: u64,
) {
    if amount == 0
        || w.alive.get(target as usize) != Some(&true)
        || !w
            .people
            .agency
            .get(owner.index())
            .and_then(Option::as_ref)
            .is_some_and(|a| a.operatives.iter().any(|o| o.slot == slot && o.ready && o.captured.is_none()))
    {
        return;
    }
    let owned = operative_traits(w, owner, slot);
    let nationalities = operative_nationalities(w, owner, slot);
    let eligible: Vec<_> =
        w.st.intel_data
            .operative_traits
            .iter()
            .filter_map(|(id, def)| {
                let cost = def.cost_milli?;
                if !owned.contains(id)
                    && def.gain_xp_leader.as_ref().is_some_and(|s| {
                        operative_trait_condition(host, w, s, owner, target, mission, operation, &nationalities, false) == Some(true)
                    })
                {
                    Some((id.clone(), cost))
                } else {
                    None
                }
            })
            .collect();
    let Some(progress) = operative_progress_mut(w, owner, slot) else {
        return;
    };
    progress.xp_milli = progress.xp_milli.saturating_add(amount);
    for (id, cost) in eligible {
        let i = match progress.trait_xp.binary_search_by(|p| p.trait_id.cmp(&id)) {
            Ok(i) => i,
            Err(i) => {
                progress.trait_xp.insert(i, OperativeTraitProgress { trait_id: id.clone(), xp_milli: 0 });
                i
            }
        };
        if let Some(tp) = progress.trait_xp.get_mut(i) {
            tp.xp_milli = tp.xp_milli.saturating_add(amount).min(cost);
            if tp.xp_milli == cost {
                progress.earned_traits.push(id);
            }
        }
    }
    progress.earned_traits.sort();
    progress.earned_traits.dedup();
}

pub fn operative_trait_condition(
    host: &dyn IntelHost,
    w: &World,
    s: &Script,
    owner: CountryId,
    target: u16,
    mission: &str,
    operation: Option<&str>,
    nationalities: &[String],
    any: bool,
) -> Option<bool> {
    let mut unknown = false;
    for item in &s.items {
        let result = match item.key.as_deref()? {
            "OR" => operative_trait_condition(host, w, item.value.as_block()?, owner, target, mission, operation, nationalities, true),
            "AND" => operative_trait_condition(host, w, item.value.as_block()?, owner, target, mission, operation, nationalities, false),
            "NOT" => operative_trait_condition(host, w, item.value.as_block()?, owner, target, mission, operation, nationalities, false)
                .map(|v| !v),
            "ROOT" => host.script_trigger(w, item.value.as_block()?, owner),
            "operative_leader_mission" => Some(item.value.as_str()? == mission),
            "operative_leader_operation" => Some(operation == Some(item.value.as_str()?)),
            "has_nationality" => {
                let key = item.value.as_str()?;
                let tag = if key == "FROM" { w.st.tags.get(target as usize)?.as_str() } else { key };
                Some(nationalities.iter().any(|n| n == tag))
            }
            _ => None,
        };
        match result {
            Some(v) if v == any => return Some(any),
            None => unknown = true,
            _ => {}
        }
    }
    if unknown { None } else { Some(!any) }
}

pub fn state_operative_lifecycle(w: &mut World, b: &mut Bin) {
    w.intel.operative_lifecycle.state(b);
    if !b.is_err() && !operative_lifecycle_valid(w) {
        b.fail("invalid operative lifecycle");
    }
}

pub fn operative_lifecycle_valid(w: &World) -> bool {
    let bounds = LifecycleBounds {
        countries: w.st.n_countries,
        day: w.day,
        max_recruited: w.st.intel_data.lifecycle_rules.max_recruited,
        recruitment_days: w.st.defines.operative_recruitment_days,
    };
    let traits = &w.st.intel_data.operative_traits;
    w.intel.operative_lifecycle.is_valid(
        bounds,
        |r| {
            w.intel.recruitment.pool().get_candidate(r.owner, CandidateId(r.candidate)).is_some_and(|c| {
                c.spec.source.as_deref().is_some_and(|source| source.starts_with(&format!("generated-operative:{}:", r.owner)))
            })
        },
        |p| {
            w.people
                .agency
                .get(p.owner as usize)
                .and_then(Option::as_ref)
                .is_some_and(|a| a.operatives.iter().any(|o| o.slot == p.slot && o.identity == p.identity))
        },
        |tag| w.st.tags.iter().any(|t| t == tag),
        |id| traits.get(id).map(|t| t.cost_milli),
        |d, id| {
            w.intel.recruitment.get_delivered(d.owner, OperativeId(id)).is_some()
                && !w
                    .people
                    .agency
                    .get(d.owner as usize)
                    .and_then(Option::as_ref)
                    .is_some_and(|a| a.operatives.iter().any(|o| o.identity == Some(id)))
        },
    )
}

/// The death-on-capture ("suicide pill") draw for operative `slot` of `owner` held by `captor`.
/// Captivity ticks and immediate captures use the same draw, so one capture rolls once per day.
pub fn capture_suicide_roll(day: u32, owner: CountryId, slot: u8, captor: u16) -> f64 {
    rng::unit(Stream::Operatives, &[2, u64::from(day), u64::from(owner.raw()), u64::from(slot), u64::from(captor)])
}
