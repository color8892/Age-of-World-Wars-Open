use super::*;

#[test]
fn runtime_names_use_cosmetic_ideology_and_fall_back_without_exposing_unknown_keys() {
    let map = std::sync::Arc::new(crate::testkit::grid_map(6, 3, 0));
    let data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    let mut world = crate::sim::new_world(map, &data, crate::sim::WarMode::None, 1.0);
    let loc = crate::assets::loc::Loc {
        language: "l_english".into(),
        entries: [
            ("AAA", "Original"),
            ("AAA_neutrality", "Original kingdom"),
            ("AAA_new", "New country"),
            ("AAA_new_communism", "New republic"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect(),
    };
    crate::testkit::set_cosmetic_tag(&mut world, 0, Some("AAA_new"));
    assert_eq!(country_name(&loc, crate::query::presentation::country_appearance(&world, 0).as_ref()), "New country");
    world.politics.ideology[0] = crate::country_ai::Ideology::Communism;
    assert_eq!(country_name(&loc, crate::query::presentation::country_appearance(&world, 0).as_ref()), "New republic");
    crate::testkit::set_cosmetic_tag(&mut world, 0, Some("AAA_unknown"));
    assert_eq!(country_name(&loc, crate::query::presentation::country_appearance(&world, 0).as_ref()), "Original");
    crate::testkit::set_cosmetic_tag(&mut world, 0, None);
    world.politics.ideology[0] = crate::country_ai::Ideology::Neutrality;
    assert_eq!(country_name(&loc, crate::query::presentation::country_appearance(&world, 0).as_ref()), "Original kingdom");
}
