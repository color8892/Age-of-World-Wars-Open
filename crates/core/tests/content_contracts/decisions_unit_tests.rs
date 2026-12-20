use aoww_core::decisions::load;
use aoww_core::testkit::tick_missions;
use std::path::Path;

#[test]
fn decision_category_available_source_is_distinct_from_allowed_visible_and_empty() {
    let dir = Path::new("target").join(format!("decision_category_available_source_{}", std::process::id()));
    let categories = dir.join("common/decisions/categories");
    std::fs::create_dir_all(&categories).unwrap();
    std::fs::write(
        categories.join("00_fixture.txt"),
        r#"
            gated = {
                allowed = { always = yes }
                visible = { always = no }
                available = { ROOT = { has_country_flag = category_gate } }
            }
            empty = { available = { } }
            absent = { }
        "#,
    )
    .unwrap();
    let data = load(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let gated = data.categories.iter().find(|category| category.id == "gated").unwrap();
    assert_eq!(gated.allowed.as_ref().unwrap().get_str("always"), Some("yes"));
    assert_eq!(gated.visible.as_ref().unwrap().get_str("always"), Some("no"));
    assert_eq!(
        gated.available.as_ref().unwrap().get("ROOT").unwrap().as_block().unwrap().get_str("has_country_flag"),
        Some("category_gate")
    );
    assert!(data.categories.iter().find(|category| category.id == "empty").unwrap().available.as_ref().unwrap().items.is_empty());
    assert!(data.categories.iter().find(|category| category.id == "absent").unwrap().available.is_none());
}

#[test]
fn ordinary_decision_targeted_rows_keep_order_exact_tokens_and_file_constants() {
    let dir = Path::new("target").join(format!("decision_targeted_source_{}", std::process::id()));
    let categories = dir.join("common/decisions/categories");
    let decisions = dir.join("common/decisions");
    std::fs::create_dir_all(&categories).unwrap();
    std::fs::create_dir_all(&decisions).unwrap();
    std::fs::write(categories.join("00_fixture.txt"), "fixture_category = { }\n").unwrap();
    std::fs::write(
        decisions.join("00_fixture.txt"),
        r#"
@precise = 0.9876543210123
@precise = 0.111
fixture_category = { source_decision = {
    targeted_modifier = { tag = HUN attack_bonus_against = 0.350000000123 }
    targeted_modifier = { tag = AUS attack_bonus_against = @precise }
} }
"#,
    )
    .unwrap();

    let data = load(&dir);
    let definition = data.decisions.iter().find(|decision| decision.id == "source_decision").unwrap();
    let rows = &definition.targeted_modifiers;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().map(|row| row.ordinal).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(rows[0].source_file, "common/decisions/00_fixture.txt");
    assert!(
        matches!(rows[0].block.get("attack_bonus_against"), Some(aoww_core::pdx::ScriptValue::OriginalScalar(v)) if v == "0.350000000123")
    );
    assert!(matches!(rows[1].block.get("attack_bonus_against"), Some(aoww_core::pdx::ScriptValue::OriginalScalar(v)) if v == "@precise"));
    assert_eq!(rows[1].constants.get("@precise").map(String::as_str), Some("0.9876543210123"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The filter keeps exactly the dynamic texts the loaded names quote:
/// dropping one breaks the panel (a raw `[ROOT.GetX]` is shown), keeping
/// unrelated ones re-parses tens of megabytes of fan-translation bulk.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn defined_texts_are_filtered_to_the_loaded_names() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let data = load(&dir);
    assert!(
        data.defined_texts.iter().any(|(n, _)| n == "GetImportOrDomesticFilmIndustry"),
        "the war propaganda decision's dynamic text is kept"
    );
    assert!(!data.defined_texts.iter().any(|(n, _)| n == "GetHabitants"), "bulk name tables are not loaded");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn loads_missions_including_japan_226() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let data = load(&dir);
    assert!(!data.missions.is_empty());
    assert!(data.missions.iter().any(|m| m.days_mission_timeout == 56));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn greek_election_mission_does_not_start_for_germany() {
    let Some((world, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let mission = world.st.decision_data.missions.iter().position(|m| m.id == "GRE_the_election_of_1936").unwrap() as u16;
    let ger = data.tag("GER").unwrap();
    assert!(!world.statecraft.missions.active_missions[ger as usize].iter().any(|m| m.mission_idx == mission));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn mission_activates_when_its_country_flag_appears_later() {
    let Some((mut world, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let aus = data.tag("AUS").unwrap();
    let mission = world.st.decision_data.missions.iter().position(|m| m.id == "AUS_german_animosity_towards_high_command").unwrap() as u16;
    assert!(!world.statecraft.missions.active_missions[aus as usize].iter().any(|m| m.mission_idx == mission));
    std::sync::Arc::get_mut(&mut world.st).unwrap().installed_dlcs.insert("Gotterdammerung".into());
    world.script_vars.flags[aus as usize].insert("AUS_germans_plotting_murder_flag".into());
    world.script_vars.flags[aus as usize].insert("AUS_antischluss_active_flag".into());
    tick_missions(&mut world);
    let def = &world.st.decision_data.missions[mission as usize];
    let cat = &world.st.decision_data.categories[def.category as usize];
    assert!(
        world.statecraft.missions.active_missions[aus as usize].iter().any(|m| m.mission_idx == mission),
        "activation={:?} allowed={:?} visible={:?} category_allowed={:?} category_visible={:?} seen={}",
        def.activation.as_ref().map(|s| aoww_core::script::conditions::trigger(&world, s, aus)),
        def.allowed.as_ref().map(|s| aoww_core::script::conditions::trigger(&world, s, aus)),
        def.visible.as_ref().map(|s| aoww_core::script::conditions::trigger(&world, s, aus)),
        cat.allowed.as_ref().map(|s| aoww_core::script::conditions::trigger(&world, s, aus)),
        cat.visible.as_ref().map(|s| aoww_core::script::conditions::trigger(&world, s, aus)),
        world.statecraft.missions.mission_activation_seen[aus as usize][mission as usize]
    );
}
