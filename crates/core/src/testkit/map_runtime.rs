//! Private operations exercised by the standalone map tests.
use super::{AirBaseLocation, HashMap, Path, ProvinceDef, Railway};

pub fn air_base_placements(
    text: &str,
    width: usize,
    height: usize,
    pixels: &[u16],
) -> Result<std::collections::BTreeMap<u32, AirBaseLocation>, String> {
    super::air_base_placements(text, width, height, pixels)
}

pub fn building_placements(
    text: &str,
    width: usize,
    height: usize,
    pixels: &[u16],
    kind: &str,
) -> Result<std::collections::BTreeMap<u32, AirBaseLocation>, String> {
    super::building_placements(text, width, height, pixels, kind)
}

pub fn load_adjacency_rules(path: &Path) -> (Vec<(u32, u32)>, Vec<(u32, u32)>) {
    super::load_adjacency_rules(path)
}

pub fn load_bmp_ids(path: &Path, color_to_id: &HashMap<u32, u16>) -> Result<(usize, usize, Vec<u16>), String> {
    super::load_bmp_ids(path, color_to_id)
}

pub fn load_definitions(path: &Path) -> Result<Vec<ProvinceDef>, String> {
    super::load_definitions(path)
}

pub fn load_railways(path: &Path, n: usize) -> Vec<Railway> {
    super::load_railways(path, n)
}

pub fn load_river_edges(path: &Path, width: usize, height: usize, pixels: &[u16]) -> Vec<(u32, u32, u8)> {
    super::load_river_edges(path, width, height, pixels)
}

pub fn load_supply_nodes(path: &Path, n: usize) -> Vec<(u8, u32)> {
    super::load_supply_nodes(path, n)
}
