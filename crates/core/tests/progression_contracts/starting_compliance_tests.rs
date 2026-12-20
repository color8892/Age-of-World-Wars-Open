use aoww_core::modifiers::FixedModifiers;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{DoctrineProgress, NONE, WarMode};
use aoww_core::testkit::steps::construct_advisor_trait_roles;
use aoww_core::testkit::steps::country_starting_compliance_raw;
use std::collections::HashMap;
use std::sync::Arc;

use aoww_core::testkit::script;
fn raw(text: &str) -> FixedModifiers {
    FixedModifiers::native_from_block(&aoww_core::pdx::parse(text).0, &HashMap::new())
}
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB", "CCC"], 0, 0);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0)
}
fn idea(w: &mut World, id: &str, text: &str) {
    let block = aoww_core::pdx::parse(text).0;
    let modifiers = block.items.iter().filter_map(|i| Some((i.key?.to_owned(), i.value.as_f64()? as f32))).collect();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert(id.into(), aoww_core::ideas_data::IdeaDef { modifiers, ideology_acceptance: raw(text), ..Default::default() });
}
fn dynamic(w: &mut World, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert("live".into(), script(text));
}

#[test]
fn starting_compliance_idea_raw_sum_preserves_fine_digits_and_signed_unclamped_total() {
    let mut w = fixture();
    idea(&mut w, "first", "starting_compliance = 4.9999999999999999");
    idea(&mut w, "second", "starting_compliance = 0.000019");
    idea(&mut w, "negative", "starting_compliance = -6.000019");
    w.politics.ideas[0] = vec!["first".into(), "second".into()];
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(500_000));
    w.politics.ideas[0].push("negative".into());
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(-100_001));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(1)), Ok(0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "query must not mutate source memberships or caches");
    assert!(country_starting_compliance_raw(&w, CountryId(NONE)).is_err());
}

#[test]
fn starting_compliance_missing_provenance_is_not_absent_or_known_zero() {
    let mut w = fixture();
    idea(&mut w, "absent", "stability_factor = 0.1");
    w.politics.ideas[0].push("absent".into());
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(0));
    idea(&mut w, "legacy", "starting_compliance = 0");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.get_mut("legacy").unwrap().ideology_acceptance = Default::default();
    w.politics.ideas[0].push("legacy".into());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "a float zero does not prove raw absence");
    w.politics.ideas[0].pop();
    idea(&mut w, "unknown", "starting_compliance = missing");
    w.politics.ideas[0].push("unknown".into());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "unknown scalar");
    w.politics.ideas[0].pop();
    idea(&mut w, "huge_a", "starting_compliance = 92233720368547");
    idea(&mut w, "huge_b", "starting_compliance = 92233720368547");
    w.politics.ideas[0].push("huge_a".into());
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(9_223_372_036_854_700_000), "one large source fits i64");
    w.politics.ideas[0].push("huge_b".into());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "an overflowing sum is an error, not a wrapped value");
    let kept = w.politics.ideas[0].len() - 2;
    w.politics.ideas[0].truncate(kept);
    w.politics.ideas[0].push("missing_catalog_identity".into());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err());
}

#[test]
fn starting_compliance_advisor_base_delta_and_country_leader_traits_count_once() {
    let mut w = fixture();
    let character = aoww_core::characters::Character {
        id: "person".into(),
        advisors: vec![aoww_core::characters::Advisor {
            slot: "political_advisor".into(),
            token: "advisor".into(),
            traits: vec!["base".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    let characters = aoww_core::characters::CharacterData {
        characters: vec![character],
        by_id: HashMap::from([("person".into(), 0)]),
        by_token: HashMap::from([("advisor".into(), (0, 0))]),
        ..Default::default()
    };
    let traits = aoww_core::characters::TraitData {
        traits: HashMap::from([("base".into(), vec![("starting_compliance".into(), 0.1)])]),
        ideology_acceptance: HashMap::from([("base".into(), raw("starting_compliance = 0.1"))]),
        ..Default::default()
    };
    aoww_core::characters::register_ideas(&characters, &traits, Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data));
    w.people.character_data = Arc::new(characters);
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.leader_traits).extend([
        ("base".into(), vec![("starting_compliance".into(), 0.1)]),
        ("extra".into(), vec![("starting_compliance".into(), 0.2)]),
        ("leader".into(), vec![("starting_compliance".into(), -0.000039)]),
    ]);
    Arc::make_mut(&mut st.leader_acceptance).extend([
        ("base".into(), raw("starting_compliance = 0.1")),
        ("extra".into(), raw("starting_compliance = 0.2")),
        ("leader".into(), raw("starting_compliance = -0.000039")),
    ]);
    w.politics.ideas[0].push("advisor".into());
    w.people.characters[0].insert("person".into());
    construct_advisor_trait_roles(&mut w, 0);
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(10_000), "generated advisor idea already contains its base trait");
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, 0, "extra", true, Some("political_advisor"), None));
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, 0, "base", false, Some("political_advisor"), None));
    w.people.country_leaders[0] = Some(aoww_core::game_data::LeaderInfo { traits: vec!["leader".into()], ..Default::default() });
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(19_997));
    assert_eq!(
        country_starting_compliance_raw(&w, CountryId(0)),
        Ok(19_997),
        "readonly repeat cannot fold the advisor changes into its base again"
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).leader_acceptance).remove("extra");
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "legacy-only added trait cannot silently disappear");
}

#[test]
fn starting_compliance_researched_doctrine_and_timed_decisions_follow_active_membership() {
    let mut w = fixture();
    let index = w.st.tech.techs.len();
    let tech = Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech);
    tech.techs.push(aoww_core::tech::Technology {
        id: "raw_tech".into(),
        ideology_acceptance: raw("starting_compliance = 0.000019"),
        ..Default::default()
    });
    tech.id_to_index.insert("raw_tech".into(), index as u16);
    for row in &mut w.research.researched {
        row.push(false);
    }
    w.research.researched[0][index] = true;
    let doctrines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).doctrine_data);
    doctrines.nodes.insert(
        "grand".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "grand".into(),
            ideology_acceptance: vec![raw("starting_compliance = 0.000029")],
            ..Default::default()
        },
    );
    doctrines.nodes.insert(
        "sub".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "sub".into(),
            ideology_acceptance: vec![raw("starting_compliance = 0.000039")],
            rewards: vec![aoww_core::doctrines::DoctrineReward {
                ideology_acceptance: vec![raw("starting_compliance = 0.000049")],
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    w.research.doctrines.grand_doctrines[0].push("grand".into());
    w.research.doctrines.doctrine_progress[0].push(DoctrineProgress {
        grand: "grand".into(),
        sub: "sub".into(),
        unlocked: 1,
        ..Default::default()
    });
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(10));
    let decision = w.st.decision_data.decisions.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).decisions.push(aoww_core::decisions::Decision {
        id: "timed".into(),
        modifier: Some(script("starting_compliance = 0.1")),
        ideology_acceptance: Some(raw("starting_compliance = 0.1")),
        ..Default::default()
    });
    Arc::make_mut(&mut w.st).targeted_decisions = Arc::new(aoww_core::targeted_decision_data::TargetedDecisionData::from_str(
        "fixture.txt",
        "cat = { timed_target = { targets = { BBB } days_remove = 2 modifier = { starting_compliance = -0.2 } } }",
    ));
    w.statecraft.decisions.decisions_active[0].push((decision, w.day + 1));
    aoww_core::testkit::seed_targeted_runtime(
        &mut w,
        0,
        "cat",
        "timed_target",
        aoww_core::targeted_decision_candidates::TargetId::Country(1),
        1,
        2,
    );
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(-9_990));
    w.day += 1;
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert_eq!(w.statecraft.targeted.runtime[0][0].timer, Some(1));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(-19_990));
    w.day += 1;
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert_eq!((w.statecraft.targeted.runtime[0][0].state, w.statecraft.targeted.runtime[0][0].timer), (2, Some(0)));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(10));
    w.research.researched[0][index] = false;
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(9));
    w.research.researched[0][index] = true;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .technology_modifiers
        .insert("raw_tech".into(), std::collections::BTreeMap::from([("starting_compliance".into(), 0.000019)]));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech).techs[index].ideology_acceptance = Default::default();
    assert!(
        country_starting_compliance_raw(&w, CountryId(0)).is_err(),
        "legacy generic technology key without raw metadata is not absence"
    );
    w.research.researched[0][index] = false;
    let grand = Arc::make_mut(&mut Arc::make_mut(&mut w.st).doctrine_data).nodes.get_mut("grand").unwrap();
    grand.ideology_acceptance = vec![FixedModifiers::default()];
    grand.modifiers.insert("starting_compliance".into(), 0.1);
    assert!(
        country_starting_compliance_raw(&w, CountryId(0)).is_err(),
        "nonempty raw-source list still cannot hide a missing doctrine key"
    );
}

#[test]
fn starting_compliance_dynamic_gate_original_operand_own_variable_and_file_constant() {
    let mut w = fixture();
    w.countries.country_dynamic_mods[0].insert("live".into());
    dynamic(&mut w, "enable = { always = no } starting_compliance = missing");
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(0));
    dynamic(&mut w, "enable = { always = yes } starting_compliance = -0.12345999999999999");
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(-12_345));
    dynamic(&mut w, "enable = { unknown_gate = yes } starting_compliance = 0");
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { var = own_amount value = 0.00001 }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { var = own_amount value = 0.75 }"), 1);
    dynamic(&mut w, "starting_compliance = own_amount");
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(1), "lookup uses the owning country raw custom variable");
    w.script_vars.country_vars[0].insert("own_amount".into(), 0.00001);
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "same floating value written without provenance invalidates Known");
    dynamic(&mut w, "starting_compliance = @file_amount");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifier_constants
        .insert("live".into(), std::collections::BTreeMap::from([("@file_amount".into(), "4.9999999999999999".into())]));
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(499_999));
    dynamic(&mut w, "starting_compliance = 0.1");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.get_mut("live").unwrap().items[0].value =
        aoww_core::pdx::ScriptValue::Scalar("0.1".into());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "computed scalar cannot recover raw from displayed text");
}

#[test]
fn starting_compliance_current_full_save_restores_idea_dynamic_and_raw_variable_memberships() {
    let mut w = fixture();
    idea(&mut w, "persisted", "starting_compliance = -0.000019");
    w.politics.ideas[0].push("persisted".into());
    dynamic(&mut w, "enable = { has_country_flag = enabled } starting_compliance = own_amount");
    w.countries.country_dynamic_mods[0].insert("live".into());
    w.script_vars.flags[0].insert("enabled".into());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { var = own_amount value = 0.12345 }"), 0);
    let expected = country_starting_compliance_raw(&w, CountryId(0)).unwrap();
    assert_eq!(expected, 12_344);
    let path = aoww_core::testkit::TempSave::new("starting-compliance-current");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.politics.ideas[0].clear();
    loaded.countries.country_dynamic_mods[0].clear();
    loaded.script_vars.country_vars[0].clear();
    loaded.script_vars.flags[0].clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.politics.ideas, w.politics.ideas);
    assert_eq!(loaded.countries.country_dynamic_mods, w.countries.country_dynamic_mods);
    assert_eq!(country_starting_compliance_raw(&loaded, CountryId(0)), Ok(expected));
    aoww_core::testkit::assert_world_unchanged!(loaded, assert_eq!(country_starting_compliance_raw(&loaded, CountryId(0)), Ok(expected)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn starting_compliance_vanilla_cze_idea_loader_feeds_country_raw_input() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let ideas = aoww_core::ideas_data::load(&dir.join("common/ideas"));
    let mut w = fixture();
    let definition = ideas.ideas.get("CZE_working_with_exiles").expect("vanilla CZE source").clone();
    assert_eq!(definition.ideology_acceptance.get("starting_compliance"), Some(Some(10_000)));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert("CZE_working_with_exiles".into(), definition);
    w.politics.ideas[0].push("CZE_working_with_exiles".into());
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(10_000));
    w.politics.ideas[0].clear();
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(0));
}

#[test]
fn starting_compliance_dynamic_loader_keeps_file_constants_and_replacements() {
    let dir = std::env::temp_dir().join(format!("aoww-starting-constants-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("common/dynamic_modifiers")).unwrap();
    std::fs::write(
        dir.join("common/dynamic_modifiers/01.txt"),
        "@amount = 4.999999999999 @amount = 7 live = { starting_compliance = @amount } replaced = { starting_compliance = @amount }",
    )
    .unwrap();
    std::fs::write(dir.join("common/dynamic_modifiers/02.txt"), "replaced = { starting_compliance = @amount }").unwrap();
    let visibility = aoww_core::intel_visibility::load(&dir).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility = visibility;
    w.countries.country_dynamic_mods[0].insert("live".into());
    assert_eq!(country_starting_compliance_raw(&w, CountryId(0)), Ok(499_999));
    w.countries.country_dynamic_mods[0].clear();
    w.countries.country_dynamic_mods[0].insert("replaced".into());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err(), "new file definition must not borrow the old file's constant");
}
