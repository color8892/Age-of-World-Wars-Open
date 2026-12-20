//! Identity-bound persistent operative missions, bilateral influence and discovery.
//! Native defines govern rates, caps, diminishing returns and coverage gates.
//! Detection score composition and faction request scoring are documented estimates.
use crate::intel_networks::{intel_network_coverage, intel_network_quiet, intel_network_strength_in, network_operative_posted};
use crate::intel_visibility::country_intel_modifier;
use crate::operative_events::operative_mission_spotted_in_state;
use crate::operative_lifecycle::accrue_operative_experience;
use crate::operative_recruitment::operative_modifier;
use crate::{IntelCommandError, IntelHost};
use aoww_country::politics::Ideology;
use aoww_save::Bin;
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
const NONE: u16 = CountryId::NONE.raw();
use aoww_world::{World, is_ally, state_has_core, state_holder, state_of_province, vp_of};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub use aoww_intel::missions::micro;
pub use aoww_intel::missions::{BilateralMissionInfluence, OperativeMissionKind, OperativeMissionPost, OperativeMissionState};
use aoww_intel::missions::{InfluenceCaps, MICRO, stacked};

pub fn operative_mission_busy(w: &World, owner: CountryId, slot: u8) -> bool {
    w.intel.operative_mission_state.missions.iter().any(|p| p.owner == owner && p.slot == slot && operative_mission_live(w, p))
}
pub fn operative_assigned_mission(w: &World, owner: CountryId, slot: u8) -> Option<(&'static str, u16, Option<u16>)> {
    w.intel
        .operative_mission_state
        .missions
        .iter()
        .find(|p| p.owner == owner && p.slot == slot && operative_mission_live(w, p))
        .and_then(|p| OperativeMissionKind::from_code(p.kind).map(|kind| (kind.id(), p.target, p.state)))
}
pub fn can_assign_operative_mission(
    w: &World,
    owner: CountryId,
    slot: u8,
    mission: u8,
    target: u16,
    state: Option<u16>,
) -> Result<(), IntelCommandError> {
    let kind = OperativeMissionKind::from_code(mission).ok_or(IntelCommandError::invalid("unknown operative mission"))?;
    if w.alive.get(owner.index()) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return Err(IntelCommandError::forbidden("mission requires live countries"));
    }
    let agency = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created)
        .ok_or(IntelCommandError::forbidden("completed agency required"))?;
    if agency.building.is_some() {
        return Err(IntelCommandError::forbidden("missions pause during agency upgrades"));
    }
    if !agency.operatives.iter().any(|o| o.slot == slot && o.ready && o.captured.is_none()) {
        return Err(IntelCommandError::forbidden("operative is not ready"));
    }
    if agency.operations.iter().any(|op| op.operatives.contains(&slot)) || operative_mission_busy(w, owner, slot) {
        return Err(IntelCommandError::conflict("operative is already assigned; recall first"));
    }
    if kind == OperativeMissionKind::CounterIntelligence {
        if state.is_some() || !is_ally(w, owner.raw(), target) {
            return Err(IntelCommandError::forbidden("counter intelligence requires home or allied country and no state"));
        }
    } else {
        if owner == target {
            return Err(IntelCommandError::forbidden("foreign mission requires another country"));
        }
        let state = state.ok_or(IntelCommandError::invalid("foreign mission requires a target state"))?;
        if w.st.states.get(state as usize).is_none() || state_holder(w, state as usize) != target {
            return Err(IntelCommandError::forbidden("mission state is not controlled by target"));
        }
        if kind == OperativeMissionKind::BoostIdeology {
            let minimum = w.st.intel_data.mission_rules.number("MIN_NATIONAL_COVERAGE_FOR_BOOST_IDEOLOGY");
            if intel_network_strength_in(w, owner, target, state) <= 0.0 || intel_network_coverage(w, owner, target) < minimum {
                return Err(IntelCommandError::forbidden("boost ideology requires an active network with sufficient coverage"));
            }
        }
    }
    Ok(())
}
pub fn operative_agency_defense(host: &dyn IntelHost, w: &World, target: u16) -> f64 {
    let rating = operative_counter_intelligence_rating(host, w, target);
    let rules = &w.st.intel_data.mission_rules;
    (rules.number("COUNTER_INTELLIGENCE_TO_DEFENSE_LOG_FACTOR") * rating.ln_1p()
        + rating / rules.number("COUNTER_INTELLIGENCE_TO_DEFENSE_DIVISOR"))
    .max(0.0)
}
pub fn operative_trade_influence(w: &World, owner: CountryId, target: u16) -> f64 {
    if w.alive.get(owner.index()) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return 0.0;
    }
    w.intel
        .operative_mission_state
        .influence
        .iter()
        .find(|p| p.owner == owner && p.target == target)
        .map_or(0.0, |p| p.trade_micro as f64 / MICRO)
}
/// Pressure is shared by the faction represented by the mission; values are
/// acceptance score points and world tension fraction respectively.
pub fn operative_diplomatic_pressure(w: &World, owner: CountryId, target: u16) -> (f64, f64) {
    if w.alive.get(owner.index()) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return (0.0, 0.0);
    }
    let group = operative_mission_group(w, owner);
    let mut score = 0_u64;
    let mut tension = 0_u64;
    for row in &w.intel.operative_mission_state.influence {
        if row.target == target
            && row.pressure_group == group
            && operative_mission_group(w, CountryId(row.owner)) == group
            && w.alive.get(row.owner as usize) == Some(&true)
        {
            score += row.pressure_micro as u64;
            tension += row.tension_micro as u64;
        }
    }
    let rules = &w.st.intel_data.mission_rules;
    (
        (score as f64 / MICRO).min(rules.number("DIPLOMATIC_PRESSURE_MAX_AI_ACCEPTANCE_SCORE_INCREASE")),
        (tension as f64 / MICRO).min(rules.number("DIPLOMATIC_PRESSURE_MAX_TENSION_REQUIREMENTS_DECREASE")),
    )
}

/// Native factors/offsets are applied to the detection score, then the native
/// global factor turns it into a daily chance. Score composition is an estimate
/// because the game exposes constants and descriptions, not this algorithm.
pub fn operative_mission_detection_chance(
    host: &dyn IntelHost,
    w: &World,
    owner: CountryId,
    slot: u8,
    target: u16,
    state: u16,
    mission: Option<u8>,
) -> f64 {
    if owner == target
        || w.alive.get(owner.index()) != Some(&true)
        || w.alive.get(target as usize) != Some(&true)
        || w.st.states.get(state as usize).is_none()
        || state_holder(w, state as usize) != target
    {
        return 0.0;
    }
    let r = &w.st.intel_data.mission_rules;
    let quiet = mission.is_none() && intel_network_quiet(w, owner, target);
    let (size, strength, coverage) = operative_subnetwork(w, owner, target, state);
    let national = intel_network_coverage(w, owner, target);
    let index = match mission {
        Some(code) => match OperativeMissionKind::from_code(code) {
            Some(kind) => kind.detection_index(),
            None => return 0.0,
        },
        // Network agents roll with the native quiet-network factor while
        // the pair's network is quiet, the build factor otherwise. The
        // vanilla values coincide (both 1.0); modded defines separate them.
        None if quiet => 2,
        None => 1,
    };
    // These four native gates explicitly concern operatives building
    // networks. Quiet networks retain geographic coverage and static intel;
    // actual coverage and subnetwork nodes supply the existing score.
    // Skip these build-only gates and consume the native quiet
    // factor (index 2); the overall detection formula remains an estimate.
    if mission.is_none()
        && !quiet
        && ((size as f64) < r.number("INTEL_NETWORK_MIN_SUB_NETWORK_SIZE_FOR_DETECTION")
            || national < r.number("INTEL_NETWORK_MIN_NATIONAL_COVERAGE_FOR_DETECTION")
            || coverage < r.number("INTEL_NETWORK_MIN_SUB_NETWORK_NATIONAL_COVERAGE_FOR_DETECTION")
            || strength < r.number("INTEL_NETWORK_MIN_SUB_NETWORK_STRENGTH_FOR_DETECTION"))
    {
        return 0.0;
    }
    let defense = operative_agency_defense(host, w, target);
    let scale = (defense * r.number("INTEL_NETWORK_INTELLIGENCE_AGENCY_DEFENSE_DETECTION_SCALE_FACTOR"))
        .clamp(1.0, r.number("INTEL_NETWORK_MAX_INTELLIGENCE_AGENCY_DEFENSE_DETECTION_SCALE_FACTOR"));
    let score = defense * r.number("INTEL_NETWORK_INTELLIGENCE_AGENCY_DEFENSE_TO_DETECTION_FACTOR")
        + national * r.number("INTEL_NETWORK_NATIONAL_COVERAGE_TO_DETECTION_CHANCE_FACTOR")
        + strength * r.number("INTEL_NETWORK_SUB_NETWORK_STRENGTH_TO_DETECTION_CHANCE_FACTOR")
        + coverage * r.number("INTEL_NETWORK_SUB_NETWORK_NATIONAL_COVERAGE_TO_DETECTION_CHANCE_FACTOR");
    let Some(own_factor) = country_intel_modifier(host, w, owner, "own_operative_detection_chance_factor") else {
        return 0.0;
    };
    let Some(enemy_factor) = country_intel_modifier(host, w, CountryId(target), "enemy_operative_detection_chance_factor") else {
        return 0.0;
    };
    let Some(own_offset) = country_intel_modifier(host, w, owner, "own_operative_detection_chance") else {
        return 0.0;
    };
    let Some(enemy_offset) = country_intel_modifier(host, w, CountryId(target), "enemy_operative_detection_chance") else {
        return 0.0;
    };
    // Engine rule: an occupied state's compliance thresholds add theirs.
    let enemy_offset = enemy_offset + host.occupation_threshold_modifier(w, state as usize, "enemy_operative_detection_chance") as f64;
    // Engine rule (docs/country.md#detection-modifiers): in a state the
    // target occupies, its occupation law's offset and its own
    // `..._over_occupied_tag` modifiers also apply.
    let original = w.state_owner.get(state as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
    let (enemy_offset, occupied_factor) = if original != NONE && original != target && state_holder(w, state as usize) == target {
        let law =
            w.st.occupation_laws
                .laws
                .get(aoww_world::shared_reads::occupation_law_for(w, target, original.raw()) as usize)
                .map_or(0.0, |l| l.enemy_operative_detection_chance_over_occupied_tag as f64);
        let Some(offset) = country_intel_modifier(host, w, CountryId(target), "enemy_operative_detection_chance_over_occupied_tag") else {
            return 0.0;
        };
        let Some(factor) = country_intel_modifier(host, w, CountryId(target), "enemy_operative_detection_chance_factor_over_occupied_tag")
        else {
            return 0.0;
        };
        (enemy_offset + law + offset, factor)
    } else {
        (enemy_offset, 0.0)
    };
    let factor =
        (1.0 + own_factor + enemy_factor + occupied_factor + operative_modifier(w, owner, slot, "own_operative_detection_chance_factor"))
            .max(0.0);
    ((score * scale * r.detection_factors.get(index).copied().unwrap_or(1.0) * factor + own_offset + enemy_offset)
        * r.number("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR"))
    .clamp(0.0, 1.0)
}
pub fn operative_mission_daily_effect(
    host: &dyn IntelHost,
    w: &World,
    owner: CountryId,
    slot: u8,
    mission: u8,
    target: u16,
    state: Option<u16>,
) -> (f64, f64) {
    let Some(kind) = OperativeMissionKind::from_code(mission) else {
        return (0.0, 0.0);
    };
    let r = &w.st.intel_data.mission_rules;
    let modifier = operative_modifier(w, owner, slot, kind.modifier());
    let factor = (1.0 + modifier + country_intel_modifier(host, w, owner, kind.modifier()).unwrap_or(0.0)).max(0.0);
    match kind {
        OperativeMissionKind::CounterIntelligence => (
            (r.number("OPERATIVE_BASE_INTEL_AGENCY_DEFENSE") + modifier).max(0.0)
                * if owner == target { 1.0 } else { r.number("COUNTER_INTELLIGENCE_FOREIGN_AGENT_FACTOR") },
            0.0,
        ),
        OperativeMissionKind::ControlTrade => (r.number("OPERATIVE_BASE_CONTROL_TRADE_DRIFT") * factor, 0.0),
        OperativeMissionKind::DiplomaticPressure => (
            r.number("OPERATIVE_BASE_DIPLOMATIC_PRESSURE_AI_ACCEPTANCE_SCORE_DRIFT") * factor,
            r.number("OPERATIVE_BASE_DIPLOMATIC_PRESSURE_TENSION_REQUIREMENTS_DRIFT") * factor,
        ),
        OperativeMissionKind::BoostIdeology => {
            let coverage = state.map_or(0.0, |s| operative_subnetwork(w, owner, target, s).2);
            if intel_network_coverage(w, owner, target) < r.number("MIN_NATIONAL_COVERAGE_FOR_BOOST_IDEOLOGY") {
                return (0.0, 0.0);
            }
            let mut drift =
                (r.number("OPERATIVE_BASE_BOOST_IDEOLOGY") * factor * coverage * r.number("BOOST_IDEOLOGY_NATIONAL_COVERAGE_FACTOR")
                    - operative_agency_defense(host, w, target) * r.number("BOOST_IDEOLOGY_DEFENSE_FACTOR"))
                .max(0.0);
            let cap = r.number("BOOST_IDEOLOGY_MAX_DRIFT_BY_OPERATIVE");
            if cap >= 0.0 {
                drift = drift.min(cap);
            }
            (drift, 0.0)
        }
    }
}

/// Flat counter intelligence modifiers add to the national rating. Operative
/// traits are flat contributions of posted counter intelligence agents only.
pub fn operative_counter_intelligence_rating(host: &dyn IntelHost, w: &World, target: u16) -> f64 {
    if w.alive.get(target as usize) != Some(&true) {
        return 0.0;
    }
    let rules = &w.st.intel_data.mission_rules;
    let values = w
        .intel
        .operative_mission_state
        .missions
        .iter()
        .filter(|p| p.target == target && p.kind == 0 && operative_mission_active(w, p))
        .map(|p| {
            let foreign = if p.owner == target { 1.0 } else { rules.number("COUNTER_INTELLIGENCE_FOREIGN_AGENT_FACTOR") };
            (rules.number("OPERATIVE_BASE_INTEL_AGENCY_DEFENSE")
                + operative_modifier(w, CountryId(p.owner), p.slot, "intelligence_agency_defense"))
            .max(0.0)
                * foreign
        })
        .collect();
    (rules.number("BASE_COUNTER_INTELLIGENCE_RATING")
        + country_intel_modifier(host, w, CountryId(target), "intelligence_agency_defense").unwrap_or(0.0)
        + stacked(values, rules.number("COUNTER_INTELLIGENCE_STACKING_FACTOR")))
    .max(0.0)
}

/// Score uses the current faction relationship and pressure, with the old
/// categorical acceptance retained exactly when no pressure exists.
pub fn operative_faction_pressure_accepts(w: &World, recruiter: u16, target: u16, already_accepts: bool) -> bool {
    if already_accepts {
        return true;
    }
    let pressure = operative_diplomatic_pressure(w, CountryId(recruiter), target).0;
    // The prototype previously rejected all different-ideology requests.
    // Using a 20-point reluctance gives the native capped score a real role
    // without replacing its country AI strategy; this threshold is an estimate.
    pressure >= w.st.intel_data.mission_rules.number("DIPLOMATIC_PRESSURE_MAX_AI_ACCEPTANCE_SCORE_INCREASE") && pressure > 0.0
}

pub fn operative_faction_tension_allowed(host: &dyn IntelHost, w: &World, recruiter: u16, joining: u16) -> bool {
    if w.alive.get(recruiter as usize) != Some(&true) || w.alive.get(joining as usize) != Some(&true) {
        return false;
    }
    // The native tension restriction does not block a country already at
    // war from entering a faction. The command retains all existing war,
    // faction membership and country-rule checks around this helper.
    if w.wars.any(joining) {
        return true;
    }
    let Some(limit) = country_intel_modifier(host, w, CountryId(joining), "join_faction_tension_limit") else {
        return false;
    };
    let Some(native_modifier) = country_intel_modifier(host, w, CountryId(joining), "join_faction_tension") else {
        return false;
    };
    let Some(ideology) = w.politics.ideology.get(joining as usize) else {
        return false;
    };
    let party = match ideology {
        Ideology::Democratic => 0,
        Ideology::Fascism => 1,
        Ideology::Communism => 2,
        Ideology::Neutrality => 3,
    };
    let limit = w.st.intel_data.mission_rules.base_join_tension.get(party).copied().unwrap_or(0.0) + native_modifier + limit;
    let reduction = operative_diplomatic_pressure(w, CountryId(recruiter), joining).1;
    w.statecraft.world_tension.tension as f64 / 1000.0 + 0.000_000_1 >= (limit - reduction).max(0.0)
}

fn operative_mission_group(w: &World, owner: CountryId) -> u16 {
    w.diplomacy.factions.leader.get(owner.index()).copied().flatten().unwrap_or(owner.raw())
}

fn operative_mission_live(w: &World, post: &OperativeMissionPost) -> bool {
    if w.alive.get(post.owner as usize) != Some(&true) || w.alive.get(post.target as usize) != Some(&true) {
        return false;
    }
    let Some(kind) = OperativeMissionKind::from_code(post.kind) else {
        return false;
    };
    if kind == OperativeMissionKind::CounterIntelligence {
        if post.state.is_some() || !is_ally(w, post.owner, post.target) {
            return false;
        }
    } else if post.owner == post.target
        || post.state.is_none_or(|s| w.st.states.get(s as usize).is_none() || state_holder(w, s as usize) != post.target)
    {
        return false;
    }
    w.people.agency.get(post.owner as usize).and_then(Option::as_ref).is_some_and(|agency| {
        agency.created
            && agency.operatives.iter().any(|o| o.slot == post.slot && o.identity == post.identity && o.ready && o.captured.is_none())
            && !agency.operations.iter().any(|op| op.operatives.contains(&post.slot))
    })
}

fn operative_mission_active(w: &World, post: &OperativeMissionPost) -> bool {
    operative_mission_live(w, post)
        && w.people.agency.get(post.owner as usize).and_then(Option::as_ref).is_some_and(|a| a.building.is_none())
}

pub fn clear_operative_mission(w: &mut World, owner: CountryId, slot: u8) {
    w.intel.operative_mission_state.missions.retain(|p| p.owner != owner || p.slot != slot);
}

pub fn clear_operative_mission_country(w: &mut World, country: CountryId) {
    w.intel.operative_mission_state.missions.retain(|p| p.owner != country && p.target != country);
    w.intel.operative_mission_state.influence.retain(|p| p.owner != country && p.target != country);
}

pub fn assign_operative_mission(
    w: &mut World,
    owner: CountryId,
    slot: u8,
    mission: u8,
    target: u16,
    state: Option<u16>,
) -> Result<(), IntelCommandError> {
    can_assign_operative_mission(w, owner, slot, mission, target, state)?;
    let identity = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .and_then(|a| a.operatives.iter().find(|o| o.slot == slot))
        .ok_or_else(|| IntelCommandError::not_found("operative not found"))?
        .identity;
    clear_operative_mission(w, owner, slot);
    let key = (owner.raw(), slot);
    let post = OperativeMissionPost { owner: owner.raw(), slot, identity, kind: mission, target, state };
    match w.intel.operative_mission_state.missions.binary_search_by_key(&key, |p| (p.owner, p.slot)) {
        Err(i) => w.intel.operative_mission_state.missions.insert(i, post),
        Ok(i) => {
            if let Some(slot) = w.intel.operative_mission_state.missions.get_mut(i) {
                *slot = post;
            }
        }
    }
    Ok(())
}

/// Positive, currently controlled network nodes connected over land form a
/// subnetwork. No sea link or dormant/lost node contributes to local coverage.
pub fn operative_subnetwork(w: &World, owner: CountryId, target: u16, anchor: u16) -> (usize, f64, f64) {
    if w.st.states.get(anchor as usize).is_none() || state_holder(w, anchor as usize) != target {
        return (0, 0.0, 0.0);
    }
    let threshold = w.st.intel_data.network_rules.number("INTEL_NETWORK_MIN_STRENGTH_TO_LINK_SUBNETWORKS");
    let Some(row) = w.intel.network_state.networks.iter().find(|n| n.owner == owner && n.target == target) else {
        return (0, 0.0, 0.0);
    };
    let nodes: BTreeMap<_, _> = row
        .nodes
        .iter()
        .filter(|n| state_holder(w, n.state as usize) == target && n.strength_micro as f64 / MICRO > threshold)
        .map(|n| (n.state, n.strength_micro as f64 / MICRO))
        .collect();
    if !nodes.contains_key(&anchor) {
        return (0, 0.0, 0.0);
    }
    let mut linked = BTreeSet::from([anchor]);
    let mut queue = VecDeque::from([anchor]);
    while let Some(s) = queue.pop_front() {
        let Some(st) = w.st.states.get(s as usize) else {
            continue;
        };
        for &p in &st.provinces {
            if !w.st.is_land(p as usize) || w.controller.get(p as usize) != Some(&aoww_types::CountryId(target)) {
                continue;
            }
            for &q in w.st.map.neighbors(p as usize) {
                if !w.st.is_land(q as usize) || w.controller.get(q as usize) != Some(&aoww_types::CountryId(target)) {
                    continue;
                }
                if let Some(t) = state_of_province(w, q)
                    && nodes.contains_key(&aoww_types::cast::to_u16(t))
                    && state_holder(w, t) == target
                    && linked.insert(aoww_types::cast::to_u16(t))
                {
                    queue.push_back(aoww_types::cast::to_u16(t));
                }
            }
        }
    }
    let mut held = 0.0;
    let mut held_covered = 0.0;
    let mut cores = 0.0;
    let mut core_covered = 0.0;
    let mut worth = 0.0;
    let mut worth_covered = 0.0;
    for (s, state) in w.st.states.iter().enumerate() {
        let covered = linked.contains(&aoww_types::cast::to_u16(s));
        if state_holder(w, s) == target {
            held += 1.0;
            if covered {
                held_covered += 1.0;
            }
            let vp = state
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
        if state_has_core(w, CountryId(target), s) {
            cores += 1.0;
            if covered {
                core_covered += 1.0;
            }
        }
    }
    let fraction = |n: f64, d: f64| if d > 0.0 { n / d } else { 0.0 };
    let rules = &w.st.intel_data.network_rules;
    let coverage = fraction(held_covered, held) * rules.number("INTEL_NETWORK_NATIONAL_COVERAGE_CONTROLLED_STATES_WEIGHT")
        + fraction(core_covered, cores) * rules.number("INTEL_NETWORK_NATIONAL_COVERAGE_CORE_STATES_WEIGHT")
        + fraction(worth_covered, worth) * rules.number("INTEL_NETWORK_NATIONAL_COVERAGE_OWNED_WORTH_WEIGHT");
    let strength = linked.iter().filter_map(|s| nodes.get(s)).sum::<f64>() / linked.len() as f64;
    (linked.len(), strength, coverage.clamp(0.0, 1.0))
}

pub fn tick_operative_missions(host: &dyn IntelHost, w: &mut World) {
    let mut posts = std::mem::take(&mut w.intel.operative_mission_state.missions);
    posts.retain(|p| operative_mission_live(w, p));
    w.intel.operative_mission_state.missions = posts;
    w.intel
        .operative_mission_state
        .influence
        .retain(|p| w.alive.get(p.owner as usize) == Some(&true) && w.alive.get(p.target as usize) == Some(&true));
    if w.intel.operative_mission_state.last_day.is_some_and(|d| d >= w.day) {
        return;
    }
    let network_agents: Vec<_> = w
        .intel
        .network_state
        .networks
        .iter()
        .flat_map(|n| {
            n.agents
                .iter()
                .filter(|a| network_operative_posted(w, CountryId(n.owner), n.target, a.slot))
                .map(|a| (n.owner, a.slot, a.identity, n.target, a.anchor))
        })
        .collect();
    if w.intel.operative_mission_state.missions.is_empty()
        && w.intel.operative_mission_state.influence.is_empty()
        && network_agents.is_empty()
    {
        return;
    }
    let active: Vec<_> = w.intel.operative_mission_state.missions.iter().filter(|p| operative_mission_active(w, p)).cloned().collect();
    let r = w.st.intel_data.mission_rules.clone();
    let mut trade: BTreeMap<(u16, u16), Vec<f64>> = BTreeMap::new();
    let mut pressure: BTreeMap<(u16, u16), Vec<(u16, u8, f64, f64)>> = BTreeMap::new();
    let mut ideology: BTreeMap<(u16, usize), Vec<f64>> = BTreeMap::new();
    for p in &active {
        let Some(kind) = OperativeMissionKind::from_code(p.kind) else {
            continue;
        };
        let (first, second) = operative_mission_daily_effect(host, w, CountryId(p.owner), p.slot, p.kind, p.target, p.state);
        match kind {
            OperativeMissionKind::CounterIntelligence => {}
            OperativeMissionKind::ControlTrade => trade.entry((p.owner, p.target)).or_default().push(first),
            OperativeMissionKind::DiplomaticPressure => pressure
                .entry((operative_mission_group(w, CountryId(p.owner)), p.target))
                .or_default()
                .push((p.owner, p.slot, first, second)),
            OperativeMissionKind::BoostIdeology => {
                if let Some(ideo) = w.politics.ideology.get(p.owner as usize) {
                    let party = match ideo {
                        Ideology::Democratic => 0,
                        Ideology::Fascism => 1,
                        Ideology::Communism => 2,
                        Ideology::Neutrality => 3,
                    };
                    ideology.entry((p.target, party)).or_default().push(first);
                }
            }
        }
        let xp = aoww_types::cast::f64_to_u64((r.number(kind.xp_rule()) * 1000.0).round().max(0.0));
        accrue_operative_experience(host, w, CountryId(p.owner), p.slot, p.target, kind.id(), None, xp);
    }
    let mut pressure_drift: BTreeMap<(u16, u16), (f64, f64)> = BTreeMap::new();
    for ((group, target), mut values) in pressure {
        // Native ranks are per faction. Stable owner/slot ties avoid float-
        // order changes when multiple countries contribute equal agents.
        values.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| (a.0, a.1).cmp(&(b.0, b.1))));
        for (rank, (_, _, score, _)) in values.iter().enumerate() {
            pressure_drift.entry((group, target)).or_default().0 +=
                score * r.number("DIPLOMATIC_PRESSURE_OPERATIVE_STACKING_FACTOR").powi(aoww_types::cast::to_i32(rank));
        }
        values.sort_by(|a, b| b.3.total_cmp(&a.3).then_with(|| (a.0, a.1).cmp(&(b.0, b.1))));
        for (rank, (_, _, _, tension)) in values.iter().enumerate() {
            pressure_drift.entry((group, target)).or_default().1 +=
                tension * r.number("DIPLOMATIC_PRESSURE_OPERATIVE_STACKING_FACTOR").powi(aoww_types::cast::to_i32(rank));
        }
    }
    let keys: BTreeSet<_> = w
        .intel
        .operative_mission_state
        .influence
        .iter()
        .map(|p| (p.owner, p.target))
        .chain(trade.keys().copied())
        .chain(pressure_drift.keys().copied())
        .collect();
    let mut influence = std::mem::take(&mut w.intel.operative_mission_state.influence)
        .into_iter()
        .map(|p| ((p.owner, p.target), p))
        .collect::<BTreeMap<_, _>>();
    for (owner, target) in keys {
        let group = operative_mission_group(w, CountryId(owner));
        let row = influence.entry((owner, target)).or_insert(BilateralMissionInfluence {
            owner,
            target,
            pressure_group: group,
            ..Default::default()
        });
        if row.pressure_group != group {
            row.pressure_micro = 0;
            row.tension_micro = 0;
            row.pressure_group = group;
        }
        if let Some(values) = trade.remove(&(owner, target)) {
            row.trade_micro = row
                .trade_micro
                .saturating_add(micro(stacked(values, r.number("CONTROL_TRADE_STACKING_FACTOR"))))
                .min(micro(r.number("CONTROL_TRADE_MAX_INFLUENCE")));
        } else {
            row.trade_micro = row.trade_micro.saturating_sub(micro(r.number("CONTROL_TRADE_INFLUENCE_DAILY_DECAY")));
        }
        if let Some((score, tension)) = pressure_drift.get(&(owner, target)) {
            row.pressure_micro = row
                .pressure_micro
                .saturating_add(micro(*score))
                .min(micro(r.number("DIPLOMATIC_PRESSURE_MAX_AI_ACCEPTANCE_SCORE_INCREASE")));
            row.tension_micro = row
                .tension_micro
                .saturating_add(micro(*tension))
                .min(micro(r.number("DIPLOMATIC_PRESSURE_MAX_TENSION_REQUIREMENTS_DECREASE")));
        } else {
            row.pressure_micro = row.pressure_micro.saturating_sub(micro(r.number("DIPLOMATIC_PRESSURE_AI_ACCEPTANCE_SCORE_DECAY")));
            row.tension_micro = row.tension_micro.saturating_sub(micro(r.number("DIPLOMATIC_PRESSURE_TENSION_REQUIREMENTS_DECAY")));
        }
    }
    w.intel.operative_mission_state.influence =
        influence.into_values().filter(|p| p.trade_micro > 0 || p.pressure_micro > 0 || p.tension_micro > 0).collect();
    // Apply all countries' daily ideology effects together. The same four-
    // party proportional normalization used by add_popularity preserves mass
    // without making the result depend on the order of foreign countries.
    let mut changes: BTreeMap<u16, [f64; 4]> = BTreeMap::new();
    for ((target, party), values) in ideology {
        if let Some(slot) = changes.entry(target).or_default().get_mut(party) {
            *slot = stacked(values, r.number("BOOST_IDEOLOGY_DRIFT_STACKING_FACTOR")) / 100.0;
        }
    }
    for (target, delta) in changes {
        if delta.iter().all(|&value| value == 0.0) {
            continue;
        }
        let Some(p) = w.politics.popularity.get_mut(target as usize) else {
            continue;
        };
        let old = *p;
        let mut next = old;
        for (party, (&delta_p, &old_p)) in delta.iter().zip(old.iter()).enumerate() {
            let add = delta_p.min((1.0 - old_p).max(0.0));
            if let Some(slot) = next.get_mut(party) {
                *slot += add;
            }
            let rest = (1.0 - old_p).max(0.0);
            for (other, (next_o, &old_o)) in next.iter_mut().zip(old.iter()).enumerate() {
                if other != party {
                    *next_o -= if rest > 0.0 { add * old_o / rest } else { add / 3.0 };
                }
            }
        }
        next.iter_mut().for_each(|v| *v = v.max(0.0));
        let total: f64 = next.iter().sum();
        if total > 0.0 {
            for (dst, src) in p.iter_mut().zip(next.iter()) {
                *dst = *src / total;
            }
        }
    }
    let mut detection = network_agents.into_iter().map(|(o, s, identity, t, a)| (o, s, identity, t, a, None)).collect::<Vec<_>>();
    detection.extend(active.iter().filter_map(|p| p.state.map(|s| (p.owner, p.slot, p.identity, p.target, s, Some(p.kind)))));
    detection.sort_by_key(|p| (p.0, p.1));
    for (owner, slot, identity, target, state, kind) in detection {
        let chance = operative_mission_detection_chance(host, w, CountryId(owner), slot, target, state, kind);
        let keys = [4, u64::from(w.day), u64::from(owner), u64::from(slot), u64::from(target), identity.unwrap_or(u64::MAX)];
        if chance <= 0.0 || rng::unit(Stream::Operatives, &keys) >= chance {
            continue;
        }
        let live = w
            .people
            .agency
            .get(owner as usize)
            .and_then(Option::as_ref)
            .is_some_and(|a| a.operatives.iter().any(|o| o.slot == slot && o.identity == identity && o.ready && o.captured.is_none()));
        if !live {
            continue;
        }
        let mission = match kind.and_then(OperativeMissionKind::from_code) {
            Some(kind) => kind.id(),
            None if intel_network_quiet(w, CountryId(owner), target) => "quiet_intel_network",
            None => "build_intel_network",
        };
        operative_mission_spotted_in_state(host, w, CountryId(owner), slot, target, state as usize, mission);
    }
    w.intel.operative_mission_state.last_day = Some(w.day);
}

fn operative_mission_state_valid(w: &World, state: &OperativeMissionState) -> bool {
    let r = &w.st.intel_data.mission_rules;
    let caps = InfluenceCaps {
        trade: micro(r.number("CONTROL_TRADE_MAX_INFLUENCE")),
        pressure: micro(r.number("DIPLOMATIC_PRESSURE_MAX_AI_ACCEPTANCE_SCORE_INCREASE")),
        tension: micro(r.number("DIPLOMATIC_PRESSURE_MAX_TENSION_REQUIREMENTS_DECREASE")),
    };
    state.is_valid(w.st.n_countries, w.st.states.len(), w.day, caps, |p| {
        w.people.agency.get(p.owner as usize).and_then(Option::as_ref).is_some_and(|a| {
            a.created
                && a.operatives.iter().any(|o| o.slot == p.slot && o.identity == p.identity)
                && !a.operations.iter().any(|op| op.operatives.contains(&p.slot))
        })
    })
}

pub fn state_operative_missions(w: &mut World, b: &mut Bin) {
    let mut state = if b.writing() { w.intel.operative_mission_state.clone() } else { OperativeMissionState::default() };
    b.item(&mut state);
    if b.is_err() {
        return;
    }
    if !operative_mission_state_valid(w, &state) {
        b.fail("invalid persistent operative mission identity or influence");
        return;
    }
    if !b.writing() {
        w.intel.operative_mission_state = state;
    }
}
