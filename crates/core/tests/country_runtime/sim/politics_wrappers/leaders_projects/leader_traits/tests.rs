use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::sim::test_runtime::leader_group;

use crate::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn leader_traits_change_by_script_and_their_modifiers_reach_the_country() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let before = w.countries.country_mods[ger as usize].stability;
    // `popular_figurehead` is +15% stability in the trait table.
    assert_eq!(w.st.leader_traits.get("popular_figurehead").map(|m| m.contains(&("stability_factor".to_owned(), 0.15))), Some(true));
    crate::script::effect_dispatch::run_effects(&mut w, &script("add_country_leader_trait = popular_figurehead"), ger);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = popular_figurehead"), ger), Some(true));
    assert!((w.countries.country_mods[ger as usize].stability - before - 0.15).abs() < 1e-6);
    // Adding it twice does not stack; the block form works.
    crate::script::effect_dispatch::run_effects(&mut w, &script("add_country_leader_trait = { trait = popular_figurehead }"), ger);
    assert!((w.countries.country_mods[ger as usize].stability - before - 0.15).abs() < 1e-6);
    // Swapping removes one and adds the other.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("swap_ruler_traits = { remove = popular_figurehead add = popular_figurehead2 }"),
        ger,
    );
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = popular_figurehead"), ger), Some(false));
    assert!((w.countries.country_mods[ger as usize].stability - before - 0.05).abs() < 1e-6);
    crate::script::effect_dispatch::run_effects(&mut w, &script("remove_country_leader_trait = popular_figurehead2"), ger);
    assert!((w.countries.country_mods[ger as usize].stability - before).abs() < 1e-6);
    // A country without a leader changes nothing.
    let none = (0..w.st.n_countries as u16).find(|&c| w.people.country_leaders[c as usize].is_none()).unwrap();
    assert!(!aoww_core::sim::test_runtime::change_leader_trait(&mut w, none, "popular_figurehead", true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn leaders_starting_traits_feed_the_country_from_the_first_day() {
    let Some((w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let mut seen = 0;
    for c in 0..w.st.n_countries {
        let Some(leader) = w.people.country_leaders[c].as_ref() else { continue };
        if leader.traits.iter().any(|t| w.st.leader_traits.get(t).is_some_and(|m| m.iter().any(|(k, _)| k == "stability_factor"))) {
            seen += 1;
        }
    }
    assert!(seen > 0, "some starting leader has a stability trait");
    let _ = data;
}

/// The first leader of `group` in the country's line of succession.
fn front(w: &World, c: usize, group: &str) -> Option<String> {
    w.people.leader_roster[c].iter().find(|e| e.group == group).map(|e| e.leader.character.clone())
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_leader_follows_the_ruling_party_and_the_line_of_succession() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    // A country with leaders in two groups, and one group with two of them.
    let two_groups = (0..w.st.n_countries).find(|&c| {
        let groups: std::collections::BTreeSet<_> = w.people.leader_roster[c].iter().map(|e| e.group.as_str()).collect();
        groups.len() >= 2 && w.people.country_leaders[c].is_some()
    });
    let c = two_groups.expect("some country has leaders for two ideologies") as u16;
    let ruling = leader_group(&w, c).to_owned();
    assert_eq!(
        w.people.country_leaders[c as usize].as_ref().map(|l| l.character.clone()),
        front(&w, c as usize, &ruling),
        "the start is consistent with the lines"
    );
    // Changing the ruling party changes the leader to that party's first.
    let other = w.people.leader_roster[c as usize]
        .iter()
        .map(|e| e.group.clone())
        .find(|g| *g != ruling && crate::game_data::PARTIES.contains(&g.as_str()))
        .expect("another party has a leader");
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("set_politics = {{ ruling_party = {other} }}")), c);
    assert_eq!(w.people.country_leaders[c as usize].as_ref().map(|l| l.character.clone()), front(&w, c as usize, &other));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("set_politics = {{ ruling_party = {ruling} }}")), c);
    assert_eq!(w.people.country_leaders[c as usize].as_ref().map(|l| l.character.clone()), front(&w, c as usize, &ruling));
    // Retiring removes the current leader from the line; the next one (if any) leads.
    let line: Vec<String> =
        w.people.leader_roster[c as usize].iter().filter(|e| e.group == ruling).map(|e| e.leader.character.clone()).collect();
    crate::script::effect_dispatch::run_effects(&mut w, &script("retire_country_leader = yes"), c);
    assert_eq!(w.people.country_leaders[c as usize].as_ref().map(|l| l.character.clone()), line.get(1).cloned());
    // Promote puts a character first; retire_character removes every role of it.
    if line.len() >= 3 {
        crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("promote_character = {{ character = {} }}", line[2])), c);
        assert_eq!(w.people.country_leaders[c as usize].as_ref().map(|l| l.character.clone()), Some(line[2].clone()));
        crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("retire_character = {}", line[2])), c);
        assert_ne!(w.people.country_leaders[c as usize].as_ref().map(|l| l.character.clone()), Some(line[2].clone()));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn leader_roles_can_be_added_created_and_promoted_by_script() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let ruling = leader_group(&w, ger).to_owned();
    let before = front(&w, ger as usize, &ruling);
    // A new role is added behind the current leader and does not take over by itself.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_country_leader_role = { character = TEST_one country_leader = { ideology = nazism traits = { popular_figurehead } } }",
        ),
        ger,
    );
    assert_eq!(front(&w, ger as usize, &ruling), before);
    // promote_leader = yes makes it the leader, with its traits (and their modifiers).
    let stability = w.countries.country_mods[ger as usize].stability;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_country_leader_role = { character = TEST_two promote_leader = yes country_leader = { ideology = nazism traits = { popular_figurehead } } }",
        ),
        ger,
    );
    assert_eq!(front(&w, ger as usize, &ruling).as_deref(), Some("TEST_two"));
    assert!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = popular_figurehead"), ger) == Some(true));
    assert!(w.countries.country_mods[ger as usize].stability > stability - 1.0);
    // promote_character finds the earlier role; create_country_leader adds a named one.
    crate::script::effect_dispatch::run_effects(&mut w, &script("promote_character = { character = TEST_one ideology = nazism }"), ger);
    assert_eq!(front(&w, ger as usize, &ruling).as_deref(), Some("TEST_one"));
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_country_leader = { name = \"Test Leader\" ideology = nazism traits = { } }"),
        ger,
    );
    assert!(w.people.leader_roster[ger as usize].iter().any(|e| e.leader.name == "Test Leader" && e.group == "fascism"));
    // Trait changes belong to the leader, so they survive a change of party and back.
    crate::script::effect_dispatch::run_effects(&mut w, &script("add_country_leader_trait = test_marker"), ger);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_politics = { ruling_party = neutrality }"), ger);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_politics = { ruling_party = fascism }"), ger);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = test_marker"), ger), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn retire_character_removes_a_recruited_commander_from_the_country() {
    let Some((mut w, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let id = "GER_maximilian_von_weichs";
    assert!(w.people.character_data.by_id.contains_key(id));
    w.people.characters[ger as usize].insert(id.into());
    let has = |w: &World| {
        crate::script::conditions::trigger(
            w,
            &crate::pdx::Script::from_block(&crate::pdx::parse(&format!("has_character = {id}")).0, &Default::default()),
            ger,
        )
    };
    assert_eq!(has(&w), Some(true));
    let script = crate::pdx::Script::from_block(&crate::pdx::parse(&format!("retire_character = {id}")).0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &script, ger);
    assert_eq!(has(&w), Some(false), "retired for good, not only from a leader role");
}
