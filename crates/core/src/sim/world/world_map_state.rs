//! Infrastructure, weather and state-control queries.
use super::{
    Arc, IndexedParallelIterator, IntoParallelIterator, IntoParallelRefMutIterator, ParallelIterator, Static, WeatherCondition, World,
    compute_weather,
};
use crate::sim::CountryId;
use crate::sim::world_decisions::fire_on_action_with_state;

const N_WEATHER_REGIMES: usize = 11;
const WEATHER_REGIME_DATES: [(u32, u32, u32); N_WEATHER_REGIMES] = [
    (2000, 1, 1),   // 0: Jan, Feb
    (2000, 3, 1),   // 1: Mar 1..14
    (2000, 3, 15),  // 2: Mar 15..31
    (2000, 4, 1),   // 3: Apr
    (2000, 5, 1),   // 4: May 1..15
    (2000, 5, 16),  // 5: May 16..31
    (2000, 6, 1),   // 6: Jun..Sep
    (2000, 10, 1),  // 7: Oct 1..14
    (2000, 10, 15), // 8: Oct 15..31
    (2000, 11, 1),  // 9: Nov
    (2000, 12, 1),  // 10: Dec
];

/// Maps a calendar date to one of the 11 distinct regimes of `compute_weather`.
fn weather_regime(date: (u32, u32, u32)) -> Option<usize> {
    let (_year, month, day) = date;
    match (month, day) {
        (1 | 2, _) => Some(0),
        (3, d) if d < 15 => Some(1),
        (3, _) => Some(2),
        (4, _) => Some(3),
        (5, d) if d <= 15 => Some(4),
        (5, _) => Some(5),
        (6..=9, _) => Some(6),
        (10, d) if d < 15 => Some(7),
        (10, _) => Some(8),
        (11, _) => Some(9),
        (12, _) => Some(10),
        _ => None,
    }
}

type WeatherRegimeTable = [Vec<WeatherCondition>; N_WEATHER_REGIMES];
type WeatherCacheKey = (usize, usize, usize, u64);
type WeatherCacheEntry = (WeatherCacheKey, Arc<WeatherRegimeTable>);

fn weather_cache_key(st_arc: &Arc<Static>) -> WeatherCacheKey {
    let st = &**st_arc;
    let n_provs = st.map.defs.len().min(st.map.centroid.len());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let step = (n_provs / 16).max(1);
    for p in (0..n_provs).step_by(step) {
        if let Some(def) = st.map.defs.get(p) {
            for b in def.terrain.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x1000_0000_01b3);
            }
        }
        if let Some(centroid) = st.map.centroid.get(p) {
            h ^= centroid.1.to_bits() as u64;
            h = h.wrapping_mul(0x1000_0000_01b3);
        }
    }
    (Arc::as_ptr(st_arc) as usize, n_provs, st.map.height, h)
}

/// Lazily builds and caches the per-regime weather table for `st_arc` without retaining `Arc`/`Weak` handles.
fn weather_regime_table(st_arc: &Arc<Static>) -> Arc<WeatherRegimeTable> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<WeatherCacheEntry>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let key = weather_cache_key(st_arc);
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, table)) = guard.iter().find(|(k, _)| *k == key) {
            return Arc::clone(table);
        }
    }
    let st = &**st_arc;
    let n_provs = st.map.defs.len().min(st.map.centroid.len());
    let table: WeatherRegimeTable =
        WEATHER_REGIME_DATES.map(|date| (0..n_provs).into_par_iter().map(|p| compute_weather(st, date, p)).collect());
    let table = Arc::new(table);
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, existing)) = guard.iter().find(|(k, _)| *k == key) {
        return Arc::clone(existing);
    }
    if guard.len() >= 8 {
        guard.remove(0);
    }
    guard.push((key, Arc::clone(&table)));
    table
}

pub use aoww_world::{state_has_core, state_holder, state_of_province};
pub(crate) fn set_state_core(w: &mut World, state: usize, country: CountryId, enabled: bool) {
    let Some(cores) = w.state_grid.state_cores.get_mut(state) else { return };
    match cores.binary_search(&country.raw()) {
        Ok(i) if !enabled => {
            cores.remove(i);
            if let Some(order) = w.occupation.occupation_runtime.states.get_mut(state).and_then(|s| s.core_order.as_mut())
                && let Some(at) = order.iter().position(|&c| c == country)
            {
                order.swap_remove(at);
            }
        }
        Err(i) if enabled => {
            cores.insert(i, country.raw());
            if let Some(order) = w.occupation.occupation_runtime.states.get_mut(state).and_then(|s| s.core_order.as_mut()) {
                order.push(country.raw());
            }
        }
        _ => {}
    }
}

pub(crate) use aoww_world::province_has_core;

/// Rebuilds the infrastructure-derived arrays: the effective level per
/// province and the supply they carry. Called when the world is built,
/// loaded, or an infrastructure project completes.
pub(crate) fn refresh_infra(w: &mut World) {
    let n = w.controller.len();
    w.buildings.infra_eff.resize(n, 0);
    w.buildings.supply_drop.resize(n, 0);
    w.buildings.local_supply.resize(n, 0);
    for p in 0..n {
        refresh_infra_at(w, p);
    }
}

/// `refresh_infra` for one province: its infrastructure, supply drop and local supply depend on it alone.
pub(crate) fn refresh_infra_at(w: &mut World, p: usize) {
    w.logistics.fuel_reach_epoch = w.logistics.fuel_reach_epoch.wrapping_add(1);
    let st = &*w.st;
    let defs = &st.defines;
    let base_infra = st.infra.get(p).copied().unwrap_or(0);
    let bonus = w.buildings.infra_bonus.get(p).copied().unwrap_or(0) as i32;
    let damage = w.buildings.infra_damage.get(p).copied().unwrap_or(0) as i32;
    let infra = ((base_infra + bonus).min(5) - damage).max(0);
    if let Some(slot) = w.buildings.infra_eff.get_mut(p) {
        *slot = infra;
    }
    let ease = 1.0 - defs.supply_flow_drop_reduction_at_max_infra * infra.clamp(0, 5) as f32 / 5.0;
    if let Some(slot) = w.buildings.supply_drop.get_mut(p) {
        let penalty = st.prov_supply_penalty.get(p).copied().unwrap_or(0) as f32;
        *slot = aoww_types::cast::f32_to_i32((penalty * ease).round().max(100.0));
    }
    let vp = st.prov_vp.get(p).copied().unwrap_or(0).max(0) as f32;
    let from_vp = if vp > 0.0 { defs.vp_to_supply_base + (vp * defs.vp_to_supply_bonus_conversion).round() } else { 0.0 };
    if let Some(slot) = w.buildings.local_supply.get_mut(p) {
        *slot =
            aoww_types::cast::f32_to_i32(((infra.max(0) as f32 * defs.infra_to_supply + from_vp) * defs.supply_base_mult * 100.0).round());
    }
}

pub(crate) fn update_weather(world: &mut World) {
    let date = crate::sim::world_day::date(world);
    let Some(regime) = weather_regime(date) else {
        let st = &*world.st;
        world.state_grid.weather.par_iter_mut().enumerate().for_each(|(p, w)| {
            *w = compute_weather(st, date, p);
        });
        return;
    };
    let table = weather_regime_table(&world.st);
    let n = world.state_grid.weather.len();
    if let Some(src) = table.get(regime).and_then(|v| v.get(..n)) {
        world.state_grid.weather.copy_from_slice(src);
    }
}

/// wiki: on_state_control_changed fires when a state's controller changes;
/// ROOT is the new controller, FROM the old one. The original fires at the
/// flip, but our control flips happen inside the threaded battle phases, so
/// the hook fires once per day at the serial country step, per state in
/// index order, on the net change since the last pulse (an A→B→A same-day
/// flip does not fire). A state without a controller never fires.
pub(crate) fn fire_state_control_changed(w: &mut World) {
    let current: Vec<_> = (0..w.st.states.len()).map(|i| aoww_types::CountryId(crate::sim::world_map_state::state_holder(w, i))).collect();
    let previous = std::mem::replace(&mut w.state_grid.state_control_watch, current.clone());
    for (i, holder) in current.into_iter().enumerate() {
        let old = previous.get(i).copied().unwrap_or(holder);
        if !holder.is_none() && holder != old {
            fire_on_action_with_state(w, "on_state_control_changed", holder.raw(), old.raw(), Some(i));
        }
    }
}

pub(crate) fn reset_state_control_watch(w: &mut World) {
    w.state_grid.state_control_watch =
        (0..w.st.states.len()).map(|i| aoww_types::CountryId(crate::sim::world_map_state::state_holder(w, i))).collect();
}
