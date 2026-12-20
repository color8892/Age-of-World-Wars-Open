use aoww_core::sim::{WarMode, new_world};
use aoww_core::special_projects::{Sources, from_texts};
use aoww_core::testkit::{grid_data, grid_map};
use std::sync::Arc;

#[test]
fn initial_facilities_keep_source_order_and_skip_unrecognized_buildings() {
    let mut data = grid_data(12, 4, &["GER", "POL"], 1, 2);
    let sources = Sources {
        specializations: vec!["specialization_land = { } specialization_air = { }".into()],
        buildings: vec!["buildings = { land_facility = { specialization = { specialization_land } } }".into()],
        ..Default::default()
    };
    data.special_projects = Arc::new(from_texts(&sources, &Default::default(), &mut data.tech).unwrap());
    data.states[0].facilities = vec![(3, "land_facility".into()), (2, "unknown".into()), (1, "land_facility".into())];
    let mut w = new_world(Arc::new(grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let inspect = |w: &aoww_core::sim::World, text: &str, country| {
        let script = aoww_core::testkit::script(text);
        aoww_core::script::conditions::trigger(w, &script, country)
    };
    assert_eq!(inspect(&w, "land_facility = 2", 0), Some(true));
    assert_eq!(inspect(&w, "any_controlled_state = { land_facility > 0 }", 0), Some(true));
    assert_eq!(inspect(&w, "air_facility < 1", 0), None);
    w.controller[3] = aoww_types::CountryId(1);
    assert_eq!(inspect(&w, "land_facility < 2", 0), Some(true));
    assert_eq!(inspect(&w, "land_facility = 1", 1), Some(true));
    w.controller[3] = aoww_types::CountryId(0);
    let projects = &w.strategic.special_projects;
    let rows: Vec<_> = projects.sp_facilities.iter().map(|f| (f.province, f.country)).collect();
    assert_eq!(rows, [(3, w.controller[3].raw()), (1, w.controller[1].raw())]);
    assert_eq!(projects.sp_breakthrough, vec![vec![0; 2]; w.st.n_countries]);
}
