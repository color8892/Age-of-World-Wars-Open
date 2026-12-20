use crate::country_ai::state_building_slots;
use crate::country_ai::state_used_slots;
use crate::script::conditions::condition;
use crate::script::raids::script_unit;
use crate::script::tag_index;
use crate::script::{ConditionResult, NONE, OFFSITE_CIV, OFFSITE_MIL, Op, Scope, ScriptValue, World, cmp, continent_id, yes};
use crate::sim::CountryId;
use crate::sim::catalog_buildings::catalog_reserved_slots;

/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_military_and_buildings(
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
        ("has_land_fort", scope) => ConditionResult::Handled({
            let check = |fort: u8| {
                if yes(v) {
                    Some(fort > 0)
                } else if v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("no")) {
                    Some(fort == 0)
                } else {
                    let n = num()
                        .or_else(|| block().and_then(|b| b.get("level").and_then(|x| x.as_f64())))
                        .or_else(|| block().and_then(|b| b.get("size").and_then(|x| x.as_f64())))
                        .unwrap_or(1.0);
                    Some(cmp(fort as f64, op, n))
                }
            };
            match scope {
                Scope::State(i) => {
                    let max_fort = w.st.states.get(i).map_or(0, |st| {
                        st.provinces.iter().map(|&p| w.buildings.land_forts.get(p as usize).copied().unwrap_or(0)).max().unwrap_or(0)
                    });
                    check(max_fort)
                }
                Scope::Country(c) => {
                    let max_fort =
                        w.st.states
                            .iter()
                            .enumerate()
                            .filter(|&(i, _)| w.state_owner.get(i).is_some_and(|&owner| owner == c))
                            .flat_map(|(_, st)| st.provinces.iter())
                            .map(|&p| w.buildings.land_forts.get(p as usize).copied().unwrap_or(0))
                            .max()
                            .unwrap_or(0);
                    check(max_fort)
                }
                Scope::Character(ch) => condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw()))),
            }
        }),
        ("has_coastal_fort", scope) => ConditionResult::Handled({
            let check = |fort: u8| {
                if yes(v) {
                    Some(fort > 0)
                } else if v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("no")) {
                    Some(fort == 0)
                } else {
                    let n = num()
                        .or_else(|| block().and_then(|b| b.get("level").and_then(|x| x.as_f64())))
                        .or_else(|| block().and_then(|b| b.get("size").and_then(|x| x.as_f64())))
                        .unwrap_or(1.0);
                    Some(cmp(fort as f64, op, n))
                }
            };
            match scope {
                Scope::State(i) => {
                    let max_fort = w.st.states.get(i).map_or(0, |st| {
                        st.provinces.iter().map(|&p| w.buildings.coastal_forts.get(p as usize).copied().unwrap_or(0)).max().unwrap_or(0)
                    });
                    check(max_fort)
                }
                Scope::Country(c) => {
                    let max_fort =
                        w.st.states
                            .iter()
                            .enumerate()
                            .filter(|&(i, _)| w.state_owner.get(i).is_some_and(|&owner| owner == c))
                            .flat_map(|(_, st)| st.provinces.iter())
                            .map(|&p| w.buildings.coastal_forts.get(p as usize).copied().unwrap_or(0))
                            .max()
                            .unwrap_or(0);
                    check(max_fort)
                }
                Scope::Character(ch) => condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw()))),
            }
        }),
        ("has_air_base" | "air_base", scope) => ConditionResult::Handled({
            let check = |base: u8| {
                if yes(v) {
                    Some(base > 0)
                } else if v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("no")) {
                    Some(base == 0)
                } else {
                    let n = num()
                        .or_else(|| block().and_then(|b| b.get("level").and_then(|x| x.as_f64())))
                        .or_else(|| block().and_then(|b| b.get("size").and_then(|x| x.as_f64())))
                        .unwrap_or(1.0);
                    Some(cmp(base as f64, op, n))
                }
            };
            match scope {
                Scope::State(i) => {
                    let lvl = w.buildings.state_air_base.get(i).copied().unwrap_or(0);
                    check(lvl)
                }
                Scope::Country(c) => {
                    let max_base = (0..w.st.states.len())
                        .filter(|&i| w.state_owner.get(i).is_some_and(|&owner| owner == c))
                        .map(|i| w.buildings.state_air_base.get(i).copied().unwrap_or(0))
                        .max()
                        .unwrap_or(0);
                    check(max_base)
                }
                Scope::Character(ch) => condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw()))),
            }
        }),
        ("has_air_superiority", Scope::Country(c)) => ConditionResult::Handled({
            let has = w.war.zones.air_superiority.iter().any(|entry| matches!(entry, Some((dom, _)) if *dom == c));
            Some(has == yes(v))
        }),
        ("is_owned_and_controlled_by", Scope::State(i)) => ConditionResult::Handled(tag(v).map(|t| {
            w.st.states.get(i).is_some_and(|st| {
                w.state_owner.get(i).is_some_and(|&owner| owner == t)
                    && w.controller.get(st.capital as usize).is_some_and(|&ctrl| ctrl == t)
            })
        })),
        ("free_building_slots", Scope::State(_) | Scope::Country(_)) => ConditionResult::handled(|| {
            let b = block();
            let building = b.and_then(|blk| blk.get_str("building")).unwrap_or("industrial_complex");
            let locked = b.and_then(|blk| blk.get("include_locked")).is_some_and(yes);
            let size = b.and_then(|blk| blk.items.iter().find(|x| x.key.as_deref() == Some("size")));
            let target = size.and_then(|x| x.value.as_f64()).or_else(num).unwrap_or(1.0);
            let compare = |i: usize| {
                let free = script_building_capacity(w, i, building, locked);
                cmp(f64::from(free), size.map_or(op, |x| x.op), target)
            };
            match scope {
                Scope::State(i) => w.st.states.get(i).map(|_| compare(i)),
                Scope::Country(c) => Some((0..w.st.states.len()).any(|i| aoww_world::state_holder(w, i) == c && compare(i))),
                _ => None,
            }
        }),
        ("is_on_continent", scope) => ConditionResult::handled(|| {
            let target_name = v.as_str().or_else(|| block().and_then(|b| b.get_str("continent")))?;
            let target_id = continent_id(target_name)?;
            let is_match = match scope {
                Scope::State(i) => w.st.states.get(i).is_some_and(|st| {
                    st.provinces.iter().any(|&p| w.st.map.defs.get(p as usize).is_some_and(|d| d.continent == target_id))
                }),
                Scope::Country(c) => {
                    let cap = w.capital.get(c as usize).copied().filter(|&p| p != u32::MAX);
                    cap.and_then(|p| w.st.map.defs.get(p.index())).is_some_and(|d| d.continent == target_id)
                }
                Scope::Character(ch) => return condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => return condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => {
                    return script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw())));
                }
            };
            Some(is_match)
        }),
        ("is_in_home_area", Scope::State(i)) => ConditionResult::Handled({
            let cap = w.capital.get(root as usize).copied().filter(|&p| p != u32::MAX);
            let cap_cont = cap.and_then(|p| w.st.map.defs.get(p.index())).map(|d| d.continent);
            let st_cont =
                w.st.states.get(i).and_then(|st| st.provinces.iter().find_map(|&p| w.st.map.defs.get(p as usize).map(|d| d.continent)));
            wanted(cap_cont.is_some() && cap_cont == st_cont)
        }),
        ("has_dynamic_modifier", scope) => ConditionResult::handled(|| {
            let mod_name = v.as_str().or_else(|| block().and_then(|b| b.get_str("modifier")))?;
            let has = match scope {
                Scope::Country(c) => w.countries.country_dynamic_mods.get(c as usize).is_some_and(|m| m.contains(mod_name)),
                Scope::State(i) => w.state_grid.state_dynamic_mods.get(i).is_some_and(|m| m.contains(mod_name)),
                Scope::Character(ch) => return condition(w, key, op, v, root, Scope::Country(crate::script::character_country(w, ch))),
                Scope::Mio(m) => return condition(w, key, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m))),
                Scope::Unit(id) => {
                    return script_unit(w, id).and_then(|d| condition(w, key, op, v, root, Scope::Country(d.owner.raw())));
                }
            };
            Some(has)
        }),
        _ => ConditionResult::Unhandled,
    }
}

pub(in crate::script) fn owned_state_factory_sum(w: &World, c: u16, lk: &str) -> i32 {
    let n_states = w.st.states.len();
    let owners = w.state_owner.get(..n_states).unwrap_or_default();
    let offsite = w.buildings.offsite_buildings.get(c as usize);
    match lk {
        "num_of_civilian_factories" | "num_of_civilian_factories_available_for_projects" => {
            let mut civ = offsite.and_then(|o| o.get(OFFSITE_CIV)).copied().unwrap_or_default();
            for (&owner, &val) in owners.iter().zip(w.buildings.state_civ.get(..n_states).unwrap_or_default()) {
                if owner == c {
                    civ += val;
                }
            }
            civ
        }
        "num_of_military_factories" => {
            let mut mil = offsite.and_then(|o| o.get(OFFSITE_MIL)).copied().unwrap_or_default();
            for (&owner, &val) in owners.iter().zip(w.buildings.state_mil.get(..n_states).unwrap_or_default()) {
                if owner == c {
                    mil += val;
                }
            }
            mil
        }
        _ => {
            let mut total = offsite.and_then(|o| o.get(OFFSITE_CIV)).copied().unwrap_or_default()
                + offsite.and_then(|o| o.get(OFFSITE_MIL)).copied().unwrap_or_default();
            for (&owner, (&civ, &mil)) in owners.iter().zip(
                w.buildings
                    .state_civ
                    .get(..n_states)
                    .unwrap_or_default()
                    .iter()
                    .zip(w.buildings.state_mil.get(..n_states).unwrap_or_default()),
            ) {
                if owner == c {
                    total += civ + mil;
                }
            }
            total
        }
    }
}

pub(in crate::script) fn controlled_factories_count(w: &World, c: u16) -> f64 {
    let n_states = w.st.states.len();
    let mut n = 0i32;
    for (state, (&civ, (&mil, &dock))) in w.st.states.get(..n_states).unwrap_or_default().iter().zip(
        w.buildings.state_civ.get(..n_states).unwrap_or_default().iter().zip(
            w.buildings
                .state_mil
                .get(..n_states)
                .unwrap_or_default()
                .iter()
                .zip(w.buildings.state_dock.get(..n_states).unwrap_or_default()),
        ),
    ) {
        if w.controller.get(state.capital as usize).is_some_and(|&ctrl| ctrl == c) {
            n += civ + mil + dock;
        }
    }
    n as f64 + w.buildings.offsite_buildings.get(c as usize).map_or(0.0, |o| o.iter().map(|&v| v as f64).sum::<f64>())
}

pub(in crate::script) fn controlled_states_holds(w: &World, c: u16, op: Op, target: f64) -> bool {
    let mut n = 0usize;
    if let Some(early) = monotonic_cmp_early_exit(0.0, op, target) {
        return early;
    }
    for state in &w.st.states {
        if w.controller.get(state.capital as usize).is_some_and(|&ctrl| ctrl == c) {
            n += 1;
            if let Some(early) = monotonic_cmp_early_exit(n as f64, op, target) {
                return early;
            }
        }
    }
    cmp(n as f64, op, target)
}

pub(in crate::script) fn country_resources_hold(w: &World, c: u16, r_idx: Option<usize>, op: Op, target: f64) -> bool {
    if let Some(early) = monotonic_cmp_early_exit(0.0, op, target) {
        return early;
    }
    let n_states = w.st.states.len();
    let owners = w.state_owner.get(..n_states).unwrap_or_default();
    let mut total = 0i64;
    if let Some(idx) = r_idx {
        let id = crate::sim::res::NAMES.get(idx).copied().unwrap_or("");
        let mod_key = format!("state_resource_{id}");
        let temp_mod_key = format!("temporary_state_resource_{id}");
        let has_timed = !w.resources.timed_resource_changes.is_empty();
        for (i, &owner) in owners.iter().enumerate() {
            if owner != c {
                continue;
            }
            let mut val = i64::from(w.resources.state_resources.get(i).and_then(|r| r.get(idx)).copied().unwrap_or(0));
            if has_timed {
                for change in &w.resources.timed_resource_changes {
                    if change.state as usize == i && change.resource as usize == idx && change.until > w.day {
                        val += i64::from(change.amount);
                    }
                }
            }
            let deposit = aoww_types::cast::f64_to_i32(
                (val as f64
                    + crate::sim::catalog_buildings::geographic_state_modifier(w, i, &mod_key)
                    + crate::sim::catalog_buildings::geographic_state_modifier(w, i, &temp_mod_key))
                .round()
                .clamp(0.0, f64::from(i32::MAX)),
            );
            total += i64::from(deposit);
            if let Some(early) = monotonic_cmp_early_exit(total as f64, op, target) {
                return early;
            }
        }
    } else {
        for (i, &owner) in owners.iter().enumerate() {
            if owner != c {
                continue;
            }
            total += crate::sim::resource_effects::state_resource_deposits(w, i).iter().map(|&v| i64::from(v)).sum::<i64>();
            if let Some(early) = monotonic_cmp_early_exit(total as f64, op, target) {
                return early;
            }
        }
    }
    cmp(total as f64, op, target)
}

pub(crate) fn surrender_progress_value(w: &World, c: u16) -> f64 {
    if !w.alive.get(c as usize).copied().unwrap_or(false) {
        return 1.0;
    }
    let st = &w.st;
    let cache = surrender_vp_cache(st);
    let cu = c as usize;
    let (mut total_vp, mut held_vp) = if let Some(&tot) = cache.total_vp.get(cu) {
        let start = cache.offsets.get(cu).copied().unwrap_or(0) as usize;
        let end = cache.offsets.get(cu + 1).copied().unwrap_or(0) as usize;
        let mut held = 0i64;
        for &(p, vp) in cache.vp_provinces.get(start..end).unwrap_or_default() {
            if w.controller.get(p as usize).is_some_and(|&ctrl| ctrl == c) {
                held += i64::from(vp);
            }
        }
        (i64::from(tot), held)
    } else {
        (0i64, 0i64)
    };
    if !w.countries.vp_extra.is_empty() {
        for &(p_u32, added) in &w.countries.vp_extra {
            let p = p_u32 as usize;
            if st.orig_owner.get(p).copied() == Some(aoww_types::CountryId(c)) && st.is_land(p) {
                let raw = st.vp.get(p).copied().unwrap_or(0);
                let base = i64::from(raw).clamp(0, i64::from(i32::MAX));
                let actual = (i64::from(raw) + i64::from(added)).clamp(0, i64::from(i32::MAX));
                let delta = actual - base;
                total_vp += delta;
                if w.controller.get(p).is_some_and(|&ctrl| ctrl == c) {
                    held_vp += delta;
                }
            }
        }
    }
    if total_vp <= 0 { 0.0 } else { (1.0 - (held_vp as f64 / total_vp as f64)).clamp(0.0, 1.0) }
}

/// A state trigger describes the location, including occupied territory.
/// For provincial buildings report the largest project at one location.
fn script_building_capacity(w: &World, state: usize, building: &str, include_locked: bool) -> i32 {
    use crate::country_ai::{BuildingKind, queueable_levels};
    let holder = aoww_world::state_holder(w, state);
    let Some(st) = w.st.states.get(state) else { return 0 };
    if holder == NONE {
        return 0;
    }
    let s = aoww_types::cast::to_u32(state);
    let Some(kind) = crate::sim::catalog_buildings::typed_catalog_kind(building) else {
        let Some(def) = w.st.buildings.defs.get(building) else { return 0 };
        let mut high = crate::sim::catalog_buildings::catalog_source_cap(w, state, def).unwrap_or(0).clamp(0, i32::from(u16::MAX));
        let mut low = 0;
        while low < high {
            let mid = (low + high + 1) / 2;
            if can_construct_building_in_state(w, CountryId(holder), state, building, mid, None) { low = mid } else { high = mid - 1 }
        }
        return low;
    };
    if kind == BuildingKind::Dockyard && !st.provinces.iter().any(|&p| w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal)) {
        return 0;
    }
    if matches!(kind, BuildingKind::LandFort | BuildingKind::CoastalFort | BuildingKind::NavalBase | BuildingKind::SupplyHub)
        || kind.is_facility()
    {
        return st.provinces.iter().map(|&p| queueable_levels(w, holder, s, p, kind)).max().unwrap_or(0);
    }
    // Locked industrial slots count toward physical capacity, but queues,
    // occupied slots and coastal restrictions still apply.
    if include_locked && matches!(kind, BuildingKind::CivilFactory | BuildingKind::MilitaryFactory | BuildingKind::Dockyard) {
        let base = aoww_country::ai::MAX_FACTORIES_PER_STATE.saturating_add(w.buildings.state_extra_slots.get(state).copied().unwrap_or(0));
        let locked = base.saturating_sub(state_building_slots(w, state)).max(0);
        return crate::country_ai::free_slots(w, holder, s, kind).saturating_add(locked).max(0);
    }
    queueable_levels(w, holder, s, 0, kind).max(0)
}

pub(in crate::script) fn can_construct_building_in_state(
    w: &World,
    owner: CountryId,
    state: usize,
    building: &str,
    level: i32,
    province: Option<u32>,
) -> bool {
    let Some(st) = w.st.states.get(state) else {
        return false;
    };
    if owner == NONE {
        return false;
    }
    if level <= 0 {
        return true;
    }
    if let Some(kind) = crate::sim::catalog_buildings::typed_catalog_kind(building) {
        let s = aoww_types::cast::to_u32(state);
        let is_provincial = matches!(
            kind,
            crate::country_ai::BuildingKind::LandFort
                | crate::country_ai::BuildingKind::CoastalFort
                | crate::country_ai::BuildingKind::NavalBase
                | crate::country_ai::BuildingKind::SupplyHub
        ) || kind.is_facility();
        if let Some(p) = province {
            return crate::country_ai::queueable_levels(w, owner.raw(), s, p, kind) >= level;
        }
        if is_provincial {
            return st.provinces.iter().any(|&p| crate::country_ai::queueable_levels(w, owner.raw(), s, p, kind) >= level);
        }
        return crate::country_ai::queueable_levels(w, owner.raw(), s, 0, kind) >= level;
    }
    let Some(def) = w.st.buildings.defs.get(building) else {
        return false;
    };
    let check_prov = |p: u32| {
        if crate::sim::catalog_buildings::catalog_construction_check(w, owner, state, p, building, false).is_err() {
            return false;
        }
        if level <= 1 {
            return true;
        }
        let hard = crate::sim::catalog_buildings::catalog_source_cap(w, state, def).map_or(0, |c| c.clamp(0, u16::MAX as i32));
        let cap = crate::sim::catalog_buildings::catalog_building_limit(w, state, p, building, hard);
        let existing = crate::sim::catalog_buildings::catalog_existing_levels(w, state, p, building);
        let queued = aoww_types::cast::to_i32(
            w.buildings
                .catalog_construction
                .iter()
                .filter(|r| r.state as usize == state && r.province == p && r.id == building && !r.repair)
                .count(),
        );
        if cap - existing - queued < level {
            return false;
        }
        if def.shares_slots {
            let queued_slots = aoww_types::cast::to_i32(
                w.production
                    .build_queue
                    .iter()
                    .flatten()
                    .filter(|proj| proj.state as usize == state && proj.kind.takes_slot() && !proj.repair)
                    .count(),
            );
            if state_building_slots(w, state) - state_used_slots(w, state) - catalog_reserved_slots(w, state) - queued_slots < level {
                return false;
            }
        }
        true
    };
    if let Some(p) = province {
        return check_prov(p);
    }
    if def.is_provincial {
        return st.provinces.iter().any(|&p| check_prov(p));
    }
    check_prov(0)
}

/// Early-exit for monotonically non-decreasing `current` compared against `target`.
pub(in crate::script) fn monotonic_cmp_early_exit(current: f64, op: Op, target: f64) -> Option<bool> {
    if !target.is_finite() {
        return None;
    }
    match op {
        Op::Ge | Op::Eq | Op::None if current >= target => Some(true),
        Op::Gt if current > target => Some(true),
        Op::Lt if current >= target => Some(false),
        Op::Le if current > target => Some(false),
        _ => None,
    }
}

pub(in crate::script) struct SurrenderVpCache {
    pub(in crate::script) st: std::sync::Weak<crate::sim::Static>,
    pub(in crate::script) total_vp: Vec<i32>,
    pub(in crate::script) offsets: Vec<u32>,
    pub(in crate::script) vp_provinces: Vec<(u32, i32)>,
}

impl SurrenderVpCache {
    pub(in crate::script) fn build(st: &std::sync::Arc<crate::sim::Static>) -> Self {
        let nc = st.n_countries;
        let mut counts = vec![0u32; nc];
        let mut total_vp = vec![0i32; nc];
        for (p, &owner) in st.orig_owner.iter().enumerate() {
            let c = owner.index();
            if c < nc && st.is_land(p) {
                let vp = aoww_types::cast::to_i32(i64::from(st.vp.get(p).copied().unwrap_or(0)).clamp(0, i64::from(i32::MAX)));
                if vp > 0 {
                    if let Some(cnt) = counts.get_mut(c) {
                        *cnt += 1;
                    }
                    if let Some(tvp) = total_vp.get_mut(c) {
                        *tvp += vp;
                    }
                }
            }
        }
        let mut offsets = Vec::with_capacity(nc + 1);
        offsets.push(0);
        let mut sum = 0u32;
        for &cnt in &counts {
            sum += cnt;
            offsets.push(sum);
        }
        let mut vp_provinces = vec![(0u32, 0i32); sum as usize];
        let mut cursor = offsets.get(..nc).unwrap_or_default().to_vec();
        for (p, &owner) in st.orig_owner.iter().enumerate() {
            let c = owner.index();
            if c < nc && st.is_land(p) {
                let vp = aoww_types::cast::to_i32(i64::from(st.vp.get(p).copied().unwrap_or(0)).clamp(0, i64::from(i32::MAX)));
                if vp > 0
                    && let Some(cur) = cursor.get_mut(c)
                {
                    let idx = *cur as usize;
                    *cur += 1;
                    if let Some(slot) = vp_provinces.get_mut(idx) {
                        *slot = (aoww_types::cast::to_u32(p), vp);
                    }
                }
            }
        }
        Self { st: std::sync::Arc::downgrade(st), total_vp, offsets, vp_provinces }
    }
}

thread_local! {
    pub(in crate::script) static SURRENDER_VP_CACHE: std::cell::RefCell<Option<std::rc::Rc<SurrenderVpCache>>> =
        const { std::cell::RefCell::new(None) };
}

pub(in crate::script) fn surrender_vp_cache(st: &std::sync::Arc<crate::sim::Static>) -> std::rc::Rc<SurrenderVpCache> {
    if crate::cache_mode::bypassed() {
        return std::rc::Rc::new(SurrenderVpCache::build(st));
    }
    SURRENDER_VP_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(cached) = slot.as_ref()
            && cached.st.strong_count() > 0
            && std::ptr::eq(cached.st.as_ptr(), std::sync::Arc::as_ptr(st))
        {
            return std::rc::Rc::clone(cached);
        }
        let built = std::rc::Rc::new(SurrenderVpCache::build(st));
        *slot = Some(std::rc::Rc::clone(&built));
        built
    })
}
