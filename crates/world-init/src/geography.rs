use aoww_data::{
    map::{MapData, Railway},
    terrain::TerrainData,
    world_data::StateDef,
};
use aoww_tactics::template_terrain::LAND_TERRAINS;
use aoww_world::{NONE, occupation_runtime::StateOccupationRuntime, types::State};

/// Province control and state data seeded in scenario history order.
pub struct StartStates {
    pub controller: Vec<aoww_types::CountryId>,
    pub infra: Vec<i32>,
    pub states: Vec<State>,
    pub state_owner: Vec<u16>,
    pub occupation_rows: Vec<StateOccupationRuntime>,
    pub state_demilitarized: Vec<bool>,
    pub vp: Vec<i32>,
    /// (military factories, civilian factories, manpower) per country.
    pub per_country: Vec<(i64, i64, i64)>,
}

pub fn start_states(map: &MapData, nc: usize, definitions: &[StateDef], land: &[bool]) -> StartStates {
    let n = map.num_provinces();
    let mut controller = vec![aoww_types::CountryId(NONE); n];
    let mut infra = vec![1; n];
    let mut states = Vec::new();
    let mut state_owner = Vec::new();
    let mut occupation_rows = Vec::new();
    let mut state_demilitarized = Vec::new();
    let mut vp = vec![0i32; n];
    // (military factories, civilian factories, manpower) per country
    let mut per_country: Vec<(i64, i64, i64)> = vec![(0, 0, 0); nc];
    for s in definitions {
        let provinces: Vec<u32> = s.provinces.iter().copied().filter(|&p| (p as usize) < n).collect();
        if provinces.is_empty() {
            continue;
        }
        for &(p, v) in &s.victory_points {
            if let Some(slot) = vp.get_mut(p as usize) {
                *slot += v;
            }
        }
        let Some(&capital) = provinces.iter().max_by_key(|&&p| (vp.get(p as usize).copied().unwrap_or(0), std::cmp::Reverse(p))) else {
            continue;
        };
        for &p in &provinces {
            if let Some(o) = s.owner
                && land.get(p as usize).copied().unwrap_or(false)
                && let Some(slot) = controller.get_mut(p as usize)
            {
                *slot = aoww_types::CountryId(o);
            }
            if let Some(slot) = infra.get_mut(p as usize) {
                *slot = s.infrastructure.clamp(1, 5);
            }
        }
        if let Some(o) = s.owner
            && let Some(e) = per_country.get_mut(o as usize)
        {
            e.0 += s.mil_factories as i64;
            e.1 += s.civ_factories as i64;
            e.2 += s.manpower;
        }
        state_owner.push(s.owner.unwrap_or(NONE));
        occupation_rows.push(StateOccupationRuntime { core_order: s.undated_core_order.clone(), ..Default::default() });
        state_demilitarized.push(s.demilitarized);
        states.push(State {
            id: s.id,
            category: s.category.clone(),
            impassable: s.impassable,
            capital,
            provinces: provinces.clone(),
            cores: s.cores.clone(),
            infra: s.infrastructure,
            manpower: s.manpower,
            civ: s.civ_factories,
            mil: s.mil_factories,
            dockyards: s.dockyards,
            extra_slots: s.extra_slots,
            resources: s.resources,
            coal: s.coal,
            synthetic_refinery: s.synthetic_refinery,
            air_base: s.air_base,
        });
    }
    StartStates { controller, infra, states, state_owner, occupation_rows, state_demilitarized, vp, per_country }
}

/// Railway graph: consecutive provinces of every line, with levels. A map that already carries
/// a complete graph keeps it; otherwise it is built from the railway lines.
pub fn rail_graph(map: &MapData) -> (Vec<u32>, Vec<u32>, Vec<u8>) {
    let n = map.num_provinces();
    if map.rail_start.len() == n + 1
        && !map.rail_adj.is_empty()
        && map.rail_adj.len() == map.rail_level.len()
        && map.rail_start.first() == Some(&0)
        && map.rail_start.last().is_some_and(|&end| end as usize == map.rail_adj.len())
        && map.rail_start.windows(2).all(|pair| matches!(pair, [a,b] if a <= b))
        && map.rail_adj.iter().all(|&p| (p as usize) < n)
    {
        (map.rail_start.clone(), map.rail_adj.clone(), map.rail_level.clone())
    } else {
        build_rail_graph(&map.railways, n)
    }
}

/// Whether each province holds a supply hub.
pub fn supply_hubs(map: &MapData) -> Vec<bool> {
    let mut hub = vec![false; map.num_provinces()];
    for &(_, p) in &map.supply_nodes {
        if let Some(slot) = hub.get_mut(p as usize) {
            *slot = true;
        }
    }
    hub
}

/// Provinces with a naval base; a map with none falls back to every coastal province.
pub fn naval_base_provinces(map: &MapData, naval_bases: &[u8]) -> Vec<u32> {
    let n = map.num_provinces();
    let bases: Vec<u32> =
        naval_bases.iter().take(n).enumerate().filter(|&(_, &lvl)| lvl > 0).map(|(p, _)| aoww_types::cast::to_u32(p)).collect();
    if bases.is_empty() {
        map.defs.iter().take(n).enumerate().filter(|(_, d)| d.coastal).map(|(p, _)| aoww_types::cast::to_u32(p)).collect()
    } else {
        bases
    }
}

/// Index of each province's terrain in `LAND_TERRAINS`, or `u8::MAX` for any other terrain.
pub fn province_land_terrains(map: &MapData) -> Vec<u8> {
    map.defs.iter().map(|d| LAND_TERRAINS.iter().position(|&t| t == d.terrain).map_or(u8::MAX, |i| aoww_types::cast::to_u8(i))).collect()
}

/// The state index of each province, or `StateId::NONE` for a province in no state.
pub fn state_for_province(states: &[State], n: usize) -> Vec<aoww_types::StateId> {
    let mut state_for_province = vec![aoww_types::StateId::NONE; n];
    for (state_index, state) in states.iter().enumerate() {
        for &province in &state.provinces {
            if let Some(slot) = state_for_province.get_mut(province as usize) {
                *slot = aoww_types::StateId(aoww_types::cast::to_u32(state_index));
            }
        }
    }
    state_for_province
}

/// (combat width, support width) of each province's terrain; 70 and half the width when unset.
pub fn province_combat_widths(map: &MapData, terrain: &TerrainData) -> Vec<(u16, u16)> {
    map.defs
        .iter()
        .map(|d| {
            let t = terrain.get(&d.terrain);
            let w = if t.combat_width > 0 { t.combat_width } else { 70 };
            let sw = if t.combat_support_width > 0 { t.combat_support_width } else { w / 2 };
            (aoww_types::cast::to_u16(w), aoww_types::cast::to_u16(sw))
        })
        .collect()
}

/// Builds the railway CSR graph where each edge carries its level, keeping the highest level if lines overlap.
pub fn build_rail_graph(railways: &[Railway], n: usize) -> (Vec<u32>, Vec<u32>, Vec<u8>) {
    use std::collections::BTreeMap;
    let mut edge_levels: BTreeMap<(u32, u32), u8> = BTreeMap::new();
    for r in railways {
        let lvl = r.level;
        for w in r.provinces.windows(2) {
            let [u, v] = *w else { continue };
            if (u as usize) < n && (v as usize) < n {
                edge_levels.entry((u, v)).and_modify(|l| *l = (*l).max(lvl)).or_insert(lvl);
                edge_levels.entry((v, u)).and_modify(|l| *l = (*l).max(lvl)).or_insert(lvl);
            }
        }
    }
    let mut rail_start = vec![0u32; n + 1];
    for &(u, _) in edge_levels.keys() {
        if let Some(slot) = rail_start.get_mut(u as usize + 1) {
            *slot += 1;
        }
    }
    for p in 0..n {
        if let Some(prev) = rail_start.get(p).copied()
            && let Some(next) = rail_start.get_mut(p + 1)
        {
            *next += prev;
        }
    }
    let mut rail_adj = Vec::with_capacity(edge_levels.len());
    let mut rail_level = Vec::with_capacity(edge_levels.len());
    for (&(_, v), &lvl) in &edge_levels {
        rail_adj.push(v);
        rail_level.push(lvl);
    }
    (rail_start, rail_adj, rail_level)
}
