use super::*;
#[test]
fn graphics_city_toggle_keeps_dynamic_units_independent() {
    let city = ObjectInstance { pos: [10.0, 10.0], rot: 0.0, scale: 1.0 };
    let unit = ObjectInstance { pos: [20.0, 20.0], ..city };
    let set = ObjectSet {
        vertices: vec![],
        indices: vec![],
        textures: vec![],
        models: vec![vec![]],
        model_names: vec!["city_fixture".into()],
        cols: 1,
        rows: 1,
        cells: vec![vec![vec![city]]],
        total: 1,
        game_dir: Default::default(),
        table: HashMap::new(),
        anims: HashMap::new(),
        model_of: HashMap::new(),
        tex_of: HashMap::new(),
    };
    let mut out = vec![];
    let mut ranges = vec![];
    for (cities, buildings, expected) in [(true, true, 2), (false, true, 1), (true, false, 1), (false, false, 1)] {
        set.visible((0.0, 0.0), (63.0, 63.0), &[(0, unit)], &mut out, &mut ranges, &ObjectLayers { trees: true, cities, buildings });
        assert_eq!(out.len(), expected);
        assert_eq!(out.last().unwrap().pos, unit.pos);
        assert_eq!(ranges, vec![(0, 0, expected as u32)]);
    }
}
