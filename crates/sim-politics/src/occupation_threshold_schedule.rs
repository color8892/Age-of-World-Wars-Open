//! Engine rule (docs/country.md#occupation-threshold-schedule): the daily
//! schedule of the resistance/compliance threshold book and its state
//! modifier consumer. Identities come from the engine's resisting country,
//! not the native candidate selection; the stored identity and eligibility
//! caches are left untouched (`resisting_country` reads the identity).
use super::{BTreeMap, CountryId, FULL, NONE, PoliticsHost, World, is_ally, state_has_core, state_holder};
use aoww_world::occupation_runtime::{ActivePair, CoreOccupationGroup, CountryPair, StateThresholdContext};
use std::sync::atomic::{AtomicBool, Ordering};

static REPORTED: AtomicBool = AtomicBool::new(false);

/// After the daily compliance and resistance change: install each state's
/// occupation context, end the memberships of contexts that no longer
/// apply (running their disable effects), rebuild the core groups and
/// refresh every group with today's values. A refresh error leaves the
/// already committed membership and is reported once per process.
pub fn schedule_occupation_thresholds(w: &mut World, host: &dyn PoliticsHost) {
    let n = w.st.states.len();
    if w.occupation.occupation_runtime.states.len() != n {
        return;
    }
    let mut errors = Vec::new();
    let mut members: BTreeMap<CountryPair, Vec<u32>> = BTreeMap::new();
    for i in 0..n {
        let occupier = state_holder(w, i);
        let occupied = aoww_world::inspection::resisting_country(w, i);
        let eligible = occupier != NONE
            && occupied != NONE
            && occupied != occupier
            && !state_has_core(w, CountryId(occupier), i)
            && host.resists(w, i, CountryId(occupier));
        let pair = eligible.then_some(CountryPair { occupier, occupied });
        if let Some(pair) = pair {
            members.entry(pair).or_default().push(aoww_types::cast::to_u32(i));
        }
        let current = w.occupation.occupation_runtime.states.get(i).and_then(|s| s.thresholds.as_ref()).map(|t| t.countries);
        if current != Some(pair) {
            if let Some(Some(old)) = current
                && let Err(e) =
                    host.refresh_occupation_threshold_pair(w, Some(i), CountryId(old.occupier), old.occupied, i64::MIN, i64::MIN)
            {
                errors.push(e);
            }
            if let Some(state_runtime) = w.occupation.occupation_runtime.states.get_mut(i) {
                state_runtime.thresholds = Some(StateThresholdContext { countries: pair, active: Default::default() });
            }
        }
    }
    let ended: Vec<CountryPair> = w
        .occupation
        .occupation_runtime
        .groups
        .iter()
        .flatten()
        .filter(|g| g.active.is_some() && !members.contains_key(&g.countries))
        .map(|g| g.countries)
        .collect();
    for countries in ended {
        if let Err(e) =
            host.refresh_occupation_threshold_pair(w, None, CountryId(countries.occupier), countries.occupied, i64::MIN, i64::MIN)
        {
            errors.push(e);
        }
    }
    // Groups follow today's contexts; a continuing group keeps its
    // membership history, a new one starts empty.
    let old = w.occupation.occupation_runtime.groups.take().unwrap_or_default();
    let groups: Vec<CoreOccupationGroup> = members
        .into_iter()
        .map(|(countries, members)| {
            let active = old.iter().find(|g| g.countries == countries).and_then(|g| g.active.clone()).unwrap_or_default();
            CoreOccupationGroup { countries, members, active: Some(active) }
        })
        .collect();
    let pairs: Vec<CountryPair> = groups.iter().map(|g| g.countries).collect();
    w.occupation.occupation_runtime.groups = Some(groups);
    for countries in pairs {
        if let Err(e) = host.refresh_occupation_threshold_group(w, CountryId(countries.occupier), countries.occupied) {
            errors.push(e);
        }
    }
    // The shared regional book settles laws, thresholds and local access
    // together; this scheduler is no longer an independent manpower issuer.
    if let Err(reason) = host.reconcile_state_recruitment(w) {
        errors.push(reason);
    }
    if let Some(first) = errors.first()
        && !REPORTED.swap(true, Ordering::Relaxed)
    {
        host.diag_msg(&format!("occupation threshold refresh: {} error(s), first: {}", errors.len(), first));
    }
}

/// Sum of `key` over the state modifiers of the thresholds active for the
/// state's current occupier: its own state thresholds and its group's core
/// thresholds. Non-numeric values contribute nothing.
pub fn occupation_threshold_modifier(w: &World, host: &dyn PoliticsHost, state: usize, key: &str) -> f32 {
    let direct = aoww_types::cast::f64_to_f32(host.geographic_state_modifier(w, state, key));
    let Some(context) = w.occupation.occupation_runtime.states.get(state).and_then(|r| r.thresholds.as_ref()) else { return direct };
    let Some(pair) = context.countries.filter(|p| p.occupier == state_holder(w, state)) else { return direct };
    direct + threshold_sum(w, state, pair, key)
}

/// `key` over the thresholds active for `pair` in the state's context and
/// group, whoever holds the state now.
fn threshold_sum(w: &World, state: usize, pair: CountryPair, key: &str) -> f32 {
    let Some(context) = w.occupation.occupation_runtime.states.get(state).and_then(|r| r.thresholds.as_ref()) else { return 0.0 };
    if context.countries != Some(pair) {
        return 0.0;
    }
    let group = w
        .occupation
        .occupation_runtime
        .groups
        .iter()
        .flatten()
        .find(|g| g.countries == pair && g.members.contains(&aoww_types::cast::to_u32(state)))
        .and_then(|g| g.active.as_ref());
    let mut total = 0.0f64;
    for active in std::iter::once(&context.active).chain(group) {
        for entry in active.resistance.entries().iter().chain(active.compliance.entries()) {
            let value =
                w.st.occupation_laws
                    .resistance_compliance
                    .get(&entry.id)
                    .and_then(|d| d.state_modifier.as_ref())
                    .and_then(|m| m.get(key))
                    .and_then(|v| v.as_f64());
            total += value.unwrap_or(0.0);
        }
    }
    aoww_types::cast::f64_to_f32(total)
}

/// Narrow a batch to states with a possible source, preserving state order.
/// Rebuild from this immutable view, including changes made inside the hour.
/// The scalar readers still decide ownership, membership and numerical order.
fn candidate_states(w: &World, host: &dyn PoliticsHost, keys: &[&str]) -> impl Iterator<Item = usize> {
    let mut marked = vec![false; w.st.states.len()];
    host.mark_geographic_sources(w, keys, &mut marked);
    let matching: Vec<_> =
        w.st.occupation_laws
            .resistance_compliance
            .iter()
            .filter_map(|(id, definition)| {
                let block = definition.state_modifier.as_ref()?;
                keys.iter().any(|key| block.get(key).is_some()).then_some(id.as_str())
            })
            .collect();
    if !matching.is_empty() {
        let relevant = |active: &ActivePair| {
            active.resistance.entries().iter().chain(active.compliance.entries()).any(|entry| matching.contains(&entry.id.as_str()))
        };
        let book = &w.occupation.occupation_runtime;
        for (target, row) in marked.iter_mut().zip(&book.states) {
            if !*target && row.thresholds.as_ref().is_some_and(|context| relevant(&context.active)) {
                *target = true;
            }
        }
        for group in book.groups.iter().flatten() {
            if group.active.as_ref().is_some_and(relevant) {
                for &state in &group.members {
                    if let Some(target) = marked.get_mut(state as usize) {
                        *target = true;
                    }
                }
            }
        }
    }
    marked.into_iter().enumerate().filter_map(|(i, active)| active.then_some(i))
}

/// Local supply per province, with each occupied state's
/// `local_supplies_for_controller` applied (engine rule: the province's own
/// supply serves its controller).
pub fn effective_local_supply<'w>(w: &'w World, host: &dyn PoliticsHost) -> std::borrow::Cow<'w, [i32]> {
    let mut out = std::borrow::Cow::Borrowed(w.buildings.local_supply.as_slice());
    let sources = candidate_states(w, host, &["local_supplies_for_controller", "local_supplies"]);
    for state in sources.take_while(|&i| i < w.occupation.occupation_runtime.states.len()) {
        let factor = occupation_threshold_modifier(w, host, state, "local_supplies_for_controller");
        let flat = host.geographic_state_modifier(w, state, "local_supplies") * 100.0;
        if factor == 0.0 && flat == 0.0 {
            continue;
        }
        let scale = (1.0 + factor as f64).max(0.0);
        let supply = out.to_mut();
        if let Some(state_def) = w.st.states.get(state) {
            for &p in &state_def.provinces {
                if let Some(v) = supply.get_mut(p as usize) {
                    *v = aoww_types::cast::f64_to_i32(((*v as f64 + flat).max(0.0) * scale).round().clamp(0.0, i32::MAX as f64));
                }
            }
        }
    }
    out
}

/// Engine rule: per province of an occupied state, the holder's movement
/// speed factor, extra attrition and whether its rail redeployment is
/// disabled there. Returns `(province, holder, speed, attrition, no_rail)` sorted by
/// `(province, holder)`; states without such thresholds are left out.
pub fn controller_occupation_penalties_raw(w: &World, host: &dyn PoliticsHost) -> Vec<(u32, u16, f32, f32, bool)> {
    let mut out = Vec::new();
    let keys = [
        "army_speed_factor_for_controller",
        "attrition_for_controller",
        "disable_strategic_redeployment",
        "disable_strategic_redeployment_for_controller",
        "enemy_army_speed_factor",
        "enemy_attrition",
    ];
    for state in candidate_states(w, host, &keys) {
        let holder = state_holder(w, state);
        if holder == NONE {
            continue;
        }
        let speed = occupation_threshold_modifier(w, host, state, "army_speed_factor_for_controller");
        let attrition = occupation_threshold_modifier(w, host, state, "attrition_for_controller");
        let global_no_rail = host.geographic_state_modifier(w, state, "disable_strategic_redeployment") > 0.0;
        let no_rail =
            global_no_rail || occupation_threshold_modifier(w, host, state, "disable_strategic_redeployment_for_controller") > 0.0;
        if (speed != 0.0 || attrition != 0.0 || no_rail)
            && let Some(state_def) = w.st.states.get(state)
        {
            for &province in &state_def.provinces {
                out.push((province, holder, speed, attrition, no_rail));
            }
        }
        let enemy_speed = aoww_types::cast::f64_to_f32(host.geographic_state_modifier(w, state, "enemy_army_speed_factor"));
        let enemy_attrition = aoww_types::cast::f64_to_f32(host.geographic_state_modifier(w, state, "enemy_attrition"));
        // Preserve the original O(states) zero-source path. No per-country
        // scan occurs unless an actual geographic enemy/global key is live.
        if enemy_speed == 0.0 && enemy_attrition == 0.0 && !global_no_rail {
            continue;
        }
        for actor in 0..aoww_types::cast::to_u16(w.st.n_countries) {
            if actor == holder || w.alive.get(actor as usize) != Some(&true) {
                continue;
            }
            let enemy = w.wars.at_war(actor, holder) && !is_ally(w, actor, holder);
            if !enemy && !global_no_rail {
                continue;
            }
            let speed = if enemy { enemy_speed } else { 0.0 };
            let attrition = if enemy { enemy_attrition } else { 0.0 };
            if speed == 0.0 && attrition == 0.0 && !global_no_rail {
                continue;
            }
            if let Some(state_def) = w.st.states.get(state) {
                for &province in &state_def.provinces {
                    out.push((province, actor, speed, attrition, global_no_rail));
                }
            }
        }
    }
    out.sort_unstable_by_key(|p| (p.0, p.1));
    out
}

/// Engine rule: the share of a state's factories (of FULL) its controller
/// can use. Cores use all; occupied states the non-core cap plus the
/// occupation law's and active thresholds' `local_factories`.
pub fn controlled_factory_cap(w: &World, host: &dyn PoliticsHost, state: usize) -> i32 {
    let now = state_holder(w, state);
    if now == NONE {
        return 0;
    }
    if state_has_core(w, CountryId(now), state) {
        return aoww_types::cast::f64_to_i32(
            (FULL as f64 * (1.0 + host.geographic_state_modifier(w, state, "local_factories"))).round().clamp(0.0, FULL as f64),
        );
    }
    let law =
        w.st.occupation_laws
            .laws
            .get(crate::occupation::occupation_law_for(w, now, aoww_world::inspection::resisting_country(w, state)) as usize);
    let bonus = law.map_or(0.0, |l| l.local_factories) + occupation_threshold_modifier(w, host, state, "local_factories");
    (w.st.defines.non_core_efficiency_cap as i32).saturating_add(aoww_types::cast::f32_to_i32(bonus * FULL as f32)).clamp(0, FULL)
}

/// The occupation law's and active thresholds' `local_resources` for an
/// occupied state (zero for cores).
pub fn controlled_resource_bonus(w: &World, host: &dyn PoliticsHost, state: usize) -> f32 {
    let now = state_holder(w, state);
    if now == NONE {
        return 0.0;
    }
    if state_has_core(w, CountryId(now), state) {
        return aoww_types::cast::f64_to_f32(host.geographic_state_modifier(w, state, "local_resources"));
    }
    let law =
        w.st.occupation_laws
            .laws
            .get(crate::occupation::occupation_law_for(w, now, aoww_world::inspection::resisting_country(w, state)) as usize);
    law.map_or(0.0, |l| l.local_resources) + occupation_threshold_modifier(w, host, state, "local_resources")
}
