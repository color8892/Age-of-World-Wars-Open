//! The game's strategic regions (`map/strategicregions/*.txt`).
//!
//! The vanilla game has no separate air-zone or sea-zone files: both are the
//! strategic regions, 304 of them, each listing its provinces. The engine
//! currently partitions the map into its own square grid cells instead (see
//! `AIR_ZONE_PX` / `SEA_ZONE_PX` in `sim.rs`); this module reads the real
//! regions so the simulation can be moved onto them and so the two can be
//! compared while that happens.

use crate::pdx;
use std::path::Path;

/// One strategic region.
#[derive(Debug, Clone, Default)]
pub struct Region {
    /// The game's region id (its number in `common/…`, used by `STRATEGICREGION_<id>`).
    pub id: u16,
    /// Localisation key, e.g. `STRATEGICREGION_7`.
    pub name: String,
    /// Its provinces, ascending.
    pub provinces: Vec<u32>,
    /// Whether it holds at least one land province.
    pub has_land: bool,
    /// Whether it holds at least one sea province.
    pub has_sea: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RegionData {
    /// Every region, in id order.
    pub regions: Vec<Region>,
    /// Province -> index into `regions` (u16::MAX where none).
    pub of_province: Vec<u16>,
    /// Ids of the regions that hold sea provinces, ascending.
    pub sea_regions: Vec<u16>,
    /// Ids of the regions that hold land provinces, ascending.
    pub land_regions: Vec<u16>,
}

impl RegionData {
    #[cfg(test)]
    /// The region of a province, if any.
    pub fn region_of(&self, province: u32) -> Option<&Region> {
        let i = *self.of_province.get(province as usize)?;
        (i != u16::MAX).then(|| &self.regions[i as usize])
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }
}

/// Reads `map/definition.csv` for the province count and which provinces are
/// sea (the region files name provinces by number, and `has_sea` needs the
/// kind). Lakes are not sea, as in `map.rs`.
fn read_sea_flags(game_dir: &Path) -> Vec<bool> {
    let mut flags: Vec<bool> = vec![false; 1];
    let Ok(text) = std::fs::read_to_string(game_dir.join("map/definition.csv")) else { return flags };
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(';').collect();
        let (Some(col0), Some(col4)) = (f.first(), f.get(4)) else {
            continue;
        };
        let Ok(id) = col0.trim().parse::<usize>() else { continue };
        if flags.len() <= id {
            flags.resize(id + 1, false);
        }
        if let Some(slot) = flags.get_mut(id) {
            *slot = col4.trim() == "sea";
        }
    }
    flags
}

/// Reads every `map/strategicregions/*.txt`, with the province kinds taken
/// from the map's own `definition.csv`.
pub fn load(game_dir: &Path) -> RegionData {
    let sea = read_sea_flags(game_dir);
    load_with(game_dir, &sea)
}

/// `load` against province kinds the caller already has (the simulation
/// passes its map's flags, tests can pass their own).
pub fn load_with(game_dir: &Path, sea: &[bool]) -> RegionData {
    let num_provinces = sea.len();
    let is_sea = |p: u32| sea.get(p as usize).copied().unwrap_or(false);
    let dir = game_dir.join("map/strategicregions");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    let mut regions: Vec<Region> = Vec::new();
    for f in files {
        if f.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let Ok(text) = pdx::read_text(&f) else { continue };
        let (root, _) = pdx::parse(&text);
        let Some(b) = root.get_block("strategic_region") else { continue };
        let Some(id) = b.get_i64("id") else { continue };
        let mut provinces: Vec<u32> = b
            .get_block("provinces")
            .map(|p| p.values().filter_map(|v| v.as_f64()).filter(|v| *v > 0.0).map(aoww_types::cast::f64_to_u32).collect())
            .unwrap_or_default();
        provinces.retain(|&p| (p as usize) < num_provinces && p > 0);
        provinces.sort_unstable();
        provinces.dedup();
        regions.push(Region {
            id: aoww_types::cast::to_u16(id.clamp(0, i64::from(u16::MAX))),
            name: b.get_str("name").unwrap_or("").to_owned(),
            has_land: provinces.iter().any(|&p| !is_sea(p)),
            has_sea: provinces.iter().any(|&p| is_sea(p)),
            provinces,
        });
    }
    regions.sort_by_key(|r| r.id);
    let mut of_province = vec![u16::MAX; num_provinces];
    for (i, r) in regions.iter().enumerate() {
        for &p in &r.provinces {
            if let Some(slot) = of_province.get_mut(p as usize) {
                *slot = aoww_types::cast::to_u16(i);
            }
        }
    }
    let sea_regions = regions.iter().filter(|r| r.has_sea).map(|r| r.id).collect();
    let land_regions = regions.iter().filter(|r| r.has_land).map(|r| r.id).collect();
    RegionData { regions, of_province, sea_regions, land_regions }
}

#[cfg(test)]
#[path = "strategic_regions_unit_tests.rs"]
mod tests;
