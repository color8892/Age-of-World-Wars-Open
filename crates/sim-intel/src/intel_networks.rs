//! Anchored, per-state intelligence networks and bilateral operation tokens.
//! Native rates/weights are loaded; land graph propagation and source blending
//! are documented estimates where the public data does not expose the algorithm.
use crate::intel_visibility::country_intel_modifier;
use crate::operative_lifecycle::operative_traits;
use crate::operative_missions::{operative_counter_intelligence_rating, operative_mission_busy};
use crate::operative_recruitment::operative_skill_modifier;
use crate::world_view::IntelMut;
use crate::{IntelCommandError, IntelHost};
use aoww_save::Bin;
use aoww_types::CountryId;
use aoww_world::types::RunningOperation;
use aoww_world::{World, is_ally, state_has_core, state_holder, state_of_province, vp_of};
use std::collections::{BTreeMap, BTreeSet};

const NONE: u16 = CountryId::NONE.raw();
#[cfg(any(test, feature = "test-support"))]
use aoww_intel::networks::MAX_STRENGTH;
pub use aoww_intel::networks::{GeographicNetwork, IntelNetworkState, MICRO, NetworkAgent, NetworkNode, strength};

pub fn intel_network_quiet(w: &World, owner: CountryId, target: u16) -> bool {
    w.intel.network_state.is_quiet(owner.raw(), target)
}
pub fn can_quiet_intel_network(w: &World, owner: CountryId, target: u16) -> Result<(), IntelCommandError> {
    if !network_pair_valid(w, owner, target) || !w.intel.network_state.is_established(owner.raw(), target) {
        return Err(IntelCommandError::forbidden("quiet mission requires an established network with assigned operatives"));
    }
    Ok(())
}
/// Retained local strength, including quiet networks. Static intelligence,
/// operation eligibility and anchor qualification use this geographic value;
/// passive state combat modifiers gate quiet separately below.
pub fn intel_network_strength_in(w: &World, owner: CountryId, target: u16, state: u16) -> f64 {
    if !network_pair_valid(w, owner, target) || w.st.states.get(state as usize).is_none() || state_holder(w, state as usize) != target {
        return 0.0;
    }
    w.intel.network_state.node_strength(owner.raw(), target, state)
}
pub fn network_operation_strength(w: &World, owner: CountryId, target: u16) -> u16 {
    aoww_types::cast::f64_to_u16(network_operation_strength_exact(w, owner, target).floor())
}
pub fn network_operation_strength_exact(w: &World, owner: CountryId, target: u16) -> f64 {
    w.intel
        .network_state
        .network(owner.raw(), target)
        .into_iter()
        .flat_map(|r| &r.nodes)
        .map(|n| intel_network_strength_in(w, owner, target, n.state))
        .fold(0.0, f64::max)
}
pub fn network_operative_posted(w: &World, owner: CountryId, target: u16, slot: u8) -> bool {
    w.intel
        .network_state
        .network(owner.raw(), target)
        .is_some_and(|n| n.agents.iter().any(|a| a.slot == slot && network_agent_live(w, n, a)))
}
pub fn network_anchor_eligible(w: &World, owner: CountryId, target: u16, state: u16) -> bool {
    let Some(s) = w.st.states.get(state as usize) else {
        return false;
    };
    if !network_pair_valid(w, owner, target) || state_holder(w, state as usize) != target {
        return false;
    }
    let r = &w.st.intel_data.network_rules;
    let highest = s
        .provinces
        .iter()
        .filter(|&&p| w.controller.get(p as usize) == Some(&aoww_types::CountryId(target)))
        .map(|&p| vp_of(w, p as usize))
        .max()
        .unwrap_or(0);
    highest as f64 >= r.number("INTEL_NETWORK_MIN_VP_TO_TARGET")
        || intel_network_strength_in(w, owner, target, state) >= r.number("INTEL_NETWORK_MIN_STRENGTH_TO_TARGET")
}
pub fn can_assign_network_at(w: &World, owner: CountryId, target: u16, state: u16, slots: &[u8]) -> Result<(), IntelCommandError> {
    if !network_anchor_eligible(w, owner, target, state) {
        return Err(IntelCommandError::forbidden(
            "network requires a controlled state with an eligible victory point or existing local strength",
        ));
    }
    let a = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created)
        .ok_or(IntelCommandError::forbidden("intelligence agency is not ready"))?;
    if slots.is_empty() || slots.iter().enumerate().any(|(i, s)| slots.get(..i).is_some_and(|prefix| prefix.contains(s))) {
        return Err(IntelCommandError::invalid("select unique operative slots"));
    }
    for &slot in slots {
        if operative_mission_busy(w, owner, slot) {
            return Err(IntelCommandError::conflict("operative is assigned to a persistent mission"));
        }
        if !a.operatives.iter().any(|o| o.slot == slot && o.ready && o.captured.is_none()) {
            return Err(IntelCommandError::forbidden("operative is not ready"));
        }
        if a.operations.iter().any(|op| op.operatives.contains(&slot) && (op.def != u16::MAX || op.target != target)) {
            return Err(IntelCommandError::conflict("operative is already assigned elsewhere"));
        }
    }
    Ok(())
}
pub fn intel_network_coverage(w: &World, owner: CountryId, target: u16) -> f64 {
    let r = &w.st.intel_data.network_rules;
    let threshold = r.number("INTEL_NETWORK_MIN_STRENGTH_FOR_STATE_TO_COUNT_TOWARD_NATIONAL_COVERAGE");
    let mut controlled = 0.0;
    let mut controlled_covered = 0.0;
    let mut cores = 0.0;
    let mut core_covered = 0.0;
    let mut worth = 0.0;
    let mut worth_covered = 0.0;
    for (i, s) in w.st.states.iter().enumerate() {
        let held = state_holder(w, i) == target;
        let covered = held && intel_network_strength_in(w, owner, target, aoww_types::cast::to_u16(i)) > threshold;
        if held {
            controlled += 1.0;
            if covered {
                controlled_covered += 1.0;
            }
            let vp = s
                .provinces
                .iter()
                .filter(|&&p| w.controller.get(p as usize) == Some(&aoww_types::CountryId(target)))
                .map(|&p| vp_of(w, p as usize).max(0) as f64)
                .sum::<f64>();
            worth += vp;
            if covered {
                worth_covered += vp;
            }
        }
        if state_has_core(w, CountryId(target), i) {
            cores += 1.0;
            if covered {
                core_covered += 1.0;
            }
        }
    }
    let fraction = |n: f64, d: f64| if d > 0.0 { n / d } else { 0.0 };
    (fraction(controlled_covered, controlled) * r.number("INTEL_NETWORK_NATIONAL_COVERAGE_CONTROLLED_STATES_WEIGHT")
        + fraction(core_covered, cores) * r.number("INTEL_NETWORK_NATIONAL_COVERAGE_CORE_STATES_WEIGHT")
        + fraction(worth_covered, worth) * r.number("INTEL_NETWORK_NATIONAL_COVERAGE_OWNED_WORTH_WEIGHT"))
    .clamp(0.0, 1.0)
}
pub fn has_operation_token(w: &World, owner: CountryId, target: u16, id: &str) -> bool {
    network_pair_valid(w, owner, target) && w.intel.network_state.has_token(owner.raw(), target, id)
}
pub fn operation_token_targeted_bonus(w: &World, id: &str) -> Result<(f32, f32, f32), String> {
    let def = w.st.intel_data.token_defs.get(id).ok_or("unknown operation token")?;
    let mut bonus = [0.0f64; 3];
    for modifier in &def.targeted_modifiers {
        let values = if let Some(script) = w.st.intel_data.static_modifier_scripts.get(modifier) {
            script
                .items
                .iter()
                .map(|item| {
                    Ok((
                        item.key.clone().ok_or("targeted modifier key missing")?,
                        item.value.as_f64().ok_or("targeted modifier value unresolved")?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?
        } else {
            w.st.intel_data
                .static_modifiers
                .get(modifier)
                .ok_or_else(|| format!("unknown targeted modifier: {modifier}"))?
                .iter()
                .map(|(key, value)| (key.clone(), *value as f64))
                .collect()
        };
        for (key, value) in values {
            let slot = match key.as_str() {
                "attack_bonus_against" => 0,
                "defense_bonus_against" => 1,
                "breakthrough_bonus_against" => 2,
                _ => return Err(format!("unsupported token targeted modifier: {modifier}.{key}")),
            };
            if !value.is_finite() {
                return Err(format!("non-finite token targeted modifier: {modifier}.{key}"));
            }
            if let Some(b) = bonus.get_mut(slot) {
                *b += value;
                if !b.is_finite() || b.abs() > f32::MAX as f64 {
                    return Err("token targeted modifier sum overflow".into());
                }
            }
        }
    }
    Ok((aoww_types::cast::f64_to_f32(bonus[0]), aoww_types::cast::f64_to_f32(bonus[1]), aoww_types::cast::f64_to_f32(bonus[2])))
}

pub fn set_intel_network_quiet(w: &mut World, owner: CountryId, target: u16, quiet: bool) -> Result<(), IntelCommandError> {
    can_quiet_intel_network(w, owner, target)?;
    assert!(w.intel.network_state.set_quiet(owner.raw(), target, quiet), "validated network");
    Ok(())
}

fn network_pair_valid(w: &World, owner: CountryId, target: u16) -> bool {
    owner != target && w.alive.get(owner.index()) == Some(&true) && w.alive.get(target as usize) == Some(&true)
}

fn network_agent_live(w: &World, row: &GeographicNetwork, agent: &NetworkAgent) -> bool {
    network_pair_valid(w, CountryId(row.owner), row.target)
        && w.st.states.get(agent.anchor as usize).is_some()
        && state_holder(w, agent.anchor as usize) == row.target
        && w.people.agency.get(row.owner as usize).and_then(Option::as_ref).is_some_and(|a| {
            a.created
                && a.operatives.iter().any(|o| o.slot == agent.slot && o.identity == agent.identity && o.ready && o.captured.is_none())
                && a.operations.iter().any(|op| op.def == u16::MAX && op.target == row.target && op.operatives.contains(&agent.slot))
        })
}

pub fn assign_network_at(w: &mut World, owner: CountryId, target: u16, state: u16, slots: &[u8]) -> Result<(), IntelCommandError> {
    can_assign_network_at(w, owner, target, state, slots)?;
    let a = w
        .people
        .agency
        .get_mut(owner.index())
        .and_then(Option::as_mut)
        .ok_or(IntelCommandError::forbidden("intelligence agency is not ready"))?;
    let agents: Vec<_> = slots
        .iter()
        .map(|&slot| NetworkAgent { slot, identity: a.operatives.iter().find(|o| o.slot == slot).and_then(|o| o.identity), anchor: state })
        .collect();
    // The existing persistent mission remains the single source of busy-slot/XP truth.
    for op in a.operations.iter_mut().filter(|op| op.def == u16::MAX && op.target == target) {
        op.operatives.retain(|s| !slots.contains(s));
    }
    a.operations.retain(|op| op.def != u16::MAX || !op.operatives.is_empty());
    a.operations.push(RunningOperation { def: u16::MAX, target, days_left: 0, operatives: slots.to_vec() });
    w.intel.network_state.post_agents(owner.raw(), target, agents);
    Ok(())
}

pub fn forget_network_operative(w: &mut World, owner: CountryId, slot: u8) {
    w.intel.network_state.forget_operative(owner.raw(), slot);
}

pub fn recall_intel_network(w: &mut World, owner: CountryId, target: u16) {
    w.intel.network_state.recall(owner.raw(), target);
}

pub fn clear_intel_network_country(w: &mut World, country: CountryId) {
    clear_intel_network_country_in(&mut crate::world_view::split(w).0, country);
}

fn clear_intel_network_country_in(m: &mut IntelMut, country: CountryId) {
    m.intel.network_state.clear_country(country.raw());
    for agency in m.agency.iter_mut().flatten() {
        agency.operations.retain(|op| op.def != u16::MAX || op.target != country);
        agency.networks.retain(|&(t, _)| t != country);
    }
}

fn network_state_graph(w: &World, target: u16) -> Vec<Vec<u16>> {
    let mut graph = vec![Vec::new(); w.st.states.len()];
    for (s, state) in w.st.states.iter().enumerate() {
        if state_holder(w, s) != target {
            continue;
        }
        let mut adj = Vec::new();
        for &p in &state.provinces {
            if !w.st.is_land(p as usize) || w.controller.get(p as usize) != Some(&aoww_types::CountryId(target)) {
                continue;
            }
            for &q in w.st.map.neighbors(p as usize) {
                if !w.st.is_land(q as usize) || w.controller.get(q as usize) != Some(&aoww_types::CountryId(target)) {
                    continue;
                }
                let Some(t) = state_of_province(w, q) else {
                    continue;
                };
                if t < graph.len() && t != s && state_holder(w, t) == target {
                    adj.push(aoww_types::cast::to_u16(t));
                }
            }
        }
        adj.sort_unstable();
        adj.dedup();
        if let Some(slot) = graph.get_mut(s) {
            *slot = adj;
        }
    }
    graph
}

fn network_operative_gain(host: &dyn IntelHost, w: &World, owner: CountryId, agent: &NetworkAgent) -> Option<f64> {
    let r = &w.st.intel_data.network_rules;
    let mut additive = country_intel_modifier(host, w, owner, "intel_network_gain")?
        + operative_skill_modifier(w, owner, agent.slot, "intel_network_gain");
    let mut factor = country_intel_modifier(host, w, owner, "intel_network_gain_factor")?;
    additive += host.geographic_state_modifier(w, agent.anchor as usize, "intel_network_gain");
    factor += host.geographic_state_modifier(w, agent.anchor as usize, "intel_network_gain_factor");
    for id in operative_traits(w, owner, agent.slot) {
        let Some(t) = w.st.intel_data.operative_traits.get(&id) else {
            continue;
        };
        if t.unsupported.iter().any(|k| matches!(k.as_str(), "intel_network_gain" | "intel_network_gain_factor")) {
            return None;
        }
        additive += t.modifiers.get("intel_network_gain").copied().unwrap_or(0.0) as f64;
        factor += t.modifiers.get("intel_network_gain_factor").copied().unwrap_or(0.0) as f64;
    }
    for id in w.state_grid.state_dynamic_mods.get(agent.anchor as usize).into_iter().flatten() {
        let Some(block) = w.st.intel_data.visibility.dynamic_modifiers.get(id) else {
            continue;
        };
        let relevant = block
            .items
            .iter()
            .filter(|i| matches!(i.key.as_deref(), Some("intel_network_gain" | "intel_network_gain_factor")))
            .collect::<Vec<_>>();
        if relevant.is_empty() {
            continue;
        }
        if let Some(enable) = block.get("enable").and_then(|v| v.as_block()) {
            match host.state_scope_trigger(w, enable, owner, agent.anchor as usize) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
        }
        for item in relevant {
            // Unresolved state variables cannot silently become a zero bonus.
            let value = item.value.as_f64().filter(|n| n.is_finite())?;
            if item.key.as_deref() == Some("intel_network_gain") {
                additive += value;
            } else {
                factor += value;
            }
        }
    }
    let mut gain = (r.number("OPERATIVE_BASE_INTEL_NETWORK_GAIN") + additive).max(0.0) * (1.0 + factor).max(0.0);
    let cap = r.number("OPERATIVE_MAX_INTEL_NETWORK_GAIN");
    if cap >= 0.0 {
        gain = gain.min(cap);
    }
    gain.is_finite().then_some(gain)
}

pub fn tick_intel_networks(host: &dyn IntelHost, w: &mut World) {
    let mut rows = std::mem::take(&mut w.intel.network_state.networks);
    let mut graph_cache: BTreeMap<u16, Vec<Vec<u16>>> = BTreeMap::new();
    for row in &mut rows {
        let lost = row.agents.iter().filter(|a| !network_agent_live(w, row, a)).map(|a| a.slot).collect::<Vec<_>>();
        row.agents.retain(|a| !lost.contains(&a.slot));
        drop_lost_network_operatives_in(&mut crate::world_view::split(w).0, CountryId(row.owner), row.target, &lost);
        if !network_pair_valid(w, CountryId(row.owner), row.target) || row.last_day.is_some_and(|d| d >= w.day) {
            continue;
        }
        if row.quiet && !row.agents.is_empty() {
            row.last_day = Some(w.day);
            continue;
        }
        if row.agents.is_empty() {
            row.quiet = false;
        }
        let graph = graph_cache.entry(row.target).or_insert_with(|| network_state_graph(w, row.target));
        let r = &w.st.intel_data.network_rules;
        let mut anchors: BTreeMap<u16, Vec<f64>> = BTreeMap::new();
        for agent in &row.agents {
            if let Some(g) = network_operative_gain(host, w, CountryId(row.owner), agent) {
                anchors.entry(agent.anchor).or_default().push(g);
            }
        }
        let gains = aoww_intel::networks::spread_anchor_gains(
            graph,
            anchors,
            r.number("INTEL_NETWORK_OPERATIVE_GAIN_STACKING_FACTOR"),
            r.number("INTEL_NETWORK_GAIN_DECAY_PER_STEP_FACTOR"),
        );
        let old: BTreeMap<_, _> = row.nodes.iter().map(|n| (n.state, n.strength_micro as f64 / MICRO)).collect();
        let candidates: BTreeSet<_> = old
            .keys()
            .copied()
            .chain(gains.iter().enumerate().filter(|(_, g)| **g > 0.0).map(|(s, _)| aoww_types::cast::to_u16(s)))
            .collect();
        let occupied_gain = occupied_tag_gains(w, row.target, &candidates, &gains, &old);
        let counter_intel_base = r.number("INTEL_NETWORK_BASE_STRENGTH_TARGET_COUNTERINTELLIGENCE_OFFSET")
            + r.number("INTEL_NETWORK_BASE_STRENGTH_TARGET_COUNTERINTELLIGENCE_FACTOR")
                * operative_counter_intelligence_rating(host, w, row.target);
        let link_threshold = r.number("INTEL_NETWORK_MIN_STRENGTH_TO_LINK_SUBNETWORKS");
        let mut anchor_counts: BTreeMap<u16, usize> = BTreeMap::new();
        for agent in &row.agents {
            *anchor_counts.entry(agent.anchor).or_default() += 1;
        }
        let mut visited = vec![false; graph.len()];
        let mut component_people: Vec<Option<usize>> = vec![None; graph.len()];
        let mut nodes = Vec::new();
        for s in candidates {
            let su = s as usize;
            let previous = old.get(&s).copied().unwrap_or(0.0);
            let gain_s = gains.get(su).copied().unwrap_or(0.0);
            let delta = if state_holder(w, su) != row.target {
                r.number("INTEL_NETWORK_GAIN_RATE_ON_WRONG_CONTROLLER")
            } else if gain_s == 0.0 {
                r.number("INTEL_NETWORK_GAIN_RATE_ON_OUT_OF_RANGE")
            } else {
                let adjacency =
                    graph.get(su).into_iter().flatten().map(|n| (old.get(n).copied().unwrap_or(0.0) - previous).max(0.0)).sum::<f64>()
                        * r.number("INTEL_NETWORK_GAIN_FROM_ADJACENCY_FACTOR");
                // Native links only positive-strength neighbors. Separate disconnected anchors do not inflate each other's target.
                let people = if old.get(&s).copied().unwrap_or(0.0) <= link_threshold {
                    anchor_counts.get(&s).copied().unwrap_or(0)
                } else if let Some(count) = component_people.get(su).copied().flatten() {
                    count
                } else {
                    if let Some(v) = visited.get_mut(su) {
                        *v = true;
                    }
                    let mut component = vec![s];
                    let mut head = 0;
                    while let Some(&t) = component.get(head) {
                        head += 1;
                        for &next in graph.get(t as usize).into_iter().flatten() {
                            if !visited.get(next as usize).copied().unwrap_or(true)
                                && old.get(&next).copied().unwrap_or(0.0) > link_threshold
                            {
                                if let Some(v) = visited.get_mut(next as usize) {
                                    *v = true;
                                }
                                component.push(next);
                            }
                        }
                    }
                    let count: usize = component.iter().map(|u| anchor_counts.get(u).copied().unwrap_or(0)).sum();
                    for u in component {
                        if let Some(slot) = component_people.get_mut(u as usize) {
                            *slot = Some(count);
                        }
                    }
                    count
                };
                let target =
                    (counter_intel_base + people as f64 * r.number("INTEL_NETWORK_STRENGTH_TARGET_OFFSET_PER_OPERATIVE")).clamp(0.0, 100.0);
                let owner_raw = w.state_owner.get(su).map_or(NONE, |c| c.raw());
                let occupied_factor = occupied_gain.get(&owner_raw).copied().unwrap_or(0.0)
                    + if state_holder(w, su) == row.target && row.owner != row.target && !is_ally(w, row.owner, row.target) {
                        host.direct_state_occupied_modifier(w, su, "enemy_intel_network_gain_factor_over_occupied_tag")
                    } else {
                        0.0
                    };
                if previous > target {
                    r.number("INTEL_NETWORK_STRENGTH_DECAY_WHEN_ABOVE_TARGET")
                } else {
                    ((gain_s + adjacency) * (1.0 + occupied_factor).max(0.0)).min((target - previous).max(0.0))
                }
            };
            let value = strength(previous + delta);
            if value > 0 {
                nodes.push(NetworkNode { state: s, strength_micro: value });
            }
        }
        row.nodes = nodes;
        row.last_day = Some(w.day);
    }
    rows.retain(|n| network_pair_valid(w, CountryId(n.owner), n.target) && (!n.agents.is_empty() || !n.nodes.is_empty()));
    w.intel.network_state.networks = rows;
    w.intel.network_state.tokens.retain(|n| w.alive.get(n.owner as usize) == Some(&true) && w.alive.get(n.target as usize) == Some(&true));
}

/// Take operatives lost from a network off the owner's network operation, and drop that operation once empty.
fn drop_lost_network_operatives_in(m: &mut IntelMut, owner: CountryId, target: u16, lost: &[u8]) {
    if let Some(a) = m.agency.get_mut(owner.index()).and_then(Option::as_mut) {
        for op in a.operations.iter_mut().filter(|op| op.def == u16::MAX && op.target == target) {
            op.operatives.retain(|s| !lost.contains(s));
        }
        a.operations.retain(|op| op.def != u16::MAX || !op.operatives.is_empty());
    }
}

fn occupied_tag_gains(w: &World, target: u16, candidates: &BTreeSet<u16>, gains: &[f64], old: &BTreeMap<u16, f64>) -> BTreeMap<u16, f64> {
    let mut seen = BTreeSet::new();
    let mut active_factors: BTreeMap<u16, f64> = BTreeMap::new();
    for &s in candidates {
        if state_holder(w, s as usize) != target || gains.get(s as usize).copied().unwrap_or(0.0) == 0.0 {
            continue;
        }
        let Some(&original) = w.state_owner.get(s as usize) else {
            continue;
        };
        if original == NONE || original == target || !seen.insert(original) {
            continue;
        }
        let law = w.st.occupation_laws.laws.get(aoww_world::shared_reads::occupation_law_for(w, target, original.raw()) as usize);
        let factor = law.map_or(0.0, |law| law.enemy_intel_network_gain_factor_over_occupied_tag as f64);
        if factor != 0.0 {
            active_factors.insert(original.raw(), factor);
        }
    }
    if active_factors.is_empty() {
        return BTreeMap::new();
    }
    #[derive(Default)]
    struct TagCoverageAcc {
        states: f64,
        states_covered: f64,
        worth: f64,
        worth_covered: f64,
    }
    let rules = &w.st.intel_data.network_rules;
    let coverage_threshold = rules.number("INTEL_NETWORK_MIN_STRENGTH_FOR_STATE_TO_COUNT_TOWARD_NATIONAL_COVERAGE");
    let mut accs: BTreeMap<u16, TagCoverageAcc> = BTreeMap::new();
    for (s, state) in w.st.states.iter().enumerate() {
        let Some(&original) = w.state_owner.get(s) else {
            continue;
        };
        if !active_factors.contains_key(&original.raw()) || state_holder(w, s) != target {
            continue;
        }
        let acc = accs.entry(original.raw()).or_default();
        acc.states += 1.0;
        let vp = state
            .provinces
            .iter()
            .filter(|&&p| w.controller.get(p as usize) == Some(&aoww_types::CountryId(target)))
            .map(|&p| vp_of(w, p as usize).max(0) as f64)
            .sum::<f64>();
        acc.worth += vp;
        if u16::try_from(s).ok().and_then(|id| old.get(&id)).is_some_and(|&v| v > coverage_threshold) {
            acc.states_covered += 1.0;
            acc.worth_covered += vp;
        }
    }
    let ratio = |n: f64, d: f64| if d > 0.0 { n / d } else { 0.0 };
    let states_weight = rules.number("INTEL_NETWORK_OCCUPIED_TAG_STATES_WEIGHT");
    let worth_weight = rules.number("INTEL_NETWORK_OCCUPIED_TAG_WORTH_WEIGHT");
    active_factors
        .into_iter()
        .map(|(original, factor)| {
            let acc = accs.remove(&original).unwrap_or_default();
            let coverage = (ratio(acc.states_covered, acc.states) * states_weight + ratio(acc.worth_covered, acc.worth) * worth_weight)
                .clamp(0.0, 1.0);
            (original, factor * coverage)
        })
        .collect()
}

/// Native threshold activates each static network modifier once. Quiet and
/// dormant nodes never contribute. Multiple friendly networks do not duplicate it.
pub fn intel_network_state_modifier_value(w: &World, actor: u16, state: usize, key: &str) -> Option<f64> {
    if w.alive.get(actor as usize) != Some(&true) || state >= w.st.states.len() {
        return None;
    }
    let threshold = w.st.intel_data.network_rules.number("INTEL_NETWORK_STATE_MODIFIER_STRENGTH_THRESHOLD");
    let mut bonus = false;
    let mut penalty = false;
    for network in &w.intel.network_state.networks {
        let strength = intel_network_strength_in(w, CountryId(network.owner), network.target, aoww_types::cast::to_u16(state));
        if network.quiet || strength <= 0.0 || state_holder(w, state) != network.target || strength < threshold {
            continue;
        }
        bonus |= is_ally(w, actor, network.owner);
        penalty |= is_ally(w, actor, network.target);
    }
    let mut total = 0.0;
    for (active, name) in [(bonus, "intel_network_state_level_bonus"), (penalty, "intel_network_state_level_penalty")] {
        if !active {
            continue;
        }
        for (modifier, value) in w.st.intel_data.static_modifiers.get(name).into_iter().flatten().filter(|(modifier, _)| modifier == key) {
            let _ = modifier;
            if !value.is_finite() {
                return None;
            }
            total += *value as f64;
        }
    }
    Some(total)
}

pub fn network_intel_levels(w: &World, owner: CountryId, target: u16) -> [f64; 4] {
    if !network_pair_valid(w, owner, target) {
        return [0.0; 4];
    }
    let Some(row) = w.intel.network_state.networks.iter().find(|n| n.owner == owner && n.target == target) else {
        return [0.0; 4];
    };
    let nodes = row.nodes.iter().filter(|n| state_holder(w, n.state as usize) == target).collect::<Vec<_>>();
    if nodes.is_empty() {
        return [0.0; 4];
    }
    let mean = nodes.iter().map(|n| n.strength_micro as f64 / MICRO).sum::<f64>() / nodes.len() as f64 / 100.0;
    let r = &w.st.intel_data.visibility.sources;
    let coverage = intel_network_coverage(w, owner, target);
    let has_port = nodes.iter().any(|n| {
        w.st.states.get(n.state as usize).is_some_and(|st| {
            st.provinces
                .iter()
                .any(|&p| w.controller.get(p as usize) == Some(&aoww_types::CountryId(target)) && aoww_world::naval_base_level(w, p) > 0)
        })
    });
    std::array::from_fn(|i| {
        // The navy fallback is explicit in NIntel; source blend is an engine estimate.
        let value = if i == 2 && !has_port { r.network_naval_coverage_factor } else { r.network_values.get(i).copied().unwrap_or(0.0) };
        (value * mean * coverage * r.network_coverage_factor).min(r.network_maximums.get(i).copied().unwrap_or(0.0))
    })
}

pub fn add_operation_token(w: &mut World, owner: CountryId, target: u16, id: &str) -> bool {
    if !network_pair_valid(w, owner, target) || !w.st.intel_data.token_defs.contains_key(id) {
        return false;
    }
    w.intel.network_state.insert_token(owner.raw(), target, id)
}

pub fn remove_operation_token(w: &mut World, owner: CountryId, target: u16, id: &str) -> bool {
    w.intel.network_state.remove_token(owner.raw(), target, id)
}

pub fn complete_operation_tokens(w: &mut World, owner: CountryId, op: &RunningOperation) {
    let Some(def) = w.st.intel_data.operations.get(op.def as usize) else {
        return;
    };
    let consumed = def.consumed_tokens.clone();
    let awarded = def.awarded_tokens.clone();
    for id in consumed {
        remove_operation_token(w, owner, op.target, &id);
    }
    for id in awarded {
        add_operation_token(w, owner, op.target, &id);
    }
}

pub fn operation_token_intel_levels(w: &World, owner: CountryId, target: u16) -> [f64; 4] {
    if !network_pair_valid(w, owner, target) {
        return [0.0; 4];
    }
    let mut levels = [0.0; 4];
    for token in w.intel.network_state.tokens_between(owner.raw(), target) {
        if let Some(def) = w.st.intel_data.token_defs.get(&token.id)
            && let Some(category) = def.category
            && let Some(slot) = levels.get_mut(category.index())
        {
            *slot += def.intel_gain;
        }
    }
    std::array::from_fn(|i| {
        levels.get(i).copied().unwrap_or(0.0).min(w.st.intel_data.visibility.sources.token_maximums.get(i).copied().unwrap_or(0.0))
    })
}

pub fn operation_tokens_targeted_combat(w: &World, owner: CountryId, target: u16) -> Result<(f32, f32, f32), String> {
    if !network_pair_valid(w, owner, target) {
        return Ok((0.0, 0.0, 0.0));
    }
    let mut sum = [0.0f64; 3];
    for token in w.intel.network_state.tokens_between(owner.raw(), target) {
        let (a, d, b) = operation_token_targeted_bonus(w, &token.id)?;
        for (slot, value) in sum.iter_mut().zip([a, d, b]) {
            *slot += value as f64;
            if !slot.is_finite() || slot.abs() > f32::MAX as f64 {
                return Err("targeted token bonus sum overflow".into());
            }
        }
    }
    Ok((aoww_types::cast::f64_to_f32(sum[0]), aoww_types::cast::f64_to_f32(sum[1]), aoww_types::cast::f64_to_f32(sum[2])))
}

fn network_state_valid(w: &World, state: &IntelNetworkState) -> bool {
    state.is_valid(
        w.st.n_countries,
        w.st.states.len(),
        w.day,
        |r, a| {
            w.people.agency.get(r.owner as usize).and_then(Option::as_ref).is_some_and(|agency| {
                agency.operatives.iter().any(|o| o.slot == a.slot && o.identity == a.identity)
                    && agency.operations.iter().any(|op| op.def == u16::MAX && op.target == r.target && op.operatives.contains(&a.slot))
            })
        },
        |id| w.st.intel_data.token_defs.contains_key(id),
    )
}

pub fn state_intel_networks(w: &mut World, b: &mut Bin) {
    let mut state = if b.writing() { w.intel.network_state.clone() } else { IntelNetworkState::default() };
    b.item(&mut state);
    if b.is_err() {
        return;
    }
    if !network_state_valid(w, &state) {
        b.fail("invalid geographic intelligence network or target token identity");
        return;
    }
    if !b.writing() {
        w.intel.network_state = state;
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn completed_network_fixture(w: &mut World, owner: CountryId, target: u16, tokens: &[&str]) {
    let state = (0..w.st.states.len()).find(|&s| state_holder(w, s) == target).expect("fixture target controls a state") as u16;
    w.intel.network_state.networks.retain(|n| n.owner != owner || n.target != target);
    w.intel.network_state.networks.push(GeographicNetwork {
        owner: owner.raw(),
        target,
        nodes: vec![NetworkNode { state, strength_micro: MAX_STRENGTH }],
        last_day: Some(w.day),
        ..Default::default()
    });
    w.intel.network_state.networks.sort_by_key(|n| (n.owner, n.target));
    w.intel.network_state.tokens.retain(|t| t.owner != owner || t.target != target);
    for id in tokens {
        assert!(add_operation_token(w, owner, target, id), "fixture token definition exists");
    }
}
