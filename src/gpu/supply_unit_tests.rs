use super::{hubs, rails};
use crate::map::{MapData, ProvKind, ProvinceDef};
use crate::render::Snapshot;

#[test]
fn railway_capture_cooldown_marks_the_whole_segment_until_it_expires() {
    let province = || ProvinceDef { rgb: [0; 3], kind: ProvKind::Land, coastal: false, terrain: String::new(), continent: 0 };
    let map = MapData {
        sea_passages: Default::default(),
        width: 100,
        height: 20,
        defs: vec![province(), province(), province()],
        pixels: Vec::new(),
        adj_start: vec![0; 4],
        adj: Vec::new(),
        adj_len_m: Vec::new(),
        centroid: Vec::new(),
        pixel_count: Vec::new(),
        railways: Vec::new(),
        supply_nodes: Vec::new(),
        node_pos: vec![(0.0, 0.0), (20.0, 8.0), (40.0, 8.0)],
        air_bases: Default::default(),
        rocket_sites: Default::default(),
        building_spawn_points: Default::default(),
        rail_start: Vec::new(),
        rail_adj: Vec::new(),
        rail_level: Vec::new(),
        river_edges: Default::default(),
    };
    let mut snap = Snapshot {
        controller: vec![0; 3],
        railway_start: vec![0, 0, 1, 2],
        railway_adj: vec![2, 1],
        railway_levels: vec![1, 1],
        railway_damage: vec![0, 0],
        railway_conversion_cooldown: vec![0, 3, 0],
        ..Snapshot::default()
    };

    let active = rails(&map, &snap, 0);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].conversion, 1.0);

    snap.railway_conversion_cooldown[1] = 0;
    let expired = rails(&map, &snap, 0);
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].conversion, 0.0);
}

#[test]
fn foreign_supply_hubs_and_railway_status_are_omitted_instead_of_zeroed() {
    let mut map = crate::testkit::grid_map(3, 1, 0);
    map.supply_nodes = vec![(1, 1), (2, 2)];
    let snap = Snapshot {
        controller: vec![u16::MAX, 0, 1, 1],
        capital: vec![1, 2],
        supply: vec![0, 350, 9999, 0],
        supply_demand: vec![0, 200, 8800, 0],
        rail_connected: vec![0; 4],
        railway_start: vec![0, 0, 1, 2, 2],
        railway_adj: vec![2, 1],
        railway_levels: vec![2, 2],
        railway_damage: vec![3, 3],
        railway_conversion_cooldown: vec![0, 9, 7, 0],
        ..Default::default()
    };
    assert!(rails(&map, &snap, 0).is_empty(), "a foreign endpoint cannot disclose damage or capture cooldown");
    let icons = hubs(&map, &snap, &[u32::MAX, 0, 1, 1], 0);
    assert_eq!(icons.len(), 1);
    assert_eq!((icons[0].supply, icons[0].demand), (35, 20));
    assert!(hubs(&map, &snap, &[u32::MAX, 0, 1, 1], u16::MAX).is_empty());
}
