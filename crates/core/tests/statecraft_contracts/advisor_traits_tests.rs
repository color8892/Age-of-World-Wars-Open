use aoww_core::characters::Advisor;
use aoww_core::characters::Character;
use aoww_core::characters::CharacterData;
use aoww_core::characters::TraitData;
use aoww_core::modifiers::FixedModifiers;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::held_advisor_role;
use aoww_core::testkit::scenarios::ordered_advisor_traits;
use aoww_core::testkit::scenarios::set_advisor;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_core::testkit::steps::construct_advisor_trait_roles;
use aoww_core::testkit::steps::country_starting_compliance_raw;
use std::collections::HashMap;
use std::sync::Arc;

use aoww_core::testkit::script;
fn fixture(duplicate: bool) -> World {
    fixture_with(duplicate, false)
}
fn fixture_with(duplicate: bool, shared_token: bool) -> World {
    let mut data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB"], 0, 0);
    let mut base = vec!["a".into(), "b".into()];
    if duplicate {
        base.push("a".into());
    }
    data.characters = CharacterData {
        characters: vec![Character {
            id: "person".into(),
            advisors: vec![
                Advisor { slot: "political_advisor".into(), token: "office".into(), traits: base, ..Default::default() },
                Advisor {
                    slot: "theorist".into(),
                    token: if shared_token { "office" } else { "other_office" }.into(),
                    traits: vec!["a".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        by_id: HashMap::from([("person".into(), 0)]),
        by_token: HashMap::from([("office".into(), (0, 0)), ("other_office".into(), (0, 1))]),
        ..Default::default()
    };
    if shared_token {
        data.characters.by_token = HashMap::from([("office".into(), (0, 1))]);
    }
    let mut traits = TraitData::default();
    for (name, number) in [("a", "0.1"), ("b", "0.2"), ("c", "0.3")] {
        let value = number.parse().unwrap();
        traits.traits.insert(name.into(), vec![("stability_factor".into(), value), ("starting_compliance".into(), value)]);
        traits.ideology_acceptance.insert(
            name.into(),
            FixedModifiers::native_from_block(&aoww_core::pdx::parse(&format!("starting_compliance = {number}")).0, &Default::default()),
        );
    }
    data.leader_traits = Arc::new(traits.traits.clone());
    data.leader_acceptance = Arc::new(traits.ideology_acceptance.clone());
    aoww_core::characters::register_ideas(&data.characters, &traits, &mut data.idea_data);
    data.history[0].recruited_characters.push("person".into());
    if !shared_token {
        data.history[0].ideas.push("office".into());
    }
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0)
}
fn names(w: &World) -> Vec<String> {
    ordered_advisor_traits(w, "person", 0).unwrap().to_vec()
}
fn change(w: &mut World, name: &str, add: bool) {
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!("person = {{ {}_trait = {{ trait = {name} slot = political_advisor }} }}", if add { "add" } else { "remove" })),
        0,
    );
}

#[test]
fn advisor_role_remove_readd_preserves_order_and_duplicate_add_does_not_move_it() {
    let mut w = fixture(false);
    assert_eq!(names(&w), ["a", "b"]);
    let original = aoww_core::sim::world_day::checksum(&w);
    change(&mut w, "a", false);
    assert_eq!(names(&w), ["b"]);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(20_000));
    change(&mut w, "a", true);
    assert_eq!(names(&w), ["b", "a"]);
    assert_ne!(aoww_core::sim::world_day::checksum(&w), original, "equal numeric totals do not erase role order history");
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(30_000));
    assert!((w.countries.country_mods[0].stability - 0.3).abs() < 1e-6);
    let before = aoww_core::sim::world_day::checksum(&w);
    change(&mut w, "b", true);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "duplicate addition cannot reorder an existing trait");
    change(&mut w, "c", true);
    change(&mut w, "a", false);
    assert_eq!(names(&w), ["b", "c"], "advisor removal compacts surviving traits stably");
    assert_eq!(ordered_advisor_traits(&w, "person", 1).unwrap(), ["a"]);
    assert!(w.people.traits_added.is_empty() && w.people.traits_removed.is_empty(), "advisor state has one authoritative book");
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(!aoww_core::testkit::steps::change_character_trait(&mut w, 0, "missing", true, Some("political_advisor"), None));
    assert!(!aoww_core::testkit::steps::change_character_trait(&mut w, 0, "a", true, Some("missing_slot"), None));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn advisor_definition_duplicates_and_current_country_projection_count_each_trait_once() {
    let mut w = fixture(true);
    assert_eq!(names(&w), ["a", "b"]);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(30_000));
    assert!((w.countries.country_mods[0].stability - 0.3).abs() < 1e-6);
    change(&mut w, "a", false);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(20_000));
    assert!((w.countries.country_mods[0].stability - 0.2).abs() < 1e-6);
    change(&mut w, "a", true);
    assert_eq!(names(&w), ["b", "a"]);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(30_000));
    assert!(aoww_core::testkit::scenarios::revoke_idea(&mut w, 0, "office"));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(0), "an unappointed role is not an active source");
    assert!(aoww_core::testkit::scenarios::grant_idea(&mut w, 0, "office"));
    assert_eq!(names(&w), ["b", "a"], "reappointment cannot reseed definition order");
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(30_000));
}

#[test]
fn advisor_current_format_roundtrip_does_not_reseed_and_save_then_continue_matches_unsaved() {
    let mut w = fixture(false);
    change(&mut w, "a", false);
    change(&mut w, "a", true);
    let mut unsaved = w.clone();
    let before = aoww_core::testkit::world_bytes(&w);
    let path = aoww_core::testkit::TempSave::new("advisor-role");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "the writer does not mutate role state");
    let mut loaded = fixture(false);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(names(&loaded), ["b", "a"]);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    for world in [&mut w, &mut unsaved, &mut loaded] {
        change(world, "b", false);
        change(world, "b", true);
        aoww_core::sim::world_day::step_day(world);
        assert_eq!(names(world), ["a", "b"]);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&unsaved));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&unsaved));
}

#[test]
fn advisor_role_state_follows_character_transfer_and_only_orphan_recycle_resets_it() {
    let mut w = fixture(false);
    change(&mut w, "a", false);
    change(&mut w, "a", true);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("person = { set_nationality = BBB }"), 0);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, 0), 1);
    assert_eq!(names(&w), ["b", "a"]);
    assert!(!w.politics.ideas[0].iter().any(|id| id == "office"));
    clear_dynamic_country_state(&mut w, 0);
    assert_eq!(names(&w), ["b", "a"], "recycling the old owner cannot erase the transferred character");
    assert!(aoww_core::testkit::scenarios::grant_idea(&mut w, 1, "office"));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(1)), Ok(30_000));
    clear_dynamic_country_state(&mut w, 1);
    assert!(ordered_advisor_traits(&w, "person", 0).is_err());
    w.alive[0] = true;
    assert_eq!(aoww_core::testkit::scenarios::recruit_existing_character(&mut w, CountryId(0), "person"), Ok(true));
    assert_eq!(names(&w), ["a", "b"], "fresh role construction after explicit orphan cleanup");
}

#[test]
fn advisor_empty_and_missing_sources_stay_distinct() {
    let mut w = fixture(false);
    change(&mut w, "a", false);
    change(&mut w, "b", false);
    assert!(names(&w).is_empty());
    construct_advisor_trait_roles(&mut w, 0);
    assert!(names(&w).is_empty(), "known-empty current state cannot be reconstructed from base traits");
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(0));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).leader_acceptance).insert("empty_trait".into(), FixedModifiers::default());
    assert!(
        aoww_core::testkit::steps::change_character_trait(&mut w, 0, "empty_trait", true, Some("political_advisor"), None),
        "a recognized definition can legitimately have no ordinary numeric fields"
    );
    assert_eq!(names(&w), ["empty_trait"]);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(0));
    change(&mut w, "empty_trait", false);
    w.people.advisor_role_traits.iter_mut().find(|row| row.token == "office").unwrap().traits.push("unrepresented_catalog_trait".into());
    assert!(ordered_advisor_traits(&w, "person", 0).is_err());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "a missing trait is not numeric zero");
}

#[test]
fn shared_advisor_token_retains_actual_appointment_and_does_not_cross_role_traits() {
    let mut w = fixture_with(false, true);
    w.politics.political_power[0] = 1_000_000;
    change(&mut w, "a", false);
    change(&mut w, "a", true);
    change(&mut w, "c", true);
    assert_eq!(names(&w), ["b", "a", "c"]);
    assert_eq!(ordered_advisor_traits(&w, "person", 1).unwrap(), ["a"]);
    set_advisor(&mut w, CountryId(0), 0, 1, 0);
    assert_eq!(held_advisor_role(&w, CountryId(0), "office"), Ok(Some((0, 1))));
    assert_eq!(
        country_starting_compliance_raw(&w, CountryId(0)),
        Ok(10_000),
        "replace the generated FIRST role's base with the appointed SECOND role"
    );
    assert!((w.countries.country_mods[0].stability - 0.1).abs() < 1e-6);
    let slots = aoww_core::sim::world_country::advisor_slots(&w, CountryId(0));
    assert_eq!(slots.iter().find(|(name, _, _)| *name == "theorist").unwrap().1, [0]);
    assert!(slots.iter().find(|(name, _, _)| *name == "political_advisor").unwrap().1.is_empty());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("remove_advisor_role = { character = person slot = political_advisor }"),
        0,
    );
    assert_eq!(
        held_advisor_role(&w, CountryId(0), "office"),
        Ok(Some((0, 1))),
        "removing a different role cannot dismiss the selected office"
    );
    let path = aoww_core::testkit::TempSave::new("shared-advisor-role");
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = fixture_with(false, true);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(held_advisor_role(&loaded, CountryId(0), "office"), Ok(Some((0, 1))));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    assert_eq!(country_starting_compliance_raw(&loaded, CountryId(0)), Ok(10_000));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_advisor_role = { character = person slot = theorist }"), 0);
    assert_eq!(held_advisor_role(&w, CountryId(0), "office"), Ok(None));
    assert!(aoww_core::testkit::scenarios::grant_idea(&mut w, 0, "office"));
    assert!(held_advisor_role(&w, CountryId(0), "office").is_err(), "a shared history/script token does not prove an appointment");
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "ambiguous active identity stays Unknown");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn native_shared_token_roles_keep_distinct_state_through_current_format_save() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ch = *w.people.character_data.by_id.get("FRA_maxime_weygand").expect("the installed shared-role witness");
    let roles = w.people.character_data.characters[ch as usize].advisors.clone();
    let (first, second) = roles
        .iter()
        .enumerate()
        .find_map(|(a, x)| {
            roles.iter().enumerate().find(|(b, y)| a != *b && x.token == y.token && x.slot != y.slot).map(|(b, _)| (a as u32, b as u32))
        })
        .expect("one token represents two concrete native offices");
    let untouched = ordered_advisor_traits(&w, "FRA_maxime_weygand", second).unwrap().to_vec();
    let trait_name = roles[first as usize].traits[0].clone();
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, ch, &trait_name, false, Some(&roles[first as usize].slot), None));
    assert!(!ordered_advisor_traits(&w, "FRA_maxime_weygand", first).unwrap().contains(&trait_name));
    assert_eq!(ordered_advisor_traits(&w, "FRA_maxime_weygand", second).unwrap(), untouched);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), data.tag("FRA").unwrap());
    let path = aoww_core::testkit::TempSave::new("native-advisor-role");
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.people.advisor_role_traits.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    assert_eq!(ordered_advisor_traits(&loaded, "FRA_maxime_weygand", second).unwrap(), untouched);
}

#[test]
fn shared_token_across_characters_uses_owner_and_concrete_identity_in_candidates() {
    let mut w = fixture(false);
    let mut characters = (*w.people.character_data).clone();
    characters.characters.push(Character {
        id: "other_person".into(),
        advisors: vec![Advisor {
            slot: "political_advisor".into(),
            token: "office".into(),
            traits: vec!["a".into()],
            ..Default::default()
        }],
        ..Default::default()
    });
    characters.by_id.insert("other_person".into(), 1);
    characters.by_token.insert("office".into(), (1, 0)); // The lossy legacy last-wins witness.
    w.people.character_data = Arc::new(characters);
    Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
    w.people.character_flags.resize(2, Default::default());
    construct_advisor_trait_roles(&mut w, 1);
    w.people.characters[1].insert("other_person".into());
    w.politics.ideas[1].push("office".into());
    w.politics.political_power.fill(1_000_000);
    assert_eq!(held_advisor_role(&w, CountryId(0), "office"), Ok(Some((0, 0))));
    assert_eq!(held_advisor_role(&w, CountryId(1), "office"), Ok(Some((1, 0))));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(30_000));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(1)), Ok(10_000));
    assert_eq!(aoww_core::sim::world_country::advisor_error(&w, CountryId(0), 0, 1, 0), Some("character already holds an advisor office"));
    assert!(
        aoww_core::sim::world_country::advisor_slots(&w, CountryId(0))
            .iter()
            .all(|(_, _, candidates)| candidates.iter().all(|(ch, _)| *ch != 0)),
        "an active character is not offered again through another role"
    );
    w.people.characters[1].remove("other_person");
    w.people.characters[0].insert("other_person".into());
    assert!(held_advisor_role(&w, CountryId(0), "office").is_err(), "two recruited candidates require actual appointment identity");
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err());
    assert!(aoww_core::testkit::scenarios::revoke_idea(&mut w, 0, "office"));
    let appoint =
        |character| Command::Country(aoww_core::sim::CountryCommand::SetAdvisor { owner: CountryId(0), character, advisor: 0, seat: 0 });
    assert!(aoww_core::testkit::assert_administration_matches_preview(&w, &appoint(0)));
    set_advisor(&mut w, CountryId(0), 0, 0, 0);
    assert!(!aoww_core::testkit::assert_administration_matches_preview(&w, &appoint(1)), "entry already in use");
    assert_eq!(held_advisor_role(&w, CountryId(0), "office"), Ok(Some((0, 0))));
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(aoww_core::sim::world_country::advisor_error(&w, CountryId(0), 1, 0, 0), Some("advisor entry is already in use"));
    set_advisor(&mut w, CountryId(0), 1, 0, 0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "an identified shared token cannot be appended or charged twice");
}

#[test]
fn advisor_price_and_disabled_ideas_match_admission() {
    let mut w = fixture_with(false, true);
    let role = &mut Arc::make_mut(&mut w.people.character_data).characters[0].advisors[0];
    role.cost = 100;
    role.ledger = Some("air".into());
    let allowed = |w: &World| aoww_core::sim::world_country::advisor_error(w, CountryId(0), 0, 0, 0).is_none();
    w.politics.political_power[0] = 5000;
    w.countries.country_mods[0].air_advisor_cost_factor = 0.5;
    assert!(!allowed(&w));
    w.countries.country_mods[0].air_advisor_cost_factor = -0.5;
    assert!(allowed(&w));
    w.countries.country_mods[0].disabled_ideas = 1.0;
    assert!(!allowed(&w));
    w.countries.country_mods[0].disabled_ideas = 0.0;
    set_advisor(&mut w, CountryId(0), 0, 0, 0);
    assert_eq!(w.politics.political_power[0], 0);
}

#[test]
fn advisor_gates_mix_person_and_country_conditions() {
    use aoww_core::sim::world_country::advisor_error;
    const UNMET: Option<&str> = Some("advisor requirements are not met");
    let mut w = fixture(false);
    w.politics.political_power[0] = 1_000_000;
    w.politics.ideas[0].clear();
    let gate = script("original_tag = AAA NOT = { tag = BBB } is_country_leader = no not_already_hired_except_as = theorist");
    Arc::make_mut(&mut w.people.character_data).characters[0].advisors[1].available = Some(gate);
    let theorist = |w: &World| advisor_error(w, CountryId(0), 0, 1, 0);
    assert_eq!(theorist(&w), None, "person and country conditions are both decided");

    Arc::make_mut(&mut w.people.character_data).characters[0].country_leader = true;
    assert_eq!(theorist(&w), UNMET);
    Arc::make_mut(&mut w.people.character_data).characters[0].country_leader = false;

    set_advisor(&mut w, CountryId(0), 0, 0, 0);
    assert_eq!(theorist(&w), UNMET, "already hired in another slot");
}
