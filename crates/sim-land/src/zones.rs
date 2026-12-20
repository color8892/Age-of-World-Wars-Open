//! Air and sea zones: which zone each state and province belongs to.

use aoww_data::defines::Defines;
use aoww_data::map::{MapData, ProvKind};
use aoww_data::strategic_regions::RegionData;
pub use aoww_world::AirZoneMapping;
use aoww_world::types::State;

#[derive(Clone, Copy)]
struct Grid {
    cell: f32,
    cols: u32,
}

impl Grid {
    fn new(cell: f32, width: usize) -> Grid {
        let cell = cell.max(1.0);
        Grid { cell, cols: aoww_types::cast::f32_to_u32(width as f32 / cell) + 1 }
    }

    fn key(self, (x, y): (f32, f32)) -> u32 {
        aoww_types::cast::f32_to_u32((y / self.cell).max(0.0)) * self.cols
            + aoww_types::cast::f32_to_u32((x / self.cell).max(0.0)).min(self.cols - 1)
    }
}

fn sorted_keys(keys: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut keys: Vec<u32> = keys.collect();
    keys.sort_unstable();
    keys.dedup();
    if keys.is_empty() {
        keys.push(0);
    }
    keys
}

fn zone_of(keys: &[u32], key: u32) -> u16 {
    match keys.binary_search(&key) {
        Ok(i) => aoww_types::cast::to_u16(i),
        Err(i) => aoww_types::cast::to_u16(i.min(keys.len() - 1)),
    }
}

pub struct Zones {
    pub num_air_zones: usize,
    pub state_air_zone: Vec<u16>,
    pub prov_air_zone: Vec<u16>,
    pub num_sea_zones: usize,
    pub prov_sea_zone: Vec<u16>,
    pub sea_zone_air_zone: Vec<u16>,
    pub coastal_sea_zone: Vec<u16>,
}

pub fn build(map: &MapData, regions: &RegionData, defines: &Defines, states: &[State]) -> Zones {
    let n = map.num_provinces();
    let is_sea = |p: usize| map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea);
    let (num_air_zones, state_air_zone, prov_air_zone, num_sea_zones, prov_sea_zone, sea_zone_air_zone) = if regions.is_empty() {
        let pos = |p: usize| map.centroid.get(p).copied().unwrap_or((0.0, 0.0));
        let (air_grid, sea_grid) = (Grid::new(defines.air_zone_px, map.width), Grid::new(defines.sea_zone_px, map.width));
        let state_keys: Vec<u32> = states.iter().map(|s| air_grid.key(pos(s.capital as usize))).collect();
        let air_keys = sorted_keys(state_keys.iter().copied());
        let state_air_zone: Vec<u16> = state_keys.iter().map(|&k| zone_of(&air_keys, k)).collect();
        let mut prov_air_zone: Vec<u16> = (0..n).map(|p| zone_of(&air_keys, air_grid.key(pos(p)))).collect();
        for (&s_air, s) in state_air_zone.iter().zip(states) {
            for &p in &s.provinces {
                if let Some(slot) = prov_air_zone.get_mut(p as usize) {
                    *slot = s_air;
                }
            }
        }
        let sea_keys = sorted_keys((0..n).filter(|&p| is_sea(p)).map(|p| sea_grid.key(pos(p))));
        let prov_sea_zone: Vec<u16> = (0..n).map(|p| if is_sea(p) { zone_of(&sea_keys, sea_grid.key(pos(p))) } else { u16::MAX }).collect();
        let mut over = vec![0u16; sea_keys.len()];
        for p in (0..n).rev().filter(|&p| is_sea(p)) {
            if let (Some(&sea_z), Some(&air_z)) = (prov_sea_zone.get(p), prov_air_zone.get(p))
                && let Some(slot) = over.get_mut(sea_z as usize)
            {
                *slot = air_z;
            }
        }
        (air_keys.len(), state_air_zone, prov_air_zone, sea_keys.len(), prov_sea_zone, over)
    } else {
        let of = |p: usize| regions.of_province.get(p).copied().unwrap_or(u16::MAX);
        let state_air_zone: Vec<u16> = states.iter().map(|s| of(s.capital as usize)).collect();
        let prov_air_zone: Vec<u16> = (0..n).map(of).collect();
        let mut sea_index = vec![u16::MAX; regions.regions.len()];
        for (z, &id) in regions.sea_regions.iter().enumerate() {
            if let Some(i) = regions.regions.iter().position(|r| r.id == id)
                && let Some(slot) = sea_index.get_mut(i)
            {
                *slot = aoww_types::cast::to_u16(z);
            }
        }
        let prov_sea_zone: Vec<u16> =
            (0..n).map(|p| if is_sea(p) { sea_index.get(of(p) as usize).copied().unwrap_or(u16::MAX) } else { u16::MAX }).collect();
        let over: Vec<u16> = regions
            .sea_regions
            .iter()
            .map(|&id| regions.regions.iter().position(|r| r.id == id).map_or(0, |i| aoww_types::cast::to_u16(i)))
            .collect();
        (regions.regions.len(), state_air_zone, prov_air_zone, regions.sea_regions.len(), prov_sea_zone, over)
    };
    let coastal_sea_zone: Vec<u16> = (0..n)
        .map(|p| {
            let sea_nb = map.neighbors(p).iter().filter_map(|&q| prov_sea_zone.get(q as usize).copied()).find(|&z| z != u16::MAX);
            if map.defs.get(p).is_some_and(|d| d.coastal) { sea_nb.unwrap_or(u16::MAX) } else { u16::MAX }
        })
        .collect();

    Zones { num_air_zones, state_air_zone, prov_air_zone, num_sea_zones, prov_sea_zone, sea_zone_air_zone, coastal_sea_zone }
}
