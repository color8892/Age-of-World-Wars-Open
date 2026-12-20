use std::collections::HashMap;
use std::sync::Arc;

use aoww_core::characters::{Character, CharacterData};
use aoww_core::game_data::{LeaderInfo, RosterLeader};
use aoww_core::sim::World;

use aoww_core::sim::WarMode;
use aoww_core::testkit::script;
fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB"], 0, 0);
    data.characters = CharacterData {
        characters: vec![Character { id: "person".into(), country_leader: true, ..Default::default() }],
        by_id: HashMap::from([("person".into(), 0)]),
        ..Default::default()
    };
    let traits = ["a", "b", "c"].map(str::to_owned).to_vec();
    data.history[0].ruling_party = Some("democratic".into());
    data.history[0].recruited_characters.push("person".into());
    data.history[0].roster = ["democratic", "fascism"]
        .map(|group| RosterLeader {
            group: group.into(),
            ideology: group.into(),
            leader: LeaderInfo { character: "person".into(), name: "Person".into(), traits: traits.clone(), ..Default::default() },
        })
        .to_vec();
    data.history[0].leader = Some(data.history[0].roster[0].leader.clone());
    Arc::make_mut(&mut data.ideology_groups).insert("nazism".into(), "fascism".into());
    data.leader_traits = Arc::new(
        [("a", 0.1), ("b", 0.2), ("c", 0.3), ("d", 0.4)]
            .into_iter()
            .map(|(name, value)| (name.into(), vec![("stability_factor".into(), value)]))
            .collect(),
    );
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0)
}
fn names(w: &World, group: &str) -> Vec<String> {
    w.people.leader_roster[0].iter().find(|row| row.group == group).unwrap().leader.traits.clone()
}

#[test]
fn political_trait_removal_is_stable_and_removes_every_copy_in_both_script_routes() {
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_country_leader_trait = a"), 0);
    assert_eq!(names(&w, "democratic"), ["b", "c"]);
    assert_eq!(w.people.country_leaders[0].as_ref().unwrap().traits, ["b", "c"]);
    assert!((w.countries.country_mods[0].stability - 0.5).abs() < 1e-6);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_country_leader_trait = b"), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "duplicate add does not move an existing trait");
    w.people.leader_roster[0].iter_mut().find(|r| r.group == "fascism").unwrap().leader.traits =
        ["a", "a", "b", "c", "a"].map(str::to_owned).to_vec();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("person = { remove_trait = { trait = a ideology = fascism } }"), 0);
    assert_eq!(names(&w, "fascism"), ["b", "c"], "every copy goes and the rest keep their order");
    assert_eq!(names(&w, "democratic"), ["b", "c"]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("person = { add_trait = { trait = a ideology = fascism } }"), 0);
    assert_eq!(names(&w, "fascism"), ["b", "c", "a"]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("person = { remove_country_leader_trait = { trait = c ideology = fascism } }"),
        0,
    );
    assert_eq!(names(&w, "fascism"), ["b", "a"], "country-named effect still respects a selected character role");
    assert_eq!(names(&w, "democratic"), ["b", "c"]);
}

#[test]
fn ruler_swap_replaces_in_place_and_never_duplicates_a_trait() {
    for (added, expected) in [("d", vec!["d", "b", "c"]), ("b", vec!["b", "c"]), ("a", vec!["a", "b", "c"])] {
        let mut w = fixture();
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("swap_ruler_traits = {{ remove = a add = {added} }}")), 0);
        assert_eq!(names(&w, "democratic"), expected);
        assert_eq!(w.people.country_leaders[0].as_ref().unwrap().traits, expected);
        assert_eq!(names(&w, "fascism"), ["a", "b", "c"]);
    }
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("swap_ruler_traits = { remove = d add = b }"), 0);
    assert_eq!(names(&w, "democratic"), ["a", "b", "c"], "a trait already held is not added again");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_country_leader_trait = c"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("swap_ruler_traits = { remove = d add = c }"), 0);
    assert_eq!(names(&w, "democratic"), ["a", "b", "c"], "absence of the old trait still adds the new one at the end");
    let before = aoww_core::testkit::world_bytes(&w);
    for source in
        ["swap_ruler_traits = { remove = a }", "swap_ruler_traits = { add = b }", "swap_ruler_traits = { remove = a add = unknown_trait }"]
    {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(source), 0);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "invalid pair cannot partially mutate");
    }
}

#[test]
fn character_swap_selects_its_own_role_and_rejects_ambiguous_or_country_scope() {
    let mut w = fixture();
    let before = aoww_core::testkit::world_bytes(&w);
    for source in [
        "swap_country_leader_traits = { remove = a add = d }",
        "person = { swap_country_leader_traits = { remove = a add = d } }",
        "person = { swap_country_leader_traits = { remove = a add = d ideology = communism } }",
        "person = { swap_country_leader_traits = { remove = a add = d ideology = unknown_ideology } }",
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(source), 0);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    // A sub-ideology selects its group's role, as vanilla scripts write it.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("person = { swap_country_leader_traits = { remove = a add = d ideology = nazism } }"),
        0,
    );
    assert_eq!(names(&w, "fascism"), ["d", "b", "c"]);
    assert_eq!(names(&w, "democratic"), ["a", "b", "c"]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_politics = { ruling_party = fascism }"), 0);
    assert_eq!(w.people.country_leaders[0].as_ref().unwrap().traits, ["d", "b", "c"]);
    w.people.leader_roster[0].retain(|row| row.group == "fascism");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("person = { swap_country_leader_traits = { remove = b add = a } }"), 0);
    assert_eq!(names(&w, "fascism"), ["d", "a", "c"], "one political role needs no ideology selector");
}

#[test]
fn political_trait_order_survives_current_full_save_and_continuation() {
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("swap_ruler_traits = { remove = a add = d }"), 0);
    let mut unsaved = w.clone();
    let bytes = aoww_core::testkit::world_bytes(&w);
    let path = aoww_core::testkit::TempSave::new("political-order");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    let mut loaded = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
    assert_eq!(names(&loaded, "democratic"), ["d", "b", "c"]);
    for world in [&mut w, &mut unsaved, &mut loaded] {
        aoww_core::script::effect_dispatch::run_effects(world, &script("remove_country_leader_trait = b add_country_leader_trait = a"), 0);
        assert_eq!(names(world, "democratic"), ["d", "c", "a"]);
        aoww_core::sim::world_day::step_day(world);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&unsaved));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&unsaved));
}
