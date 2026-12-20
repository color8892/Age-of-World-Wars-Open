use super::BorderGeometry;
use crate::map::{MapData, ProvKind, ProvinceDef};

fn prov(kind: ProvKind) -> ProvinceDef {
    ProvinceDef { rgb: [0; 3], kind, coastal: false, terrain: String::new(), continent: 0 }
}

fn make_map(width: usize, height: usize, defs: Vec<ProvinceDef>, pixels: Vec<u16>) -> MapData {
    MapData {
        sea_passages: Default::default(),
        width,
        height,
        defs,
        pixels,
        adj_start: Vec::new(),
        adj: Vec::new(),
        adj_len_m: Vec::new(),
        centroid: Vec::new(),
        pixel_count: Vec::new(),
        railways: Vec::new(),
        supply_nodes: Vec::new(),
        node_pos: Vec::new(),
        air_bases: Default::default(),
        rocket_sites: Default::default(),
        building_spawn_points: Default::default(),
        rail_start: Vec::new(),
        rail_adj: Vec::new(),
        rail_level: Vec::new(),
        river_edges: Default::default(),
    }
}

#[test]
fn extracts_horizontal_and_vertical_land_borders_symmetrically() {
    // 2x2 grid:
    // [1, 2]
    // [1, 3]
    // 1-2 shares vertical edge ((1, 0), (1, 1))
    // 2-3 shares horizontal edge ((1, 1), (2, 1))
    // 1-3 shares vertical edge ((1, 1), (1, 2))
    let defs = vec![prov(ProvKind::Unknown), prov(ProvKind::Land), prov(ProvKind::Land), prov(ProvKind::Land)];
    let map = make_map(2, 2, defs, vec![1, 2, 1, 3]);
    let geom = BorderGeometry::new(&map);

    assert_eq!(geom.between(1, 2), &[((1, 0), (1, 1))]);
    assert_eq!(geom.between(2, 1), &[((1, 0), (1, 1))]);
    assert_eq!(geom.between(2, 3), &[((1, 1), (2, 1))]);
    assert_eq!(geom.between(1, 3), &[((1, 1), (1, 2))]);
    assert_eq!(geom.between(1, 1), &[]);
}

#[test]
fn ignores_zero_and_non_land_provinces() {
    // 4x1 grid: [0, 1(Land), 2(Sea), 3(Lake)]
    // Adjacent 1-4(Land) on row 2:
    // [0, 1, 2, 3]
    // [0, 4, 2, 3]
    let defs = vec![prov(ProvKind::Unknown), prov(ProvKind::Land), prov(ProvKind::Sea), prov(ProvKind::Lake), prov(ProvKind::Land)];
    let map = make_map(4, 2, defs, vec![0, 1, 2, 3, 0, 4, 2, 3]);
    let geom = BorderGeometry::new(&map);

    assert_eq!(geom.between(0, 1), &[]);
    assert_eq!(geom.between(1, 2), &[]);
    assert_eq!(geom.between(2, 3), &[]);
    assert_eq!(geom.between(4, 2), &[]);
    assert_eq!(geom.between(1, 4), &[((1, 1), (2, 1))]);
}

#[test]
fn out_of_range_ids_and_empty_map_return_empty_slices() {
    let defs = vec![prov(ProvKind::Unknown), prov(ProvKind::Land)];
    let empty = make_map(0, 0, defs, Vec::new());
    let geom = BorderGeometry::new(&empty);

    assert_eq!(geom.between(1, 2), &[]);
    assert_eq!(geom.between(u16::MAX as u32 + 1, 1), &[]);
    assert_eq!(geom.between(1, u32::MAX), &[]);
}
